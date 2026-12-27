// Native regressions shared by the keyboard/preparation settings. Each is
// explicitly selected in an isolated Windows process. No music, audio device
// or user profile is needed; only owned HWNDs and their GDI fonts are used.
use super::*;

#[link(name = "user32")]
unsafe extern "system" {
    #[link_name = "IsWindow"]
    fn native_is_window(hwnd: Handle) -> i32;
    #[link_name = "IsWindowEnabled"]
    fn native_is_enabled(hwnd: Handle) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(object: Handle, bytes: i32, value: *mut std::ffi::c_void) -> i32;
}

type Subclass = extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: Handle, proc: Subclass, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(hwnd: Handle, proc: Subclass, id: usize) -> i32;
    fn DefSubclassProc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
}

fn font_bytes(font: Handle) -> i32 {
    let mut logfont = [0u32; 23];
    // LOGFONTW has 92 bytes and four-byte alignment. Querying the old handle
    // after deletion independently observes whether the font remains alive.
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
                wide("Settings lifetime owner").as_ptr(),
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
        close_all();
        unsafe { DestroyWindow(self.0) };
    }
}

fn current() -> (Handle, Handle) {
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        (panel.hwnd, panel.font)
    })
}

#[test]
#[ignore = "isolated native invocation owns real HWNDs and GDI fonts"]
fn forced_native_destruction_during_borrow_releases_font_and_reopens() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        open(owner.0, true).unwrap();
        let (hwnd, font) = current();
        assert_eq!(font_bytes(font), 92);
        assert_ne!(
            unsafe { native_is_enabled(owner.0) },
            0,
            "modeless owner changed"
        );
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            assert_eq!(held.as_ref().unwrap().hwnd, hwnd);
            // Win32 delivers WM_NCDESTROY synchronously to the real proc.
            // Previously its unconditional borrow_mut aborted this process.
            assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
            assert_eq!(unsafe { native_is_window(hwnd) }, 0);
            close_all();
            assert!(held.is_some());
            assert_eq!(font_bytes(font), 92);
        });
        close_all();
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert_eq!(font_bytes(font), 0, "retired panel font was not released");
        assert_ne!(unsafe { native_is_enabled(owner.0) }, 0);
        open(owner.0, true).unwrap();
        let (next, next_font) = current();
        // Ordinary close is deferred until the native callback unwinds.
        unsafe { SendMessageW(next, 0x10, 0, 0) };
        assert_ne!(unsafe { native_is_window(next) }, 0);
        close_all();
        assert_eq!(unsafe { native_is_window(next) }, 0);
        assert_eq!(font_bytes(next_font), 0);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
    })
    .join()
    .unwrap();
}

thread_local! {
    static UNADOPTED_FONT: Cell<Handle> = const { Cell::new(0) };
}

extern "system" fn destroy_during_font(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0x30 {
        UNADOPTED_FONT.set(wp);
        unsafe { DestroyWindow(panel) };
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_font, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native invocation owns real HWNDs and GDI fonts"]
fn native_destruction_during_layout_releases_the_unadopted_font() {
    let owner = Owner::new();
    open(owner.0, true).unwrap();
    let (hwnd, old_font) = current();
    assert_eq!(font_bytes(old_font), 92);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, MODE), destroy_during_font, 0x504e4c54, hwnd) },
        0
    );
    // The new font is allocated before a real child WM_SETFONT destroys
    // the panel. No stale generation may adopt it after that callback.
    layout(hwnd, owner.0);
    let new_font = UNADOPTED_FONT.get();
    assert_ne!(new_font, 0);
    assert_ne!(new_font, old_font);
    assert_eq!(unsafe { native_is_window(hwnd) }, 0);
    assert_eq!(font_bytes(new_font), 0, "unadopted layout font leaked");
    close_all();
    assert_eq!(font_bytes(old_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
}

#[test]
#[ignore = "isolated native invocation owns real HWNDs and GDI fonts"]
fn borrowed_dpi_retries_layout_before_repeated_close_releases_fonts() {
    let owner = Owner::new();
    for _ in 0..8 {
        open(owner.0, true).unwrap();
        let (hwnd, font) = current();
        assert_eq!(font_bytes(font), 92);
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            unsafe { SendMessageW(hwnd, 0x2e0, 144 | 144 << 16, 0) };
            assert_eq!(held.as_ref().unwrap().font, font);
            assert_eq!(font_bytes(font), 92);
            drain();
            assert_eq!(font_bytes(font), 92);
        });
        // The pending layout is retried by the same outer drain as the app.
        assert!(!dialog_message(&mut Msg::default()));
        let (_, current_font) = current();
        assert_ne!(current_font, font);
        assert_eq!(font_bytes(font), 0);
        assert_eq!(font_bytes(current_font), 92);
        close_all();
        assert_eq!(unsafe { native_is_window(hwnd) }, 0);
        assert_eq!(font_bytes(current_font), 0);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
    }
}

#[test]
#[ignore = "isolated native invocation owns real HWNDs and GDI fonts"]
fn close_and_reopen_during_update_wait_for_the_original_callback() {
    let owner = Owner::new();
    open(owner.0, true).unwrap();
    let (hwnd, font) = current();
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
        assert_eq!(held.as_ref().unwrap().hwnd, hwnd);
        assert_ne!(unsafe { native_is_window(hwnd) }, 0);
        // Reentrant public entry points may not run a deferred destruction
        // within the original update, nor rebind it to another generation.
        close_all();
        assert!(open(owner.0, true).is_err());
        assert!(!dialog_message(&mut Msg::default()));
        assert_ne!(unsafe { native_is_window(hwnd) }, 0);
        assert_eq!(font_bytes(font), 92);
        assert_ne!(unsafe { native_is_enabled(owner.0) }, 0);
    });
    drain();
    assert_eq!(unsafe { native_is_window(hwnd) }, 0);
    assert_eq!(font_bytes(font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    open(owner.0, true).unwrap();
    let (_, next_font) = current();
    assert_eq!(font_bytes(next_font), 92);
    close_all();
    assert_eq!(font_bytes(next_font), 0);
}
