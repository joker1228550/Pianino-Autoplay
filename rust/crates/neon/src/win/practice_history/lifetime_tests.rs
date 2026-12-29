use super::*;
use crate::win::modal_lifetime_test_support as support;
use support::*;

const CALLBACK_CONTROL: usize = STATUS;
fn lifetime_update() {
    PANEL.with(|slot| slot.borrow().as_ref().unwrap().update());
}
fn lifetime_layout(hwnd: Handle, owner: Handle) {
    ui::layout(hwnd, owner);
}
include!("../modal_lifetime_regression.rs");

#[test]
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_history_navigation_survives_borrowed_owner() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let app = support::app();
    let receipt = Receipt {
        id: 71,
        digest: [7; 32],
        bytes: 91,
    };
    let root = std::env::temp_dir().join("pianino-modal-selected-review");
    PANEL.with(|slot| {
        // Seed only the selection already captured by Learning. Window close,
        // transfer, outer owner borrow and exact receipt retention are real.
        slot.borrow_mut().as_mut().unwrap().followup = Some(Pending {
            owner: owner.0,
            input: Input::capture(&app).unwrap(),
            root: root.clone(),
            rows: vec![],
            receipt: receipt.clone(),
        });
    });
    modal_owner::request(hwnd);
    modal_owner::drain();
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(font_bytes(font), 0);
    assert!(PENDING.with(|slot| slot.borrow().is_some()));
    assert!(modal_owner::close_guard());
    eprintln!("PN_MODAL_HISTORY_NAVIGATION_BORROW_BOUNDARY");
    APP.with(|slot| {
        let borrowed = slot.borrow_mut();
        assert!(
            borrowed.is_none(),
            "test must not install a replacement App"
        );
        drain();
        PENDING.with(|slot| {
            let slot = slot.borrow();
            let pending = slot
                .as_ref()
                .expect("selected history navigation was lost on owner reentry");
            assert_eq!(pending.owner, owner.0);
            assert_eq!(pending.receipt, receipt);
            assert_eq!(pending.root, root);
            assert!(pending.input.matches(&app));
        });
    });
    drain();
    assert!(PENDING.with(|slot| slot.borrow().is_none()));
    drain();
    assert!(PENDING.with(|slot| slot.borrow().is_none()));
    eprintln!("PN_MODAL_HISTORY_NAVIGATION_RETAINED exact_receipt=1 rejected_owner_cleared=1");
}

#[test]
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_close_all_revokes_navigation_while_panel_borrowed() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    let app = support::app();
    let (hwnd, font) = opened(owner.0);
    let followup = || Pending {
        owner: owner.0,
        input: Input::capture(&app).unwrap(),
        root: std::env::temp_dir().join("pianino-modal-cancelled-review"),
        rows: vec![],
        receipt: Receipt {
            id: 91,
            digest: [9; 32],
            bytes: 72,
        },
    };
    PANEL.with(|slot| slot.borrow_mut().as_mut().unwrap().followup = Some(followup()));
    modal_owner::request(hwnd);
    eprintln!("PN_MODAL_HISTORY_NAVIGATION_CANCEL_BOUNDARY");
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
        "cancelled history navigation resurrected"
    );
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    assert!(modal_owner::close_guard());
    let (next, _) = opened(owner.0);
    PANEL.with(|slot| slot.borrow_mut().as_mut().unwrap().followup = Some(followup()));
    modal_owner::request(next);
    modal_owner::drain();
    assert!(PENDING.with(|slot| slot.borrow().is_some()));
    close_all();
    assert!(PENDING.with(|slot| slot.borrow().is_none()));
    eprintln!("PN_MODAL_HISTORY_NAVIGATION_CANCELLED pending=0 owner_enabled=1 next_selection=1");
}

#[test]
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_window_close_and_cancel_survive_borrowed_panel() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    let app = support::app();
    eprintln!("PN_MODAL_HISTORY_NATIVE_CLOSE_BORROW_BOUNDARY");
    for selected in [true, false] {
        for button in [false, true] {
            let (hwnd, font) = opened(owner.0);
            if selected {
                PANEL.with(|slot| {
                    slot.borrow_mut().as_mut().unwrap().followup = Some(Pending {
                        owner: owner.0,
                        input: Input::capture(&app).unwrap(),
                        root: std::env::temp_dir().join("pianino-native-close-review"),
                        rows: vec![],
                        receipt: Receipt {
                            id: 82,
                            digest: [8; 32],
                            bytes: 73,
                        },
                    });
                });
                modal_owner::request(hwnd);
            }
            PANEL.with(|slot| {
                let borrowed = slot.borrow_mut();
                unsafe {
                    if button {
                        SendMessageW(child(hwnd, CLOSE), 0xf5, 0, 0);
                    } else {
                        SendMessageW(hwnd, 0x10, 0, 0);
                    }
                }
                assert!(borrowed.is_some());
                assert_ne!(unsafe { IsWindow(hwnd) }, 0);
                assert_eq!(font_bytes(font), 92);
            });
            modal_owner::drain();
            assert!(
                PENDING.with(|slot| slot.borrow().is_none()),
                "native close resurrected history navigation"
            );
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
            assert!(PANEL.with(|slot| slot.borrow().is_none()));
            assert_eq!(font_bytes(font), 0);
            assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
            assert!(modal_owner::close_guard());
        }
    }
    eprintln!("PN_MODAL_HISTORY_NATIVE_CLOSE_RETAINED routes=4 pending=0 owner_enabled=1");
}
