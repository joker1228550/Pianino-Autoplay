//! Controlled native-owner tests. These sinks measure ownership and faults,
//! never physical audio latency or a human calibration response.
use super::*;
use std::sync::Mutex;

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}

struct Owner(Handle);
impl Owner {
    fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Calibration ownership regression").as_ptr(),
                0x00cf0000,
                0,
                0,
                900,
                600,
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
impl Drop for Owner {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

pub(in crate::win) fn fixture_app() -> App {
    // One isolated test note and a two-sample bank initialize the real App.
    // The idle player fixture has no scheduler or physical output thread.
    let path = PathBuf::from("calibration-admission.mid");
    let book = crate::notes::Book::read(
        &path,
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0",
    )
    .unwrap();
    let chart = Chart::new(book.project.song());
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (low, high) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for n in [first, last, first, low, high, -1, -1, 2] {
                bytes.extend(n.to_le_bytes());
            }
            bytes.extend(0_f64.to_le_bytes());
            bytes.extend(1_f64.to_le_bytes());
            bytes.extend(100_i16.to_le_bytes());
            bytes.extend((-100_i16).to_le_bytes());
        }
    }
    let desktop = desktop_settings::State::new(true);
    App {
        learning_page: false,
        settings_page: None,
        import_page: false,
        workspace: workspace::State::default(),
        notifications: notifications::Service::new(true),
        notice_observer: notice_bridge::Observer::default(),
        updates_warning: None,
        player: crate::runtime::idle_player_fixture(),
        calibration: Panel::default(),
        midi: rehearsal::Panel::new(path.clone(), true),
        sound: sound::Panel::new(path.clone()),
        game: game::Panel::new(path),
        book,
        loading: document::Loading::default(),
        bank: Arc::new(Bank::decode(&bytes).unwrap()),
        pending: None,
        audition: None,
        source_audition: source::AuditionState::default(),
        practice: None,
        assist_preferences: crate::assist_preferences::State::new(true),
        saved_review_visit: None,
        manual: None,
        focused: false,
        layer: layer::Layer::default(),
        placement: Placement::from_stored(desktop.initial.hud),
        overlay: canvas::overlay::Storage::default(),
        hud_error: None,
        hud_layer_error: crate::hud::LayerError::default(),
        import: None,
        catalog: None,
        catalog_download: None,
        catalog_library_revision: 0,
        data: None,
        countdown: 0,
        cache: canvas::Cache::default(),
        chart,
        title: "Calibration admission".into(),
        keys: sc::Bindings::default(),
        preferences: None,
        command_search: shortcuts::navigation::Owner::default(),
        desktop,
        appearance: crate::appearance_settings::State::new(),
        piano_edit: None,
        binding_error: None,
        trial: None,
        history: versions::History::new(true),
        music: None,
        cover_lane: music::covers::CoverLane::default(),
        row_information_lane: crate::library_rows::ReaderLane::default(),
        quick_music: music::quick::State::new(true),
        music_link: None,
        last_import: None,
        keyboard: keys::Mapping::Virtual,
        shifts: 0,
        duration: u64::from(RATE),
        ci: true,
        measure_full_scan: false,
        painted_text_bytes: 0,
        text_input_start: None,
        text_paint_ns: 0,
        polling: false,
        hover: None,
        focus: None,
        state: Phase::Ready,
        frame: 0,
        scrub_frame: None,
        diagnostic: None,
        pressed: None,
    }
}

#[derive(Default)]
struct Trace {
    calls: Vec<&'static str>,
    dropped: bool,
}

struct Gate {
    entered: Sender<()>,
    release: Receiver<()>,
}
impl Gate {
    fn hold(&self) {
        self.entered.send(()).unwrap();
        self.release.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}
fn gate() -> (Gate, Receiver<()>, Sender<()>) {
    let (entered, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    (
        Gate {
            entered,
            release: wait,
        },
        ready,
        release,
    )
}

struct Output {
    trace: Arc<Mutex<Trace>>,
    submit: Option<Gate>,
    failing: bool,
    drop_gate: Option<Gate>,
    panic_on_drop: bool,
}
impl Output {
    fn new(trace: Arc<Mutex<Trace>>) -> Self {
        Self {
            trace,
            submit: None,
            failing: false,
            drop_gate: None,
            panic_on_drop: false,
        }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        if let Some(gate) = &self.drop_gate {
            gate.hold();
        }
        self.trace.lock().unwrap().dropped = true;
        assert!(!self.panic_on_drop, "late output teardown panic");
    }
}
impl Sink for Output {
    fn channels(&self) -> usize {
        2
    }
    fn capacity(&self) -> usize {
        882
    }
    fn padding(&self) -> Result<usize, String> {
        Ok(0)
    }
    fn submit(&mut self, _: &[i16]) -> Result<(), String> {
        self.trace.lock().unwrap().calls.push("submit");
        if let Some(gate) = &self.submit {
            gate.hold();
        }
        if self.failing {
            // Text matching must never decide that a returned device fault
            // is cancellation, even when the token was also revoked.
            Err("Тест отменён".into())
        } else {
            Ok(())
        }
    }
    fn start(&mut self) -> Result<(), String> {
        self.trace.lock().unwrap().calls.push("start");
        Ok(())
    }
    fn pause(&mut self) -> Result<(), String> {
        panic!("unexpected pause")
    }
    fn reset(&mut self) -> Result<(), String> {
        self.trace.lock().unwrap().calls.push("reset");
        Ok(())
    }
}

fn ready(signal: &Receiver<()>) {
    signal.recv_timeout(Duration::from_secs(5)).unwrap();
}
fn retire(panel: &mut Panel) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while panel.busy() {
        panel.retire_completed();
        assert!(
            Instant::now() < deadline,
            "calibration owner was not joined"
        );
        std::thread::yield_now();
    }
}
fn wait_finished(worker: &Worker) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !worker.finished() {
        assert!(Instant::now() < deadline, "calibration output did not exit");
        std::thread::yield_now();
    }
}
fn panel(worker: Worker) -> Panel {
    Panel {
        step: Step::Sound,
        worker: Some(worker),
        ..Default::default()
    }
}

#[test]
fn cancel_keeps_opening_output_owned_and_rejects_late_profile_and_cue() {
    let (opening, started, release) = gate();
    let trace = Arc::new(Mutex::new(Trace::default()));
    let output = trace.clone();
    let worker = Worker::with_output(true, 65, move |_| {
        opening.hold();
        Ok((Output::new(output), ("late endpoint".into(), 882)))
    })
    .unwrap();
    ready(&started);
    let mut p = panel(worker);
    p.hide();
    assert!(p.busy());
    assert!(!p.retire_completed());
    assert!(p.worker.as_ref().unwrap().cue().is_err());
    assert!(p.saved.is_none() && p.config.is_none() && p.samples.is_empty());
    assert!(!trace.lock().unwrap().dropped);
    release.send(()).unwrap();
    retire(&mut p);
    let trace = trace.lock().unwrap();
    assert!(trace.dropped && trace.calls.is_empty());
    assert!(p.fault.is_none());
    assert!(p.saved.is_none() && p.config.is_none() && p.samples.is_empty());
    assert!(!p.retire_completed());
}

#[test]
fn cancelled_open_retains_real_fault_even_when_its_text_says_cancelled() {
    let (opening, started, release) = gate();
    let worker = Worker::with_output::<Output>(true, 65, move |_| {
        opening.hold();
        Err("Тест отменён".into())
    })
    .unwrap();
    ready(&started);
    let mut p = panel(worker);
    p.hide();
    release.send(()).unwrap();
    retire(&mut p);
    assert_eq!(
        p.fault,
        Some(Fault {
            operation: Operation::Calibration,
            reason: Reason::OutputOpen
        })
    );
    assert_eq!(p.message, "Тест отменён");
    assert!(!p.active() && !p.busy());
}

#[test]
fn cancelled_open_retains_late_worker_panic() {
    let (opening, started, release) = gate();
    let worker = Worker::with_output::<Output>(true, 65, move |_| {
        opening.hold();
        panic!("late open panic");
    })
    .unwrap();
    ready(&started);
    let mut p = panel(worker);
    p.hide();
    release.send(()).unwrap();
    retire(&mut p);
    assert_eq!(
        p.fault,
        Some(Fault {
            operation: Operation::Calibration,
            reason: Reason::WorkerPanic
        })
    );
    assert!(!p.active() && !p.busy());
}

fn cancelled_submit(failing: bool) -> Panel {
    let (submitting, started, release) = gate();
    let trace = Arc::new(Mutex::new(Trace::default()));
    let output = trace.clone();
    let worker = Worker::with_output(true, 65, move |_| {
        let mut sink = Output::new(output);
        sink.submit = Some(submitting);
        sink.failing = failing;
        Ok((sink, ("endpoint".into(), 882)))
    })
    .unwrap();
    assert!(matches!(
        worker.result.recv_timeout(Duration::from_secs(5)).unwrap(),
        Reply::Output(_)
    ));
    worker.cue().unwrap();
    ready(&started);
    let mut p = panel(worker);
    p.hide();
    assert!(p.busy() && !p.retire_completed());
    release.send(()).unwrap();
    retire(&mut p);
    let trace = trace.lock().unwrap();
    assert_eq!(trace.calls, ["reset", "submit"]);
    assert!(trace.dropped);
    assert!(p.samples.is_empty() && p.tick.is_none());
    p
}

#[test]
fn cancellation_during_submit_does_not_start_a_late_cue_or_create_a_fault() {
    assert!(cancelled_submit(false).fault.is_none());
}

#[test]
fn real_submit_fault_survives_concurrent_cancellation_without_a_late_cue() {
    let p = cancelled_submit(true);
    assert_eq!(p.message, "Тест отменён");
    assert_eq!(
        p.fault,
        Some(Fault {
            operation: Operation::Calibration,
            reason: Reason::OutputStream
        })
    );
}

#[test]
fn idle_output_cancel_wakes_receiver_and_joins_its_real_teardown() {
    let trace = Arc::new(Mutex::new(Trace::default()));
    let output = trace.clone();
    let worker = Worker::with_output(true, 65, move |_| {
        Ok((Output::new(output), ("endpoint".into(), 882)))
    })
    .unwrap();
    assert!(matches!(
        worker.result.recv_timeout(Duration::from_secs(5)).unwrap(),
        Reply::Output(_)
    ));
    let mut p = panel(worker);
    p.hide();
    retire(&mut p);
    assert!(trace.lock().unwrap().dropped);
    assert!(trace.lock().unwrap().calls.is_empty());
    assert!(p.fault.is_none());
}

#[test]
fn output_identity_does_not_authorize_probe_before_teardown_has_finished() {
    for panic_on_drop in [false, true] {
        let (dropping, started, release) = gate();
        let trace = Arc::new(Mutex::new(Trace::default()));
        let output = trace.clone();
        let mut worker = Worker::with_output(false, 0, move |_| {
            let mut sink = Output::new(output);
            sink.drop_gate = Some(dropping);
            sink.panic_on_drop = panic_on_drop;
            Ok((sink, ("pending probe".into(), 882)))
        })
        .unwrap();
        ready(&started);
        assert!(!worker.finished());
        release.send(()).unwrap();
        wait_finished(&worker);
        let result = worker.finish_probe();
        if panic_on_drop {
            assert_eq!(result, Err(Failure::Panicked));
        } else {
            assert_eq!(result, Ok(("pending probe".into(), 882)));
        }
        assert!(worker.work.is_none());
        assert!(trace.lock().unwrap().dropped);
        assert!(trace.lock().unwrap().calls.is_empty());
    }
}

#[test]
fn updater_close_never_creates_ordinary_exit_and_keeps_existing_user_intent() {
    for ordinary in [false, true] {
        let (opening, started, release) = gate();
        let worker = Worker::with_output::<Output>(true, 65, move |_| {
            opening.hold();
            Err("late endpoint fault".into())
        })
        .unwrap();
        ready(&started);
        let mut p = panel(worker);
        p.samples = vec![45_000];
        p.pending = true;
        p.message = "active calibration draft".into();
        assert!(p.request_window_close(ordinary));
        assert!(p.request_window_close(false));
        assert!(!p.take_window_close());
        if !ordinary {
            assert!(p.step == Step::Sound);
            assert_eq!(p.samples, [45_000]);
            assert!(p.pending);
            assert_eq!(p.message, "active calibration draft");
            assert!(!p.worker.as_ref().unwrap().stopping());
            p.hide();
        }
        release.send(()).unwrap();
        retire(&mut p);
        assert_eq!(p.take_window_close(), ordinary);
        assert!(!p.take_window_close());
        assert!(p.fault.is_some());
        p.close_after_worker = true;
        assert!(!p.request_window_close(true));
        assert!(!p.take_window_close());
    }
}

#[test]
fn shutdown_join_captures_late_fault_once_and_keeps_saved_calibration() {
    let (opening, started, release) = gate();
    let worker = Worker::with_output::<Output>(true, 65, move |_| {
        opening.hold();
        Err("late shutdown fault".into())
    })
    .unwrap();
    ready(&started);
    let mut p = panel(worker);
    let config = Config {
        input: "keyboard".into(),
        device: "fixture".into(),
        layout: "layout".into(),
        display: "display".into(),
        output: "old endpoint".into(),
        buffer: 882,
        rate: RATE,
    };
    p.saved = Some(
        Profile::draft(
            config.clone(),
            &[35_000; MIN_TRIALS],
            &[170_000; MIN_TRIALS],
            Method::Screen,
        )
        .unwrap(),
    );
    p.config = Some(config);
    let identity = p.saved.as_ref().unwrap().identity();
    p.hide();
    release.send(()).unwrap();
    p.finish_worker();
    assert!(!p.busy());
    assert_eq!(p.saved.as_ref().unwrap().identity(), identity);
    assert!(p.config.is_some());
    let fault = p.fault.take().unwrap();
    assert_eq!(fault.reason, Reason::OutputOpen);
    p.finish_worker();
    assert!(p.fault.is_none());
}

#[test]
#[ignore = "isolated native App admission, no physical output or musical input"]
fn hidden_calibration_blocks_app_starts_and_resume_but_keeps_pause_and_stop() {
    let owner = Owner::new();
    let mut app = fixture_app();
    // Learning requires both a human part and accompaniment. The general
    // one-note App fixture cannot satisfy that ordinary admission rule.
    // Four basic two-note attacks use the same setup as portable Training
    // regressions; keep the actual preparation and all blocking assertions.
    let mut track = Vec::new();
    for _ in 0..4 {
        track.extend([
            100, 144, 48, 70, 0, 144, 60, 85, 20, 128, 48, 0, 0, 128, 60, 0,
        ]);
    }
    track.extend([0, 255, 47, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
    bytes.extend((track.len() as u32).to_be_bytes());
    bytes.extend(track);
    app.book =
        crate::notes::Book::read(&PathBuf::from("calibration-learning.mid"), &bytes).unwrap();
    app.chart = Chart::new(app.book.project.song());
    app.duration = app
        .book
        .project
        .song()
        .tempo_map
        .tick_to_frame(app.book.project.song().duration_ticks, RATE)
        .unwrap();
    assert!(source::available(&app));
    assert!(assist_settings::source_available(&app));
    let mut training = Training::new(
        app.book.project.song(),
        &app.chart,
        app.duration,
        "easy",
        100,
        true,
    )
    .unwrap();
    assert!(training.session.assigned().iter().any(|&human| human));
    assert!(training.session.assigned().iter().any(|&human| !human));
    training.desk = Some(crate::desk::Desk::new(
        &training.song,
        &training.session,
        false,
        false,
    ));
    app.practice = Some(training);
    app.workspace.learning = true;
    assert!(workspace::learning::enabled(
        &app,
        workspace::learning::Control::Start
    ));
    let (opening, started, release) = gate();
    let trace = Arc::new(Mutex::new(Trace::default()));
    let output = trace.clone();
    let worker = Worker::with_output(true, 65, move |_| {
        opening.hold();
        Ok((Output::new(output), ("held endpoint".into(), 882)))
    })
    .unwrap();
    ready(&started);
    app.calibration = panel(worker);
    app.calibration.hide();
    assert!(app.calibration.busy() && !app.calibration.active());
    assert!(!assist_settings::source_available(&app));
    assert!(!workspace::learning::enabled(
        &app,
        workspace::learning::Control::Start
    ));
    assert!(!lesson::enabled(&app, 0x42));
    assert!(!lesson::start(&mut app));
    workspace::learning::start(owner.0, &mut app);
    crate::win::action(owner.0, &mut app, 0);
    assert_eq!(app.player.read().0, Phase::Ready);
    assert!(workspace::assessment_inline_selection(&app));
    assert!(!app.practice.as_ref().unwrap().active);
    assert!(
        app.practice
            .as_ref()
            .unwrap()
            .desk
            .as_ref()
            .unwrap()
            .backup
            .is_none()
    );
    assert!(trace.lock().unwrap().calls.is_empty());

    // A pre-existing silent count-in exercises the actual shared transport
    // path without scheduling another output. Pause and Stop remain live;
    // an explicit resume is refused while the old output is still owned.
    app.practice = None;
    app.workspace.learning = false;
    app.player.rehearse = true;
    app.player.action(0);
    assert_eq!(app.player.read().0, Phase::CountIn);
    crate::win::action(owner.0, &mut app, 1);
    assert_eq!(app.player.read().0, Phase::CountPaused);
    crate::win::action(owner.0, &mut app, 1);
    assert_eq!(app.player.read().0, Phase::CountPaused);
    crate::win::action(owner.0, &mut app, 2);
    assert_eq!(app.player.read().0, Phase::Stopped);
    assert!(app.calibration.busy());

    release.send(()).unwrap();
    wait_finished(app.calibration.worker.as_ref().unwrap());
    assert!(poll_completed(owner.0, &mut app));
    assert!(!app.calibration.busy());
    assert!(source::available(&app));
    assert!(assist_settings::source_available(&app));
    assert_eq!(app.player.read().0, Phase::Stopped);
    let trace = trace.lock().unwrap();
    assert!(trace.dropped && trace.calls.is_empty());
}

#[test]
#[ignore = "isolated native App handoff, no physical output or musical input"]
fn assessment_handoff_preserves_ineligible_test_and_rechecks_after_join() {
    let owner = Owner::new();
    let layout = canvas::Layout::new(900, 600, 96);
    for invalidate_eligibility in [false, true] {
        let mut app = fixture_app();
        let (opening, started, release) = gate();
        let trace = Arc::new(Mutex::new(Trace::default()));
        let output = trace.clone();
        let worker = Worker::with_output(true, 65, move |_| {
            opening.hold();
            Ok((Output::new(output), ("held endpoint".into(), 882)))
        })
        .unwrap();
        ready(&started);
        app.calibration = panel(worker);
        app.calibration.step = Step::Screen;
        app.calibration.samples = vec![45_000];
        app.keyboard = keys::Mapping::Studio;
        assert!(!exercise::can_open(&app));
        assert!(
            !layout
                .accessible_calibration(&app)
                .iter()
                .any(|item| item.0 == 9)
        );
        command(owner.0, &mut app, 9);
        assert!(app.calibration.step == Step::Screen);
        assert_eq!(app.calibration.samples, [45_000]);
        assert!(!app.calibration.worker.as_ref().unwrap().stopping());
        assert!(!app.calibration.assessment_after_worker);

        app.keyboard = keys::Mapping::Virtual;
        assert!(exercise::can_open(&app));
        assert!(!exercise::available(&app));
        assert!(
            layout
                .accessible_calibration(&app)
                .iter()
                .any(|item| item.0 == 9)
        );
        assert_eq!(layout.calibration_hit(&app, 750, 544), Some(9));
        command(owner.0, &mut app, 9);
        assert!(!app.calibration.active() && app.calibration.busy());
        assert!(app.calibration.assessment_after_worker);
        assert!(app.calibration.worker.as_ref().unwrap().stopping());
        assert_eq!(app.player.read().0, Phase::Ready);
        if invalidate_eligibility {
            app.keyboard = keys::Mapping::Studio;
        }
        release.send(()).unwrap();
        wait_finished(app.calibration.worker.as_ref().unwrap());
        assert!(poll_completed(owner.0, &mut app));
        assert!(!app.calibration.busy());
        assert!(!app.calibration.assessment_after_worker);
        assert_eq!(app.calibration.active(), !invalidate_eligibility);
        assert!(matches!(app.calibration.exercise, exercise::Page::Ready));
        assert_eq!(app.player.read().0, Phase::Ready);
        if !invalidate_eligibility {
            assert!(app.calibration.step == Step::Skill && exercise::available(&app));
        }
        let trace = trace.lock().unwrap();
        assert!(trace.dropped && trace.calls.is_empty());
    }
}

#[test]
#[ignore = "isolated native calibration controls, no physical output or musical input"]
fn review_controls_wait_for_join_and_updater_refusal_preserves_draft() {
    let owner = Owner::new();
    let layout = canvas::Layout::new(900, 600, 96);
    let mut app = fixture_app();
    let (opening, started, release) = gate();
    let trace = Arc::new(Mutex::new(Trace::default()));
    let output = trace.clone();
    let worker = Worker::with_output(true, 65, move |_| {
        opening.hold();
        Ok((Output::new(output), ("held endpoint".into(), 882)))
    })
    .unwrap();
    ready(&started);
    app.calibration = panel(worker);
    app.calibration.step = Step::Review;
    app.calibration.draft = Some(
        Profile::draft(
            Config {
                input: "keyboard".into(),
                device: "fixture".into(),
                layout: "layout".into(),
                display: "display".into(),
                output: "held endpoint".into(),
                buffer: 882,
                rate: RATE,
            },
            &[35_000; MIN_TRIALS],
            &[170_000; MIN_TRIALS],
            Method::Screen,
        )
        .unwrap(),
    );
    let identity = app.calibration.draft.as_ref().unwrap().identity();
    assert!(app.calibration.request_window_close(false));
    assert!(!app.calibration.worker.as_ref().unwrap().stopping());
    assert_eq!(app.calibration.draft.as_ref().unwrap().identity(), identity);
    app.calibration.stop_worker();
    assert!(app.calibration.checking());
    assert!(
        !layout
            .accessible_calibration(&app)
            .iter()
            .any(|item| matches!(item.0, 13 | 0x52))
    );
    assert_eq!(layout.calibration_hit(&app, 750, 544), None);
    assert_eq!(layout.calibration_hit(&app, 280, 544), None);
    command(owner.0, &mut app, 13);
    command(owner.0, &mut app, 0x52);
    assert!(app.calibration.step == Step::Review && app.calibration.busy());
    assert_eq!(app.calibration.draft.as_ref().unwrap().identity(), identity);
    release.send(()).unwrap();
    wait_finished(app.calibration.worker.as_ref().unwrap());
    assert!(poll_completed(owner.0, &mut app));
    assert!(!app.calibration.checking());
    assert_eq!(layout.calibration_hit(&app, 750, 544), Some(13));
    assert_eq!(layout.calibration_hit(&app, 280, 544), Some(0x52));
    let controls = layout.accessible_calibration(&app);
    assert!(controls.iter().any(|item| item.0 == 13));
    assert!(controls.iter().any(|item| item.0 == 0x52));
    assert_eq!(app.calibration.draft.as_ref().unwrap().identity(), identity);
    assert_eq!(app.player.read().0, Phase::Ready);
    let trace = trace.lock().unwrap();
    assert!(trace.dropped && trace.calls.is_empty());
}
