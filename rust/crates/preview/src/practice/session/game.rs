//! Game-only binding of the immutable keyboard proof to the same scorer.
//! No local review or ranking handle escapes this owning wrapper. Its clock
//! origin is transport preroll, distinct from the bounded calibration offset.
use super::{Journal, Level, Match, Score, Section, Series, Session, millis};
use crate::RATE;
use pianino_assist::game::{self, Prepared, Projection};
use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

mod review;
pub use review::GameContinuation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameError {
    State,
    Clock,
    Cancelled,
    UnmeasuredProfile,
    Preparation(game::Failure),
    Session(&'static str),
}

/// Exact transport position and human-only pitches of a committed onset.
/// The UI may map pitches to legends; this grants no input authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameCue {
    pub frame: u64,
    pub pitches: u128,
    pub remaining: u128,
}

pub struct GameAttempt {
    session: Session,
    prepared: Prepared,
    origin: u64,
    duration: u64,
    frozen: u64,
    committed: Vec<Level>,
    finished: bool,
    cancelled: bool,
    fixed: bool,
}

fn frames_ceil(us: u64) -> Result<u64, GameError> {
    u64::try_from((u128::from(us) * u128::from(RATE)).div_ceil(1_000_000))
        .map_err(|_| GameError::Clock)
}

impl GameAttempt {
    /// Consume a fresh adaptive take. The physical proof is built here from
    /// its private LocalPlan; callers cannot supply a second similar chart.
    pub fn prepare(
        session: Session,
        projection: &Projection,
        lookahead_ms: u32,
        lead_in_ms: u16,
        stop: &AtomicBool,
    ) -> Result<Self, GameError> {
        Self::prepare_mode(session, projection, lookahead_ms, lead_in_ms, stop, false)
    }

    /// Keep the selected measured level for the entire game performance.
    /// The input must still be a fresh measured Session, not a local fixed
    /// ranking or exercise. Only this explicitly selected tier is physically
    /// certified, up to the larger fixed-source bound. It cannot adapt.
    pub fn prepare_fixed(
        session: Session,
        projection: &Projection,
        lookahead_ms: u32,
        lead_in_ms: u16,
        stop: &AtomicBool,
    ) -> Result<Self, GameError> {
        Self::prepare_mode(session, projection, lookahead_ms, lead_in_ms, stop, true)
    }

    fn prepare_mode(
        mut session: Session,
        projection: &Projection,
        lookahead_ms: u32,
        lead_in_ms: u16,
        stop: &AtomicBool,
        fixed: bool,
    ) -> Result<Self, GameError> {
        if stop.load(Ordering::Acquire) {
            return Err(GameError::Cancelled);
        }
        let take = &session.take;
        if take.frame != 0
            || take.timing.is_some()
            || take.paused
            || take.closed
            || take.origin_frame != 0
            || take.speed != 100
            || session.source.fixed.is_some()
        {
            return Err(GameError::State);
        }
        if session.measured_skill().is_none() {
            return Err(GameError::UnmeasuredProfile);
        }
        if lead_in_ms > 5000 {
            return Err(GameError::Clock);
        }
        let plan = take.plan.as_ref().ok_or(GameError::State)?;
        let prepared = if fixed {
            Prepared::prepare_fixed_cancellable(
                plan,
                projection,
                f64::from_bits(session.pending.offset_bits),
                lookahead_ms,
                take.ceiling,
                stop,
            )
        } else {
            Prepared::prepare_cancellable(
                plan,
                projection,
                f64::from_bits(session.pending.offset_bits),
                lookahead_ms,
                stop,
            )
        }
        .map_err(GameError::Preparation)?;
        let origin = frames_ceil(u64::from(lead_in_ms) * 1000)?;
        // All source edges, including Shift preroll, must be representable.
        for phrase in prepared.phrases() {
            for (_, variant) in phrase.variants() {
                if let Some(edge) = variant.edges().first() {
                    Self::place_edge(origin, edge.at_us())?;
                }
                if let Some(human) = variant
                    .owners()
                    .iter()
                    .position(|&owner| owner == pianino_assist::Owner::Human)
                {
                    let index = phrase.note_range().start + human;
                    let target =
                        crate::scaled_frame(session.source.frames[index], take.speed) + origin;
                    if millis(target) + prepared.offset_ms() - 130.0 < 0.0 {
                        return Err(GameError::Clock);
                    }
                }
            }
        }
        let end_us = prepared
            .notes()
            .iter()
            .map(|note| note.end_us)
            .max()
            .ok_or(GameError::State)?;
        let duration = origin
            .checked_add(frames_ceil(end_us + 600_000)?)
            .ok_or(GameError::Clock)?;
        let mut committed = Vec::new();
        committed
            .try_reserve_exact(prepared.phrases().len())
            .map_err(|_| GameError::State)?;
        let section = Section::new(&session.source, plan, take.speed, 0, origin)
            .map_err(GameError::Session)?;
        let journal = Journal::with_origin(take.total, origin);
        session.take.origin_frame = origin;
        session.take.section = section;
        session.take.journal = journal;
        // A local comparison series must never turn into a game comparison.
        session.series = Series::default();
        if stop.load(Ordering::Acquire) {
            return Err(GameError::Cancelled);
        }
        Ok(Self {
            session,
            prepared,
            origin,
            duration,
            frozen: 0,
            committed,
            finished: false,
            cancelled: false,
            fixed,
        })
    }

    /// A signed source deadline, rounded once to the first representable
    /// frame not earlier than that deadline. Negative time is never clamped.
    pub fn place_edge(origin_frame: u64, source_us: i64) -> Result<u64, GameError> {
        let numerator = i128::from(source_us) * i128::from(RATE);
        let relative = -(-numerator).div_euclid(1_000_000);
        u64::try_from(i128::from(origin_frame) + relative).map_err(|_| GameError::Clock)
    }

    pub fn certify_accepted(
        mut self,
        proof: &pianino_assist::game_plan::GameAssistPlan,
    ) -> Result<Self, GameError> {
        if !self.is_fresh() {
            return Err(GameError::State);
        }
        self.prepared
            .certify_accepted(proof)
            .map_err(GameError::Preparation)?;
        for phrase in self.prepared.phrases() {
            for (_, variant) in phrase.variants() {
                if let Some(first) = variant.edges().first() {
                    Self::place_edge(self.origin, first.at_us())?;
                }
                if variant.edges().last().is_some_and(|last| {
                    Self::place_edge(self.origin, last.at_us())
                        .map_or(true, |frame| frame >= self.duration)
                }) {
                    return Err(GameError::Clock);
                }
            }
        }
        Ok(self)
    }

    pub fn prepared(&self) -> &Prepared {
        &self.prepared
    }
    pub fn origin_frame(&self) -> u64 {
        self.origin
    }
    pub fn duration_frame(&self) -> u64 {
        self.duration
    }
    pub fn frame(&self) -> u64 {
        self.session.take.frame
    }
    pub fn frozen_until_frame(&self) -> u64 {
        self.frozen
    }
    pub fn committed_level(&self, phrase: usize) -> Option<Level> {
        self.committed.get(phrase).copied()
    }
    pub fn committed_count(&self) -> usize {
        self.committed.len()
    }
    pub fn score(&self) -> Score {
        self.session.score()
    }
    pub fn total(&self) -> usize {
        self.session.total()
    }
    pub fn level(&self) -> Level {
        self.session.level()
    }
    pub fn ceiling(&self) -> Level {
        self.session.ceiling()
    }
    pub fn message(&self) -> Option<&str> {
        self.session.message()
    }
    pub fn offer(&self) -> Option<Level> {
        if self.fixed {
            None
        } else {
            self.session.offer()
        }
    }
    pub fn is_fixed(&self) -> bool {
        self.fixed
    }
    pub fn cue(&self) -> Option<GameCue> {
        if self.finished
            || self.cancelled
            || self.session.take.section.index >= self.committed.len()
        {
            return None;
        }
        let pending = self.session.take.section.rhythm.pending_chord()?;
        let index = *self
            .session
            .source
            .mapping
            .get(usize::try_from(pending.attack_id).ok()?)?;
        let frame = self
            .session
            .source
            .frames
            .get(index)?
            .checked_add(self.origin)?;
        (frame <= self.frozen).then_some(GameCue {
            frame,
            pitches: pending.pitches,
            remaining: pending.remaining,
        })
    }
    pub fn is_finished(&self) -> bool {
        self.finished
    }
    pub fn is_fresh(&self) -> bool {
        !self.finished
            && !self.cancelled
            && !self.session.take.paused
            && self.session.take.timing.is_none()
            && self.frame() == 0
            && self.committed.is_empty()
    }

    /// The supplied end is the greatest actually shown/queued absolute
    /// frame. The frozen game horizon can only grow, even after a smaller HUD.
    pub fn advance(
        &mut self,
        frame: u64,
        shown_until_frame: u64,
    ) -> Result<Range<usize>, GameError> {
        if self.finished
            || self.cancelled
            || frame > self.duration
            || shown_until_frame > self.duration
        {
            return Err(GameError::State);
        }
        if self.session.take.paused {
            return Ok(self.committed.len()..self.committed.len());
        }
        let horizon = frames_ceil(u64::from(self.prepared.commit_horizon_ms()) * 1000)?;
        self.frozen = self
            .frozen
            .max(shown_until_frame)
            .max(frame.saturating_add(horizon).min(self.duration));
        // Fixing the entire selected map before the first advance keeps the
        // existing scorer and phrase journals, but leaves no future attack
        // eligible for adaptive reassignment. No source note is rewritten.
        if self.fixed {
            self.frozen = self.duration;
        }
        self.session
            .advance(frame, self.frozen)
            .map_err(GameError::Session)?;
        let plan = self.session.take.plan.as_ref().ok_or(GameError::State)?;
        if self
            .committed
            .iter()
            .zip(plan.levels())
            .any(|(&old, &current)| old != current)
        {
            return Err(GameError::Session(
                "Изменена уже зафиксированная игровая фраза",
            ));
        }
        let first = self.committed.len();
        while let Some(phrase) = self.prepared.phrases().get(self.committed.len()) {
            if Self::place_edge(self.origin, phrase.start_us() as i64)? > self.frozen {
                break;
            }
            let level = plan.levels()[self.committed.len()];
            if phrase
                .variant(level)
                .is_none_or(|variant| variant.owners() != &plan.owners()[phrase.note_range()])
            {
                return Err(GameError::Session(
                    "Игровое назначение отличается от предварительного плана",
                ));
            }
            self.committed.push(level);
        }
        Ok(first..self.committed.len())
    }

    /// Only the owner may supply a fresh eligible physical attack after
    /// advance. This wrapper itself neither observes nor certifies hardware.
    pub fn press(&mut self, pitch: u8, frame: u64) -> Result<Option<Match>, GameError> {
        if self.cancelled || self.finished {
            return Ok(None);
        }
        let offset = self.prepared.offset_ms();
        if millis(frame) - offset < millis(self.origin) - 130.0 {
            return Ok(None);
        }
        self.session.press(pitch, frame).map_err(GameError::Session)
    }

    pub fn set_paused(&mut self, paused: bool) -> Result<(), GameError> {
        if self.finished || self.cancelled {
            return Err(GameError::State);
        }
        self.session.set_paused(paused);
        Ok(())
    }

    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.session.cancel();
    }

    pub fn finish(&mut self) -> Result<(), GameError> {
        if self.cancelled
            || self.frame() != self.duration
            || self.committed.len() != self.prepared.phrases().len()
        {
            return Err(GameError::State);
        }
        self.session.finish().map_err(GameError::Session)?;
        if self.fixed {
            self.session.take.offer = None;
            self.session.take.offer_total = None;
        }
        self.finished = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
