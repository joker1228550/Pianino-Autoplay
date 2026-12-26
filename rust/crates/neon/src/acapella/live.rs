//! Serialized Windows transport and audio owner. The independent input
//! helper owns accepted keyboard edges and the recovery lease; this worker
//! owns COM, prepared PCM and explicit commands. No CI game activation.

use super::{
    audio::{
        analysis::{ScanDisplay, ScanProgress},
        fault::{FaultLog, Faults},
    },
    binding::{Binding, SongIdentity},
    commands::{CommandGate, CommandState, CommandTicket, ControlPhase, UiCommand},
    continuous_cue::ContinuousCue,
    input::{
        InputBackend,
        supervisor::{BrokerInput, CancelHandle, StartFailure, SupervisionFailure, Supervisor},
        windows::Selection,
    },
    launch::Stage,
    live_input::{Command, Controls, Notes, voice_still_down_cancellable},
    manual_sync::ChordKeys,
    operation::OperationError,
    performance::{Monotonic, StartTiming},
    profile::{Mode, Profile},
    receipt::{EndReason, Receipt},
    scheduler::TimingStats,
    session_plan::{WindowsArmed, arm_windows_cancellable},
};
use crate::keys::Mapping;
use pianino_assist::majestic::Review;
use pianino_output::{StartGate, State};
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(5);
const ARMED_HEALTH_INTERVAL: Duration = Duration::from_millis(50);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(30);
const WAIT: Duration = Duration::from_secs(120);
const RETRY: Duration = Duration::from_millis(250);
const INPUT_OWNER_LOST: &str = "Независимый владелец P09 завершён без подтверждения освобождения клавиш. Новые сеансы заблокированы. Проверьте клавиши и звук перед перезапуском приложения.";
const INPUT_OWNER_STOPPED: &str = "Независимый владелец клавиш P09 прервал сеанс. Останавливаем звук и проверяем освобождение клавиш.";
const WORKER_UNRESPONSIVE: &str = "Рабочий поток P09 не подтвердил работу вовремя. Помощник остановил ввод и освобождает собственные клавиши. Для продолжения подготовьте выступление заново.";

fn input_owner_error(target: &BrokerInput, reason: &Cell<EndReason>) -> &'static str {
    if target.supervision_failure() == Some(SupervisionFailure::WorkerUnresponsive) {
        reason.set(EndReason::WorkerUnresponsive);
        WORKER_UNRESPONSIVE
    } else {
        reason.set(EndReason::TransportFailure);
        INPUT_OWNER_STOPPED
    }
}

fn check_input_owner(target: &BrokerInput, reason: &Cell<EndReason>) -> Result<(), OperationError> {
    target.check_owner().map_err(|error| match error {
        OperationError::Cancelled => OperationError::Cancelled,
        OperationError::Fault(_) => OperationError::Fault(input_owner_error(target, reason).into()),
    })
}

fn check_live_target(target: &BrokerInput, reason: &Cell<EndReason>) -> Result<(), OperationError> {
    check_input_owner(target, reason)?;
    if !target.check_physical_cancellable()? {
        reason.set(EndReason::TargetLost);
        return Err("Выбранное окно потеряло фокус. Выступление остановлено.".into());
    }
    Ok(())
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

fn finish_source_result(
    result: Result<(), String>,
    finished: Result<(), String>,
    reason: &Cell<EndReason>,
) -> Result<(), String> {
    let result = result.and(finished);
    if result.is_err()
        && matches!(
            reason.get(),
            EndReason::Completed | EndReason::Cancelled | EndReason::StopKey
        )
    {
        reason.set(EndReason::TransportFailure);
    }
    result
}

fn armed_health_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= ARMED_HEALTH_INTERVAL)
}

fn guarded<T>(operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    // Do not export arbitrary panic payloads. The caller retains the
    // actual resource owner and takes the ordinary confirmed Stop path.
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока P09.".into()))
}

fn observe_unwind<T>(
    reason: &Cell<EndReason>,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|_| {
        reason.set(EndReason::WorkerPanic);
        Err("Авария рабочего потока P09.".into())
    })
}

fn observe_unwind_cancellable<T>(
    reason: &Cell<EndReason>,
    operation: impl FnOnce() -> Result<T, OperationError>,
) -> Result<T, OperationError> {
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|_| {
        reason.set(EndReason::WorkerPanic);
        Err("Авария рабочего потока P09.".into())
    })
}

pub struct Request {
    pub diagnostic_root: PathBuf,
    pub expected: SongIdentity,
    pub binding: Binding,
    pub profile: Profile,
    pub review: Arc<Review>,
    pub mapping: Mapping,
    pub target: Selection,
    pub authorized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    AwaitingStart,
    Running(Stage),
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub frame: u64,
    pub duration: u64,
    pub voice_held: bool,
    pub midi_done: bool,
    /// A genuine Completed outcome after source, input and FINAL barriers.
    /// Position and MIDI progress alone never authorize this flag.
    pub completed: bool,
    pub audio: State,
    pub audio_faults: Faults,
    pub signal_peak: u16,
    pub waiting: bool,
    pub seeking: bool,
    pub chord: Option<(usize, usize)>,
    pub chord_keys: Option<ChordKeys>,
    pub continuous_cue: Option<ContinuousCue>,
    pub timing: Option<TimingStats>,
    pub start_timing: StartTiming,
    pub cleanup_confirmed: bool,
    pub cleanup_failures: u32,
    pub receipt_saved: Option<bool>,
    pub error: Option<String>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            phase: Phase::Preparing,
            frame: 0,
            duration: 0,
            voice_held: false,
            midi_done: false,
            completed: false,
            audio: State::Ready,
            audio_faults: Faults::default(),
            signal_peak: 0,
            waiting: false,
            seeking: false,
            chord: None,
            chord_keys: None,
            continuous_cue: None,
            timing: None,
            start_timing: StartTiming::default(),
            cleanup_confirmed: true, // No resources have been started.
            cleanup_failures: 0,
            receipt_saved: None,
            error: None,
        }
    }
}

impl Snapshot {
    fn urgent_change(&self, previous: &Self) -> bool {
        self.phase != previous.phase
            || self.duration != previous.duration
            || self.voice_held != previous.voice_held
            || self.midi_done != previous.midi_done
            || self.completed != previous.completed
            || self.audio != previous.audio
            || self.audio_faults != previous.audio_faults
            || self.waiting != previous.waiting
            || self.seeking != previous.seeking
            || self.chord != previous.chord
            || self.chord_keys != previous.chord_keys
            || self.continuous_cue != previous.continuous_cue
            || self.start_timing != previous.start_timing
            || self.cleanup_confirmed != previous.cleanup_confirmed
            || self.cleanup_failures != previous.cleanup_failures
            || self.receipt_saved != previous.receipt_saved
            || self.error != previous.error
            || self.timing.map(|t| t.deadline_failed) != previous.timing.map(|t| t.deadline_failed)
    }

    fn publish_due(&self, previous: &Self, elapsed: Duration) -> bool {
        self.urgent_change(previous) || self != previous && elapsed >= PROGRESS_INTERVAL
    }

    fn confirm_finalization(&mut self, marker: &Result<(), String>) {
        if let Err(error) = marker {
            self.cleanup_confirmed = false;
            self.completed = false;
            if self.error.is_none() {
                self.error = Some(error.clone());
            }
        }
    }

    fn confirm_outcome(
        &mut self,
        reason: EndReason,
        result: &Result<(), String>,
        marker: &Result<(), String>,
    ) {
        self.confirm_finalization(marker);
        self.completed = reason == EndReason::Completed
            && result.is_ok()
            && self.phase == Phase::Closed
            && self.cleanup_confirmed
            && self.error.is_none();
    }

    fn control_phase(&self) -> ControlPhase {
        match self.phase {
            Phase::AwaitingStart => ControlPhase::AwaitingStart,
            Phase::Running(Stage::Paused) if self.seeking => ControlPhase::Seeking,
            Phase::Running(stage) => ControlPhase::from_stage(stage),
            _ => ControlPhase::Unavailable,
        }
    }
}

#[derive(Default)]
struct TerminalDecision {
    failure: Option<&'static str>,
    decided: bool,
}

impl TerminalDecision {
    fn reported_result(
        &self,
        reason: &Cell<EndReason>,
        result: Result<(), String>,
    ) -> Result<(), String> {
        result?;
        if let Some(error) = self.failure {
            reason.set(EndReason::UiUnavailable);
            return Err(error.into());
        }
        Ok(())
    }
}

struct Control {
    gate: Arc<StartGate>,
    cancel: Arc<AtomicBool>,
    commands: CommandGate,
    input_cancel: Mutex<Option<CancelHandle>>,
    terminal: Mutex<TerminalDecision>,
    parent_clean: AtomicBool,
    input_clean: AtomicBool,
    snapshot: Mutex<Snapshot>,
    scan: Arc<ScanProgress>,
}

impl Control {
    fn check_generation(&self, session: u64) -> Result<(), OperationError> {
        if !self.gate.is_current(session) {
            return Err(OperationError::Cancelled);
        }
        OperationError::check_stop(&self.cancel)
    }

    fn check_completion_generation(&self, session: u64) -> Result<(), OperationError> {
        if self.gate.is_current(session) {
            Ok(())
        } else {
            Err(OperationError::Cancelled)
        }
    }

    fn operation_result<T>(
        &self,
        reason: &Cell<EndReason>,
        result: Result<T, OperationError>,
    ) -> Result<Option<T>, String> {
        match result {
            // A successful value may be the sole Armed/Performance owner.
            // Transfer it before checking UI failure; its caller must retain
            // it through the ordinary acknowledged cleanup path.
            Ok(value) => Ok(Some(value)),
            Err(OperationError::Cancelled) => {
                reason.set(EndReason::Cancelled);
                self.reported_result(reason, Ok(()))?;
                Ok(None)
            }
            Err(OperationError::Fault(error)) => {
                if matches!(
                    reason.get(),
                    EndReason::Completed | EndReason::Cancelled | EndReason::StopKey
                ) {
                    reason.set(EndReason::TransportFailure);
                }
                Err(error)
            }
        }
    }

    fn reported_result(
        &self,
        reason: &Cell<EndReason>,
        result: Result<(), String>,
    ) -> Result<(), String> {
        self.terminal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reported_result(reason, result)
    }

    fn final_result(
        &self,
        session: u64,
        reason: &Cell<EndReason>,
        result: Result<(), String>,
    ) -> Result<(), String> {
        // After every resource/helper barrier, serialize the terminal
        // decision with acceptance of Stop/fail. Read the sticky fault and
        // generation under the same lock: fail cannot become only Cancelled
        // between those observations. No receipt I/O is inside this lock.
        let mut terminal = self.terminal.lock().unwrap_or_else(|e| e.into_inner());
        let result = terminal.reported_result(reason, result);
        if result.is_ok()
            && reason.get() == EndReason::Completed
            && self.check_completion_generation(session).is_err()
        {
            reason.set(EndReason::Cancelled);
        }
        terminal.decided = true;
        result
    }

    fn publish(&self, mut snapshot: Snapshot) {
        // Parent-side cleanup cannot certify a Down whose helper ACK
        // was lost. Never expose aggregate success before both owners.
        let input_clean = self.input_clean.load(Ordering::Acquire);
        let audio_clean = self.parent_clean.load(Ordering::Acquire);
        snapshot.cleanup_confirmed &= input_clean && audio_clean;
        snapshot.completed &= snapshot.phase == Phase::Closed
            && snapshot.cleanup_confirmed
            && snapshot.error.is_none();
        if snapshot.phase == Phase::Closed {
            // A panic may leave the last sampled indicator stale. Clear
            // each only when its actual independent owner confirms Stop.
            if input_clean {
                snapshot.voice_held = false;
            }
            if audio_clean {
                snapshot.signal_peak = 0;
            }
        }
        self.commands.publish_phase(snapshot.control_phase());
        *self.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;
    }

    fn read(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    fn stop(&self) -> bool {
        // Only an explicit stop/failure invalidates completion authority.
        // Internal cleanup still cancels every resource and command owner.
        let terminal = self.terminal.lock().unwrap_or_else(|e| e.into_inner());
        if terminal.decided {
            return false;
        }
        self.gate.cancel();
        drop(terminal);
        self.cancel_resources();
        true
    }

    fn cancel_resources(&self) {
        self.commands.stop();
        self.cancel.store(true, Ordering::Release);
        if let Some(cancel) = &*self.input_cancel.lock().unwrap_or_else(|e| e.into_inner()) {
            cancel.cancel();
        }
    }

    fn install_input_cancel(&self, cancel: CancelHandle) {
        self.input_clean.store(false, Ordering::Release);
        let mut slot = self.input_cancel.lock().unwrap_or_else(|e| e.into_inner());
        if self.cancelled() {
            cancel.cancel();
        }
        *slot = Some(cancel);
    }

    fn fail(&self, reason: &'static str) -> bool {
        let mut terminal = self.terminal.lock().unwrap_or_else(|e| e.into_inner());
        if terminal.decided {
            return false;
        }
        terminal.failure.get_or_insert(reason);
        self.gate.cancel();
        drop(terminal);
        self.cancel_resources();
        true
    }

    fn startup_failed(&self, error: StartFailure) -> Result<(), String> {
        self.input_clean
            .store(error.cleanup_confirmed, Ordering::Release);
        let result = Err(error.message);
        self.terminal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .decided = true;
        self.complete_if_open(&result);
        result
    }

    // Even preparation errors and cancellation before arm must publish
    // a terminal snapshot. Never claim reset after losing an armed owner.
    fn complete_if_open(&self, result: &Result<(), String>) {
        self.cancel_resources();
        let mut snapshot = self.read();
        if snapshot.phase == Phase::Closed {
            return;
        }
        snapshot.phase = Phase::Closed;
        snapshot.completed = false;
        snapshot.waiting = false;
        snapshot.seeking = false;
        snapshot.chord_keys = None;
        snapshot.continuous_cue = None;
        snapshot.audio = if self.parent_clean.load(Ordering::Acquire) {
            State::Stopped
        } else {
            State::Failed
        };
        snapshot.error = result.as_ref().err().cloned();
        self.publish(snapshot);
    }
}

pub struct Job {
    control: Arc<Control>,
    thread: Option<JoinHandle<Result<(), String>>>,
}

/// A session-bound UI endpoint. It carries no device or input authority;
/// every request is checked again by the live resource owner. The native
/// nonactivating controls may retain this handle, never the whole Job.
#[derive(Clone)]
pub struct UiHandle {
    control: Arc<Control>,
    worker: thread::Thread,
}

impl UiHandle {
    pub fn state(&self) -> CommandState {
        self.control.commands.state()
    }

    pub fn request(&self, ticket: CommandTicket, command: UiCommand) -> Result<(), &'static str> {
        if self.control.cancelled() {
            return Err("Выступление уже останавливается.");
        }
        self.control.commands.request(ticket, command)?;
        self.worker.unpark();
        Ok(())
    }

    pub fn stop(&self) {
        self.control.stop();
        self.worker.unpark();
    }

    pub fn stopping(&self) -> bool {
        self.control.cancelled()
    }

    pub fn fail(&self, reason: &'static str) {
        self.control.fail(reason);
        self.worker.unpark();
    }
}

impl Job {
    pub fn start(request: Request) -> Result<Self, String> {
        if !request.authorized {
            return Err("Нужен явный допуск выбранной цели и разрешённого режима.".into());
        }
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        let control = Arc::new(Control {
            gate,
            cancel: Arc::new(AtomicBool::new(false)),
            commands: CommandGate::new()?,
            input_cancel: Mutex::new(None),
            terminal: Mutex::new(TerminalDecision::default()),
            parent_clean: AtomicBool::new(true),
            input_clean: AtomicBool::new(true),
            snapshot: Mutex::new(Snapshot::default()),
            scan: Arc::new(ScanProgress::default()),
        });
        let owner = Arc::clone(&control);
        let thread = thread::Builder::new()
            .name("p09-performance".into())
            .spawn(move || {
                let reason = Cell::new(EndReason::PreparationFailure);
                let root = request.diagnostic_root.clone();
                // The child owns both accepted input and the interlock.
                // Its Ready reply must precede opening any audio endpoint.
                let mut supervisor = match Supervisor::start(
                    &root,
                    &request.target,
                    request.profile.config,
                    &request.mapping.preparation(),
                    session,
                    request.authorized,
                ) {
                    Ok(supervisor) => supervisor,
                    Err(error) => return owner.startup_failed(error),
                };
                owner.install_input_cancel(supervisor.cancellation());
                let mode = request.profile.mode;
                let monitor = request.profile.monitor.is_some();
                let offset_ms = request.binding.settings.offset_ms;
                let correction_ms = request.profile.correction_ms;
                let faults = FaultLog::default();
                let result = observe_unwind(&reason, || {
                    run(
                        request,
                        session,
                        &owner,
                        &reason,
                        supervisor
                            .backend()
                            .with_stop_token(Arc::clone(&owner.cancel)),
                        faults.clone(),
                    )
                });
                let mut result = match (
                    result,
                    owner
                        .terminal
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .failure,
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
                        if result.is_ok() {
                            reason.set(EndReason::InputOwnerLost);
                            result = Err(INPUT_OWNER_LOST.into());
                        }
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
                if result.is_err()
                    && matches!(
                        reason.get(),
                        EndReason::Completed | EndReason::Cancelled | EndReason::StopKey
                    )
                {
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
                result = owner.final_result(session, &reason, result);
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
                snapshot.confirm_outcome(reason.get(), &result, &marker);
                owner.publish(snapshot);
                result.and(marker)
            })
            .map_err(|_| "Не удалось создать рабочий поток выступления.")?;
        Ok(Self {
            control,
            thread: Some(thread),
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        self.control.read()
    }

    pub fn ui_handle(&self) -> UiHandle {
        UiHandle {
            control: Arc::clone(&self.control),
            worker: self.thread.as_ref().expect("live worker").thread().clone(),
        }
    }

    pub fn preparation_progress(&self, snapshot: &Snapshot) -> Option<ScanDisplay> {
        if snapshot.phase != Phase::Preparing || self.control.cancelled() {
            return None;
        }
        self.control.scan.display()
    }

    pub fn stopping(&self) -> bool {
        self.control.cancelled()
    }

    pub fn stop(&self) {
        self.control.stop();
        if let Some(worker) = &self.thread {
            // A token also covers Stop arriving immediately before park.
            worker.thread().unpark();
        }
    }

    pub fn fail(&self, reason: &'static str) {
        self.control.fail(reason);
        if let Some(worker) = &self.thread {
            worker.thread().unpark();
        }
    }

    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_some_and(JoinHandle::is_finished)
    }

    /// The UI calls this only after finished(). Cleanup failure in the
    /// active loop keeps its owner alive for retry instead of permitting
    /// another performance with a possibly held voice.
    pub fn finish(self) -> Result<(), String> {
        self.finish_with_snapshot().1
    }

    /// Read the final state only after joining the actual worker. A panic
    /// outside the guarded transport (including startup/finalization)
    /// cannot inherit a previously optimistic cleanup snapshot.
    pub fn finish_with_snapshot(mut self) -> (Snapshot, Result<(), String>) {
        let joined = self.thread.take().expect("finished session").join();
        let (snapshot, result) = final_join(self.control.read(), joined);
        self.control
            .terminal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .decided = true;
        self.control.cancel_resources();
        self.control.publish(snapshot.clone());
        (snapshot, result)
    }
}

fn final_join(
    mut snapshot: Snapshot,
    joined: std::thread::Result<Result<(), String>>,
) -> (Snapshot, Result<(), String>) {
    let result = match joined {
        Ok(result) if snapshot.phase == Phase::Closed => result,
        other => {
            // Neither a normal-looking old snapshot nor a returned Ok
            // proves final cleanup if the worker skipped its close phase.
            let error = match other {
                Ok(Err(error)) => error,
                Ok(Ok(())) => "Владелец P09 не опубликовал завершение.".into(),
                Err(_) => "Рабочий поток выступления аварийно завершён.".into(),
            };
            snapshot.completed = false;
            snapshot.cleanup_confirmed = false;
            snapshot.phase = Phase::Closed;
            snapshot.waiting = false;
            snapshot.seeking = false;
            snapshot.chord_keys = None;
            snapshot.continuous_cue = None;
            snapshot.signal_peak = 0;
            snapshot.audio = State::Failed;
            snapshot.error = Some(error.clone());
            Err(error)
        }
    };
    if !snapshot.cleanup_confirmed && result.is_ok() {
        snapshot.completed = false;
        let error = "Очистка P09 не подтверждена.".to_owned();
        snapshot.error = Some(error.clone());
        return (snapshot, Err(error));
    }
    if let Err(error) = &result {
        snapshot.completed = false;
        snapshot.error.get_or_insert_with(|| error.clone());
    }
    (snapshot, result)
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}

// Even without submitted PCM, a failed reset must not masquerade as
// a closed session. Retain the armed owner and retry, as in live cleanup.
fn close_armed(
    control: &Control,
    mut snapshot: Snapshot,
    mut result: Result<(), String>,
    mut stop: impl FnMut() -> Result<(), String>,
    mut retry: impl FnMut(),
) -> Result<(), String> {
    control.cancel_resources();
    snapshot.waiting = false;
    snapshot.seeking = false;
    snapshot.chord_keys = None;
    snapshot.continuous_cue = None;
    loop {
        match guarded(&mut stop) {
            Ok(()) => {
                control.parent_clean.store(true, Ordering::Release);
                snapshot.phase = Phase::Closed;
                snapshot.audio = State::Stopped;
                snapshot.cleanup_confirmed = true;
                snapshot.error = result.as_ref().err().cloned();
                control.publish(snapshot);
                return result;
            }
            Err(error) => {
                if result.is_ok() {
                    result = Err(error.clone());
                }
                snapshot.phase = Phase::Running(Stage::CleanupFailed);
                snapshot.audio = State::Failed;
                snapshot.cleanup_confirmed = false;
                snapshot.cleanup_failures = snapshot.cleanup_failures.saturating_add(1);
                snapshot.error = Some(error);
                control.publish(snapshot.clone());
                retry();
            }
        }
    }
}

fn close_prepared(
    control: &Control,
    snapshot: Snapshot,
    result: Result<(), String>,
    armed: &mut WindowsArmed,
    reason: &Cell<EndReason>,
) -> Result<(), String> {
    let result = close_armed(
        control,
        snapshot,
        result,
        || armed.stop(),
        || thread::sleep(RETRY),
    );
    // An Armed owner has never held input. Reset is acknowledged before
    // joining its decoder, and a late producer failure remains an error.
    let finished = guarded(|| armed.finish_source());
    let result = finish_source_result(result, finished, reason);
    let mut snapshot = control.read();
    snapshot.audio_faults = snapshot.audio_faults.union(armed.audio_faults());
    snapshot.error = result.as_ref().err().cloned();
    control.publish(snapshot);
    result
}

fn run(
    request: Request,
    session: u64,
    control: &Control,
    reason: &Cell<EndReason>,
    target: BrokerInput,
    faults: FaultLog,
) -> Result<(), String> {
    let prepared = observe_unwind_cancellable(reason, || {
        check_input_owner(&target, reason)?;
        control.check_generation(session)?;
        arm_windows_cancellable(
            request.expected,
            request.binding,
            &request.profile,
            &request.review,
            request.mapping,
            Arc::clone(&control.gate),
            session,
            Arc::clone(&control.cancel),
            Arc::clone(&control.scan),
            faults.clone(),
        )
    });
    let mut armed = match control.operation_result(reason, prepared)? {
        Some(armed) => armed,
        None => return Ok(()),
    };
    let mut snapshot = Snapshot {
        phase: Phase::Preparing,
        duration: armed.timeline().duration(),
        cleanup_confirmed: false,
        ..Snapshot::default()
    };
    control.parent_clean.store(false, Ordering::Release);
    let continuous = armed.take_continuous_cue();
    if (request.profile.mode == Mode::Continuous) != continuous.is_some() {
        return close_prepared(
            control,
            snapshot,
            Err("Не согласован подготовленный режим подсказок MIDI.".into()),
            &mut armed,
            reason,
        );
    }
    if let Err(error) = control.check_generation(session) {
        let result = control
            .operation_result::<()>(reason, Err(error))
            .map(|_| ());
        return close_prepared(control, snapshot, result, &mut armed, reason);
    }
    // No voice, input or Ready ticket before the complete immutable plan.
    snapshot.phase = Phase::AwaitingStart;
    control.publish(snapshot.clone());
    let commands = armed.commands();
    let voice = armed.config().voice.physical();
    let mut controls = Controls::default();
    let started_wait = Instant::now();
    let mut last_health = None;
    // Arming does not accept a held Start key or automatically switch focus.
    reason.set(EndReason::WaitFailure);
    let wait = observe_unwind_cancellable(reason, || {
        loop {
            if !target.target_exists() {
                reason.set(EndReason::TargetLost);
                return Err("Выбранный игровой процесс завершён.".into());
            }
            check_input_owner(&target, reason)?;
            control.check_generation(session)?;
            if started_wait.elapsed() >= WAIT {
                reason.set(EndReason::WaitTimeout);
                return Err("Время ожидания старта истекло. Подготовьте выступление снова.".into());
            }
            if armed_health_due(last_health, Instant::now()) {
                armed.check_health_cancellable()?;
                last_health = Some(Instant::now());
            }
            let keyboard = controls.sample_cancellable(&target, commands)?;
            let ui = control.commands.take(ControlPhase::AwaitingStart);
            if keyboard == Some(Command::Stop) {
                reason.set(EndReason::StopKey);
                return Ok(false);
            }
            // A UI ticket does not grant foreground authority. Discard
            // a request made before a focus change, including during arm.
            control.check_generation(session)?;
            match keyboard {
                Some(Command::Start) => {
                    // Never use the idle health cache to authorize Start.
                    armed.check_health_cancellable()?;
                    return Ok(true);
                }
                _ if ui == Some(UiCommand::Start) && target.check_physical_cancellable()? => {
                    armed.check_health_cancellable()?;
                    return Ok(true);
                }
                _ => {}
            }
            if !control.cancelled() {
                thread::park_timeout(POLL);
            }
        }
    });
    let wait = control.operation_result(reason, wait).and_then(|value| {
        control.reported_result(reason, Ok(()))?;
        Ok(value)
    });
    match wait {
        Ok(Some(true)) if control.check_generation(session).is_ok() => {}
        other => {
            if matches!(other, Ok(Some(true))) {
                reason.set(EndReason::Cancelled);
            }
            return close_prepared(control, snapshot, other.map(|_| ()), &mut armed, reason);
        }
    }
    // Bind only while foreground and after a new observed Start edge.
    reason.set(EndReason::BindFailure);
    let bound = armed.bind_with_recovery_cancellable(
        target.clone(),
        Monotonic::default(),
        |error, stop| {
            let outcome = control
                .operation_result::<()>(reason, Err(error.clone()))
                .map(|_| ());
            match close_armed(control, snapshot.clone(), outcome, stop, || {
                thread::sleep(RETRY)
            }) {
                Ok(()) => error,
                Err(error) => OperationError::Fault(error),
            }
        },
    );
    let mut performance = match control.operation_result(reason, bound)? {
        Some(performance) => performance,
        None => return Ok(()),
    };
    snapshot.phase = Phase::Running(Stage::Idle);
    snapshot.cleanup_confirmed = false;
    control.publish(snapshot.clone());
    let mut published = snapshot.clone();
    let mut published_at = Instant::now();
    let mut notes = (request.profile.mode == Mode::Chords).then(|| Notes::new(request.mapping));
    let mut edges = Vec::new();
    if notes.is_some() {
        edges.reserve_exact(54);
    }
    reason.set(EndReason::TransportFailure);
    let result = observe_unwind_cancellable(reason, || {
        check_live_target(&target, reason)?;
        control.check_generation(session)?;
        target.pulse(Instant::now())?;
        performance.start_cancellable(request.authorized)?;
        loop {
            // Progress belongs to this real control loop, including its
            // paused/Chord/seek states, never to a masking timer thread.
            target.pulse(Instant::now())?;
            let seeking = performance.seeking();
            if snapshot.seeking && !seeking {
                // Physical holds at the new position seed a fresh
                // baseline; they cannot earn a chord attack on seek.
                notes = (request.profile.mode == Mode::Chords).then(|| Notes::new(request.mapping));
            }
            snapshot.seeking = seeking;
            snapshot.phase = Phase::Running(performance.stage());
            snapshot.frame = performance.frame();
            snapshot.voice_held = performance.voice_held();
            snapshot.audio = performance.audio_status().state;
            snapshot.audio_faults = performance.audio_faults();
            snapshot.signal_peak = performance.signal_peak();
            snapshot.midi_done = performance.midi_done();
            snapshot.waiting = performance.waiting_for_chord();
            snapshot.chord = performance.manual_progress();
            snapshot.chord_keys = if !seeking
                && matches!(
                    snapshot.phase,
                    Phase::Running(Stage::Playing | Stage::Paused)
                ) {
                performance.manual_chord_keys()
            } else {
                None
            };
            snapshot.continuous_cue = if !seeking
                && matches!(
                    snapshot.phase,
                    Phase::Running(Stage::Playing | Stage::Paused)
                ) {
                continuous.as_ref().map(|plan| plan.at(snapshot.frame))
            } else {
                None
            };
            snapshot.timing = performance.timing_stats();
            snapshot.start_timing = performance.start_timing();
            snapshot.cleanup_confirmed = performance.cleanup_confirmed();
            if snapshot.cleanup_confirmed {
                control.parent_clean.store(true, Ordering::Release);
            }
            // The UI samples every 35 ms. Only throttle routine progress,
            // never state changes, error reporting or safety checks.
            if snapshot.publish_due(&published, published_at.elapsed()) {
                control.publish(snapshot.clone());
                published.clone_from(&snapshot);
                published_at = Instant::now();
            }
            if performance.cleanup_confirmed() {
                if performance.stage() == Stage::Completed {
                    // The audio owner cancels its own decode token during
                    // natural cleanup. Only the still-current UI generation
                    // can authorize a completed outcome at this boundary.
                    control.check_completion_generation(session)?;
                    reason.set(EndReason::Completed);
                    return Ok(());
                }
                return Err(performance
                    .last_error()
                    .unwrap_or("Выступление завершилось с ошибкой.")
                    .into());
            }
            check_live_target(&target, reason)?;
            control.check_generation(session)?;
            if performance.voice_held() && !voice_still_down_cancellable(&target, voice)? {
                check_live_target(&target, reason)?;
                reason.set(EndReason::VoiceLost);
                return Err("Удержание голоса прервано. Сядьте за пианино заново.".into());
            }
            let keyboard = controls.sample_cancellable(&target, commands)?;
            let ui = control.commands.take(snapshot.control_phase());
            control.check_generation(session)?;
            // Keyboard Stop wins over a queued mouse request. Explicit
            // Pause and Resume are not replayable toggle commands.
            match keyboard {
                Some(Command::Stop) => {
                    reason.set(EndReason::StopKey);
                    return Ok(());
                }
                Some(Command::Start) if performance.stage() == Stage::ManualReady => {
                    performance.manual_ready_cancellable(session)?;
                }
                Some(Command::Pause)
                    if !performance.seeking()
                        && matches!(performance.stage(), Stage::Playing | Stage::Paused) =>
                {
                    performance.toggle_pause_cancellable(session)?;
                }
                _ => match (ui, performance.stage()) {
                    (Some(UiCommand::ConfirmReady), Stage::ManualReady) => {
                        performance.manual_ready_cancellable(session)?;
                    }
                    (Some(UiCommand::Pause), Stage::Playing)
                    | (Some(UiCommand::Resume), Stage::Paused) => {
                        performance.toggle_pause_cancellable(session)?;
                    }
                    (
                        Some(command @ (UiCommand::SeekBackward | UiCommand::SeekForward)),
                        Stage::Paused,
                    ) => {
                        let step = u64::from(pianino_preview::RATE) * 5;
                        let frame = match command {
                            UiCommand::SeekBackward => performance.frame().saturating_sub(step),
                            _ => performance
                                .frame()
                                .saturating_add(step)
                                .min(snapshot.duration),
                        };
                        if let Err(error) = performance.seek_cancellable(session, frame) {
                            reason.set(EndReason::SeekFailure);
                            return Err(error);
                        }
                        // Invalidate the paused ticket even for a seek
                        // that becomes ready on the very next poll.
                        snapshot.seeking = true;
                        snapshot.chord_keys = None;
                        snapshot.continuous_cue = None;
                        control.publish(snapshot.clone());
                        published.clone_from(&snapshot);
                        published_at = Instant::now();
                    }
                    _ => {}
                },
            }
            if let Some(notes) = &mut notes
                && !performance.seeking()
                && matches!(performance.stage(), Stage::Playing | Stage::Paused)
            {
                // First sample seeds held keys; a note from preparation or
                // a previously held E cannot advance the first chord.
                notes.sample_into_cancellable(&target, &mut edges)?;
                performance.manual_sample_cancellable(session, &edges)?;
            }
            let seeking = performance.seeking();
            if let Err(error) = performance.poll_cancellable() {
                if seeking {
                    reason.set(EndReason::SeekFailure);
                }
                return Err(error);
            }
            thread::park_timeout(POLL);
        }
    });
    let result = control.operation_result(reason, result).map(|_| ());
    let mut result = control.reported_result(reason, result);
    control.cancel_resources();
    snapshot.seeking = false;
    snapshot.continuous_cue = None;
    snapshot.error = result.as_ref().err().cloned();
    // Retry failed release/reset while retaining the session owner. The
    // UI may not launch another session or close normally until cleanup.
    while !performance.cleanup_confirmed() {
        if let Err(error) = guarded(|| performance.stop(session)) {
            if result.is_ok() {
                result = Err(error.clone());
            }
            snapshot.phase = Phase::Running(Stage::CleanupFailed);
            snapshot.voice_held = performance.voice_held();
            snapshot.audio = performance.audio_status().state;
            snapshot.audio_faults = performance.audio_faults();
            snapshot.signal_peak = 0;
            snapshot.waiting = false;
            snapshot.chord_keys = None;
            snapshot.start_timing = performance.start_timing();
            snapshot.error = Some(error);
            snapshot.cleanup_confirmed = false;
            snapshot.cleanup_failures = snapshot.cleanup_failures.saturating_add(1);
            if target.cleanup_unavailable() {
                // A terminated helper cannot retry its accepted ledger.
                // Do not invent successful Up or trap the UI forever;
                // terminate unconfirmed and let it block further sessions.
                snapshot.phase = Phase::Closed;
                result = control.reported_result(reason, result);
                if result.is_ok() {
                    reason.set(EndReason::InputOwnerLost);
                    result = Err(INPUT_OWNER_LOST.into());
                }
                snapshot.error = result.as_ref().err().cloned();
                control.publish(snapshot);
                return result;
            }
            control.publish(snapshot.clone());
            thread::sleep(RETRY);
        } else if !performance.cleanup_confirmed() {
            snapshot.cleanup_failures = snapshot.cleanup_failures.saturating_add(1);
            snapshot.error = Some("Очистка не подтверждена.".into());
            control.publish(snapshot.clone());
            thread::sleep(RETRY);
        }
    }
    // Every parent-owned key and both audio routes are already clean.
    // The producer may have returned a fault while Stop was being handled;
    // join it and observe that exact result before publishing the outcome.
    let finished = guarded(|| performance.finish_source(session));
    result = finish_source_result(result, finished, reason);
    snapshot.phase = Phase::Closed;
    result = control.reported_result(reason, result);
    control.parent_clean.store(true, Ordering::Release);
    snapshot.frame = performance.frame();
    snapshot.voice_held = false;
    snapshot.waiting = false;
    snapshot.chord = performance.manual_progress();
    snapshot.chord_keys = None;
    snapshot.audio = performance.audio_status().state;
    snapshot.audio_faults = performance.audio_faults();
    snapshot.signal_peak = 0;
    snapshot.midi_done = performance.midi_done();
    snapshot.timing = performance.timing_stats();
    snapshot.start_timing = performance.start_timing();
    snapshot.cleanup_confirmed = true;
    snapshot.error = result.as_ref().err().cloned();
    control.publish(snapshot);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn control(snapshot: Snapshot) -> Control {
        let gate = Arc::new(StartGate::new());
        gate.request();
        Control {
            gate,
            cancel: Arc::new(AtomicBool::new(false)),
            commands: CommandGate::new().unwrap(),
            input_cancel: Mutex::new(None),
            terminal: Mutex::new(TerminalDecision::default()),
            parent_clean: AtomicBool::new(snapshot.cleanup_confirmed),
            input_clean: AtomicBool::new(true),
            snapshot: Mutex::new(snapshot),
            scan: Arc::new(ScanProgress::default()),
        }
    }

    #[test]
    fn typed_cancellation_is_normal_only_without_a_reported_ui_fault() {
        let control = control(Snapshot {
            cleanup_confirmed: false,
            ..Snapshot::default()
        });
        let reason = Cell::new(EndReason::TransportFailure);
        control.stop();
        assert_eq!(
            control.operation_result::<()>(&reason, Err(OperationError::Cancelled)),
            Ok(None)
        );
        assert_eq!(reason.get(), EndReason::Cancelled);
        assert!(!control.read().cleanup_confirmed);
        control.fail("first UI failure");
        assert_eq!(
            control.operation_result::<()>(&reason, Err(OperationError::Cancelled)),
            Err("first UI failure".into())
        );
        assert_eq!(reason.get(), EndReason::UiUnavailable);
        assert!(!control.read().cleanup_confirmed);
    }

    #[test]
    fn returned_input_or_audio_fault_survives_late_stop_and_ui_failure() {
        for fault in [
            "physical read fault",
            "real focus fault",
            "missing Down ACK",
            "endpoint fault",
        ] {
            let control = control(Snapshot {
                cleanup_confirmed: false,
                ..Snapshot::default()
            });
            let reason = Cell::new(EndReason::TransportFailure);
            control.fail("later UI failure");
            assert_eq!(
                control.operation_result::<()>(&reason, Err(OperationError::Fault(fault.into()))),
                Err(fault.into())
            );
            assert_eq!(reason.get(), EndReason::TransportFailure);
            assert!(!control.read().cleanup_confirmed);
        }
    }

    #[test]
    fn successful_resource_transfer_is_retained_before_late_ui_failure_is_reported() {
        struct Owner<'a>(&'a Cell<bool>);
        impl Drop for Owner<'_> {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }
        let control = control(Snapshot::default());
        let reason = Cell::new(EndReason::BindFailure);
        let dropped = Cell::new(false);
        control.fail("UI failed after successful bind");
        let owner = control
            .operation_result(&reason, Ok(Owner(&dropped)))
            .unwrap()
            .unwrap();
        assert!(!dropped.get());
        assert_eq!(
            control.reported_result(&reason, Ok(())),
            Err("UI failed after successful bind".into())
        );
        drop(owner);
        assert!(dropped.get());
    }

    #[test]
    fn natural_audio_cleanup_token_does_not_replace_the_explicit_completion_gate() {
        let control = control(Snapshot::default());
        let session = control.gate.request();
        control.cancel.store(true, Ordering::Release);
        assert_eq!(
            control.check_generation(session),
            Err(OperationError::Cancelled)
        );
        assert_eq!(control.check_completion_generation(session), Ok(()));
        control.stop();
        assert_eq!(
            control.check_completion_generation(session),
            Err(OperationError::Cancelled)
        );
    }

    #[test]
    fn full_progress_never_substitutes_for_the_terminal_completion_reason() {
        for reason in [
            EndReason::Completed,
            EndReason::Cancelled,
            EndReason::StopKey,
            EndReason::TransportFailure,
            EndReason::WorkerUnresponsive,
        ] {
            let mut snapshot = Snapshot {
                phase: Phase::Closed,
                frame: 100,
                duration: 100,
                midi_done: true,
                cleanup_confirmed: true,
                ..Snapshot::default()
            };
            assert!(!snapshot.completed);
            snapshot.confirm_outcome(reason, &Ok(()), &Ok(()));
            assert_eq!(snapshot.completed, reason == EndReason::Completed);
        }
    }

    #[test]
    fn internal_cleanup_keeps_completion_authority_until_explicit_late_stop() {
        for stopped in [false, true] {
            let control = control(Snapshot::default());
            let session = control.gate.request();
            control.cancel_resources();
            assert!(control.cancelled());
            assert_eq!(control.check_completion_generation(session), Ok(()));
            assert!(control.check_generation(session).is_err());
            if stopped {
                control.stop();
            }
            let reason = Cell::new(EndReason::Completed);
            assert_eq!(control.final_result(session, &reason, Ok(())), Ok(()));
            assert_eq!(
                reason.get(),
                if stopped {
                    EndReason::Cancelled
                } else {
                    EndReason::Completed
                }
            );
        }
    }

    #[test]
    fn terminal_decision_observes_late_ui_failure_without_replacing_an_earlier_fault() {
        let control = control(Snapshot::default());
        let session = control.gate.request();
        control.cancel_resources();
        control.fail("fixture UI failed during FINAL");
        for initial in [
            EndReason::Completed,
            EndReason::Cancelled,
            EndReason::StopKey,
        ] {
            let reason = Cell::new(initial);
            assert_eq!(
                control.final_result(session, &reason, Ok(())),
                Err("fixture UI failed during FINAL".into())
            );
            assert_eq!(reason.get(), EndReason::UiUnavailable);
        }
        let reason = Cell::new(EndReason::TransportFailure);
        assert_eq!(
            control.final_result(session, &reason, Err("fixture first source fault".into())),
            Err("fixture first source fault".into())
        );
        assert_eq!(reason.get(), EndReason::TransportFailure);
    }

    #[test]
    fn terminal_decision_serializes_concurrent_stop_and_failure_acceptance() {
        for ui_fault in [false, true] {
            for first_fault in [false, true] {
                let control = Arc::new(control(Snapshot::default()));
                let session = control.gate.request();
                let ready = Arc::new(std::sync::Barrier::new(3));
                let requester = Arc::clone(&control);
                let requester_ready = Arc::clone(&ready);
                let request = thread::spawn(move || {
                    requester_ready.wait();
                    if ui_fault {
                        requester.fail("fixture concurrent UI fault")
                    } else {
                        requester.stop()
                    }
                });
                let owner = Arc::clone(&control);
                let owner_ready = Arc::clone(&ready);
                let decision = thread::spawn(move || {
                    let reason = Cell::new(if first_fault {
                        EndReason::TransportFailure
                    } else {
                        EndReason::Completed
                    });
                    let result = if first_fault {
                        Err("fixture first source fault".into())
                    } else {
                        Ok(())
                    };
                    owner_ready.wait();
                    let result = owner.final_result(session, &reason, result);
                    (reason.get(), result)
                });
                ready.wait();
                let accepted = request.join().unwrap();
                let (reason, result) = decision.join().unwrap();
                if first_fault {
                    assert_eq!(reason, EndReason::TransportFailure);
                    assert_eq!(result, Err("fixture first source fault".into()));
                } else if accepted && ui_fault {
                    assert_eq!(reason, EndReason::UiUnavailable);
                    assert_eq!(result, Err("fixture concurrent UI fault".into()));
                } else {
                    assert_eq!(result, Ok(()));
                    assert_eq!(
                        reason,
                        if accepted {
                            EndReason::Cancelled
                        } else {
                            EndReason::Completed
                        }
                    );
                }
                assert!(!control.stop());
                assert!(!control.fail("fixture request after decision"));
            }
        }
    }

    #[test]
    fn accepted_terminal_request_cancels_resources_outside_the_decision_lock() {
        for ui_fault in [false, true] {
            let control = Arc::new(control(Snapshot::default()));
            let session = control.gate.request();
            // Keep an accepted request inside its real resource-cancel
            // path while the resource-free terminal decision proceeds.
            let input = control.input_cancel.lock().unwrap();
            let requester = Arc::clone(&control);
            let request = thread::spawn(move || {
                if ui_fault {
                    requester.fail("fixture accepted UI fault")
                } else {
                    requester.stop()
                }
            });
            let started = Instant::now();
            while !control.cancelled() && started.elapsed() < Duration::from_secs(3) {
                thread::yield_now();
            }
            assert!(control.cancelled());
            assert!(!request.is_finished());
            assert!(control.terminal.try_lock().is_ok());
            let reason = Cell::new(EndReason::Completed);
            let result = control.final_result(session, &reason, Ok(()));
            if ui_fault {
                assert_eq!(reason.get(), EndReason::UiUnavailable);
                assert_eq!(result, Err("fixture accepted UI fault".into()));
            } else {
                assert_eq!(reason.get(), EndReason::Cancelled);
                assert_eq!(result, Ok(()));
            }
            // A post-decision request returns before touching this still
            // locked resource owner, including a late UI failure.
            assert!(!control.stop());
            assert!(!control.fail("fixture later UI fault"));
            drop(input);
            assert!(request.join().unwrap());
        }
    }

    #[test]
    fn decided_completion_rejects_ui_requests_while_receipt_work_is_pending() {
        use std::sync::mpsc;

        let control = Arc::new(control(Snapshot::default()));
        let session = control.gate.request();
        let owner = Arc::clone(&control);
        let (decided, decision) = mpsc::channel();
        let (release, pending) = mpsc::channel();
        let worker = thread::spawn(move || {
            let reason = Cell::new(EndReason::Completed);
            let result = owner.final_result(session, &reason, Ok(()));
            decided.send(()).unwrap();
            // The production caller writes the receipt after this method.
            // Keep that interval open without changing its real decision.
            pending.recv_timeout(Duration::from_secs(3)).unwrap();
            (reason.get(), result)
        });
        decision.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(!worker.is_finished());
        assert!(control.terminal.try_lock().is_ok());
        assert!(!control.stop());
        assert!(!control.fail("fixture obsolete UI fault"));
        assert!(control.gate.is_current(session));
        assert!(control.terminal.lock().unwrap().failure.is_none());
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), (EndReason::Completed, Ok(())));
    }

    #[test]
    fn completion_requires_closed_clean_fault_free_finalization() {
        let candidate = Snapshot {
            phase: Phase::Closed,
            cleanup_confirmed: true,
            ..Snapshot::default()
        };
        for mut snapshot in [
            Snapshot {
                phase: Phase::Running(Stage::Stopping),
                ..candidate.clone()
            },
            Snapshot {
                cleanup_confirmed: false,
                ..candidate.clone()
            },
            Snapshot {
                error: Some("fixture first fault".into()),
                ..candidate.clone()
            },
        ] {
            snapshot.confirm_outcome(EndReason::Completed, &Ok(()), &Ok(()));
            assert!(!snapshot.completed);
        }
        let mut snapshot = candidate.clone();
        snapshot.confirm_outcome(
            EndReason::Completed,
            &Err("fixture joined source fault".into()),
            &Ok(()),
        );
        assert!(!snapshot.completed && snapshot.cleanup_confirmed);
        let mut snapshot = candidate;
        snapshot.confirm_outcome(EndReason::Completed, &Ok(()), &Ok(()));
        assert!(snapshot.completed);
        snapshot.confirm_finalization(&Err("fixture missing FINAL".into()));
        assert!(!snapshot.completed && !snapshot.cleanup_confirmed);
    }

    #[test]
    fn completion_publication_requires_both_owners_and_bypasses_progress_throttling() {
        let previous = Snapshot {
            phase: Phase::Closed,
            cleanup_confirmed: true,
            ..Snapshot::default()
        };
        let candidate = Snapshot {
            completed: true,
            ..previous.clone()
        };
        assert!(candidate.publish_due(&previous, Duration::ZERO));
        for parent_clean in [false, true] {
            for input_clean in [false, true] {
                let control = control(previous.clone());
                control.parent_clean.store(parent_clean, Ordering::Release);
                control.input_clean.store(input_clean, Ordering::Release);
                control.publish(candidate.clone());
                assert_eq!(control.read().completed, parent_clean && input_clean);
            }
        }
    }

    #[test]
    fn reset_fault_during_cancelled_armed_cleanup_stays_fault_after_successful_retry() {
        let control = control(Snapshot {
            cleanup_confirmed: false,
            ..Snapshot::default()
        });
        let attempts = Cell::new(0);
        let result = close_armed(
            &control,
            control.read(),
            Ok(()),
            || {
                attempts.set(attempts.get() + 1);
                if attempts.get() == 1 {
                    Err("first Reset failure".into())
                } else {
                    Ok(())
                }
            },
            || {},
        );
        assert_eq!(result, Err("first Reset failure".into()));
        assert_eq!(attempts.get(), 2);
        assert!(control.read().cleanup_confirmed);
        assert_eq!(control.read().error.as_deref(), Some("first Reset failure"));
    }

    #[test]
    fn seek_phase_is_published_urgently_and_invalidates_resume_without_playing() {
        let previous = Snapshot {
            phase: Phase::Running(Stage::Paused),
            voice_held: true,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        let control = control(previous.clone());
        control.publish(previous.clone());
        let paused = control.commands.state();
        let pending = Snapshot {
            seeking: true,
            ..previous.clone()
        };
        assert!(pending.publish_due(&previous, Duration::ZERO));
        control.publish(pending.clone());
        assert_eq!(control.commands.state().phase, ControlPhase::Seeking);
        assert!(
            control
                .commands
                .request(paused.ticket, UiCommand::Resume)
                .is_err()
        );
        assert!(previous.publish_due(&pending, Duration::ZERO));
        control.publish(previous);
        assert_eq!(control.commands.state().phase, ControlPhase::Paused);
        assert!(
            control
                .commands
                .request(paused.ticket, UiCommand::Resume)
                .is_err()
        );
        assert!(control.read().voice_held);
    }

    #[test]
    fn closed_snapshot_requires_both_owners_and_clears_only_confirmed_indicators() {
        for audio_clean in [false, true] {
            for input_clean in [false, true] {
                let control = control(Snapshot::default());
                control.parent_clean.store(audio_clean, Ordering::Release);
                control.input_clean.store(input_clean, Ordering::Release);
                control.publish(Snapshot {
                    phase: Phase::Closed,
                    voice_held: true,
                    signal_peak: 321,
                    cleanup_confirmed: true,
                    ..Snapshot::default()
                });
                let final_state = control.read();
                assert_eq!(final_state.cleanup_confirmed, audio_clean && input_clean);
                assert_eq!(final_state.voice_held, !input_clean);
                assert_eq!(final_state.signal_peak, if audio_clean { 0 } else { 321 });
                assert_eq!(control.commands.state().phase, ControlPhase::Unavailable);
            }
        }
    }

    #[test]
    fn parent_cleanup_is_not_reported_until_independent_input_is_confirmed() {
        let control = control(Snapshot::default());
        control.input_clean.store(false, Ordering::Release);
        control.publish(Snapshot {
            phase: Phase::Running(Stage::Completed),
            audio: State::Stopped,
            cleanup_confirmed: true,
            ..Snapshot::default()
        });
        assert!(!control.read().cleanup_confirmed);
        control.complete_if_open(&Ok(()));
        let mut closed = control.read();
        assert_eq!(closed.audio, State::Stopped);
        assert!(!closed.cleanup_confirmed);
        control.input_clean.store(true, Ordering::Release);
        closed.cleanup_confirmed = true;
        control.publish(closed);
        assert!(control.read().cleanup_confirmed);
    }

    #[test]
    fn armed_health_has_bounded_cadence_without_throttling_keyboard_polling() {
        let start = Instant::now();
        let mut last = None;
        let mut checked = 0;
        for ms in (0..1000).step_by(POLL.as_millis() as usize) {
            let now = start + Duration::from_millis(ms);
            if armed_health_due(last, now) {
                last = Some(now);
                checked += 1;
            }
        }
        assert_eq!(checked, 20);
        assert!(!armed_health_due(
            Some(start),
            start + Duration::from_millis(49)
        ));
        assert!(armed_health_due(
            Some(start),
            start + Duration::from_millis(50)
        ));
    }

    #[test]
    fn stop_wakes_a_waiting_worker_without_waiting_for_timeout() {
        use std::sync::mpsc;

        let control = Arc::new(control(Snapshot::default()));
        let owner = Arc::clone(&control);
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            ready_tx.send(()).unwrap();
            let start = Instant::now();
            while !owner.cancelled() && start.elapsed() < Duration::from_secs(10) {
                thread::park_timeout(Duration::from_secs(10));
            }
            // This synthetic owner has no native resources. Publish its
            // actual terminal state before reporting the wake observation.
            owner.complete_if_open(&Ok(()));
            done_tx.send(owner.cancelled()).unwrap();
            Ok(())
        });
        let job = Job {
            control,
            thread: Some(worker),
        };
        ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        job.stop();
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(3)), Ok(true));
        job.finish().unwrap();
    }

    #[test]
    fn live_preparation_progress_disappears_on_stop_or_new_phase() {
        let job = Job {
            control: Arc::new(control(Snapshot::default())),
            thread: None,
        };
        let preparing = job.snapshot();
        assert!(job.preparation_progress(&preparing).is_none());
        job.control.scan.publish_hash(42);
        assert!(job.preparation_progress(&preparing).is_some());
        let awaiting = Snapshot {
            phase: Phase::AwaitingStart,
            ..preparing.clone()
        };
        assert!(job.preparation_progress(&awaiting).is_none());
        job.control.scan.clear();
        assert!(job.preparation_progress(&preparing).is_none());
        job.control.scan.publish_hash(99);
        job.stop();
        assert!(job.preparation_progress(&preparing).is_none());
    }

    #[test]
    fn armed_reset_failure_retains_owner_until_success_and_keeps_original_error() {
        let snapshot = Snapshot {
            phase: Phase::AwaitingStart,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        let control = control(snapshot.clone());
        let attempts = Cell::new(0);
        let result = close_armed(
            &control,
            snapshot,
            Err("fixture wait failed".into()),
            || {
                let count = attempts.get() + 1;
                attempts.set(count);
                if count == 1 {
                    Err("fixture reset failed".into())
                } else {
                    Ok(())
                }
            },
            || {
                let state = control.read();
                assert_eq!(state.phase, Phase::Running(Stage::CleanupFailed));
                assert!(!state.cleanup_confirmed);
                assert_eq!(state.audio, State::Failed);
                assert_eq!(state.error.as_deref(), Some("fixture reset failed"));
                assert!(control.cancelled());
            },
        );
        assert_eq!(result.unwrap_err(), "fixture wait failed");
        assert_eq!(attempts.get(), 2);
        let state = control.read();
        assert_eq!(state.phase, Phase::Closed);
        assert!(state.cleanup_confirmed);
        assert_eq!(state.audio, State::Stopped);
        assert_eq!(state.error.as_deref(), Some("fixture wait failed"));
    }

    #[test]
    fn caught_unwind_keeps_armed_cleanup_available_for_retry() {
        let snapshot = Snapshot {
            phase: Phase::AwaitingStart,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        let control = control(snapshot.clone());
        let result = guarded::<()>(|| panic!("fixture private payload"));
        let attempts = Cell::new(0);
        let returned = close_armed(
            &control,
            snapshot,
            result,
            || {
                attempts.set(attempts.get() + 1);
                assert_ne!(attempts.get(), 1, "fixture reset panic");
                Ok(())
            },
            || {
                assert!(!control.read().cleanup_confirmed);
                assert_eq!(control.read().phase, Phase::Running(Stage::CleanupFailed));
            },
        );
        assert_eq!(returned.unwrap_err(), "Авария рабочего потока P09.");
        assert_eq!(attempts.get(), 2);
        assert!(control.read().cleanup_confirmed);
        assert_eq!(control.read().phase, Phase::Closed);
    }

    #[test]
    fn accepted_chord_keys_are_urgent_even_without_a_step_change() {
        use super::super::{audio::Timeline, manual_sync::ManualPlan};

        let project =
            pianino_midi::Project::open(include_bytes!("../../../../fixtures/t10-chords.mid"))
                .unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 44_100, 0).unwrap();
        let mut plan = ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap();
        let previous = Snapshot {
            phase: Phase::Running(Stage::Playing),
            waiting: true,
            chord: Some(plan.progress()),
            chord_keys: plan.chord_keys(),
            ..Snapshot::default()
        };
        assert!(!plan.observe(true, 60, true, false));
        let current = Snapshot {
            chord_keys: plan.chord_keys(),
            ..previous.clone()
        };
        assert_eq!(current.chord, previous.chord);
        assert!(current.publish_due(&previous, Duration::ZERO));
    }

    #[test]
    fn progress_cadence_never_delays_critical_state_changes() {
        let previous = Snapshot {
            phase: Phase::Running(Stage::Playing),
            voice_held: true,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        let mut current = previous.clone();
        assert!(!current.publish_due(&previous, PROGRESS_INTERVAL));
        current.frame = 220;
        assert!(!current.publish_due(&previous, Duration::ZERO));
        assert!(current.publish_due(&previous, PROGRESS_INTERVAL));
        current.voice_held = false;
        assert!(current.publish_due(&previous, Duration::ZERO));
        current = previous.clone();
        current.phase = Phase::Running(Stage::Paused);
        assert!(current.publish_due(&previous, Duration::ZERO));
        current = previous.clone();
        current.error = Some("fixture failure".into());
        assert!(current.publish_due(&previous, Duration::ZERO));
    }

    #[test]
    fn vocal_join_requires_actual_terminal_owner_even_after_optimistic_snapshot() {
        let closed = Snapshot {
            phase: Phase::Closed,
            cleanup_confirmed: true,
            completed: true,
            ..Snapshot::default()
        };
        for phase in [Phase::Preparing, Phase::AwaitingStart, Phase::Closed] {
            let state = Snapshot {
                phase,
                ..closed.clone()
            };
            let child = thread::spawn(|| -> Result<(), String> {
                panic!("fixture worker outside guarded transport")
            });
            let (final_state, result) = final_join(state, child.join());
            assert!(result.is_err());
            assert_eq!(final_state.phase, Phase::Closed);
            assert!(!final_state.cleanup_confirmed);
            assert!(!final_state.completed);
            assert_eq!(final_state.audio, State::Failed);
            assert_eq!(final_state.signal_peak, 0);
        }
        let (state, result) = final_join(Snapshot::default(), Ok(Ok(())));
        assert!(result.is_err());
        assert!(!state.cleanup_confirmed);
        assert!(!state.completed);
        let (state, result) = final_join(closed.clone(), Ok(Err("fixture route failed".into())));
        assert!(state.cleanup_confirmed);
        assert!(result.is_err());
        assert!(!state.completed);
        assert_eq!(state.error.as_deref(), Some("fixture route failed"));
        let (state, result) = final_join(closed, Ok(Ok(())));
        assert!(state.completed && state.cleanup_confirmed && result.is_ok());
    }

    #[test]
    fn lost_ready_never_reports_clean_vocal_startup() {
        for cleanup_confirmed in [true, false] {
            let control = control(Snapshot::default());
            let result = control.startup_failed(StartFailure {
                message: "fixture startup failure".into(),
                cleanup_confirmed,
            });
            assert!(result.is_err());
            let state = control.read();
            assert_eq!(state.phase, Phase::Closed);
            assert_eq!(state.cleanup_confirmed, cleanup_confirmed);
            assert_eq!(state.audio, State::Stopped);
            assert_eq!(state.error.as_deref(), Some("fixture startup failure"));
            assert!(control.cancelled());
            assert!(!control.stop());
            assert!(!control.fail("fixture UI failure after startup outcome"));
        }
    }

    #[test]
    fn lease_finalization_failure_is_not_a_clean_ui_completion() {
        let mut state = Snapshot {
            phase: Phase::Closed,
            cleanup_confirmed: true,
            ..Snapshot::default()
        };
        state.confirm_finalization(&Ok(()));
        assert!(state.cleanup_confirmed);
        state.confirm_finalization(&Err("missing final acknowledgement".into()));
        assert!(!state.cleanup_confirmed);
        assert_eq!(
            state.error.as_deref(),
            Some("missing final acknowledgement")
        );
        state.confirm_finalization(&Err("later failure".into()));
        assert_eq!(
            state.error.as_deref(),
            Some("missing final acknowledgement")
        );
        state.confirm_finalization(&Ok(()));
        assert!(!state.cleanup_confirmed);
    }

    #[test]
    fn stop_or_completed_cannot_hide_watchdog_after_confirmed_final_cleanup() {
        for initial in [
            EndReason::Cancelled,
            EndReason::StopKey,
            EndReason::Completed,
        ] {
            let reason = Cell::new(initial);
            let result = final_supervision(
                Ok(()),
                &reason,
                Some(SupervisionFailure::WorkerUnresponsive),
            );
            let mut snapshot = Snapshot {
                phase: Phase::Closed,
                cleanup_confirmed: true,
                error: result.as_ref().err().cloned(),
                ..Snapshot::default()
            };
            snapshot.confirm_finalization(&Ok(()));
            assert_eq!(result, Err(WORKER_UNRESPONSIVE.into()));
            assert_eq!(reason.get(), EndReason::WorkerUnresponsive);
            assert_eq!(snapshot.error.as_deref(), Some(WORKER_UNRESPONSIVE));
            assert!(snapshot.cleanup_confirmed);
        }
    }

    #[test]
    fn late_watchdog_preserves_the_first_real_fault_and_its_reason() {
        for initial in [
            EndReason::TransportFailure,
            EndReason::BindFailure,
            EndReason::SeekFailure,
            EndReason::TargetLost,
            EndReason::VoiceLost,
            EndReason::WorkerPanic,
            EndReason::UiUnavailable,
        ] {
            let reason = Cell::new(initial);
            let result = final_supervision(
                Err("fixture first fault".into()),
                &reason,
                Some(SupervisionFailure::WorkerUnresponsive),
            );
            assert_eq!(result, Err("fixture first fault".into()));
            assert_eq!(reason.get(), initial);
        }
    }

    #[test]
    fn watchdog_fault_and_unconfirmed_final_remain_separate_terminal_evidence() {
        let reason = Cell::new(EndReason::Cancelled);
        let result = final_supervision(
            Ok(()),
            &reason,
            Some(SupervisionFailure::WorkerUnresponsive),
        );
        let marker = Err("fixture missing FINAL".into());
        let mut snapshot = Snapshot {
            phase: Phase::Closed,
            cleanup_confirmed: true,
            error: result.as_ref().err().cloned(),
            ..Snapshot::default()
        };
        snapshot.confirm_finalization(&marker);
        assert!(!snapshot.cleanup_confirmed);
        assert_eq!(snapshot.error.as_deref(), Some(WORKER_UNRESPONSIVE));
        assert_eq!(result.and(marker), Err(WORKER_UNRESPONSIVE.into()));
        let reason = Cell::new(EndReason::Cancelled);
        assert_eq!(final_supervision(Ok(()), &reason, None), Ok(()));
        assert_eq!(reason.get(), EndReason::Cancelled);
    }

    #[test]
    fn late_decoder_result_keeps_cleanup_and_replaces_only_normal_outcomes() {
        for initial in [
            EndReason::Cancelled,
            EndReason::StopKey,
            EndReason::Completed,
        ] {
            let reason = Cell::new(initial);
            assert_eq!(finish_source_result(Ok(()), Ok(()), &reason), Ok(()));
            assert_eq!(reason.get(), initial);
            let result =
                finish_source_result(Ok(()), Err("fixture late read fault".into()), &reason);
            let mut snapshot = Snapshot {
                phase: Phase::Closed,
                cleanup_confirmed: true,
                error: result.as_ref().err().cloned(),
                ..Snapshot::default()
            };
            snapshot.confirm_finalization(&Ok(()));
            assert_eq!(result, Err("fixture late read fault".into()));
            assert_eq!(reason.get(), EndReason::TransportFailure);
            assert!(snapshot.cleanup_confirmed);
            assert_eq!(snapshot.error.as_deref(), Some("fixture late read fault"));
        }
        let reason = Cell::new(EndReason::TargetLost);
        assert_eq!(
            finish_source_result(
                Err("fixture first target fault".into()),
                Err("fixture later decoder fault".into()),
                &reason,
            ),
            Err("fixture first target fault".into())
        );
        assert_eq!(reason.get(), EndReason::TargetLost);
    }

    #[test]
    fn early_completion_reports_error_and_never_invents_cleanup() {
        for cleanup_confirmed in [true, false] {
            let control = control(Snapshot {
                cleanup_confirmed,
                ..Snapshot::default()
            });
            control.complete_if_open(&Err("fixture prepare or bind failed".into()));
            let state = control.read();
            assert_eq!(state.phase, Phase::Closed);
            assert_eq!(state.cleanup_confirmed, cleanup_confirmed);
            assert_eq!(
                state.audio,
                if cleanup_confirmed {
                    State::Stopped
                } else {
                    State::Failed
                }
            );
            assert_eq!(
                state.error.as_deref(),
                Some("fixture prepare or bind failed")
            );
            assert!(control.cancelled());
        }
    }
}
