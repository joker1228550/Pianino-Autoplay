//! Native regressions run unchanged on the pre-fix and candidate source.
//! Each ignored case uses its own test executable process so a former Win32
//! borrow abort cannot terminate the remaining evidence collection.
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

fn font_bytes(font: Handle) -> i32 {
    let mut logfont = [0u32; 23];
    // An independent GDI query checks the actual LOGFONTW allocation.
    unsafe {
        GetObjectW(
            font,
            std::mem::size_of_val(&logfont) as i32,
            logfont.as_mut_ptr().cast(),
        )
    }
}

pub(super) struct Owner(pub(super) Handle);
impl Owner {
    pub(super) fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Updates lifetime owner").as_ptr(),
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

pub(super) fn opened(owner: Handle) -> (Handle, Handle) {
    open(
        owner,
        true,
        TextScale::Normal,
        Activity::Idle,
        OwnerState::Absent,
    )
    .unwrap();
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert_eq!(panel.owner, owner);
        assert_eq!(unsafe { IsWindowEnabled(owner) }, 0);
        assert_eq!(font_bytes(panel.font), 92);
        (panel.hwnd, panel.font)
    })
}

fn queued_request() -> OwnerRequest {
    PANEL.with(|slot| {
        // A page-local request only: the fixture has no Setup connection,
        // network access, update package or restart permission.
        slot.borrow_mut()
            .as_mut()
            .unwrap()
            .queue(OwnerAction::ShowManager);
    });
    let request = take_owner_request().expect("page did not retain its request");
    assert!(owner_request_current(request));
    request
}

thread_local! {
    static CALLBACK: Cell<[usize; 4]> = const { Cell::new([0; 4]) };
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
        let destroyed = unsafe { DestroyWindow(panel) };
        // This is still inside Panel::update's synchronous SetWindowTextW.
        // The outer owner may not be re-enabled until that borrow unwinds.
        close_all();
        let before = CALLBACK.get();
        CALLBACK.set([
            destroyed as usize,
            unsafe { IsWindowEnabled(before[1]) } as usize,
            font_bytes(before[2]) as usize,
            1,
        ]);
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_text, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "run in an isolated native test executable for before/after evidence"]
fn native_updates_destroy_during_sync_keeps_owner_and_releases_font() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let request = queued_request();
    CALLBACK.set([0, owner.0, font, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, CURRENT), destroy_during_text, 0x504e5554, hwnd) },
        0
    );
    eprintln!("PN_UPDATES_SYNC_DESTROY_BOUNDARY");
    // Real refresh calls SetWindowTextW while it owns the page RefCell.
    sync(Activity::Busy, OwnerState::Absent);
    assert_eq!(CALLBACK.get(), [1, 0, 92, 1]);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert!(!owner_request_current(request));
    assert!(take_owner_request().is_none());
    assert!(PANEL.with(|slot| slot.borrow().is_some()));
    assert_eq!(font_bytes(font), 92);
    close_all();
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_UPDATES_SYNC_REAP font=0 owner_enabled=1 request_revoked=1");

    let (next, next_font) = opened(owner.0);
    assert!(!owner_request_current(request));
    unsafe { SendMessageW(next, 0x10, 0, 0) };
    close_all();
    assert_eq!(unsafe { IsWindow(next) }, 0);
    assert_eq!(font_bytes(next_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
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
        let destroyed = unsafe { DestroyWindow(panel) };
        // Exercise even a nested drain. A layout still borrows the previous
        // font and owns the new, not-yet-adopted allocation.
        modal_owner::drain();
        let before = CALLBACK.get();
        CALLBACK.set([
            wp,
            destroyed as usize,
            unsafe { IsWindowEnabled(before[2]) } as usize,
            1,
        ]);
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_font, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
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
        CALLBACK.set([wp, 0, 0, 1]);
        unsafe { SendMessageW(panel, 0x10, 0, 0) };
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, close_during_font, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "run in an isolated native test executable for before/after evidence"]
fn native_updates_destroy_during_layout_releases_unadopted_font() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, old_font) = opened(owner.0);
    CALLBACK.set([0, 0, owner.0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, MODE), destroy_during_font, 0x504e5546, hwnd) },
        0
    );
    eprintln!("PN_UPDATES_LAYOUT_DESTROY_BOUNDARY");
    layout(hwnd, owner.0, TextScale::Larger);
    let observed = CALLBACK.get();
    let new_font = observed[0];
    assert_ne!(new_font, 0);
    assert_ne!(new_font, old_font);
    assert_eq!(observed[1], 1);
    assert_eq!(observed[3], 1);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    // This exact assertion also fails on the original source: WM_NCDESTROY
    // releases Panel first and the unadopted layout allocation is lost.
    assert_eq!(font_bytes(new_font), 0, "PN_UPDATES_UNADOPTED_FONT_LEAK");
    assert_eq!(observed[2], 0, "owner restored during layout callback");
    assert_eq!(font_bytes(old_font), 92);
    close_all();
    assert_eq!(font_bytes(old_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_UPDATES_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1");

    // WM_CLOSE is different from destruction: controls remain alive until
    // the outer pump, so the just-assigned font must remain owned by Panel.
    let (next, previous_font) = opened(owner.0);
    CALLBACK.set([0; 4]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(next, MODE), close_during_font, 0x504e5543, next) },
        0
    );
    layout(next, owner.0, TextScale::Larger);
    let closing_font = CALLBACK.get()[0];
    assert_ne!(closing_font, 0);
    assert_eq!(font_bytes(closing_font), 92);
    assert_eq!(font_bytes(previous_font), 0);
    assert_ne!(unsafe { IsWindow(next) }, 0);
    assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
    close_all();
    assert_eq!(font_bytes(closing_font), 0);
    assert_eq!(unsafe { IsWindow(next) }, 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_UPDATES_LAYOUT_DEFERRED_CLOSE font_retained_until_destroy=1");
}

#[test]
#[ignore = "run in an isolated native test executable for before/after evidence"]
fn native_updates_close_revokes_request_before_deferred_destroy() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let request = queued_request();
    eprintln!("PN_UPDATES_CLOSE_BOUNDARY");
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
        assert_ne!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(font_bytes(font), 92);
        assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
        assert!(held.is_some());
    });
    // The page still exists until the outer pump. Closing already withdraws
    // its consent; a queued owner reply may not act in that interval.
    assert!(!owner_request_current(request));
    assert!(take_owner_request().is_none());
    finish_owner_request(request, "late owner reply");
    assert!(PANEL.with(|slot| slot.borrow().as_ref().unwrap().request.is_some()));
    modal_owner::drain();
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(font_bytes(font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_UPDATES_CLOSE_REAP font=0 owner_enabled=1 request_revoked=1");
}

extern "system" fn dpi_during_text(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0xc {
        unsafe {
            RemoveWindowSubclass(hwnd, dpi_during_text, id);
            SendMessageW(panel, 0x2e0, 0, 0);
        }
        let font = unsafe { SendMessageW(child(panel, MODE), 0x31, 0, 0) } as Handle;
        CALLBACK.set([
            font,
            font_bytes(font) as usize,
            unsafe { IsWindow(panel) } as usize,
            1,
        ]);
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, dpi_during_text, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "run in an isolated native test executable for before/after evidence"]
fn native_updates_nested_dpi_during_shared_update_keeps_font() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    CALLBACK.set([0; 4]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, CURRENT), dpi_during_text, 0x504e5544, hwnd) },
        0
    );
    eprintln!("PN_UPDATES_SHARED_DPI_BOUNDARY");
    // Opening the page performs this same refresh through a shared borrow.
    // The actual control callback sends a nested DPI notification, which
    // must not assign a font that the borrowed page cannot subsequently own.
    PANEL.with(|slot| {
        let held = slot.borrow();
        held.as_ref().unwrap().update();
        assert_eq!(held.as_ref().unwrap().font, font);
    });
    assert_eq!(CALLBACK.get(), [font, 92, 1, 1]);
    assert_eq!(font_bytes(font), 92);
    assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);

    // Once the outer callback returns, normal font replacement still works.
    layout(hwnd, owner.0, TextScale::Larger);
    let next_font = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
    assert_ne!(next_font, font);
    assert_ne!(next_font, 0);
    assert_eq!(font_bytes(next_font), 92);
    assert_eq!(font_bytes(font), 0);
    assert_eq!(
        unsafe { SendMessageW(child(hwnd, MODE), 0x31, 0, 0) } as Handle,
        next_font
    );
    close_all();
    assert_eq!(font_bytes(next_font), 0);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_UPDATES_SHARED_DPI_REAP font=0 owner_enabled=1");
}
