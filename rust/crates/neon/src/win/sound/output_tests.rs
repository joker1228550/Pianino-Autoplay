//! Retained private sound owners and production window admission. The test
//! score is one isolated note; CI players do not open a physical endpoint.
use super::*;
use crate::runtime::{ShutdownError, shutdown_tests::held_player};
use std::{
    fs,
    sync::mpsc,
    time::{Duration, Instant},
};

fn ready_panel() -> Panel {
    let mut panel = Panel::new("sound-output-ownership.mid".into());
    panel.open = true;
    panel.levels = Some(Levels {
        gains: [1., 0.8],
        frames: [44_100, 44_100],
    });
    panel.length();
    panel
}

fn held(panel: &mut Panel, outcome: Result<(), ShutdownError>) -> mpsc::Sender<()> {
    let (player, release, _) = held_player(Phase::Paused, outcome);
    panel.player = Some(player);
    panel.output_generation = 7;
    panel.output_error_generation = 7;
    panel.phase = Phase::Paused;
    release
}

fn wait(panel: &mut Panel) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while panel.output.retiring() {
        panel.poll();
        assert!(
            Instant::now() < deadline,
            "private sound owner did not join"
        );
        std::thread::yield_now();
    }
}

#[test]
fn stop_retains_actual_output_and_preserves_late_failure_or_panic_once() {
    for (outcome, reason) in [
        (
            ShutdownError::Output("late A/B device reset failure".into()),
            Reason::OutputStream,
        ),
        (ShutdownError::WorkerPanic, Reason::WorkerPanic),
    ] {
        let mut panel = ready_panel();
        let release = held(&mut panel, Err(outcome));
        panel.stop();
        panel.poll();
        assert!(panel.player.is_none() && panel.owned());
        assert_eq!(panel.phase, Phase::Stopping);
        assert!(!panel.enabled(13) && !panel.enabled(OUTPUT));
        assert!(panel.output_faults.is_empty() && !panel.error);
        release.send(()).unwrap();
        wait(&mut panel);
        assert!(!panel.owned() && panel.error);
        assert_eq!(
            std::mem::take(&mut panel.output_faults),
            vec![Fault {
                operation: Operation::SoundAudition,
                reason,
            }]
        );
        panel.drain();
        panel.drain();
        assert!(panel.output_faults.is_empty());
    }
}

fn pending_request() -> Listen {
    let score =
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x50\x60\x80\x3c\0\0\xff\x2f\0";
    Listen {
        song: pianino_midi::parse(score).unwrap(),
        bank: Arc::new(super::lifetime_tests::bank()),
        ci: true,
        duration: 44_100,
        anchor: 100,
        tone: Tone::Expressive,
        gain: 0.8,
        bank_selection: BankSelection::Builtin,
        route: crate::runtime::Route::default(),
    }
}

#[test]
fn replacement_waits_for_join_and_old_failure_preserves_the_new_draft() {
    let mut panel = ready_panel();
    let release = held(
        &mut panel,
        Err(ShutdownError::Output("previous output failed".into())),
    );
    panel.stop();
    let generation = panel.output.request(pending_request()).unwrap();
    panel.output_error_generation = generation;
    panel.status = "Current selected variant".into();
    panel.poll();
    assert!(panel.output.take_ready().is_none());
    assert!(panel.player.is_none() && panel.output.retiring());
    release.send(()).unwrap();
    wait(&mut panel);
    assert_eq!(panel.status, "Current selected variant");
    assert!(!panel.error);
    assert_eq!(panel.output_faults.len(), 1);
    let (ready, request) = panel.output.take_ready().unwrap();
    assert_eq!(ready, generation);
    assert_eq!(request.anchor, 100);
    assert_eq!(request.tone, Tone::Expressive);
    assert!(!panel.owned());
}

#[test]
fn focus_loss_and_stop_revoke_queued_replacement_without_releasing_old_output() {
    for focus in [true, false] {
        let mut panel = ready_panel();
        let release = held(&mut panel, Ok(()));
        panel.stop();
        panel.output.request(pending_request()).unwrap();
        if focus {
            panel.pause_for_focus();
        } else {
            panel.stop();
        }
        panel.poll();
        assert!(panel.output.retiring() && !panel.output.pending());
        release.send(()).unwrap();
        wait(&mut panel);
        assert!(!panel.owned() && panel.output.take_ready().is_none());
        assert!(!panel.error && panel.output_faults.is_empty());
    }
}

#[test]
fn ordinary_window_close_waits_for_output_join_and_updater_refusal_keeps_intent() {
    let mut panel = ready_panel();
    let release = held(&mut panel, Ok(()));
    assert!(panel.request_window_close(false));
    assert!(panel.player.is_some() && !panel.output.retiring());
    assert!(!panel.close_window_after_job);
    assert!(panel.request_window_close(true));
    assert!(panel.player.is_none() && panel.output.retiring());
    assert!(panel.request_window_close(false));
    assert!(panel.close_window_after_job);
    assert!(!panel.take_window_close(false));
    release.send(()).unwrap();
    wait(&mut panel);
    assert!(!panel.take_window_close(true));
    assert!(panel.take_window_close(false));
    assert!(!panel.take_window_close(false));
}

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}
struct Window(Handle);
impl Window {
    fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Sound output lifecycle regression").as_ptr(),
                0x00cf0000,
                0,
                0,
                900,
                650,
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
impl Drop for Window {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}
fn app() -> App {
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.sound = ready_panel();
    app.keys = sc::Bindings::extended();
    app
}
fn dispatch(hwnd: Handle, app: &mut App, msg: u32, key: usize) {
    crate::win::route(hwnd, msg, key, 0, app);
    // Same post-dispatch boundary as window_proc: cancellation runs first.
    watch(hwnd, app);
}
fn until(hwnd: Handle, app: &mut App, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(app) {
        watch(hwnd, app);
        assert!(
            Instant::now() < deadline,
            "native sound owner did not complete"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "isolated native sound command routes, local basic fixture and simulated output"]
fn native_a_b_replacement_joins_before_start_and_preserves_source_and_main_transport() {
    let window = Window::new();
    let mut app = app();
    let original = app.book.project.bytes().to_vec();
    app.sound.anchor = 100;
    dispatch(window.0, &mut app, 0x100, 0x41);
    until(window.0, &mut app, |app| app.sound.player.is_some());
    let generation = app.sound.output_generation;
    dispatch(window.0, &mut app, 0x100, 0x42);
    until(window.0, &mut app, |app| {
        app.sound.player.is_some() && app.sound.output_generation > generation
    });
    assert_eq!(app.sound.anchor, 100);
    assert_eq!(app.sound.tone(), Tone::Expressive);
    assert!(!app.sound.output.busy());
    assert_eq!(app.book.project.bytes(), original);
    assert_eq!(app.player.read().0, Phase::Ready);
    dispatch(window.0, &mut app, 0x100, 0x73);
    until(window.0, &mut app, |app| !busy(app));
    assert_eq!(app.book.project.bytes(), original);
    assert_eq!(app.player.read().0, Phase::Ready);
}

#[test]
#[ignore = "isolated native sound stop, focus and close routes, no physical output"]
fn joined_replacement_does_not_start_on_stop_escape_focus_loss_minimize_or_close() {
    for (msg, key) in [(0x100, 0x73), (0x100, 27), (0x08, 0), (0x05, 1), (0x10, 0)] {
        let window = Window::new();
        let mut app = app();
        let release = held(&mut app.sound, Ok(()));
        app.sound
            .listen(&app.book.project, &app.bank, true)
            .unwrap();
        release.send(()).unwrap();
        wait(&mut app.sound);
        assert!(app.sound.player.is_none() && app.sound.output.pending());
        dispatch(window.0, &mut app, msg, key);
        assert!(app.sound.player.is_none() && !busy(&app));
        assert_eq!(app.player.read().0, Phase::Ready);
    }
}

#[test]
#[ignore = "isolated native sound drain admission, no physical output"]
fn hidden_sound_output_blocks_competing_starts_until_terminal_join() {
    let window = Window::new();
    let mut app = app();
    let release = held(&mut app.sound, Ok(()));
    app.sound.stop();
    app.sound.open = false;
    assert!(busy(&app) && !source::external_available(&app));
    assert!(!assist_settings::source_available(&app));
    assert!(!game::entry_available(&app));
    assert!(!lesson::start(&mut app));
    assert!(blocks_transport(&app, 0, Phase::Ready));
    assert!(blocks_transport(&app, 1, Phase::Paused));
    assert!(!blocks_transport(&app, 1, Phase::Playing));
    assert!(!blocks_transport(&app, 2, Phase::Paused));
    crate::win::action(window.0, &mut app, 0);
    assert_eq!(app.player.read().0, Phase::Ready);
    release.send(()).unwrap();
    until(window.0, &mut app, |app| !busy(app));
    assert!(source::external_available(&app));
}

#[test]
#[ignore = "isolated native sound source identity, no physical output"]
fn changed_source_during_retirement_keeps_new_draft_and_original_failure() {
    let window = Window::new();
    let mut app = app();
    let release = held(
        &mut app.sound,
        Err(ShutdownError::Output(
            "previous document output failed".into(),
        )),
    );
    app.sound.output_stamp = Some(ListenStamp {
        project: app.book.project.snapshot(),
        bank: app.bank.clone(),
        game: None,
    });
    app.sound.stop();
    app.book = crate::notes::Book::read(
        Path::new("changed-sound-source.mid"),
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3e\x50\x60\x80\x3e\0\0\xff\x2f\0",
    )
    .unwrap();
    app.sound.status = "Current document draft".into();
    watch(window.0, &mut app);
    assert_eq!(app.sound.output_error_generation, 0);
    release.send(()).unwrap();
    // Read the production Panel completion before the App drains diagnostic
    // events, so the exact stale failure can be asserted independently.
    wait(&mut app.sound);
    assert_eq!(app.sound.status, "Current document draft");
    assert!(!app.sound.error);
    assert_eq!(
        app.sound.output_faults,
        vec![Fault {
            operation: Operation::SoundAudition,
            reason: Reason::OutputStream,
        }]
    );
}

#[test]
#[ignore = "isolated native sound terminal journal, no physical output"]
fn post_pump_shutdown_joins_output_and_retains_late_failure_in_final_journal() {
    let mut app = app();
    let directory = std::env::temp_dir().join(format!(
        "pianino-sound-output-journal-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&directory).unwrap();
    app.diagnostic = Some(crate::diagnostics::Logger::start(directory.clone()).unwrap());
    let release = held(
        &mut app.sound,
        Err(ShutdownError::Output("late sound shutdown failure".into())),
    );
    app.sound.stop();
    release.send(()).unwrap();
    drain_on_shutdown(&mut app);
    assert!(!busy(&app));
    assert!(app.sound.error);
    assert_eq!(
        app.hud_error.as_deref(),
        Some("late sound shutdown failure")
    );
    drain_on_shutdown(&mut app);
    let logger = app.diagnostic.take().unwrap();
    assert!(logger.finish(
        crate::diagnostics::Kind::Closed,
        crate::diagnostics::Snapshot::default()
    ));
    let sidecar = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|s| s == "pnfault"))
        .unwrap();
    let journal = fs::read(sidecar.with_extension("pndiag")).unwrap();
    let report =
        crate::diagnostics::faults::report(&fs::read(&sidecar).unwrap(), &[&journal]).unwrap();
    assert_eq!(
        report.last,
        Some(Fault {
            operation: Operation::SoundAudition,
            reason: Reason::OutputStream,
        })
    );
    fs::remove_dir_all(directory).unwrap();
}
