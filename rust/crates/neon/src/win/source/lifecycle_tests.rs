//! Isolated native HWND and production command routing, with repository-owned
//! one-note/bank fixtures. This is not a physical endpoint acceptance test.
use super::*;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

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
                wide("Source lifecycle regression").as_ptr(),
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
    app.book.open = true;
    app.keys = sc::Bindings::extended();
    app
}
fn dispatch(hwnd: Handle, app: &mut App, msg: u32, key: usize) {
    crate::win::route(hwnd, msg, key, 0, app);
    // Same post-dispatch publication boundary as the top-level window proc.
    super::super::watch(hwnd, app);
}
fn until(hwnd: Handle, app: &mut App, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(app) {
        super::super::watch(hwnd, app);
        assert!(
            Instant::now() < deadline,
            "native source owner did not complete"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn held(app: &mut App, failing: bool) -> mpsc::Sender<()> {
    let project = app.book.project.clone();
    let bank = app.bank.clone();
    let tone = app.sound.applied;
    let (entered, ready) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    request(
        app,
        1,
        Box::new(move || {
            entered.send(()).unwrap();
            waiting.recv_timeout(Duration::from_secs(5)).unwrap();
            if failing {
                return Err("late source preparation failure".into());
            }
            audition::Prepared::project(&project, false, &bank, tone, false, |_| Ok(None))
        }),
    )
    .unwrap();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    release
}

#[test]
#[ignore = "isolated native App source route; local fixtures and simulated output"]
fn native_a_b_route_keeps_original_bytes_and_replaces_only_after_output_join() {
    let window = Window::new();
    let mut app = app();
    let original = app.book.project.bytes().to_vec();
    assert_eq!(app.keys.resolve(sc::NOTES, 0x41), Some(0x41));
    dispatch(window.0, &mut app, 0x100, 0x41);
    until(window.0, &mut app, |app| {
        app.audition.as_ref().is_some_and(|(which, _)| *which == 1)
    });
    let first = app.source_audition.starts;
    dispatch(window.0, &mut app, 0x100, 0x42);
    until(window.0, &mut app, |app| {
        app.audition.as_ref().is_some_and(|(which, _)| *which == 2)
    });
    assert_eq!(app.source_audition.starts, first + 1);
    assert!(!app.source_audition.owner.busy());
    assert_eq!(app.book.project.bytes(), original);
    dispatch(window.0, &mut app, 0x100, 0x73); // The configured F4 Stop.
    until(window.0, &mut app, |app| !super::super::busy(app));
    assert_eq!(app.player.read().0, Phase::Ready);
    assert_eq!(app.book.project.bytes(), original);
}

#[test]
#[ignore = "isolated native App source cancellation route, no physical output"]
fn finished_ready_source_never_starts_on_stop_escape_focus_loss_or_window_close() {
    for (msg, key) in [(0x100, 0x73), (0x100, 27), (0x08, 0), (0x10, 0)] {
        let window = Window::new();
        let mut app = app();
        let release = held(&mut app, false);
        assert!(
            canvas::Layout::new(900, 650, 96)
                .accessible_source(&app)
                .iter()
                .any(|button| button.0 == sc::STOP)
        );
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.source_audition.owner.ready_for_test() {
            super::super::poll_completed(window.0, &mut app);
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(app.source_audition.starts, 0);
        dispatch(window.0, &mut app, msg, key);
        assert!(app.audition.is_none());
        assert_eq!(app.source_audition.starts, 0);
        assert!(!super::super::busy(&app));
    }
}

#[test]
#[ignore = "isolated native App output admission, no physical output"]
fn hidden_source_drain_blocks_other_outputs_but_keeps_its_stop_route() {
    let window = Window::new();
    let mut app = app();
    let release = held(&mut app, false);
    dispatch(window.0, &mut app, 0x100, 27);
    assert!(!app.book.open && app.audition.is_none() && super::super::busy(&app));
    assert!(super::super::available(&app));
    assert!(!super::super::external_available(&app));
    assert!(!assist_settings::source_available(&app));
    assert!(!game::entry_available(&app));
    assert!(!game::assist_available(&app));
    crate::win::action(window.0, &mut app, 0);
    assert_eq!(app.player.read().0, Phase::Ready);
    calibrate::command(window.0, &mut app, 0x75);
    sound::open(window.0, &mut app);
    music::open(window.0, &mut app);
    rehearsal::open(window.0, &mut app);
    game::open(window.0, &mut app);
    assert!(manual::enter_local(window.0, &mut app).is_err());
    assert!(
        !app.calibration.active()
            && !app.sound.open
            && app.music.is_none()
            && app.midi.step == 0
            && !app.game.open
    );
    assert!(super::super::blocks_transport(&app, 1, Phase::Paused));
    assert!(!super::super::blocks_transport(&app, 1, Phase::Playing));
    assert!(!super::super::blocks_transport(&app, 2, Phase::Paused));
    release.send(()).unwrap();
    until(window.0, &mut app, |app| !super::super::busy(app));
    assert!(super::super::external_available(&app));
}

#[test]
#[ignore = "isolated native App source identity and durable failure"]
fn stale_source_failure_preserves_new_draft_and_reaches_terminal_diagnostics() {
    let window = Window::new();
    let mut app = app();
    let directory = std::env::temp_dir().join(format!(
        "pianino-source-lifecycle-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    app.diagnostic = Some(crate::diagnostics::Logger::start(directory.clone()).unwrap());
    let release = held(&mut app, true);
    dispatch(window.0, &mut app, 0x100, 13); // Existing note-draft route.
    assert!(app.book.draft.is_some());
    app.book.export_note = Some("Current independent draft".into());
    release.send(()).unwrap();
    super::super::drain_on_shutdown(&mut app);
    assert_eq!(
        app.book.export_note.as_deref(),
        Some("Current independent draft")
    );
    assert!(!app.book.error && app.audition.is_none());
    let logger = app.diagnostic.take().unwrap();
    assert!(logger.finish(
        crate::diagnostics::Kind::Closed,
        crate::diagnostics::Snapshot::default()
    ));
    let sidecar = std::fs::read_dir(&directory)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|s| s == "pnfault"))
        .unwrap();
    let journal = std::fs::read(sidecar.with_extension("pndiag")).unwrap();
    let report =
        crate::diagnostics::faults::report(&std::fs::read(&sidecar).unwrap(), &[&journal]).unwrap();
    assert_eq!(
        report.last,
        Some(Fault {
            operation: Operation::SourcePreparation,
            reason: Reason::Preparation
        })
    );
    std::fs::remove_dir_all(directory).unwrap();
}
