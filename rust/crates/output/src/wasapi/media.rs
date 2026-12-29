//! Optional Windows Media Foundation decoder for P09. No external player,
//! no output device, no network URL and no mandatory codec DLL at app startup.
//! The synchronous reader belongs to one worker, not the UI/audio callback.
//! ABI: Windows SDK mfreadwrite.h, mfobjects.h, mfapi.h, mmreg.h.

use super::{Apartment, Com, Hr, Object, SOURCE, Unknown, Wave};

pub mod native;
use std::{
    ffi::{CStr, c_char, c_void},
    os::windows::ffi::OsStrExt,
    path::{Component, Path, Prefix},
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, Ordering},
};

const AUDIO: u32 = 0xffff_fffd;
const ALL_STREAMS: u32 = 0xffff_fffe;
const EOS: u32 = 2;
const TYPE_CHANGED: u32 = 0x20;
const BAD_FLAGS: u32 = 1 | 4 | 0x10 | 0x100 | 0x200;
const MAX_PACKET: usize = 256 * 1024;
// Large source-reader samples are already owned by Media Foundation. Never
// allocate a duplicate of that sample; retain bounded metadata and read blocks.
const MAX_NATIVE_PACKET: usize = 512 * 1024 * 1024;
const MAX_PACKET_BUFFERS: u32 = 4096;
pub const MAX_BLOCK: usize = 4096;
const CANCELLED: &str = "Декодирование вокала отменено.";

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: Object, flags: u32) -> Object;
    fn GetProcAddress(module: Object, name: *const c_char) -> *const c_void;
    fn FreeLibrary(module: Object) -> i32;
}

fn check(hr: Hr, operation: &str) -> Result<(), String> {
    if hr >= 0 {
        Ok(())
    } else {
        let reason = match hr as u32 {
            0xc00d_36c4 => " · контейнер не поддерживается установленными кодеками",
            0xc00d_5212 => " · декодер не найден",
            0xc00d_36b4 => " · требуемый PCM-формат отклонён",
            _ => "",
        };
        Err(format!(
            "Media Foundation · {operation}{reason} (0x{:08X})",
            hr as u32
        ))
    }
}

fn cancelled(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

struct Dll(NonNull<c_void>);

impl Dll {
    fn load(name: &str) -> Result<Self, String> {
        let name_wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: NUL-terminated name, restrict lookup to System32. No
        // project directory, PATH, or user-supplied DLL name is searched.
        let module = unsafe { LoadLibraryExW(name_wide.as_ptr(), ptr::null_mut(), 0x800) };
        NonNull::new(module)
            .map(Self)
            .ok_or_else(|| format!("Media Foundation · системная библиотека недоступна: {name}"))
    }

    fn symbol(&self, name: &CStr) -> Result<*const c_void, String> {
        // SAFETY: the loaded module and NUL-terminated symbol remain valid.
        let address = unsafe { GetProcAddress(self.0.as_ptr(), name.as_ptr()) };
        if address.is_null() {
            return Err(format!(
                "Media Foundation · нет функции {}",
                name.to_string_lossy()
            ));
        }
        Ok(address)
    }
}

impl Drop for Dll {
    fn drop(&mut self) {
        // SAFETY: exactly one successfully acquired reference.
        unsafe { FreeLibrary(self.0.as_ptr()) };
    }
}

type Startup = unsafe extern "system" fn(u32, u32) -> Hr;
type Shutdown = unsafe extern "system" fn() -> Hr;
type CreateType = unsafe extern "system" fn(*mut Object) -> Hr;
type InitWave = unsafe extern "system" fn(Object, *const Wave, u32) -> Hr;
type CreateWave = unsafe extern "system" fn(Object, *mut *mut u8, *mut u32, u32) -> Hr;
type CreateReader = unsafe extern "system" fn(*const u16, Object, *mut Object) -> Hr;

macro_rules! symbol {
    ($dll:expr, $name:literal, $ty:ty) => {{
        let address = $dll.symbol($name)?;
        // SAFETY: caller names an exact Windows SDK export and its ABI.
        unsafe { std::mem::transmute::<*const c_void, $ty>(address) }
    }};
}

struct Runtime {
    shutdown: Shutdown,
    create_type: CreateType,
    init_wave: InitWave,
    create_wave: CreateWave,
    create_reader: CreateReader,
    _reader_dll: Dll,
    _platform_dll: Dll,
    _apartment: Apartment,
}

impl Runtime {
    fn open() -> Result<Self, String> {
        let apartment = Apartment::enter()?;
        let platform = Dll::load("mfplat.dll")?;
        let reader = Dll::load("mfreadwrite.dll")?;
        let startup = symbol!(platform, c"MFStartup", Startup);
        let shutdown = symbol!(platform, c"MFShutdown", Shutdown);
        let create_type = symbol!(platform, c"MFCreateMediaType", CreateType);
        let init_wave = symbol!(platform, c"MFInitMediaTypeFromWaveFormatEx", InitWave);
        let create_wave = symbol!(platform, c"MFCreateWaveFormatExFromMFMediaType", CreateWave);
        let create_reader = symbol!(reader, c"MFCreateSourceReaderFromURL", CreateReader);
        // SAFETY: MF_VERSION for the Windows 10/11 SDK, full startup.
        check(unsafe { startup(0x0002_0070, 0) }, "MFStartup")?;
        Ok(Self {
            shutdown,
            create_type,
            init_wave,
            create_wave,
            create_reader,
            _reader_dll: reader,
            _platform_dll: platform,
            _apartment: apartment,
        })
    }

    fn verify_type(&self, reader: &Com<Reader>) -> Result<(), String> {
        // SAFETY: actual media type is obtained from the live reader.
        let current = unsafe {
            receive::<Unknown>("GetCurrentMediaType", |out| {
                (reader.table().get_type)(reader.raw(), AUDIO, out)
            })
        }?;
        let mut wave = ptr::null_mut();
        let mut size = 0;
        // SAFETY: MF allocates the returned WAVEFORMATEX with CoTaskMemAlloc.
        let hr = unsafe { (self.create_wave)(current.raw(), &mut wave, &mut size, 0) };
        let result = (|| {
            check(hr, "MFCreateWaveFormatExFromMFMediaType")?;
            if wave.is_null() || !(18..=40).contains(&size) {
                return Err("Media Foundation · неизвестный PCM-формат".into());
            }
            // SAFETY: checked non-null returned buffer of the declared size.
            let bytes = unsafe { std::slice::from_raw_parts(wave, size as usize) };
            validate_wave(bytes)
        })();
        if !wave.is_null() {
            // SAFETY: the allocation belongs to this call, even on failure.
            unsafe { super::CoTaskMemFree(wave.cast()) };
        }
        result
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: one matching successful MFStartup. Reader and its samples
        // have already been released. DLLs remain loaded during shutdown.
        unsafe { (self.shutdown)() };
    }
}

fn validate_wave(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 18 {
        return Err("Media Foundation · короткий PCM-формат".into());
    }
    let word = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let dword = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    // WAVEFORMATEXTENSIBLE can also describe exactly this PCM layout.
    let pcm_guid = [1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
    let pcm = word(0) == 1
        || (word(0) == 0xfffe
            && bytes.len() >= 40
            && word(16) >= 22
            && word(18) == 16
            && bytes[24..40] == pcm_guid);
    if !pcm
        || word(2) != 1
        || dword(4) != 44_100
        || dword(8) != 88_200
        || word(12) != 2
        || word(14) != 16
    {
        return Err("Media Foundation · декодер не выдал mono PCM16 44 100 Гц".into());
    }
    Ok(())
}

#[repr(C)]
struct Reader {
    unknown: Unknown,
    _get_selection: *const c_void,
    set_selection: unsafe extern "system" fn(Object, u32, i32) -> Hr,
    native_type: unsafe extern "system" fn(Object, u32, u32, *mut Object) -> Hr,
    get_type: unsafe extern "system" fn(Object, u32, *mut Object) -> Hr,
    set_type: unsafe extern "system" fn(Object, u32, *mut u32, Object) -> Hr,
    _position: *const c_void,
    read: unsafe extern "system" fn(
        Object,
        u32,
        u32,
        *mut u32,
        *mut u32,
        *mut i64,
        *mut Object,
    ) -> Hr,
}

#[repr(C)]
struct Sample {
    unknown: Unknown,
    // IMFAttributes methods after IUnknown (30 slots).
    _attributes: [*const c_void; 30],
    // IMFSample methods GetSampleFlags through GetBufferByIndex.
    _sample_prefix: [*const c_void; 6],
    buffer_count: unsafe extern "system" fn(Object, *mut u32) -> Hr,
    get_by_index: unsafe extern "system" fn(Object, u32, *mut Object) -> Hr,
    contiguous: unsafe extern "system" fn(Object, *mut Object) -> Hr,
    _add: *const c_void,
    _remove: *const c_void,
    _remove_all: *const c_void,
    total_length: unsafe extern "system" fn(Object, *mut u32) -> Hr,
}

#[repr(C)]
struct Buffer {
    unknown: Unknown,
    lock: unsafe extern "system" fn(Object, *mut *mut u8, *mut u32, *mut u32) -> Hr,
    unlock: unsafe extern "system" fn(Object) -> Hr,
    get_current: unsafe extern "system" fn(Object, *mut u32) -> Hr,
    _set_current: *const c_void,
    get_max: unsafe extern "system" fn(Object, *mut u32) -> Hr,
}

unsafe fn receive<V>(
    operation: &str,
    call: impl FnOnce(*mut Object) -> Hr,
) -> Result<Com<V>, String> {
    let mut raw = ptr::null_mut();
    let hr = call(&mut raw);
    let owned = NonNull::new(raw).map(|raw| Com::<V>(raw, std::marker::PhantomData));
    check(hr, operation)?;
    owned.ok_or_else(|| format!("Media Foundation · {operation} · NULL"))
}

struct Locked<'a> {
    buffer: &'a Com<Buffer>,
    active: bool,
}

impl Locked<'_> {
    fn finish(mut self) -> Result<(), String> {
        self.active = false;
        // SAFETY: one successful Lock; Unlock ends access to the raw bytes.
        check(
            unsafe { (self.buffer.table().unlock)(self.buffer.raw()) },
            "Unlock",
        )
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: one successful Lock that has not been unlocked.
            unsafe { (self.buffer.table().unlock)(self.buffer.raw()) };
        }
    }
}

fn packet_total(sample: &Com<Sample>) -> Result<usize, String> {
    let mut total = 0;
    // SAFETY: sample owns its buffers; total length is queried before any
    // contiguous conversion can allocate another copy.
    check(
        unsafe { (sample.table().total_length)(sample.raw(), &mut total) },
        "GetTotalLength",
    )?;
    Ok(total as usize)
}

fn with_packet<T>(
    sample: &Com<Sample>,
    stride: usize,
    consume: impl FnOnce(&[u8]) -> Result<T, String>,
) -> Result<T, String> {
    with_small_packet(sample, packet_total(sample)?, stride, consume)
}

fn with_small_packet<T>(
    sample: &Com<Sample>,
    total: usize,
    stride: usize,
    consume: impl FnOnce(&[u8]) -> Result<T, String>,
) -> Result<T, String> {
    if total == 0 || total > MAX_PACKET || total % stride != 0 {
        return Err("Media Foundation · недопустимый размер PCM-пакета".into());
    }
    // SAFETY: ConvertToContiguousBuffer returns one owned IMFMediaBuffer.
    let buffer = unsafe {
        receive::<Buffer>("ConvertToContiguousBuffer", |out| {
            (sample.table().contiguous)(sample.raw(), out)
        })
    }?;
    let mut data = ptr::null_mut();
    let mut capacity = 0;
    let mut current = 0;
    // SAFETY: valid buffer and writable out parameters.
    check(
        unsafe { (buffer.table().lock)(buffer.raw(), &mut data, &mut capacity, &mut current) },
        "Lock",
    )?;
    let lock = Locked {
        buffer: &buffer,
        active: true,
    };
    if data.is_null() || current as usize != total || current > capacity {
        return Err("Media Foundation · неверный PCM-буфер".into());
    }
    // SAFETY: the validated lock owns the current byte range until Unlock.
    let bytes = unsafe { std::slice::from_raw_parts(data, current as usize) };
    let result = consume(bytes)?;
    lock.finish()?;
    Ok(result)
}

const BAD_PACKET: &str = "Media Foundation · недопустимый размер PCM-пакета";
const BAD_BUFFER: &str = "Media Foundation · неверный PCM-буфер";

/// Pure bounded byte cursor. Individual IMFMediaBuffers can divide an
/// interleaved frame; only the complete sample and returned block must align.
struct PacketPosition {
    index: usize,
    offset: usize,
    remaining: usize,
    stride: usize,
}

impl PacketPosition {
    fn new(total: usize, stride: usize, lengths: &[usize]) -> Result<Self, String> {
        if !matches!(stride, 4 | 8)
            || total <= MAX_PACKET
            || total > MAX_NATIVE_PACKET
            || total % stride != 0
            || lengths.is_empty()
            || lengths.len() > MAX_PACKET_BUFFERS as usize
            || lengths
                .iter()
                .try_fold(0usize, |sum, n| sum.checked_add(*n))
                != Some(total)
        {
            return Err(BAD_PACKET.into());
        }
        Ok(Self {
            index: 0,
            offset: 0,
            remaining: total,
            stride,
        })
    }

    fn read(
        &mut self,
        lengths: &[usize],
        dst: &mut [u8],
        stop: &AtomicBool,
        mut copy: impl FnMut(usize, usize, &mut [u8]) -> Result<(), String>,
    ) -> Result<usize, String> {
        cancelled(stop)?;
        if dst.is_empty() || dst.len() % self.stride != 0 || dst.len() > MAX_BLOCK * self.stride {
            return Err(BAD_PACKET.into());
        }
        let goal = dst.len().min(self.remaining);
        let mut written = 0;
        while written < goal {
            cancelled(stop)?;
            let length = *lengths.get(self.index).ok_or(BAD_BUFFER)?;
            if self.offset > length {
                return Err(BAD_BUFFER.into());
            }
            if self.offset == length {
                self.index += 1;
                self.offset = 0;
                continue;
            }
            let count = (length - self.offset).min(goal - written);
            copy(self.index, self.offset, &mut dst[written..written + count])?;
            self.offset += count;
            written += count;
            self.remaining -= count;
        }
        cancelled(stop)?;
        Ok(written)
    }
}

/// Read an oversized source-rate float sample directly from its existing
/// IMFMediaBuffers. No ConvertToContiguousBuffer, whole-packet Vec, or raw
/// slice spanning an oversized buffer: each Lock exposes only a small copy.
struct LargePacket {
    buffers: Vec<Com<Buffer>>,
    lengths: Vec<usize>,
    position: PacketPosition,
    total: usize,
    blocks: usize,
    max_block: usize,
    diagnostic: bool,
}

impl LargePacket {
    fn open(
        sample: &Com<Sample>,
        total: usize,
        stride: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        cancelled(stop)?;
        if !matches!(stride, 4 | 8)
            || total <= MAX_PACKET
            || total > MAX_NATIVE_PACKET
            || total % stride != 0
        {
            return Err(BAD_PACKET.into());
        }
        let mut count = 0;
        // SAFETY: live SDK IMFSample, writable DWORD.
        check(
            unsafe { (sample.table().buffer_count)(sample.raw(), &mut count) },
            "GetBufferCount",
        )?;
        if count == 0 || count > MAX_PACKET_BUFFERS {
            return Err(BAD_PACKET.into());
        }
        let mut buffers = Vec::new();
        let mut lengths = Vec::new();
        buffers
            .try_reserve_exact(count as usize)
            .map_err(|_| BAD_BUFFER)?;
        lengths
            .try_reserve_exact(count as usize)
            .map_err(|_| BAD_BUFFER)?;
        for index in 0..count {
            cancelled(stop)?;
            // SAFETY: SDK returns a reference-counted IMFMediaBuffer.
            let buffer = unsafe {
                receive::<Buffer>("GetBufferByIndex", |out| {
                    (sample.table().get_by_index)(sample.raw(), index, out)
                })
            }?;
            let mut current = 0;
            let mut maximum = 0;
            // SAFETY: live owned IMFMediaBuffer, writable DWORDs.
            check(
                unsafe { (buffer.table().get_current)(buffer.raw(), &mut current) },
                "GetCurrentLength",
            )?;
            check(
                unsafe { (buffer.table().get_max)(buffer.raw(), &mut maximum) },
                "GetMaxLength",
            )?;
            if current > maximum {
                return Err(BAD_BUFFER.into());
            }
            lengths.push(current as usize);
            buffers.push(buffer);
        }
        let position = PacketPosition::new(total, stride, &lengths)?;
        cancelled(stop)?;
        let diagnostic = std::env::var_os("PIANINO_MF_PACKET_DIAGNOSTIC").is_some_and(|v| v == "1");
        if diagnostic {
            eprintln!(
                "mf-large-packet:total={total};stride={stride};buffers={count};frames={}",
                total / stride
            );
        }
        Ok(Self {
            buffers,
            lengths,
            position,
            total,
            blocks: 0,
            max_block: 0,
            diagnostic,
        })
    }

    fn read(&mut self, dst: &mut [u8], stop: &AtomicBool) -> Result<usize, String> {
        let buffers = &self.buffers;
        let lengths = &self.lengths;
        let count = self
            .position
            .read(lengths, dst, stop, |index, offset, out| {
                let buffer = buffers.get(index).ok_or(BAD_BUFFER)?;
                let mut data = ptr::null_mut();
                let mut capacity = 0;
                let mut current = 0;
                // SAFETY: live owned buffer and writable SDK lock outputs.
                check(
                    unsafe {
                        (buffer.table().lock)(buffer.raw(), &mut data, &mut capacity, &mut current)
                    },
                    "Lock",
                )?;
                let lock = Locked {
                    buffer,
                    active: true,
                };
                if data.is_null()
                    || current as usize != lengths[index]
                    || current > capacity
                    || offset
                        .checked_add(out.len())
                        .is_none_or(|end| end > current as usize)
                {
                    return Err(BAD_BUFFER.into());
                }
                // SAFETY: only this validated, bounded sub-range is exposed while locked.
                let bytes = unsafe { std::slice::from_raw_parts(data.add(offset), out.len()) };
                out.copy_from_slice(bytes);
                lock.finish()?;
                Ok(())
            })?;
        if count != 0 {
            self.blocks += 1;
            self.max_block = self.max_block.max(count);
        }
        if self.done() && self.diagnostic {
            eprintln!(
                "mf-large-packet-complete:total={};blocks={};max_block={}",
                self.total, self.blocks, self.max_block
            );
        }
        Ok(count)
    }

    fn done(&self) -> bool {
        self.position.remaining == 0
    }
}

fn copy_packet(sample: &Com<Sample>, pending: &mut Vec<i16>) -> Result<(), String> {
    with_packet(sample, 2, |bytes| {
        pending.clear();
        pending
            .try_reserve_exact(bytes.len() / 2)
            .map_err(|_| "Недостаточно памяти для PCM-пакета")?;
        pending.extend(
            bytes
                .chunks_exact(2)
                .map(|p| i16::from_le_bytes([p[0], p[1]])),
        );
        Ok(())
    })
}

/// A sequential decoder, without audio routing. The worker may reopen it
/// for an exact scan/restart. No claim about fast compressed seeking yet.
pub struct MediaReader {
    reader: Com<Reader>,
    runtime: Runtime,
    pending: Vec<i16>,
    cursor: usize,
    frames: u64,
    eos: bool,
    failed: bool,
}

impl MediaReader {
    pub fn open(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        cancelled(stop)?;
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            || !path.is_absolute()
            || !path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ["mp3", "flac", "ogg", "wav"]
                        .iter()
                        .any(|kind| ext.eq_ignore_ascii_case(kind))
                })
            || !path.metadata().is_ok_and(|m| m.is_file() && m.len() != 0)
        {
            return Err("Выберите непустой локальный аудиофайл.".into());
        }
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err("Недопустимый путь аудиофайла.".into());
        }
        wide.push(0);
        let runtime = Runtime::open()?;
        // SAFETY: absolute local filename, no source-reader callback.
        let reader = unsafe {
            receive::<Reader>("MFCreateSourceReaderFromURL", |out| {
                (runtime.create_reader)(wide.as_ptr(), ptr::null_mut(), out)
            })
        }?;
        // Ignore all non-audio streams, including embedded cover art.
        // SAFETY: valid source-reader interface, BOOL is a 32-bit integer.
        check(
            unsafe { (reader.table().set_selection)(reader.raw(), ALL_STREAMS, 0) },
            "Disable other streams",
        )?;
        check(
            unsafe { (reader.table().set_selection)(reader.raw(), AUDIO, 1) },
            "Select audio stream",
        )?;
        // SAFETY: create one owned IMFMediaType, using its IUnknown prefix.
        let media =
            unsafe { receive::<Unknown>("MFCreateMediaType", |out| (runtime.create_type)(out)) }?;
        // SAFETY: SOURCE is the same packed PCM WAVEFORMATEX as WASAPI.
        check(
            unsafe {
                (runtime.init_wave)(media.raw(), &SOURCE, std::mem::size_of::<Wave>() as u32)
            },
            "MFInitMediaTypeFromWaveFormatEx",
        )?;
        check(
            unsafe { (reader.table().set_type)(reader.raw(), AUDIO, ptr::null_mut(), media.raw()) },
            "SetCurrentMediaType",
        )?;
        runtime.verify_type(&reader)?;
        cancelled(stop)?;
        Ok(Self {
            reader,
            runtime,
            pending: Vec::new(),
            cursor: 0,
            frames: 0,
            eos: false,
            failed: false,
        })
    }

    pub fn position(&self) -> u64 {
        self.frames
    }

    fn next_packet(&mut self, stop: &AtomicBool) -> Result<(), String> {
        self.pending.clear();
        self.cursor = 0;
        // Source Reader may report metadata-only events. Bound retries.
        for _ in 0..64 {
            cancelled(stop)?;
            let mut flags = 0;
            let mut index = 0;
            let mut timestamp = 0;
            let mut raw = ptr::null_mut();
            // SAFETY: synchronous ReadSample, all out parameters valid.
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
                return Err(format!(
                    "Media Foundation · разрыв или смена потока (0x{flags:08X})"
                ));
            }
            if flags & TYPE_CHANGED != 0 {
                self.runtime.verify_type(&self.reader)?;
            }
            self.eos = flags & EOS != 0;
            if let Some(sample) = sample {
                copy_packet(&sample, &mut self.pending)?;
                return Ok(());
            }
            if self.eos {
                return Ok(());
            }
        }
        Err("Media Foundation · нет PCM-данных после 64 событий".into())
    }

    fn fill(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        let mut written = 0;
        while written < dst.len() {
            cancelled(stop)?;
            if self.cursor == self.pending.len() {
                if self.eos {
                    break;
                }
                self.next_packet(stop)?;
                if self.pending.is_empty() {
                    break;
                }
            }
            let n = (dst.len() - written).min(self.pending.len() - self.cursor);
            dst[written..written + n].copy_from_slice(&self.pending[self.cursor..self.cursor + n]);
            self.cursor += n;
            written += n;
        }
        cancelled(stop)?;
        self.frames = self
            .frames
            .checked_add(written as u64)
            .ok_or("Переполнение позиции вокала")?;
        Ok(written)
    }

    /// Fill at most 4096 mono PCM16 frames; 0 for a drained stream.
    /// An error clears the destination and poisons this decoder. Reopen
    /// explicitly, never return a partially valid block to the caller.
    pub fn read_frames(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(0);
        if self.failed || dst.is_empty() || dst.len() > MAX_BLOCK {
            return Err("Недопустимый запрос PCM или закрытый декодер.".into());
        }
        let result = self.fill(dst, stop);
        if result.is_err() {
            self.failed = true;
            self.pending.clear();
            dst.fill(0);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn oversized_packet_crosses_unaligned_buffers_in_bounded_blocks() {
        let total = MAX_PACKET + MAX_BLOCK * 8 + 16;
        let data = (0..total).map(|i| (i % 251) as u8).collect::<Vec<_>>();
        let lengths = [3, 0, MAX_PACKET - 5, total - (MAX_PACKET - 2)];
        let mut offsets = [0; 4];
        for i in 1..offsets.len() {
            offsets[i] = offsets[i - 1] + lengths[i - 1];
        }
        let stop = AtomicBool::new(false);
        let mut cursor = PacketPosition::new(total, 8, &lengths).unwrap();
        let mut result = Vec::new();
        let mut block = [0u8; MAX_BLOCK * 8];
        while cursor.remaining != 0 {
            let got = cursor
                .read(&lengths, &mut block, &stop, |i, offset, out| {
                    assert!(out.len() <= MAX_BLOCK * 8);
                    let start = offsets[i] + offset;
                    assert!(offset + out.len() <= lengths[i]);
                    out.copy_from_slice(&data[start..start + out.len()]);
                    Ok(())
                })
                .unwrap();
            assert!(got > 0 && got % 8 == 0 && got <= block.len());
            result.extend_from_slice(&block[..got]);
        }
        assert_eq!(result, data);
        assert_eq!(
            cursor
                .read(&lengths, &mut block, &stop, |_, _, _| panic!(
                    "Already drained"
                ))
                .unwrap(),
            0
        );
    }

    #[test]
    fn oversized_packet_refuses_invalid_geometry_and_observes_cancellation() {
        let total = MAX_PACKET + 8;
        for (size, stride, lengths) in [
            (0, 8, vec![0]),
            (MAX_PACKET + 1, 8, vec![MAX_PACKET + 1]),
            (MAX_NATIVE_PACKET + 8, 8, vec![MAX_NATIVE_PACKET + 8]),
            (total, 2, vec![total]),
            (total, 8, vec![total - 1]),
            (total, 8, vec![usize::MAX, 1]),
            (total, 8, vec![]),
            (total, 8, vec![0; MAX_PACKET_BUFFERS as usize + 1]),
        ] {
            assert!(PacketPosition::new(size, stride, &lengths).is_err());
        }
        let stop = AtomicBool::new(false);
        let lengths = [5, total - 5];
        let mut cursor = PacketPosition::new(total, 8, &lengths).unwrap();
        let mut block = [0; MAX_BLOCK * 8];
        let mut calls = 0;
        assert!(
            cursor
                .read(&lengths, &mut block, &stop, |_, _, out| {
                    calls += 1;
                    out.fill(42);
                    stop.store(true, Ordering::Release);
                    Ok(())
                })
                .is_err()
        );
        assert_eq!(calls, 1);
        assert!(
            cursor
                .read(&lengths, &mut block, &stop, |_, _, _| panic!(
                    "Cancelled copy"
                ))
                .is_err()
        );
        let stop = AtomicBool::new(false);
        let mut cursor = PacketPosition::new(total, 8, &lengths).unwrap();
        assert!(
            cursor
                .read(&lengths, &mut [0; 7], &stop, |_, _, _| panic!(
                    "Unaligned block"
                ))
                .is_err()
        );
        assert!(
            cursor
                .read(
                    &lengths,
                    &mut vec![0; MAX_BLOCK * 8 + 8],
                    &stop,
                    |_, _, _| panic!("Oversized block")
                )
                .is_err()
        );
    }

    #[test]
    fn sdk_vtable_slots_are_exact() {
        let slot = size_of::<Object>();
        assert_eq!(offset_of!(Reader, set_selection), 4 * slot);
        assert_eq!(offset_of!(Reader, get_type), 6 * slot);
        assert_eq!(offset_of!(Reader, set_type), 7 * slot);
        assert_eq!(offset_of!(Reader, read), 9 * slot);
        assert_eq!(offset_of!(Sample, contiguous), 41 * slot);
        assert_eq!(offset_of!(Sample, buffer_count), 39 * slot);
        assert_eq!(offset_of!(Sample, get_by_index), 40 * slot);
        assert_eq!(offset_of!(Sample, total_length), 45 * slot);
        assert_eq!(offset_of!(Buffer, lock), 3 * slot);
        assert_eq!(offset_of!(Buffer, unlock), 4 * slot);
        assert_eq!(offset_of!(Buffer, get_current), 5 * slot);
        assert_eq!(offset_of!(Buffer, get_max), 7 * slot);
    }

    #[test]
    fn negotiated_format_must_match_the_pcm_contract() {
        let mut wave = [0; 18];
        wave[0..2].copy_from_slice(&1u16.to_le_bytes());
        wave[2..4].copy_from_slice(&1u16.to_le_bytes());
        wave[4..8].copy_from_slice(&44_100u32.to_le_bytes());
        wave[8..12].copy_from_slice(&88_200u32.to_le_bytes());
        wave[12..14].copy_from_slice(&2u16.to_le_bytes());
        wave[14..16].copy_from_slice(&16u16.to_le_bytes());
        assert!(validate_wave(&wave).is_ok());
        wave[2] = 2;
        assert!(validate_wave(&wave).is_err());
        assert!(validate_wave(&wave[..10]).is_err());
    }

    #[test]
    fn real_synthetic_mp3_stream_is_bounded_and_cancellable() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/p09/synthetic.mp3"
        ));
        let stop = AtomicBool::new(false);
        let mut reader = match MediaReader::open(path, &stop) {
            Ok(reader) => reader,
            Err(error) if error.contains("системная библиотека недоступна") =>
            {
                eprintln!("P09_MEDIA_PROBE=UNAVAILABLE {error}");
                return;
            }
            Err(error) => panic!("{error}"),
        };
        let mut block = [0; 137];
        let mut frames = 0;
        let mut nonzero = false;
        loop {
            let n = reader.read_frames(&mut block, &stop).unwrap();
            if n == 0 {
                break;
            }
            nonzero |= block[..n].iter().any(|&x| x != 0);
            frames += n;
            assert!(frames < 44_100);
            assert_eq!(reader.position(), frames as u64);
        }
        assert!(frames >= 4000 && nonzero);
        assert_eq!(reader.read_frames(&mut block, &stop).unwrap(), 0);
        let mut reader = MediaReader::open(path, &stop).unwrap();
        stop.store(true, Ordering::Release);
        block.fill(123);
        assert!(reader.read_frames(&mut block, &stop).is_err());
        assert_eq!(block, [0; 137]);
        assert_eq!(reader.position(), 0);
        eprintln!("P09_MEDIA_PROBE=DECODED frames={frames}");
    }
}
