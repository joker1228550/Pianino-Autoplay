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
    app.hud_error = Some("unrelated earlier failure".into());
    open(owner.0, &mut app, false).unwrap();
    assert!(app.hud_error.is_none());
    let before = quiet_snapshot();
    let draft = "C:\\K01-not-opened\\recording.wav";
    unsafe { SetWindowTextW(item(before.0, WAV), wide(draft).as_ptr()) };
    app.hud_error = Some("another earlier failure".into());
    open(owner.0, &mut app, false).unwrap();
    assert!(app.hud_error.is_none());
    assert_eq!(quiet_snapshot(), before);
    assert_eq!(path(before.0, WAV).unwrap(), PathBuf::from(draft));
    app.hud_error = Some("earlier model message".into());
    open(owner.0, &mut app, true).unwrap();
    assert!(app.hud_error.is_none());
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

type Subclass = extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: Handle, proc: Subclass, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(hwnd: Handle, proc: Subclass, id: usize) -> i32;
    fn DefSubclassProc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
}

extern "system" fn destroy_when_shown(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _: usize,
) -> isize {
    if msg == 0x18 && wp != 0 {
        unsafe {
            RemoveWindowSubclass(hwnd, destroy_when_shown, id);
            DestroyWindow(hwnd);
        }
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native K01 restore reentry requires exact adjacent pianino-profile.exe"]
fn destroyed_queue_during_restore_cannot_satisfy_navigation_or_open_models() {
    let owner = lifetime_tests::Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    for models in [false, true] {
        open(owner.0, &mut app, false).unwrap();
        let before = quiet_snapshot();
        let font = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
        unsafe { ShowWindow(before.0, 0) };
        assert_ne!(
            unsafe { SetWindowSubclass(before.0, destroy_when_shown, 1, 0) },
            0
        );
        let result = open(owner.0, &mut app, models);
        assert_eq!(unsafe { IsWindow(before.0) }, 0);
        assert!(
            result.is_err(),
            "destroyed HWND accepted by K01: models={models}"
        );
        assert!(RETIRED.get().is_some());
        assert_eq!(lifetime_tests::font_bytes(font), 92);
        assert_eq!(app.player.repeat_snapshot().run_id, 0);
        drain();
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert_eq!(lifetime_tests::font_bytes(font), 0);
    }
}
