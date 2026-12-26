//! Portable, executable adaptive game owner. No UI entry or native physical
//! observer is enabled here. The latter is a required capability, distinct
//! from Windows' logical key state. Actual output remains in InputBackend's
//! existing independent, target-bound owner and final-ACK lifecycle.
mod ingress;
#[cfg(any(windows, test))]
pub mod observer;
use super::{
    input::{Edge, InputBackend, Ledger, TargetIdentity, slot},
    operation::OperationError,
    scheduler::{DispatchHistory, Driver, KeyPlan},
    voice_key::PhysicalKey,
};
use ingress::Guarded;
pub use ingress::{
    MAX_INPUT_EVENTS, Origin, PhysicalEvent, PhysicalKeys, PhysicalObserver, PhysicalSnapshot,
};
use pianino_assist::{Level, Score, majestic::Layout};
use pianino_preview::{RATE, practice::GameAttempt};
use std::{
    cell::Cell,
    collections::VecDeque,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};

const TARGET: &str = "Игровое окно или физический наблюдатель изменились.";
const INPUT: &str = "Потеряна непрерывность физических событий; игровой Assist остановлен.";
const PHASE: &str = "Команда недоступна в текущей игровой попытке.";
const CLOCK: &str = "Часы игрового Assist остановились или пошли назад.";
const COLLISION: &str = "Физическое нажатие пересеклось с автоматической партией.";
const RELEASE: &str = "Отпустите музыкальные клавиши и модификаторы перед запуском.";
const GAP_NS: u64 = 100_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Armed,
    Playing,
    Paused,
    Cleaning,
    Closed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cleanup {
    Unconfirmed,
    PendingOwnedKeys,
    AwaitingSupervisor,
    Confirmed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Stopped,
    Failed,
}

struct Clock {
    anchor_ns: u64,
    anchor_frame: u64,
    fraction: u32,
    last_ns: u64,
    frame: u64,
    duration: u64,
    running: bool,
    observed: Rc<Cell<u64>>,
}
impl Clock {
    fn position(&self, now_ns: u64) -> Result<(u64, u32), String> {
        if !self.running {
            return Ok((self.anchor_frame, self.fraction));
        }
        let elapsed = now_ns.checked_sub(self.anchor_ns).ok_or(CLOCK)?;
        let numerator = u128::from(elapsed) * u128::from(RATE) + u128::from(self.fraction);
        let frame = u128::from(self.anchor_frame) + numerator / 1_000_000_000;
        if frame >= u128::from(self.duration) {
            Ok((self.duration, 0))
        } else {
            Ok((frame as u64, (numerator % 1_000_000_000) as u32))
        }
    }
    fn read(&mut self, now_ns: u64) -> Result<u64, String> {
        if now_ns < self.last_ns || self.running && now_ns - self.last_ns > GAP_NS {
            return Err(CLOCK.into());
        }
        self.last_ns = now_ns;
        self.observed.set(now_ns);
        self.frame = self.position(now_ns)?.0;
        Ok(self.frame)
    }
    fn start(&mut self, now_ns: u64) {
        self.anchor_ns = now_ns;
        self.last_ns = now_ns;
        self.running = true;
        self.observed.set(now_ns);
    }
    fn freeze(&mut self, request_ns: u64) -> Result<(), String> {
        let (frame, fraction) = self.position(request_ns)?;
        self.anchor_frame = frame;
        self.fraction = fraction;
        self.anchor_ns = self.last_ns;
        self.frame = frame;
        self.running = false;
        Ok(())
    }
}

pub struct Owner<B: InputBackend, O: PhysicalObserver> {
    ledger: Ledger<Guarded<B, O>>,
    observer: O,
    target: TargetIdentity,
    session: u64,
    game: GameAttempt,
    variants: Vec<Option<[Option<Driver>; 5]>>,
    queue: VecDeque<Driver>,
    driver: Option<Driver>,
    history: Option<DispatchHistory>,
    clock: Clock,
    state: State,
    cleanup: Cleanup,
    outcome: Option<Outcome>,
    error: Option<String>,
    sequence: u64,
    input_ns: u64,
    physical: PhysicalKeys,
    events: Vec<PhysicalEvent>,
    pitches: [[Option<u8>; 256]; 2],
    completed_acks: usize,
}

impl<B: InputBackend, O: PhysicalObserver> Owner<B, O> {
    /// Offline preparation of every dispatch variant, followed by a captured
    /// target ledger. Nothing is sent, and a fresh explicit Start is required.
    pub fn prepare(
        backend: B,
        observer: O,
        session: u64,
        game: GameAttempt,
        layout: &Layout,
        shortcuts: &[PhysicalKey],
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::prepare_cancellable(backend, observer, session, game, layout, shortcuts, stop)
            .map_err(String::from)
    }

    pub fn prepare_cancellable(
        backend: B,
        observer: O,
        session: u64,
        game: GameAttempt,
        layout: &Layout,
        shortcuts: &[PhysicalKey],
        stop: &AtomicBool,
    ) -> Result<Self, OperationError> {
        if session == 0 || !game.is_fresh() {
            return Err(PHASE.into());
        }
        let target = backend.target_identity().ok_or(TARGET)?;
        let mut pitches = [[None; 256]; 2];
        for (pitch, key) in layout
            .iter()
            .enumerate()
            .filter_map(|(pitch, key)| key.map(|key| (pitch, key)))
        {
            let index = slot(PhysicalKey(u16::from(key.code))).ok_or(TARGET)?;
            if pitches[usize::from(key.shift)][index]
                .replace(pitch as u8)
                .is_some()
            {
                return Err("Неоднозначная игровая раскладка.".into());
            }
        }
        for (index, note) in game.prepared().notes().iter().enumerate() {
            if index % 1024 == 0 && stop.load(Ordering::Acquire) {
                return Err(OperationError::Cancelled);
            }
            let input = note.input.ok_or(TARGET)?;
            let physical = game.prepared().projection().key(input.key).ok_or(TARGET)?;
            let actual =
                layout[usize::from(note.pitch)].ok_or("Нота недоступна в игровой раскладке.")?;
            if actual.code != physical.scan_code().code() || actual.shift != input.shift {
                return Err("Игровая раскладка не совпадает с зафиксированным профилем.".into());
            }
        }
        let count = game.prepared().phrases().len();
        let mut variants = Vec::new();
        variants.try_reserve_exact(count).map_err(|_| PHASE)?;
        let mut queue = VecDeque::new();
        queue.try_reserve_exact(count).map_err(|_| PHASE)?;
        let mut events = Vec::new();
        events
            .try_reserve_exact(MAX_INPUT_EVENTS)
            .map_err(|_| PHASE)?;
        for phrase in 0..count {
            let mut choices = std::array::from_fn(|_| None);
            for tier in Level::ALL {
                if game.prepared().variant(phrase, tier).is_none() {
                    continue;
                }
                choices[tier as usize] = KeyPlan::prepare_game_phrase_cancellable(
                    game.prepared(),
                    phrase,
                    tier,
                    game.origin_frame(),
                    game.duration_frame(),
                    stop,
                )?
                .map(|plan| plan.driver(25))
                .transpose()?;
            }
            variants.push(Some(choices));
        }
        let observed = Rc::new(Cell::new(0));
        let guarded = Guarded {
            backend,
            observer: observer.clone(),
            session,
            target,
            clock: Rc::clone(&observed),
        };
        let ledger = Ledger::new_music_only_cancellable(guarded, session, layout, shortcuts)?;
        let duration = game.duration_frame();
        Ok(Self {
            ledger,
            observer,
            target,
            session,
            game,
            variants,
            queue,
            driver: None,
            history: None,
            clock: Clock {
                anchor_ns: 0,
                anchor_frame: 0,
                fraction: 0,
                last_ns: 0,
                frame: 0,
                duration,
                running: false,
                observed,
            },
            state: State::Armed,
            cleanup: Cleanup::Unconfirmed,
            outcome: None,
            error: None,
            sequence: 0,
            input_ns: 0,
            physical: PhysicalKeys::default(),
            events,
            pitches,
            completed_acks: 0,
        })
    }

    pub fn state(&self) -> State {
        self.state
    }
    pub fn cleanup(&self) -> Cleanup {
        self.cleanup
    }
    /// Completion is public only after the independent input owner and its
    /// actual supervisor both confirm final cleanup. Failure/Stop remain
    /// visible while their scoped release is still pending.
    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
            .filter(|outcome| *outcome != Outcome::Completed || self.cleanup == Cleanup::Confirmed)
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn frame(&self) -> u64 {
        self.clock.frame
    }
    pub fn score(&self) -> Score {
        self.game.score()
    }
    pub fn assigned_total(&self) -> usize {
        self.game.total()
    }

    /// The live coordinator may transfer the musical result only after the
    /// independent helper acknowledged cleanup. It still owns observer stop
    /// and final thread join before exposing this result to the application.
    #[cfg(any(windows, test))]
    pub(crate) fn into_completed_attempt(self) -> Option<GameAttempt> {
        (self.state == State::Closed
            && self.cleanup == Cleanup::Confirmed
            && self.outcome() == Some(Outcome::Completed))
        .then_some(self.game)
    }
    pub fn cue(&self) -> Option<pianino_preview::practice::GameCue> {
        if matches!(self.state, State::Playing | State::Paused) {
            self.game.cue()
        } else {
            None
        }
    }
    pub fn committed_level(&self, phrase: usize) -> Option<Level> {
        self.game.committed_level(phrase)
    }
    pub fn committed_count(&self) -> usize {
        self.game.committed_count()
    }
    pub fn owned_count(&self) -> usize {
        self.ledger.held_count()
    }
    pub fn accepted_scheduled_edges(&self) -> usize {
        self.completed_acks
            + self.driver.as_ref().map_or(0, |driver| {
                let s = driver.stats();
                s.delivered + s.restored
            })
    }

    fn snapshot_valid(
        &self,
        snapshot: PhysicalSnapshot,
        now_ns: u64,
    ) -> Result<(), OperationError> {
        if snapshot.session != self.session
            || snapshot.target != self.target
            || snapshot.at_ns > now_ns
            || now_ns - snapshot.at_ns > GAP_NS
        {
            return Err(TARGET.into());
        }
        Ok(())
    }
    fn baseline(&mut self, now: &impl Fn() -> u64) -> Result<u64, OperationError> {
        let requested = now();
        self.events.clear();
        let snapshot = self.observer.capture(&mut self.events)?;
        let captured = now();
        self.snapshot_valid(snapshot, captured)?;
        if snapshot.at_ns < requested
            || snapshot.at_ns < self.input_ns
            || snapshot.through_sequence < self.sequence
            || self.events.len() > MAX_INPUT_EVENTS
        {
            return Err(INPUT.into());
        }
        // capture has consumed the stream even when a held physical key
        // prevents Resume. Retain its validated watermark before returning
        // that retryable admission error, so ordinary paused ticks cannot
        // mistake the already drained events for a missing input segment.
        self.sequence = snapshot.through_sequence;
        self.input_ns = snapshot.at_ns;
        self.physical = snapshot.held;
        self.events.clear();
        if snapshot.held.reserved() {
            return Err(RELEASE.into());
        }
        Ok(captured)
    }
    fn advance_game(&mut self, frame: u64, shown: u64) -> Result<(), OperationError> {
        let newly = self
            .game
            .advance(frame, shown.min(self.clock.duration))
            .map_err(|e| format!("Игровая попытка: {e:?}"))?;
        for phrase in newly {
            let tier = self.game.committed_level(phrase).ok_or(PHASE)?;
            let mut choices = self.variants[phrase].take().ok_or(PHASE)?;
            if let Some(driver) = choices[tier as usize].take() {
                self.queue.push_back(driver);
            }
        }
        Ok(())
    }

    pub fn start(&mut self, now: impl Fn() -> u64, explicit_ready: bool) -> Result<(), String> {
        self.start_cancellable(now, explicit_ready)
            .map_err(String::from)
    }

    pub fn start_cancellable(
        &mut self,
        now: impl Fn() -> u64,
        explicit_ready: bool,
    ) -> Result<(), OperationError> {
        if self.state != State::Armed || !explicit_ready {
            return Err(PHASE.into());
        }
        let at = self.baseline(&now)?;
        if let Err(error) = self.ledger.enter_playing_cancellable(self.session) {
            return self.fail(error);
        }
        self.clock.start(at);
        self.state = State::Playing;
        if let Err(error) = self.advance_game(0, 0) {
            return self.fail(error);
        }
        Ok(())
    }

    fn collides(ledger: &Ledger<Guarded<B, O>>, physical: PhysicalKeys) -> bool {
        if ledger.held_count() == 0 {
            return false;
        }
        physical.system_modifier()
            || physical.shifted()
            || [0x2a, 0x36]
                .into_iter()
                .any(|key| ledger.owned_music(PhysicalKey(key)))
                && physical.piano()
            || (2..=54).any(|key| {
                ledger.owned_music(PhysicalKey(key)) && physical.contains(PhysicalKey(key))
            })
    }

    fn capture(
        &mut self,
        now: &impl Fn() -> u64,
        pause_at: Option<u64>,
    ) -> Result<(), OperationError> {
        self.ledger.check_target()?;
        self.clock.read(now())?;
        self.events.clear();
        let snapshot = self.observer.capture(&mut self.events)?;
        let at = now();
        let current = self.clock.read(at)?;
        let shown = if let Some(request) = pause_at {
            self.clock.position(request)?.0
        } else {
            current
        };
        self.snapshot_valid(snapshot, at)?;
        if self.events.len() > MAX_INPUT_EVENTS
            || snapshot.at_ns < self.input_ns
            || pause_at.is_some_and(|request| snapshot.at_ns < request)
        {
            return Err(INPUT.into());
        }
        let mut through = self.input_ns;
        for index in 0..self.events.len() {
            let event = self.events[index];
            if self.sequence.checked_add(1) != Some(event.sequence)
                || event.at_ns < through
                || event.at_ns > snapshot.at_ns
            {
                return Err(INPUT.into());
            }
            self.sequence = event.sequence;
            through = event.at_ns;
            if event.session != self.session
                || event.target != self.target
                || event.origin == Origin::Injected
            {
                continue;
            }
            if event.origin != Origin::Physical {
                return Err(INPUT.into());
            }
            let key_index = slot(event.key).ok_or(INPUT)?;
            let was_down = self.physical.contains(event.key);
            self.physical.set(event.key, event.edge == Edge::Down)?;
            if Self::collides(&self.ledger, self.physical) {
                return Err(COLLISION.into());
            }
            if self.state != State::Playing
                || event.edge != Edge::Down
                || was_down
                || event.repeat
                || self.physical.system_modifier()
                || event.at_ns < self.clock.anchor_ns
                || pause_at.is_some_and(|request| event.at_ns > request)
            {
                continue;
            }
            let frame = self.clock.position(event.at_ns)?.0;
            if frame == self.clock.duration {
                continue;
            }
            if let Some(pitch) = self.pitches[usize::from(self.physical.shifted())][key_index] {
                self.advance_game(frame, shown)?;
                self.game
                    .press(pitch, frame)
                    .map_err(|e| format!("Игровая оценка: {e:?}"))?;
            }
        }
        if self.sequence != snapshot.through_sequence || self.physical != snapshot.held {
            return Err(INPUT.into());
        }
        self.input_ns = snapshot.at_ns;
        if Self::collides(&self.ledger, self.physical) {
            return Err(COLLISION.into());
        }
        if self.state == State::Playing {
            self.advance_game(
                self.clock.position(pause_at.unwrap_or(snapshot.at_ns))?.0,
                shown,
            )?;
        }
        Ok(())
    }

    fn scheduled_edge(
        ledger: &mut Ledger<Guarded<B, O>>,
        session: u64,
        key: PhysicalKey,
        edge: Edge,
        prior_acks: &mut usize,
    ) -> Result<(), OperationError> {
        let owned_before = ledger.owned_music(key);
        let result = match edge {
            Edge::Down => ledger.music_down_cancellable(session, key),
            Edge::Up => ledger.music_up_cancellable(session, key),
        };
        // A positive Down ACK transfers ownership before the following
        // target/admission check. If that check terminates dispatch, Driver
        // cannot credit the failed callback, but the actual ACK still exists.
        // Never credit an already-owned conflict, uncertain ACK, or cleanup Up.
        if result.is_err() && edge == Edge::Down && !owned_before && ledger.owned_music(key) {
            *prior_acks += 1;
        }
        result
    }

    fn dispatch(&mut self, now: &impl Fn() -> u64) -> Result<(), OperationError> {
        loop {
            if self.driver.is_none() {
                let Some(mut driver) = self.queue.pop_front() else {
                    break;
                };
                if let Some(history) = self.history.take() {
                    driver.inherit_dispatch_history(history)?;
                }
                self.driver = Some(driver);
            }
            let driver = self.driver.as_mut().ok_or(PHASE)?;
            let clock = &mut self.clock;
            let ledger = &mut self.ledger;
            let observer = &self.observer;
            let target = self.target;
            let session = self.session;
            let prior_acks = &mut self.completed_acks;
            driver.advance_clocked_cancellable(
                || clock.read(now()).map_err(OperationError::from),
                || now() / 1_000_000,
                |key, edge| {
                    let physical = observer.current()?;
                    if physical.session != session
                        || physical.target != target
                        || Self::collides(ledger, physical.held)
                    {
                        return Err(COLLISION.into());
                    }
                    Self::scheduled_edge(ledger, session, key, edge, prior_acks)
                },
            )?;
            // Even the final Up can block on an ACK. Sample again before a
            // following phrase can issue its first attack.
            self.clock.read(now())?;
            if !driver.finished() {
                break;
            }
            let stats = driver.stats();
            self.completed_acks += stats.delivered + stats.restored;
            self.history = Some(driver.dispatch_history()?);
            self.driver = None;
        }
        Ok(())
    }

    pub fn tick(&mut self, now: impl Fn() -> u64) -> Result<(), String> {
        self.tick_cancellable(now).map_err(String::from)
    }

    pub fn tick_cancellable(&mut self, now: impl Fn() -> u64) -> Result<(), OperationError> {
        if !matches!(self.state, State::Playing | State::Paused) {
            return Ok(());
        }
        if let Err(error) = self.capture(&now, None) {
            return self.fail(error);
        }
        if self.state == State::Paused {
            return Ok(());
        }
        if let Err(error) = self.dispatch(&now) {
            return self.fail(error);
        }
        if self.game.frame() == self.clock.duration
            && self.driver.is_none()
            && self.queue.is_empty()
        {
            if let Err(error) = self.game.finish() {
                return self.fail(format!("Игровое завершение: {error:?}").into());
            }
            self.outcome = Some(Outcome::Completed);
            self.state = State::Cleaning;
            self.clock.running = false;
            self.retry_cleanup_cancellable()?;
        }
        Ok(())
    }

    pub fn pause(&mut self, now: impl Fn() -> u64) -> Result<(), String> {
        self.pause_cancellable(now).map_err(String::from)
    }

    pub fn pause_cancellable(&mut self, now: impl Fn() -> u64) -> Result<(), OperationError> {
        if self.state != State::Playing {
            return Err(PHASE.into());
        }
        let requested = now();
        if let Err(error) = self.capture(&now, Some(requested)) {
            return self.fail(error);
        }
        if let Err(error) = self.clock.freeze(requested) {
            return self.fail(error.into());
        }
        self.game
            .set_paused(true)
            .map_err(|e| format!("Игровая пауза: {e:?}"))?;
        if let Err(error) = self.ledger.pause_cancellable(self.session) {
            return self.fail(error);
        }
        let acknowledged = now();
        if let Err(error) = self.clock.read(acknowledged) {
            return self.fail(error.into());
        }
        if let Some(driver) = &mut self.driver {
            driver.pause(acknowledged / 1_000_000);
        }
        self.state = State::Paused;
        Ok(())
    }

    pub fn resume(&mut self, now: impl Fn() -> u64) -> Result<(), String> {
        self.resume_cancellable(now).map_err(String::from)
    }

    pub fn resume_cancellable(&mut self, now: impl Fn() -> u64) -> Result<(), OperationError> {
        if self.state != State::Paused {
            return Err(PHASE.into());
        }
        let at = match self.baseline(&now) {
            Ok(at) => at,
            Err(OperationError::Fault(error)) if error == RELEASE => return Err(error.into()),
            Err(error) => return self.fail(error),
        };
        if at < self.clock.last_ns {
            return self.fail(CLOCK.into());
        }
        if let Err(error) = self.ledger.resume_cancellable(self.session) {
            return self.fail(error);
        }
        // Pause already retained the exact ACK cursor. Seeking to this frame
        // would replay an attack acknowledged on the boundary before Pause.
        if let Some(driver) = &mut self.driver {
            driver.resume();
        }
        self.game
            .set_paused(false)
            .map_err(|e| format!("Игровое продолжение: {e:?}"))?;
        self.clock.start(at);
        self.state = State::Playing;
        Ok(())
    }

    /// Explicit transport Stop wins over an unfinalized natural terminal.
    /// Cleanup still uses stop(), which preserves a completed musical take.
    pub fn stop_requested(&mut self) -> Result<(), String> {
        self.stop_requested_cancellable().map_err(String::from)
    }

    pub fn stop_requested_cancellable(&mut self) -> Result<(), OperationError> {
        if self.state == State::Closed {
            return Ok(());
        }
        self.game.cancel();
        if self.outcome != Some(Outcome::Failed) {
            self.outcome = Some(Outcome::Stopped);
        }
        self.stop_cancellable()
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.stop_cancellable().map_err(String::from)
    }

    pub fn stop_cancellable(&mut self) -> Result<(), OperationError> {
        if self.state == State::Closed {
            return Ok(());
        }
        // run_owned uses Stop to release the ledger even after the natural
        // musical terminal. Preserve that finished take until helper/observer
        // finalization decides whether its result may leave the worker.
        if self.state != State::Cleaning
            || self.outcome != Some(Outcome::Completed)
            || !self.game.is_finished()
        {
            self.game.cancel();
        }
        self.clock.running = false;
        self.state = State::Cleaning;
        self.outcome.get_or_insert(Outcome::Stopped);
        self.retry_cleanup_cancellable()
    }
    fn fail<T>(&mut self, error: OperationError) -> Result<T, OperationError> {
        match &error {
            OperationError::Cancelled => self.stop_requested_cancellable()?,
            OperationError::Fault(message) => {
                self.error.get_or_insert(message.clone());
                self.outcome = Some(Outcome::Failed);
                let _ = self.stop_cancellable();
            }
        }
        Err(error)
    }
    pub fn retry_cleanup(&mut self) -> Result<(), String> {
        self.retry_cleanup_cancellable().map_err(String::from)
    }

    pub fn retry_cleanup_cancellable(&mut self) -> Result<(), OperationError> {
        if self.state != State::Cleaning {
            return Err(PHASE.into());
        }
        match self.ledger.stop_cancellable(self.session) {
            Ok(()) => {
                self.cleanup = Cleanup::AwaitingSupervisor;
                Ok(())
            }
            Err(error) => {
                self.cleanup = Cleanup::PendingOwnedKeys;
                if let OperationError::Fault(message) = &error {
                    self.error.get_or_insert(message.clone());
                }
                Err(error)
            }
        }
    }
    /// The live coordinator must pass the actual existing Supervisor's
    /// final result, after its independent owned-key cleanup. A local empty
    /// ledger is insufficient, especially after a lost Down acknowledgement.
    pub fn confirm_finalization(
        &mut self,
        session: u64,
        result: Result<(), String>,
    ) -> Result<(), String> {
        if session != self.session || self.state != State::Cleaning {
            return Err(PHASE.into());
        }
        if let Err(error) = result {
            self.error.get_or_insert(error.clone());
            self.outcome = Some(Outcome::Failed);
            self.game.cancel();
            return Err(error);
        }
        if !self.ledger.confirmed_keys_clean() {
            return Err("Нет подтверждения очистки от независимого владельца клавиш.".into());
        }
        self.retry_cleanup()?;
        self.cleanup = Cleanup::Confirmed;
        self.state = State::Closed;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
