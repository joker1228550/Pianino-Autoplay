//! Actual WM_CLOSE dispatch, HWND destruction and summary publication. The
//! output cursor is controlled without opening a physical audio endpoint.
use super::*;
use crate::training::final_close_tests::{Hold, Root, active, saved};
use pianino_preview::practice::ReviewOutcome;
use std::time::{Duration, Instant};

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindow(hwnd: Handle) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
}

type Subclass = extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: Handle, proc: Subclass, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(hwnd: Handle, proc: Subclass, id: usize) -> i32;
    fn DefSubclassProc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
}

extern "system" fn close_dispatch(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _data: usize,
) -> isize {
    if msg == 0x10 {
        // Use the entire product dispatch and DefWindowProc close decision.
        // The STATIC host only avoids unrelated application startup work.
        return window_proc(hwnd, msg, wp, lp);
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, close_dispatch, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

struct Owner(Handle);
impl Owner {
    fn new(mut app: App) -> Self {
        let (phase, frame) = app.player.read();
        app.state = phase;
        app.frame = frame;
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Active lesson close").as_ptr(),
                0x00cf0000,
                0,
                0,
                1160,
                730,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        APP.with(|slot| assert!(slot.replace(Some(app)).is_none()));
        assert_ne!(
            unsafe { SetWindowSubclass(hwnd, close_dispatch, 0x504e434c, 0) },
            0
        );
        Self(hwnd)
    }

    fn close(&self) {
        unsafe { SendMessageW(self.0, 0x10, 0, 0) };
    }

    fn live(&self) -> bool {
        unsafe { IsWindow(self.0) != 0 }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        // Ordinary AppOwner cleanup may run only after the close decision.
        // It must not become the first place admitting the active summary.
        let owned = APP.with(|slot| slot.replace(None));
        if let Some(mut app) = owned {
            if let Some(training) = &mut app.practice {
                training.close_history();
            }
            drop(app);
        }
        accessibility::shutdown();
        unsafe {
            KillTimer(self.0, 1);
            DestroyWindow(self.0);
        }
    }
}

fn await_publication() {
    let deadline = Instant::now() + Duration::from_secs(5);
    while training::persistence::writes_busy() && Instant::now() < deadline {
        std::thread::park_timeout(Duration::from_millis(1));
    }
    assert!(!training::persistence::writes_busy());
}

#[test]
fn native_active_close_retains_hwnd_until_its_first_summary_is_published() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let root = Root::new("native-active");
    let (mut training, chart, player, _run) = active(Some(&root.0), false);
    let mut hold = Hold::new(&mut training, &root.0);
    let owner = Owner::new(source::history_owner_tests::app(
        training,
        chart,
        player,
        root.0.join("synthetic.mid"),
    ));
    eprintln!("PN_TRAINING_CLOSE_ACTIVE_BOUNDARY pending_before=0");
    owner.close();
    assert!(owner.live(), "PN_TRAINING_CLOSE_DESTROYED_BEFORE_SUMMARY");
    assert!(training::persistence::writes_busy());
    assert!(training::persistence::close_pending());
    APP.with(|slot| {
        let slot = slot.borrow();
        let app = slot.as_ref().unwrap();
        assert!(!app.player.accepts_input());
        let take = app.practice.as_ref().unwrap();
        assert!(!take.active);
        assert_eq!(
            take.review_candidate.as_ref().unwrap().snapshot.outcome,
            ReviewOutcome::Interrupted
        );
    });
    owner.close();
    assert!(owner.live());
    hold.unblock();
    await_publication();
    assert!(training::persistence::take_close_ready());
    owner.close();
    assert!(!owner.live());
    saved(&root.0, 1, 0);
    eprintln!(
        "PN_TRAINING_CLOSE_ACTIVE_AFTER live_while_pending=1 duplicate=0 saved_attempts=1 destroyed_after=1"
    );
}

#[test]
fn native_active_close_writer_failure_keeps_hwnd_and_revokes_delayed_exit() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let root = Root::new("native-failure");
    std::fs::create_dir_all(&root.0).unwrap();
    let invalid = root.0.join("not-a-directory");
    std::fs::write(&invalid, b"unchanged").unwrap();
    let (mut training, chart, player, _run) = active(Some(&invalid), false);
    let mut hold = Hold::new(&mut training, &invalid);
    let owner = Owner::new(source::history_owner_tests::app(
        training,
        chart,
        player,
        root.0.join("synthetic.mid"),
    ));
    eprintln!("PN_TRAINING_CLOSE_FAILURE_BOUNDARY pending_before=0");
    owner.close();
    assert!(owner.live(), "PN_TRAINING_CLOSE_DESTROYED_BEFORE_FAILURE");
    hold.unblock();
    await_publication();
    APP.with(|slot| {
        let mut slot = slot.borrow_mut();
        let app = slot.as_mut().unwrap();
        poll_history(owner.0, app);
        assert!(
            app.hud_error
                .as_ref()
                .unwrap()
                .contains("История не сохранена")
        );
        assert!(app.practice.as_ref().unwrap().review_candidate.is_some());
    });
    assert!(!training::persistence::take_close_ready());
    assert!(!training::persistence::close_pending());
    assert!(owner.live());
    assert_eq!(std::fs::read(invalid).unwrap(), b"unchanged");
    owner.close();
    assert!(!owner.live(), "a new explicit close is a separate decision");
    eprintln!("PN_TRAINING_CLOSE_FAILURE_AFTER visible_error=1 delayed_exit=0 explicit_close=1");
}

fn natural_finish(fixed: bool) {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let root = Root::new(if fixed { "native-fixed" } else { "native-eof" });
    let (training, chart, player, run) = active(Some(&root.0), fixed);
    let owner = Owner::new(source::history_owner_tests::app(
        training,
        chart,
        player,
        root.0.join("synthetic.mid"),
    ));
    let length = APP.with(|slot| {
        slot.borrow()
            .as_ref()
            .unwrap()
            .practice
            .as_ref()
            .unwrap()
            .length
    });
    run.publish(Phase::Finished, length);
    eprintln!("PN_TRAINING_CLOSE_EOF_BOUNDARY fixed={fixed} last_refresh=Playing actual=Finished");
    owner.close();
    let outcome = APP.with(|slot| {
        let mut slot = slot.borrow_mut();
        let training = slot.as_mut().unwrap().practice.as_mut().unwrap();
        // The original admits its summary only here, after native close.
        // Candidate cleanup is idempotent because WM_CLOSE already settled it.
        training.close_history();
        training.review_candidate.as_ref().unwrap().snapshot.outcome
    });
    eprintln!("PN_TRAINING_CLOSE_EOF_CAPTURED fixed={fixed} outcome={outcome:?}");
    assert_eq!(
        outcome,
        ReviewOutcome::Completed,
        "PN_TRAINING_CLOSE_LOST_FINISHED"
    );
    await_publication();
    if owner.live() {
        owner.close();
    }
    assert!(!owner.live());
    saved(&root.0, usize::from(!fixed), usize::from(fixed));
    eprintln!("PN_TRAINING_CLOSE_EOF_AFTER fixed={fixed} completed=1 duplicate=0");
}

#[test]
fn native_close_preserves_unpolled_adaptive_finished() {
    natural_finish(false);
}

#[test]
fn native_close_preserves_unpolled_fixed_finished() {
    natural_finish(true);
}
