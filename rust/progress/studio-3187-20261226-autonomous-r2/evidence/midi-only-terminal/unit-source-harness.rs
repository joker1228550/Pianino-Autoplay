
#![allow(dead_code, unused_mut)]
use std::{cell::{Cell, RefCell}, sync::{Mutex, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant}};
type TimingStats = ();
#[derive(Clone, Copy, Debug, PartialEq, Eq)] enum SupervisionFailure { WorkerUnresponsive }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] enum ControlPhase { Unavailable, AwaitingStart, Playing, Paused, Seeking }
struct CommandGate;
impl CommandGate { fn new() -> Result<Self, &'static str> { Ok(Self) } fn stop(&self) {} fn publish_phase(&self, _: ControlPhase) {} }
struct CancelHandle;
impl CancelHandle { fn cancel(&self) {} }
const EXPECTED_STALLED: &str = "Независимый владелец остановил MIDI: рабочий поток не подтвердил работу вовремя.";

struct Supervisor<'a> {
    control: &'a Control,
    failure: Cell<Option<SupervisionFailure>>,
    late_stalled: bool, late_ui: Option<&'static str>, keys_clean: bool, marker_ok: bool,
    events: RefCell<Vec<&'static str>>,
}
impl Supervisor<'_> {
    fn cancel(&self) { self.events.borrow_mut().push("cancel"); }
    fn keys_clean(&self) -> bool { self.keys_clean }
    fn cleanup_unavailable(&self) -> bool { !self.keys_clean }
    fn finish(&mut self, clean: bool) -> Result<(), String> {
        assert!(clean && self.keys_clean, "FINISH may only follow confirmed key cleanup");
        self.events.borrow_mut().push("finish");
        if self.late_stalled { self.failure.set(Some(SupervisionFailure::WorkerUnresponsive)); }
        if let Some(reason) = self.late_ui { self.control.fail(reason); }
        if self.marker_ok { Ok(()) } else { Err("fixture missing FINAL or exit".into()) }
    }
    fn supervision_failure(&self) -> Option<SupervisionFailure> {
        self.events.borrow_mut().push("supervision_read");
        self.failure.get()
    }
}

#[derive(Default)]
struct Scenario {
    completed: bool, first: Option<&'static str>, ui: Option<&'static str>,
    stalled: bool, late_stalled: bool, late_ui: Option<&'static str>,
    keys_unclean: bool, missing_final: bool,
}

const POLL: Duration = Duration::from_millis(5);
const CLEANUP_RETRY: Duration = Duration::from_millis(250);
const WORKER_UNRESPONSIVE: &str =
    "Независимый владелец остановил MIDI: рабочий поток не подтвердил работу вовремя.";
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Preparing,
    AwaitingStart,
    Playing,
    Paused,
    Seeking,
    Cleaning,
    Closed,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub frame: u64,
    pub duration: u64,
    pub timing: Option<TimingStats>,
    pub completed: bool,
    pub cleanup_confirmed: bool,
    pub error: Option<String>,
}
impl Phase {
    fn controls(self) -> ControlPhase {
        match self {
            Self::AwaitingStart => ControlPhase::AwaitingStart,
            Self::Playing => ControlPhase::Playing,
            Self::Paused => ControlPhase::Paused,
            Self::Seeking => ControlPhase::Seeking,
            _ => ControlPhase::Unavailable,
        }
    }
}
struct Control {
    cancelled: AtomicBool,
    commands: CommandGate,
    failure: Mutex<Option<&'static str>>,
    cancel: Mutex<Option<CancelHandle>>,
    snapshot: Mutex<Snapshot>,
}
impl Control {
    fn stopped(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn stop(&self) {
        self.commands.stop();
        self.cancelled.store(true, Ordering::Release);
        if let Some(cancel) = &*self.cancel.lock().unwrap_or_else(|err| err.into_inner()) {
            cancel.cancel();
        }
    }

    fn fail(&self, reason: &'static str) {
        self.failure
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .get_or_insert(reason);
        self.stop();
    }

    fn install(&self, cancel: CancelHandle) {
        let mut slot = self.cancel.lock().unwrap_or_else(|err| err.into_inner());
        if self.stopped() {
            cancel.cancel();
        }
        *slot = Some(cancel);
    }

    fn cancelled_preparation(&self) -> Result<(), String> {
        self.reported_result(Ok(()))
    }

    fn reported_result(&self, result: Result<(), String>) -> Result<(), String> {
        result?;
        self.failure
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .map_or(Ok(()), |reason| Err(reason.into()))
    }

    fn read(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    fn publish(&self, next: &Snapshot) {
        self.commands.publish_phase(next.phase.controls());
        *self.snapshot.lock().unwrap_or_else(|err| err.into_inner()) = next.clone();
    }

    fn close(&self, mut snapshot: Snapshot, result: &Result<(), String>, clean: bool) {
        snapshot.phase = Phase::Closed;
        snapshot.cleanup_confirmed = clean;
        snapshot.completed &= clean && result.is_ok();
        snapshot.error = result.as_ref().err().cloned();
        self.publish(&snapshot);
    }
}
fn final_supervision(
    result: Result<(), String>,
    failure: Option<SupervisionFailure>,
) -> Result<(), String> {
    match (result, failure) {
        (Ok(()), Some(SupervisionFailure::WorkerUnresponsive)) => Err(WORKER_UNRESPONSIVE.into()),
        (result, _) => result,
    }
}

fn terminal(scenario: Scenario) -> (Result<(), String>, Snapshot, Vec<&'static str>) {
    let control = Control {
        cancelled: AtomicBool::new(false), commands: CommandGate,
        failure: Mutex::new(None), cancel: Mutex::new(None),
        snapshot: Mutex::new(Snapshot::default()),
    };
    if let Some(reason) = scenario.ui { control.fail(reason); }
    let mut snapshot = Snapshot { phase: Phase::Playing, frame: 7, duration: 7,
        completed: scenario.completed, timing: Some(()), ..Snapshot::default() };
    control.publish(&snapshot);
    let mut result = scenario.first.map_or(Ok(()), |error| Err(error.into()));
    let mut supervisor = Supervisor { control: &control,
        failure: Cell::new(scenario.stalled.then_some(SupervisionFailure::WorkerUnresponsive)),
        late_stalled: scenario.late_stalled, late_ui: scenario.late_ui,
        keys_clean: !scenario.keys_unclean, marker_ok: !scenario.missing_final,
        events: RefCell::new(Vec::new()),
    };
    let result = (|| {
        

    // Capture an already reported UI failure before cleanup can fail.
    // Neither later cleanup nor a watchdog report replaces a run fault.
    result = control.reported_result(result);
    // All paths cancel the independent owner. It alone can prove an Up
    // after a lost Down ACK; never use the parent ledger as that proof.
    control.stop();
    supervisor.cancel();
    snapshot.phase = Phase::Cleaning;
    snapshot.cleanup_confirmed = false;
    let since = Instant::now();
    while !supervisor.keys_clean() {
        if supervisor.cleanup_unavailable() {
            result = control.reported_result(result);
            if result.is_ok() {
                result = Err("Помощник MIDI не подтвердил освобождение клавиш. Проверьте клавиши перед повторным запуском.".into());
            }
            break;
        }
        snapshot.error = if since.elapsed() >= Duration::from_secs(2) {
            Some("Ожидается подтверждение освобождения клавиш помощником MIDI.".into())
        } else {
            result.as_ref().err().cloned()
        };
        control.publish(&snapshot);
        thread::sleep(if since.elapsed() >= Duration::from_secs(2) {
            CLEANUP_RETRY
        } else {
            POLL
        });
    }
    let marker = if supervisor.keys_clean() {
        // This route never opens any audio device.
        supervisor.finish(true)
    } else {
        Err("Очистка независимого владельца MIDI не подтверждена.".into())
    };
    let clean = marker.is_ok();
    // FINISH waits for the actual FINAL and helper exit. Read the sticky
    // watchdog outcome afterwards, including a failed FINISH attempt:
    // STALLED may have arrived while waiting. Cleanup remains a separate
    // fact and cannot turn a stopped or completed failed run into success.
    result = control.reported_result(result);
    result = final_supervision(result, supervisor.supervision_failure()).and(marker);
    control.close(snapshot, &result, clean);
    result

    })();
    let snapshot = control.read();
    assert_eq!(snapshot.phase, Phase::Closed);
    assert_eq!((snapshot.frame, snapshot.duration, snapshot.timing), (7, 7, Some(())));
    assert_eq!(snapshot.cleanup_confirmed, !scenario.keys_unclean && !scenario.missing_final);
    assert_eq!(snapshot.error, result.as_ref().err().cloned());
    let events = supervisor.events.into_inner();
    (result, snapshot, events)
}

#[test]
fn known_stalled_cannot_hide_behind_stop_or_completed_and_clean_final() {
    for completed in [false, true] {
        let (result, snapshot, _) = terminal(Scenario { completed, stalled: true, ..Scenario::default() });
        assert_eq!(result, Err(EXPECTED_STALLED.into()));
        assert!(snapshot.cleanup_confirmed);
        assert!(!snapshot.completed);
    }
}

#[test]
fn stalled_received_inside_finish_is_read_after_the_final_exit_attempt() {
    for completed in [false, true] {
        let (result, snapshot, events) = terminal(Scenario { completed, late_stalled: true, ..Scenario::default() });
        assert_eq!(result, Err(EXPECTED_STALLED.into()));
        assert_eq!(events, ["cancel", "finish", "supervision_read"]);
        assert!(snapshot.cleanup_confirmed);
        assert!(!snapshot.completed);
    }
}

#[test]
fn first_run_error_survives_stalled_and_missing_final() {
    for missing_final in [false, true] {
        for (stalled, late_stalled) in [(true, false), (false, true)] {
            let (result, snapshot, _) = terminal(Scenario { first: Some("fixture first target error"),
                completed: true, stalled, late_stalled, missing_final, ..Scenario::default() });
            assert_eq!(result, Err("fixture first target error".into()));
            assert!(!snapshot.completed);
        }
    }
}

#[test]
fn cleanup_unavailable_does_not_replace_the_first_run_error() {
    let (result, snapshot, events) = terminal(Scenario { first: Some("fixture first target error"),
        keys_unclean: true, completed: true, ..Scenario::default() });
    assert_eq!(result, Err("fixture first target error".into()));
    assert!(!snapshot.completed || snapshot.cleanup_confirmed);
    assert!(!events.contains(&"finish"));
}

#[test]
fn earlier_ui_failure_survives_cleanup_failure_or_missing_final() {
    for (keys_unclean, missing_final) in [(true, false), (false, true)] {
        let (result, snapshot, _) = terminal(Scenario { ui: Some("fixture popup owner lost"),
            completed: true, keys_unclean, missing_final, ..Scenario::default() });
        assert_eq!(result, Err("fixture popup owner lost".into()));
        assert!(!snapshot.completed);
    }
}

#[test]
fn ui_failure_during_finish_precedes_late_stalled_and_missing_final() {
    for missing_final in [false, true] {
        let (result, snapshot, _) = terminal(Scenario { late_ui: Some("fixture late popup owner lost"),
            late_stalled: true, completed: true, missing_final, ..Scenario::default() });
        assert_eq!(result, Err("fixture late popup owner lost".into()));
        assert!(!snapshot.completed);
    }
}

#[test]
fn late_stalled_and_failed_final_remain_separate_facts() {
    let (result, snapshot, events) = terminal(Scenario { late_stalled: true,
        completed: true, missing_final: true, ..Scenario::default() });
    assert_eq!(result, Err(EXPECTED_STALLED.into()));
    assert_eq!(events, ["cancel", "finish", "supervision_read"]);
    assert!(!snapshot.cleanup_confirmed && !snapshot.completed);
}

#[test]
fn clean_stop_and_natural_completion_remain_successful() {
    for completed in [false, true] {
        let (result, snapshot, _) = terminal(Scenario { completed, ..Scenario::default() });
        assert_eq!(result, Ok(()));
        assert!(snapshot.cleanup_confirmed);
        assert_eq!(snapshot.completed, completed);
    }
}

#[test]
fn missing_final_alone_never_completes_or_confirms_cleanup() {
    let (result, snapshot, _) = terminal(Scenario { completed: true, missing_final: true, ..Scenario::default() });
    assert_eq!(result, Err("fixture missing FINAL or exit".into()));
    assert!(!snapshot.cleanup_confirmed && !snapshot.completed);
}

fn final_join(
    mut snapshot: Snapshot,
    joined: std::thread::Result<Result<(), String>>,
) -> (Snapshot, Result<(), String>) {
    let result = match joined {
        Ok(result) if snapshot.phase == Phase::Closed => result,
        other => {
            let error = match other {
                Ok(Err(error)) => error,
                Ok(Ok(())) => "Владелец MIDI не опубликовал завершение.".into(),
                Err(_) => "Рабочий MIDI-поток аварийно завершён.".into(),
            };
            snapshot.phase = Phase::Closed;
            snapshot.cleanup_confirmed = false;
            snapshot.completed = false;
            snapshot.error = Some(error.clone());
            Err(error)
        }
    };
    snapshot.completed &= snapshot.cleanup_confirmed && result.is_ok();
    if !snapshot.cleanup_confirmed && result.is_ok() {
        let error = "Очистка MIDI не подтверждена.".to_owned();
        snapshot.error = Some(error.clone());
        return (snapshot, Err(error));
    }
    if let Err(error) = &result {
        snapshot.error.get_or_insert_with(|| error.clone());
    }
    (snapshot, result)
}
fn terminal_control() -> Control {
        Control {
            cancelled: AtomicBool::new(false),
            commands: CommandGate::new().unwrap(),
            failure: Mutex::new(None),
            cancel: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::default()),
        }
    }
fn terminal_state(completed: bool) -> Snapshot {
        Snapshot {
            phase: Phase::Cleaning,
            frame: 441_000,
            duration: 441_000,
            completed,
            ..Snapshot::default()
        }
    }
#[test]
fn midi_stop_and_completed_cannot_hide_stalled_after_clean_final() {
        for completed in [false, true] {
            let control = terminal_control();
            let result = final_supervision(Ok(()), Some(SupervisionFailure::WorkerUnresponsive));
            control.close(terminal_state(completed), &result, true);
            let (snapshot, result) = final_join(control.read(), Ok(result));
            assert_eq!(result, Err(WORKER_UNRESPONSIVE.into()));
            assert_eq!(snapshot.error.as_deref(), Some(WORKER_UNRESPONSIVE));
            assert_eq!(snapshot.phase, Phase::Closed);
            assert!(snapshot.cleanup_confirmed);
            assert!(!snapshot.completed);
            assert_eq!((snapshot.frame, snapshot.duration), (441_000, 441_000));
        }
    }
#[test]
fn midi_first_run_error_survives_ui_stalled_and_failed_final() {
        for marker in [Ok(()), Err("fixture missing FINAL".to_owned())] {
            let control = terminal_control();
            control.fail("fixture later popup failure");
            let first = control.reported_result(Err("fixture first input fault".into()));
            let clean = marker.is_ok();
            let result =
                final_supervision(first, Some(SupervisionFailure::WorkerUnresponsive)).and(marker);
            control.close(terminal_state(true), &result, clean);
            let (snapshot, result) = final_join(control.read(), Ok(result));
            assert_eq!(result, Err("fixture first input fault".into()));
            assert_eq!(snapshot.error.as_deref(), Some("fixture first input fault"));
            assert_eq!(snapshot.cleanup_confirmed, clean);
            assert!(!snapshot.completed);
        }
    }
#[test]
fn midi_late_ui_failure_survives_stalled_and_failed_final() {
        for marker in [Ok(()), Err("fixture missing FINAL".to_owned())] {
            let control = terminal_control();
            let first = control.reported_result(Ok(()));
            assert!(first.is_ok());
            control.fail("fixture popup lost during FINISH");
            let first = control.reported_result(first);
            let clean = marker.is_ok();
            let result =
                final_supervision(first, Some(SupervisionFailure::WorkerUnresponsive)).and(marker);
            control.close(terminal_state(true), &result, clean);
            let (snapshot, result) = final_join(control.read(), Ok(result));
            assert_eq!(result, Err("fixture popup lost during FINISH".into()));
            assert_eq!(
                snapshot.error.as_deref(),
                Some("fixture popup lost during FINISH")
            );
            assert_eq!(snapshot.cleanup_confirmed, clean);
            assert!(!snapshot.completed);
        }
    }
#[test]
fn midi_reported_ui_failure_is_retained_before_cleanup() {
        let control = terminal_control();
        control.fail("fixture popup lost before cleanup");
        let first = control.reported_result(Ok(()));
        control.fail("fixture later popup failure");
        assert_eq!(
            control.reported_result(first),
            Err("fixture popup lost before cleanup".into())
        );
    }
#[test]
fn midi_missing_final_never_confirms_cleanup_or_completion() {
        for failure in [None, Some(SupervisionFailure::WorkerUnresponsive)] {
            let control = terminal_control();
            let marker = Err("fixture missing FINAL".to_owned());
            let clean = marker.is_ok();
            let result = final_supervision(Ok(()), failure).and(marker);
            control.close(terminal_state(true), &result, clean);
            let (snapshot, result) = final_join(control.read(), Ok(result));
            let expected = if failure.is_some() {
                WORKER_UNRESPONSIVE
            } else {
                "fixture missing FINAL"
            };
            assert_eq!(result, Err(expected.into()));
            assert_eq!(snapshot.error.as_deref(), Some(expected));
            assert!(!snapshot.cleanup_confirmed && !snapshot.completed);
        }
    }
#[test]
fn midi_clean_stop_and_completion_without_watchdog_are_unchanged() {
        for completed in [false, true] {
            let control = terminal_control();
            let result = final_supervision(control.reported_result(Ok(())), None);
            control.close(terminal_state(completed), &result, true);
            let (snapshot, result) = final_join(control.read(), Ok(result));
            assert_eq!(result, Ok(()));
            assert_eq!(snapshot.completed, completed);
            assert!(snapshot.cleanup_confirmed);
            assert!(snapshot.error.is_none());
        }
    }