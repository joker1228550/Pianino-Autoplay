//! CF_UNICODETEXT only. Preserve the exact line endings of copied notation.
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

pub(super) fn paste(hwnd: Handle) -> Result<String, &'static str> {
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
            let result = snapshot(hwnd).and_then(|raw| decode(&raw));
            drop(guard);
            let _ = tx.send(result);
        })
        .map_err(|_| BUSY)?;
    rx.recv_timeout(WAIT).map_err(|_| TIMEOUT)?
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
}
