//! Owned native controls; no MIDI source, output device or profile is written.
use super::*;

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindow(hwnd: Handle) -> i32;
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
    let mut value = [0u32; 23];
    unsafe {
        GetObjectW(
            font,
            std::mem::size_of_val(&value) as i32,
            value.as_mut_ptr().cast(),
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
                wide("MIDI import settings lifetime owner").as_ptr(),
                0x00cf0000,
                0,
                0,
                800,
                600,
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

fn opened(owner: Handle) -> (Handle, Handle) {
    open(owner, true).unwrap();
    let (hwnd, font) = PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        (panel.hwnd, panel.font)
    });
    unsafe { ShowWindow(hwnd, 0) };
    assert_eq!(font_bytes(font), 92);
    (hwnd, font)
}

#[test]
#[ignore = "isolated native invocation owns real HWNDs and GDI resources"]
fn native_midi_import_destroy_during_update_retains_font_until_outer_pump() {
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        eprintln!("PN_MIDI_IMPORT_DESTROY_DURING_UPDATE");
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(held.as_ref().unwrap().font, font);
        assert_eq!(font_bytes(font), 92);
        assert!(open(owner.0, true).is_err());
        assert!(!dialog_message(&mut Msg::default()));
        assert_eq!(font_bytes(font), 92);
    });
    assert!(!dialog_message(&mut Msg::default()));
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    let (_, next_font) = opened(owner.0);
    close_all();
    assert_eq!(font_bytes(next_font), 0);
}

#[test]
#[ignore = "isolated native invocation owns real HWNDs and GDI resources"]
fn native_midi_import_borrowed_dpi_retries_layout_and_repeated_close_releases_font() {
    let owner = Owner::new();
    for _ in 0..8 {
        let (hwnd, font) = opened(owner.0);
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            eprintln!("PN_MIDI_IMPORT_DEFERRED_DPI");
            unsafe { SendMessageW(hwnd, 0x2e0, 144 | 144 << 16, 0) };
            assert_eq!(held.as_ref().unwrap().font, font);
            assert_eq!(font_bytes(font), 92);
        });
        // A pending native layout must finish through the normal pump.
        assert!(!dialog_message(&mut Msg::default()));
        let current = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
        assert_eq!(font_bytes(font), 0);
        assert_eq!(font_bytes(current), 92);
        close_all();
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(font_bytes(current), 0);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
    }
}

thread_local! {
    static OBSERVED_FONT: Cell<Handle> = const { Cell::new(0) };
}

extern "system" fn destroy_on_font(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    parent: usize,
) -> isize {
    if msg == 0x30 {
        OBSERVED_FONT.set(wp as Handle);
        unsafe {
            RemoveWindowSubclass(hwnd, destroy_on_font, id);
            DestroyWindow(parent as Handle);
        }
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native invocation owns real HWNDs and GDI resources"]
fn native_midi_import_destroy_during_font_adoption_releases_unadopted_font() {
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let control = child(hwnd, controls()[0].id);
    assert_ne!(
        unsafe { SetWindowSubclass(control, destroy_on_font, 1, hwnd) },
        0
    );
    eprintln!("PN_MIDI_IMPORT_DESTROY_DURING_FONT_ADOPTION");
    layout(hwnd, owner.0);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    let unadopted = OBSERVED_FONT.get();
    assert_ne!(unadopted, 0);
    assert_ne!(unadopted, font);
    assert_eq!(font_bytes(unadopted), 0);
    assert!(!dialog_message(&mut Msg::default()));
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
}
