from pathlib import Path
import json
import sys

root = Path(sys.argv[1])
out = Path(sys.argv[2])
source = (root / 'rust/crates/neon/src/acapella/live.rs').read_text()
receipt = (root / 'rust/crates/neon/src/acapella/receipt.rs').read_text()

def block(text, prefix):
    start = text.index(prefix)
    opening = text.index('{', start)
    depth = 1
    end = opening + 1
    while depth:
        depth += (text[end] == '{') - (text[end] == '}')
        end += 1
    return text[start:end]

enum = '#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n' + block(receipt, 'pub enum EndReason')
start = source.index('                if supervisor.supervision_failure()', source.index('impl Job')) if '                if supervisor.supervision_failure()' in source else source.index('                let mut result = match (', source.index('impl Job'))
end = source.index('                result.and(marker)', start) + len('                result.and(marker)') if '                result.and(marker)' in source[start:] else source.index('                result\n', source.index('owner.publish(snapshot);', start)) + len('                result')
tail = source[start:end]
constants = '\n'.join(line for line in source.splitlines() if line.startswith('const INPUT_OWNER_') or line.startswith('const WORKER_UNRESPONSIVE:'))
confirm = block(source, 'fn confirm_finalization(')
helpers = '\n'.join(block(source, prefix) for prefix in ['fn final_supervision(', 'fn finalize_supervised('] if prefix in source)

preamble = r'''
#![allow(dead_code, unused_mut)]
use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}, sync::{Mutex, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant}};
const RETRY: Duration = Duration::from_millis(1);
const POLL: Duration = Duration::from_millis(1);
#[derive(Clone, Copy, Debug, PartialEq, Eq)] enum SupervisionFailure { WorkerUnresponsive }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Stage { CleanupFailed, Stopping }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Phase { Running(Stage), Closed }
#[derive(Clone, Copy, Default, Debug)] struct Faults;
impl Faults { fn union(self, _: Self) -> Self { self } }
struct FaultLog;
impl FaultLog { fn snapshot(&self) -> Faults { Faults } }
#[derive(Clone, Debug)] struct Snapshot {
    phase: Phase, audio_faults: Faults, cleanup_confirmed: bool, error: Option<String>,
    frame: u64, duration: u64, audio: u8, cleanup_failures: u32, start_timing: (),
    timing: Option<()>, receipt_saved: Option<bool>,
}
impl Default for Snapshot {
    fn default() -> Self { Self { phase: Phase::Closed, audio_faults: Faults,
        cleanup_confirmed: true, error: None, frame: 7, duration: 7, audio: 0,
        cleanup_failures: 0, start_timing: (), timing: None, receipt_saved: None } }
}
struct Control { failure: Mutex<Option<&'static str>>, parent_clean: AtomicBool,
    input_clean: AtomicBool, snapshot: Mutex<Snapshot> }
impl Control {
    fn complete_if_open(&self, _: &Result<(), String>) {}
    fn read(&self) -> Snapshot { self.snapshot.lock().unwrap().clone() }
    fn publish(&self, snapshot: Snapshot) { *self.snapshot.lock().unwrap() = snapshot; }
}
struct Supervisor { failure: Cell<Option<SupervisionFailure>>, late: bool, marker_ok: bool }
impl Supervisor {
    fn supervision_failure(&self) -> Option<SupervisionFailure> { self.failure.get() }
    fn cancel(&self) {}
    fn keys_clean(&self) -> bool { true }
    fn cleanup_unavailable(&self) -> bool { false }
    fn finish(&mut self, clean: bool) -> Result<(), String> {
        assert!(clean, "the mock FINAL still requires both cleanup owners");
        if self.late { self.failure.set(Some(SupervisionFailure::WorkerUnresponsive)); }
        if self.marker_ok { Ok(()) } else { Err("fixture missing FINAL".into()) }
    }
}
#[derive(Clone, Copy, Debug)] struct Receipt {
    mode: u8, monitor: bool, offset_ms: i64, correction_ms: i64, reason: EndReason,
    frame: u64, duration: u64, audio: Option<u8>, audio_faults: Option<Faults>,
    audio_cleanup: Option<bool>, input_cleanup: Option<bool>, cleanup_confirmed: bool,
    cleanup_failures: u32, start: (), timing: Option<()>,
}
#[derive(Clone, Copy, Debug)] struct Captured { receipt: Receipt, confirmed: bool }
thread_local! { static CAPTURED: RefCell<Option<Captured>> = const { RefCell::new(None) }; }
struct PendingReceipt(Receipt);
impl Receipt { fn begin(self, _: &Path) -> Result<PendingReceipt, &'static str> { Ok(PendingReceipt(self)) } }
impl PendingReceipt {
    fn finish(self, confirmed: bool) -> Result<(), &'static str> {
        let reason = self.0.reason; self.finish_with_reason(confirmed, reason)
    }
    fn finish_with_reason(mut self, confirmed: bool, reason: EndReason) -> Result<(), &'static str> {
        self.0.reason = reason;
        if !confirmed && self.0.reason == EndReason::Completed { self.0.reason = EndReason::FinalizationFailure; }
        CAPTURED.with(|capture| *capture.borrow_mut() = Some(Captured { receipt: self.0, confirmed }));
        Ok(())
    }
}
'''

tests = r'''
fn terminal(mut result: Result<(), String>, initial: EndReason, before: bool, late: bool, marker_ok: bool) -> (Result<(), String>, Snapshot, Captured) {
    let reason = Cell::new(initial);
    let owner = Control { failure: Mutex::new(None), parent_clean: AtomicBool::new(true),
        input_clean: AtomicBool::new(false), snapshot: Mutex::new(Snapshot::default()) };
    let mut supervisor = Supervisor { failure: Cell::new(before.then_some(SupervisionFailure::WorkerUnresponsive)), late, marker_ok };
    let root = PathBuf::new();
    let (mode, monitor, offset_ms, correction_ms, faults) = (0, false, 0, 0, FaultLog);
    CAPTURED.with(|capture| *capture.borrow_mut() = None);
    let result = (|| {
        BODY
    })();
    (result, owner.read(), CAPTURED.with(|capture| capture.borrow().unwrap()))
}
#[test]
fn stop_and_completed_cannot_hide_known_stalled_owner_after_clean_final() {
    for reason in [EndReason::Cancelled, EndReason::StopKey, EndReason::Completed] {
        let (result, snapshot, captured) = terminal(Ok(()), reason, true, false, true);
        assert_eq!(result, Err(WORKER_UNRESPONSIVE.into()), "{reason:?}");
        assert_eq!(snapshot.error.as_deref(), Some(WORKER_UNRESPONSIVE));
        assert!(snapshot.cleanup_confirmed && captured.confirmed);
        assert_eq!(captured.receipt.reason, EndReason::WorkerUnresponsive);
        assert_eq!(captured.receipt.audio_cleanup, Some(true));
        assert_eq!(captured.receipt.input_cleanup, Some(true));
    }
}
#[test]
fn late_stalled_during_final_updates_error_and_exact_pending_receipt() {
    let (result, snapshot, captured) = terminal(Ok(()), EndReason::Cancelled, false, true, true);
    assert_eq!(result, Err(WORKER_UNRESPONSIVE.into()));
    assert_eq!(snapshot.error.as_deref(), Some(WORKER_UNRESPONSIVE));
    assert!(snapshot.cleanup_confirmed && captured.confirmed);
    assert_eq!(captured.receipt.reason, EndReason::WorkerUnresponsive);
}
#[test]
fn a_real_first_fault_is_not_relabelled_by_late_supervision() {
    for reason in [EndReason::TransportFailure, EndReason::BindFailure, EndReason::SeekFailure, EndReason::TargetLost, EndReason::VoiceLost, EndReason::WorkerPanic, EndReason::UiUnavailable] {
        for (before, late) in [(true, false), (false, true)] {
            let (result, snapshot, captured) = terminal(Err("fixture first fault".into()), reason, before, late, true);
            assert_eq!(result, Err("fixture first fault".into()), "{reason:?}");
            assert_eq!(snapshot.error.as_deref(), Some("fixture first fault"));
            assert_eq!(captured.receipt.reason, reason);
            assert!(snapshot.cleanup_confirmed && captured.confirmed);
        }
    }
}
#[test]
fn clean_stop_remains_normal_but_missing_final_stays_a_failure() {
    let (result, snapshot, captured) = terminal(Ok(()), EndReason::Cancelled, false, false, true);
    assert_eq!(result, Ok(()));
    assert!(snapshot.cleanup_confirmed && captured.confirmed);
    assert_eq!(captured.receipt.reason, EndReason::Cancelled);
    let (result, snapshot, captured) = terminal(Ok(()), EndReason::Completed, false, false, false);
    assert_eq!(result, Err("fixture missing FINAL".into()));
    assert!(!snapshot.cleanup_confirmed || captured.confirmed);
    assert!(!captured.confirmed);
    assert_eq!(captured.receipt.reason, EndReason::FinalizationFailure);
}
#[test]
fn stalled_and_missing_final_keep_fault_and_failed_handshake_separate() {
    let (result, snapshot, captured) = terminal(Ok(()), EndReason::StopKey, false, true, false);
    assert_eq!(result, Err(WORKER_UNRESPONSIVE.into()));
    assert_eq!(snapshot.error.as_deref(), Some(WORKER_UNRESPONSIVE));
    assert!(!snapshot.cleanup_confirmed && !captured.confirmed);
    assert_eq!(captured.receipt.reason, EndReason::WorkerUnresponsive);
    assert_eq!(captured.receipt.audio_cleanup, Some(true));
    assert_eq!(captured.receipt.input_cleanup, Some(true));
}
'''.replace('BODY', tail)

out.write_text(preamble + enum + '\n' + constants + '\nimpl Snapshot {\n' + confirm + '\n}\n' + helpers + '\n' + tests)
print(json.dumps({'harness': str(out), 'source': str(root), 'production_tail_bytes': len(tail.encode()), 'helper_bytes': len(helpers.encode()), 'scope': 'production terminal flow; mocked OS owner/receipt sink; portable receipt tests exercise actual on-disk implementation'}, ensure_ascii=False))
