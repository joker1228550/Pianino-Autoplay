use super::*;
use crate::acapella::{
    commands::{CommandState, CommandTicket},
    game_performance::payload::{Payload, ReviewContract},
    input::{
        InputBackend,
        game_supervisor::performance,
        windows::{Selection, WindowInput},
    },
    live_input::Command,
    midi_only::{MidiCommands, MidiControls},
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    thread::{self, JoinHandle},
};

const POLL: Duration = Duration::from_millis(5);
const WAIT_FOR_START: Duration = Duration::from_secs(120);

pub struct Request {
    pub diagnostic_root: PathBuf,
    pub payload: Payload,
    pub target: Selection,
    pub commands: MidiCommands,
    pub authorized: bool,
    pub review: Option<archive::Destination>,
}

pub struct Job {
    owner: Arc<Control>,
    worker: Option<JoinHandle<()>>,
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
        if self.control.stopped() || command != UiCommand::Start {
            return Err("Для игрового Assist доступны Старт и Стоп.");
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
    /// Call on the outer Studio UI poll only after checking current source,
    /// selected measured Skill, mapping and frozen choice. A background
    /// reader or a timer unrelated to the product owner must not call this.
    pub fn pulse(&self, current_digest: [u8; 32], now: Instant) -> Result<(), &'static str> {
        self.control.pulse(current_digest, now)?;
        self.worker.unpark();
        Ok(())
    }
}

impl Job {
    pub fn start(request: Request) -> Result<Self, String> {
        if !request.authorized || !request.diagnostic_root.is_absolute() {
            return Err("Подтвердите игровой Assist для выбранного окна.".into());
        }
        request.commands.validate(&request.payload.mapping())?;
        let owner = Arc::new(Control::new(request.payload.summary())?);
        let worker_owner = Arc::clone(&owner);
        let worker = thread::Builder::new()
            .name("fixed-game-assist".into())
            .spawn(move || {
                if catch_unwind(AssertUnwindSafe(|| run(request, &worker_owner))).is_err() {
                    // An unwind can drop an armed connection, whose Drop
                    // cancels independently. Without its final observation
                    // this owner still must not claim successful cleanup.
                    worker_owner.close(
                        Terminal::Unconfirmed,
                        Some("Рабочий поток игрового Assist не подтвердил завершение.".into()),
                    );
                }
            })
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
    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }
    pub fn stop(&self) {
        self.owner.stop();
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }
    pub fn finish_with_snapshot(mut self) -> Snapshot {
        if !self.finished() {
            self.stop();
        }
        if self.worker.take().expect("Assist worker").join().is_err()
            || self.owner.read().phase != Phase::Closed
        {
            self.owner.close(
                Terminal::Unconfirmed,
                Some("Игровой Assist не вернул итог остановки.".into()),
            );
        }
        self.owner.read()
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
        // Normal UI close waits asynchronously for finished() before
        // consuming the job. Unwind/forced teardown still retains this
        // bounded preparation/final owner until it has ceased all work.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn publish_returned(
    control: &Control,
    result: &Finished,
    contract: &ReviewContract,
    destination: Option<&archive::Destination>,
) {
    control.phase(Phase::Cleaning);
    let publication = archive::publish(result, control.read().summary, contract, destination);
    control
        .snapshot
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .review = publication;
}

fn start_failure(
    control: &Control,
    failure: performance::StartFailure,
    contract: &ReviewContract,
    destination: Option<&archive::Destination>,
) {
    let terminal = if let Some(result) = failure.final_result {
        publish_returned(control, &result, contract, destination);
        Terminal::Returned(Arc::from(result))
    } else if !failure.output_possible && failure.lease_clean != Some(false) {
        Terminal::NotStarted
    } else {
        Terminal::Unconfirmed
    };
    control.close(
        terminal,
        Some(
            failure
                .diagnostic
                .unwrap_or_else(|| failure.error.to_string()),
        ),
    );
}

fn run(request: Request, control: &Control) {
    let review_contract = request.payload.review_contract();
    if control.stopped() {
        control.close(Terminal::NotStarted, None);
        return;
    }
    let target = match WindowInput::selected(&request.target) {
        Ok(target) => target,
        Err(error) => {
            control.close(Terminal::NotStarted, Some(error));
            return;
        }
    };
    let mut commands = MidiControls::default();
    let prepared = match performance::prepare(
        &request.diagnostic_root,
        &request.target,
        request.payload,
        request.authorized,
    ) {
        Ok(prepared) => prepared,
        Err(error) => {
            start_failure(control, error, &review_contract, request.review.as_ref());
            return;
        }
    };
    *control
        .cancellation
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(prepared.cancellation());
    if control.stopped() {
        prepared.cancellation().cancel();
        control.close(Terminal::NotStarted, None);
        return;
    }
    control.phase(Phase::AwaitingStart);
    let deadline = Instant::now() + WAIT_FOR_START;
    loop {
        if control.stopped() {
            control.close(Terminal::NotStarted, None);
            return;
        }
        if !target.target_exists() || Instant::now() >= deadline {
            control.close(
                Terminal::NotStarted,
                Some("Подготовка отменена: окно закрылось или время ожидания истекло.".into()),
            );
            return;
        }
        let command = commands.sample(&target, request.commands);
        if matches!(command, Ok(Some(Command::Stop))) {
            control.close(Terminal::NotStarted, None);
            return;
        }
        if let Err(error) = command {
            control.close(Terminal::NotStarted, Some(error));
            return;
        }
        let explicit_start = matches!(command, Ok(Some(Command::Start)))
            || control.commands.take(ControlPhase::AwaitingStart) == Some(UiCommand::Start);
        if explicit_start && target.target_current() {
            let pulse = control
                .heartbeat
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(Instant::now());
            if !matches!(pulse, Ok(Some(_))) {
                control.close(Terminal::NotStarted, Some(UI_STALE.into()));
                return;
            }
            break;
        }
        thread::park_timeout(POLL);
    }
    control.phase(Phase::Arming);
    let running = match prepared.arm(true, control.digest) {
        Ok(running) => running,
        Err(error) => {
            start_failure(control, error, &review_contract, request.review.as_ref());
            return;
        }
    };
    control.playing();
    let result = catch_unwind(AssertUnwindSafe(|| {
        loop {
            if let Some(result) = running.finished() {
                return Ok(result);
            }
            if control.stopped() {
                control.phase(Phase::Cleaning);
                return running.cancel_and_wait();
            }
            match commands.sample(&target, request.commands) {
                Ok(Some(Command::Stop)) => control.stop(),
                Err(error) => control.fail(error),
                _ => {}
            }
            let pulse = control
                .heartbeat
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(Instant::now());
            match pulse {
                Ok(Some(at)) => {
                    if let Err(error) = running.pulse(control.digest, at) {
                        control.fail(error.to_string());
                    }
                }
                Ok(None) => {}
                Err(error) => control.fail(error),
            }
            if let Some(progress) = running.read_progress() {
                control
                    .snapshot
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .progress = Some(progress);
            }
            if let Some(error) = running.failure() {
                control.fail(error.to_string());
            }
            thread::park_timeout(POLL);
        }
    }));
    let result = match result {
        Ok(result) => result,
        Err(_) => {
            control.fail("Авария наблюдения игрового Assist.");
            control.phase(Phase::Cleaning);
            running.cancel_and_wait()
        }
    };
    match result {
        Ok(result) => {
            let error = result.failure().map(str::to_owned);
            publish_returned(control, &result, &review_contract, request.review.as_ref());
            control.close(Terminal::Returned(Arc::new(result)), error);
        }
        Err(error) => control.close(Terminal::Unconfirmed, Some(error.to_string())),
    }
}
