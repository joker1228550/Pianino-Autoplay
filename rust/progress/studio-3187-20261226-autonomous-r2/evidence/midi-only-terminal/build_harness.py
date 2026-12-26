"""Build a reader-only production terminal-flow harness; no Win32 execution."""
from hashlib import sha256
from pathlib import Path
import json
import sys

source_path, output = map(Path, sys.argv[1:3])
include_units = sys.argv[3:] == ["--include-unit-tests"]
source = source_path.read_text()


def block(prefix):
    start = source.index(prefix)
    opening = source.index("{", start)
    end, depth = opening + 1, 1
    while depth:
        depth += (source[end] == "{") - (source[end] == "}")
        end += 1
    return source[start:end]


owned = block("fn run_owned(")
start = owned.index('.unwrap_or_else(|_| Err("Авария рабочего MIDI-потока.".into()));')
start = owned.index(";", start) + 1
tail = owned[start:-1]
phase = "#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]\n" + block("pub enum Phase")
snapshot = "#[derive(Clone, Debug, Default, PartialEq, Eq)]\n" + block("pub struct Snapshot")
control = block("struct Control") + "\n" + block("impl Control")
helpers = "\n".join(block(prefix) for prefix in ["fn final_supervision("] if prefix in source)
constants = []
for prefix in ["const POLL:", "const CLEANUP_RETRY:", "const WORKER_UNRESPONSIVE:"]:
    if prefix in source:
        start = source.index(prefix)
        constants.append(source[start:source.index(";", start) + 1])
constants = "\n".join(constants)

preamble = r'''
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
'''

tests = r'''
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
        BODY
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
'''.replace("BODY", tail)

units = ""
if include_units:
    units = "\n" + "\n".join(block(prefix) for prefix in
                              ["fn final_join(", "fn terminal_control(", "fn terminal_state("])
    for name in ["midi_stop_and_completed_cannot_hide_stalled_after_clean_final",
                 "midi_first_run_error_survives_ui_stalled_and_failed_final",
                 "midi_late_ui_failure_survives_stalled_and_failed_final",
                 "midi_reported_ui_failure_is_retained_before_cleanup",
                 "midi_missing_final_never_confirms_cleanup_or_completion",
                 "midi_clean_stop_and_completion_without_watchdog_are_unchanged"]:
        units += "\n#[test]\n" + block("fn " + name + "(")

output.write_text(preamble + "\n" + constants + "\n" + phase + "\n" + snapshot
                  + "\n" + block("impl Phase") + "\n" + control + "\n" + helpers + "\n" + tests + units)
metadata = dict(source=str(source_path), source_sha256=sha256(source.encode()).hexdigest(),
                harness=str(output), harness_sha256=sha256(output.read_bytes()).hexdigest(),
                production_terminal_bytes=len(tail.encode()),
                production_control_bytes=len(control.encode()),
                production_unit_tests=6 if include_units else 0,
                scope="Verbatim production terminal flow and Control; mocked Supervisor/Win32/commands; no native input or physical acceptance")
output.with_suffix(".json").write_text(json.dumps(metadata, indent=2) + "\n")
print(json.dumps(metadata))
