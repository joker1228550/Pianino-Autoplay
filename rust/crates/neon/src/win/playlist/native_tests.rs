//! Each case runs in its own Windows process. The isolated environment points
//! to repository-owned basic fixtures; output uses held or simulated workers.
use super::*;
use std::{ffi::OsString, sync::mpsc, time::Duration};

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}

struct Native {
    app: App,
    fixture: super::tests::Fixture,
    hwnd: Handle,
    previous_library: Option<OsString>,
}
impl Native {
    fn new() -> Self {
        let fixture = super::tests::Fixture::new();
        let previous_library = std::env::var_os("PIANINO_LIBRARY_DIR");
        // The exact-case native runner starts a separate process for this
        // ignored test. No worker exists while this environment is changed.
        unsafe { std::env::set_var("PIANINO_LIBRARY_DIR", &fixture.directory) };
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Queue ownership").as_ptr(),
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
        let mut app = calibrate::lifetime_tests::fixture_app();
        app.bank = fixture.bank.clone();
        app.focused = true;
        app.book.open = false;
        music::open(hwnd, &mut app);
        assert!(
            app.music.is_some(),
            "native library did not open: {:?}",
            app.hud_error
        );
        Self {
            app,
            fixture,
            hwnd,
            previous_library,
        }
    }
    fn deck(&mut self) -> &mut Deck {
        &mut self.app.music.as_mut().unwrap().deck
    }
    fn dispatch(&mut self, message: u32, key: usize) {
        crate::win::route(self.hwnd, message, key, 0, &mut self.app);
        after_message(self.hwnd, &mut self.app);
    }
    fn until(&mut self, ready: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            poll_completed(&mut self.app);
            after_message(self.hwnd, &mut self.app);
            if ready(&self.app) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "native queue owners did not complete"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        drain_on_shutdown(&mut self.app);
        self.app.music = None;
        // All tested readers have joined before restoring the isolated env.
        unsafe {
            if let Some(value) = &self.previous_library {
                std::env::set_var("PIANINO_LIBRARY_DIR", value);
            } else {
                std::env::remove_var("PIANINO_LIBRARY_DIR");
            }
            DestroyWindow(self.hwnd);
        }
    }
}

#[test]
#[ignore = "isolated native L05 library selection and stale UIA without physical output"]
fn queue_library_add_controls_preserve_selection_and_refuse_retired_or_changed_selection() {
    let mut case = Native::new();
    let original = case.app.book.project.snapshot();
    let panel = case.app.music.as_mut().unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let songs = ["neon-etude.mid", "t05-streams.autoplay"].map(|name| {
        let path = fixture.join(name).canonicalize().unwrap();
        let hash = pianino_midi::project_file::sha256(&std::fs::read(&path).unwrap());
        (path, hash)
    });
    panel.lib.add(songs.to_vec()).unwrap();
    panel.view.filter(&panel.lib, None);
    panel.view.set_mark(2, true);
    panel.deck.save(Queue::default()).unwrap();
    let library_before = std::fs::read(case.fixture.directory.join("music.pnlib")).unwrap();
    open(case.hwnd, &mut case.app).unwrap();
    assert_eq!(case.deck().library_selection_count(), 2);
    let append = case.deck().access(Append).unwrap();
    let insert = case.deck().access(Insert).unwrap();
    case.deck().focus = Remove;
    case.dispatch(0x100, 9);
    assert_eq!(case.deck().focus, Insert);
    case.dispatch(0x100, 9);
    assert_eq!(case.deck().focus, Append);
    case.dispatch(0x100, 13);
    assert_eq!(case.deck().queue.items.len(), 2);
    assert_eq!(case.deck().queue.current, None);
    assert_eq!(case.deck().phase, Phase::Ready);
    case.deck().select(1);
    accessibility_invoke(case.hwnd, &mut case.app, &insert).unwrap();
    assert_eq!(case.deck().selected(), Some(2));
    assert_eq!(case.deck().queue.current, None);
    assert_eq!(case.deck().ownership.starts, 0);
    let saved = std::fs::read(case.fixture.directory.join("queue.pnq")).unwrap();
    accessibility_invoke(case.hwnd, &mut case.app, &append).unwrap();
    assert_eq!(
        std::fs::read(case.fixture.directory.join("queue.pnq")).unwrap(),
        saved
    );
    case.app.music.as_mut().unwrap().view.set_mark(2, false);
    assert_eq!(
        accessibility_invoke(case.hwnd, &mut case.app, &append),
        Err(AccessError::Unavailable)
    );
    case.app.music.as_mut().unwrap().view.set_mark(2, true);
    close(case.hwnd, &mut case.app);
    open(case.hwnd, &mut case.app).unwrap();
    assert_eq!(
        accessibility_invoke(case.hwnd, &mut case.app, &insert),
        Err(AccessError::Unavailable)
    );
    assert!(original.matches(&case.app.book.project));
    assert_eq!(
        std::fs::read(case.fixture.directory.join("music.pnlib")).unwrap(),
        library_before
    );
}

#[test]
#[ignore = "isolated native library close and named game preparation"]
fn deferred_library_mode_keeps_exact_intent_until_join_and_window_close_revokes_it() {
    for cancelled in [false, true] {
        let mut case = Native::new();
        let identity = (
            1,
            pianino_midi::project_file::sha256(case.app.book.project.bytes()),
        );
        case.app.music_link = Some(identity);
        let original = case.app.book.project.snapshot();
        let (entered, ready) = mpsc::channel();
        let (release, waiting) = mpsc::channel();
        let deck = case.deck();
        deck.info = Some(
            deck.info_lane
                .submit(move |stop| {
                    entered.send(()).unwrap();
                    waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                    assert!(stop.load(Ordering::Acquire));
                    HashMap::new()
                })
                .unwrap(),
        );
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        music::close(case.hwnd, &mut case.app);
        assert!(defer_performance_close(
            &mut case.app,
            identity,
            workspace::Mode::Manual
        ));
        for _ in 0..3 {
            poll_completed(&mut case.app);
            after_message(case.hwnd, &mut case.app);
            assert!(case.app.music.is_some() && !case.app.game.open);
            let intent = case
                .deck()
                .ownership
                .performance_after_close
                .as_ref()
                .unwrap();
            assert_eq!(intent.identity, identity);
            assert_eq!(intent.mode, workspace::Mode::Manual);
        }
        if cancelled {
            cancel_for_window_close(case.hwnd, &mut case.app);
            assert!(case.deck().ownership.performance_after_close.is_none());
        }
        release.send(()).unwrap();
        case.until(|app| app.music.is_none());
        assert!(original.matches(&case.app.book.project));
        if cancelled {
            assert!(!case.app.game.open && case.app.game.acapella.is_none());
        } else {
            let deadline = Instant::now() + Duration::from_secs(10);
            while case.app.game.loading() {
                assert!(
                    Instant::now() < deadline,
                    "deferred review did not complete"
                );
                game::tick(case.hwnd, &mut case.app);
                std::thread::yield_now();
            }
            let panel = case.app.game.acapella.as_ref().unwrap();
            assert_eq!(
                panel.profile.mode,
                pianino_neon::acapella::profile::Mode::Chords
            );
            assert!(!panel.live_active() && !case.app.player.read().0.busy());
            game::command(case.hwnd, &mut case.app, 27);
            game::command(case.hwnd, &mut case.app, 27);
            assert!(!case.app.game.open);
        }
        assert!(!case.fixture.directory.join("P09/acapella.v1").exists());
    }
}

#[test]
#[ignore = "isolated native queue Stop/focus/close ordering, no physical endpoint"]
fn prepared_queue_never_starts_before_the_current_stop_focus_or_close_message() {
    for (message, key) in [(0x100, 0x73), (0x08, 0), (0x10, 0)] {
        let mut case = Native::new();
        let original = case.app.book.project.bytes().to_vec();
        let track = case.fixture.prepared(2, 0);
        let deck = case.deck();
        deck.enter();
        deck.phase = Phase::Opening;
        deck.ownership.ready = Some((deck.ownership.generation, track));
        assert!(deck.enabled(Stop));
        case.dispatch(message, key);
        assert!(case.deck().active.is_none());
        assert!(case.deck().ownership.ready.is_none());
        assert_eq!(case.deck().ownership.starts, 0);
        assert_eq!(case.app.player.read().0, Phase::Ready);
        assert_eq!(case.app.book.project.bytes(), original);
    }
}

#[test]
#[ignore = "isolated native library close and admission with real held owners"]
fn library_close_keeps_reader_and_output_until_join_and_blocks_competing_start() {
    let mut case = Native::new();
    let original = case.app.book.project.bytes().to_vec();
    let (player, output_release, output_finished) =
        crate::runtime::shutdown_tests::held_player(Phase::Playing, Ok(()));
    case.deck().active = Some(Active {
        generation: 0,
        player,
        start: 0,
        speed: 100,
        frames: 1000,
    });
    let (entered, ready) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    let deck = case.deck();
    deck.loading = Some(
        deck.play_lane
            .submit(move |stop| {
                entered.send(()).unwrap();
                waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                assert!(stop.load(Ordering::Acquire));
                None
            })
            .unwrap(),
    );
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    music::close(case.hwnd, &mut case.app);
    assert!(case.app.music.is_some() && case.deck().closing());
    assert!(!music::accessibility_snapshot(&case.app));
    assert!(!music::accessibility_value(
        &mut case.app,
        "stale library query"
    ));
    assert!(!music::accessibility_select(&mut case.app, 1, 0));
    assert!(!source::external_available(&case.app));
    crate::win::action(case.hwnd, &mut case.app, 0);
    assert_eq!(case.app.player.read().0, Phase::Ready);
    assert!(!output_finished.load(Ordering::Acquire));
    output_release.send(()).unwrap();
    case.until(|app| {
        app.music
            .as_ref()
            .is_some_and(|p| p.deck.ownership.retired.is_none())
    });
    assert!(case.app.music.is_some() && case.deck().play_lane.busy());
    release.send(()).unwrap();
    case.until(|app| app.music.is_none());
    assert!(output_finished.load(Ordering::Acquire));
    assert!(source::external_available(&case.app));
    assert_eq!(case.app.book.project.bytes(), original);
    let (_, saved) = Store::open(case.fixture.directory.clone()).unwrap();
    assert_eq!(saved.current, Some(1));
    assert_eq!(saved.position, 100);
}

#[test]
#[ignore = "isolated native automatic queue transition after output teardown"]
fn teardown_failure_cancels_automatic_next_but_preserves_new_explicit_request() {
    for automatic in [true, false] {
        let mut case = Native::new();
        let (player, release, _) = crate::runtime::shutdown_tests::held_player(
            Phase::Finished,
            Err(crate::runtime::ShutdownError::Output(
                "late reset failure".into(),
            )),
        );
        let sources = Sources::new(
            case.app.music.as_ref().unwrap(),
            case.app.bank.clone(),
            Tone::Classic,
        );
        let deck = case.deck();
        deck.ownership.generation = 2;
        deck.active = Some(Active {
            generation: 1,
            player,
            start: 0,
            speed: 100,
            frames: 1000,
        });
        deck.halt();
        deck.ownership.next = Some(PendingRead {
            generation: 2,
            automatic,
            sources,
            ids: vec![2],
        });
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while case.deck().ownership.retired.is_some() {
            case.deck().reap(false);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(case.deck().ownership.next.is_none(), automatic);
        assert_eq!(case.deck().ownership.failures.len(), 1);
        assert_eq!(case.deck().ownership.starts, 0);
        if automatic {
            assert_eq!(case.deck().phase, Phase::Error);
        }
    }
}

#[test]
#[ignore = "isolated native queue terminal drain and durable late failure"]
fn terminal_diagnostics_join_queue_owner_before_recording_its_final_fault() {
    let mut case = Native::new();
    let directory = case.fixture.directory.join("diagnostic");
    std::fs::create_dir(&directory).unwrap();
    case.app.diagnostic = Some(crate::diagnostics::Logger::start(directory.clone()).unwrap());
    let (player, release, finished) = crate::runtime::shutdown_tests::held_player(
        Phase::Paused,
        Err(crate::runtime::ShutdownError::Output(
            "late queue output failure".into(),
        )),
    );
    case.deck().active = Some(Active {
        generation: 0,
        player,
        start: 0,
        speed: 100,
        frames: 1000,
    });
    music::close(case.hwnd, &mut case.app);
    assert!(!finished.load(Ordering::Acquire));
    release.send(()).unwrap();
    crate::win::finish_app_diagnostics(case.hwnd, &mut case.app, crate::diagnostics::Kind::Closed);
    assert!(finished.load(Ordering::Acquire));
    assert!(case.app.diagnostic.is_none());
    assert!(case.deck().stopped_owners());
    let sidecar = std::fs::read_dir(&directory)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "pnfault"))
        .unwrap();
    let journal = std::fs::read(sidecar.with_extension("pndiag")).unwrap();
    let report =
        crate::diagnostics::faults::report(&std::fs::read(sidecar).unwrap(), &[&journal]).unwrap();
    assert_eq!(
        report.last,
        Some(crate::diagnostics::faults::Fault {
            operation: crate::diagnostics::faults::Operation::QueueAudition,
            reason: crate::diagnostics::faults::Reason::OutputStream,
        })
    );
}
