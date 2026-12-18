//! Bounded UI requests for one P09 owner. This gate does not activate a
//! target or authorize input: the worker still checks focus, cancellation,
//! device health and the actual transport phase before any external effect.
use std::{
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

pub const REQUEST_MAX_AGE: Duration = Duration::from_millis(500);
const STALE: &str = "Команда относится к другому или изменившемуся сеансу.";
const UNAVAILABLE: &str = "Команда недоступна в текущем состоянии выступления.";
const PENDING: &str = "Предыдущая команда ещё ожидает обработки.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiCommand {
    Start,
    ConfirmReady,
    Pause,
    Resume,
    SeekBackward,
    SeekForward,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlPhase {
    #[default]
    Unavailable,
    AwaitingStart,
    ManualReady,
    Playing,
    Paused,
    Seeking,
}

impl ControlPhase {
    pub fn permits(self, command: UiCommand) -> bool {
        matches!(
            (self, command),
            (Self::AwaitingStart, UiCommand::Start)
                | (Self::ManualReady, UiCommand::ConfirmReady)
                | (Self::Playing, UiCommand::Pause)
                | (Self::Paused, UiCommand::Resume)
                | (
                    Self::Paused,
                    UiCommand::SeekBackward | UiCommand::SeekForward
                )
        )
    }

    pub fn from_stage(stage: super::launch::Stage) -> Self {
        use super::launch::Stage;
        match stage {
            Stage::ManualReady => Self::ManualReady,
            Stage::Playing => Self::Playing,
            Stage::Paused => Self::Paused,
            _ => Self::Unavailable,
        }
    }
}

/// Includes a process-unique owner nonce because StartGate generations
/// alone can repeat when an entirely new Job creates its own StartGate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandTicket {
    owner: u64,
    revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandState {
    pub ticket: CommandTicket,
    pub phase: ControlPhase,
    pub pending: Option<UiCommand>,
}

impl CommandState {
    pub fn enabled(self, command: UiCommand) -> bool {
        self.pending.is_none() && self.phase.permits(command)
    }
}

struct Request {
    ticket: CommandTicket,
    command: UiCommand,
    issued: Instant,
}

struct State {
    revision: u64,
    phase: ControlPhase,
    pending: Option<Request>,
    stopped: bool,
}

impl State {
    fn publish_phase(&mut self, phase: ControlPhase) {
        if self.stopped || self.phase == phase {
            return;
        }
        self.pending = None;
        if let Some(revision) = self.revision.checked_add(1) {
            self.revision = revision;
            self.phase = phase;
        } else {
            // Exhaustion never makes an old ticket current again.
            self.stopped = true;
            self.phase = ControlPhase::Unavailable;
        }
    }
}

fn next_nonce(counter: &AtomicU64) -> Result<u64, &'static str> {
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| "Исчерпан счётчик сеансов управления P09.")
}

pub struct CommandGate {
    owner: u64,
    state: Mutex<State>,
}

impl CommandGate {
    pub fn new() -> Result<Self, &'static str> {
        static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
        Ok(Self {
            owner: next_nonce(&NEXT_OWNER)?,
            state: Mutex::new(State {
                revision: 0,
                phase: ControlPhase::Unavailable,
                pending: None,
                stopped: false,
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn view(&self, state: &State) -> CommandState {
        CommandState {
            ticket: CommandTicket {
                owner: self.owner,
                revision: state.revision,
            },
            phase: state.phase,
            pending: state.pending.as_ref().map(|r| r.command),
        }
    }

    pub fn state(&self) -> CommandState {
        self.view(&self.lock())
    }

    /// Called only by the resource owner. Routine frame/progress updates
    /// do not invalidate a ticket; an actual control-phase change does.
    pub fn publish_phase(&self, phase: ControlPhase) -> CommandState {
        let mut state = self.lock();
        state.publish_phase(phase);
        self.view(&state)
    }

    /// A single pending request cannot be replaced or extended by repeated
    /// clicks. Stop is deliberately absent: it uses Job's immediate cancel.
    pub fn request(&self, ticket: CommandTicket, command: UiCommand) -> Result<(), &'static str> {
        self.request_at(ticket, command, Instant::now())
    }

    fn request_at(
        &self,
        ticket: CommandTicket,
        command: UiCommand,
        issued: Instant,
    ) -> Result<(), &'static str> {
        let mut state = self.lock();
        if ticket != self.view(&state).ticket {
            return Err(STALE);
        }
        if state.stopped || !state.phase.permits(command) {
            return Err(UNAVAILABLE);
        }
        if state.pending.is_some() {
            return Err(PENDING);
        }
        state.pending = Some(Request {
            ticket,
            command,
            issued,
        });
        Ok(())
    }

    /// Consume once on the worker. A delayed or stale click is discarded,
    /// never reinterpreted as an action of a later phase or a new session.
    pub fn take(&self, actual: ControlPhase) -> Option<UiCommand> {
        self.take_at(actual, Instant::now())
    }

    fn take_at(&self, actual: ControlPhase, now: Instant) -> Option<UiCommand> {
        let mut state = self.lock();
        let request = state.pending.take()?;
        if state.stopped
            || request.ticket != self.view(&state).ticket
            || state.phase != actual
            || !actual.permits(request.command)
            || now
                .checked_duration_since(request.issued)
                .is_none_or(|age| age > REQUEST_MAX_AGE)
        {
            return None;
        }
        Some(request.command)
    }

    /// Terminal for this owner. Publishing later phases cannot revive it.
    pub fn stop(&self) {
        let mut state = self.lock();
        state.publish_phase(ControlPhase::Unavailable);
        state.pending = None;
        state.stopped = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_action_requires_its_exact_phase_and_is_consumed_only_once() {
        let gate = CommandGate::new().unwrap();
        assert_eq!(gate.state().phase, ControlPhase::Unavailable);
        let phases = [
            (ControlPhase::AwaitingStart, UiCommand::Start),
            (ControlPhase::ManualReady, UiCommand::ConfirmReady),
            (ControlPhase::Playing, UiCommand::Pause),
            (ControlPhase::Paused, UiCommand::Resume),
        ];
        for (_, command) in phases {
            assert_eq!(gate.request(gate.state().ticket, command), Err(UNAVAILABLE));
        }
        for (phase, command) in phases {
            let view = gate.publish_phase(phase);
            assert!(view.enabled(command));
            for (_, other) in phases {
                if other != command {
                    assert_eq!(gate.request(view.ticket, other), Err(UNAVAILABLE));
                }
            }
            gate.request(view.ticket, command).unwrap();
            assert!(!gate.state().enabled(command));
            assert_eq!(gate.request(view.ticket, command), Err(PENDING));
            assert_eq!(gate.take(phase), Some(command));
            assert_eq!(gate.take(phase), None);
        }
    }

    #[test]
    fn old_job_or_phase_tickets_cannot_start_or_resume_later_work() {
        let gate = CommandGate::new().unwrap();
        let next = CommandGate::new().unwrap();
        let start = gate.publish_phase(ControlPhase::AwaitingStart);
        next.publish_phase(ControlPhase::AwaitingStart);
        assert_eq!(next.request(start.ticket, UiCommand::Start), Err(STALE));
        gate.request(start.ticket, UiCommand::Start).unwrap();
        let ready = gate.publish_phase(ControlPhase::ManualReady);
        assert_eq!(gate.take(ControlPhase::ManualReady), None);
        assert_eq!(
            gate.request(start.ticket, UiCommand::ConfirmReady),
            Err(STALE)
        );
        assert_eq!(
            gate.request(ready.ticket, UiCommand::Start),
            Err(UNAVAILABLE)
        );
        let play = gate.publish_phase(ControlPhase::Playing);
        gate.request(play.ticket, UiCommand::Pause).unwrap();
        gate.publish_phase(ControlPhase::Paused);
        gate.publish_phase(ControlPhase::Playing);
        assert_eq!(gate.take(ControlPhase::Playing), None);
        assert_eq!(gate.request(play.ticket, UiCommand::Pause), Err(STALE));
    }

    #[test]
    fn seeking_blocks_resume_and_old_pause_tickets_even_when_it_finishes_immediately() {
        let gate = CommandGate::new().unwrap();
        let paused = gate.publish_phase(ControlPhase::Paused);
        gate.request(paused.ticket, UiCommand::SeekForward).unwrap();
        assert_eq!(
            gate.take(ControlPhase::Paused),
            Some(UiCommand::SeekForward)
        );
        let pending = gate.publish_phase(ControlPhase::Seeking);
        for command in [
            UiCommand::Resume,
            UiCommand::SeekBackward,
            UiCommand::SeekForward,
        ] {
            assert_eq!(gate.request(pending.ticket, command), Err(UNAVAILABLE));
        }
        let ready = gate.publish_phase(ControlPhase::Paused);
        assert_ne!(ready.ticket, paused.ticket);
        assert_eq!(gate.request(paused.ticket, UiCommand::Resume), Err(STALE));
        gate.request(ready.ticket, UiCommand::SeekBackward).unwrap();
        gate.stop();
        assert_eq!(gate.take(ControlPhase::Paused), None);
        assert_eq!(
            gate.publish_phase(ControlPhase::Paused).phase,
            ControlPhase::Unavailable
        );
    }

    #[test]
    fn deadline_is_bounded_and_repeated_requests_do_not_extend_it() {
        let gate = CommandGate::new().unwrap();
        let view = gate.publish_phase(ControlPhase::AwaitingStart);
        let begin = Instant::now();
        gate.request_at(view.ticket, UiCommand::Start, begin)
            .unwrap();
        assert_eq!(
            gate.request_at(view.ticket, UiCommand::Start, begin + REQUEST_MAX_AGE),
            Err(PENDING)
        );
        assert_eq!(
            gate.take_at(ControlPhase::AwaitingStart, begin + REQUEST_MAX_AGE),
            Some(UiCommand::Start)
        );
        gate.request_at(view.ticket, UiCommand::Start, begin)
            .unwrap();
        assert_eq!(
            gate.take_at(
                ControlPhase::AwaitingStart,
                begin + REQUEST_MAX_AGE + Duration::from_nanos(1)
            ),
            None
        );
        assert!(gate.state().pending.is_none());
    }

    #[test]
    fn real_phase_mismatch_and_stop_discard_pending_commands_permanently() {
        let gate = CommandGate::new().unwrap();
        let start = gate.publish_phase(ControlPhase::AwaitingStart);
        gate.request(start.ticket, UiCommand::Start).unwrap();
        assert_eq!(gate.take(ControlPhase::ManualReady), None);
        gate.request(start.ticket, UiCommand::Start).unwrap();
        gate.stop();
        assert_eq!(gate.take(ControlPhase::AwaitingStart), None);
        let after = gate.publish_phase(ControlPhase::AwaitingStart);
        assert_eq!(after.phase, ControlPhase::Unavailable);
        assert_ne!(after.ticket, start.ticket);
        assert_eq!(
            gate.request(after.ticket, UiCommand::Start),
            Err(UNAVAILABLE)
        );
    }

    #[test]
    fn unchanged_phase_preserves_ticket_and_exhaustion_never_wraps() {
        let gate = CommandGate::new().unwrap();
        let play = gate.publish_phase(ControlPhase::Playing);
        gate.request(play.ticket, UiCommand::Pause).unwrap();
        assert_eq!(
            gate.publish_phase(ControlPhase::Playing).ticket,
            play.ticket
        );
        assert_eq!(gate.take(ControlPhase::Playing), Some(UiCommand::Pause));
        gate.lock().revision = u64::MAX;
        let exhausted = gate.publish_phase(ControlPhase::Paused);
        assert_eq!(exhausted.phase, ControlPhase::Unavailable);
        assert!(gate.request(exhausted.ticket, UiCommand::Resume).is_err());
        let counter = AtomicU64::new(u64::MAX - 1);
        assert_eq!(next_nonce(&counter), Ok(u64::MAX - 1));
        assert!(next_nonce(&counter).is_err());
        assert_eq!(counter.load(Ordering::Relaxed), u64::MAX);
    }
}
