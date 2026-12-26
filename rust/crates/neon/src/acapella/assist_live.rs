//! One native coordinator for a reviewed, measured game Assist attempt.
//! The request moves the exact preflight object into the worker. A retained
//! physical observer grades input; the existing independent input helper
//! alone sends accompaniment and acknowledges final owned-key cleanup.
use super::{
    assist::{
        Cleanup, Outcome, Owner, PhysicalKeys, PhysicalObserver, State,
        observer::{CommandCursor, GapObservation, WindowsObserver},
    },
    commands::{CommandGate, CommandState, CommandTicket, ControlPhase, UiCommand},
    input::{
        InputBackend,
        supervisor::{BrokerInput, CancelHandle, SupervisionFailure, Supervisor},
        windows::{Selection, WindowInput},
    },
    live_input::Command,
    midi_only::MidiCommands,
    operation::OperationError,
    voice_key::PhysicalKey,
};
use pianino_assist::{Score, majestic::Layout};
use pianino_preview::practice::{GameAttempt, GameCue};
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
const RELEASE_WAIT: Duration = Duration::from_secs(5);
// A failed helper must never make UI teardown detach an unjoined worker.
// Timeout reports unconfirmed cleanup; the independent helper retains its
// cancellation, parent-lifetime and owned-key recovery responsibility.
const CLEANUP_WAIT: Duration = Duration::from_secs(6);

pub struct Request {
    pub diagnostic_root: PathBuf,
    pub attempt: GameAttempt,
    pub layout: Layout,
    pub target: Selection,
    pub commands: MidiCommands,
    pub authorized: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Preparing,
    AwaitingStart,
    Playing,
    Paused,
    Cleaning,
    Closed,
}

impl Phase {
    fn controls(self) -> ControlPhase {
        match self {
            Self::AwaitingStart => ControlPhase::AwaitingStart,
            Self::Playing => ControlPhase::Playing,
            Self::Paused => ControlPhase::Paused,
            _ => ControlPhase::Unavailable,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub frame: u64,
    pub duration: u64,
    pub origin_frame: u64,
    pub score: Option<Score>,
    pub cue: Option<GameCue>,
    pub assigned_total: usize,
    pub committed_phrases: usize,
    pub scheduled_edges: usize,
    pub completed: bool,
    pub cleanup_confirmed: bool,
    pub helper_keys_clean: bool,
    pub helper_final_ack: bool,
    pub observer_started: bool,
    pub observer_stopped: bool,
    pub observer_gap: Option<GapObservation>,
    pub error: Option<String>,
}

struct Control {
    cancelled: Arc<AtomicBool>,
    commands: CommandGate,
    failure: Mutex<Option<&'static str>>,
    cancel: Mutex<Option<CancelHandle>>,
    snapshot: Mutex<Snapshot>,
    completed_attempt: Mutex<Option<GameAttempt>>,
}

impl Control {
    fn stopped(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn stop(&self) {
        self.commands.stop();
        self.cancelled.store(true, Ordering::Release);
        if let Some(cancel) = &*self.cancel.lock().unwrap_or_else(|e| e.into_inner()) {
            cancel.cancel();
        }
    }

    fn fail(&self, reason: &'static str) {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(reason);
        self.stop();
    }

    fn install(&self, cancel: CancelHandle) {
        let mut slot = self.cancel.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopped() {
            cancel.cancel();
        }
        *slot = Some(cancel);
    }

    fn cancellation_result(&self) -> Result<(), String> {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map_or(Ok(()), |reason| Err(reason.into()))
    }

    fn read(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn publish(&self, snapshot: &Snapshot) {
        let phase = if snapshot.phase == Phase::AwaitingStart
            && (!snapshot.observer_started || snapshot.observer_stopped)
        {
            ControlPhase::Unavailable
        } else {
            snapshot.phase.controls()
        };
        self.commands.publish_phase(phase);
        *self.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = snapshot.clone();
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

/// Session-scoped endpoint for the existing nonactivating control strip.
/// No UI request itself confers focus, sends a note or creates a target.
#[derive(Clone)]
pub struct UiHandle {
    control: Arc<Control>,
    worker: thread::Thread,
}

impl UiHandle {
    pub fn snapshot(&self) -> Snapshot {
        self.control.read()
    }

    pub fn state(&self) -> CommandState {
        self.control.commands.state()
    }

    pub fn stopping(&self) -> bool {
        self.control.stopped()
    }

    pub fn request(&self, ticket: CommandTicket, command: UiCommand) -> Result<(), &'static str> {
        if self.control.stopped() {
            return Err("Игровой Assist уже останавливается.");
        }
        // Moving the scorer backwards would replay a retained assignment.
        // Game Assist also has no PTT/manual-voice admission transition.
        if matches!(
            command,
            UiCommand::ConfirmReady | UiCommand::SeekBackward | UiCommand::SeekForward
        ) {
            return Err("Эта команда недоступна в игровой попытке Assist.");
        }
        self.control.commands.request(ticket, command)?;
        self.worker.unpark();
        Ok(())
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
        if !request.authorized
            || !request.diagnostic_root.is_absolute()
            || !request.attempt.is_fresh()
        {
            return Err("Подтвердите выбранное окно и свежую проверенную попытку Assist.".into());
        }
        request.commands.validate(&request.layout)?;
        if request.commands.has_ctrl_binding() {
            return Err("Для игрового Assist выберите команды без Ctrl, например F2 / F3 / F4, или управление мышью на панели.".into());
        }
        static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
        let session = NEXT_SESSION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .map_err(|_| "Исчерпан счётчик игровых попыток Assist.")?;
        let initial = Snapshot {
            duration: request.attempt.duration_frame(),
            origin_frame: request.attempt.origin_frame(),
            assigned_total: request.attempt.total(),
            ..Snapshot::default()
        };
        let owner = Arc::new(Control {
            cancelled: Arc::new(AtomicBool::new(false)),
            commands: CommandGate::new()?,
            failure: Mutex::new(None),
            cancel: Mutex::new(None),
            snapshot: Mutex::new(initial),
            completed_attempt: Mutex::new(None),
        });
        let control = Arc::clone(&owner);
        let worker = thread::Builder::new()
            .name("game-assist-performance".into())
            .spawn(move || run_owned(request, session, &control))
            .map_err(|_| "Не удалось создать поток игрового Assist.")?;
        Ok(Self {
            owner,
            worker: Some(worker),
        })
    }

    pub fn ui_handle(&self) -> UiHandle {
        UiHandle {
            control: Arc::clone(&self.owner),
            worker: self
                .worker
                .as_ref()
                .expect("Assist worker")
                .thread()
                .clone(),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.owner.read()
    }

    pub fn stopping(&self) -> bool {
        self.owner.stopped()
    }

    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }

    pub fn fail(&self, reason: &'static str) {
        self.ui_handle().fail(reason);
    }

    pub fn stop(&self) {
        self.owner.stop();
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    pub fn finish_with_snapshot(self) -> (Snapshot, Result<(), String>) {
        let (snapshot, result, _) = self.finish_with_attempt();
        (snapshot, result)
    }

    /// Result details and progression leave the worker only after its real
    /// join and every helper/observer cleanup condition succeeded. Stopped,
    /// failed and partially finalized sessions never yield an attempt.
    pub fn finish_with_attempt(mut self) -> (Snapshot, Result<(), String>, Option<GameAttempt>) {
        if !self.finished() {
            self.stop();
        }
        let joined = self.worker.take().expect("Assist worker").join();
        let (mut snapshot, mut result) = final_join(self.owner.read(), joined);
        self.owner.stop();
        let attempt = self
            .owner
            .completed_attempt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let attempt = attempt.filter(|attempt| {
            snapshot.completed
                && snapshot.cleanup_confirmed
                && result.is_ok()
                && attempt.is_finished()
        });
        if snapshot.completed && attempt.is_none() {
            let error = "Завершённый игровой результат не передан владельцем.".to_owned();
            snapshot.completed = false;
            snapshot.error = Some(error.clone());
            result = Err(error);
        }
        self.owner.publish(&snapshot);
        (snapshot, result, attempt)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
        // No detached coordinator may retain an observer after its strip or
        // dialog disappeared. All helper waits and observer barriers are
        // bounded; a failed wait keeps cleanup unconfirmed.
        if let Some(worker) = self.worker.take() {
            let joined = worker.join();
            let (snapshot, _) = final_join(self.owner.read(), joined);
            self.owner.publish(&snapshot);
        }
    }
}

fn final_join(
    mut snapshot: Snapshot,
    joined: thread::Result<Result<(), String>>,
) -> (Snapshot, Result<(), String>) {
    let mut result = match joined {
        Ok(result) if snapshot.phase == Phase::Closed => result,
        other => {
            snapshot.phase = Phase::Closed;
            snapshot.cleanup_confirmed = false;
            Err(match other {
                Ok(Err(error)) => error,
                _ => "Рабочий поток игрового Assist не подтвердил завершение.".into(),
            })
        }
    };
    snapshot.completed &= snapshot.cleanup_confirmed && result.is_ok();
    if result.is_ok() && !snapshot.cleanup_confirmed {
        result = Err("Завершение игрового Assist не подтверждено.".into());
    }
    if let Err(error) = &result {
        snapshot.error.get_or_insert_with(|| error.clone());
    }
    (snapshot, result)
}

type NativeOwner = Owner<BrokerInput, WindowsObserver>;

fn update(snapshot: &mut Snapshot, owner: &NativeOwner) {
    snapshot.frame = owner.frame();
    snapshot.score = Some(owner.score());
    snapshot.cue = owner.cue();
    snapshot.assigned_total = owner.assigned_total();
    snapshot.committed_phrases = owner.committed_count();
    snapshot.scheduled_edges = owner.accepted_scheduled_edges();
    // Owner intentionally suppresses Completed before the independent
    // Supervisor's real final acknowledgement.
    snapshot.completed = owner.outcome() == Some(Outcome::Completed);
}

fn final_supervision(
    result: Result<(), String>,
    failure: Option<SupervisionFailure>,
) -> Result<(), String> {
    match (result, failure) {
        (Ok(()), Some(SupervisionFailure::WorkerUnresponsive)) => Err(
            "Независимый владелец остановил Assist: рабочий поток не подтвердил работу вовремя."
                .into(),
        ),
        (result, _) => result,
    }
}

fn run_owned(request: Request, session: u64, control: &Control) -> Result<(), String> {
    if control.stopped() {
        let result = control.cancellation_result();
        control.close(control.read(), &result, true);
        return result;
    }
    let retained = match WindowInput::selected(&request.target) {
        Ok(target) => target,
        Err(error) => {
            let result = Err(error);
            control.close(control.read(), &result, true);
            return result;
        }
    };
    if control.stopped() {
        let result = control.cancellation_result();
        control.close(control.read(), &result, true);
        return result;
    }
    let mut supervisor = match Supervisor::start_music_only(
        &request.diagnostic_root,
        &request.target,
        &request.layout,
        session,
        request.authorized,
    ) {
        Ok(supervisor) => supervisor,
        Err(error) => {
            let result = Err(error.message);
            control.close(control.read(), &result, error.cleanup_confirmed);
            return result;
        }
    };
    control.install(supervisor.cancellation());
    let mut snapshot = control.read();
    snapshot.phase = Phase::AwaitingStart;
    control.publish(&snapshot);
    let mut owner = None;
    let mut observer = None;
    let mut result = catch_unwind(AssertUnwindSafe(|| {
        run(
            request,
            session,
            control,
            &mut snapshot,
            &retained,
            supervisor
                .backend()
                .with_stop_token(Arc::clone(&control.cancelled)),
            &mut owner,
            &mut observer,
        )
    }))
    .unwrap_or_else(|_| {
        Err(OperationError::Fault(
            "Авария рабочего потока игрового Assist.".into(),
        ))
    });
    if matches!(result, Err(OperationError::Cancelled))
        && let Some(owner) = &mut owner
        && let Err(error) = owner.stop_requested_cancellable()
    {
        result = Err(error);
    }
    let mut result = match result {
        Ok(()) => Ok(()),
        Err(OperationError::Cancelled) if control.stopped() => control.cancellation_result(),
        Err(OperationError::Cancelled) => {
            Err("Отмена Assist не подтверждена владельцем команды.".into())
        }
        Err(OperationError::Fault(error)) => Err(error),
    };

    control.stop();
    supervisor.cancel();
    snapshot.phase = Phase::Cleaning;
    snapshot.completed = false;
    snapshot.cleanup_confirmed = false;
    if let Some(owner) = &mut owner {
        // A local Up can fail after focus/observer loss. Only independent
        // cleanup can settle it; never discard that outstanding ownership.
        let stopped = catch_unwind(AssertUnwindSafe(|| owner.stop()))
            .unwrap_or_else(|_| Err("Не удалось завершить локального владельца Assist.".into()));
        if result.is_ok() {
            result = stopped;
        }
        update(&mut snapshot, owner);
    }
    control.publish(&snapshot);
    let since = Instant::now();
    while !supervisor.keys_clean() {
        if supervisor.cleanup_unavailable() || since.elapsed() >= CLEANUP_WAIT {
            result = Err("Независимый владелец не подтвердил освобождение клавиш Assist.".into());
            break;
        }
        thread::park_timeout(POLL);
    }
    let marker = if supervisor.keys_clean() {
        supervisor.finish(true) // This route never opens an audio device.
    } else {
        Err("Очистка игрового Assist не подтверждена.".into())
    };
    snapshot.helper_keys_clean = supervisor.keys_clean();
    snapshot.helper_final_ack = marker.is_ok();
    let mut clean = marker.is_ok();
    if let Some(owner) = &mut owner {
        let confirmation = catch_unwind(AssertUnwindSafe(|| {
            owner.confirm_finalization(session, marker.clone())
        }))
        .unwrap_or_else(|_| Err("Авария подтверждения завершения Assist.".into()));
        clean &= confirmation.is_ok() && owner.cleanup() == Cleanup::Confirmed;
        if result.is_ok() {
            result = confirmation;
        }
        update(&mut snapshot, owner);
    } else if result.is_ok() {
        result = marker;
    }
    if let Some(observer) = &observer {
        let shutdown = observer.shutdown();
        snapshot.observer_gap = observer.gap_observation();
        snapshot.observer_stopped = shutdown.is_ok();
        clean &= shutdown.is_ok();
        if result.is_ok() {
            result = shutdown;
        }
    }
    // A pre-start observer may already have been removed from the slot.
    // Its failed shutdown must not be erased by a later clean helper ACK.
    clean &= !snapshot.observer_started || snapshot.observer_stopped;
    if result.is_ok() {
        result = control.cancellation_result();
    }
    // Cleanup may succeed after the watchdog stopped input. A late UI
    // Stop cannot erase that latched cause even when FINAL/exit are clean.
    result = final_supervision(result, supervisor.supervision_failure());
    if clean && result.is_ok() && snapshot.completed {
        *control
            .completed_attempt
            .lock()
            .unwrap_or_else(|e| e.into_inner()) =
            owner.take().and_then(Owner::into_completed_attempt);
    }
    control.close(snapshot, &result, clean);
    result
}

/// Logical key state is an admission veto only. Held keys at hook install
/// cannot become a fresh physical Start through a later auto-repeat.
fn admission_released(target: &WindowInput, commands: MidiCommands) -> Result<bool, String> {
    for key in (2..=54)
        .map(PhysicalKey)
        .chain([0x1d, 0x38, 0xe01d, 0xe038, 0xe05b, 0xe05c].map(PhysicalKey))
        .chain(commands.active())
    {
        if target.already_down(key)? {
            return Ok(false);
        }
    }
    Ok(target.target_current())
}

fn command_boundary(
    target_current: impl Fn() -> bool,
    stop: &AtomicBool,
    read: impl FnOnce() -> Result<Option<Command>, String>,
) -> Result<Option<Command>, OperationError> {
    if !target_current() {
        return Err("Выбранное игровое окно потеряло фокус до команды Assist.".into());
    }
    OperationError::check_stop(stop)?;
    let command = read()?;
    if !target_current() {
        return Err("Выбранное игровое окно потеряло фокус во время команды Assist.".into());
    }
    OperationError::check_stop(stop)?;
    Ok(command)
}

fn command(
    observer: &WindowsObserver,
    retained: &WindowInput,
    controls: &mut CommandCursor,
    control: &Control,
) -> Result<Option<Command>, OperationError> {
    // This retained HWND/process identity check is independent of helper
    // eligibility, which an explicit Stop intentionally revokes.
    command_boundary(
        || retained.target_current(),
        &control.cancelled,
        || observer.command(controls),
    )
}

fn reserved(held: PhysicalKeys) -> bool {
    (2..=54)
        .chain([0xe01d, 0xe038, 0xe05b, 0xe05c])
        .any(|key| held.contains(PhysicalKey(key)))
}

#[allow(clippy::too_many_arguments)]
fn run(
    request: Request,
    session: u64,
    control: &Control,
    snapshot: &mut Snapshot,
    retained: &WindowInput,
    target: BrokerInput,
    saved_owner: &mut Option<NativeOwner>,
    saved_observer: &mut Option<WindowsObserver>,
) -> Result<(), OperationError> {
    let since = Instant::now();
    let mut controls = None;
    let mut events = Vec::with_capacity(super::assist::MAX_INPUT_EVENTS);
    loop {
        if control.stopped() {
            return Err(OperationError::Cancelled);
        }
        if !retained.target_exists() || !target.target_exists() {
            return Err("Выбранное окно или независимый владелец Assist недоступны.".into());
        }
        target.check_owner()?;
        if since.elapsed() >= WAIT {
            return Err(
                "Время ожидания игрового Assist истекло. Подготовьте попытку заново.".into(),
            );
        }
        target.pulse(Instant::now())?;
        if !retained.target_current() {
            if let Some(observer) = saved_observer.take() {
                observer.shutdown()?;
                snapshot.observer_stopped = true;
                control.publish(snapshot);
            }
            controls = None;
            // Discard a mouse Start issued while another window is active.
            // Returning focus must still require an explicit fresh command.
            let _ = control.commands.take(ControlPhase::AwaitingStart);
            thread::park_timeout(POLL);
            continue;
        }
        if saved_observer.is_none() {
            if !admission_released(retained, request.commands)? {
                let _ = control.commands.take(ControlPhase::AwaitingStart);
                thread::park_timeout(POLL);
                continue;
            }
            *saved_observer = Some(WindowsObserver::start_with_commands(
                session,
                retained.clone(),
                request.commands,
            )?);
            snapshot.observer_started = true;
            snapshot.observer_stopped = false;
            // A command key can go Down between the first veto and hook
            // installation. Recheck after the observer is live: otherwise
            // its first visible auto-repeat could masquerade as fresh Start.
            if !admission_released(retained, request.commands)? {
                saved_observer
                    .take()
                    .expect("installed observer")
                    .shutdown()?;
                snapshot.observer_stopped = true;
                controls = None;
                let _ = control.commands.take(ControlPhase::AwaitingStart);
                control.publish(snapshot);
                thread::park_timeout(POLL);
                continue;
            }
            // A pre-hook hold can first appear as auto-repeat. Discard the
            // complete pre-admission command prefix after the release veto;
            // subsequent short taps are accepted on the very first read.
            // Retire old mouse tickets across the same barrier: a discarded
            // pre-admission Stop must not coexist with an old queued Start.
            control.commands.publish_phase(ControlPhase::Unavailable);
            controls = Some(
                saved_observer
                    .as_ref()
                    .expect("installed Assist observer")
                    .begin_commands()?,
            );
            control.publish(snapshot);
        }
        let observer = saved_observer.as_ref().expect("installed Assist observer");
        // Before the scorer is started there is no consumer. Drain all
        // scoped events so idle playing cannot overflow a hidden backlog.
        events.clear();
        observer.capture(&mut events)?;
        let key = command(
            observer,
            retained,
            controls.as_mut().expect("admitted commands"),
            control,
        )?;
        if key == Some(Command::Stop) {
            return Ok(());
        }
        let requested = control.commands.take(ControlPhase::AwaitingStart);
        if key == Some(Command::Start) || requested == Some(UiCommand::Start) {
            control.commands.publish_phase(ControlPhase::Unavailable);
            break;
        }
        thread::park_timeout(POLL);
    }
    let observer = saved_observer.as_ref().expect("starting Assist observer");
    let controls = controls.as_mut().expect("admitted commands");
    let shortcuts: Vec<PhysicalKey> = request.commands.active().collect();
    *saved_owner = Some(Owner::prepare_cancellable(
        target.clone(),
        observer.clone(),
        session,
        request.attempt,
        &request.layout,
        &shortcuts,
        &control.cancelled,
    )?);
    let owner = saved_owner.as_mut().expect("prepared Assist owner");
    // Physical modifiers and musical keys must be released before the
    // baseline admits any musical output. This waiting does not score keys.
    let release_since = Instant::now();
    loop {
        if control.stopped() {
            return Err(OperationError::Cancelled);
        }
        if !retained.target_current() || !retained.target_exists() {
            return Err("Игровое окно потеряло фокус до начала Assist.".into());
        }
        target.pulse(Instant::now())?;
        // Stop during prepare/release must run before the first output.
        // Start/Pause from this unavailable phase are consumed here.
        if command(observer, retained, controls, control)? == Some(Command::Stop) {
            return owner.stop_requested_cancellable();
        }
        events.clear();
        let physical = observer.capture(&mut events)?;
        if !reserved(physical.held) {
            break;
        }
        if release_since.elapsed() >= RELEASE_WAIT {
            return Err(
                "Отпустите музыкальные клавиши и модификаторы перед запуском Assist.".into(),
            );
        }
        thread::park_timeout(POLL);
    }
    if control.stopped() {
        return Err(OperationError::Cancelled);
    }
    if command(observer, retained, controls, control)? == Some(Command::Stop) {
        return owner.stop_requested_cancellable();
    }
    owner.start_cancellable(|| observer.now_ns(), request.authorized)?;
    snapshot.phase = Phase::Playing;
    update(snapshot, owner);
    control.publish(snapshot);
    let mut published = Instant::now();
    loop {
        if control.stopped() {
            return Err(OperationError::Cancelled);
        }
        if !retained.target_current() || !retained.target_exists() {
            return Err("Игровое окно потеряло фокус; Assist остановлен.".into());
        }
        target.pulse(Instant::now())?;
        let key = command(observer, retained, controls, control)?;
        if key == Some(Command::Stop) {
            return owner.stop_requested_cancellable();
        }
        let requested = control.commands.take(snapshot.phase.controls());
        if control.stopped() {
            return Err(OperationError::Cancelled);
        }
        let action = if key == Some(Command::Pause) {
            match owner.state() {
                State::Playing => Some(UiCommand::Pause),
                State::Paused => Some(UiCommand::Resume),
                _ => None,
            }
        } else {
            requested
        };
        let mut changed = false;
        match action {
            Some(UiCommand::Pause) if owner.state() == State::Playing => {
                owner.pause_cancellable(|| observer.now_ns())?;
                snapshot.phase = Phase::Paused;
                changed = true;
            }
            Some(UiCommand::Resume) if owner.state() == State::Paused => {
                // A held chord must not be replayed or counted on Resume.
                // Failure leaves a paused Owner only for the ordinary
                // release-admission error; other errors are terminal.
                if let Err(error) = owner.resume_cancellable(|| observer.now_ns()) {
                    if owner.state() != State::Paused || error == OperationError::Cancelled {
                        return Err(error);
                    }
                    snapshot.error = Some(String::from(error));
                } else {
                    snapshot.phase = Phase::Playing;
                    snapshot.error = None;
                }
                changed = true;
            }
            _ => {}
        }
        if control.stopped() {
            return Err(OperationError::Cancelled);
        }
        owner.tick_cancellable(|| observer.now_ns())?;
        if owner.state() == State::Cleaning {
            // This fresh barrier closes command admission for the attempt.
            // A Stop captured during the last tick wins over its pending
            // completion; input after this barrier belongs to cleanup.
            let stopped = command(observer, retained, controls, control)? == Some(Command::Stop);
            if stopped || control.stopped() {
                owner.stop_requested_cancellable()?;
            }
            update(snapshot, owner);
            return Ok(());
        }
        update(snapshot, owner);
        if changed || published.elapsed() >= Duration::from_millis(30) {
            control.publish(snapshot);
            published = Instant::now();
        }
        thread::park_timeout(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control() -> Arc<Control> {
        Arc::new(Control {
            cancelled: Arc::new(AtomicBool::new(false)),
            commands: CommandGate::new().unwrap(),
            failure: Mutex::new(None),
            cancel: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::default()),
            completed_attempt: Mutex::new(None),
        })
    }

    #[test]
    fn assist_gap_receipt_keeps_actual_clean_join_and_original_failure() {
        let gap = GapObservation::LoopInterval {
            previous_ns: 100,
            current_ns: 50_000_101,
        };
        let first = "Наблюдение клавиатуры задержалось; непрерывность Assist потеряна.";
        let candidate = Snapshot {
            phase: Phase::Closed,
            frame: 14507,
            origin_frame: 13230,
            observer_gap: Some(gap),
            observer_started: true,
            observer_stopped: true,
            helper_keys_clean: true,
            helper_final_ack: true,
            cleanup_confirmed: true,
            error: Some(first.into()),
            ..Snapshot::default()
        };
        let (snapshot, result) = final_join(candidate, Ok(Err(first.into())));
        assert_eq!(result, Err(first.into()));
        assert_eq!(snapshot.error.as_deref(), Some(first));
        assert_eq!(snapshot.observer_gap, Some(gap));
        assert_eq!(snapshot.frame, 14507);
        assert_eq!(snapshot.scheduled_edges, 0);
        assert!(
            snapshot.cleanup_confirmed && snapshot.observer_stopped && snapshot.helper_final_ack
        );
        assert!(!snapshot.completed);
    }

    #[test]
    fn assist_join_cannot_inherit_completion_after_panic_or_missing_receipt() {
        let complete = Snapshot {
            phase: Phase::Closed,
            completed: true,
            cleanup_confirmed: true,
            ..Snapshot::default()
        };
        for phase in [Phase::Preparing, Phase::Playing, Phase::Closed] {
            let candidate = Snapshot {
                phase,
                ..complete.clone()
            };
            let worker = thread::spawn(|| -> Result<(), String> { panic!("fixture worker panic") });
            let (final_state, result) = final_join(candidate, worker.join());
            assert!(result.is_err());
            assert!(!final_state.cleanup_confirmed && !final_state.completed);
            assert_eq!(final_state.phase, Phase::Closed);
        }
        let unclean = Snapshot {
            cleanup_confirmed: false,
            ..complete.clone()
        };
        let (final_state, result) = final_join(unclean, Ok(Ok(())));
        assert!(result.is_err() && !final_state.completed);
        let (final_state, result) =
            final_join(complete.clone(), Ok(Err("fixture final failure".into())));
        assert!(result.is_err() && final_state.cleanup_confirmed && !final_state.completed);
        let (final_state, result) = final_join(complete, Ok(Ok(())));
        assert!(result.is_ok() && final_state.completed);
    }

    #[test]
    fn assist_commands_reject_seek_voice_stale_owner_and_late_resume() {
        let owner = control();
        let handle = UiHandle {
            control: Arc::clone(&owner),
            worker: thread::current(),
        };
        let mut snapshot = Snapshot {
            phase: Phase::AwaitingStart,
            ..Snapshot::default()
        };
        owner.publish(&snapshot);
        let before_admission = handle.state();
        assert!(!before_admission.enabled(UiCommand::Start));
        assert!(
            handle
                .request(before_admission.ticket, UiCommand::Start)
                .is_err()
        );
        snapshot.observer_started = true;
        owner.publish(&snapshot);
        let start = handle.state();
        assert!(
            handle
                .request(before_admission.ticket, UiCommand::Start)
                .is_err()
        );
        handle.request(start.ticket, UiCommand::Start).unwrap();
        assert_eq!(
            owner.commands.take(ControlPhase::AwaitingStart),
            Some(UiCommand::Start)
        );
        snapshot.phase = Phase::Paused;
        owner.publish(&snapshot);
        let paused = handle.state();
        for command in [
            UiCommand::ConfirmReady,
            UiCommand::SeekBackward,
            UiCommand::SeekForward,
        ] {
            assert!(handle.request(paused.ticket, command).is_err());
        }
        assert!(handle.request(start.ticket, UiCommand::Start).is_err());
        handle.request(paused.ticket, UiCommand::Resume).unwrap();
        handle.fail("fixture strip destroyed");
        assert!(handle.stopping());
        assert_eq!(owner.commands.take(ControlPhase::Paused), None);
        assert!(
            handle
                .request(handle.state().ticket, UiCommand::Resume)
                .is_err()
        );
        assert_eq!(
            owner.cancellation_result(),
            Err("fixture strip destroyed".into())
        );
    }

    #[test]
    fn assist_drop_stops_and_joins_the_actual_worker() {
        let owner = control();
        let child = Arc::clone(&owner);
        let (sent, received) = std::sync::mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            while !child.stopped() {
                thread::park_timeout(POLL);
            }
            child.close(child.read(), &Ok(()), true);
            sent.send(()).unwrap();
            Ok(())
        });
        drop(Job {
            owner: Arc::clone(&owner),
            worker: Some(worker),
        });
        assert!(received.try_recv().is_ok());
        let final_state = owner.read();
        assert_eq!(final_state.phase, Phase::Closed);
        assert!(final_state.cleanup_confirmed && !final_state.completed);
    }

    #[test]
    fn assist_finish_joins_and_preserves_independent_failure() {
        let owner = control();
        let child = Arc::clone(&owner);
        let worker = thread::spawn(move || {
            while !child.stopped() {
                thread::park_timeout(POLL);
            }
            let result = child.cancellation_result();
            child.close(child.read(), &result, true);
            result
        });
        let job = Job {
            owner,
            worker: Some(worker),
        };
        job.fail("fixture owner failure");
        let (snapshot, result) = job.finish_with_snapshot();
        assert_eq!(result, Err("fixture owner failure".into()));
        assert!(snapshot.cleanup_confirmed && !snapshot.completed);
        assert_eq!(snapshot.error.as_deref(), Some("fixture owner failure"));
    }

    #[test]
    fn completed_flag_without_retained_owner_result_is_refused_after_join() {
        let owner = control();
        let child = Arc::clone(&owner);
        let worker = thread::spawn(move || {
            child.close(
                Snapshot {
                    completed: true,
                    ..Snapshot::default()
                },
                &Ok(()),
                true,
            );
            Ok(())
        });
        while !worker.is_finished() {
            thread::yield_now();
        }
        let (snapshot, result, attempt) = Job {
            owner,
            worker: Some(worker),
        }
        .finish_with_attempt();
        assert!(result.is_err());
        assert!(attempt.is_none());
        assert!(!snapshot.completed);
        assert!(snapshot.cleanup_confirmed);
    }

    #[test]
    fn explicit_drop_between_command_checks_is_cancelled_without_focus_loss() {
        let stop = AtomicBool::new(false);
        let result = command_boundary(
            || true,
            &stop,
            || {
                stop.store(true, Ordering::Release);
                Ok(Some(Command::Start))
            },
        );
        assert_eq!(result, Err(OperationError::Cancelled));
    }

    #[test]
    fn command_observer_and_actual_focus_faults_survive_a_concurrent_stop() {
        let stop = AtomicBool::new(false);
        assert_eq!(
            command_boundary(
                || true,
                &stop,
                || {
                    stop.store(true, Ordering::Release);
                    Err("fixture observer lost".into())
                }
            ),
            Err(OperationError::Fault("fixture observer lost".into()))
        );
        stop.store(false, Ordering::Release);
        let focused = std::cell::Cell::new(true);
        let result = command_boundary(
            || focused.get(),
            &stop,
            || {
                focused.set(false);
                stop.store(true, Ordering::Release);
                Ok(None)
            },
        );
        assert!(matches!(result, Err(OperationError::Fault(_))));
    }

    #[test]
    fn command_cancel_before_admission_does_not_read_or_admit_start() {
        let stop = AtomicBool::new(true);
        assert_eq!(
            command_boundary(|| true, &stop, || panic!("cancelled command read")),
            Err(OperationError::Cancelled)
        );
        assert!(matches!(
            command_boundary(|| false, &stop, || panic!("lost target read")),
            Err(OperationError::Fault(_))
        ));
    }

    #[test]
    fn explicit_stop_cannot_hide_stalled_owner_after_successful_final_cleanup() {
        let owner = control();
        owner.stop();
        let snapshot = Snapshot {
            completed: true,
            helper_keys_clean: true,
            helper_final_ack: true,
            observer_started: true,
            observer_stopped: true,
            ..Snapshot::default()
        };
        let result = final_supervision(
            owner.cancellation_result(),
            Some(SupervisionFailure::WorkerUnresponsive),
        );
        assert!(result.is_err());
        owner.close(snapshot, &result, true);
        let final_state = owner.read();
        assert!(final_state.cleanup_confirmed && final_state.helper_final_ack);
        assert!(!final_state.completed);
        assert!(final_state.error.is_some());
        assert_eq!(
            final_supervision(
                Err("fixture observer fault".into()),
                Some(SupervisionFailure::WorkerUnresponsive)
            ),
            Err("fixture observer fault".into())
        );
        assert_eq!(final_supervision(Ok(()), None), Ok(()));
    }
}
