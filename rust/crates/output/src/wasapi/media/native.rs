//! Source-rate, source-channel float decoding for recognition. The existing
//! P09 mono/44.1 kHz reader keeps its original contract. Microsoft attributes:
//! https://learn.microsoft.com/windows/win32/medfound/mf-mt-audio-samples-per-second-attribute
//! https://learn.microsoft.com/windows/win32/medfound/mf-mt-audio-num-channels-attribute
use super::super::Guid;
use super::*;

// The SDK GUIDs are data definitions in mfuuid.lib, not DLL imports. In
// particular, MSVC must reference MF_* directly, without an __imp_ prefix.
// Defer resolving this SDK library until the final executable is linked.
#[link(name = "mfuuid", kind = "static", modifiers = "-bundle")]
unsafe extern "system" {
    static MF_MT_AUDIO_SAMPLES_PER_SECOND: Guid;
    static MF_MT_AUDIO_NUM_CHANNELS: Guid;
    static MF_MT_SUBTYPE: Guid;
    static MFAudioFormat_MP3: Guid;
    static MFAudioFormat_FLAC: Guid;
    static MFAudioFormat_AAC: Guid;
    static MFAudioFormat_PCM: Guid;
    static MFAudioFormat_Float: Guid;
}

#[repr(C)]
struct Attributes {
    unknown: Unknown,
    prefix: [*const c_void; 4],
    get_u32: unsafe extern "system" fn(Object, *const Guid, *mut u32) -> Hr,
    _get_u64: *const c_void,
    _get_double: *const c_void,
    get_guid: unsafe extern "system" fn(Object, *const Guid, *mut Guid) -> Hr,
}

fn attribute(media: &Com<Attributes>, key: &Guid) -> Result<u32, String> {
    let mut value = 0;
    // SAFETY: the SDK IMFAttributes prefix and a live owned IMFMediaType.
    check(
        unsafe { (media.table().get_u32)(media.raw(), key, &mut value) },
        "GetUINT32",
    )?;
    Ok(value)
}

fn validate(bytes: &[u8], rate: u32, channels: u16) -> Result<(), String> {
    if bytes.len() < 18 {
        return Err("Media Foundation · короткий float-формат".into());
    }
    let word = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let dword = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let guid = [3, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
    let float = word(0) == 3
        || (word(0) == 0xfffe
            && bytes.len() >= 40
            && word(16) == 22
            && word(18) == 32
            && bytes[24..40] == guid);
    if !float
        || !(8000..=192000).contains(&rate)
        || !(1..=2).contains(&channels)
        || word(2) != channels
        || dword(4) != rate
        || word(12) != channels * 4
        || dword(8) != rate * u32::from(channels) * 4
        || word(14) != 32
    {
        return Err("Media Foundation · изменены исходная частота, каналы или float32 PCM".into());
    }
    Ok(())
}

pub struct NativeReader {
    reader: Com<Reader>,
    runtime: Runtime,
    rate: u32,
    channels: u16,
    codec: &'static str,
    pending: Vec<f32>,
    large: Option<LargePacket>,
    cursor: usize,
    eos: bool,
    failed: bool,
}

impl NativeReader {
    pub fn open(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        cancelled(stop)?;
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            || !path.is_absolute()
            || !path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                ["mp3", "flac", "wav", "m4a", "mp4"]
                    .iter()
                    .any(|kind| s.eq_ignore_ascii_case(kind))
            })
            || !path
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() != 0 && m.len() <= 512 * 1024 * 1024)
        {
            return Err(
                "Выберите непустой локальный MP3, FLAC, WAV или MP4/M4A AAC до 512 МиБ.".into(),
            );
        }
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err("Недопустимый путь аудиофайла.".into());
        }
        // MFCreateSourceReaderFromURL may treat a verbatim disk path as an
        // unsupported network URL. Strip only the verified disk prefix, and
        // only if Windows resolves both spellings to exactly the same path.
        if matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)))
        {
            use std::os::windows::ffi::OsStringExt;
            let ordinary = std::path::PathBuf::from(std::ffi::OsString::from_wide(&wide[4..]));
            let original = std::fs::canonicalize(path)
                .map_err(|_| "Не удалось проверить длинный путь аудио.")?;
            if std::fs::canonicalize(&ordinary).ok().as_ref() != Some(&original) {
                return Err(
                    "Длинный путь аудио нельзя безопасно передать декодеру Windows.".into(),
                );
            }
            wide = ordinary.as_os_str().encode_wide().collect();
        }
        wide.push(0);
        let runtime = Runtime::open()?;
        // SAFETY: only the validated absolute disk path reaches Media Foundation.
        let reader = unsafe {
            receive::<Reader>("MFCreateSourceReaderFromURL", |out| {
                (runtime.create_reader)(wide.as_ptr(), ptr::null_mut(), out)
            })
        }?;
        // SAFETY: live reader; disable video, metadata and embedded cover streams.
        check(
            unsafe { (reader.table().set_selection)(reader.raw(), ALL_STREAMS, 0) },
            "Disable other streams",
        )?;
        check(
            unsafe { (reader.table().set_selection)(reader.raw(), AUDIO, 1) },
            "Select audio stream",
        )?;
        // SAFETY: SDK slot 5, the native type before any converter is selected.
        let original = unsafe {
            receive::<Attributes>("GetNativeMediaType", |out| {
                (reader.table().native_type)(reader.raw(), AUDIO, 0, out)
            })
        }?;
        // SAFETY: the GUIDs are immutable Windows SDK constants from mfuuid.
        let rate = attribute(&original, unsafe { &MF_MT_AUDIO_SAMPLES_PER_SECOND })?;
        let channels = attribute(&original, unsafe { &MF_MT_AUDIO_NUM_CHANNELS })?;
        let mut subtype = Guid(0, 0, 0, [0; 8]);
        // SAFETY: SDK GetGUID slot 10 and writable GUID output.
        check(
            unsafe { (original.table().get_guid)(original.raw(), &MF_MT_SUBTYPE, &mut subtype) },
            "GetGUID",
        )?;
        let same = |expected: &Guid| {
            subtype.0 == expected.0
                && subtype.1 == expected.1
                && subtype.2 == expected.2
                && subtype.3 == expected.3
        };
        // SAFETY: immutable SDK media-subtype constants.
        let codec = unsafe {
            if same(&MFAudioFormat_MP3) {
                "mp3"
            } else if same(&MFAudioFormat_FLAC) {
                "flac"
            } else if same(&MFAudioFormat_AAC) {
                "aac"
            } else if same(&MFAudioFormat_PCM) || same(&MFAudioFormat_Float) {
                "wav"
            } else {
                return Err("Media Foundation · неподдерживаемый исходный кодек".into());
            }
        };
        if !(8000..=192000).contains(&rate) || !(1..=2).contains(&channels) {
            return Err("Для распознавания нужны моно/стерео 8–192 кГц.".into());
        }
        let channels = channels as u16;
        let wave = Wave {
            tag: 3,
            channels,
            rate,
            bytes_per_second: rate * u32::from(channels) * 4,
            block_align: channels * 4,
            bits: 32,
            extra: 0,
        };
        // SAFETY: one owned media type and an exact packed WAVEFORMATEX.
        let media =
            unsafe { receive::<Unknown>("MFCreateMediaType", |out| (runtime.create_type)(out)) }?;
        check(
            unsafe { (runtime.init_wave)(media.raw(), &wave, std::mem::size_of::<Wave>() as u32) },
            "MFInitMediaTypeFromWaveFormatEx",
        )?;
        check(
            unsafe { (reader.table().set_type)(reader.raw(), AUDIO, ptr::null_mut(), media.raw()) },
            "SetCurrentMediaType",
        )?;
        let result = Self {
            reader,
            runtime,
            rate,
            channels,
            codec,
            pending: Vec::new(),
            large: None,
            cursor: 0,
            eos: false,
            failed: false,
        };
        result.verify_type()?;
        cancelled(stop)?;
        Ok(result)
    }

    pub fn codec(&self) -> &'static str {
        self.codec
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn channels(&self) -> u16 {
        self.channels
    }

    fn verify_type(&self) -> Result<(), String> {
        // SAFETY: the live reader returns one owned IMFMediaType.
        let current = unsafe {
            receive::<Unknown>("GetCurrentMediaType", |out| {
                (self.reader.table().get_type)(self.reader.raw(), AUDIO, out)
            })
        }?;
        let mut wave = ptr::null_mut();
        let mut size = 0;
        // SAFETY: Media Foundation allocates with CoTaskMemAlloc.
        let hr = unsafe { (self.runtime.create_wave)(current.raw(), &mut wave, &mut size, 0) };
        let result = (|| {
            check(hr, "MFCreateWaveFormatExFromMFMediaType")?;
            if wave.is_null() || !(18..=40).contains(&size) {
                return Err("Media Foundation · неверный float-формат".into());
            }
            // SAFETY: the non-null allocation has the checked returned extent.
            validate(
                unsafe { std::slice::from_raw_parts(wave, size as usize) },
                self.rate,
                self.channels,
            )
        })();
        if !wave.is_null() {
            unsafe { super::super::CoTaskMemFree(wave.cast()) };
        }
        result
    }

    fn refill_large(&mut self, stop: &AtomicBool) -> Result<(), String> {
        self.pending.clear();
        self.cursor = 0;
        let stride = usize::from(self.channels) * 4;
        let mut bytes = [0u8; MAX_BLOCK * 8];
        let packet = self.large.as_mut().ok_or(BAD_PACKET)?;
        let count = packet.read(&mut bytes[..MAX_BLOCK * stride], stop)?;
        if count == 0 || count % stride != 0 {
            return Err(BAD_PACKET.into());
        }
        let done = packet.done();
        decode_float_bytes(&bytes[..count], &mut self.pending)?;
        if done {
            self.large = None;
        }
        cancelled(stop)
    }

    fn next_packet(&mut self, stop: &AtomicBool) -> Result<(), String> {
        self.pending.clear();
        self.cursor = 0;
        for _ in 0..64 {
            cancelled(stop)?;
            let (mut flags, mut index, mut timestamp) = (0, 0, 0);
            let mut raw = ptr::null_mut();
            // SAFETY: synchronous call; all writable outputs outlive it.
            let hr = unsafe {
                (self.reader.table().read)(
                    self.reader.raw(),
                    AUDIO,
                    0,
                    &mut index,
                    &mut flags,
                    &mut timestamp,
                    &mut raw,
                )
            };
            let sample = NonNull::new(raw).map(|raw| Com::<Sample>(raw, std::marker::PhantomData));
            check(hr, "ReadSample")?;
            cancelled(stop)?;
            if flags & BAD_FLAGS != 0 || flags & !(EOS | TYPE_CHANGED) != 0 {
                return Err("Media Foundation · разрыв или смена исходного потока".into());
            }
            if flags & TYPE_CHANGED != 0 {
                self.verify_type()?;
            }
            self.eos = flags & EOS != 0;
            if let Some(sample) = sample {
                let total = packet_total(&sample)?;
                let stride = usize::from(self.channels) * 4;
                if total > MAX_PACKET {
                    self.large = Some(LargePacket::open(&sample, total, stride, stop)?);
                    return self.refill_large(stop);
                }
                with_small_packet(&sample, total, stride, |bytes| {
                    decode_float_bytes(bytes, &mut self.pending)
                })?;
                return Ok(());
            }
            if self.eos {
                return Ok(());
            }
        }
        Err("Media Foundation · нет PCM после 64 событий".into())
    }

    /// Interleaved source-channel float samples; return the number of frames.
    pub fn read_frames(&mut self, dst: &mut [f32], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(0.);
        let channels = usize::from(self.channels);
        let result = (|| {
            cancelled(stop)?;
            if self.failed
                || dst.is_empty()
                || dst.len() % channels != 0
                || dst.len() / channels > MAX_BLOCK
            {
                return Err("Недопустимый запрос native PCM или остановленный декодер".into());
            }
            let mut written = 0;
            while written < dst.len() {
                cancelled(stop)?;
                if self.cursor == self.pending.len() {
                    if self.large.is_some() {
                        self.refill_large(stop)?;
                    } else {
                        if self.eos {
                            break;
                        }
                        self.next_packet(stop)?;
                    }
                    if self.pending.is_empty() {
                        break;
                    }
                }
                let n = (dst.len() - written).min(self.pending.len() - self.cursor);
                dst[written..written + n]
                    .copy_from_slice(&self.pending[self.cursor..self.cursor + n]);
                written += n;
                self.cursor += n;
            }
            cancelled(stop)?;
            Ok(written / channels)
        })();
        if result.is_err() {
            self.failed = true;
            self.pending.clear();
            self.large = None;
            dst.fill(0.);
        }
        result
    }
}

impl Drop for NativeReader {
    fn drop(&mut self) {
        // A caller may stop after any returned block. Release packet-owned
        // IMFMediaBuffers while the reader and MF runtime are still alive.
        // Runtime::drop shuts down MF and then releases its COM/DLL lifetime.
        drop(self.large.take());
    }
}

fn decode_float_bytes(bytes: &[u8], pending: &mut Vec<f32>) -> Result<(), String> {
    pending
        .try_reserve_exact(bytes.len() / 4)
        .map_err(|_| "Недостаточно памяти для PCM")?;
    for sample in bytes.chunks_exact(4) {
        let sample = f32::from_le_bytes(sample.try_into().unwrap());
        if !sample.is_finite() {
            return Err("Декодер вернул недопустимое значение PCM".into());
        }
        pending.push(sample);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires an authorized local source that yields an oversized native PCM packet"]
    fn native_oversized_partial_drop_releases_before_runtime() {
        let source = std::path::PathBuf::from(
            std::env::var_os("PIANINO_MF_EARLY_DROP_SOURCE").expect("Local test source required"),
        );
        let stop = AtomicBool::new(false);
        let mut reader = NativeReader::open(&source, &stop).unwrap();
        let rate = reader.rate();
        let channels = reader.channels();
        let stride = usize::from(channels);
        let mut block = vec![0.0f32; MAX_BLOCK * stride];
        let prefix_frames = reader.read_frames(&mut block, &stop).unwrap();
        assert!(prefix_frames > 0);
        let prefix = block[..prefix_frames * stride]
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>();
        let mut frames = prefix_frames as u64;
        while reader.large.is_none() {
            let count = reader.read_frames(&mut block, &stop).unwrap();
            assert_ne!(count, 0, "Source never yielded an oversized packet");
            frames = frames.checked_add(count as u64).unwrap();
            assert!(frames <= 1800 * u64::from(rate));
        }
        let packet = reader.large.as_ref().unwrap();
        let remaining = packet.position.remaining;
        let buffers = packet.buffers.len();
        assert!(remaining > 0 && buffers > 0);
        // This is deliberately not cancellation or EOF: an ordinary partial
        // read owns actual live MF buffers when NativeReader is destroyed.
        drop(reader);
        let mut reopened = NativeReader::open(&source, &stop).unwrap();
        assert_eq!((reopened.rate(), reopened.channels()), (rate, channels));
        assert_eq!(
            reopened
                .read_frames(&mut block[..prefix_frames * stride], &stop)
                .unwrap(),
            prefix_frames
        );
        assert_eq!(
            block[..prefix_frames * stride]
                .iter()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>(),
            prefix
        );
        eprintln!(
            "mf-early-drop:frames_before={frames};remaining_bytes={remaining};retained_buffers={buffers};reopen_prefix_frames={prefix_frames};prefix_bit_exact=true"
        );
    }

    #[test]
    fn float_block_conversion_preserves_bits_and_rejects_nonfinite() {
        let samples = [0.0f32, -0.0, 0.125, -0.75];
        let bytes = samples
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>();
        let mut pending = Vec::new();
        decode_float_bytes(&bytes, &mut pending).unwrap();
        assert_eq!(
            pending.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            samples.map(f32::to_bits)
        );
        assert!(decode_float_bytes(&f32::NAN.to_le_bytes(), &mut pending).is_err());
    }

    #[test]
    fn attributes_and_native_reader_keep_exact_sdk_slots() {
        assert_eq!(
            std::mem::offset_of!(Attributes, get_u32),
            7 * std::mem::size_of::<Object>()
        );
        assert_eq!(
            std::mem::offset_of!(Reader, native_type),
            5 * std::mem::size_of::<Object>()
        );
    }
    #[test]
    fn float_contract_rejects_rate_channel_and_precision_conversion() {
        let mut w = [0; 18];
        w[0..2].copy_from_slice(&3u16.to_le_bytes());
        w[2..4].copy_from_slice(&2u16.to_le_bytes());
        w[4..8].copy_from_slice(&48000u32.to_le_bytes());
        w[8..12].copy_from_slice(&384000u32.to_le_bytes());
        w[12..14].copy_from_slice(&8u16.to_le_bytes());
        w[14..16].copy_from_slice(&32u16.to_le_bytes());
        assert!(validate(&w, 48000, 2).is_ok());
        assert!(validate(&w, 44100, 2).is_err());
        assert!(validate(&w, 48000, 1).is_err());
        w[14] = 16;
        assert!(validate(&w, 48000, 2).is_err());
    }
}
