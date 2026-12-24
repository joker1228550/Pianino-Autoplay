//! Local compressed inputs for recognition. Preserve the encoded source;
//! select bounded, native-rate, native-channel float PCM while scanning the
//! complete stream. P09's playback resampling and gain are deliberately absent.
use crate::recognition_selection::{SOURCE_LIMIT, Selection, Span};
use std::{
    fs::{self, File, OpenOptions},
    io::{Cursor, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const BAD: &str = "Некорректный или неподдерживаемый локальный аудиофайл.";
const CHANGED: &str = "Исходная запись изменилась во время подготовки; повторите проверку.";
const CANCELLED: &str = "Подготовка аудио отменена.";
const BLOCK: usize = 4096;

#[path = "recognition_source/isobmff.rs"]
mod isobmff;
mod spool;
pub use spool::Spool;

fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Mp3,
    Flac,
    Vorbis,
    M4aAac,
    Mp4Aac,
}

impl Codec {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "mp3" => Some(Self::Mp3),
            "flac" => Some(Self::Flac),
            "ogg" => Some(Self::Vorbis),
            "m4a" => Some(Self::M4aAac),
            "mp4" => Some(Self::Mp4Aac),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
            Self::Vorbis => "ogg-vorbis",
            Self::M4aAac => "m4a-aac",
            Self::Mp4Aac => "mp4-aac",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "mp3" => Some(Self::Mp3),
            "flac" => Some(Self::Flac),
            "ogg-vorbis" => Some(Self::Vorbis),
            "m4a-aac" => Some(Self::M4aAac),
            "mp4-aac" => Some(Self::Mp4Aac),
            _ => None,
        }
    }
    pub fn filename(self) -> &'static str {
        match self {
            Self::Mp3 => "source.mp3",
            Self::Flac => "source.flac",
            Self::Vorbis => "source.ogg",
            Self::M4aAac => "source.m4a",
            Self::Mp4Aac => "source.mp4",
        }
    }
    pub fn decoder(self) -> &'static str {
        match self {
            Self::Mp3 | Self::Flac => "windows-mf-native-float-v1",
            Self::Vorbis => "lewton-native-float-v1",
            Self::M4aAac | Self::Mp4Aac => "windows-mf-isobmff-aac-v1",
        }
    }
    pub fn verify_header(self, bytes: &[u8]) -> Result<(), String> {
        let valid = match self {
            Self::Mp3 => {
                bytes.starts_with(b"ID3")
                    || bytes.len() >= 4 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0
            }
            Self::Flac => bytes.starts_with(b"fLaC"),
            Self::Vorbis => bytes.starts_with(b"OggS"),
            Self::M4aAac | Self::Mp4Aac => {
                return isobmff::verify(bytes, self == Self::Mp4Aac);
            }
        };
        if valid { Ok(()) } else { Err(BAD.into()) }
    }

    /// Header/container validation for an already admitted local file.
    /// No decoder is reopened for a committed job. Keep the historical
    /// 512 MiB metadata ceiling for previously valid local MP4 containers.
    pub fn verify_reader(
        self,
        input: &mut (impl Read + Seek),
        size: u64,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if size < 4 || size > SOURCE_LIMIT as u64 {
            return Err(BAD.into());
        }
        input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
        match self {
            Self::M4aAac | Self::Mp4Aac => isobmff::verify_reader_with_limit(
                input,
                size,
                self == Self::Mp4Aac,
                stop,
                SOURCE_LIMIT,
            ),
            _ => {
                let mut header = [0u8; 4];
                input.read_exact(&mut header).map_err(|_| BAD)?;
                self.verify_header(&header)
            }
        }
    }
}

#[cfg(unix)]
fn file_identity(metadata: &fs::Metadata) -> (u64, u64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (
        metadata.dev(),
        metadata.ino(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}

struct Lease {
    file: File,
    path: PathBuf,
    canonical: PathBuf,
    bytes: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Lease {
    fn open(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        if !path.is_absolute() {
            return Err("Выберите локальную запись по полному пути.".into());
        }
        let metadata = fs::symlink_metadata(path).map_err(|_| BAD)?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > SOURCE_LIMIT as u64 {
            return Err("Нужен обычный непустой исходник до 512 МиБ.".into());
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            use std::path::{Component, Prefix};
            if metadata.file_attributes() & 0x400 != 0
                || !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            {
                return Err(BAD.into());
            }
            // A decoder cannot race a writer or rename of this file on Windows.
            options.share_mode(1).custom_flags(0x00200000); // OPEN_REPARSE_POINT
        }
        let file = options
            .open(path)
            .map_err(|_| "Исходник недоступен или открыт для изменения.")?;
        let opened = file.metadata().map_err(|_| BAD)?;
        #[cfg(unix)]
        if file_identity(&metadata) != file_identity(&opened) {
            return Err(CHANGED.into());
        }
        let metadata = opened;
        let result = Self {
            file,
            path: path.to_path_buf(),
            canonical: fs::canonicalize(path).map_err(|_| BAD)?,
            bytes: metadata.len(),
            modified: metadata.modified().map_err(|_| BAD)?,
            #[cfg(unix)]
            identity: file_identity(&metadata),
        };
        result.check(stop)?;
        Ok(result)
    }
    fn check(&self, stop: &AtomicBool) -> Result<(), String> {
        check(stop)?;
        if fs::canonicalize(&self.path).map_err(|_| CHANGED)? != self.canonical {
            return Err(CHANGED.into());
        }
        #[cfg(windows)]
        let current_file =
            crate::file_identity::reopen_same(&self.file, &self.path, true).map_err(|_| CHANGED)?;
        #[cfg(windows)]
        let current = current_file.metadata().map_err(|_| CHANGED)?;
        #[cfg(not(windows))]
        let current = fs::symlink_metadata(&self.path).map_err(|_| CHANGED)?;
        for m in [self.file.metadata().map_err(|_| CHANGED)?, current] {
            if !m.is_file()
                || m.len() != self.bytes
                || m.len() > SOURCE_LIMIT as u64
                || m.modified().map_err(|_| CHANGED)? != self.modified
            {
                return Err(CHANGED.into());
            }
            #[cfg(unix)]
            if file_identity(&m) != self.identity {
                return Err(CHANGED.into());
            }
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0 {
                return Err(CHANGED.into());
            }
        }
        Ok(())
    }
    fn bytes(&mut self, stop: &AtomicBool) -> Result<Vec<u8>, String> {
        self.check(stop)?;
        let mut out = Vec::new();
        out.try_reserve_exact(self.bytes as usize)
            .map_err(|_| "Недостаточно памяти для исходной записи.")?;
        let mut block = [0; 65536];
        loop {
            check(stop)?;
            let n = self.file.read(&mut block).map_err(|_| BAD)?;
            if n == 0 {
                break;
            }
            if out.len() + n > SOURCE_LIMIT {
                return Err(CHANGED.into());
            }
            out.extend_from_slice(&block[..n]);
        }
        self.check(stop)?;
        if out.len() as u64 != self.bytes {
            return Err(CHANGED.into());
        }
        Ok(out)
    }
}

enum Decoder {
    Vorbis(Box<crate::acapella::audio::ogg::NativeReader>),
    #[cfg(windows)]
    System(pianino_output::wasapi::media::native::NativeReader),
}

impl Decoder {
    fn open(lease: &Lease, codec: Codec, stop: &AtomicBool) -> Result<Self, String> {
        match codec {
            Codec::Vorbis => Ok(Self::Vorbis(Box::new(
                crate::acapella::audio::ogg::NativeReader::open_file(
                    lease.file.try_clone().map_err(|_| BAD)?,
                    stop,
                )?,
            ))),
            #[cfg(windows)]
            Codec::Mp3 | Codec::Flac | Codec::M4aAac | Codec::Mp4Aac => {
                let reader =
                    pianino_output::wasapi::media::native::NativeReader::open(&lease.path, stop)?;
                let expected = match codec {
                    Codec::M4aAac | Codec::Mp4Aac => "aac",
                    _ => codec.name(),
                };
                if reader.codec() != expected {
                    return Err("Фактический аудиокодек не совпадает с выбранным форматом.".into());
                }
                Ok(Self::System(reader))
            }
            #[cfg(not(windows))]
            _ => Err(
                "MP3, FLAC и MP4/M4A AAC требуют установленного декодера Windows; исходник не изменён."
                    .into(),
            ),
        }
    }
    fn rate(&self) -> u32 {
        match self {
            Self::Vorbis(r) => r.rate(),
            #[cfg(windows)]
            Self::System(r) => r.rate(),
        }
    }
    fn channels(&self) -> u16 {
        match self {
            Self::Vorbis(r) => r.channels(),
            #[cfg(windows)]
            Self::System(r) => r.channels(),
        }
    }
    fn read(&mut self, dst: &mut [f32], stop: &AtomicBool) -> Result<usize, String> {
        match self {
            Self::Vorbis(r) => r.read_frames(dst, stop),
            #[cfg(windows)]
            Self::System(r) => r.read_frames(dst, stop),
        }
    }
}

/// A validation-only source receipt. It binds the actual encoded file to
/// its native audio geometry, without constructing a selected PCM buffer.
#[derive(Debug, PartialEq, Eq)]
pub struct VerifiedSource {
    pub bytes: u64,
    pub digest: [u8; 32],
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub codec: Codec,
}

pub fn verify_encoded_source(path: &Path, stop: &AtomicBool) -> Result<VerifiedSource, String> {
    let codec = Codec::from_path(path).ok_or(BAD)?;
    let mut lease = Lease::open(path, stop)?;
    match codec {
        Codec::M4aAac | Codec::Mp4Aac => {
            isobmff::verify_reader(&mut lease.file, lease.bytes, codec == Codec::Mp4Aac, stop)?;
        }
        _ => {
            let mut header = [0u8; 4];
            lease.file.read_exact(&mut header).map_err(|_| BAD)?;
            codec.verify_header(&header)?;
        }
    }
    lease.check(stop)?;
    lease.file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    let digest =
        pianino_midi::project_file::sha256_reader(&mut lease.file, stop).map_err(|_| BAD)?;
    lease.check(stop)?;
    let mut decoder = Decoder::open(&lease, codec, stop)?;
    let rate = decoder.rate();
    let channels = decoder.channels();
    if !(8000..=192000).contains(&rate) || !(1..=2).contains(&channels) {
        return Err(BAD.into());
    }
    let mut frames = 0u64;
    let mut block = [0f32; BLOCK * 2];
    let stride = usize::from(channels);
    loop {
        lease.check(stop)?;
        let n = decoder.read(&mut block[..BLOCK * stride], stop)?;
        if n > BLOCK
            || block[..n.min(BLOCK) * stride]
                .iter()
                .any(|s| !s.is_finite())
        {
            return Err(BAD.into());
        }
        if n == 0 {
            break;
        }
        frames = frames.checked_add(n as u64).ok_or(BAD)?;
        if frames > 10800 * u64::from(rate) {
            return Err("Исходная запись длиннее трёх часов.".into());
        }
    }
    if frames == 0 {
        return Err(BAD.into());
    }
    drop(decoder);
    lease.check(stop)?;
    #[cfg(not(windows))]
    {
        lease.file.seek(SeekFrom::Start(0)).map_err(|_| CHANGED)?;
        if pianino_midi::project_file::sha256_reader(&mut lease.file, stop).map_err(|_| CHANGED)?
            != digest
        {
            return Err(CHANGED.into());
        }
    }
    lease.check(stop)?;
    Ok(VerifiedSource {
        bytes: lease.bytes,
        digest,
        rate,
        channels,
        frames,
        codec,
    })
}

pub struct Prepared {
    pub original: Vec<u8>,
    pub bytes: Vec<u8>,
    pub codec: Codec,
    pub channels: u16,
    pub span: Span,
}

/// The prepared WAV has this exact rate/channel layout, float samples and
/// frame count. No inferred metadata or external source is needed on resume.
pub fn validate_prepared(bytes: &[u8], channels: u16, span: Span) -> Result<(), String> {
    validate_prepared_reader(
        &mut std::io::Cursor::new(bytes),
        bytes.len() as u64,
        channels,
        span,
        &AtomicBool::new(false),
    )
}

/// Same canonical decoded-image checks on a stable descriptor, without
/// materializing the complete PCM. No source codec is opened on readback.
pub fn validate_prepared_reader(
    input: &mut (impl Read + Seek),
    size: u64,
    channels: u16,
    span: Span,
    stop: &AtomicBool,
) -> Result<(), String> {
    if size < 44
        || !(1..=2).contains(&channels)
        || span.first >= span.end
        || span
            .end
            .checked_sub(span.first)
            .and_then(|n| n.checked_mul(u64::from(channels) * 4))
            .and_then(|n| n.checked_add(44))
            != Some(size)
    {
        return Err(BAD.into());
    }
    check(stop)?;
    input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    let mut header = [0u8; 44];
    input.read_exact(&mut header).map_err(|_| BAD)?;
    if u16::from_le_bytes(header[20..22].try_into().unwrap()) != 3
        || u16::from_le_bytes(header[22..24].try_into().unwrap()) != channels
        || u32::from_le_bytes(header[24..28].try_into().unwrap()) != span.rate
        || u16::from_le_bytes(header[34..36].try_into().unwrap()) != 32
    {
        return Err(BAD.into());
    }
    if pianino_recognition::audio::validate_selected_wav_reader(input, size, stop)? as u64
        != span.end - span.first
    {
        return Err(BAD.into());
    }
    Ok(())
}

struct Collect<W = Cursor<Vec<u8>>> {
    selection: Selection,
    rate: u32,
    channels: u16,
    frames: u64,
    first: u64,
    end: Option<u64>,
    pcm: W,
    bytes: usize,
}

#[cfg(test)]
impl Collect {
    fn new(rate: u32, channels: u16, selection: Selection) -> Result<Self, String> {
        Self::new_into(rate, channels, selection, Cursor::new(Vec::new()))
    }

    fn finish(self) -> Result<(Vec<u8>, Span), String> {
        let (pcm, span) = self.finish_into(&AtomicBool::new(false))?;
        Ok((pcm.into_inner(), span))
    }
}

impl<W: Read + Write + Seek> Collect<W> {
    fn new_into(
        rate: u32,
        channels: u16,
        selection: Selection,
        mut pcm: W,
    ) -> Result<Self, String> {
        if !(8000..=192000).contains(&rate) || !(1..=2).contains(&channels) {
            return Err(BAD.into());
        }
        let frame = |us: u64| (u128::from(us) * u128::from(rate)).div_ceil(1000000) as u64;
        let first = frame(selection.start_us);
        let end = selection.end_us.map(frame);
        if selection.start_us > 10800 * 1000000
            || selection.end_us.is_some_and(|us| us > 10800 * 1000000)
            || end.is_some_and(|end| end <= first || end - first > 1800 * u64::from(rate))
        {
            return Err(
                "Выберите непустой участок до 30 минут внутри трёхчасового источника.".into(),
            );
        }
        pcm.write_all(&[0; 44]).map_err(|_| BAD)?;
        Ok(Self {
            selection,
            rate,
            channels,
            frames: 0,
            first,
            end,
            pcm,
            bytes: 44,
        })
    }
    fn push(&mut self, interleaved: &[f32]) -> Result<(), String> {
        let channels = usize::from(self.channels);
        if interleaved.len() % channels != 0 || interleaved.iter().any(|v| !v.is_finite()) {
            return Err(BAD.into());
        }
        let frames = (interleaved.len() / channels) as u64;
        let next = self.frames.checked_add(frames).ok_or(BAD)?;
        if next > 10800 * u64::from(self.rate) {
            return Err("Исходная запись длиннее трёх часов.".into());
        }
        let first = self.frames.max(self.first);
        let end = self.end.map_or(next, |end| next.min(end));
        if first < end {
            if end - self.first > 1800 * u64::from(self.rate) {
                return Err("Для длинной записи выберите участок до 30 минут.".into());
            }
            let from = (first - self.frames) as usize * channels;
            let to = (end - self.frames) as usize * channels;
            let count = (to - from) * 4;
            let total = self
                .bytes
                .checked_add(count)
                .filter(|&n| n <= SOURCE_LIMIT)
                .ok_or(
                    "PCM выбранного участка превышает 512 МиБ; выберите более короткий участок.",
                )?;
            let mut bytes = [0u8; BLOCK * 8];
            for part in interleaved[from..to].chunks(BLOCK * 2) {
                let count = part.len() * 4;
                for (out, sample) in bytes[..count].chunks_exact_mut(4).zip(part) {
                    out.copy_from_slice(&sample.to_le_bytes());
                }
                self.pcm.write_all(&bytes[..count]).map_err(
                    |_| "Недостаточно памяти или места для подготовки выбранного участка.",
                )?;
            }
            self.bytes = total;
        }
        self.frames = next;
        Ok(())
    }
    fn finish_into(mut self, stop: &AtomicBool) -> Result<(W, Span), String> {
        let frames = self.selection.frames(self.rate, self.frames)?;
        let size = self.bytes - 44;
        let stride = usize::from(self.channels) * 4;
        if size as u64 != (frames.end - frames.start) * stride as u64 {
            return Err(BAD.into());
        }
        let mut out = Vec::with_capacity(44);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&((size + 36) as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&3u16.to_le_bytes());
        out.extend_from_slice(&self.channels.to_le_bytes());
        out.extend_from_slice(&self.rate.to_le_bytes());
        out.extend_from_slice(&(self.rate * stride as u32).to_le_bytes());
        out.extend_from_slice(&(stride as u16).to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(size as u32).to_le_bytes());
        self.pcm.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
        self.pcm.write_all(&out).map_err(|_| BAD)?;
        self.pcm.flush().map_err(|_| BAD)?;
        let span = Span {
            rate: self.rate,
            source_frames: self.frames,
            first: frames.start,
            end: frames.end,
        };
        validate_prepared_reader(&mut self.pcm, self.bytes as u64, self.channels, span, stop)?;
        self.pcm.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
        Ok((self.pcm, span))
    }
}

fn decode_selection(
    lease: &Lease,
    codec: Codec,
    selection: Selection,
    stop: &AtomicBool,
) -> Result<(Vec<u8>, Span, u16), String> {
    let (pcm, span, channels) =
        decode_selection_into(lease, codec, selection, Cursor::new(Vec::new()), stop)?;
    Ok((pcm.into_inner(), span, channels))
}

fn decode_selection_into<W: Read + Write + Seek>(
    lease: &Lease,
    codec: Codec,
    selection: Selection,
    sink: W,
    stop: &AtomicBool,
) -> Result<(W, Span, u16), String> {
    let mut decoder = Decoder::open(lease, codec, stop)?;
    let channels = decoder.channels();
    let mut out = Collect::new_into(decoder.rate(), channels, selection, sink)?;
    let mut block = [0.; BLOCK * 2];
    loop {
        lease.check(stop)?;
        let n = decoder.read(&mut block[..BLOCK * usize::from(channels)], stop)?;
        if n > BLOCK {
            return Err(BAD.into());
        }
        if n == 0 {
            break;
        }
        out.push(&block[..n * usize::from(channels)])?;
    }
    drop(decoder);
    lease.check(stop)?;
    let (bytes, span) = out.finish_into(stop)?;
    Ok((bytes, span, channels))
}

pub fn prepare(path: &Path, selection: Selection, stop: &AtomicBool) -> Result<Prepared, String> {
    check(stop)?;
    let codec = Codec::from_path(path).ok_or(BAD)?;
    let mut lease = Lease::open(path, stop)?;
    let original = lease.bytes(stop)?;
    codec.verify_header(&original)?;
    let (bytes, span, channels) = decode_selection(&lease, codec, selection, stop)?;
    // Preserve the original public in-memory compatibility path.
    #[cfg(not(windows))]
    {
        lease.file.seek(SeekFrom::Start(0)).map_err(|_| CHANGED)?;
        if lease.bytes(stop)? != original {
            return Err(CHANGED.into());
        }
    }
    lease.check(stop)?;
    Ok(Prepared {
        original,
        bytes,
        codec,
        channels,
        span,
    })
}

/// Read the original through a stable lease, retaining only its exact
/// digest and the selected PCM. Same native decode and frame clock as
/// prepare; no encoded image or second full decode is retained.
pub struct VerifiedSelection<W = Vec<u8>> {
    pub original_bytes: u64,
    pub original_digest: [u8; 32],
    pub bytes: W,
    pub codec: Codec,
    pub channels: u16,
    pub span: Span,
}

pub fn prepare_verified(
    path: &Path,
    selection: Selection,
    stop: &AtomicBool,
) -> Result<VerifiedSelection, String> {
    let result = prepare_verified_into(path, selection, Cursor::new(Vec::new()), stop)?;
    Ok(VerifiedSelection {
        original_bytes: result.original_bytes,
        original_digest: result.original_digest,
        bytes: result.bytes.into_inner(),
        codec: result.codec,
        channels: result.channels,
        span: result.span,
    })
}

/// Production queue preparation. Retain at most 8 MiB of selected PCM
/// in RAM before spilling into private delete-on-close scratch storage.
pub fn prepare_verified_spooled(
    path: &Path,
    selection: Selection,
    stop: &AtomicBool,
) -> Result<VerifiedSelection<Spool>, String> {
    prepare_verified_into(path, selection, Spool::new(), stop)
}

fn prepare_verified_into<W: Read + Write + Seek>(
    path: &Path,
    selection: Selection,
    sink: W,
    stop: &AtomicBool,
) -> Result<VerifiedSelection<W>, String> {
    check(stop)?;
    let codec = Codec::from_path(path).ok_or(BAD)?;
    let mut lease = Lease::open(path, stop)?;
    codec.verify_reader(&mut lease.file, lease.bytes, stop)?;
    lease.check(stop)?;
    lease.file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    let original_digest =
        pianino_midi::project_file::sha256_reader(&mut lease.file, stop).map_err(|_| BAD)?;
    lease.check(stop)?;
    let (bytes, span, channels) = decode_selection_into(&lease, codec, selection, sink, stop)?;
    #[cfg(not(windows))]
    {
        lease.file.seek(SeekFrom::Start(0)).map_err(|_| CHANGED)?;
        if pianino_midi::project_file::sha256_reader(&mut lease.file, stop).map_err(|_| CHANGED)?
            != original_digest
        {
            return Err(CHANGED.into());
        }
    }
    lease.check(stop)?;
    Ok(VerifiedSelection {
        original_bytes: lease.bytes,
        original_digest,
        bytes,
        codec,
        channels,
        span,
    })
}

#[cfg(test)]
mod tests;
