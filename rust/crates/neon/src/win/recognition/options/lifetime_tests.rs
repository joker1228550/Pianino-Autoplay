//! Real native dialog keyboard dispatch and lifetime boundaries. The same
//! tests attach to the preceding source without a production adapter. No
//! model, helper process, audio or recognition queue is opened.
use super::*;

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindow(hwnd: Handle) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetFocus() -> Handle;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(object: Handle, bytes: i32, value: *mut std::ffi::c_void) -> i32;
}

fn font_bytes(font: Handle) -> i32 {
    let mut logfont = [0u32; 23];
    unsafe {
        GetObjectW(
            font,
            std::mem::size_of_val(&logfont) as i32,
            logfont.as_mut_ptr().cast(),
        )
    }
}

struct Owner(Handle);
impl Owner {
    fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Recognition options lifetime owner").as_ptr(),
                0x00cf0000,
                0,
                0,
                400,
                300,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        Self(hwnd)
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        close();
        unsafe { DestroyWindow(self.0) };
    }
}

fn opened(owner: Handle) -> (Handle, Handle) {
    let draft = Options::BasicPitch(BasicPitch::default());
    open(owner, None, draft, None).unwrap();
    let (hwnd, font) = EDITOR.with(|slot| {
        let slot = slot.borrow();
        let editor = slot.as_ref().unwrap();
        assert_eq!(editor.draft, draft);
        (editor.hwnd, editor.font)
    });
    assert_ne!(font, 0);
    assert_eq!(font_bytes(font), 92);
    let edit = item(hwnd, THREADS);
    assert_ne!(edit, 0);
    unsafe { SetFocus(edit) };
    assert_eq!(unsafe { GetFocus() }, edit);
    (hwnd, font)
}

fn keyboard(hwnd: Handle, key: usize, scan: isize) -> Msg {
    Msg {
        hwnd: item(hwnd, THREADS),
        msg: 0x100,
        wp: key,
        lp: 1 | (scan << 16),
        ..Msg::default()
    }
}

fn outer() {
    assert!(!translate(&mut Msg::default()));
}

#[test]
#[ignore = "isolated actual Windows keyboard/lifetime fixture"]
fn native_options_escape_uses_dialog_translation_without_borrow_abort() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        let mut message = keyboard(hwnd, 27, 1);
        eprintln!("PN_OPTIONS_KEYBOARD_ESCAPE_BOUNDARY");
        assert!(translate(&mut message));
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        outer();
        assert!(EDITOR.with(|slot| slot.borrow().is_none()));
        assert_eq!(font_bytes(font), 0);
        assert_ne!(unsafe { IsWindow(owner.0) }, 0);
        let (next, next_font) = opened(owner.0);
        unsafe { SendMessageW(next, 0x10, 0, 0) };
        outer();
        assert_eq!(unsafe { IsWindow(next) }, 0);
        assert_eq!(font_bytes(next_font), 0);
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated actual Windows keyboard/lifetime fixture"]
fn native_options_enter_returns_validation_and_cancel_button_remains_usable() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        put(hwnd, THREADS, "2");
        let mut message = keyboard(hwnd, 13, 28);
        eprintln!("PN_OPTIONS_KEYBOARD_ENTER_BOUNDARY");
        assert!(translate(&mut message));
        assert_ne!(unsafe { IsWindow(hwnd) }, 0);
        // The fixture deliberately has no bound queue: Apply must return the
        // normal validation message and keep the draft available for Cancel.
        assert!(text(hwnd, STATUS).contains("Выбрана другая очередь"));
        assert_eq!(font_bytes(font), 92);
        EDITOR.with(|slot| {
            assert_eq!(
                slot.borrow().as_ref().unwrap().draft,
                Options::BasicPitch(BasicPitch::default())
            );
        });
        unsafe { SendMessageW(item(hwnd, CANCEL), 0xf5, 0, 0) };
        outer();
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert!(EDITOR.with(|slot| slot.borrow().is_none()));
        assert_eq!(font_bytes(font), 0);
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated actual Windows keyboard/lifetime fixture"]
fn native_options_close_during_paint_defers_font_release_until_borrow_ends() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        EDITOR.with(|slot| {
            let held = slot.borrow();
            eprintln!("PN_OPTIONS_LIFETIME_CLOSE_BOUNDARY");
            unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
            assert_eq!(held.as_ref().unwrap().font, font);
            assert_eq!(font_bytes(font), 92);
        });
        outer();
        assert!(EDITOR.with(|slot| slot.borrow().is_none()));
        assert_eq!(font_bytes(font), 0);
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated actual Windows keyboard/lifetime fixture"]
fn native_options_dpi_during_paint_preserves_font_until_outer_dispatch() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        let suggested = Rect::default();
        EDITOR.with(|slot| {
            let held = slot.borrow();
            eprintln!("PN_OPTIONS_LIFETIME_DPI_BOUNDARY");
            unsafe {
                SendMessageW(
                    hwnd,
                    0x2e0,
                    96 | (96 << 16),
                    (&suggested as *const Rect) as isize,
                )
            };
            assert_eq!(held.as_ref().unwrap().font, font);
            assert_eq!(font_bytes(font), 92);
        });
        outer();
        let current = EDITOR.with(|slot| slot.borrow().as_ref().unwrap().font);
        assert_eq!(font_bytes(current), 92);
        close();
        outer();
        assert_eq!(font_bytes(current), 0);
        assert!(EDITOR.with(|slot| slot.borrow().is_none()));
    })
    .join()
    .unwrap();
}
