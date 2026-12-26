//! Native notes-only worker. The user must select the exact target, sit
//! manually, then supply a fresh Start while that target is foreground.
//! Independent helper cleanup is required even if the local ledger is empty.
use super::{
    commands::{CommandGate, CommandState, CommandTicket, ControlPhase, UiCommand},
    input::{
        InputBackend, Ledger,
        supervisor::{
            BrokerInput, COORDINATOR_CLEANUP_TIMEOUT, CancelHandle, SupervisionFailure, Supervisor,
        },
        windows::Selection,
    },
    live_input::Command,
    midi_only::{MidiCommands, MidiControls, State, Transport},
    operation::OperationError,
    scheduler::{Driver, KeyPlan, TimingStats},
    voice_key::PhysicalKey,
};
use pianino_assist::majestic::{Layout, Review};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(5);
const WAIT: Duration = Duration::from_secs(120);
const CLEANUP_RETRY: Duration = Duration::from_millis(250);
const WORKER_UNRESPONSIVE: &str =
    "Независимый владелец остановил MIDI: рабочий поток не подтвердил работу вовремя.";

pub struct Request {
    pub diagnostic_root: PathBuf,
    pub review: Arc<Review>,
    pub layout: Layout,
    pub target: Selection,
    pub commands: MidiCommands,
    pub max_late_ms: u16,
    pub authorized: bool,
}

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
    pub helper_keys_clean: bool,
    pub helper_final_ack: bool,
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
    cancelled: Arc<AtomicBool>,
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

    fn operation_result(&self, result: Result<(), OperationError>) -> Result<(), String> {
        match result {
            Ok(()) | Err(OperationError::Cancelled) => self.reported_result(Ok(())),
            Err(OperationError::Fault(error)) => Err(error),
        }
    }

    fn finish_operation(
        &self,
        snapshot: &mut Snapshot,
        result: Result<(), OperationError>,
    ) -> Result<(), String> {
        let result = result.and_then(|()| OperationError::check_stop(&self.cancelled));
        if result == Err(OperationError::Cancelled) {
            snapshot.completed = false;
        }
        self.operation_result(result)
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
        let mut published = next.clone();
        // Reaching the final frame is only a local candidate. Publish success
        // after the actual cleanup/FINAL barrier closes the coordinator.
        published.completed &= published.phase == Phase::Closed;
        *self.snapshot.lock().unwrap_or_else(|err| err.into_inner()) = published;
    }

    fn close(&self, mut snapshot: Snapshot, result: &Result<(), String>, clean: bool) {
        snapshot.phase = Phase::Closed;
        snapshot.cleanup_confirmed = clean;
        snapshot.completed &= clean && result.is_ok();
        snapshot.error = result.as_ref().err().cloned();
        self.publish(&snapshot);
    }
}

pub struct Job {
    owner: Arc<Control>,
    worker: Option<JoinHandle<Result<(), String>>>,
}

/// Session-scoped command endpoint for the shared nonactivating popup.
/// It cannot emit input or authorize a new game target.
#[derive(Clone)]
pub struct UiHandle {
    control: Arc<Control>,
    worker: thread::Thread,
}

impl UiHandle {
    /// A read-only terminal observation remains available after Job is dropped.
    pub fn snapshot(&self) -> Snapshot {
        self.control.read()
    }

    pub fn state(&self) -> CommandState {
        self.control.commands.state()
    }

    pub fn request(&self, ticket: CommandTicket, command: UiCommand) -> Result<(), &'static str> {
        if self.control.stopped() {
            return Err("MIDI уже останавливается.");
        }
        self.control.commands.request(ticket, command)?;
        self.worker.unpark();
        Ok(())
    }

    pub fn stopping(&self) -> bool {
        self.control.stopped()
    }

    pub fn stop(&self) {
        self.control.stop();
        self.worker.unpark();
    }

    pub fn fail(&self, reason: &'static str) {
        self.control.fail(reason);
        self.worker.unpark();
    }
}

impl Job {
    pub fn start(request: Request) -> Result<Self, String> {
        if !request.authorized || !request.diagnostic_root.is_absolute() {
            return Err("Подтвердите разрешённый режим и выбранную цель MIDI.".into());
        }
        request.commands.validate(&request.layout)?;
        static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
        let session = NEXT_SESSION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
            .map_err(|_| "Исчерпан счётчик сеансов MIDI.")?;
        let owner = Arc::new(Control {
            cancelled: Arc::new(AtomicBool::new(false)),
            commands: CommandGate::new().map_err(str::to_owned)?,
            failure: Mutex::new(None),
            cancel: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::default()),
        });
        let control = Arc::clone(&owner);
        let worker = thread::Builder::new()
            .name("midi-only-performance".into())
            .spawn(move || run_owned(request, session, &control))
            .map_err(|_| "Не удалось создать MIDI-поток.")?;
        Ok(Self {
            owner,
            worker: Some(worker),
        })
    }

    pub fn ui_handle(&self) -> UiHandle {
        UiHandle {
            control: Arc::clone(&self.owner),
            worker: self.worker.as_ref().expect("MIDI worker").thread().clone(),
        }
    }

    pub fn fail(&self, reason: &'static str) {
        self.ui_handle().fail(reason);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.owner.read()
    }

    pub fn stop(&self) {
        self.owner.stop();
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    pub fn stopping(&self) -> bool {
        self.owner.stopped()
    }

    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }

    pub fn finish(self) -> Result<(), String> {
        self.finish_with_snapshot().1
    }

    pub fn finish_with_snapshot(mut self) -> (Snapshot, Result<(), String>) {
        if !self.finished() {
            self.stop();
            let mut snapshot = self.owner.read();
            snapshot.cleanup_confirmed = false;
            snapshot.completed = false;
            let error = "MIDI-сеанс ещё выполняется или освобождает клавиши.".to_owned();
            snapshot.error = Some(error.clone());
            return (snapshot, Err(error));
        }
        let joined = self.worker.take().expect("finished MIDI worker").join();
        let (snapshot, result) = final_join(self.owner.read(), joined);
        self.owner.stop();
        self.owner.publish(&snapshot);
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

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
        // Only this public owner contains the JoinHandle; the worker keeps
        // Control, never Job, so it cannot join itself. Coordinator/helper
        // protocol waits are bounded. An expired cleanup remains unconfirmed
        // and leaves the independent helper's ledger and lease intact.
        if let Some(worker) = self.worker.take() {
            let joined = worker.join();
            let (snapshot, _) = final_join(self.owner.read(), joined);
            self.owner.publish(&snapshot);
        }
    }
}

fn cleanup_wait(
    keys_clean: bool,
    unavailable: bool,
    elapsed: Duration,
) -> Result<Option<Duration>, &'static str> {
    if keys_clean {
        return Ok(None);
    }
    if unavailable {
        return Err(
            "Помощник MIDI не подтвердил освобождение клавиш. Проверьте клавиши перед повторным запуском.",
        );
    }
    let remaining = COORDINATOR_CLEANUP_TIMEOUT.saturating_sub(elapsed);
    if remaining.is_zero() {
        return Err(
            "Истекло время подтверждения очистки MIDI. Независимый помощник продолжает освобождать клавиши; повторный ввод запрещён.",
        );
    }
    let retry = if elapsed >= Duration::from_secs(2) {
        CLEANUP_RETRY
    } else {
        POLL
    };
    Ok(Some(retry.min(remaining)))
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

fn run_owned(request: Request, session: u64, control: &Control) -> Result<(), String> {
    let plan = catch_unwind(AssertUnwindSafe(|| {
        let plan =
            KeyPlan::prepare_midi_only_typed(&request.review, &request.layout, &control.cancelled)?;
        let driver = plan.driver(request.max_late_ms)?;
        OperationError::check_stop(&control.cancelled)?;
        Ok::<_, OperationError>(driver)
    }))
    .unwrap_or_else(|_| Err("Авария при подготовке музыкального плана.".into()));
    let driver = match plan {
        Ok(driver) => driver,
        Err(error) => {
            // The originating builder check distinguishes Stop from a
            // validation failure; a later token cannot rewrite that result.
            let result = control.operation_result(Err(error));
            control.close(control.read(), &result, true);
            return result;
        }
    };
    let mut supervisor = match Supervisor::start_music_only(
        &request.diagnostic_root,
        &request.target,
        &request.layout,
        session,
        request.authorized,
    ) {
        Ok(supervisor) => supervisor,
        Err(error) => {
            // Before Hello, no owner was authorized. After Hello, a
            // failed handshake cannot prove a clean recovery lease.
            let result = Err(error.message);
            control.close(control.read(), &result, error.cleanup_confirmed);
            return result;
        }
    };
    control.install(supervisor.cancellation());
    let mut snapshot = Snapshot {
        phase: Phase::AwaitingStart,
        duration: driver.duration(),
        ..Snapshot::default()
    };
    control.publish(&snapshot);
    let result = catch_unwind(AssertUnwindSafe(|| {
        run(
            request,
            session,
            control,
            &mut snapshot,
            supervisor
                .backend()
                .with_stop_token(Arc::clone(&control.cancelled)),
            driver,
        )
    }))
    .unwrap_or_else(|_| Err("Авария рабочего MIDI-потока.".into()));

    // Capture an already reported UI failure before cleanup can fail.
    // Neither later cleanup nor a watchdog report replaces a run fault.
    let mut result = control.finish_operation(&mut snapshot, result);
    // All paths cancel the independent owner. It alone can prove an Up
    // after a lost Down ACK; never use the parent ledger as that proof.
    control.stop();
    supervisor.cancel();
    snapshot.phase = Phase::Cleaning;
    snapshot.cleanup_confirmed = false;
    let since = Instant::now();
    let keys_ready = loop {
        let elapsed = since.elapsed();
        let delay = match cleanup_wait(
            supervisor.keys_clean(),
            supervisor.cleanup_unavailable(),
            elapsed,
        ) {
            Ok(None) => break true,
            Ok(Some(delay)) => delay,
            Err(error) => {
                result = control.reported_result(result).and(Err(error.into()));
                break false;
            }
        };
        snapshot.error = result.as_ref().err().cloned().or_else(|| {
            (elapsed >= Duration::from_secs(2))
                .then(|| "Ожидается подтверждение освобождения клавиш помощником MIDI.".into())
        });
        control.publish(&snapshot);
        thread::sleep(delay);
    };
    let marker = if keys_ready {
        // This route never opens any audio device.
        supervisor.finish(true)
    } else {
        Err("Очистка независимого владельца MIDI не подтверждена.".into())
    };
    let clean = marker.is_ok();
    snapshot.helper_keys_clean = supervisor.keys_clean();
    snapshot.helper_final_ack = marker.is_ok();
    // FINISH waits for the actual FINAL and helper exit. Read the sticky
    // watchdog outcome afterwards, including a failed FINISH attempt:
    // STALLED may have arrived while waiting. Cleanup remains a separate
    // fact and cannot turn a stopped or completed failed run into success.
    result = control.reported_result(result);
    result = final_supervision(result, supervisor.supervision_failure()).and(marker);
    control.close(snapshot, &result, clean);
    result
}

fn nanos(origin: Instant) -> u64 {
    origin.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64
}

fn millis(origin: Instant) -> u64 {
    nanos(origin) / 1_000_000
}

fn run(
    request: Request,
    session: u64,
    control: &Control,
    snapshot: &mut Snapshot,
    target: BrokerInput,
    driver: Driver,
) -> Result<(), OperationError> {
    let origin = Instant::now();
    let mut controls = MidiControls::default();
    loop {
        if !target.target_exists() {
            return Err("Выбранное окно или помощник MIDI недоступны.".into());
        }
        target.check_owner()?;
        if origin.elapsed() >= WAIT {
            return Err("Время ожидания запуска истекло. Подготовьте MIDI заново.".into());
        }
        target.pulse(Instant::now())?;
        let key = controls.sample_cancellable(&target, request.commands)?;
        if key == Some(Command::Stop) {
            control.stop();
            return Err(OperationError::Cancelled);
        }
        let requested = control.commands.take(ControlPhase::AwaitingStart);
        if (key == Some(Command::Start) || requested == Some(UiCommand::Start))
            && target.check_physical_cancellable()?
        {
            control.commands.publish_phase(ControlPhase::Unavailable);
            break;
        }
        thread::park_timeout(POLL);
    }
    let active: Vec<PhysicalKey> = request.commands.active().collect();
    let ledger =
        Ledger::new_music_only_cancellable(target.clone(), session, &request.layout, &active)?;
    let mut transport = Transport::new(ledger, driver)?;
    // A fresh configured Start or the session-scoped popup Start is the
    // explicit confirmation of manual seating. No E/PTT is sent.
    transport.start_cancellable(nanos(origin), request.authorized)?;
    snapshot.phase = Phase::Playing;
    control.publish(snapshot);
    let mut last_progress = Instant::now();
    let playback = (|| {
        loop {
            target.check_target()?;
            target.pulse(Instant::now())?;
            let mut changed = false;
            let key = controls.sample_cancellable(&target, request.commands)?;
            target.check_target()?;
            if key == Some(Command::Stop) {
                control.stop();
                return Err(OperationError::Cancelled);
            }
            let requested = control.commands.take(snapshot.phase.controls());
            // A physical pause edge wins over a simultaneous mouse
            // command; never execute two transport transitions per poll.
            let command = if key == Some(Command::Pause) {
                match transport.state() {
                    State::Playing => Some(UiCommand::Pause),
                    State::Paused => Some(UiCommand::Resume),
                    _ => None,
                }
            } else {
                requested
            };
            match command {
                Some(UiCommand::Pause) if transport.state() == State::Playing => {
                    transport.pause_cancellable(nanos(origin), || millis(origin))?;
                    snapshot.phase = Phase::Paused;
                    changed = true;
                }
                Some(UiCommand::Resume) if transport.state() == State::Paused => {
                    transport.resume_cancellable(nanos(origin))?;
                    snapshot.phase = Phase::Playing;
                    changed = true;
                }
                Some(UiCommand::SeekBackward | UiCommand::SeekForward)
                    if transport.state() == State::Paused =>
                {
                    // Revoke the old paused ticket before moving the
                    // cursor, even when repositioning is instantaneous.
                    snapshot.phase = Phase::Seeking;
                    control.publish(snapshot);
                    let step = 5 * u64::from(pianino_preview::RATE);
                    let frame = if command == Some(UiCommand::SeekBackward) {
                        transport.frame().saturating_sub(step)
                    } else {
                        transport
                            .frame()
                            .saturating_add(step)
                            .min(transport.duration())
                    };
                    transport.seek_cancellable(nanos(origin), frame)?;
                    snapshot.frame = transport.frame();
                    snapshot.phase = Phase::Paused;
                    changed = true;
                }
                _ => {}
            }
            transport.tick_cancellable(|| nanos(origin))?;
            snapshot.frame = transport.frame();
            snapshot.timing = Some(transport.stats());
            if transport.state() == State::Closed {
                snapshot.completed = true;
                return Ok(());
            }
            if changed || last_progress.elapsed() >= Duration::from_millis(30) {
                control.publish(snapshot);
                last_progress = Instant::now();
            }
            thread::park_timeout(POLL);
        }
    })();
    let cleanup = transport.stop_cancellable();
    snapshot.frame = transport.frame();
    snapshot.timing = Some(transport.stats());
    finish_transport(playback, cleanup)
}

fn finish_transport(
    playback: Result<(), OperationError>,
    cleanup: Result<(), OperationError>,
) -> Result<(), OperationError> {
    match (playback, cleanup) {
        (Err(error @ OperationError::Fault(_)), _) => Err(error),
        (_, Err(error @ OperationError::Fault(_))) => Err(error),
        (Err(OperationError::Cancelled), _) | (_, Err(OperationError::Cancelled)) => {
            Err(OperationError::Cancelled)
        }
        (Ok(()), Ok(())) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal_control() -> Control {
        Control {
            cancelled: Arc::new(AtomicBool::new(false)),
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
    fn midi_drop_waits_for_actual_worker_and_publishes_its_terminal_state() {
        use std::sync::mpsc;
        let owner = Arc::new(terminal_control());
        let worker_owner = Arc::clone(&owner);
        let (stopping, stopped) = mpsc::sync_channel(1);
        let (release, released) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            while !worker_owner.stopped() {
                thread::park_timeout(Duration::from_millis(1));
            }
            stopping.send(()).unwrap();
            released.recv_timeout(Duration::from_secs(2)).unwrap();
            worker_owner.close(terminal_state(false), &Ok(()), true);
            Ok(())
        });
        let job = Job {
            owner: Arc::clone(&owner),
            worker: Some(worker),
        };
        let (returning, returned) = mpsc::sync_channel(1);
        let dropper = thread::spawn(move || {
            drop(job);
            returning.send(()).unwrap();
        });
        stopped.recv_timeout(Duration::from_secs(2)).unwrap();
        let returned_before_worker = returned.recv_timeout(Duration::from_millis(50)).is_ok();
        // Release the fixture even when the old detached Drop regresses.
        release.send(()).unwrap();
        dropper.join().unwrap();
        assert!(
            !returned_before_worker,
            "Drop returned before its coordinator"
        );
        assert_eq!(owner.read().phase, Phase::Closed);
        assert!(owner.read().cleanup_confirmed);
        assert!(!owner.read().completed);
    }

    #[test]
    fn midi_final_frame_candidate_is_not_published_before_confirmed_close() {
        let control = terminal_control();
        let candidate = terminal_state(true);
        control.publish(&candidate);
        assert!(
            candidate.completed,
            "publication must preserve the local candidate"
        );
        assert_eq!(control.read().phase, Phase::Cleaning);
        assert!(!control.read().completed);
        control.close(candidate.clone(), &Ok(()), true);
        assert!(control.read().completed);
        control.close(candidate.clone(), &Ok(()), false);
        assert!(!control.read().completed);
        control.close(candidate, &Err("fixture missing FINAL".into()), false);
        assert!(!control.read().completed);
    }

    #[test]
    fn midi_cleanup_deadline_never_certifies_keys_or_overwrites_first_failure() {
        let budget = COORDINATOR_CLEANUP_TIMEOUT;
        assert_eq!(cleanup_wait(false, false, Duration::ZERO), Ok(Some(POLL)));
        assert_eq!(
            cleanup_wait(false, false, budget - Duration::from_millis(1)),
            Ok(Some(Duration::from_millis(1)))
        );
        let timeout = cleanup_wait(false, false, budget).unwrap_err();
        assert!(cleanup_wait(false, false, budget + POLL).is_err());
        assert!(cleanup_wait(false, true, Duration::ZERO).is_err());
        // A real observed proof is distinct from expiry or process loss.
        assert_eq!(cleanup_wait(true, false, budget), Ok(None));
        assert_eq!(cleanup_wait(true, true, budget), Ok(None));
        for first in [Ok(()), Err("fixture first physical fault".to_owned())] {
            let control = terminal_control();
            let result = control
                .reported_result(first.clone())
                .and(Err(timeout.into()));
            control.close(terminal_state(true), &result, false);
            let (snapshot, result) = final_join(control.read(), Ok(result));
            assert!(result.is_err());
            assert!(!snapshot.cleanup_confirmed && !snapshot.completed);
            assert!(!snapshot.helper_keys_clean && !snapshot.helper_final_ack);
            if first.is_err() {
                assert_eq!(result, first);
                assert_eq!(
                    snapshot.error.as_deref(),
                    Some("fixture first physical fault")
                );
            }
        }
    }

    #[test]
    fn midi_drop_retains_worker_fault_and_never_invents_final_ack() {
        for clean in [false, true] {
            let owner = Arc::new(terminal_control());
            let worker_owner = Arc::clone(&owner);
            let worker = thread::spawn(move || {
                let result = Err("fixture actual worker fault".to_owned());
                let mut snapshot = terminal_state(true);
                snapshot.helper_keys_clean = clean;
                snapshot.helper_final_ack = clean;
                worker_owner.close(snapshot, &result, clean);
                result
            });
            let job = Job {
                owner,
                worker: Some(worker),
            };
            let handle = job.ui_handle();
            drop(job);
            let snapshot = handle.snapshot();
            assert_eq!(snapshot.phase, Phase::Closed);
            assert_eq!(
                snapshot.error.as_deref(),
                Some("fixture actual worker fault")
            );
            assert_eq!(snapshot.cleanup_confirmed, clean);
            assert_eq!(snapshot.helper_keys_clean, clean);
            assert_eq!(snapshot.helper_final_ack, clean);
            assert!(!snapshot.completed);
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

    #[test]
    fn midi_join_cannot_inherit_false_completion_after_worker_panic() {
        let closed = Snapshot {
            phase: Phase::Closed,
            completed: true,
            cleanup_confirmed: true,
            ..Snapshot::default()
        };
        for phase in [Phase::Preparing, Phase::Playing, Phase::Closed] {
            let state = Snapshot {
                phase,
                ..closed.clone()
            };
            let child = thread::spawn(|| -> Result<(), String> {
                panic!("fixture MIDI owner outside guarded transport")
            });
            let (final_state, result) = final_join(state, child.join());
            assert!(result.is_err());
            assert_eq!(final_state.phase, Phase::Closed);
            assert!(!final_state.cleanup_confirmed);
            assert!(!final_state.completed);
        }
        let (state, result) = final_join(Snapshot::default(), Ok(Ok(())));
        assert!(result.is_err());
        assert!(!state.cleanup_confirmed);
        let (state, result) = final_join(closed.clone(), Ok(Err("fixture MIDI error".into())));
        assert!(state.cleanup_confirmed);
        assert!(!state.completed);
        assert!(result.is_err());
        let (state, result) = final_join(closed, Ok(Ok(())));
        assert!(state.cleanup_confirmed && state.completed && result.is_ok());
    }

    #[test]
    fn cancelled_midi_preparation_preserves_independent_ui_failure() {
        let control = Control {
            cancelled: Arc::new(AtomicBool::new(false)),
            commands: CommandGate::new().unwrap(),
            failure: Mutex::new(None),
            cancel: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::default()),
        };
        control.stop();
        assert!(
            control
                .operation_result(Err(OperationError::Cancelled))
                .is_ok()
        );
        control.fail("fixture popup owner lost");
        let result = control.operation_result(Err(OperationError::Cancelled));
        assert_eq!(result.as_ref().unwrap_err(), "fixture popup owner lost");
        control.close(control.read(), &result, true);
        let final_state = control.read();
        assert!(final_state.cleanup_confirmed);
        assert!(!final_state.completed);
        assert_eq!(
            final_state.error.as_deref(),
            Some("fixture popup owner lost")
        );
    }

    #[test]
    fn explicit_stop_cannot_reclassify_a_preparation_or_runtime_fault() {
        let control = terminal_control();
        control.stop();
        for fault in ["fixture preparation fault", "fixture physical read fault"] {
            let result = control.operation_result(Err(OperationError::Fault(fault.into())));
            assert_eq!(result, Err(fault.into()));
            let mut snapshot = terminal_state(true);
            let result =
                control.finish_operation(&mut snapshot, Err(OperationError::Fault(fault.into())));
            control.close(snapshot, &result, true);
            assert_eq!(control.read().error.as_deref(), Some(fault));
            assert!(!control.read().completed);
            assert!(control.read().cleanup_confirmed);
        }
    }

    #[test]
    fn typed_stop_clears_completion_but_never_acknowledges_cleanup() {
        for explicit_result in [Ok(()), Err(OperationError::Cancelled)] {
            let control = terminal_control();
            control.stop();
            let mut snapshot = terminal_state(true);
            let result = control.finish_operation(&mut snapshot, explicit_result);
            assert_eq!(result, Ok(()));
            assert!(!snapshot.completed);
            // Actual FINAL is still required independently of the typed Stop.
            control.close(snapshot, &result, false);
            assert!(!control.read().completed);
            assert!(!control.read().cleanup_confirmed);
        }
    }

    #[test]
    fn typed_stop_does_not_hide_a_missing_release_ack_or_an_earlier_fault() {
        let cancelled = Err(OperationError::Cancelled);
        let release = Err(OperationError::Fault("fixture missing Up ACK".into()));
        assert_eq!(
            finish_transport(cancelled.clone(), release.clone()),
            release
        );
        assert_eq!(finish_transport(cancelled.clone(), Ok(())), cancelled);
        let first = Err(OperationError::Fault("fixture first input fault".into()));
        assert_eq!(finish_transport(first.clone(), release), first);
    }

    #[test]
    fn midi_popup_ticket_never_accepts_manual_voice_confirmation_or_stale_resume() {
        let control = Arc::new(Control {
            cancelled: Arc::new(AtomicBool::new(false)),
            commands: CommandGate::new().unwrap(),
            failure: Mutex::new(None),
            cancel: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::default()),
        });
        let handle = UiHandle {
            control: Arc::clone(&control),
            worker: thread::current(),
        };
        let mut snapshot = Snapshot {
            phase: Phase::AwaitingStart,
            ..Snapshot::default()
        };
        control.publish(&snapshot);
        let start = handle.state();
        assert!(
            handle
                .request(start.ticket, UiCommand::ConfirmReady)
                .is_err()
        );
        handle.request(start.ticket, UiCommand::Start).unwrap();
        assert_eq!(
            control.commands.take(ControlPhase::AwaitingStart),
            Some(UiCommand::Start)
        );
        assert_eq!(control.commands.take(ControlPhase::AwaitingStart), None);
        snapshot.phase = Phase::Playing;
        control.publish(&snapshot);
        assert!(handle.request(start.ticket, UiCommand::Start).is_err());
        assert!(
            handle
                .request(handle.state().ticket, UiCommand::SeekForward)
                .is_err()
        );
        snapshot.phase = Phase::Paused;
        control.publish(&snapshot);
        let paused = handle.state();
        handle
            .request(paused.ticket, UiCommand::SeekBackward)
            .unwrap();
        assert_eq!(
            control.commands.take(ControlPhase::Paused),
            Some(UiCommand::SeekBackward)
        );
        snapshot.phase = Phase::Seeking;
        control.publish(&snapshot);
        assert!(
            handle
                .request(handle.state().ticket, UiCommand::Resume)
                .is_err()
        );
        snapshot.phase = Phase::Paused;
        control.publish(&snapshot);
        assert!(handle.request(paused.ticket, UiCommand::Resume).is_err());
        handle
            .request(handle.state().ticket, UiCommand::Resume)
            .unwrap();
        handle.fail("Проверка отказа панели.");
        assert!(handle.stopping());
        assert_eq!(control.commands.take(ControlPhase::Paused), None);
        assert!(
            handle
                .request(handle.state().ticket, UiCommand::Resume)
                .is_err()
        );
        assert_eq!(
            *control.failure.lock().unwrap(),
            Some("Проверка отказа панели.")
        );
    }
}
