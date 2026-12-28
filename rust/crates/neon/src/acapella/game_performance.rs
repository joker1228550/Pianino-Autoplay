//! Whole-song Game Assist coordinator. Preparation freezes the exact Session
//! and either one program plan or every safe phrase variant before input is armed. The native
//! implementation runs beside the child-owned observer/output/lease; decoded
//! parent capture packets cannot enter this owner.
//!
//! Every scheduler observation drains the actual Source and scores its full
//! validated batch first. Output uses exact typed receipts and the same
//! observer-origin clock. Completion requires both scheduler EOF and the
//! scorer's late-window frontier, followed by the native owner's clean final
//! receipt. Pause/seek are deliberately absent: they require a new epoch.

use super::{
    assist_input::{CapturedEdge, InputError, QUEUE_CAPACITY, Watermark},
    game_session::{self, Context, GameScoreOwner, Phase},
    input::{
        Edge,
        game_accepted::DeliveryFact,
        game_final::{EndReason, FinalReceipt},
        game_wire::{Command, Identity, Pending, Reply, Request, TransportStatus},
    },
    scheduler::{AdaptiveSchedule, Driver, KeyPlan, TimedEdge, TimingStats},
    voice_key::PhysicalKey,
};
use pianino_assist::majestic::Layout;
use pianino_midi::Song;
use pianino_preview::{
    RATE,
    practice::{PreparedGameFixed, Session},
};
use std::{
    cell::RefCell,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

pub mod payload;

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::ClockObservation;
#[cfg(windows)]
pub use native::Native;

const CLEANUP_NS: u64 = 2_000_000_000;
const START_WAIT_NS: u64 = 100_000_000;

/// Bounded measurements only. These clocks never advance the source or
/// change a scheduler deadline; the producer watermark remains authoritative.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WorkObservation {
    pub observations: u64,
    pub max_observe_ns: u64,
    pub max_capture_drain_ns: u64,
    pub max_score_ns: u64,
    pub max_emit_ns: u64,
    pub max_plan_work_ns: u64,
    pub last_plan_work_ns: u64,
    pub replacements: u64,
}

fn work_ns(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub document: u64,
    pub timing: (f64, u64),
    pub source_lead_ms: u16,
    pub max_late_ms: u16,
}

pub struct Rejected {
    pub error: String,
    pub session: Session,
    pub song: Arc<Song>,
    /// Present only if ARM occurred. This is the original native receipt,
    /// including unresolved output or a failed durable cleanup write.
    pub cleanup: Option<FinalReceipt>,
}

impl std::fmt::Debug for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rejected")
            .field("error", &self.error)
            .field("cleanup", &self.cleanup)
            .finish()
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub struct Prepared {
    settings: Settings,
    layout: Layout,
    session: Session,
    song: Arc<Song>,
    fixed: PreparedGameFixed,
    driver: Driver,
    events: Vec<TimedEdge>,
    adaptive: Option<AdaptiveSchedule>,
}

impl Prepared {
    /// No target is opened, no profile is written and no input is sent.
    /// A rejected plan returns the caller's unmodified take and source.
    pub fn new(
        session: Session,
        song: Arc<Song>,
        layout: &Layout,
        settings: Settings,
        stop: &AtomicBool,
    ) -> Result<Self, Box<Rejected>> {
        let preparation = (|| {
            if settings.document == 0 {
                return Err("Не выбрана исходная композиция игрового Assist.");
            }
            let fixed = if session.fixed_song() {
                session.prepare_game_fixed_virtual(&song, layout, settings.timing, stop)?
            } else {
                session.prepare_game_adaptive_virtual(&song, layout, settings.timing, stop)?
            };
            let adaptive = fixed
                .is_adaptive()
                .then(|| AdaptiveSchedule::new(&fixed, settings.source_lead_ms, stop))
                .transpose()?;
            let plan = match &adaptive {
                Some(adaptive) => adaptive.initial(stop)?,
                None => KeyPlan::prepare_fixed_game_session(&fixed, settings.source_lead_ms, stop)?,
            };
            let mut events = Vec::new();
            events
                .try_reserve_exact(
                    adaptive
                        .as_ref()
                        .map_or(plan.events().len(), AdaptiveSchedule::maximum_edges),
                )
                .map_err(|_| "Недостаточно памяти для точного плана игрового Assist.")?;
            events.extend_from_slice(plan.events());
            let driver = plan.driver(settings.max_late_ms)?;
            Ok((fixed, driver, events, adaptive))
        })();
        match preparation {
            Ok((fixed, driver, events, adaptive)) => Ok(Self {
                settings,
                layout: *layout,
                session,
                song,
                fixed,
                driver,
                events,
                adaptive,
            }),
            Err(error) => Err(Box::new(Rejected {
                error: error.into(),
                session,
                song,
                cleanup: None,
            })),
        }
    }

    pub fn document(&self) -> u64 {
        self.settings.document
    }

    pub fn program_edges(&self) -> usize {
        self.driver.stats().total
    }

    pub fn maximum_program_edges(&self) -> usize {
        self.adaptive
            .as_ref()
            .map_or(self.program_edges(), AdaptiveSchedule::maximum_edges)
    }

    pub fn recover(self) -> (Session, Arc<Song>) {
        (self.session, self.song)
    }
}

/// Product result retained after native cleanup. A completed review never
/// upgrades hardware/game acceptance or a failed durable lease to success.
pub struct Closed {
    pub take: game_session::Closed,
    pub output: FinalReceipt,
    pub scheduler: TimingStats,
    pub failure: Option<String>,
}

// This boundary is intentionally private. Production has only the native
// child Owner implementation. Test fixtures use the same Endpoint and real
// scoring/scheduler without manufacturing production capture provenance.
#[cfg_attr(not(windows), allow(dead_code))]
trait Boundary {
    fn ready(&self) -> Watermark;
    fn elapsed_ns(&self) -> Result<u64, String>;
    fn drain(&mut self, edges: &mut Vec<CapturedEdge>) -> Result<Watermark, String>;
    fn apply(&mut self, request: Request) -> Result<Reply, String>;
    fn terminal(&mut self, reason: EndReason, deadline_ns: u64) -> FinalReceipt;
}

#[cfg_attr(not(windows), allow(dead_code))]
struct Running<B: Boundary> {
    boundary: B,
    score: GameScoreOwner,
    driver: Driver,
    start_at_ns: u64,
    sequence: u64,
    watermark_ns: u64,
    last_clock_ns: u64,
    failure: Option<String>,
    edges: Vec<CapturedEdge>,
    events: Vec<TimedEdge>,
    max_late_ns: u64,
    adaptive: Option<AdaptiveSchedule>,
    work: WorkObservation,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl<B: Boundary> Running<B> {
    fn arm(prepared: Prepared, mut boundary: B) -> Result<Self, Box<Rejected>> {
        let ready = boundary.ready();
        let settings = prepared.settings;
        let admission = (|| {
            let context = Context::new(settings.document, ready.token().session())
                .map_err(|error| error.to_string())?;
            let now = boundary.elapsed_ns()?;
            if now < ready.through_ns() {
                return Err("Часы игрового владельца изменились до старта.".into());
            }
            let start_at_ns = now
                .checked_add(START_WAIT_NS)
                .ok_or("Игровые часы вышли за допустимый диапазон.")?;
            Ok((context, now, start_at_ns))
        })();
        let (context, now, start_at_ns) = match admission {
            Ok(value) => value,
            Err(error) => {
                let cleanup = terminal(&mut boundary, EndReason::Fault);
                return Err(Box::new(Rejected {
                    error,
                    session: prepared.session,
                    song: prepared.song,
                    cleanup: Some(cleanup),
                }));
            }
        };
        let score = GameScoreOwner::admit(game_session::Admission {
            context,
            session: prepared.session,
            song: prepared.song,
            prepared: prepared.fixed,
            timeline: prepared.driver.timeline(),
            effective_timing: settings.timing,
            ready,
            initial_edges: Vec::new(),
            start_at_ns,
        });
        let score = match score {
            Ok(score) => score,
            Err(rejected) => {
                let error = rejected.error().to_string();
                let (session, song) = rejected.recover();
                let cleanup = terminal(&mut boundary, EndReason::Fault);
                return Err(Box::new(Rejected {
                    error,
                    session,
                    song,
                    cleanup: Some(cleanup),
                }));
            }
        };
        Ok(Self {
            boundary,
            score,
            driver: prepared.driver,
            start_at_ns,
            sequence: 0,
            watermark_ns: ready.through_ns(),
            last_clock_ns: now,
            failure: None,
            edges: Vec::with_capacity(QUEUE_CAPACITY + 1),
            events: prepared.events,
            max_late_ns: u64::from(settings.max_late_ms) * 1_000_000,
            adaptive: prepared.adaptive,
            work: WorkObservation::default(),
        })
    }

    fn context(&self) -> Context {
        self.score.context()
    }

    fn poll(&mut self, current: Context) -> Result<bool, String> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if self.adaptive.is_some() {
            let result = self.poll_adaptive(current);
            if let Err(error) = &result {
                self.failure.get_or_insert_with(|| error.clone());
                self.score.interrupt(game_session::Error::OutputFault);
            }
            return result;
        }
        let duration = self.driver.duration();
        let sampler = RefCell::new(Sampler {
            boundary: &mut self.boundary,
            score: &mut self.score,
            current,
            start_at_ns: self.start_at_ns,
            duration,
            sequence: &mut self.sequence,
            watermark_ns: &mut self.watermark_ns,
            last_clock_ns: &mut self.last_clock_ns,
            failure: &mut self.failure,
            edges: &mut self.edges,
            events: &self.events,
            max_late_ns: self.max_late_ns,
            work: &mut self.work,
        });
        let result: Result<bool, String> = (|| {
            // During the explicit future-start wait, source time is negative.
            // Never expose clamped frame zero to a driver with an edge at zero.
            sampler.borrow_mut().observe()?;
            if *sampler.borrow().watermark_ns < self.start_at_ns {
                return Ok(false);
            }
            self.driver.advance_clocked(
                || sampler.borrow_mut().observe(),
                || sampler.borrow_mut().physical_ms(),
                |key, edge| sampler.borrow_mut().emit(key, edge),
            )?;
            // A positive receipt may have consumed time and capture events.
            // Drain again before considering ordinary musical completion.
            sampler.borrow_mut().observe()?;
            Ok(self.driver.finished()
                && sampler.borrow().score.phase() == Phase::AwaitingOutputClosure)
        })();
        if let Err(error) = &result {
            let mut sampler = sampler.borrow_mut();
            sampler.failure.get_or_insert_with(|| error.clone());
            sampler.score.interrupt(game_session::Error::OutputFault);
        }
        result
    }

    fn poll_adaptive(&mut self, current: Context) -> Result<bool, String> {
        let duration = self.driver.duration();
        for index in 0..=256 {
            let frame = Sampler {
                boundary: &mut self.boundary,
                score: &mut self.score,
                current,
                start_at_ns: self.start_at_ns,
                duration,
                sequence: &mut self.sequence,
                watermark_ns: &mut self.watermark_ns,
                last_clock_ns: &mut self.last_clock_ns,
                failure: &mut self.failure,
                edges: &mut self.edges,
                events: &self.events,
                max_late_ns: self.max_late_ns,
                work: &mut self.work,
            }
            .observe()?;
            if self.watermark_ns < self.start_at_ns {
                return Ok(false);
            }
            let levels = self
                .score
                .session()
                .game_phrase_levels()
                .ok_or("Пропала адаптивная игровая партия.")?;
            let adaptive = self
                .adaptive
                .as_mut()
                .ok_or("Пропала подготовка игровой партии.")?;
            let plan_started = Instant::now();
            let replacement = (|| -> Result<bool, String> {
                if let Some(plan) = adaptive.replacement(
                    levels,
                    self.score.session().game_frozen_until_frame(),
                    &AtomicBool::new(false),
                )? {
                    if self.events.capacity() < plan.events().len() {
                        return Err("Превышен заранее подготовленный объём игровой партии.".into());
                    }
                    self.events.clear();
                    self.events.extend_from_slice(plan.events());
                    let reusable = self.driver.replace_future_game_plan(plan, frame)?;
                    adaptive.commit(levels, reusable);
                    return Ok(true);
                }
                Ok(false)
            })();
            self.work.last_plan_work_ns = work_ns(plan_started);
            self.work.max_plan_work_ns =
                self.work.max_plan_work_ns.max(self.work.last_plan_work_ns);
            if replacement? {
                self.work.replacements = self.work.replacements.saturating_add(1);
            }
            // The scorer and sender now own the same admitted suffix. No
            // second advance can revise it between this watermark and edge.
            if index == 256 {
                return if self.driver.game_event_due(frame) {
                    Err("Превышено число игровых событий за один проход.".into())
                } else {
                    Ok(
                        self.driver.finished()
                            && self.score.phase() == Phase::AwaitingOutputClosure,
                    )
                };
            }
            let sampler = RefCell::new(Sampler {
                boundary: &mut self.boundary,
                score: &mut self.score,
                current,
                start_at_ns: self.start_at_ns,
                duration,
                sequence: &mut self.sequence,
                watermark_ns: &mut self.watermark_ns,
                last_clock_ns: &mut self.last_clock_ns,
                failure: &mut self.failure,
                edges: &mut self.edges,
                events: &self.events,
                max_late_ns: self.max_late_ns,
                work: &mut self.work,
            });
            if !self.driver.advance_game_edge(
                frame,
                || sampler.borrow_mut().physical_ms(),
                |key, edge| sampler.borrow_mut().emit(key, edge),
            )? {
                return Ok(self.driver.finished()
                    && sampler.borrow().score.phase() == Phase::AwaitingOutputClosure);
            }
        }
        unreachable!("bounded game dispatch")
    }

    fn close(mut self, current: Context, requested: EndReason) -> Closed {
        let reason = if requested == EndReason::Normal {
            if self.failure.is_none()
                && self.driver.finished()
                && self.score.phase() == Phase::AwaitingOutputClosure
                && current == self.context()
            {
                EndReason::Normal
            } else {
                self.failure.get_or_insert_with(|| {
                    "Игровой Assist не завершил все события и окно оценки.".into()
                });
                self.score
                    .interrupt(game_session::Error::PrematureCompletion);
                EndReason::Fault
            }
        } else if self.failure.is_some() {
            EndReason::Fault
        } else {
            requested
        };
        let output = terminal(&mut self.boundary, reason);
        let take = self.score.close(current, &output);
        Closed {
            take,
            output,
            scheduler: self.driver.stats(),
            failure: self.failure,
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn terminal(boundary: &mut impl Boundary, reason: EndReason) -> FinalReceipt {
    let deadline = boundary
        .elapsed_ns()
        .unwrap_or(u64::MAX)
        .saturating_add(CLEANUP_NS);
    boundary.terminal(reason, deadline)
}

#[cfg_attr(not(windows), allow(dead_code))]
struct Sampler<'a, B: Boundary> {
    boundary: &'a mut B,
    score: &'a mut GameScoreOwner,
    current: Context,
    start_at_ns: u64,
    duration: u64,
    sequence: &'a mut u64,
    watermark_ns: &'a mut u64,
    last_clock_ns: &'a mut u64,
    failure: &'a mut Option<String>,
    edges: &'a mut Vec<CapturedEdge>,
    events: &'a [TimedEdge],
    max_late_ns: u64,
    work: &'a mut WorkObservation,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl<B: Boundary> Sampler<'_, B> {
    fn active(&self) -> Result<(), String> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if self.current != self.score.context() {
            return Err(game_session::Error::ContextChanged.to_string());
        }
        Ok(())
    }

    fn now_ns(&mut self) -> Result<u64, String> {
        self.active()?;
        let now = self.boundary.elapsed_ns()?;
        if now < *self.last_clock_ns || now < *self.watermark_ns {
            return Err(InputError::ClockReversed.to_string());
        }
        *self.last_clock_ns = now;
        Ok(now)
    }

    fn observe(&mut self) -> Result<u64, String> {
        let started = Instant::now();
        let result = self.observe_inner();
        self.work.observations = self.work.observations.saturating_add(1);
        self.work.max_observe_ns = self.work.max_observe_ns.max(work_ns(started));
        result
    }

    fn observe_inner(&mut self) -> Result<u64, String> {
        self.active()?;
        let started = Instant::now();
        let watermark = self.boundary.drain(self.edges);
        self.work.max_capture_drain_ns = self.work.max_capture_drain_ns.max(work_ns(started));
        let watermark = watermark?;
        let started = Instant::now();
        let scored = self
            .score
            .observe(self.current, self.edges, watermark)
            .map_err(|error| error.to_string());
        self.work.max_score_ns = self.work.max_score_ns.max(work_ns(started));
        scored?;
        *self.watermark_ns = watermark.through_ns();
        // Drain's watermark and native elapsed use the same observer origin.
        // No frame is advanced from a parent clock or receipt timestamp.
        self.now_ns()?;
        let elapsed = watermark.through_ns().saturating_sub(self.start_at_ns);
        Ok(
            ((u128::from(elapsed) * u128::from(RATE) / 1_000_000_000)
                .min(u128::from(self.duration))) as u64,
        )
    }

    fn physical_ms(&mut self) -> u64 {
        match self.now_ns() {
            Ok(now) => now / 1_000_000,
            Err(error) => {
                self.failure.get_or_insert(error);
                u64::MAX
            }
        }
    }

    fn emit(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        let started = Instant::now();
        let result = self.emit_inner(key, edge);
        self.work.max_emit_ns = self.work.max_emit_ns.max(work_ns(started));
        result
    }

    fn emit_inner(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        self.active()?;
        self.now_ns()?;
        // There are no seek/restore commands in this owner. Each output must
        // be the next exact frozen program edge, with an absolute deadline
        // from that musical event, never a renewed allowance from now.
        let event = self
            .events
            .get(*self.sequence as usize)
            .ok_or("Игровое событие не входит в подготовленную партию.")?;
        if u16::from(event.code) != key.0 || event.down != (edge == Edge::Down) {
            return Err("Игровое событие не совпало с подготовленной партией.".into());
        }
        let event_ns =
            u64::try_from((u128::from(event.frame) * 1_000_000_000).div_ceil(u128::from(RATE)))
                .map_err(|_| "Переполнение срока игрового события.")?;
        let deadline = self
            .start_at_ns
            .checked_add(event_ns)
            .and_then(|at| at.checked_add(self.max_late_ns))
            .ok_or("Переполнение срока игрового события.")?;
        let next = self
            .sequence
            .checked_add(1)
            .ok_or("Слишком много игровых событий.")?;
        let request = Request::new(
            Identity::from_token(self.score.token()),
            next,
            Command::Edge(key, edge),
            deadline,
        )
        .map_err(|error| format!("Не удалось подготовить игровое событие: {error:?}."))?;
        *self.sequence = next;
        let reply = self.boundary.apply(request)?;
        let reply = Pending::new(request)
            .accept(reply)
            .map_err(|error| format!("Игровое подтверждение не совпало: {error:?}."))?
            .reply();
        let Reply::Edge(reply) = reply else {
            return Err("Нет подтверждения конкретной игровой клавиши.".into());
        };
        let state = reply.snapshot();
        if reply.delivery() != DeliveryFact::Accepted
            || reply.result().is_err()
            || state.boundary().is_err()
            || state.terminal()
            || state.transport() != TransportStatus::Current
        {
            return Err(format!(
                concat!(
                    "Игровая клавиша не подтверждена: edge={}, delivery={:?}, ",
                    "result={:?}, boundary={:?}, terminal={}, transport={:?}."
                ),
                next,
                reply.delivery(),
                reply.result(),
                state.boundary(),
                state.terminal(),
                state.transport(),
            ));
        }
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod native_tests;
#[cfg(test)]
mod tests;
