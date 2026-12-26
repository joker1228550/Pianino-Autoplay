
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Completed,
    Cancelled,
    StopKey,
    PreparationFailure,
    WaitFailure,
    WaitTimeout,
    TargetLost,
    VoiceLost,
    BindFailure,
    TransportFailure,
    WorkerPanic,
    WorkerUnresponsive,
    InputOwnerLost,
    UiUnavailable,
    SeekFailure,
    FinalizationPending,
    FinalizationFailure,
}
const INPUT_OWNER_LOST: &str = "Независимый владелец P09 завершён без подтверждения освобождения клавиш. Новые сеансы заблокированы. Проверьте клавиши и звук перед перезапуском приложения.";
const INPUT_OWNER_STOPPED: &str = "Независимый владелец клавиш P09 прервал сеанс. Останавливаем звук и проверяем освобождение клавиш.";
const WORKER_UNRESPONSIVE: &str = "Рабочий поток P09 не подтвердил работу вовремя. Помощник остановил ввод и освобождает собственные клавиши. Для продолжения подготовьте выступление заново.";
impl Snapshot {
fn confirm_finalization(&mut self, marker: &Result<(), String>) {
        if let Err(error) = marker {
            self.cleanup_confirmed = false;
            if self.error.is_none() {
                self.error = Some(error.clone());
            }
        }
    }
}
fn final_supervision(
    result: Result<(), String>,
    reason: &Cell<EndReason>,
    failure: Option<SupervisionFailure>,
) -> Result<(), String> {
    match (result, failure) {
        (Ok(()), Some(SupervisionFailure::WorkerUnresponsive)) => {
            reason.set(EndReason::WorkerUnresponsive);
            Err(WORKER_UNRESPONSIVE.into())
        }
        (result, _) => result,
    }
}

fn terminal(mut result: Result<(), String>, initial: EndReason, before: bool, late: bool, marker_ok: bool) -> (Result<(), String>, Snapshot, Captured) {
    let reason = Cell::new(initial);
    let owner = Control { failure: Mutex::new(None), parent_clean: AtomicBool::new(true),
        input_clean: AtomicBool::new(false), snapshot: Mutex::new(Snapshot::default()) };
    let mut supervisor = Supervisor { failure: Cell::new(before.then_some(SupervisionFailure::WorkerUnresponsive)), late, marker_ok };
    let root = PathBuf::new();
    let (mode, monitor, offset_ms, correction_ms, faults) = (0, false, 0, 0, FaultLog);
    CAPTURED.with(|capture| *capture.borrow_mut() = None);
    let result = (|| {
                        let mut result = match (
                    result,
                    *owner.failure.lock().unwrap_or_else(|e| e.into_inner()),
                ) {
                    (Ok(()), Some(error)) => {
                        reason.set(EndReason::UiUnavailable);
                        Err(error.into())
                    }
                    (result, _) => result,
                };
                owner.complete_if_open(&result);
                let mut snapshot = owner.read();
                snapshot.audio_faults = snapshot.audio_faults.union(faults.snapshot());
                let audio_clean = owner.parent_clean.load(Ordering::Acquire);
                supervisor.cancel();
                // A lost Down ACK can leave the parent's ledger empty.
                // Only the actual writer can certify the helper's ledger;
                // retain the live Job while that independent cleanup runs.
                let key_wait = Instant::now();
                while !supervisor.keys_clean() {
                    if supervisor.cleanup_unavailable() {
                        reason.set(EndReason::InputOwnerLost);
                        result = Err(INPUT_OWNER_LOST.into());
                        break;
                    }
                    let delayed = key_wait.elapsed() >= Duration::from_secs(2);
                    snapshot.phase = Phase::Running(if delayed {
                        Stage::CleanupFailed
                    } else {
                        Stage::Stopping
                    });
                    snapshot.cleanup_confirmed = false;
                    snapshot.error = if delayed {
                        Some("Ожидаем подтверждения освобождения клавиш помощником P09.".into())
                    } else {
                        result.as_ref().err().cloned()
                    };
                    owner.publish(snapshot.clone());
                    thread::sleep(if delayed { RETRY } else { POLL });
                }
                let input_clean = supervisor.keys_clean();
                owner.input_clean.store(input_clean, Ordering::Release);
                snapshot.phase = Phase::Closed;
                snapshot.cleanup_confirmed = audio_clean && input_clean;
                snapshot.error = result.as_ref().err().cloned();
                // Do not mark an error or unconfirmed cleanup as a completed
                // performance, even if a final frame was reached.
                if result.is_err() && reason.get() == EndReason::Completed {
                    reason.set(EndReason::TransportFailure);
                }
                let receipt = Receipt {
                    mode,
                    monitor,
                    offset_ms,
                    correction_ms,
                    reason: reason.get(),
                    frame: snapshot.frame,
                    duration: snapshot.duration,
                    audio: Some(snapshot.audio),
                    audio_faults: Some(snapshot.audio_faults),
                    audio_cleanup: Some(audio_clean),
                    input_cleanup: Some(input_clean),
                    cleanup_confirmed: snapshot.cleanup_confirmed,
                    cleanup_failures: snapshot.cleanup_failures,
                    start: snapshot.start_timing,
                    timing: snapshot.timing,
                };
                // Persist Pending while the helper still owns the lease.
                // Confirm the outcome only after the final handshake; a
                // later session cannot be overwritten by this final write.
                let mut finishing = snapshot.clone();
                finishing.phase = Phase::Running(Stage::Stopping);
                finishing.cleanup_confirmed = false;
                owner.publish(finishing);
                let pending_receipt = receipt.begin(&root);
                let marker = supervisor.finish(snapshot.cleanup_confirmed);
                // Read the sticky watchdog outcome after the actual FINAL
                // and exit barrier. Stop or successful resource cleanup
                // cannot erase a delayed STALLED frame. A prior run fault
                // retains its original message and reason; this is not a
                // retrospective guess about the source of that failure.
                result = final_supervision(result, &reason, supervisor.supervision_failure());
                snapshot.error = result.as_ref().err().cloned();
                snapshot.receipt_saved = Some(
                    pending_receipt
                        .and_then(|pending| {
                            pending.finish_with_reason(marker.is_ok(), reason.get())
                        })
                        .is_ok(),
                );
                // The receipt records the two resource owners separately;
                // the UI must additionally require the final lease handshake.
                snapshot.confirm_finalization(&marker);
                owner.publish(snapshot);
                result.and(marker)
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
