"""Extract the actual Windows terminal flow for portable regression execution.

The helper process is a controlled fixture. Snapshot, Control, final helpers,
worker terminal statements and the native UI completion predicate are copied
unchanged from the supplied source. Receipt I/O uses the production library.
"""
from pathlib import Path
import hashlib
import json
import sys

live_path, ui_path, output = map(Path, sys.argv[1:4])
live = live_path.read_text()
ui = ui_path.read_text()


def block(text, prefix):
    start = text.index(prefix)
    opening = text.index("{", start)
    depth, end = 1, opening + 1
    while depth:
        depth += (text[end] == "{") - (text[end] == "}")
        end += 1
    return text[start:end]


terminal = ""
if "struct TerminalDecision" in live:
    terminal = ("#[derive(Default)]\n" + block(live, "struct TerminalDecision")
                + "\n" + block(live, "impl TerminalDecision") + "\n")
structures = terminal + "\n".join([
    "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n" + block(live, "pub enum Phase"),
    "#[derive(Clone, Debug, PartialEq, Eq)]\n" + block(live, "pub struct Snapshot"),
    block(live, "impl Default for Snapshot"),
    block(live, "impl Snapshot"),
    block(live, "struct Control"),
    block(live, "impl Control"),
    block(live, "fn control(snapshot: Snapshot) -> Control"),
    block(live, "fn final_supervision("),
    block(live, "fn finish_source_result("),
    block(live, "fn final_join("),
])
tail_start = live.index("                let mut result = match (", live.index("impl Job"))
tail_end = live.index("                result.and(marker)", tail_start) + len("                result.and(marker)")
tail = live[tail_start:tail_end]
cleanup_start = live.index("    let mut result = control.reported_result(reason, result);", live.index("fn run("))
internal_stop = live[cleanup_start:].splitlines()[1].strip()
label = ui.index('"Выступление завершено. Клавиши и звук освобождены."')
predicate_start = ui.rfind("if snapshot.", 0, label) + len("if ")
predicate = ui[predicate_start:ui.index("{", predicate_start)].strip()
constants = "\n".join(line for line in live.splitlines() if line.startswith("const "))

preamble = r'''
#![allow(dead_code, unused_mut)]
use std::{cell::Cell, fs, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}}, thread, time::{Duration, Instant}};
use pianino_output::{StartGate, State};
use pianino_neon::acapella::{
    audio::{analysis::ScanProgress, fault::{FaultLog, Faults}},
    commands::{CommandGate, ControlPhase}, continuous_cue::ContinuousCue,
    launch::Stage, manual_sync::ChordKeys, operation::OperationError,
    performance::StartTiming, profile::Mode, receipt::{self, EndReason, Receipt},
    scheduler::TimingStats,
};
struct CancelHandle;
impl CancelHandle { fn cancel(&self) {} }
struct StartFailure { cleanup_confirmed: bool, message: String }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] enum SupervisionFailure { WorkerUnresponsive }
#[derive(Clone, Copy)] enum Action { None, Stop, UiFault, Watchdog }
struct Supervisor { owner: Arc<Control>, action: Action, marker_ok: bool, failure: Option<SupervisionFailure> }
impl Supervisor {
    fn cancel(&self) {}
    fn keys_clean(&self) -> bool { true }
    fn cleanup_unavailable(&self) -> bool { false }
    fn supervision_failure(&self) -> Option<SupervisionFailure> { self.failure }
    fn finish(&mut self, clean: bool) -> Result<(), String> {
        assert!(clean);
        assert_eq!(self.owner.read().phase, Phase::Running(Stage::Stopping));
        assert!(!self.owner.read().cleanup_confirmed);
        match self.action {
            Action::Stop => {
                // Deterministic user-side request while the worker is
                // waiting inside the actual FINAL/exit barrier position.
                let owner = Arc::clone(&self.owner);
                thread::spawn(move || owner.stop()).join().unwrap();
            }
            Action::UiFault => { self.owner.fail("fixture late UI fault"); }
            Action::Watchdog => self.failure = Some(SupervisionFailure::WorkerUnresponsive),
            Action::None => {}
        }
        if self.marker_ok { Ok(()) } else { Err("fixture missing FINAL".into()) }
    }
}
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let root = std::env::temp_dir().join(format!("p09-completion-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&root).unwrap(); Self(root)
    }
}
impl Drop for Root { fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); } }
'''

tests = r'''
fn displayed_completed(snapshot: &Snapshot, result: &Result<(), String>) -> bool {
    result.is_ok() && snapshot.cleanup_confirmed && (UI_PREDICATE)
}
fn terminal(result: Result<(), String>, initial: EndReason, action: Action, marker_ok: bool) -> (Result<(), String>, Snapshot, String) {
    let reason = Cell::new(initial);
    let owner = Arc::new(control(Snapshot { phase: Phase::Closed, frame: 100, duration: 100,
        midi_done: true, audio: State::Stopped, cleanup_confirmed: true, ..Snapshot::default() }));
    let session = owner.gate.request();
    owner.input_clean.store(false, Ordering::Release);
    let control = owner.as_ref();
    INTERNAL_STOP
    let mut supervisor = Supervisor { owner: Arc::clone(&owner), action, marker_ok, failure: None };
    let directory = Root::new();
    let root = directory.0.clone();
    let (mode, monitor, offset_ms, correction_ms, faults) = (Mode::Automatic, false, 0, 0, FaultLog::default());
    let result = (|| {
        TERMINAL_BODY
    })();
    let (snapshot, result) = final_join(owner.read(), Ok(result));
    let receipt = receipt::load_summary(&root).unwrap();
    (result, snapshot, receipt)
}
#[test]
fn full_frame_cancellation_and_stop_key_are_not_completed() {
    for reason in [EndReason::Cancelled, EndReason::StopKey] {
        let (result, snapshot, receipt) = terminal(Ok(()), reason, Action::None, true);
        assert!(result.is_ok() && snapshot.cleanup_confirmed);
        assert!(receipt.contains(&format!("reason={reason:?}\n")));
        assert!(!displayed_completed(&snapshot, &result), "{reason:?}: final frame is not a terminal reason");
    }
}
#[test]
fn stop_during_final_barrier_revokes_candidate_completion_and_receipt() {
    let (result, snapshot, receipt) = terminal(Ok(()), EndReason::Completed, Action::Stop, true);
    assert!(result.is_ok() && snapshot.cleanup_confirmed);
    assert!(!displayed_completed(&snapshot, &result));
    assert!(receipt.contains("reason=Cancelled\n"), "{receipt}");
    assert!(receipt.contains("finalization=Confirmed\n"));
}
#[test]
fn natural_cleanup_keeps_actual_completion_after_internal_decoder_stop() {
    let (result, snapshot, receipt) = terminal(Ok(()), EndReason::Completed, Action::None, true);
    assert!(result.is_ok() && snapshot.cleanup_confirmed);
    assert!(displayed_completed(&snapshot, &result));
    assert!(receipt.contains("reason=Completed\n"));
    assert!(receipt.contains("finalization=Confirmed\n"));
}
#[test]
fn late_ui_failure_is_a_fault_even_after_successful_final_cleanup() {
    let (result, snapshot, receipt) = terminal(Ok(()), EndReason::Completed, Action::UiFault, true);
    assert_eq!(result, Err("fixture late UI fault".into()));
    assert!(snapshot.cleanup_confirmed);
    assert_eq!(snapshot.error.as_deref(), Some("fixture late UI fault"));
    assert!(!displayed_completed(&snapshot, &result));
    assert!(receipt.contains("reason=UiUnavailable\n"));
}
#[test]
fn first_source_fault_survives_late_stop_ui_failure_and_finalization_error() {
    for action in [Action::Stop, Action::UiFault, Action::Watchdog] {
        let reason = Cell::new(EndReason::Completed);
        let source = finish_source_result(Ok(()), Err("fixture joined source fault".into()), &reason);
        let (result, snapshot, receipt) = terminal(source, reason.get(), action, false);
        assert_eq!(result, Err("fixture joined source fault".into()));
        assert_eq!(snapshot.error.as_deref(), Some("fixture joined source fault"));
        assert!(!snapshot.cleanup_confirmed);
        assert!(!displayed_completed(&snapshot, &result));
        assert!(receipt.contains("reason=TransportFailure\n"));
        assert!(receipt.contains("finalization=Failed\n"));
    }
}
#[test]
fn watchdog_and_final_failure_never_authorize_completed() {
    for (action, marker_ok) in [(Action::Watchdog, true), (Action::None, false)] {
        let (result, snapshot, receipt) = terminal(Ok(()), EndReason::Completed, action, marker_ok);
        assert!(result.is_err());
        assert!(!displayed_completed(&snapshot, &result));
        assert!(!receipt.contains("reason=Completed\n"));
    }
}
#[test]
fn joined_panic_cannot_inherit_a_previously_completed_snapshot() {
    let (_, snapshot, _) = terminal(Ok(()), EndReason::Completed, Action::None, true);
    let worker = thread::spawn(|| -> Result<(), String> { panic!("fixture terminal panic") });
    let (snapshot, result) = final_join(snapshot, worker.join());
    assert!(result.is_err());
    assert!(!snapshot.cleanup_confirmed);
    assert!(!displayed_completed(&snapshot, &result));
}
'''.replace("UI_PREDICATE", predicate).replace("INTERNAL_STOP", internal_stop).replace("TERMINAL_BODY", tail)

native_tests = ""
if sys.argv[4:] == ["--include-native-unit-tests"]:
    for name in [
        "full_progress_never_substitutes_for_the_terminal_completion_reason",
        "internal_cleanup_keeps_completion_authority_until_explicit_late_stop",
        "terminal_decision_observes_late_ui_failure_without_replacing_an_earlier_fault",
        "completion_requires_closed_clean_fault_free_finalization",
        "completion_publication_requires_both_owners_and_bypasses_progress_throttling",
    ]:
        native_tests += "\n#[test]\n" + block(live, f"fn {name}(") + "\n"
elif sys.argv[4:]:
    raise SystemExit("unsupported option")

output.write_text(preamble + constants + "\n" + structures + "\n" + tests + native_tests)
print(json.dumps({"output": str(output), "live_sha256": hashlib.sha256(live.encode()).hexdigest(),
                  "ui_sha256": hashlib.sha256(ui.encode()).hexdigest(),
                  "terminal_bytes": len(tail.encode()), "internal_cleanup": internal_stop,
                  "scope": "unchanged production terminal statements/types/UI predicate, controlled native helper, actual production receipt I/O"}, ensure_ascii=False))
