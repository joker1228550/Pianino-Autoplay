// Identical real native callback regressions for Assist and Practice History.
// This file and the test adapters compile unchanged against pre-fix C37.
fn opened(owner: Handle) -> (Handle, Handle) {
    let app = support::app();
    open(owner, &app).unwrap();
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
    // owner, original font, new font, DestroyWindow result, owner enabled,
    // new font bytes while its callback is active, original font bytes.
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
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_destroy_during_update_keeps_owner_until_reap() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    OBSERVED.set([owner.0, font, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe {
            SetWindowSubclass(
                child(hwnd, CALLBACK_CONTROL),
                destroy_during_text,
                0x504e4d54,
                hwnd,
            )
        },
        0
    );
    eprintln!("PN_MODAL_UPDATE_DESTROY_BOUNDARY");
    lifetime_update();
    let observed = OBSERVED.get();
    assert_eq!(observed[3], 1);
    assert_eq!(observed[4], 0, "owner restored inside a borrowed update");
    assert_eq!(observed[6], 92);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert!(PANEL.with(|slot| slot.borrow().is_some()));
    assert_eq!(font_bytes(font), 92);
    assert!(!modal_owner::close_guard());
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
    eprintln!("PN_MODAL_UPDATE_REAP font=0 owner_enabled=1 reopen=1");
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
        // Final cleanup must respect a still-active layout just as the modal
        // pump does. This calls the real page cleanup while WM_SETFONT owns it.
        close_all();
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
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_destroy_during_layout_keeps_callback_fonts() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    let (hwnd, old_font) = opened(owner.0);
    OBSERVED.set([owner.0, old_font, 0, 0, 0, 0, 0]);
    assert_ne!(
        unsafe {
            SetWindowSubclass(
                child(hwnd, CALLBACK_CONTROL),
                destroy_during_font,
                0x504e4d46,
                hwnd,
            )
        },
        0
    );
    eprintln!("PN_MODAL_LAYOUT_DESTROY_BOUNDARY");
    lifetime_layout(hwnd, owner.0);
    let observed = OBSERVED.get();
    assert_ne!(observed[2], 0);
    assert_ne!(observed[2], old_font);
    assert_eq!(observed[3], 1);
    assert_eq!(
        observed[5], 92,
        "new font released inside WM_SETFONT callback"
    );
    assert_eq!(observed[4], 0, "owner restored inside an active layout");
    assert_eq!(observed[6], 92);
    assert_eq!(font_bytes(old_font), 0);
    assert_eq!(font_bytes(observed[2]), 92);
    assert!(PANEL.with(|slot| slot.borrow().is_some()));
    modal_owner::drain();
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(observed[2]), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    assert!(modal_owner::close_guard());
    eprintln!("PN_MODAL_LAYOUT_REAP fonts=0 owner_enabled=1");
}
