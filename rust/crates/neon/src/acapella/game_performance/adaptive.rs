//! Child-owned adaptive execution core. The fixed payload, wire and ordinary
//! UI remain separate. Only this owner can couple the actual scorer's future
//! assignment with the program Driver and its exact delivery ledger.
use super::*;
use crate::acapella::game_session::adaptive::{self, AdaptiveScoreOwner};
use pianino_assist::Level;
use pianino_preview::practice::PreparedGameAdaptive;

const MAX_PHRASES: usize = 256;
const CHANGED: &str = "Адаптивная игровая партия изменилась в уже зафиксированной области.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhraseCommit {
    pub phrase: u16,
    pub level: Level,
    /// None is the initial preparation commitment, never a fabricated frame.
    pub observed_source_frame: Option<i64>,
    pub frozen_through_source_frame: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentRevision {
    pub observed_source_frame: i64,
    pub frozen_through_source_frame: u64,
    /// Exact Session-owned state after this capture observation. This is not
    /// a parent instruction and contains no manufactured phrase result.
    pub levels: Vec<Level>,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub struct Prepared {
    settings: Settings,
    layout: Layout,
    session: Session,
    song: Arc<Song>,
    adaptive: PreparedGameAdaptive,
    driver: Driver,
    events: Vec<TimedEdge>,
    levels: Vec<Level>,
    commits: Vec<Option<PhraseCommit>>,
    revisions: Vec<AssignmentRevision>,
}

impl Prepared {
    pub fn new(
        session: Session,
        song: Arc<Song>,
        layout: &Layout,
        settings: Settings,
        lookahead_ms: u32,
        stop: &AtomicBool,
    ) -> Result<Self, Box<Rejected>> {
        let preparation = (|| {
            if settings.document == 0 {
                return Err("Не выбрана исходная композиция игрового Assist.");
            }
            let adaptive = session.prepare_game_adaptive_virtual(
                &song,
                layout,
                settings.timing,
                lookahead_ms,
                stop,
            )?;
            let count = adaptive.plan().phrase_count();
            if count == 0 || count > MAX_PHRASES {
                return Err(CHANGED);
            }
            let levels = adaptive.phrase_levels(&session)?.to_vec();
            let plan = KeyPlan::prepare_adaptive_game_session(
                &adaptive,
                &levels,
                settings.source_lead_ms,
                stop,
            )?;
            let mut events = Vec::new();
            events
                .try_reserve_exact(plan.events().len())
                .map_err(|_| CHANGED)?;
            events.extend_from_slice(plan.events());
            let driver = plan.driver(settings.max_late_ms)?;
            let commits = vec![None; count];
            let mut revisions = Vec::new();
            revisions
                .try_reserve_exact(MAX_PHRASES)
                .map_err(|_| CHANGED)?;
            Ok((adaptive, driver, events, levels, commits, revisions))
        })();
        match preparation {
            Ok((adaptive, driver, events, levels, commits, revisions)) => Ok(Self {
                settings,
                layout: *layout,
                session,
                song,
                adaptive,
                driver,
                events,
                levels,
                commits,
                revisions,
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
    pub fn plan(&self) -> &PreparedGameAdaptive {
        &self.adaptive
    }
    pub fn recover(self) -> (Session, Arc<Song>) {
        (self.session, self.song)
    }
}

/// Deliberately distinct from the fixed coordinator's Closed. Current G9F3
/// cannot consume this value or mark its realized plan as GameFixed. The
/// future adaptive wire/archive layer must bind the full variant envelope.
pub struct Closed {
    pub take: game_session::Closed,
    pub output: FinalReceipt,
    pub scheduler: TimingStats,
    pub failure: Option<String>,
    pub commits: Vec<PhraseCommit>,
    pub revisions: Vec<AssignmentRevision>,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) struct Running<B: Boundary> {
    boundary: B,
    score: AdaptiveScoreOwner,
    driver: Driver,
    start_at_ns: u64,
    sequence: u64,
    watermark_ns: u64,
    last_clock_ns: u64,
    failure: Option<String>,
    edges: Vec<CapturedEdge>,
    events: Vec<TimedEdge>,
    levels: Vec<Level>,
    commits: Vec<Option<PhraseCommit>>,
    revisions: Vec<AssignmentRevision>,
    pending_cut: Option<u64>,
    source_lead_ms: u16,
    max_late_ns: u64,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl<B: Boundary> Running<B> {
    pub(super) fn arm(prepared: Prepared, mut boundary: B) -> Result<Self, Box<Rejected>> {
        let ready = boundary.ready();
        let settings = prepared.settings;
        let admission = (|| {
            let context = Context::new(settings.document, ready.token().session())
                .map_err(|error| error.to_string())?;
            let now = boundary.elapsed_ns()?;
            if now < ready.through_ns() {
                return Err("Часы игрового владельца изменились до старта.".into());
            }
            let start = now
                .checked_add(START_WAIT_NS)
                .ok_or("Игровые часы вышли за допустимый диапазон.")?;
            Ok((context, now, start))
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
        let score = AdaptiveScoreOwner::admit(adaptive::Admission {
            context,
            session: prepared.session,
            song: prepared.song,
            prepared: prepared.adaptive,
            timeline: prepared.driver.timeline(),
            effective_timing: settings.timing,
            ready,
            initial_edges: Vec::new(),
            start_at_ns,
        });
        let score = match score {
            Ok(value) => value,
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
        let mut run = Self {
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
            levels: prepared.levels,
            commits: prepared.commits,
            revisions: prepared.revisions,
            pending_cut: None,
            source_lead_ms: settings.source_lead_ms,
            max_late_ns: u64::from(settings.max_late_ms) * 1_000_000,
        };
        let initial = (u64::from(run.score.prepared().plan().commit_ahead_ms()) * u64::from(RATE))
            .div_ceil(1000);
        run.commit_visible(initial, None);
        Ok(run)
    }

    pub(super) fn context(&self) -> Context {
        self.score.context()
    }
    pub(super) fn session(&self) -> &Session {
        self.score.session()
    }

    fn commit_visible(&mut self, frozen: u64, observed: Option<i64>) {
        for (index, slot) in self.commits.iter_mut().enumerate() {
            if slot.is_none()
                && self
                    .score
                    .prepared()
                    .phrase_start_frame(index)
                    .is_some_and(|start| start <= frozen)
            {
                *slot = Some(PhraseCommit {
                    phrase: index as u16,
                    level: self.levels[index],
                    observed_source_frame: observed,
                    frozen_through_source_frame: frozen,
                });
            }
        }
    }

    fn synchronize(&mut self) -> Result<(), String> {
        let levels = self.score.prepared().phrase_levels(self.score.session())?;
        if levels != self.levels {
            if self.revisions.len() == MAX_PHRASES
                || self
                    .commits
                    .iter()
                    .zip(levels)
                    .any(|(commit, &level)| commit.is_some_and(|commit| commit.level != level))
            {
                return Err(CHANGED.into());
            }
            let mut next = Vec::new();
            next.try_reserve_exact(levels.len()).map_err(|_| CHANGED)?;
            next.extend_from_slice(levels);
            let observed = self
                .score
                .session()
                .committed_source_frame()
                .filter(|&frame| frame >= 0)
                .ok_or(CHANGED)?;
            let candidate = KeyPlan::prepare_adaptive_game_session(
                self.score.prepared(),
                &next,
                self.source_lead_ms,
                &AtomicBool::new(false),
            )?;
            let mut events = Vec::new();
            events
                .try_reserve_exact(candidate.events().len())
                .map_err(|_| CHANGED)?;
            events.extend_from_slice(candidate.events());
            let frozen = self.score.frozen_through();
            let protected = self
                .driver
                .timeline()
                .midi_start()
                .checked_add(frozen)
                .ok_or(CHANGED)?;
            let mut revision_levels = Vec::new();
            revision_levels
                .try_reserve_exact(next.len())
                .map_err(|_| CHANGED)?;
            revision_levels.extend_from_slice(&next);
            let revision = AssignmentRevision {
                observed_source_frame: observed,
                frozen_through_source_frame: frozen,
                levels: revision_levels,
            };
            // Every fallible construction precedes the single Driver swap.
            // The exact receipt ledger is then replaced infallibly alongside
            // the selected levels; all already sent sequence numbers remain.
            self.driver.replace_future(candidate, protected)?;
            self.events = events;
            self.levels = next;
            self.revisions.push(revision);
        }
        self.pending_cut = None;
        self.commit_visible(
            self.score.frozen_through(),
            self.score.session().committed_source_frame(),
        );
        Ok(())
    }

    fn sampler(&mut self, current: Context) -> Sampler<'_, B> {
        let duration = self.driver.duration();
        Sampler {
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
            levels: &self.levels,
            pending_cut: &mut self.pending_cut,
            source_origin: self.driver.timeline().midi_start(),
            max_late_ns: self.max_late_ns,
        }
    }

    pub(super) fn poll(&mut self, current: Context) -> Result<bool, String> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let result: Result<bool, String> = (|| {
            self.sampler(current).observe()?;
            self.synchronize()?;
            if self.watermark_ns < self.start_at_ns {
                return Ok(false);
            }
            {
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
                    levels: &self.levels,
                    pending_cut: &mut self.pending_cut,
                    source_origin: self.driver.timeline().midi_start(),
                    max_late_ns: self.max_late_ns,
                });
                self.driver.advance_clocked(
                    || sampler.borrow_mut().observe(),
                    || sampler.borrow_mut().physical_ms(),
                    |key, edge| sampler.borrow_mut().emit(key, edge),
                )?;
            }
            self.synchronize()?;
            self.sampler(current).observe()?;
            self.synchronize()?;
            Ok(self.driver.finished() && self.score.phase() == Phase::AwaitingOutputClosure)
        })();
        if let Err(error) = &result {
            self.failure.get_or_insert_with(|| error.clone());
            self.score.interrupt(game_session::Error::OutputFault);
        }
        result
    }

    pub(super) fn close(mut self, current: Context, requested: EndReason) -> Closed {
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
            commits: self.commits.into_iter().flatten().collect(),
            revisions: self.revisions,
        }
    }
}

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::Native;

/// Exercise the exact capture callback and dispatch guard with an actual
/// Session change before the outer coordinator has committed its suffix.
#[cfg(test)]
pub(super) fn probe_uncommitted_dispatch<B: Boundary>(run: &mut Running<B>) -> Result<(), String> {
    let context = run.context();
    run.sampler(context).observe()?;
    let cut = run
        .pending_cut
        .ok_or("test did not produce a pending adaptive change")?;
    let event = *run.events.get(run.sequence as usize).ok_or(CHANGED)?;
    assert!(
        event.frame >= cut,
        "fixture must probe the mutable next program edge"
    );
    run.sampler(context).emit(
        PhysicalKey(u16::from(event.code)),
        if event.down { Edge::Down } else { Edge::Up },
    )
}

#[cfg_attr(not(windows), allow(dead_code))]
struct Sampler<'a, B: Boundary> {
    boundary: &'a mut B,
    score: &'a mut AdaptiveScoreOwner,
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
    levels: &'a [Level],
    pending_cut: &'a mut Option<u64>,
    source_origin: u64,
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
        self.active()?;
        let watermark = self.boundary.drain(self.edges)?;
        let changed = self
            .score
            .observe(self.current, self.edges, watermark)
            .map_err(|error| error.to_string())?;
        if changed {
            let levels = self.score.prepared().phrase_levels(self.score.session())?;
            if let Some(first) = levels
                .iter()
                .zip(self.levels)
                .position(|(new, old)| new != old)
            {
                let start = self
                    .score
                    .prepared()
                    .phrase_start_frame(first)
                    .ok_or(CHANGED)?;
                let lead = (8 * u64::from(RATE)).div_ceil(1000);
                let cut = self
                    .source_origin
                    .checked_add(start.saturating_sub(lead))
                    .ok_or(CHANGED)?;
                *self.pending_cut = Some(self.pending_cut.map_or(cut, |old| old.min(cut)));
            }
        }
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
        self.active()?;
        self.now_ns()?;
        // There are no seek/restore commands in this owner. Each output must
        // be the next exact committed program edge, with an absolute deadline
        // from that musical event, never a renewed allowance from now.
        let event = self
            .events
            .get(*self.sequence as usize)
            .ok_or("Игровое событие не входит в подготовленную партию.")?;
        // A change discovered during a clocked dispatch may be staged until
        // that dispatch returns. Never emit an edge from its mutable suffix.
        if self.pending_cut.is_some_and(|cut| event.frame >= cut) {
            return Err("Адаптивная смена не зафиксирована до срока игрового события.".into());
        }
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
