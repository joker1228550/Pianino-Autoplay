// The same native controls and callbacks run on the pinned original and fix.
// Detached synthetic input exercises window lifetime, never catalog publication.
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
                wide("Transfer lifetime owner").as_ptr(),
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
        drain();
    }
}

fn fixture_open(owner: Handle) -> Result<(), String> {
    let source = material::TransferSource {
        generation: 1,
        item: domain::Item {
            id: "https://virtualpiano.net/music-sheet/pianino-lifetime-fixture/".into(),
            title: "Synthetic lifetime fixture".into(),
            author: None,
            metadata: Default::default(),
        },
        data: Arc::new(material::Ready {
            original: Arc::from([]),
            digest: [0; 32],
            requested_url: "https://virtualpiano.net/music-sheet/pianino-lifetime-fixture/".into(),
            prepared: None,
            duration_ms: None,
            issue: None,
        }),
    };
    // The real open entry has already checked catalog/editor admission before
    // passing detached data here. No App or prepared score exists in this probe.
    open_panel(owner, true, source, None)
}

fn opened(owner: Handle) -> (Handle, Handle) {
    fixture_open(owner).unwrap();
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert_eq!(panel.owner, owner);
        assert_ne!(
            unsafe { IsWindowEnabled(owner) },
            0,
            "Transfer must stay modeless"
        );
        assert!(
            crate::win::modal_owner::close_guard(),
            "Transfer claimed a modal owner"
        );
        assert_eq!(font_bytes(panel.font), 92);
        (panel.hwnd, panel.font)
    })
}

fn finished_work() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let handle = std::thread::spawn(|| Err("Synthetic completed proposal".into()));
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !handle.is_finished() {
        assert!(Instant::now() < deadline, "fixture worker did not finish");
        std::thread::yield_now();
    }
    PANEL.with(|slot| {
        slot.borrow_mut().as_mut().unwrap().work = Some(Work {
            cancel: flag.clone(),
            handle: Some(handle),
        });
    });
    flag
}

thread_local! {
    // owner, old font, new font, DestroyWindow/live, owner enabled,
    // new font bytes in callback, old font bytes in callback, callback count.
    static OBSERVED: Cell<[usize; 8]> = const { Cell::new([0; 8]) };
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
        observed[7] += 1;
        observed[3] = unsafe { DestroyWindow(panel) } as usize;
        // A nested drain must leave the borrowed Panel and its font intact.
        drain();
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

extern "system" fn cancel_during_text(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0xc {
        let mut observed = OBSERVED.get();
        observed[7] += 1;
        unsafe { SendMessageW(panel, 0x111, CANCEL, 0) };
        drain();
        observed[3] = unsafe { IsWindow(panel) } as usize;
        observed[4] = unsafe { IsWindowEnabled(observed[0]) } as usize;
        observed[6] = font_bytes(observed[1]);
        OBSERVED.set(observed);
        if observed[3] == 0 {
            return 0;
        }
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, cancel_during_text, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

fn observe_destroyed(owner: Handle, hwnd: Handle, font: Handle) {
    let observed = OBSERVED.get();
    assert_eq!(
        observed[7], 1,
        "the actual native text callback was not reached once"
    );
    assert_eq!(observed[3], 1);
    assert_ne!(observed[4], 0, "modeless owner was disabled");
    assert_eq!(
        observed[6], 92,
        "font released inside the borrowed callback"
    );
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert!(PANEL.with(|slot| slot.borrow().is_some()));
    assert!(
        fixture_open(owner).is_err(),
        "reopened before the retired owner was reaped"
    );
    assert_eq!(font_bytes(font), 92);
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_transfer_destroy_during_command_retains_borrowed_panel() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let work = finished_work();
    OBSERVED.set([owner.0, font, 0, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, TEXT), destroy_during_text, 0x504e5443, hwnd) },
        0
    );
    eprintln!("PN_TRANSFER_COMMAND_DESTROY_BOUNDARY");
    unsafe { SendMessageW(hwnd, 0x111, APPEND, 0) };
    observe_destroyed(owner.0, hwnd, font);
    assert!(
        !work.load(Ordering::Acquire),
        "work cancelled before outer reap"
    );
    drain();
    assert!(work.load(Ordering::Acquire));
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    let (next, next_font) = opened(owner.0);
    let next_work = finished_work();
    OBSERVED.set([owner.0, next_font, 0, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(next, TEXT), cancel_during_text, 0x504e544e, next) },
        0
    );
    eprintln!("PN_TRANSFER_COMMAND_CANCEL_BOUNDARY");
    unsafe { SendMessageW(next, 0x111, REPLACE, 0) };
    let observed = OBSERVED.get();
    assert_eq!(observed[7], 1);
    assert_eq!(observed[3], 1, "nested Cancel destroyed the borrowed panel");
    assert_ne!(observed[4], 0);
    assert_eq!(observed[6], 92);
    assert!(!next_work.load(Ordering::Acquire));
    // The callback has returned and Panel can be borrowed again, but its
    // accepted Cancel must still reject subsequent edit/publication commands.
    unsafe {
        SendMessageW(next, 0x111, APPEND, 0);
        SendMessageW(next, 0x111, APPLY, 0);
    }
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert_eq!(panel.mode, CatalogMode::Replace);
        assert_eq!(panel.notice, PREPARING);
        assert!(!panel.error, "late Apply reached a closing preview");
    });
    assert_eq!(
        OBSERVED.get()[7],
        1,
        "late Append updated a closing preview"
    );
    assert!(fixture_open(owner.0).is_err());
    drain();
    assert_eq!(
        unsafe { IsWindow(next) },
        0,
        "nested Cancel intent was lost"
    );
    assert_eq!(font_bytes(next_font), 0);
    assert!(next_work.load(Ordering::Acquire));
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    let (next, next_font) = opened(owner.0);
    let next_work = finished_work();
    // This is also AppOwner's real post-pump shutdown route.
    close_all();
    assert_eq!(unsafe { IsWindow(next) }, 0);
    assert_eq!(font_bytes(next_font), 0);
    assert!(next_work.load(Ordering::Acquire));
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!(
        "PN_TRANSFER_COMMAND_REAP font=0 work_cancelled=1 owner_enabled=1 reopen=1 shutdown=1 nested_cancel=1"
    );
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_transfer_destroy_during_timer_retains_completed_result() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let work = finished_work();
    OBSERVED.set([owner.0, font, 0, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, TEXT), destroy_during_text, 0x504e5454, hwnd) },
        0
    );
    eprintln!("PN_TRANSFER_TIMER_DESTROY_BOUNDARY");
    unsafe { SendMessageW(hwnd, 0x113, TIMER, 0) };
    observe_destroyed(owner.0, hwnd, font);
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert!(
            panel.work.is_none(),
            "the actual completed worker was not consumed"
        );
        assert!(panel.error);
        assert_eq!(panel.notice, "Synthetic completed proposal");
    });
    assert!(work.load(Ordering::Acquire));
    drain();
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_TRANSFER_TIMER_REAP font=0 completed_worker=1 owner_enabled=1");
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
        observed[7] += 1;
        observed[2] = wp;
        observed[3] = unsafe { DestroyWindow(panel) } as usize;
        drain();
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
        observed[7] += 1;
        observed[2] = wp;
        unsafe { SendMessageW(panel, 0x10, 0, 0) };
        drain();
        observed[3] = unsafe { IsWindow(panel) } as usize;
        observed[4] = unsafe { IsWindowEnabled(observed[0]) } as usize;
        observed[5] = font_bytes(wp);
        observed[6] = font_bytes(observed[1]);
        OBSERVED.set(observed);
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
fn native_transfer_destroy_during_layout_retains_both_fonts() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, old_font) = opened(owner.0);
    OBSERVED.set([owner.0, old_font, 0, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, SOURCE), destroy_during_font, 0x504e5446, hwnd) },
        0
    );
    eprintln!("PN_TRANSFER_LAYOUT_DESTROY_BOUNDARY");
    layout(hwnd, owner.0);
    let observed = OBSERVED.get();
    let new_font = observed[2];
    assert_eq!(observed[7], 1);
    assert_ne!(new_font, 0);
    assert_ne!(new_font, old_font);
    assert_eq!(observed[3], 1);
    assert_ne!(observed[4], 0);
    assert_eq!(observed[5], 92);
    assert_eq!(observed[6], 92, "PN_TRANSFER_OLD_FONT_RELEASED_IN_CALLBACK");
    assert_eq!(font_bytes(new_font), 0, "PN_TRANSFER_UNADOPTED_FONT_LEAK");
    assert_eq!(font_bytes(old_font), 92);
    assert!(fixture_open(owner.0).is_err());
    drain();
    assert_eq!(font_bytes(old_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));

    let (next, old_font) = opened(owner.0);
    OBSERVED.set([owner.0, old_font, 0, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(next, SOURCE), close_during_font, 0x504e544c, next) },
        0
    );
    layout(next, owner.0);
    let observed = OBSERVED.get();
    let new_font = observed[2];
    assert_eq!(observed[7], 1);
    assert_eq!(observed[3], 1, "close drained inside WM_SETFONT");
    assert_ne!(observed[4], 0);
    assert_eq!(observed[5], 92);
    assert_eq!(observed[6], 92);
    assert_eq!(font_bytes(old_font), 0);
    assert_eq!(font_bytes(new_font), 92);
    assert!(PANEL.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|panel| panel.font == new_font)
    }));
    drain();
    assert_eq!(unsafe { IsWindow(next) }, 0);
    assert_eq!(font_bytes(new_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));

    let (last, last_font) = opened(owner.0);
    unsafe { DestroyWindow(owner.0) };
    assert_eq!(unsafe { IsWindow(last) }, 0);
    close_all();
    assert_eq!(font_bytes(last_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    eprintln!(
        "PN_TRANSFER_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1 deferred_close=1 owner_destroyed=1"
    );
}
