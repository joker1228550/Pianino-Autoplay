//! Same-child fixed Game scoring owner. The retained native Source supplies
//! every capture timestamp and watermark; no parent wall clock enters this
//! module. It neither opens a target nor emits output or enables a UI route.
//! The native coordinator still owns the scheduler and its failure policy.
//!
//! A matching terminal receipt proves only output cleanup. Natural scoring
//! also needs a healthy capture clock strictly past the complete source,
//! program tail and last Human scoring window. Interruption snapshots are
//! captured before Session::cancel clears the optional detailed journal.
use super::{
    assist_input::{CapturedEdge, Token, Watermark},
    audio::Timeline,
    game_clock::{self, GameClock, Position},
    input::game_final::{EndReason, FinalReceipt},
};
use pianino_midi::Song;
use pianino_preview::practice::{PreparedGameFixed, ReviewOutcome, ReviewSnapshot, Session};
use std::sync::Arc;

pub(crate) mod adaptive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    document: u64,
    generation: u64,
}

impl Context {
    pub fn new(document: u64, generation: u64) -> Result<Self, Error> {
        if document == 0 || generation == 0 {
            return Err(Error::ContextChanged);
        }
        Ok(Self {
            document,
            generation,
        })
    }
    pub fn document(self) -> u64 {
        self.document
    }
    pub fn generation(self) -> u64 {
        self.generation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Running,
    AwaitingOutputClosure,
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    ContextChanged,
    PlanChanged,
    Clock(game_clock::Error),
    Scoring(&'static str),
    InputUnavailable,
    OutputMismatch,
    OutputUnclean,
    StorageUncommitted,
    PrematureCompletion,
    OutputFault,
    Closed,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ContextChanged => f.write_str("Документ или игровой сеанс изменились."),
            Self::PlanChanged => f.write_str("Подготовленная игровая партия изменилась."),
            Self::Clock(error) => error.fmt(f),
            Self::Scoring(error) => f.write_str(error),
            Self::InputUnavailable => f.write_str("Наблюдение игрового ввода прервано."),
            Self::OutputMismatch => {
                f.write_str("Завершение относится к другому игровому владельцу.")
            }
            Self::OutputUnclean => f.write_str("Освобождение игрового вывода не подтверждено."),
            Self::StorageUncommitted => {
                f.write_str("Освобождение клавиш подтверждено, но завершение сеанса не сохранено.")
            }
            Self::PrematureCompletion => f.write_str("Игровая попытка ещё не завершила оценку."),
            Self::OutputFault => f.write_str("Игровой вывод завершён с ошибкой."),
            Self::Closed => f.write_str("Игровая оценка уже остановлена."),
        }
    }
}

impl std::error::Error for Error {}

/// The caller supplies its exact prepared Session, original song and actual
/// native first drain. A Context number alone never authenticates input.
pub struct Admission {
    pub context: Context,
    pub session: Session,
    pub song: Arc<Song>,
    pub prepared: PreparedGameFixed,
    pub timeline: Timeline,
    pub effective_timing: (f64, u64),
    pub ready: Watermark,
    pub initial_edges: Vec<CapturedEdge>,
    pub start_at_ns: u64,
}

/// A failed admission returns the original take and source intact. No
/// scoring advance, cancellation, output or history publication took place.
pub struct Rejected {
    error: Error,
    session: Session,
    song: Arc<Song>,
}

impl std::fmt::Debug for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rejected")
            .field("error", &self.error)
            .finish()
    }
}

impl Rejected {
    pub fn error(&self) -> &Error {
        &self.error
    }
    pub fn recover(self) -> (Session, Arc<Song>) {
        (self.session, self.song)
    }
}

pub struct Closed {
    pub context: Context,
    pub song: Arc<Song>,
    pub session: Session,
    pub snapshot: Option<ReviewSnapshot>,
    pub outcome: ReviewOutcome,
    pub error: Option<Error>,
    /// An unavailable optional archive is separate from output cleanup and
    /// the take's score. It must never be presented as a complete prefix.
    pub archive_error: Option<&'static str>,
}

pub struct GameScoreOwner {
    context: Context,
    session: Session,
    song: Arc<Song>,
    clock: GameClock,
    phase: Phase,
    first_error: Option<Error>,
}

impl GameScoreOwner {
    pub fn admit(mut request: Admission) -> Result<Self, Box<Rejected>> {
        let validation = (|| {
            if request.context.generation != request.ready.token().session() {
                return Err(Error::ContextChanged);
            }
            if !request
                .prepared
                .matches(&request.session, &request.song, request.effective_timing)
            {
                return Err(Error::PlanChanged);
            }
            GameClock::new(
                &request.prepared,
                request.timeline,
                request.ready,
                &request.initial_edges,
                request.start_at_ns,
            )
            .map_err(Error::Clock)
        })();
        let clock = match validation {
            Ok(clock) => clock,
            Err(error) => {
                return Err(Box::new(Rejected {
                    error,
                    session: request.session,
                    song: request.song,
                }));
            }
        };
        // All external/context/time checks precede this one infallible
        // confirmed-timing commit for the unchanged fresh Session.
        if let Err(error) = request.session.stage_prepared_game_timing(
            &request.prepared,
            &request.song,
            request.effective_timing,
        ) {
            return Err(Box::new(Rejected {
                error: Error::Scoring(error),
                session: request.session,
                song: request.song,
            }));
        }
        Ok(Self {
            context: request.context,
            session: request.session,
            song: request.song,
            clock,
            phase: Phase::Running,
            first_error: None,
        })
    }

    pub fn context(&self) -> Context {
        self.context
    }
    pub fn token(&self) -> Token {
        self.clock.token()
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn session(&self) -> &Session {
        &self.session
    }
    pub fn terminal_ns(&self) -> u64 {
        self.clock.terminal_ns()
    }

    pub fn interrupt(&mut self, error: Error) {
        self.first_error.get_or_insert(error);
        self.phase = Phase::Interrupted;
    }

    /// Validate the entire capture batch before scoring any prefix. Fresh
    /// Human attacks precede the same batch's watermark advancement. A bad
    /// batch permanently interrupts this owner; it is never retried.
    pub fn observe(
        &mut self,
        current: Context,
        edges: &[CapturedEdge],
        watermark: Watermark,
    ) -> Result<(), Error> {
        if self.phase == Phase::Interrupted {
            return Err(Error::Closed);
        }
        let result = self.observe_inner(current, edges, watermark);
        if let Err(error) = &result {
            self.interrupt(error.clone());
        }
        result
    }

    fn observe_inner(
        &mut self,
        current: Context,
        edges: &[CapturedEdge],
        watermark: Watermark,
    ) -> Result<(), Error> {
        if current != self.context {
            return Err(Error::ContextChanged);
        }
        let batch = self.clock.admit(edges, watermark).map_err(Error::Clock)?;
        for attack in batch.attacks() {
            match attack.position() {
                Position::BeforeSource(frame) => {
                    self.session
                        .advance_game_pre_roll(frame)
                        .map_err(Error::Scoring)?;
                    self.session
                        .press_game_pre_roll(attack.pitch(), frame)
                        .map_err(Error::Scoring)?;
                }
                Position::InSource(frame) => {
                    self.session.advance(frame, frame).map_err(Error::Scoring)?;
                    self.session
                        .press(attack.pitch(), frame)
                        .map_err(Error::Scoring)?;
                }
                Position::AfterTerminal(_) => {}
            }
        }
        match batch.frontier() {
            Position::BeforeSource(frame) => self
                .session
                .advance_game_pre_roll(frame)
                .map_err(Error::Scoring)?,
            Position::InSource(_) | Position::AfterTerminal(_) => {
                let frame = batch
                    .advance_source_frame()
                    .ok_or(Error::InputUnavailable)?;
                self.session.advance(frame, frame).map_err(Error::Scoring)?;
            }
        }
        if batch.finish_time_ready() {
            self.phase = Phase::AwaitingOutputClosure;
        }
        Ok(())
    }

    /// Consume an opaque receipt from the same native output owner. A wire
    /// State decoded by a parent is not a FinalReceipt. The caller remains
    /// responsible for declaring Normal only after its scheduler completes.
    pub fn close(mut self, current: Context, output: &FinalReceipt) -> Closed {
        let matching =
            output.generation() == self.context.generation && output.token() == self.clock.token();
        let clean =
            output.program_clean() && output.lease_clean() && output.storage_error().is_none();
        if current != self.context {
            self.interrupt(Error::ContextChanged);
        } else if !matching {
            self.interrupt(Error::OutputMismatch);
        } else if !output.program_clean() {
            self.interrupt(Error::OutputUnclean);
        } else if !output.lease_clean() || output.storage_error().is_some() {
            self.interrupt(Error::StorageUncommitted);
        } else if output.reason() == EndReason::Fault {
            self.interrupt(Error::OutputFault);
        } else if output.reason() == EndReason::Normal && self.phase != Phase::AwaitingOutputClosure
        {
            self.interrupt(Error::PrematureCompletion);
        }
        let complete = self.first_error.is_none()
            && self.phase == Phase::AwaitingOutputClosure
            && output.reason() == EndReason::Normal
            && matching
            && clean;
        let outcome = if complete {
            match self.session.finish() {
                Ok(()) => ReviewOutcome::Completed,
                Err(error) => {
                    self.interrupt(Error::Scoring(error));
                    ReviewOutcome::Interrupted
                }
            }
        } else {
            ReviewOutcome::Interrupted
        };
        // Retention failure discards the stored prefix while preserving the
        // last resolved event for live scoring. An empty Vec alone would
        // silently hide that archive failure as an untouched cancellation.
        let (snapshot, archive_error) = if self.session.last_review_event().is_none() {
            (None, None)
        } else {
            match self.session.review_snapshot(&self.song, outcome) {
                Ok(snapshot) => (Some(snapshot), None),
                Err(error) => (None, Some(error)),
            }
        };
        if outcome == ReviewOutcome::Interrupted {
            self.session.cancel();
        }
        Closed {
            context: self.context,
            song: self.song,
            session: self.session,
            snapshot,
            outcome,
            error: self.first_error,
            archive_error,
        }
    }
}

#[cfg(test)]
mod tests;
