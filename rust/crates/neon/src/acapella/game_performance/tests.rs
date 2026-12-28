use super::*;
use crate::{
    acapella::{
        assist_input::Token,
        game_clock::tests::{adaptive_tail_song, fixture_complete},
        game_collision::{self, CaptureGuard, Delivery},
        input::{
            game_accepted::{GameAccepted, Writer},
            game_final::StorageError,
            game_wire::Endpoint,
        },
    },
    keys::Mapping,
};
use pianino_preview::practice::{Grade, ReviewOutcome};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::atomic::AtomicU8,
};

const GENERATION: u64 = 91;

#[derive(Default)]
struct Control {
    now: Cell<u64>,
    write_delay: Cell<u64>,
    first_delivery: Cell<Option<Delivery>>,
    calls: RefCell<Vec<(PhysicalKey, Edge)>>,
    requests: RefCell<Vec<Request>>,
    capture: RefCell<VecDeque<CapturedEdge>>,
    fail_capture: Cell<bool>,
    fail_storage: Cell<bool>,
    cleanup_count: Cell<u32>,
    last_cleanup_reason: Cell<Option<EndReason>>,
}

struct FakeWriter(Rc<Control>);
impl Writer for FakeWriter {
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Delivery {
        self.0.calls.borrow_mut().push((key, edge));
        self.0
            .now
            .set(self.0.now.get() + self.0.write_delay.replace(0));
        self.0.first_delivery.take().unwrap_or(Delivery::Accepted)
    }
}

struct Fake {
    control: Rc<Control>,
    endpoint: Endpoint<FakeWriter>,
    capture: CaptureGuard,
    token: Token,
}

impl Fake {
    fn new(layout: &Layout) -> (Self, Rc<Control>) {
        let control = Rc::new(Control::default());
        let token = Token::fixture(GENERATION, 7);
        let mut masks = [0; 2];
        for key in layout.iter().flatten() {
            masks[usize::from(key.shift)] |= 1 << key.code;
        }
        let (mut capture, gate) = game_collision::bind(token, masks, Arc::new(AtomicU8::new(0)));
        capture.seed(0, 0);
        let endpoint = Endpoint::new(GameAccepted::new(gate, FakeWriter(Rc::clone(&control))));
        (
            Self {
                control: Rc::clone(&control),
                endpoint,
                capture,
                token,
            },
            control,
        )
    }
}

impl Boundary for Fake {
    fn ready(&self) -> Watermark {
        Watermark::fixture(self.token, 0)
    }
    fn elapsed_ns(&self) -> Result<u64, String> {
        Ok(self.control.now.get())
    }
    fn drain(&mut self, edges: &mut Vec<CapturedEdge>) -> Result<Watermark, String> {
        edges.clear();
        if self.control.fail_capture.get() {
            self.capture.invalidate();
            return Err("native capture lost".into());
        }
        let mut events = self.control.capture.borrow_mut();
        while events
            .front()
            .is_some_and(|event| event.at_ns() <= self.control.now.get())
        {
            edges.push(events.pop_front().unwrap());
        }
        Ok(Watermark::fixture(self.token, self.control.now.get()))
    }
    fn apply(&mut self, request: Request) -> Result<Reply, String> {
        self.control.requests.borrow_mut().push(request);
        let control = &self.control;
        self.endpoint
            .apply(request, || control.now.get())
            .map_err(|error| format!("{error:?}"))
    }
    fn terminal(&mut self, reason: EndReason, deadline_ns: u64) -> FinalReceipt {
        self.control
            .cleanup_count
            .set(self.control.cleanup_count.get() + 1);
        self.control.last_cleanup_reason.set(Some(reason));
        let control = &self.control;
        self.endpoint
            .interrupt(deadline_ns, || control.now.get())
            .unwrap();
        let clean = self.endpoint.possible_owned() == 0;
        let stored = clean && !self.control.fail_storage.get();
        FinalReceipt::fixture(
            GENERATION,
            self.token,
            reason,
            clean,
            stored,
            (clean && !stored).then_some(StorageError::CommitFailed),
        )
    }
}

fn prepare(human_bass: bool, rest_ms: u64, offset: f64, shifted: bool) -> Prepared {
    let (song, session, _) = fixture_complete(offset, human_bass, rest_ms, shifted);
    Prepared::new(
        session,
        Arc::new(song),
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (offset, 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        &AtomicBool::new(false),
    )
    .unwrap()
}

fn run() -> (Running<Fake>, Rc<Control>) {
    let prepared = prepare(true, 1000, 0.0, false);
    let (fake, control) = Fake::new(&prepared.layout);
    (Running::arm(prepared, fake).unwrap(), control)
}

#[test]
fn adaptive_existing_short_native_source_has_one_admitted_phrase_without_fixed_fallback() {
    let (song, _, _) = fixture_complete(0., true, 1000, false);
    for name in ["beginner", "easy", "medium", "hard", "expert"] {
        let session = Session::new_virtual_adaptive(&song, name, 100, None).unwrap();
        let prepared = Prepared::new(
            session,
            Arc::new(song.clone()),
            &Mapping::Virtual.preparation(),
            Settings {
                document: 77,
                timing: (0., 0),
                source_lead_ms: 400,
                max_late_ms: 40,
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(prepared.fixed.is_adaptive());
        assert_eq!(prepared.fixed.adaptive_plan().unwrap().phrase_count(), 1);
    }
}

#[test]
fn adaptive_source_eof_without_rest_waits_for_the_last_phrase_before_natural_completion() {
    let (song, _, _) = fixture_complete(0., true, 0, false);
    let session = Session::new_virtual_adaptive(&song, "expert", 100, None).unwrap();
    let prepared = Prepared::new(
        session,
        Arc::new(song),
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0., 0),
            source_lead_ms: 400,
            max_late_ms: 20,
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    let source_duration = prepared.fixed.source_duration_frames();
    let expected_edges = prepared.events.clone();
    let (fake, control) = Fake::new(&prepared.layout);
    let mut run = Running::arm(prepared, fake).unwrap();
    complete(&mut run, &control);
    let current = run.context();
    let closed = run.close(current, EndReason::Normal);
    assert_eq!(
        closed.take.outcome,
        ReviewOutcome::Completed,
        "{:?}",
        closed.take.error
    );
    assert!(closed.failure.is_none());
    assert!(closed.output.program_clean() && closed.output.lease_clean());
    assert_eq!(closed.scheduler.delivered, expected_edges.len());
    assert!(!closed.scheduler.deadline_failed);
    let snapshot = closed.take.snapshot.unwrap();
    assert_eq!(snapshot.plan.duration(), source_duration);
    assert!(snapshot.reached_source_frame().unwrap() >= source_duration as i64);
    assert_eq!(snapshot.score.results.hits(), 0);
    assert_eq!(snapshot.score.results.wrong, 0);
}

#[test]
fn adaptive_human_and_program_tails_preserve_source_and_require_strict_native_completion() {
    for human_tail in [false, true] {
        for speed in [50, 70, 100] {
            for offset in [-250., 12.345, 250.] {
                for rest in [0, 1000] {
                    let song = Arc::new(adaptive_tail_song(human_tail, rest));
                    let session =
                        Session::new_virtual_adaptive(&song, "expert", speed, None).unwrap();
                    assert!(session.assigned()[0]);
                    assert!(!session.assigned()[8]);
                    let prepared = Prepared::new(
                        session,
                        Arc::clone(&song),
                        &Mapping::Virtual.preparation(),
                        Settings {
                            document: 77,
                            timing: (offset, 0),
                            source_lead_ms: 400,
                            max_late_ms: 20,
                        },
                        &AtomicBool::new(false),
                    )
                    .unwrap();
                    let source = prepared.fixed.source_duration_frames();
                    let expected_edges = prepared.events.clone();
                    let timeline = prepared.driver.timeline();
                    let (fake, control) = Fake::new(&prepared.layout);
                    let mut run = Running::arm(prepared, fake).unwrap();
                    let terminal = run.score.terminal_ns();
                    let eof = run.start_at_ns
                        + ((u128::from(timeline.midi_start() + source) * 1_000_000_000)
                            .div_ceil(u128::from(RATE))) as u64;
                    for now in (0..eof).step_by(5_000_000) {
                        assert!(!to_time(&mut run, &control, now).unwrap());
                    }
                    assert!(!to_time(&mut run, &control, eof).unwrap());
                    assert_eq!(run.driver.stats().delivered, expected_edges.len());
                    let calls = control.calls.borrow().clone();
                    // At terminal equality another captured event may still
                    // share this watermark. It is not a completion receipt.
                    assert!(!to_time(&mut run, &control, terminal).unwrap());
                    assert_eq!(run.score.phase(), Phase::Running);
                    assert!(to_time(&mut run, &control, terminal + 1).unwrap());
                    assert_eq!(*control.calls.borrow(), calls);
                    for ((key, edge), planned) in calls.iter().zip(&expected_edges) {
                        assert_eq!(key.0, u16::from(planned.code));
                        assert_eq!(*edge, if planned.down { Edge::Down } else { Edge::Up });
                    }
                    let context = run.context();
                    let closed = run.close(context, EndReason::Normal);
                    assert_eq!(
                        closed.take.outcome,
                        ReviewOutcome::Completed,
                        "{:?}",
                        closed.take.error
                    );
                    assert!(closed.take.error.is_none() && closed.failure.is_none());
                    assert!(closed.output.program_clean() && closed.output.lease_clean());
                    assert_eq!(closed.scheduler.total, expected_edges.len());
                    assert_eq!(closed.scheduler.delivered, expected_edges.len());
                    assert!(!closed.scheduler.deadline_failed);
                    assert_eq!(control.cleanup_count.get(), 1);
                    let snapshot = closed.take.snapshot.unwrap();
                    assert_eq!(snapshot.plan.duration(), source);
                    assert_eq!(snapshot.plan.offset_ms.to_bits(), offset.to_bits());
                    assert_eq!(snapshot.plan.timing_identity, 0);
                    snapshot.plan.validate_song(&song).unwrap();
                    assert!(
                        snapshot.reached_source_frame().unwrap()
                            <= (source + u64::from(RATE)) as i64
                    );
                    assert_eq!(snapshot.score.results.hits(), 0);
                    assert_eq!(snapshot.score.results.wrong, 0);
                    snapshot.validate().unwrap();
                }
            }
        }
    }
}

#[test]
fn adaptive_stop_during_or_after_final_phrase_grace_remains_interrupted_with_no_extra_output() {
    for ready in [false, true] {
        let song = Arc::new(adaptive_tail_song(true, 0));
        let session = Session::new_virtual_adaptive(&song, "expert", 100, None).unwrap();
        let prepared = Prepared::new(
            session,
            song,
            &Mapping::Virtual.preparation(),
            Settings {
                document: 77,
                timing: (0., 0),
                source_lead_ms: 400,
                max_late_ms: 20,
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        let source = prepared.fixed.source_duration_frames();
        let duration = prepared.driver.duration();
        let total = prepared.events.len();
        let (fake, control) = Fake::new(&prepared.layout);
        let mut run = Running::arm(prepared, fake).unwrap();
        let eof = run.start_at_ns
            + ((u128::from(duration) * 1_000_000_000).div_ceil(u128::from(RATE))) as u64;
        for now in (0..eof).step_by(5_000_000) {
            assert!(!to_time(&mut run, &control, now).unwrap());
        }
        assert!(!to_time(&mut run, &control, eof).unwrap());
        assert_eq!(run.driver.stats().delivered, total);
        assert!(control.now.get() < run.score.terminal_ns());
        if ready {
            let terminal = run.score.terminal_ns();
            assert!(to_time(&mut run, &control, terminal + 1).unwrap());
            assert_eq!(run.score.phase(), Phase::AwaitingOutputClosure);
        }
        let current = run.context();
        let closed = run.close(current, EndReason::Cancelled);
        assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
        assert!(closed.take.error.is_none() && closed.failure.is_none());
        assert!(closed.output.program_clean() && closed.output.lease_clean());
        assert_eq!(control.calls.borrow().len(), total);
        assert_eq!(control.cleanup_count.get(), 1);
        assert_eq!(
            control.last_cleanup_reason.get(),
            Some(EndReason::Cancelled)
        );
        assert!(closed.take.session.offer().is_none());
        let snapshot = closed.take.snapshot.unwrap();
        assert_eq!(snapshot.plan.duration(), source);
        assert!(snapshot.reached_source_frame().unwrap() >= source as i64);
        assert_eq!(snapshot.score.results.hits(), 0);
        snapshot.validate().unwrap();
    }
}

#[test]
fn adaptive_cancel_after_a_committed_change_releases_owned_keys_and_keeps_partial_history() {
    let project = pianino_midi::Project::new(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/p09/assist-adaptive-exercise.mid"
    )))
    .unwrap();
    let session = Session::new_virtual_adaptive(project.song(), "medium", 100, None).unwrap();
    let payload = payload::Payload::capture(
        &project,
        &session,
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0., 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let contract = payload.review_contract();
    let prepared = payload.into_prepared();
    let (fake, control) = Fake::new(&prepared.layout);
    let mut run = Running::arm(prepared, fake).unwrap();
    let context = run.context();
    for ms in (0..=21_500).step_by(5) {
        control.now.set(ms * 1_000_000);
        assert!(!run.poll(context).unwrap());
    }
    assert!(run.boundary.endpoint.possible_owned() != 0);
    assert!(
        run.score
            .session()
            .game_phrase_levels()
            .unwrap()
            .iter()
            .any(|level| *level < pianino_assist::Level::Medium)
    );
    let closed = run.close(context, EndReason::Cancelled);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(closed.output.program_clean() && closed.output.lease_clean());
    assert_eq!(control.cleanup_count.get(), 1);
    let snapshot = closed.take.snapshot.unwrap();
    contract.validate_review_plan(&snapshot.plan).unwrap();
    assert!(snapshot.reached_source_frame().unwrap() < snapshot.plan.duration() as i64);
    assert!(
        snapshot.score.results.expected()
            < contract.expected_attacks(&snapshot.plan).unwrap() as u64
    );
}

#[test]
fn adaptive_same_owner_changes_only_future_edges_and_archives_the_actual_phrase_plan() {
    let project = pianino_midi::Project::new(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/p09/assist-adaptive-exercise.mid"
    )))
    .unwrap();
    let session = Session::new_virtual_adaptive(project.song(), "medium", 100, None).unwrap();
    let payload = payload::Payload::capture(
        &project,
        &session,
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0., 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let contract = payload.review_contract();
    let prepared = payload.into_prepared();
    let source_duration = prepared.fixed.source_duration_frames();
    let initial_events = prepared.events.clone();
    let (fake, control) = Fake::new(&prepared.layout);
    let mut run = Running::arm(prepared, fake).unwrap();
    let current = run.context();
    let mut done = false;
    let mut changed = false;
    let (mut checked_prefix, mut retained_prefix) = (0, Vec::new());
    let final_ms = source_duration * 1000 / u64::from(RATE) + 1000;
    for ms in (0..=final_ms).step_by(5) {
        control.now.set(ms * 1_000_000);
        done = run.poll(current).unwrap();
        let accepted = run.sequence as usize;
        assert_eq!(&run.events[..checked_prefix], retained_prefix.as_slice());
        retained_prefix = run.events[..accepted].to_vec();
        checked_prefix = accepted;
        changed |= run
            .score
            .session()
            .game_phrase_levels()
            .unwrap()
            .iter()
            .any(|level| *level < pianino_assist::Level::Medium);
        if done {
            break;
        }
    }
    assert!(done);
    assert!(changed);
    assert_ne!(run.events, initial_events);
    let final_events = run.events.clone();
    assert_eq!(run.sequence as usize, final_events.len());
    let closed = run.close(current, EndReason::Normal);
    assert_eq!(closed.take.outcome, ReviewOutcome::Completed);
    let snapshot = closed.take.snapshot.as_ref().unwrap();
    contract.validate_review_plan(&snapshot.plan).unwrap();
    assert_eq!(
        closed.scheduler.total,
        contract.program_edges(&snapshot.plan).unwrap()
    );
    assert_eq!(
        snapshot.score.results.expected() as usize,
        contract.expected_attacks(&snapshot.plan).unwrap()
    );
    assert_eq!(closed.scheduler.delivered, final_events.len());
    assert_eq!(closed.scheduler.skipped, 0);
    assert_eq!(closed.scheduler.restored, 0);
    assert!(closed.output.program_clean() && closed.output.lease_clean());
    assert_eq!(control.cleanup_count.get(), 1);
    assert_eq!(control.requests.borrow().len(), final_events.len());
    for (request, edge) in control.requests.borrow().iter().zip(final_events) {
        assert_eq!(
            request.command(),
            Command::Edge(
                PhysicalKey(u16::from(edge.code)),
                if edge.down { Edge::Down } else { Edge::Up }
            )
        );
    }
}

fn to_time(run: &mut Running<Fake>, control: &Control, time_ns: u64) -> Result<bool, String> {
    control.now.set(time_ns);
    run.poll(run.context())
}

fn complete(run: &mut Running<Fake>, control: &Control) {
    let terminal = run.score.terminal_ns();
    let mut now = control.now.get();
    while now <= terminal + 10_000_000 {
        if to_time(run, control, now).unwrap() {
            return;
        }
        now += 10_000_000;
    }
    panic!("coordinator did not complete within its exact terminal window");
}

#[test]
fn preparation_freezes_only_program_events_and_preserves_the_original_on_refusal() {
    let prepared = prepare(true, 1000, 0.0, false);
    assert_eq!(prepared.document(), 77);
    assert_eq!(prepared.program_edges(), 16);
    assert!(prepared.events.iter().all(|edge| edge.code != 2)); // Human bass.
    let (session, song) = prepared.recover();
    let assigned = session.assigned().to_vec();
    let source = Arc::clone(&song);
    let error = Prepared::new(
        session,
        song,
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0.0, 0),
            source_lead_ms: 400,
            max_late_ms: 0,
        },
        &AtomicBool::new(false),
    )
    .err()
    .unwrap();
    assert!(error.cleanup.is_none());
    assert!(Arc::ptr_eq(&source, &error.song));
    assert_eq!(error.session.assigned(), assigned);
    assert!(error.session.events().is_empty());
    assert!(error.session.applied_timing().is_none());
    assert!(
        error
            .session
            .prepare_game_fixed_virtual(
                &error.song,
                &Mapping::Virtual.preparation(),
                (0.0, 0),
                &AtomicBool::new(false)
            )
            .is_ok()
    );
}

#[test]
fn explicit_future_start_scores_negative_input_without_dispatching_early() {
    let (mut run, control) = run();
    assert_eq!(run.start_at_ns, START_WAIT_NS);
    assert!(!to_time(&mut run, &control, START_WAIT_NS - 1).unwrap());
    assert!(control.calls.borrow().is_empty());
    let source_zero = START_WAIT_NS + 400_000_000;
    control
        .capture
        .borrow_mut()
        .push_back(CapturedEdge::fixture(
            run.score.token(),
            1,
            source_zero - 40_000_000,
            Some(36),
            true,
        ));
    assert!(!to_time(&mut run, &control, source_zero - 20_000_000).unwrap());
    assert_eq!(run.score.session().events()[0].grade, Grade::Perfect);
    assert!(control.calls.borrow().is_empty());
    complete(&mut run, &control);
    let context = run.context();
    let closed = run.close(context, EndReason::Normal);
    assert_eq!(closed.take.outcome, ReviewOutcome::Completed);
    assert!(closed.output.program_clean() && closed.output.lease_clean());
    assert_eq!(closed.scheduler.delivered, 16);
    let snapshot = closed.take.snapshot.unwrap();
    assert_eq!(snapshot.events.len(), 1);
    assert_eq!(snapshot.events[0].actual_source_frame(), Some(-1764));
    snapshot.validate().unwrap();
    assert_eq!(control.cleanup_count.get(), 1);
    assert_eq!(
        control
            .calls
            .borrow()
            .iter()
            .filter(|(_, edge)| *edge == Edge::Down)
            .count(),
        8
    );
}

#[test]
fn accompaniment_cannot_score_itself_or_replay_a_missed_human_note() {
    let (mut run, control) = run();
    complete(&mut run, &control);
    assert_eq!(run.score.session().score().results.perfect, 0);
    assert_eq!(run.score.session().score().results.miss, 1);
    let context = run.context();
    let closed = run.close(context, EndReason::Normal);
    assert_eq!(closed.take.outcome, ReviewOutcome::Completed);
    assert_eq!(closed.scheduler.delivered, closed.scheduler.total);
    assert_eq!(closed.scheduler.skipped, 0);
    assert_eq!(closed.scheduler.restored, 0);
    assert!(control.calls.borrow().iter().all(|(key, _)| key.0 != 2));
}

#[test]
fn scoring_grace_after_the_last_human_attack_blocks_premature_normal_close() {
    let prepared = prepare(false, 0, 250.0, false);
    let (fake, control) = Fake::new(&prepared.layout);
    let mut run = Running::arm(prepared, fake).unwrap();
    let duration = run.driver.duration();
    let tail_ns =
        run.start_at_ns + (u128::from(duration) * 1_000_000_000).div_ceil(u128::from(RATE)) as u64;
    assert!(run.score.terminal_ns() > tail_ns);
    let mut now = 0;
    while now < tail_ns {
        assert!(!to_time(&mut run, &control, now).unwrap());
        now += 10_000_000;
    }
    assert!(!to_time(&mut run, &control, tail_ns).unwrap());
    assert!(run.driver.finished());
    let context = run.context();
    let closed = run.close(context, EndReason::Normal);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert_eq!(closed.output.reason(), EndReason::Fault);
    assert!(closed.failure.is_some());
}

#[test]
fn late_accepted_edge_keeps_its_output_obligation_and_never_sends_a_catchup_burst() {
    let (mut run, control) = run();
    // First program attack is source 500 ms, after 400 ms lead and 100 ms wait.
    control.write_delay.set(41_000_000);
    assert!(to_time(&mut run, &control, 1_000_000_000).is_err());
    assert_eq!(control.calls.borrow().len(), 1);
    assert_ne!(run.boundary.endpoint.possible_owned(), 0);
    let request = control.requests.borrow()[0];
    assert_eq!(request.deadline_ns(), 1_040_000_000);
    assert!(to_time(&mut run, &control, 1_100_000_000).is_err());
    assert_eq!(control.calls.borrow().len(), 1);
    let context = run.context();
    let closed = run.close(context, EndReason::Normal);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(closed.output.program_clean());
    assert_eq!(control.calls.borrow().len(), 2);
    assert_eq!(control.calls.borrow()[1].1, Edge::Up);
}

#[test]
fn lost_delivery_ack_is_not_a_success_and_cleanup_uses_the_same_real_ledger() {
    let (mut run, control) = run();
    control.first_delivery.set(Some(Delivery::Unknown));
    assert!(to_time(&mut run, &control, 1_000_000_000).is_err());
    assert_ne!(run.boundary.endpoint.possible_owned(), 0);
    let context = run.context();
    let closed = run.close(context, EndReason::Cancelled);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert_eq!(closed.output.reason(), EndReason::Fault);
    assert!(closed.output.program_clean());
    assert_eq!(
        control
            .calls
            .borrow()
            .iter()
            .map(|(_, edge)| *edge)
            .collect::<Vec<_>>(),
        [Edge::Down, Edge::Up]
    );
}

#[test]
fn lost_native_capture_never_claims_a_clean_release_of_unknown_keys() {
    let (mut run, control) = run();
    assert!(!to_time(&mut run, &control, 1_000_000_000).unwrap());
    assert_eq!(control.calls.borrow().len(), 1);
    control.fail_capture.set(true);
    assert!(to_time(&mut run, &control, 1_010_000_000).is_err());
    let context = run.context();
    let closed = run.close(context, EndReason::Cancelled);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(!closed.output.program_clean());
    assert!(!closed.output.lease_clean());
    assert_eq!(control.calls.borrow().len(), 1);
    assert_eq!(closed.failure.as_deref(), Some("native capture lost"));
}

#[test]
fn document_change_stops_before_any_further_output() {
    let (mut run, control) = run();
    control.now.set(1_000_000_000);
    let changed = Context::new(78, GENERATION).unwrap();
    assert!(run.poll(changed).is_err());
    assert!(control.calls.borrow().is_empty());
    let closed = run.close(changed, EndReason::Normal);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(closed.output.program_clean());
}

#[test]
fn cancelled_take_retains_negative_review_before_session_cancellation() {
    let (mut run, control) = run();
    control
        .capture
        .borrow_mut()
        .push_back(CapturedEdge::fixture(
            run.score.token(),
            1,
            460_000_000,
            Some(36),
            true,
        ));
    assert!(!to_time(&mut run, &control, 480_000_000).unwrap());
    let context = run.context();
    let closed = run.close(context, EndReason::Cancelled);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(closed.failure.is_none());
    assert_eq!(
        closed.take.snapshot.unwrap().events[0].actual_source_frame(),
        Some(-1764)
    );
    assert!(closed.take.session.events().is_empty());
}

#[test]
fn failed_clean_commit_keeps_completed_music_separate_from_accepted_history() {
    let (mut run, control) = run();
    complete(&mut run, &control);
    control.fail_storage.set(true);
    let context = run.context();
    let closed = run.close(context, EndReason::Normal);
    assert!(closed.output.program_clean());
    assert!(!closed.output.lease_clean());
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert_eq!(
        closed.take.error,
        Some(game_session::Error::StorageUncommitted)
    );
    assert_eq!(closed.scheduler.delivered, 16);
}

#[test]
fn source_and_dispatch_clock_reversal_is_terminal_and_does_not_retry() {
    let (mut run, control) = run();
    assert!(!to_time(&mut run, &control, 100_000_000).unwrap());
    assert!(to_time(&mut run, &control, 90_000_000).is_err());
    assert!(to_time(&mut run, &control, 1_000_000_000).is_err());
    assert!(control.calls.borrow().is_empty());
    let context = run.context();
    assert_eq!(
        run.close(context, EndReason::Fault).take.outcome,
        ReviewOutcome::Interrupted
    );
}

#[test]
fn shifted_program_uses_frozen_edges_and_releases_shift_before_completion() {
    let prepared = prepare(true, 1000, -12.345_678_901, true);
    let expected: Vec<_> = prepared
        .events
        .iter()
        .map(|event| {
            (
                PhysicalKey(u16::from(event.code)),
                if event.down { Edge::Down } else { Edge::Up },
            )
        })
        .collect();
    assert!(expected.contains(&(PhysicalKey(42), Edge::Down)));
    let (fake, control) = Fake::new(&prepared.layout);
    let mut run = Running::arm(prepared, fake).unwrap();
    complete(&mut run, &control);
    let context = run.context();
    let closed = run.close(context, EndReason::Normal);
    assert_eq!(closed.take.outcome, ReviewOutcome::Completed);
    assert!(closed.output.program_clean());
    assert_eq!(*control.calls.borrow(), expected);
}
