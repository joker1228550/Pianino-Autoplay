//! Each case runs in its own Windows process beside the exact companion.
//! Only owned windows and inert path text are used; no audio/model is read.
use super::*;

fn quiet_snapshot() -> (Handle, usize, Option<PathBuf>, Option<Engine>, usize, bool) {
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let p = slot.as_ref().unwrap();
        assert!(p.pending.is_none() && p.worker.is_none() && p.listening.is_none());
        (
            p.hwnd,
            p.serial,
            p.root.clone(),
            p.engine,
            p.rows.len(),
            p.fresh,
        )
    })
}

#[test]
#[ignore = "isolated native K01 recognition entry requires exact adjacent pianino-profile.exe"]
fn quiet_queue_and_models_preserve_existing_draft_without_starting_work() {
    let owner = lifetime_tests::Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    open(owner.0, &mut app, false).unwrap();
    let before = quiet_snapshot();
    let draft = "C:\\K01-not-opened\\recording.wav";
    unsafe { SetWindowTextW(item(before.0, WAV), wide(draft).as_ptr()) };
    open(owner.0, &mut app, false).unwrap();
    assert_eq!(quiet_snapshot(), before);
    assert_eq!(path(before.0, WAV).unwrap(), PathBuf::from(draft));
    open(owner.0, &mut app, true).unwrap();
    assert_eq!(quiet_snapshot(), before);
    assert_eq!(path(before.0, WAV).unwrap(), PathBuf::from(draft));
    assert_eq!(unsafe { IsWindowEnabled(before.0) }, 0);
    assert!(!model_manager::busy());
    assert_eq!(app.player.repeat_snapshot().run_id, 0);
    assert!(app.audition.is_none());
    model_manager::close_all();
    assert_ne!(unsafe { IsWindowEnabled(before.0) }, 0);
    assert_eq!(quiet_snapshot(), before);
}

#[test]
#[ignore = "isolated native K01 recognition entry requires exact adjacent pianino-profile.exe"]
fn models_refuse_a_pending_command_without_cancelling_or_taking_its_owner() {
    let owner = lifetime_tests::Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    open(owner.0, &mut app, false).unwrap();
    let window = quiet_snapshot().0;
    let (release, held) = std::sync::mpsc::channel();
    PANEL.with(|slot| {
        slot.borrow_mut().as_mut().unwrap().pending = Some(Pending {
            task: Task::List,
            work: thread::spawn(move || {
                held.recv_timeout(Duration::from_secs(8))
                    .map_err(|e| e.to_string())?;
                Ok("retained queue command".into())
            }),
            cancel: None,
        });
    });
    assert!(requirement(true).is_some());
    assert!(open(owner.0, &mut app, true).is_err());
    assert_eq!(requirement(false), None);
    open(owner.0, &mut app, false).unwrap();
    assert_ne!(unsafe { IsWindowEnabled(window) }, 0);
    let pending = PANEL.with(|slot| slot.borrow_mut().as_mut().unwrap().pending.take().unwrap());
    assert!(!pending.work.is_finished());
    release.send(()).unwrap();
    assert_eq!(
        pending.work.join().unwrap().unwrap(),
        "retained queue command"
    );
    assert_eq!(requirement(true), None);
    assert_eq!(quiet_snapshot().0, window);
}

#[test]
#[ignore = "isolated native K01 recognition entry requires exact adjacent pianino-profile.exe"]
fn another_studio_cannot_take_the_existing_queue_or_open_its_model_editor() {
    let owner = lifetime_tests::Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    open(owner.0, &mut app, false).unwrap();
    let before = quiet_snapshot();
    let foreign = lifetime_tests::Owner::new();
    for models in [false, true] {
        assert!(open(foreign.0, &mut app, models).is_err());
        assert_eq!(quiet_snapshot(), before);
        assert_ne!(unsafe { IsWindowEnabled(before.0) }, 0);
    }
}
