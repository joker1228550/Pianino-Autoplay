use super::*;
use crate::win::modal_lifetime_test_support as support;
use support::*;

const CALLBACK_CONTROL: usize = 201;
fn lifetime_update() {
    PANEL.with(|slot| slot.borrow().as_ref().unwrap().update());
}
fn lifetime_layout(hwnd: Handle, owner: Handle) {
    layout(hwnd, owner);
}
include!("../modal_lifetime_regression.rs");

#[test]
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_accepted_start_survives_borrowed_owner() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    // A real button accepts the exact preview and queues it only after the
    // modal window is destroyed. No private Pending record is manufactured.
    unsafe { SendMessageW(child(hwnd, START), 0xf5, 0, 0) };
    modal_owner::drain();
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(font_bytes(font), 0);
    let before = PENDING.with(|slot| {
        let slot = slot.borrow();
        let pending = slot.as_ref().expect("native Start did not queue a choice");
        (
            pending.owner,
            pending.choice,
            pending.input.project.bytes().to_vec(),
        )
    });
    assert!(modal_owner::close_guard());
    eprintln!("PN_MODAL_ACCEPTED_START_BORROW_BOUNDARY");
    APP.with(|slot| {
        let borrowed = slot.borrow_mut();
        assert!(borrowed.is_none(), "test must not install or play an App");
        drain();
        let after = PENDING.with(|slot| {
            let slot = slot.borrow();
            let pending = slot
                .as_ref()
                .expect("explicit Start was lost on owner reentry");
            (
                pending.owner,
                pending.choice,
                pending.input.project.bytes().to_vec(),
            )
        });
        assert_eq!(before, after);
    });
    // Missing App remains a terminal refusal; it cannot trigger playback or
    // leave the retained command available for a replacement owner to replay.
    drain();
    assert!(PENDING.with(|slot| slot.borrow().is_none()));
    drain();
    assert!(PENDING.with(|slot| slot.borrow().is_none()));
    eprintln!("PN_MODAL_ACCEPTED_START_RETAINED exact_choice=1 rejected_owner_cleared=1");
}

#[test]
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_close_all_revokes_start_while_panel_borrowed() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    unsafe { SendMessageW(child(hwnd, START), 0xf5, 0, 0) };
    assert!(PANEL.with(|slot| slot.borrow().as_ref().unwrap().accepted));
    assert!(PENDING.with(|slot| slot.borrow().is_none()));
    eprintln!("PN_MODAL_ACCEPTED_START_CANCEL_BOUNDARY");
    PANEL.with(|slot| {
        let borrowed = slot.borrow_mut();
        close_all();
        assert!(borrowed.is_some());
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(font_bytes(font), 92);
    });
    modal_owner::drain();
    assert!(
        PENDING.with(|slot| slot.borrow().is_none()),
        "cancelled Assist Start resurrected"
    );
    assert!(PENDING_REVIEW.with(|slot| slot.borrow().is_none()));
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    assert!(modal_owner::close_guard());
    // Cancellation is local to the retired window. A fresh Start remains
    // accepted and can be handed to the ordinary outer pump.
    let (next, _) = opened(owner.0);
    unsafe { SendMessageW(child(next, START), 0xf5, 0, 0) };
    modal_owner::drain();
    assert!(PENDING.with(|slot| slot.borrow().is_some()));
    close_all();
    assert!(PENDING.with(|slot| slot.borrow().is_none()));
    eprintln!("PN_MODAL_ACCEPTED_START_CANCELLED pending=0 owner_enabled=1 next_start=1");
}

#[test]
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_window_close_and_cancel_survive_borrowed_panel() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    eprintln!("PN_MODAL_ASSIST_NATIVE_CLOSE_BORROW_BOUNDARY");
    for accepted in [true, false] {
        for button in [false, true] {
            let (hwnd, font) = opened(owner.0);
            if accepted {
                unsafe { SendMessageW(child(hwnd, START), 0xf5, 0, 0) };
                assert!(PANEL.with(|slot| slot.borrow().as_ref().unwrap().accepted));
            }
            PANEL.with(|slot| {
                let borrowed = slot.borrow_mut();
                unsafe {
                    if button {
                        SendMessageW(child(hwnd, CANCEL), 0xf5, 0, 0);
                    } else {
                        SendMessageW(hwnd, 0x10, 0, 0);
                    }
                }
                assert!(borrowed.is_some());
                assert_ne!(unsafe { IsWindow(hwnd) }, 0);
                assert_eq!(font_bytes(font), 92);
            });
            // Do not run Assist's pending handoff before checking it: a
            // missing App could otherwise consume and hide a resurrected Start.
            modal_owner::drain();
            assert!(
                PENDING.with(|slot| slot.borrow().is_none()),
                "native close resurrected accepted Assist Start"
            );
            drain();
            modal_owner::drain();
            assert_eq!(
                unsafe { IsWindow(hwnd) },
                0,
                "native close was lost on borrowed Panel"
            );
            assert!(PANEL.with(|slot| slot.borrow().is_none()));
            assert!(PENDING.with(|slot| slot.borrow().is_none()));
            assert!(PENDING_REVIEW.with(|slot| slot.borrow().is_none()));
            assert_eq!(font_bytes(font), 0);
            assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
            assert!(modal_owner::close_guard());
        }
    }
    eprintln!("PN_MODAL_ASSIST_NATIVE_CLOSE_RETAINED routes=4 pending=0 owner_enabled=1");
}
