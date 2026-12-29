// Identical native callbacks for the playback and old-text timing panels.
// Each case runs in an isolated process on the pinned original and candidate.
use super::*;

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

fn font_bytes(font: Handle) -> usize {
    let mut logfont = [0u32; 23];
    unsafe { GetObjectW(font, 92, logfont.as_mut_ptr().cast()).max(0) as usize }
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
        modal_owner::drain();
        unsafe { DestroyWindow(self.0) };
    }
}

fn opened(owner: Handle) -> (Handle, Handle) {
    lifetime_open(owner).unwrap();
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert_eq!(panel.owner, owner);
        assert_eq!(unsafe { IsWindowEnabled(owner) }, 0);
        assert_eq!(font_bytes(panel.font), 92);
        (panel.hwnd, panel.font)
    })
}

thread_local! {
    // owner, old font, new font, DestroyWindow/live, owner enabled,
    // new font bytes in callback, old font bytes in callback.
    static OBSERVED: Cell<[usize; 7]> = const { Cell::new([0; 7]) };
}

extern "system" fn destroy_during_text(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0xc {
        let mut observed = OBSERVED.get();
        observed[3] = unsafe { DestroyWindow(panel) } as usize;
        // Real native destruction reenters while Panel::update borrows state.
        modal_owner::drain();
        observed[4] = unsafe { IsWindowEnabled(observed[0]) } as usize;
        observed[6] = font_bytes(observed[1]);
        OBSERVED.set(observed);
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_text, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_settings_destroy_during_update_keeps_owner_until_reap() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    OBSERVED.set([owner.0, font, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, CURRENT), destroy_during_text, 0x504e5354, hwnd) },
        0
    );
    eprintln!("PN_SETTINGS_UPDATE_DESTROY_BOUNDARY");
    PANEL.with(|slot| slot.borrow().as_ref().unwrap().update());
    let observed = OBSERVED.get();
    assert_eq!(observed[3], 1);
    assert_eq!(observed[4], 0, "owner restored inside a borrowed update");
    assert_eq!(observed[6], 92);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert!(PANEL.with(|slot| slot.borrow().is_some()));
    modal_owner::drain();
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    assert!(modal_owner::close_guard());
    let (next, next_font) = opened(owner.0);
    unsafe { SendMessageW(next, 0x10, 0, 0) };
    modal_owner::drain();
    assert_eq!(unsafe { IsWindow(next) }, 0);
    assert_eq!(font_bytes(next_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    eprintln!("PN_SETTINGS_UPDATE_REAP font=0 owner_enabled=1 reopen=1");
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
        let mut observed = OBSERVED.get();
        observed[2] = wp;
        observed[3] = unsafe { DestroyWindow(panel) } as usize;
        modal_owner::drain();
        observed[4] = unsafe { IsWindowEnabled(observed[0]) } as usize;
        observed[5] = font_bytes(wp);
        observed[6] = font_bytes(observed[1]);
        OBSERVED.set(observed);
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_font, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_settings_destroy_during_layout_retains_callback_fonts() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, old_font) = opened(owner.0);
    OBSERVED.set([owner.0, old_font, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, CURRENT), destroy_during_font, 0x504e5346, hwnd) },
        0
    );
    eprintln!("PN_SETTINGS_LAYOUT_DESTROY_BOUNDARY");
    layout(hwnd, owner.0);
    let observed = OBSERVED.get();
    let new_font = observed[2];
    assert_ne!(new_font, 0);
    assert_ne!(new_font, old_font);
    assert_eq!(observed[3], 1);
    assert_eq!(observed[5], 92, "PN_SETTINGS_FONT_RELEASED_IN_CALLBACK");
    assert_eq!(observed[4], 0, "owner restored inside layout callback");
    assert_eq!(observed[6], 92);
    assert_eq!(font_bytes(new_font), 0);
    assert_eq!(font_bytes(old_font), 92);
    modal_owner::drain();
    assert_eq!(font_bytes(old_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_SETTINGS_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1");
}

extern "system" fn close_during_font(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0x30 {
        let mut observed = OBSERVED.get();
        observed[2] = wp;
        unsafe { SendMessageW(panel, 0x10, 0, 0) };
        modal_owner::drain();
        observed[3] = unsafe { IsWindow(panel) } as usize;
        observed[4] = unsafe { IsWindowEnabled(observed[0]) } as usize;
        observed[5] = font_bytes(wp);
        observed[6] = font_bytes(observed[1]);
        OBSERVED.set(observed);
        // The original may already have destroyed this control. Return its
        // observation without calling another native procedure on a dead HWND.
        if observed[3] == 0 {
            return 0;
        }
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, close_during_font, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_settings_close_during_layout_waits_for_outer_drain() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, old_font) = opened(owner.0);
    OBSERVED.set([owner.0, old_font, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, CURRENT), close_during_font, 0x504e5343, hwnd) },
        0
    );
    eprintln!("PN_SETTINGS_LAYOUT_CLOSE_BOUNDARY");
    layout(hwnd, owner.0);
    let observed = OBSERVED.get();
    let new_font = observed[2];
    assert_eq!(observed[3], 1, "PN_SETTINGS_CLOSE_DRAINED_DURING_LAYOUT");
    assert_eq!(observed[4], 0);
    assert_eq!(observed[5], 92);
    assert_eq!(observed[6], 92);
    assert!(PANEL.with(|slot| slot.borrow().as_ref().is_some_and(|p| p.font == new_font)));
    assert_eq!(font_bytes(old_font), 0);
    assert_eq!(font_bytes(new_font), 92);
    modal_owner::drain();
    assert_eq!(font_bytes(new_font), 0);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_SETTINGS_CLOSE_REAP font_retained_until_destroy=1 owner_enabled=1");
}
