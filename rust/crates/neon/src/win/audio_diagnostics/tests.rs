use super::*;
use std::time::Instant;

fn report() -> Report {
    Report {
        fingerprint: "1".repeat(64),
        state: State::Recorded,
        termination: "stopped".into(),
        frames: 100,
        packets: 1,
        partial: false,
        silent: false,
        sender_notes: 0,
        sender_lost: 0,
        gaps: 0,
        overlaps: 0,
        timestamp_errors: 0,
        leading: 0,
        trailing: 0,
        clipped: 0,
        first_qpc: 12000,
        analysis: "absent".into(),
        comparison: "Нет наблюдений отправителя.".into(),
    }
}

#[test]
fn cancellation_source_change_and_close_reap_late_ready_without_authorizing_analysis() {
    // A real worker deliberately completes successfully after each UI action.
    // No HWND/device is created: this checks the join/revision admission race;
    // the separate native producer exercises the actual accessible window.
    for action in [CANCEL, ROOT, CLOSE] {
        let (task, release) = work::Task::deferred();
        let mut panel = Panel {
            hwnd: 0,
            owner: 0,
            serial: 0,
            font: 0,
            exe: PathBuf::new(),
            ci: true,
            endpoints: Vec::new(),
            observed: Some((PathBuf::from("previous"), report())),
            pending: Some(Pending {
                task,
                revision: 0,
                purpose: Purpose::Inspect,
            }),
            revision: 0,
            closing: false,
            stage: 5,
        };
        if action == ROOT {
            panel.invalidate(true);
            assert!(panel.observed.is_none());
        } else {
            assert!(!panel.command(action, 0));
        }
        let pending = panel.pending.as_ref().unwrap();
        assert!(pending.task.cancelled());
        assert_eq!(pending.task.control.signal(), Signal::Cancel);
        assert!(!panel.poll());
        assert!(panel.pending.is_some());
        assert!(release.send(Ok(work::Ready::Report(report()))).is_ok());
        let deadline = Instant::now() + Duration::from_secs(2);
        while !panel.pending.as_ref().unwrap().task.work.is_finished() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(panel.poll(), action == CLOSE);
        assert!(panel.pending.is_none());
        assert!(panel.observed.is_none());
        assert_eq!(panel.stage, 10);
        assert_eq!(panel.closing, action == CLOSE);
    }
}

fn retained_panel(serial: usize, task: work::Task) -> Panel {
    Panel {
        // No native handle is opened or used by the retirement tests.
        hwnd: 0,
        owner: 0,
        serial,
        font: 0,
        exe: PathBuf::new(),
        ci: true,
        endpoints: Vec::new(),
        observed: Some((PathBuf::from("previous"), report())),
        pending: Some(Pending {
            task,
            revision: 0,
            purpose: Purpose::Inspect,
        }),
        revision: 0,
        closing: false,
        stage: 5,
    }
}

#[test]
fn retired_audio_generation_cannot_drop_a_replacement_with_the_same_hwnd() {
    std::thread::spawn(|| {
        let (task, release) = work::Task::deferred();
        let control = task.control.clone();
        let panel = retained_panel(2, task);
        let current = panel.identity();
        let old = PanelIdentity {
            serial: 1,
            ..current
        };
        assert_ne!(old, current);
        PANEL.with(|slot| slot.replace(Some(panel)));
        IDENTITY.set(Some(current));
        RETIRED.set(Some(old));

        drain();
        assert_eq!(IDENTITY.get(), Some(current));
        assert_eq!(RETIRED.get(), None);
        assert!(!DRAINING.get());
        assert_eq!(control.signal(), Signal::Continue);
        PANEL.with(|slot| {
            let slot = slot.borrow();
            let panel = slot.as_ref().unwrap();
            assert_eq!(panel.identity(), current);
            assert!(panel.pending.is_some());
            assert!(panel.observed.is_some());
        });

        release.send(Ok(work::Ready::Devices(Vec::new()))).unwrap();
        RETIRED.set(Some(current));
        drain();
        assert_eq!(control.signal(), Signal::Cancel);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert_eq!(IDENTITY.get(), None);
        assert_eq!(RETIRED.get(), None);
        assert!(!DRAINING.get());
    })
    .join()
    .unwrap();
}

#[test]
fn retired_audio_cleanup_and_reopen_wait_for_borrow_layout_and_outer_drain() {
    std::thread::spawn(|| {
        let (task, release) = work::Task::deferred();
        let control = task.control.clone();
        let panel = retained_panel(7, task);
        let current = panel.identity();
        PANEL.with(|slot| slot.replace(Some(panel)));
        IDENTITY.set(Some(current));
        RETIRED.set(Some(current));

        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            drain();
            assert!(open_panel(0, true).is_err());
            assert_eq!(held.as_ref().unwrap().identity(), current);
            assert!(held.as_ref().unwrap().pending.is_some());
            assert_eq!(control.signal(), Signal::Continue);
            assert_eq!(RETIRED.get(), Some(current));
            assert!(!DRAINING.get());
        });

        LAYOUT_ACTIVE.set(true);
        drain();
        assert!(open_panel(0, true).is_err());
        assert_eq!(control.signal(), Signal::Continue);
        assert_eq!(RETIRED.get(), Some(current));
        assert!(!DRAINING.get());
        LAYOUT_ACTIVE.set(false);

        DRAINING.set(true);
        drain();
        assert!(open_panel(0, true).is_err());
        assert_eq!(control.signal(), Signal::Continue);
        assert_eq!(RETIRED.get(), Some(current));
        assert!(DRAINING.get());
        DRAINING.set(false);

        release.send(Ok(work::Ready::Devices(Vec::new()))).unwrap();
        drain();
        assert_eq!(control.signal(), Signal::Cancel);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert_eq!(IDENTITY.get(), None);
        assert_eq!(RETIRED.get(), None);
        assert!(!DRAINING.get());
        drain();
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
    })
    .join()
    .unwrap();
}
