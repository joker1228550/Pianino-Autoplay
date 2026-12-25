//! One retained-target observer for manual play without a vocal track.
//! WindowInput cannot send keys. The ordinary P09 lease prevents concurrent
//! performers; the visible target-owned Guide is supplied by the caller.
use super::{
    commands::{CommandGate, CommandState, CommandTicket, ControlPhase, UiCommand},
    input::{
        InputBackend,
        windows::{Selection, WindowInput},
    },
    live_input::Command,
    manual_only::{Progress, Session, State},
    midi_only::{MidiCommands, MidiControls},
    recovery::Lease,
};
use crate::keys::Mapping;
use pianino_assist::majestic::Review;
use std::{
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
const WAIT: Duration = Duration::from_secs(120);

pub struct Request {
    pub diagnostic_root: PathBuf,
    pub review: Arc<Review>,
    pub mapping: Mapping,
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
    Seeking,
    Cleaning,
    Closed,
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub progress: Option<Progress>,
    pub completed: bool,
    pub cleanup_confirmed: bool,
    pub error: Option<String>,
}

struct Control {
    cancelled: AtomicBool,
    commands: CommandGate,
    failure: Mutex<Option<&'static str>>,
    snapshot: Mutex<Snapshot>,
}

impl Control {
    fn stopped(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn stop(&self) {
        self.commands.stop();
        self.cancelled.store(true, Ordering::Release);
    }

    fn fail(&self, reason: &'static str) {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(reason);
        self.stop();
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

    fn publish(&self, next: &Snapshot) {
        self.commands.publish_phase(next.phase.controls());
        *self.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = next.clone();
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

#[derive(Clone)]
pub struct UiHandle {
    control: Arc<Control>,
    worker: thread::Thread,
}

impl UiHandle {
    pub fn state(&self) -> CommandState {
        self.control.commands.state()
    }
    pub fn stopping(&self) -> bool {
        self.control.stopped()
    }

    pub fn request(&self, ticket: CommandTicket, command: UiCommand) -> Result<(), &'static str> {
        if self.control.stopped() {
            return Err("Ручная игра уже останавливается.");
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
        if !request.authorized || !request.diagnostic_root.is_absolute() {
            return Err("Подтвердите ручную игру и выбранное окно.".into());
        }
        request.commands.validate(&request.mapping.preparation())?;
        let owner = Arc::new(Control {
            cancelled: AtomicBool::new(false),
            commands: CommandGate::new()?,
            failure: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::default()),
        });
        let control = Arc::clone(&owner);
        let worker = thread::Builder::new()
            .name("manual-only-performance".into())
            .spawn(move || run_owned(request, &control))
            .map_err(|_| "Не удалось создать поток ручной игры.")?;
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
                .expect("manual worker")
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

    pub fn finish_with_snapshot(mut self) -> (Snapshot, Result<(), String>) {
        if !self.finished() {
            self.stop();
        }
        let joined = self.worker.take().expect("manual worker").join();
        let (snapshot, result) = final_join(self.owner.read(), joined);
        self.owner.stop();
        self.owner.publish(&snapshot);
        (snapshot, result)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
        // The observer owns only cancellable preparation and nonblocking
        // polling. Even an unexpected panel teardown must not detach the
        // retained target or its lease from the final owner.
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
                _ => "Рабочий поток ручной игры не подтвердил завершение.".into(),
            })
        }
    };
    snapshot.completed &= snapshot.cleanup_confirmed && result.is_ok();
    if result.is_ok() && !snapshot.cleanup_confirmed {
        result = Err("Завершение ручного сеанса не подтверждено.".into());
    }
    if let Err(error) = &result {
        snapshot.error.get_or_insert_with(|| error.clone());
    }
    (snapshot, result)
}

fn run_owned(request: Request, control: &Control) -> Result<(), String> {
    let prepared = catch_unwind(AssertUnwindSafe(|| {
        Session::prepare(&request.review.song, request.mapping, &control.cancelled)
            .map_err(str::to_owned)
    }))
    .unwrap_or_else(|_| Err("Авария подготовки ручной партии.".into()));
    let mut session = match prepared {
        Ok(session) if !control.stopped() => session,
        other => {
            let result = if control.stopped() {
                control.cancellation_result()
            } else {
                other.map(|_| ())
            };
            control.close(control.read(), &result, true);
            return result;
        }
    };
    let target = match WindowInput::selected(&request.target) {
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
    let mut lease = match Lease::begin(&request.diagnostic_root) {
        Ok(lease) => lease,
        Err(error) => {
            let result = Err(error.into());
            control.close(control.read(), &result, true);
            return result;
        }
    };
    let mut snapshot = Snapshot {
        phase: Phase::AwaitingStart,
        progress: Some(session.progress()),
        ..Snapshot::default()
    };
    control.publish(&snapshot);
    let mut result = catch_unwind(AssertUnwindSafe(|| {
        run(&request, control, &target, &mut session, &mut snapshot)
    }))
    .unwrap_or_else(|_| Err("Авария рабочего потока ручной игры.".into()));
    control.stop();
    session.stop();
    snapshot.phase = Phase::Cleaning;
    snapshot.progress = Some(session.progress());
    control.publish(&snapshot);
    // Only observation was owned. There is no synthetic key ledger to
    // release, no helper, PCM or endpoint. Close the ordinary lease after
    // the loop has ceased every keyboard read, before publishing Closed.
    let cleanup = lease.finish(true).map_err(str::to_owned);
    let clean = cleanup.is_ok();
    if result.is_ok() {
        result = cleanup;
    }
    if result.is_ok() {
        result = control.cancellation_result();
    }
    control.close(snapshot, &result, clean);
    result
}

fn run(
    request: &Request,
    control: &Control,
    target: &WindowInput,
    session: &mut Session,
    snapshot: &mut Snapshot,
) -> Result<(), String> {
    let mut keys = MidiControls::default();
    let waiting = Instant::now();
    loop {
        if control.stopped() {
            return Ok(());
        }
        if !target.target_exists() {
            return Err("Выбранное окно ручной игры недоступно.".into());
        }
        if waiting.elapsed() >= WAIT {
            return Err("Время ожидания ручного старта истекло.".into());
        }
        let key = keys.sample(target, request.commands)?;
        if key == Some(Command::Stop) {
            return Ok(());
        }
        let requested = control.commands.take(ControlPhase::AwaitingStart);
        if (key == Some(Command::Start) || requested == Some(UiCommand::Start))
            && target.target_current()
            && !control.stopped()
        {
            control.commands.publish_phase(ControlPhase::Unavailable);
            session.start(target)?;
            snapshot.phase = Phase::Playing;
            snapshot.progress = Some(session.progress());
            control.publish(snapshot);
            break;
        }
        thread::park_timeout(POLL);
    }
    let mut published = Instant::now();
    loop {
        if control.stopped() {
            return Ok(());
        }
        if !target.target_current() {
            return Err("Выбранное окно потеряло фокус; ручная игра остановлена.".into());
        }
        let key = keys.sample(target, request.commands)?;
        if key == Some(Command::Stop) {
            return Ok(());
        }
        let requested = control.commands.take(snapshot.phase.controls());
        if control.stopped() {
            return Ok(());
        }
        let command = if key == Some(Command::Pause) {
            match session.progress().state {
                State::Playing => Some(UiCommand::Pause),
                State::Paused => Some(UiCommand::Resume),
                _ => None,
            }
        } else {
            requested
        };
        match command {
            Some(UiCommand::Pause) => {
                session.pause()?;
                snapshot.phase = Phase::Paused;
            }
            Some(UiCommand::Resume) => {
                session.resume(target)?;
                snapshot.phase = Phase::Playing;
            }
            Some(UiCommand::SeekBackward | UiCommand::SeekForward)
                if snapshot.phase == Phase::Paused =>
            {
                snapshot.phase = Phase::Seeking;
                control.publish(snapshot);
                let current = session.progress();
                let step = 5 * u64::from(pianino_preview::RATE);
                let frame = if command == Some(UiCommand::SeekBackward) {
                    current.frame.saturating_sub(step)
                } else {
                    current.frame.saturating_add(step).min(current.duration)
                };
                session.seek(frame)?;
                snapshot.phase = Phase::Paused;
            }
            _ => {}
        }
        if control.stopped() {
            return Ok(());
        }
        session.tick(target)?;
        snapshot.progress = Some(session.progress());
        if session.progress().state == State::Completed {
            snapshot.completed = true;
            return Ok(());
        }
        if command.is_some() || published.elapsed() >= Duration::from_millis(30) {
            control.publish(snapshot);
            published = Instant::now();
        }
        thread::park_timeout(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_requires_closed_worker_and_confirmed_observer_cleanup() {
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
            let joined = thread::spawn(|| -> Result<(), String> {
                panic!("manual fixture worker");
            })
            .join();
            let (state, result) = final_join(state, joined);
            assert!(result.is_err());
            assert!(!state.completed && !state.cleanup_confirmed);
        }
        let (state, result) = final_join(closed, Ok(Ok(())));
        assert!(result.is_ok() && state.completed && state.cleanup_confirmed);
    }

    #[test]
    fn manual_ui_commands_are_owned_and_stop_revokes_pending_resume() {
        let control = Arc::new(Control {
            cancelled: AtomicBool::new(false),
            commands: CommandGate::new().unwrap(),
            failure: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::default()),
        });
        let handle = UiHandle {
            control: Arc::clone(&control),
            worker: thread::current(),
        };
        control.commands.publish_phase(ControlPhase::AwaitingStart);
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
        control.commands.publish_phase(ControlPhase::Paused);
        assert!(handle.request(start.ticket, UiCommand::Start).is_err());
        let paused = handle.state();
        handle.request(paused.ticket, UiCommand::Resume).unwrap();
        handle.stop();
        assert_eq!(control.commands.take(ControlPhase::Paused), None);
        assert!(handle.request(paused.ticket, UiCommand::Resume).is_err());
        assert!(handle.stopping());
    }
}
