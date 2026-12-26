use super::*;
use std::time::Instant;

fn retained_panel(serial: usize, pending: Pending) -> Panel {
    Panel {
        hwnd: 0,
        owner: 0,
        serial,
        font: 0,
        exe: PathBuf::new(),
        plan: None,
        checked: None,
        pending: Some(pending),
        closing: false,
        history: ModelHistory::default(),
        saved: ModelHistory::default(),
        offer: None,
        ci: true,
    }
}

fn release_and_reap(release: std::sync::mpsc::Sender<()>) {
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while PANEL.with(|slot| {
        !slot
            .borrow()
            .as_ref()
            .unwrap()
            .pending
            .as_ref()
            .unwrap()
            .work
            .is_finished()
    }) {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    drain();
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert!(IDENTITY.get().is_none());
    assert!(RETIRED.get().is_none());
    assert_eq!(REAP_TIMER.get(), 0);
}

#[test]
fn retired_model_generation_cannot_cancel_a_replacement_with_the_same_hwnd() {
    eprintln!("PN_MODEL_LIFETIME_GENERATION_BOUNDARY");
    let (pending, release, root) = lifetime_tests::deferred();
    let panel = retained_panel(8, pending);
    let current = panel.identity();
    PANEL.with(|slot| slot.replace(Some(panel)));
    IDENTITY.set(Some(current));
    RETIRED.set(Some(PanelIdentity {
        serial: 7,
        ..current
    }));
    drain();
    assert!(RETIRED.get().is_none());
    assert_eq!(IDENTITY.get(), Some(current));
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert_eq!(panel.identity(), current);
        assert!(!panel.pending.as_ref().unwrap().cancel.requested());
        assert!(!panel.closing);
    });
    assert!(root.is_dir());
    assert!(!root.join("cancel").exists());
    RETIRED.set(Some(current));
    release_and_reap(release);
    assert!(!root.exists());
}

#[test]
fn retired_model_cleanup_waits_for_borrow_layout_open_and_outer_drain() {
    eprintln!("PN_MODEL_LIFETIME_GUARDS_BOUNDARY");
    let (pending, release, root) = lifetime_tests::deferred();
    let panel = retained_panel(12, pending);
    let current = panel.identity();
    PANEL.with(|slot| slot.replace(Some(panel)));
    IDENTITY.set(Some(current));
    RETIRED.set(Some(current));
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        drain();
        assert!(busy());
        assert!(!close_guard());
        assert!(
            !held
                .as_ref()
                .unwrap()
                .pending
                .as_ref()
                .unwrap()
                .cancel
                .requested()
        );
    });
    for flag in [&LAYOUT_ACTIVE, &OPENING, &DRAINING] {
        flag.set(true);
        drain();
        assert!(busy());
        assert!(!close_guard());
        assert!(
            open(
                0,
                ModelHistory::default(),
                ModelHistory::default(),
                None,
                true
            )
            .is_err()
        );
        PANEL.with(|slot| {
            assert!(
                !slot
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .pending
                    .as_ref()
                    .unwrap()
                    .cancel
                    .requested()
            );
        });
        assert!(root.is_dir());
        assert!(!root.join("cancel").exists());
        flag.set(false);
    }
    let started = Instant::now();
    drain();
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(IDENTITY.get(), Some(current));
    assert_eq!(RETIRED.get(), Some(current));
    assert_ne!(REAP_TIMER.get(), 0);
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let pending = slot.as_ref().unwrap().pending.as_ref().unwrap();
        assert!(pending.cancel.requested());
        assert!(!pending.work.is_finished());
    });
    assert_eq!(std::fs::read(root.join("cancel")).unwrap(), b"cancel\n");
    release_and_reap(release);
    assert!(!root.exists());
}

#[test]
fn model_shutdown_releases_control_folder_after_worker_panic() {
    std::thread::spawn(|| {
        let (pending, completed, root) = lifetime_tests::shutdown_fixture(true);
        let panel = retained_panel(19, pending);
        IDENTITY.set(Some(panel.identity()));
        PANEL.with(|slot| slot.replace(Some(panel)));
        shutdown();
        assert!(completed.load(std::sync::atomic::Ordering::Acquire));
        assert_eq!(Arc::strong_count(&completed), 1);
        assert!(!root.exists());
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert!(IDENTITY.get().is_none());
        CLOSED_WORK.with(|slot| {
            assert!(
                slot.borrow()
                    .as_ref()
                    .unwrap()
                    .contains("Фоновая операция с моделями прервана.")
            );
        });
    })
    .join()
    .unwrap();
}
