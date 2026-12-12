//! Let the default IME show provisional text and candidates. A confirmed
//! GCS_RESULTSTR goes through the same single edit as a paste, never both
//! that edit and DefWindowProc's translated WM_IME_CHAR messages.
use super::{DefWindowProcW, Handle, Rect, canvas::Layout};
use crate::notes::{pad::MAX_BYTES, writing::Editor};
use std::mem::size_of_val;

pub(super) const START: u32 = 0x10d;
pub(super) const END: u32 = 0x10e;
pub(super) const UPDATE: u32 = 0x10f;
pub(super) const CHARACTER: u32 = 0x286;
pub(super) const LAYOUT_CHANGED: u32 = 0x51;
pub(super) const RESULT: isize = 0x0800;
const INVALID: &str = "Не удалось прочитать текст IME. Повторите ввод.";
const TOO_LONG: &str = "Введённый текст превышает 2 000 000 байт UTF-8.";

#[repr(C)]
struct Position {
    style: u32,
    point: [i32; 2],
    area: Rect,
}

#[repr(C)]
struct Candidate {
    index: u32,
    position: Position,
}

#[link(name = "imm32")]
unsafe extern "system" {
    fn ImmGetContext(window: Handle) -> Handle;
    fn ImmReleaseContext(window: Handle, context: Handle) -> i32;
    fn ImmGetCompositionStringW(context: Handle, what: u32, out: *mut u16, bytes: u32) -> i32;
    fn ImmSetCompositionWindow(context: Handle, form: *const Position) -> i32;
    fn ImmSetCandidateWindow(context: Handle, form: *const Candidate) -> i32;
}

struct Context {
    window: Handle,
    handle: Handle,
}
impl Context {
    fn acquire(window: Handle) -> Option<Self> {
        // SAFETY: this is the editor window on its owning GUI thread.
        let handle = unsafe { ImmGetContext(window) };
        if handle == 0 {
            None
        } else {
            Some(Self { window, handle })
        }
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: pair each successful acquisition with the same HWND.
        unsafe { ImmReleaseContext(self.window, self.handle) };
    }
}

pub(super) fn reset(e: &mut Editor) {
    e.composing = false;
    e.surrogate = None;
    e.suppress_scan = None;
    e.skip_enter = false;
    e.confirm = 0;
}

pub(super) fn place(hwnd: Handle, layout: &Layout, e: &Editor) {
    let Some(ctx) = Context::acquire(hwnd) else {
        return;
    };
    let (x, top, bottom) = layout.ime_anchor(e);
    let composition = Position {
        style: 2, // CFS_POINT, allow Windows to fit the popup to the screen.
        point: [x, top],
        area: Rect::default(),
    };
    let candidate = Candidate {
        index: 0,
        position: Position {
            style: 0x40, // CFS_CANDIDATEPOS
            point: [x, bottom],
            area: Rect::default(),
        },
    };
    // SAFETY: both Win32 structs contain only client-pixel coordinates.
    // Legacy IMEs can decline these hints and keep their own placement.
    unsafe {
        ImmSetCompositionWindow(ctx.handle, &composition);
        ImmSetCandidateWindow(ctx.handle, &candidate);
    }
}

// IMM32 lengths are bytes even for UTF-16 and exclude the terminator.
// An empty result must leave an existing selection intact.
fn read_result(mut read: impl FnMut(&mut [u16]) -> i32) -> Result<String, &'static str> {
    let bytes = usize::try_from(read(&mut [])).map_err(|_| INVALID)?;
    if bytes == 0 {
        return Ok(String::new());
    }
    if !bytes.is_multiple_of(2) {
        return Err(INVALID);
    }
    if bytes / 2 > MAX_BYTES {
        return Err(TOO_LONG);
    }
    let mut data = vec![0u16; bytes / 2];
    if read(&mut data) != bytes as i32 {
        return Err(INVALID);
    }
    let text = String::from_utf16(&data).map_err(|_| INVALID)?;
    if text.chars().any(char::is_control) {
        return Err(INVALID);
    }
    if text.len() > MAX_BYTES {
        return Err(TOO_LONG);
    }
    Ok(text)
}

pub(super) fn result(hwnd: Handle) -> Result<String, &'static str> {
    let ctx = Context::acquire(hwnd).ok_or(INVALID)?;
    read_result(|buffer| {
        let ptr = if buffer.is_empty() {
            std::ptr::null_mut()
        } else {
            buffer.as_mut_ptr()
        };
        // SAFETY: either a length query or a writable, bounded UTF-16 buffer.
        unsafe {
            ImmGetCompositionStringW(ctx.handle, RESULT as u32, ptr, size_of_val(buffer) as u32)
        }
    })
}

pub(super) fn remaining(hwnd: Handle, wp: usize, flags: isize) {
    // Some IMEs can commit a phrase and simultaneously begin the next.
    // Forward only GCS_COMP*, GCS_CURSORPOS and GCS_DELTASTART.
    let pending = flags & 0x1bf;
    if pending != 0 {
        // SAFETY: same window, message and character, with result bits removed.
        unsafe {
            DefWindowProcW(hwnd, UPDATE, wp, pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{Book, pad::Pad};
    use std::path::Path;

    fn read(units: &[u16]) -> Result<String, &'static str> {
        read_result(|buffer| {
            if !buffer.is_empty() {
                buffer.copy_from_slice(units)
            }
            size_of_val(units) as i32
        })
    }

    #[test]
    fn one_result_replaces_the_selection_in_one_step() {
        let phrase = "音楽 🎹 e\u{301} До";
        let result = read(&phrase.encode_utf16().collect::<Vec<_>>()).unwrap();
        let mut p = Pad::new("; мелодия\nt".into());
        p.select(16, 2);
        p.replace(&result).unwrap();
        assert_eq!(p.text(), format!("; {phrase}\nt"));
        assert!(p.undo());
        assert_eq!(p.selected(), "мелодия");
        assert_eq!(p.caret(), 2);
        assert!(!p.can_undo());
        assert!(p.redo());
        assert_eq!(p.text(), format!("; {phrase}\nt"));
    }

    #[test]
    fn check_both_counts_and_utf16_before_insertion() {
        assert_eq!(read(&[]).unwrap(), "");
        for bytes in [-2, -1, 1, 3] {
            assert_eq!(read_result(|_| bytes), Err(INVALID));
        }
        assert_eq!(read_result(|_| (MAX_BYTES * 2 + 2) as i32), Err(TOO_LONG));
        assert_eq!(
            read_result(|buf| if buf.is_empty() { 4 } else { 2 }),
            Err(INVALID)
        );
        for bad in [[0xd800, 0], [0x20, 0xdfb9], [0x41, 13], [0, 0]] {
            assert_eq!(read(&bad), Err(INVALID));
        }
        assert_eq!(read(&vec![0x97f3; MAX_BYTES / 3 + 1]), Err(TOO_LONG));
    }

    #[test]
    fn composition_follows_text_and_search_carets_at_multiple_scales() {
        let mut b = Book::read(
            Path::new("song.mid"),
            include_bytes!("../../../../fixtures/t10-chords.mid"),
        )
        .unwrap();
        b.open_text().unwrap();
        let e = b.text.as_mut().unwrap();
        e.pad = Pad::new("t\nu".repeat(50));
        for (w, h, dpi) in [(880, 520, 96), (1600, 1000, 144), (2560, 1440, 192)] {
            let l = Layout::new(w, h, dpi);
            let (left, top, cw, ch, cols, rows) = l.text_grid();
            e.pad.layout(cols, rows);
            e.pad.select(e.pad.text().len(), e.pad.text().len());
            let (x, y, below) = l.ime_anchor(e);
            assert!((x - (left + cw) * dpi as i32 / 96).abs() <= 1);
            assert!((y - (top + (rows as i32 - 1) * ch) * dpi as i32 / 96).abs() <= 1);
            assert!(below > y && below < h);
            e.find = true;
            let start = l.ime_anchor(e);
            e.pad.set_query("Финальный");
            let query = l.ime_anchor(e);
            assert!(start.0 < query.0 && query.0 < w);
            assert!(start.1 == query.1 && query.2 < y);
            e.find = false;
            e.pad.set_query("");
        }
    }
}
