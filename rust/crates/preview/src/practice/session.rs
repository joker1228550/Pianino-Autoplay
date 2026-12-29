//! The caller provides the played position, never animation time or the
//! render cursor. A session owns one immutable piece and input profile.
//! A profile change starts a new comparison series on the next take.
use super::{Grade, Level, LocalPlan, Match, Owner, Score, Song, Source, level, preset};
use crate::{RATE, scaled_frame};
use pianino_assist::{
    Attack, Exercise, Fact, Outcome, Performance, Progress, Review, Rhythm, Transition,
};
use std::ops::Range;

mod archive;
mod exercise;
mod game;
mod review;
pub use archive::{
    MAX_REVIEW_EVENTS, MAX_REVIEW_FRAMES, MAX_REVIEW_NOTES, MAX_REVIEW_PREROLL_FRAMES,
    MAX_REVIEW_WINDOWS, ReviewMode, ReviewOutcome, ReviewPhrase, ReviewPlan, ReviewSnapshot,
    ReviewTarget, ReviewWindow,
};
pub(super) use exercise::Fragment;
pub use game::PreparedGameFixed;
use review::Journal;
pub use review::{Problem, ReviewEvent};

const INVALID: &str = "Не удалось сверить партию с позицией воспроизведения";

fn micros(frame: u64) -> u64 {
    frame.saturating_mul(1_000_000) / u64::from(RATE)
}

// Binary fractions keep the inclusive 40 and 130 ms boundaries exact even
// when the first frame of an attack is not an integral millisecond.
fn millis(frame: u64) -> f64 {
    const SCALE: f64 = (1 << 20) as f64;
    (frame as f64 * (1000.0 * SCALE) / f64::from(RATE)).round() / SCALE
}

fn signed_millis(frame: i64) -> f64 {
    if frame < 0 {
        -millis(frame.unsigned_abs())
    } else {
        millis(frame as u64)
    }
}

struct Section {
    index: usize,
    due_us: u64,
    rhythm: Rhythm,
    exercise: Exercise,
}

impl Section {
    fn exercise(targets: &[Attack]) -> Exercise {
        match targets {
            [a, b] if a.pitch == b.pitch => Exercise::RepeatedPair,
            [a, .., b] if b.time_ms - a.time_ms <= 12.0 => Exercise::Chord,
            _ => Exercise::Phrase,
        }
    }

    fn due_us(plan: &LocalPlan, index: usize) -> Result<u64, &'static str> {
        let range = plan.parts().get(index).ok_or(INVALID)?.clone();
        let end = plan.notes()[range]
            .iter()
            .map(|note| note.end_us)
            .max()
            .ok_or(INVALID)?;
        end.checked_add(380_000).ok_or(INVALID)
    }

    fn new(
        source: &Source,
        plan: &LocalPlan,
        speed: u8,
        index: usize,
    ) -> Result<Self, &'static str> {
        let range = plan.parts()[index].clone();
        let targets: Vec<_> = range
            .filter(|&i| plan.owners()[i] == Owner::Human)
            .map(|i| Attack {
                id: plan.notes()[i].id,
                pitch: plan.notes()[i].pitch,
                time_ms: millis(scaled_frame(source.frames[i], speed)),
            })
            .collect();
        let exercise = Self::exercise(&targets);
        Ok(Self {
            index,
            due_us: Self::due_us(plan, index)?,
            rhythm: Rhythm::new(targets, 0.0).map_err(|_| INVALID)?,
            exercise,
        })
    }
}

// One prior completed take. Compare assignments by exact equality, using
// indices in the same immutable original map, irrespective of playback speed.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Timing {
    offset_bits: u64,
    identity: u64,
}
impl Timing {
    // The score clock alone is corrected. Keep transport, scheduling,
    // event provenance and audio on their physical played-frame clock.
    fn score_ms(self, frame: u64) -> f64 {
        millis(frame) - f64::from_bits(self.offset_bits)
    }

    fn score_signed_ms(self, frame: i64) -> f64 {
        signed_millis(frame) - f64::from_bits(self.offset_bits)
    }
}

struct Previous {
    owners: Vec<Owner>,
    levels: Vec<Level>,
    sections: Vec<Range<usize>>,
    performance: Performance,
}

#[derive(Default)]
struct Series {
    timing: Timing,
    previous: Option<Previous>,
    // A Session's fragment source, range, assignments and input profile are
    // immutable. Only completed takes at that exact context may compare;
    // first advance resets the whole series when calibration changes.
    fragment_previous: Option<Performance>,
    progress: Progress,
}

pub struct Session {
    source: Source,
    take: Take,
    series: Series,
    pending: Timing,
    hints: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClockPhase {
    Unstarted,
    BeforeSource(i64),
    Source,
}

struct Take {
    plan: Option<LocalPlan>,
    journal: Journal,
    timing: Option<Timing>,
    section: Section,
    ceiling: Level,
    speed: u8,
    assigned: Vec<bool>,
    virtual_keys: bool,
    total: usize,
    changed_from: usize,
    frame: u64,
    clock: ClockPhase,
    frozen_us: u64,
    input_id: u64,
    score: Score,
    paused: bool,
    closed: bool,
    message: Option<String>,
    offer: Option<Level>,
    offer_total: Option<usize>,
    highlight: Option<String>,
}

impl Take {
    fn new(source: &Source, ceiling: Level, speed: u8) -> Result<Self, &'static str> {
        let (plan, section, assigned, total) = if let Some(clip) = &source.fixed {
            let section = clip.section(source, speed)?;
            let assigned = source.mapping.iter().map(|&i| clip.human[i]).collect();
            (None, section, assigned, clip.count)
        } else {
            let plan = source.plan(ceiling, speed)?;
            let section = Section::new(source, &plan, speed, 0)?;
            let total = plan.counts().human;
            let assigned = source.assigned(&plan);
            (Some(plan), section, assigned, total)
        };
        Ok(Self {
            total,
            assigned,
            virtual_keys: false,
            journal: Journal::new(total),
            timing: None,
            changed_from: source.mapping.len(),
            section,
            plan,
            ceiling,
            speed,
            frame: 0,
            clock: ClockPhase::Unstarted,
            frozen_us: 0,
            input_id: 0,
            score: Score::default(),
            paused: false,
            closed: false,
            message: None,
            offer: None,
            offer_total: None,
            highlight: None,
        })
    }

    // Rhythm resolves only the current, already committed phrase. The song
    // score spans the rests and therefore retains combo and multiplier.
    fn expire(&mut self, source: &Source, final_frame: bool) -> Result<(), &'static str> {
        let rhythm = &mut self.section.rhythm;
        let before = rhythm.snapshot().results.miss;
        let missed = |a: Attack| self.journal.miss(source, self.speed, a);
        if final_frame {
            rhythm.finish_recording(missed).map_err(|_| INVALID)?;
        } else {
            let timing = self.timing.ok_or(INVALID)?;
            let time = match self.clock {
                ClockPhase::BeforeSource(frame) => timing.score_signed_ms(frame),
                _ => timing.score_ms(self.frame),
            };
            rhythm
                .advance_recording(time, missed)
                .map_err(|_| INVALID)?;
        }
        for _ in before..rhythm.snapshot().results.miss {
            self.score.apply(Grade::Miss).map_err(|_| INVALID)?;
        }
        Ok(())
    }

    fn review(&mut self) -> Result<(), &'static str> {
        let i = self.section.index;
        let result = self.section.rhythm.snapshot().results;
        let plan = self.plan.as_mut().ok_or(INVALID)?;
        let reviewed = plan
            .review(i, result, false, micros(self.frame))
            .map_err(|_| INVALID)?;
        if matches!(reviewed, Review::Waiting | Review::AlreadyReviewed) {
            return Err(INVALID);
        }
        let hits = result.hits();
        let total = result.expected();
        if hits > 0 && self.highlight.is_none() {
            if plan.levels()[i] < self.ceiling && hits == total {
                self.highlight = Some(format!("Облегчённая фраза — все {hits} из {total}"));
            } else if self.section.exercise == Exercise::Chord && hits < total {
                self.highlight = Some(Fact::PartialChord { hits, total }.message());
            }
        }
        Ok(())
    }

    fn conclude(&mut self, series: &mut Series) -> Result<(), &'static str> {
        let plan = self.plan.as_mut().ok_or(INVALID)?;
        let play = Performance {
            tempo_percent: self.speed,
            results: self.score.results,
            simplified: plan.levels().iter().any(|&l| l < self.ceiling),
        };
        let previous = series
            .previous
            .as_ref()
            .filter(|p| {
                p.owners == plan.owners() && p.levels == plan.levels() && p.sections == plan.parts()
            })
            .map(|p| p.performance);
        let short = plan.parts().len() == 1;
        let exercise = if short {
            self.section.exercise
        } else {
            Exercise::Phrase
        };
        let fact = series.progress.compare(play, previous, exercise);
        self.message = self
            .highlight
            .take()
            .or_else(|| fact.map(Fact::message))
            .or_else(|| Some(format!("Сыграно {} из {}", play.results.hits(), self.total)));
        self.offer = plan.finish(Outcome::Completed);
        if short {
            self.offer = play.short_piece_offer(previous, self.ceiling, plan.next_transition());
        }
        self.offer_total = self.offer.map(|level| {
            plan.fixed(level)
                .iter()
                .filter(|&&x| x == Owner::Human)
                .count()
        });
        series.previous = Some(Previous {
            owners: plan.owners().to_vec(),
            levels: plan.levels().to_vec(),
            sections: plan.parts().to_vec(),
            performance: play,
        });
        self.closed = true;
        Ok(())
    }

    fn conclude_fragment(&mut self, series: &mut Series) -> Result<(), &'static str> {
        if self.timing.is_none() || self.score.results.expected() != self.total as u64 {
            return Err(INVALID);
        }
        let play = Performance {
            tempo_percent: self.speed,
            results: self.score.results,
            // The exercise keeps its selected mask; it does not apply any
            // adaptive simplification or make a whole-song level offer.
            simplified: false,
        };
        self.message = series
            .progress
            .compare(play, series.fragment_previous, self.section.exercise)
            // The exercise is already the proposed practice action. Preserve
            // its existing no-hit summary and let the ladder explain misses;
            // only a fact supported by actual hits becomes a success message.
            .filter(|_| play.results.hits() > 0)
            .map(Fact::message);
        series.fragment_previous = Some(play);
        self.closed = true;
        Ok(())
    }
}

impl Session {
    pub fn new(song: &Song, name: &str, speed: u8) -> Result<Self, &'static str> {
        Self::prepare(Source::read(song, preset())?, level(name)?, speed)
    }

    /// Prepare personal local Assist for the piano61-v1 layout recorded by
    /// Skill. The caller must explicitly select that compatible keyboard.
    /// Restart and level offers retain this immutable measured profile; a
    /// different profile requires a new Session and comparison series.
    pub fn with_virtual_skill(
        song: &Song,
        name: &str,
        speed: u8,
        skill: &pianino_assist::fixed::Skill,
    ) -> Result<Self, &'static str> {
        let mut session = Self::prepare(
            Source::with_virtual_skill(song, skill)?,
            level(name)?,
            speed,
        )?;
        session.stage_skill(skill.offset_ms())?;
        Ok(session)
    }

    /// Bind external review/history context to the exact profile owned by
    /// this Session, rather than mutable UI preferences.
    pub fn virtual_skill_identity(&self) -> Option<Vec<u8>> {
        self.source
            .virtual_skill
            .as_ref()
            .map(|skill| skill.identity_bytes())
    }

    pub fn virtual_skill(&self) -> Option<&pianino_assist::fixed::Skill> {
        self.source.virtual_skill.as_ref()
    }

    fn prepare(source: Source, ceiling: Level, speed: u8) -> Result<Self, &'static str> {
        let take = Take::new(&source, ceiling, speed)?;
        Ok(Self {
            source,
            take,
            series: Series::default(),
            pending: Timing::default(),
            hints: true,
        })
    }

    /// In original MIDI order including folded unisons. True excludes an
    /// event from the accompaniment. Its attack is never replayed on a miss.
    pub fn assigned(&self) -> &[bool] {
        &self.take.assigned
    }
    pub fn total(&self) -> usize {
        self.take.total
    }
    pub fn changed_from(&self) -> usize {
        self.take.changed_from
    }
    pub fn ceiling(&self) -> Level {
        self.take.ceiling
    }
    pub fn level(&self) -> Level {
        self.take.plan.as_ref().map_or(self.ceiling(), |plan| {
            plan.levels()[self.take.section.index]
        })
    }
    pub fn speed(&self) -> u8 {
        self.take.speed
    }
    pub fn score(&self) -> Score {
        self.take.score
    }
    /// Stage the next profile. Once playback advances (even at frame zero)
    /// a change can affect only a future take, never scores or review data.
    pub fn stage_timing(&mut self, offset_us: i64, identity: u64) -> Result<(), &'static str> {
        if !(-250_000..=250_000).contains(&offset_us) {
            return Err("Поправка выходит за пределы 250 мс");
        }
        self.pending = Timing {
            offset_bits: (offset_us as f64 / 1000.0).to_bits(),
            identity,
        };
        Ok(())
    }

    /// Original skill files use fractional milliseconds. Do not quantize
    /// before either scoring or constructing the fixed-local identity.
    pub fn stage_skill(&mut self, offset_ms: f64) -> Result<(), &'static str> {
        if (!(self.fixed_song() && self.take.virtual_keys) && self.source.virtual_skill.is_none())
            || !(-250.0..=250.0).contains(&offset_ms)
        {
            return Err(INVALID);
        }
        self.pending = Timing {
            offset_bits: offset_ms.to_bits(),
            identity: 0,
        };
        Ok(())
    }

    /// None until the first observed playback frame.
    pub fn applied_offset_us(&self) -> Option<i64> {
        self.applied_offset_ms()
            .map(|ms| (ms * 1000.0).round() as i64)
    }

    pub fn applied_offset_ms(&self) -> Option<f64> {
        self.applied_timing().map(|(offset_ms, _)| offset_ms)
    }

    /// Exact scoring offset and calibration identity frozen at first advance.
    /// Identity zero denotes no confirmed calibration, including a software
    /// fixture. Staging another profile never changes this take's provenance.
    pub fn applied_timing(&self) -> Option<(f64, u64)> {
        self.take
            .timing
            .map(|t| (f64::from_bits(t.offset_bits), t.identity))
    }

    pub fn set_hints(&mut self, hints: bool) {
        self.hints = hints;
    }
    pub fn message(&self) -> Option<&str> {
        self.take.message.as_deref().filter(|_| self.hints)
    }
    pub fn offer_total(&self) -> Option<usize> {
        self.take.offer_total
    }
    pub fn offer(&self) -> Option<Level> {
        self.take.offer
    }

    /// Recalculate from the immutable song without consuming the previous
    /// result. Two setup changes before a start do not create a new attempt.
    pub fn restart(&mut self, speed: u8) -> Result<(), &'static str> {
        self.restart_with(speed, |_| Ok(()))
    }

    /// Prepare the next take, obtain playback admission for its exact mask,
    /// then replace the old result. A preparation or admission failure keeps
    /// the current score, events and frozen timing available without cloning.
    pub fn restart_with(
        &mut self,
        speed: u8,
        admit: impl FnOnce(&[bool]) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let take = Take::new(&self.source, self.ceiling(), speed)?;
        admit(&take.assigned)?;
        self.take = take;
        Ok(())
    }

    /// Commit the initial level for the entire song. No adaptive decisions,
    /// phrase boundaries or exercise clips participate in this score.
    pub fn restart_fixed(&mut self, speed: u8) -> Result<(), &'static str> {
        let mut take = Take::new(&self.source, self.ceiling(), speed)?;
        let plan = take.plan.take().ok_or(INVALID)?;
        let targets = plan
            .notes()
            .iter()
            .enumerate()
            .filter(|(i, _)| plan.owners()[*i] == Owner::Human)
            .map(|(i, n)| Attack {
                id: n.id,
                pitch: n.pitch,
                time_ms: millis(scaled_frame(self.source.frames[i], speed)),
            })
            .collect();
        take.section.rhythm = Rhythm::new(targets, 0.0).map_err(|_| INVALID)?;
        self.take = take;
        Ok(())
    }

    /// Install a whole-song Virtual Piano chart. Validate its projection
    /// before replacing the take, including folded original unisons.
    pub fn restart_virtual(
        &mut self,
        speed: u8,
        notes: &[pianino_assist::fixed::Assignment],
    ) -> Result<(), &'static str> {
        let source = &self.source;
        if source.fixed.is_some()
            || !matches!(speed, 50 | 70 | 85 | 100)
            || notes.len() != source.mapping.len()
        {
            return Err(INVALID);
        }
        let mut owners = vec![None; source.attacks.len()];
        let mut assigned = Vec::with_capacity(notes.len());
        for (i, (n, &slot)) in notes.iter().zip(&source.mapping).enumerate() {
            if n.id != i as i64 + 1
                || n.pitch != i32::from(source.attacks[slot].pitch)
                || !(36..=96).contains(&n.pitch)
                || !matches!(n.owner, 0 | 1)
            {
                return Err(INVALID);
            }
            let human = n.owner == 0;
            if owners[slot].replace(human).is_some_and(|old| old != human) {
                return Err(INVALID);
            }
            assigned.push(human);
        }
        let targets: Vec<_> = source
            .attacks
            .iter()
            .enumerate()
            .filter(|(i, _)| owners[*i] == Some(true))
            .map(|(i, n)| Attack {
                id: n.id,
                pitch: n.pitch,
                time_ms: millis(scaled_frame(source.frames[i], speed)),
            })
            .collect();
        if targets.is_empty() || targets.len() == source.attacks.len() {
            return Err("Для рекорда нужны партии игрока и сопровождения");
        }
        let mut take = Take::new(source, self.ceiling(), speed)?;
        take.plan = None;
        take.virtual_keys = true;
        take.total = targets.len();
        take.assigned = assigned;
        take.journal = Journal::new(take.total);
        take.section.rhythm = Rhythm::new(targets, 0.0).map_err(|_| INVALID)?;
        self.take = take;
        Ok(())
    }

    /// Map an original note boundary to the same clock as Rhythm.
    pub fn chart_ms(&self, frame: u64) -> f64 {
        millis(scaled_frame(frame, self.speed()))
    }

    pub fn fixed_song(&self) -> bool {
        self.take.plan.is_none() && self.source.fixed.is_none()
    }

    pub fn accept_offer(&mut self) -> Result<(), &'static str> {
        self.accept_offer_with(|_| Ok(()))
    }

    /// Keep the completed take, its offered level and comparison series
    /// until the caller has admitted the entire next playback plan.
    pub fn accept_offer_with(
        &mut self,
        admit: impl FnOnce(&[bool]) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let next = self.offer().ok_or("Нет предложения сменить уровень")?;
        let take = Take::new(&self.source, next, self.speed())?;
        admit(&take.assigned)?;
        self.take = take;
        self.series = Series::default();
        Ok(())
    }

    pub fn set_paused(&mut self, paused: bool) {
        let t = &mut self.take;
        t.paused = paused;
        if let Some(plan) = &mut t.plan {
            plan.set_paused(paused);
        }
        t.section.rhythm.set_paused(paused);
    }

    /// Use for stop, focus loss without a safe pause or a failed device.
    /// Never report unplayed notes as misses or compare an interrupted run.
    pub fn cancel(&mut self) {
        self.take.closed = true;
        self.take.journal.clear();
        self.take.message = None;
        self.take.offer = None;
        self.take.offer_total = None;
        self.series = Series::default();
    }

    /// Pass the greatest absolute end frame already exposed by the studio,
    /// HUD or output queue. Keep it even if a subsequent view is shorter.
    /// True requires publishing assigned()[changed_from()..] before repaint.
    pub fn advance(
        &mut self,
        played_frame: u64,
        frozen_until_frame: u64,
    ) -> Result<bool, &'static str> {
        let t = &mut self.take;
        if t.closed || t.paused {
            return Ok(false);
        }
        if played_frame < t.frame {
            return Err(INVALID);
        }
        if t.timing.is_none() {
            t.timing = Some(self.pending);
            if self.series.timing != self.pending {
                self.series = Series {
                    timing: self.pending,
                    ..Series::default()
                };
            }
        }
        t.frame = played_frame;
        t.clock = ClockPhase::Source;
        if t.plan.is_none() {
            t.expire(&self.source, false)?;
            return Ok(false);
        }
        // Cover truncation of the original frame and scaling at up to 2x
        // duration, plus the rounding from the tempo map to microseconds.
        let end = frozen_until_frame.max(played_frame.saturating_add(u64::from(RATE) * 17 / 4));
        t.frozen_us = t.frozen_us.max(micros(end.saturating_add(4)));
        let now = micros(played_frame);
        let mut modified = false;
        loop {
            t.expire(&self.source, false)?;
            if now <= t.section.due_us
                || t.section.index + 1 == t.plan.as_ref().ok_or(INVALID)?.parts().len()
            {
                break;
            }
            t.review()?;
            let plan = t.plan.as_mut().ok_or(INVALID)?;
            modified |= plan.adapt(now, t.frozen_us) == Transition::Safe;
            t.section = Section::new(&self.source, plan, t.speed, t.section.index + 1)?;
        }
        if modified {
            let plan = t.plan.as_ref().ok_or(INVALID)?;
            t.total = plan.counts().human;
            t.changed_from = t.assigned.len();
            for (index, (&i, slot)) in self.source.mapping.iter().zip(&mut t.assigned).enumerate() {
                let human = plan.owners()[i] == Owner::Human;
                if human != *slot {
                    t.changed_from = t.changed_from.min(index);
                    *slot = human;
                }
            }
        }
        Ok(modified && t.changed_from < t.assigned.len())
    }

    /// A fresh key-down from the active window after advance at this frame.
    /// No synthetic accompaniment, OS repeats, key-up or repaint events.
    pub fn press(&mut self, pitch: u8, frame: u64) -> Result<Option<Match>, &'static str> {
        let t = &mut self.take;
        if t.closed || t.paused {
            return Ok(None);
        }
        if frame != t.frame || pitch > 127 || matches!(t.clock, ClockPhase::BeforeSource(_)) {
            return Err(INVALID);
        }
        let pitches = if t.virtual_keys {
            36..=96
        } else {
            self.source.profile.lowest..=self.source.profile.highest
        };
        if !pitches.contains(&pitch)
            || self
                .source
                .fixed
                .as_ref()
                .is_some_and(|clip| frame >= clip.duration(t.speed))
        {
            return Ok(None);
        }
        t.input_id = t.input_id.checked_add(1).ok_or(INVALID)?;
        let result = t
            .section
            .rhythm
            .observe(
                t.input_id,
                pitch,
                t.timing.ok_or(INVALID)?.score_ms(frame),
                true,
            )
            .map_err(|_| INVALID)?;
        if let Some(hit) = result {
            t.score.apply(hit.grade).map_err(|_| INVALID)?;
            t.journal.press(&self.source, t.speed, hit, pitch, frame);
        }
        Ok(result)
    }

    /// Only the natural terminal frame closes a take. The preview's 600 ms
    /// release exceeds the 380 ms grace period, even for the last note. A
    /// Game Assist owner obtains this same requirement from its preparation.
    pub fn finish(&mut self) -> Result<(), &'static str> {
        let t = &mut self.take;
        if t.closed {
            return Ok(());
        }
        if let Some(clip) = &self.source.fixed {
            if t.paused || t.frame < clip.duration(t.speed) {
                return Err(INVALID);
            }
            t.expire(&self.source, true)?;
            return t.conclude_fragment(&mut self.series);
        }
        if t.plan.is_none() {
            let last = self.source.ends.iter().copied().max().ok_or(INVALID)?;
            if t.paused || t.timing.is_none() || t.frame < scaled_frame(last, t.speed) {
                return Err(INVALID);
            }
            t.expire(&self.source, true)?;
            if t.score.results.expected() != t.total as u64 {
                return Err(INVALID);
            }
            t.closed = true;
            return Ok(());
        }
        if t.paused
            || micros(t.frame) <= t.section.due_us
            || t.section.index + 1 != t.plan.as_ref().ok_or(INVALID)?.parts().len()
            || t.score.results.expected() != t.total as u64
        {
            return Err(INVALID);
        }
        t.review()?;
        t.conclude(&mut self.series)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod review_tests;

#[cfg(test)]
mod virtual_skill_tests;

#[cfg(test)]
mod fragment_feedback_tests;
