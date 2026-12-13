//! CF_UNICODETEXT for notation and read-only CF_DIB for explicit cover selection.
//! No application references, text pointers or clipboard handles cross threads.
use super::Handle;
use crate::notes::pad::MAX_BYTES;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const EMPTY: &str = "В буфере обмена нет текста";
const BUSY: &str = "Буфер обмена занят. Повторите попытку";
const INVALID: &str = "Повреждённый текст в буфере обмена";
const TOO_LONG: &str = "Текст превышает 2 000 000 байт UTF-8";
const WRITE: &str = "Не удалось записать текст в буфер обмена";
const TIMEOUT: &str = "Буфер обмена не отвечает. Повторите попытку";

fn encode(text: &str) -> Result<Vec<u16>, &'static str> {
    if text.is_empty() {
        return Err("Сначала выделите текст");
    }
    if text.len() > MAX_BYTES {
        return Err(TOO_LONG);
    }
    if text.contains('\0') {
        return Err("Не удалось скопировать текст с нулевым символом");
    }
    Ok(text.encode_utf16().chain([0]).collect())
}

fn allocation_units(bytes: usize) -> Result<usize, &'static str> {
    // GlobalSize may include allocator padding. Even an ASCII document
    // exactly at the byte limit still needs a terminating UTF-16 NUL.
    if bytes == 0 || !bytes.is_multiple_of(2) {
        return Err(INVALID);
    }
    if bytes > ((MAX_BYTES + 1) * 2).next_multiple_of(4096) {
        return Err(TOO_LONG);
    }
    Ok(bytes / 2)
}

fn decode(data: &[u16]) -> Result<String, &'static str> {
    let end = data.iter().position(|&n| n == 0).ok_or(INVALID)?;
    if end > MAX_BYTES {
        return Err(TOO_LONG);
    }
    if data[end + 1..].iter().any(|&n| n != 0) {
        return Err(INVALID);
    }
    if end == 0 {
        return Err(EMPTY);
    }
    let mut text = String::with_capacity(end);
    for item in char::decode_utf16(data[..end].iter().copied()) {
        let c = item.map_err(|_| INVALID)?;
        if text.len() + c.len_utf8() > MAX_BYTES {
            return Err(TOO_LONG);
        }
        text.push(c);
    }
    Ok(text)
}

const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 2;
const GMEM_ZEROINIT: u32 = 0x40;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
    fn GlobalSize(h: Handle) -> usize;
    fn GlobalLock(h: Handle) -> *mut u8;
    fn GlobalUnlock(h: Handle) -> i32;
    fn GlobalFree(h: Handle) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(hwnd: Handle) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, memory: Handle) -> Handle;
    fn GetClipboardData(format: u32) -> Handle;
    fn IsClipboardFormatAvailable(format: u32) -> i32;
}

struct Clipboard;
impl Clipboard {
    fn open(hwnd: Handle) -> Result<Self, &'static str> {
        // SAFETY: the window handle is opaque. Never empty the clipboard
        // without a real owner. A busy clipboard fails immediately.
        if hwnd == 0 || unsafe { OpenClipboard(hwnd) } == 0 {
            return Err(BUSY);
        }
        Ok(Self)
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: paired with this thread's successful OpenClipboard.
        unsafe {
            CloseClipboard();
        }
    }
}

struct OwnedMemory(Handle);
impl Drop for OwnedMemory {
    fn drop(&mut self) {
        // SAFETY: only blocks still owned by this process reach this drop.
        unsafe {
            GlobalFree(self.0);
        }
    }
}

pub(super) fn copy(hwnd: Handle, text: &str) -> Result<(), &'static str> {
    let units = encode(text)?;
    let bytes = std::mem::size_of_val(units.as_slice());
    // SAFETY: bounded allocation, including a terminator. The locked
    // destination and the source vector are disjoint and both span bytes.
    let block = unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes);
        if handle == 0 {
            return Err(WRITE);
        }
        let block = OwnedMemory(handle);
        let dest = GlobalLock(handle);
        if dest.is_null() {
            return Err(WRITE);
        }
        std::ptr::copy_nonoverlapping(units.as_ptr().cast::<u8>(), dest, bytes);
        GlobalUnlock(handle);
        block
    };
    // Prepare everything before opening or clearing the user's clipboard.
    let _opened = Clipboard::open(hwnd)?;
    // SAFETY: the calling thread holds the clipboard and the movable block
    // is unlocked. Ownership transfers only on a successful SetClipboardData.
    if unsafe { EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT, block.0) == 0 } {
        return Err(WRITE);
    }
    std::mem::forget(block);
    Ok(())
}

fn snapshot(hwnd: Handle) -> Result<Vec<u16>, &'static str> {
    let _opened = Clipboard::open(hwnd)?;
    // SAFETY: access to this borrowed block is restricted to the open
    // clipboard. GlobalSize bounds the copy. Unlock before CloseClipboard
    // and never free memory owned by Windows. No pointer escapes the lock.
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return Err(EMPTY);
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle == 0 {
            return Err(INVALID);
        }
        let count = allocation_units(GlobalSize(handle))?;
        let mut units = vec![0u16; count];
        let src = GlobalLock(handle);
        if src.is_null() {
            return Err(INVALID);
        }
        std::ptr::copy_nonoverlapping(src, units.as_mut_ptr().cast::<u8>(), count * 2);
        GlobalUnlock(handle);
        Ok(units)
    }
}

// A foreign owner may use delayed rendering, making GetClipboardData block.
// Only one reader can be outstanding, even if the user retries after timeout.
// A late response cannot touch the editor or initiate a clipboard write.
const WAIT: Duration = Duration::from_millis(300);
static READING: AtomicBool = AtomicBool::new(false);
struct Reading;
impl Drop for Reading {
    fn drop(&mut self) {
        READING.store(false, Ordering::Release);
    }
}

fn read_clipboard<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Result<T, &'static str> {
    let started = Instant::now();
    if READING.swap(true, Ordering::Acquire) {
        return Err(BUSY);
    }
    let guard = Reading;
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            if started.elapsed() >= WAIT {
                return;
            }
            let result = task();
            drop(guard);
            let _ = tx.send(result);
        })
        .map_err(|_| BUSY)?;
    rx.recv_timeout(WAIT).map_err(|_| TIMEOUT)?
}

pub(super) fn paste(hwnd: Handle) -> Result<String, &'static str> {
    read_clipboard(move || snapshot(hwnd).and_then(|raw| decode(&raw)))
}

const CF_DIB: u32 = 8;
const BAD_PICTURE: &str = "Не удалось прочитать изображение из буфера обмена.";
const LARGE_PICTURE: &str = "Изображение в буфере превышает 16 МиБ или 40 млн пикселей.";
const MAX_PICTURE: usize = 16 * 1024 * 1024;

// CF_DIB contains a packed BITMAPINFOHEADER and no BITMAPFILEHEADER.
// Validate the palette, optional RGB masks and every padded scanline.
// Never pass trailing allocator bytes or linked profiles to the decoder.
pub(super) fn bitmap(dib: &[u8]) -> Result<Vec<u8>, &'static str> {
    if dib.len() < 40 {
        return Err(BAD_PICTURE);
    }
    let dword = |n: usize| u32::from_le_bytes(dib[n..n + 4].try_into().unwrap());
    let word = |n: usize| u16::from_le_bytes([dib[n], dib[n + 1]]);
    let w = dword(4);
    let h = (dword(8) as i32).unsigned_abs();
    let bits = word(14);
    if dword(0) != 40
        || word(12) != 1
        || w == 0
        || h == 0
        || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32)
    {
        return Err(BAD_PICTURE);
    }
    if crate::bundle::image::dimensions(w, h).is_none() {
        return Err(LARGE_PICTURE);
    }
    let masks = match dword(16) {
        0 => 0,
        3 if matches!(bits, 16 | 32) => 12,
        _ => return Err(BAD_PICTURE),
    };
    let colors = match dword(32) {
        0 if bits <= 8 => 1u32 << bits,
        n if n <= 1u32 << bits.min(16) => n,
        _ => return Err(BAD_PICTURE),
    };
    let start = 40 + masks + colors as usize * 4;
    let scanline = (u64::from(w) * u64::from(bits)).div_ceil(32) * 4;
    let size = scanline * u64::from(h);
    if size + start as u64 + 14 > MAX_PICTURE as u64 {
        return Err(LARGE_PICTURE);
    }
    if dword(20) != 0 && u64::from(dword(20)) != size {
        return Err(BAD_PICTURE);
    }
    let data = dib.get(..start + size as usize).ok_or(BAD_PICTURE)?;
    let len = data.len() + 14;
    let mut bytes = Vec::with_capacity(len);
    bytes.extend(b"BM");
    bytes.extend((len as u32).to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend(((start + 14) as u32).to_le_bytes());
    bytes.extend(data);
    Ok(bytes)
}

pub(super) fn image(hwnd: Handle) -> Result<Vec<u8>, String> {
    read_clipboard(move || {
        let _opened = Clipboard::open(hwnd)?;
        // SAFETY: the system owns the CF_DIB block for the lifetime of this
        // clipboard lock. The returned BMP has its own allocation. Copy only
        // the validated bytes, release the lock and never free or modify it.
        unsafe {
            if IsClipboardFormatAvailable(CF_DIB) == 0 {
                return Err("В буфере обмена нет изображения.");
            }
            let handle = GetClipboardData(CF_DIB);
            if handle == 0 {
                return Err(BAD_PICTURE);
            }
            let n = GlobalSize(handle);
            if n > MAX_PICTURE {
                return Err(LARGE_PICTURE);
            }
            let ptr = GlobalLock(handle);
            if ptr.is_null() {
                return Err(BAD_PICTURE);
            }
            let result = bitmap(std::slice::from_raw_parts(ptr, n));
            GlobalUnlock(handle);
            result
        }
    })
    .map_err(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_endings_and_surrogates_roundtrip_without_normalization() {
        let text = "До\r\nРе\nми\u{301}\r👩🏽‍🎤\n🇷🇺";
        let mut data = encode(text).unwrap();
        assert_eq!(data.last(), Some(&0));
        assert_eq!(data.len(), text.encode_utf16().count() + 1);
        data.extend([0; 8]);
        assert_eq!(decode(&data).unwrap(), text);
    }

    #[test]
    fn reject_unterminated_empty_split_or_invalid_unicode() {
        assert!(encode("").is_err());
        assert!(encode("q\0e").is_err());
        assert_eq!(decode(&[0]), Err(EMPTY));
        for data in [
            &[][..],
            &[0x71],
            &[0x71, 0, 0x65, 0],
            &[0xdc00, 0],
            &[0xd800, 0],
            &[0xd800, 0x71, 0],
        ] {
            assert_eq!(decode(data), Err(INVALID));
        }
        assert_eq!(allocation_units(0), Err(INVALID));
        assert_eq!(allocation_units(3), Err(INVALID));
        assert_eq!(allocation_units(usize::MAX - 1), Err(TOO_LONG));
    }

    #[test]
    fn enforce_utf8_limit_even_when_the_utf16_block_is_smaller() {
        let text = "q".repeat(MAX_BYTES);
        let data = encode(&text).unwrap();
        assert_eq!(allocation_units(data.len() * 2), Ok(data.len()));
        assert_eq!(decode(&data).unwrap(), text);
        assert_eq!(encode(&(text + "q")), Err(TOO_LONG));
        let mut units = vec![0x97f3; MAX_BYTES / 3 + 1];
        units.push(0);
        assert_eq!(decode(&units), Err(TOO_LONG));
    }

    fn header(bits: u16, height: i32) -> Vec<u8> {
        let mut d = vec![0; 40];
        d[0] = 40;
        d[4] = 2;
        d[8..12].copy_from_slice(&height.to_le_bytes());
        d[12] = 1;
        d[14..16].copy_from_slice(&bits.to_le_bytes());
        d
    }
    #[test]
    fn clipboard_dib_checks_dimensions_palette_stride_masks_and_padding() {
        for (bpp, masks, palette, stride) in [
            (1, 0, 8, 4),
            (4, 0, 64, 4),
            (8, 0, 1024, 4),
            (16, 12, 0, 4),
            (24, 0, 0, 8),
            (32, 0, 0, 8),
        ] {
            for height in [-3, 3] {
                let mut d = header(bpp, height);
                if masks > 0 {
                    d[16] = 3;
                }
                d.resize(40 + masks + palette + 3 * stride, 0);
                for n in 0..d.len() {
                    assert!(bitmap(&d[..n]).is_err());
                }
                let bytes = bitmap(&d).unwrap();
                assert_eq!(&bytes[0..2], b"BM");
                assert_eq!(
                    u32::from_le_bytes(bytes[2..6].try_into().unwrap()) as usize,
                    bytes.len()
                );
                assert_eq!(
                    u32::from_le_bytes(bytes[10..14].try_into().unwrap()) as usize,
                    54 + masks + palette
                );
                assert_eq!(&bytes[14..], d);
                d.extend([255; 23]);
                assert_eq!(bitmap(&d).unwrap(), bytes);
            }
        }
    }

    #[test]
    fn clipboard_dib_rejects_oversize_and_unsupported_payloads_without_reading_the_clipboard() {
        let mut d = header(24, 1);
        d.extend([0; 8]);
        for (offset, value) in [
            (0, 124u32),
            (4, 0),
            (4, u32::MAX),
            (8, i32::MIN as u32),
            (8, 21_000_000),
            (12, 0),
            (16, 3),
            (16, 4),
            (16, 5),
            (20, 42),
            (32, u32::MAX),
        ] {
            let mut invalid = d.clone();
            invalid[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(bitmap(&invalid).is_err());
        }
        assert_eq!(bitmap(&header(32, 4_000_000)), Err(LARGE_PICTURE));
    }
}
