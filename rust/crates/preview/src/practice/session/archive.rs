//! Immutable P03 evidence. An archive is data for a historical view, never a
//! Session, an input recorder, or permission to start another performance.
use super::{
    ClockPhase, Grade, Level, Problem, RATE, ReviewEvent, Score, Session, Song, millis,
    scaled_frame, signed_millis,
};
use std::{collections::BTreeSet, ops::Range};

pub const MAX_REVIEW_NOTES: usize = pianino_midi::MAX_NOTES;
pub const MAX_REVIEW_EVENTS: usize = 2 * MAX_REVIEW_NOTES;
pub const MAX_REVIEW_WINDOWS: usize = 65_536;
pub const MAX_REVIEW_FRAMES: u64 = RATE as u64 * 60 * 60 * 4;
/// The game scheduler's explicit source lead is a u16 number of milliseconds.
pub const MAX_REVIEW_PREROLL_FRAMES: u64 = (u16::MAX as u64 * RATE as u64).div_ceil(1000);
const BAD: &str = "Подробности не соответствуют сохранённой партии.";
const LIMIT: &str = "Подробности превышают допустимый объём или длительность.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewOutcome {
    Completed,
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewMode {
    Adaptive,
    Fixed,
    Fragment,
    /// Fixed input observed by the independent game owner. Historical data
    /// is never eligible for the local fixed-performance leaderboard.
    GameFixed,
    /// The independent game owner retained the actual level and ownership
    /// of every phrase. This is not a local fixed-performance record.
    GameAdaptive,
}

impl ReviewMode {
    pub fn is_game(self) -> bool {
        matches!(self, Self::GameFixed | Self::GameAdaptive)
    }

    pub fn is_adaptive(self) -> bool {
        matches!(self, Self::Adaptive | Self::GameAdaptive)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewTarget {
    /// The representative original note ID used by the scorer after unison folding.
    pub id: u64,
    pub pitch: u8,
    /// Original, unscaled frames, before subtracting the fragment origin.
    pub start: u64,
    pub end: u64,
    pub human: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewWindow {
    pub start: u64,
    pub end: u64,
    /// Absent for the existing four-second fallback. Never infer a meter.
    pub bar: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewPhrase {
    /// Half-open target indices, exactly as committed by the local planner.
    pub start: u32,
    pub end: u32,
    pub level: Level,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewPlan {
    pub source_duration: u64,
    pub range: Range<u64>,
    pub speed: u8,
    pub ceiling: Level,
    pub level: Level,
    pub mode: ReviewMode,
    pub virtual_keys: bool,
    pub hints: bool,
    /// Preserve the actual fractional legacy offset, not rounded microseconds.
    pub offset_ms: f64,
    pub timing_identity: u64,
    pub targets: Vec<ReviewTarget>,
    /// Original MIDI-note order -> target index, including folded unisons.
    pub mapping: Vec<u32>,
    pub windows: Vec<ReviewWindow>,
    /// Fixed songs and fragments have one scorer; adaptive takes retain
    /// their actual phrase boundaries and the level used in every phrase.
    pub phrases: Vec<ReviewPhrase>,
}

impl ReviewPlan {
    pub fn assigned(&self) -> Vec<bool> {
        self.mapping
            .iter()
            .map(|&i| self.targets.get(i as usize).is_some_and(|n| n.human))
            .collect()
    }

    pub fn duration(&self) -> u64 {
        scaled_frame(self.range.end.saturating_sub(self.range.start), self.speed)
    }

    /// Recheck a saved plan against the currently opened, original song.
    /// A valid archive can describe another song; neither its checksum nor
    /// an equally sized assignment mask authorizes applying it here.
    pub fn validate_song(&self, song: &Song) -> Result<(), &'static str> {
        self.validate()?;
        let source = super::Source::read(song, super::preset())?;
        if song.tempo_map.tick_to_frame(song.duration_ticks, RATE) != Some(self.source_duration)
            || source.mapping.len() != self.mapping.len()
            || source.attacks.len() != self.targets.len()
            || source
                .mapping
                .iter()
                .zip(&self.mapping)
                .any(|(&actual, &saved)| actual != saved as usize)
            || source.attacks.iter().zip(&self.targets).enumerate().any(
                |(index, (actual, saved))| {
                    actual.id != saved.id
                        || actual.pitch != saved.pitch
                        || source.frames[index] != saved.start
                        || source.ends[index] != saved.end
                },
            )
        {
            return Err(BAD);
        }
        let bars = song.bar_boundaries(RATE);
        let metered = bars.is_some();
        let edges = bars.unwrap_or_else(|| {
            (0..self.source_duration)
                .step_by(4 * RATE as usize)
                .chain([self.source_duration])
                .collect()
        });
        if edges.len() > MAX_REVIEW_WINDOWS + 1 {
            return Err(LIMIT);
        }
        let windows = edges.windows(2).enumerate().filter_map(|(index, pair)| {
            let start = pair[0].max(self.range.start);
            let end = pair[1].min(self.range.end);
            (start < end).then_some(ReviewWindow {
                start,
                end,
                bar: metered.then_some(index as u32 + 1),
            })
        });
        if !windows.eq(self.windows.iter().cloned()) {
            return Err(BAD);
        }
        Ok(())
    }

    /// Prepare a *new* fragment from the saved assignments. Historical
    /// attacks, score and progress never enter this new Session.
    pub fn exercise(&self, song: &Song, range: Range<u64>) -> Result<Session, &'static str> {
        self.exercise_profile(song, range, None, false)
    }

    /// The owner first verifies the saved input context against the currently
    /// selected unmeasured Virtual keyboard. The archive does not select or
    /// grant that keyboard by itself.
    pub fn exercise_virtual(
        &self,
        song: &Song,
        range: Range<u64>,
    ) -> Result<Session, &'static str> {
        self.exercise_profile(song, range, None, true)
    }

    /// The caller verifies the saved input digest against this exact Skill
    /// before admission. A review alone never grants a keyboard capability.
    pub fn exercise_with_virtual_skill(
        &self,
        song: &Song,
        range: Range<u64>,
        skill: &pianino_assist::fixed::Skill,
    ) -> Result<Session, &'static str> {
        self.exercise_profile(song, range, Some(skill), false)
    }

    fn exercise_profile(
        &self,
        song: &Song,
        range: Range<u64>,
        skill: Option<&pianino_assist::fixed::Skill>,
        virtual_baseline: bool,
    ) -> Result<Session, &'static str> {
        self.validate_song(song)?;
        if range.is_empty() || range.start < self.range.start || range.end > self.range.end {
            return Err(BAD);
        }
        let mut session = if let Some(skill) = skill {
            Session::exercise_with_virtual_skill(
                song,
                &self.assigned(),
                range,
                self.ceiling,
                self.speed,
                skill,
            )?
        } else if virtual_baseline {
            Session::exercise_virtual(song, &self.assigned(), range, self.ceiling, self.speed)?
        } else {
            Session::exercise(song, &self.assigned(), range, self.ceiling, self.speed)?
        };
        session.stage_exercise_timing(self.offset_ms, self.timing_identity)?;
        session.set_hints(self.hints);
        Ok(session)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.mapping.is_empty()
            || self.mapping.len() > MAX_REVIEW_NOTES
            || self.targets.is_empty()
            || self.targets.len() > self.mapping.len()
            || self.windows.is_empty()
            || self.windows.len() > MAX_REVIEW_WINDOWS
            || self.phrases.is_empty()
            || self.phrases.len() > MAX_REVIEW_NOTES
            || self.source_duration == 0
            || self.source_duration > MAX_REVIEW_FRAMES
            || self.duration() > MAX_REVIEW_FRAMES
        {
            return Err(LIMIT);
        }
        if self.range.is_empty()
            || self.range.end > self.source_duration
            || !matches!(self.speed, 50 | 70 | 85 | 100)
            || self.level > self.ceiling
            || !self.offset_ms.is_finite()
            || self.offset_ms.abs() > 250.0
            || (self.mode != ReviewMode::Fragment && self.range != (0..self.source_duration))
            || (self.virtual_keys && self.mode != ReviewMode::Fixed && !self.mode.is_game())
            || (self.mode.is_game() && !self.virtual_keys)
        {
            return Err(BAD);
        }
        let mut used = vec![false; self.targets.len()];
        for &index in &self.mapping {
            let slot = used.get_mut(index as usize).ok_or(BAD)?;
            *slot = true;
        }
        if used.contains(&false) {
            return Err(BAD);
        }
        let mut ids = BTreeSet::new();
        let mut previous_start = 0;
        for (index, target) in self.targets.iter().enumerate() {
            if target.id >= self.mapping.len() as u64
                || !ids.insert(target.id)
                || self.mapping[target.id as usize] != index as u32
                || target.pitch > 127
                || target.start < previous_start
                || target.start > target.end
                || target.end > self.source_duration
                || (target.human && !self.range.contains(&target.start))
            {
                return Err(BAD);
            }
            previous_start = target.start;
        }
        if !self.targets.iter().any(|n| n.human)
            || (self.mode != ReviewMode::Fragment && self.targets.iter().all(|n| n.human))
        {
            return Err(BAD);
        }
        let mut next_target = 0;
        for phrase in &self.phrases {
            if phrase.start != next_target
                || phrase.start >= phrase.end
                || phrase.end as usize > self.targets.len()
                || phrase.level > self.ceiling
            {
                return Err(BAD);
            }
            next_target = phrase.end;
        }
        if next_target as usize != self.targets.len()
            || (!self.mode.is_adaptive()
                && (self.phrases.len() != 1 || self.phrases[0].level != self.level))
        {
            return Err(BAD);
        }
        let mut edge = self.range.start;
        let mut previous_bar = None;
        let metered = self.windows[0].bar.is_some();
        for window in &self.windows {
            if window.start != edge
                || window.start >= window.end
                || window.end > self.range.end
                || window.bar.is_some() != metered
                || window.bar == Some(0)
                || previous_bar.is_some_and(|bar: u32| bar.checked_add(1) != window.bar)
            {
                return Err(BAD);
            }
            edge = window.end;
            previous_bar = window.bar;
        }
        if edge != self.range.end {
            return Err(BAD);
        }
        Ok(())
    }

    /// Identical per-pitch 49% spacing to Rhythm. The neighbor relation is
    /// local to a committed phrase, not the whole adaptive performance.
    fn hit_windows(&self) -> Result<Vec<f64>, &'static str> {
        let mut windows = vec![130.0_f64; self.targets.len()];
        for phrase in &self.phrases {
            let mut previous = [None::<usize>; 128];
            for index in phrase.start as usize..phrase.end as usize {
                let target = &self.targets[index];
                if !target.human {
                    continue;
                }
                let lane = &mut previous[target.pitch as usize];
                if let Some(before) = lane.replace(index) {
                    let at = |i: usize| {
                        millis(scaled_frame(
                            self.targets[i].start - self.range.start,
                            self.speed,
                        ))
                    };
                    let gap = at(index) - at(before);
                    if gap <= 0.0 {
                        return Err(BAD);
                    }
                    let narrow = gap * 0.49;
                    windows[index] = windows[index].min(narrow);
                    windows[before] = windows[before].min(narrow);
                }
            }
        }
        Ok(windows)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewSnapshot {
    pub plan: ReviewPlan,
    pub events: Vec<ReviewEvent>,
    pub score: Score,
    pub outcome: ReviewOutcome,
    pub reached_frame: u64,
    /// A strictly negative reached position for an interrupted pre-roll.
    /// Requires reached_frame == 0 and is never used for Completed evidence.
    pub reached_before_source: Option<u64>,
}

impl ReviewSnapshot {
    pub fn reached_source_frame(&self) -> Option<i64> {
        match self.reached_before_source {
            Some(before) if before != 0 && self.reached_frame == 0 => {
                i64::try_from(before).ok()?.checked_neg()
            }
            None => i64::try_from(self.reached_frame).ok(),
            _ => None,
        }
    }

    /// Validate relationships, not just the outer checksum. Grades belong to
    /// actual targets; each target resolves at most once; score is recomputed.
    pub fn validate(&self) -> Result<(), &'static str> {
        self.plan.validate()?;
        if self.events.is_empty()
            || self.events.len() > MAX_REVIEW_EVENTS
            || self.reached_frame > self.plan.duration().saturating_add(crate::RELEASE)
        {
            return Err(LIMIT);
        }
        let reached = self.reached_source_frame().ok_or(BAD)?;
        if let Some(before) = self.reached_before_source {
            if before > MAX_REVIEW_PREROLL_FRAMES || self.outcome != ReviewOutcome::Interrupted {
                return Err(BAD);
            }
        }
        let signed = self.reached_before_source.is_some()
            || self
                .events
                .iter()
                .any(|event| event.actual_before_source.is_some());
        if signed
            && ((self.plan.mode != ReviewMode::Fixed && !self.plan.mode.is_game())
                || !self.plan.virtual_keys
                || self.plan.range != (0..self.plan.source_duration))
        {
            return Err(BAD);
        }
        let hit_windows = self.plan.hit_windows()?;
        let mut resolved = BTreeSet::new();
        let mut score = Score::default();
        let mut actual_frame = None;
        for (index, event) in self.events.iter().enumerate() {
            if event.id != index as u64 + 1 {
                return Err(BAD);
            }
            if event.actual_frame.is_some() || event.actual_before_source.is_some() {
                let frame = event.actual_source_frame().ok_or(BAD)?;
                if frame > reached
                    || event
                        .actual_before_source
                        .is_some_and(|before| before > MAX_REVIEW_PREROLL_FRAMES)
                    || actual_frame.is_some_and(|old| frame < old)
                {
                    return Err(BAD);
                }
                actual_frame = Some(frame);
            }
            match event.grade {
                Grade::Wrong => {
                    if event.attack_id.is_some()
                        || event.expected_frame.is_some()
                        || event.expected_pitch.is_some()
                        || event.error_ms.is_some()
                        || event.actual_source_frame().is_none()
                        || event.actual_pitch.is_none_or(|p| p > 127)
                    {
                        return Err(BAD);
                    }
                }
                grade => {
                    let id = event.attack_id.ok_or(BAD)?;
                    let slot = *self
                        .plan
                        .mapping
                        .get(usize::try_from(id).map_err(|_| BAD)?)
                        .ok_or(BAD)? as usize;
                    let target = &self.plan.targets[slot];
                    if target.id != id || !target.human || !resolved.insert(id) {
                        return Err(BAD);
                    }
                    let expected =
                        scaled_frame(target.start - self.plan.range.start, self.plan.speed);
                    if event.expected_pitch != Some(target.pitch)
                        || event.expected_frame != Some(expected)
                    {
                        return Err(BAD);
                    }
                    if grade == Grade::Miss {
                        if event.actual_frame.is_some()
                            || event.actual_before_source.is_some()
                            || event.actual_pitch.is_some()
                            || event.error_ms.is_some()
                        {
                            return Err(BAD);
                        }
                        if self.outcome == ReviewOutcome::Interrupted
                            && signed_millis(reached) - self.plan.offset_ms
                                <= millis(expected) + hit_windows[slot]
                        {
                            return Err(BAD);
                        }
                    } else {
                        let frame = event.actual_source_frame().ok_or(BAD)?;
                        let delta = signed_millis(frame) - self.plan.offset_ms - millis(expected);
                        let error = event.error_ms.ok_or(BAD)?;
                        let classified = if delta.abs() <= 40.0 {
                            Grade::Perfect
                        } else if delta.abs() <= 85.0 {
                            Grade::Great
                        } else {
                            Grade::Good
                        };
                        if event.actual_pitch != Some(target.pitch)
                            || !error.is_finite()
                            || error != delta
                            || delta.abs() > hit_windows[slot]
                            || grade != classified
                        {
                            return Err(BAD);
                        }
                    }
                }
            }
            score.apply(event.grade).map_err(|_| BAD)?;
        }
        if score != self.score
            || (self.outcome == ReviewOutcome::Completed
                && (resolved.len() != self.plan.targets.iter().filter(|n| n.human).count()
                    || self.reached_frame
                        < self
                            .plan
                            .targets
                            .iter()
                            .filter(|n| n.human)
                            .map(|n| scaled_frame(n.start - self.plan.range.start, self.plan.speed))
                            .max()
                            .unwrap_or(0)))
        {
            return Err(BAD);
        }
        Ok(())
    }

    /// Use the same P03 ranking on the retained musical clock. No current
    /// document, Session, keyboard, or audio device participates in reading it.
    pub fn problems(&self) -> Result<Vec<Problem>, &'static str> {
        self.validate()?;
        let origin = self.plan.range.start;
        let mut edges: Vec<_> = self.plan.windows.iter().map(|w| w.start - origin).collect();
        edges.push(self.plan.range.end - origin);
        let mut problems = super::review::ranked(&self.events, self.plan.speed, &edges, false);
        for part in &mut problems {
            part.start += origin;
            part.end += origin;
            part.bar = self
                .plan
                .windows
                .iter()
                .find(|w| w.start == part.start)
                .and_then(|w| w.bar)
                .map(|v| v as usize);
        }
        Ok(problems)
    }
}

impl Session {
    /// Immutable exact plan for a prospective or historical take. This
    /// neither starts a Session nor admits capture. The caller must bind the
    /// supplied timing before any input is evaluated.
    pub fn review_plan(&self, song: &Song, timing: (f64, u64)) -> Result<ReviewPlan, &'static str> {
        if !self.source.matches_song(song) {
            return Err(BAD);
        }
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .ok_or(BAD)?;
        let range = self
            .source
            .fixed
            .as_ref()
            .map_or(0..duration, |p| p.range.clone());
        let bars = song.bar_boundaries(RATE);
        let metered = bars.is_some();
        let edges = bars.unwrap_or_else(|| {
            (0..duration)
                .step_by(4 * RATE as usize)
                .chain([duration])
                .collect()
        });
        if edges.len() > MAX_REVIEW_WINDOWS + 1 {
            return Err(LIMIT);
        }
        let windows = edges
            .windows(2)
            .enumerate()
            .filter_map(|(index, pair)| {
                let start = pair[0].max(range.start);
                let end = pair[1].min(range.end);
                (start < end).then_some(ReviewWindow {
                    start,
                    end,
                    bar: metered.then_some(index as u32 + 1),
                })
            })
            .collect();
        let targets = self
            .source
            .attacks
            .iter()
            .enumerate()
            .map(|(index, n)| ReviewTarget {
                id: n.id,
                pitch: n.pitch,
                start: self.source.frames[index],
                end: self.source.ends[index],
                human: self.take.assigned[n.id as usize],
            })
            .collect();
        let phrases = self.take.plan.as_ref().map_or_else(
            || {
                vec![ReviewPhrase {
                    start: 0,
                    end: self.source.attacks.len() as u32,
                    level: self.level(),
                }]
            },
            |plan| {
                plan.parts()
                    .iter()
                    .zip(plan.levels())
                    .map(|(part, &level)| ReviewPhrase {
                        start: part.start as u32,
                        end: part.end as u32,
                        level,
                    })
                    .collect()
            },
        );
        let plan = ReviewPlan {
            source_duration: duration,
            range,
            speed: self.speed(),
            ceiling: self.ceiling(),
            level: self.level(),
            mode: if self.source.fixed.is_some() {
                ReviewMode::Fragment
            } else if self.fixed_song() {
                ReviewMode::Fixed
            } else if self.take.plan.is_some() && self.take.virtual_keys {
                ReviewMode::GameAdaptive
            } else {
                ReviewMode::Adaptive
            },
            virtual_keys: self.take.virtual_keys,
            hints: self.hints,
            offset_ms: timing.0,
            timing_identity: timing.1,
            targets,
            mapping: self.source.mapping.iter().map(|&i| i as u32).collect(),
            windows,
            phrases,
        };
        plan.validate()?;
        Ok(plan)
    }

    /// Capture a selected completed take, or a stopped take immediately
    /// before cancel() clears its in-memory events. This cannot revive a take.
    pub fn review_snapshot(
        &self,
        song: &Song,
        outcome: ReviewOutcome,
    ) -> Result<ReviewSnapshot, &'static str> {
        if !self.source.matches_song(song)
            || (outcome == ReviewOutcome::Completed && !self.take.closed)
            || (outcome == ReviewOutcome::Interrupted && self.take.closed)
        {
            return Err(BAD);
        }
        if !self.take.journal.complete() {
            return Err("Полный журнал разбора недоступен: превышен лимит событий или памяти.");
        }
        if self.events().is_empty() || self.events().len() > MAX_REVIEW_EVENTS {
            return Err(LIMIT);
        }
        let timing = self.take.timing.ok_or("Исполнение ещё не началось.")?;
        let snapshot = ReviewSnapshot {
            plan: self.review_plan(song, (f64::from_bits(timing.offset_bits), timing.identity))?,
            events: self.events().to_vec(),
            score: self.score(),
            outcome,
            reached_frame: self.take.frame,
            reached_before_source: match self.take.clock {
                ClockPhase::BeforeSource(frame) => Some(frame.unsigned_abs()),
                _ => None,
            },
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::song;
    use super::*;

    fn frame(ms: u64) -> u64 {
        ms * u64::from(RATE) / 1000
    }

    fn completed() -> (Song, Session) {
        let song =
            song((0..5).flat_map(|i| [(500 + i * 1000, 36), (500 + i * 1000, 60 + i as u8)]));
        let mut session = Session::new(&song, "easy", 100).unwrap();
        for (ms, pitch) in [(440, 60), (1500, 61), (2600, 62), (4200, 69), (4500, 64)] {
            session.advance(frame(ms), frame(ms) + 2048).unwrap();
            session.press(pitch, frame(ms)).unwrap();
        }
        let end = frame(4600) + crate::RELEASE;
        session.advance(end, end).unwrap();
        session.finish().unwrap();
        (song, session)
    }

    #[test]
    fn saved_plan_repeat_is_a_fresh_fragment_with_exact_owners_and_no_old_score() {
        let (song, original) = completed();
        let archive = original
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap();
        let before = archive.clone();
        let problem = &archive.problems().unwrap()[0];
        let range = problem.start..problem.end;
        let mut fresh = archive.plan.exercise(&song, range.clone()).unwrap();
        assert_eq!(fresh.score(), Score::default());
        assert!(fresh.events().is_empty());
        assert!(!fresh.fixed_song(), "a retry cannot become a fixed ranking");
        assert_eq!(fresh.speed(), archive.plan.speed);
        assert_eq!(fresh.ceiling(), archive.plan.ceiling);
        assert!(fresh.applied_offset_ms().is_none());
        for (index, &slot) in archive.plan.mapping.iter().enumerate() {
            let target = &archive.plan.targets[slot as usize];
            assert_eq!(
                fresh.assigned()[index],
                target.human && range.contains(&target.start)
            );
        }
        fresh.advance(0, 2048).unwrap();
        assert_eq!(fresh.applied_offset_ms(), Some(archive.plan.offset_ms));
        assert_eq!(archive, before);
        assert_eq!(original.score(), before.score);
        assert_eq!(original.events(), before.events);
    }

    #[test]
    fn saved_plan_repeat_refuses_same_size_wrong_song_mapping_and_measure_windows() {
        let (song, original) = completed();
        let plan = original
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap()
            .plan;
        for mutate in [
            |s: &mut Song| s.notes[1].pitch += 1,
            |s: &mut Song| s.notes[1].start_tick += 1,
            |s: &mut Song| s.notes[1].end_tick += 1,
            |s: &mut Song| s.duration_ticks += 1,
        ] {
            let mut changed = song.clone();
            mutate(&mut changed);
            assert!(plan.exercise(&changed, plan.range.clone()).is_err());
        }
        let mut wrong_mapping = plan.clone();
        wrong_mapping.mapping.swap(0, 1);
        assert!(wrong_mapping.validate_song(&song).is_err());
        let mut wrong_windows = plan.clone();
        for (index, window) in wrong_windows.windows.iter_mut().enumerate() {
            window.bar = Some(index as u32 + 1);
        }
        assert!(wrong_windows.validate().is_ok());
        assert!(wrong_windows.validate_song(&song).is_err());
        assert!(plan.exercise(&song, 0..plan.source_duration + 1).is_err());
        assert!(plan.exercise(&song, 0..0).is_err());
    }

    #[test]
    fn saved_plan_repeat_checks_the_representative_of_a_folded_unison() {
        let mut song = song([(500, 36), (500, 60), (500, 60), (1500, 36), (1500, 62)]);
        song.notes[2].end_tick = 700;
        song.notes[2].end_us = 700_000;
        let mut original = Session::new(&song, "easy", 100).unwrap();
        original.advance(frame(500), frame(500) + 2048).unwrap();
        original.press(60, frame(500)).unwrap();
        let archive = original
            .review_snapshot(&song, ReviewOutcome::Interrupted)
            .unwrap();
        assert_eq!(archive.plan.mapping[1], archive.plan.mapping[2]);
        assert_eq!(archive.plan.targets[archive.plan.mapping[1] as usize].id, 2);
        let fresh = archive
            .plan
            .exercise(&song, archive.plan.range.clone())
            .unwrap();
        assert!(fresh.assigned()[1] && fresh.assigned()[2]);
        song.notes[1].end_tick = 701;
        song.notes[1].end_us = 701_000;
        assert!(archive.plan.validate_song(&song).is_err());
    }

    #[test]
    fn saved_plan_repeat_keeps_fractional_timing_and_rejects_nonfragment_staging() {
        let (song, mut original) = completed();
        let plan = original
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap()
            .plan;
        assert!(original.stage_exercise_timing(-12.3456789, 7).is_err());
        let mut fresh = plan.exercise(&song, plan.range.clone()).unwrap();
        assert!(fresh.stage_exercise_timing(f64::NAN, 7).is_err());
        assert!(fresh.stage_exercise_timing(250.0001, 7).is_err());
        fresh.stage_exercise_timing(-12.3456789, 7).unwrap();
        fresh.advance(0, 2048).unwrap();
        assert_eq!(fresh.applied_offset_ms(), Some(-12.3456789));
        assert_eq!(fresh.applied_timing(), Some((-12.3456789, 7)));
        fresh.restart(70).unwrap();
        fresh.advance(0, 2048).unwrap();
        assert_eq!(fresh.applied_offset_ms(), Some(-12.3456789));
        assert_eq!(fresh.applied_timing(), Some((-12.3456789, 7)));
    }

    #[test]
    fn saved_plan_repeat_keeps_a_partial_first_window_inside_the_saved_fragment() {
        let (song, original) = completed();
        let mut clip = Session::exercise(
            &song,
            original.assigned(),
            frame(700)..frame(3600),
            original.ceiling(),
            70,
        )
        .unwrap();
        clip.advance(0, 2048).unwrap();
        clip.press(84, 0).unwrap();
        let archive = clip
            .review_snapshot(&song, ReviewOutcome::Interrupted)
            .unwrap();
        assert_eq!(archive.plan.windows[0].start, frame(700));
        assert_eq!(archive.plan.windows.last().unwrap().end, frame(3600));
        let fresh = archive
            .plan
            .exercise(&song, archive.plan.range.clone())
            .unwrap();
        assert_eq!(fresh.speed(), 70);
        assert!(fresh.events().is_empty());
        assert!(archive.plan.exercise(&song, 0..frame(3600)).is_err());
    }

    #[test]
    fn complete_review_refuses_changed_original_identity_even_with_same_folded_attacks() {
        let (song, session) = completed();
        let snapshot = session
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap();
        let report = session.review(&song);
        assert!(!report.is_empty());
        let mutations: [fn(&mut Song); 10] = [
            |s| s.notes[0].end_us -= 1,
            |s| s.notes[0].end_tick -= 1,
            |s| s.notes[0].velocity ^= 1,
            |s| s.notes[0].release_velocity ^= 1,
            |s| s.notes[0].port ^= 1,
            |s| s.notes[0].channel ^= 1,
            |s| s.notes[0].attack_event_order ^= 1,
            |s| s.notes[0].release_event_order ^= 1,
            |s| s.duration_ticks += 1,
            |s| s.track_count += 1,
        ];
        for change in mutations {
            let mut foreign = song.clone();
            change(&mut foreign);
            assert!(session.review(&foreign).is_empty());
            assert!(
                session
                    .review_snapshot(&foreign, ReviewOutcome::Completed)
                    .is_err()
            );
        }
        assert_eq!(session.review(&song.clone()), report);
        assert_eq!(
            session
                .review_snapshot(&song, ReviewOutcome::Completed)
                .unwrap(),
            snapshot
        );

        let mut folded = song.clone();
        let mut short = folded.notes[0].clone();
        short.end_tick -= 1;
        short.end_us -= 1;
        folded.notes.insert(1, short);
        let mut take = Session::new(&folded, "easy", 100).unwrap();
        take.advance(frame(500), frame(500) + 2048).unwrap();
        take.press(60, frame(500)).unwrap();
        assert!(
            take.review_snapshot(&folded, ReviewOutcome::Interrupted)
                .is_ok()
        );
        // The longest folded note and its displayed attack stay unchanged.
        folded.notes[1].end_us -= 1;
        assert!(
            take.review_snapshot(&folded, ReviewOutcome::Interrupted)
                .is_err()
        );
    }

    #[test]
    fn saved_review_preserves_score_events_assignments_and_problem_order() {
        let (song, session) = completed();
        let before = session.score();
        let archive = session
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap();
        assert_eq!(archive.events, session.events());
        assert_eq!(archive.score, before);
        assert_eq!(archive.plan.assigned(), session.assigned());
        assert_eq!(archive.problems().unwrap(), session.review(&song));
        assert_eq!(session.score(), before);
        assert_eq!(archive.events[0].error_ms, Some(-60.0));
        assert_eq!(archive.events[2].error_ms, Some(100.0));
    }

    #[test]
    fn interruption_keeps_only_resolved_music_and_cancellation_cannot_recreate_it() {
        let song =
            song((0..5).flat_map(|i| [(500 + i * 1000, 36), (500 + i * 1000, 60 + i as u8)]));
        let mut session = Session::new(&song, "easy", 100).unwrap();
        session.advance(frame(500), frame(500) + 2048).unwrap();
        session.press(60, frame(500)).unwrap();
        assert!(
            session
                .review_snapshot(&song, ReviewOutcome::Completed)
                .is_err()
        );
        let partial = session
            .review_snapshot(&song, ReviewOutcome::Interrupted)
            .unwrap();
        assert_eq!(partial.events.len(), 1);
        assert_eq!(partial.score.results.miss, 0);
        session.cancel();
        assert!(
            session
                .review_snapshot(&song, ReviewOutcome::Interrupted)
                .is_err()
        );
        assert!(
            session
                .review_snapshot(&song, ReviewOutcome::Completed)
                .is_err()
        );
        assert_eq!(partial.events.len(), 1);
    }

    #[test]
    fn mismatched_note_score_assignment_delta_and_duplicate_resolution_are_refused() {
        let (song, session) = completed();
        let good = session
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap();
        let mut other = song.clone();
        other.notes[1].pitch += 1;
        assert!(
            session
                .review_snapshot(&other, ReviewOutcome::Completed)
                .is_err()
        );
        for mutate in [
            |s: &mut ReviewSnapshot| s.score.points += 1,
            |s: &mut ReviewSnapshot| s.events[0].expected_pitch = Some(80),
            |s: &mut ReviewSnapshot| s.events[0].error_ms = Some(f64::NAN),
            |s: &mut ReviewSnapshot| s.events[0].error_ms = Some(60.0),
            |s: &mut ReviewSnapshot| s.events[0].actual_frame = Some(u64::MAX),
            |s: &mut ReviewSnapshot| s.plan.targets[1].human = false,
            |s: &mut ReviewSnapshot| s.plan.mapping[1] = u32::MAX,
            |s: &mut ReviewSnapshot| s.plan.windows[0].end -= 1,
            |s: &mut ReviewSnapshot| s.plan.range.end = u64::MAX,
            |s: &mut ReviewSnapshot| s.plan.phrases[0].end = u32::MAX,
            |s: &mut ReviewSnapshot| {
                s.plan.windows[0].bar = Some(u32::MAX);
                s.plan.windows[1].bar = Some(1);
            },
        ] {
            let mut invalid = good.clone();
            mutate(&mut invalid);
            assert!(invalid.validate().is_err());
        }
        let mut duplicate = good.clone();
        duplicate.events[1] = duplicate.events[0];
        duplicate.events[1].id = 2;
        assert!(duplicate.validate().is_err());
    }

    #[test]
    fn same_pitch_49_percent_window_refuses_regraded_perfect_and_good() {
        for (gap, forbidden, expected_grade) in [(60, 40, Grade::Perfect), (200, 100, Grade::Good)]
        {
            let song = song([
                (500, 36),
                (500, 60),
                (500 + gap, 36),
                (500 + gap, 60),
                (1500, 36),
                (1500, 64),
            ]);
            let mut session = Session::new(&song, "easy", 100).unwrap();
            let chart: Vec<_> = song
                .notes
                .iter()
                .enumerate()
                .map(|(i, n)| pianino_assist::fixed::Assignment {
                    id: i as i64 + 1,
                    pitch: i32::from(n.pitch),
                    key: i32::from(n.pitch),
                    modifier: 0,
                    key_position: i32::from(n.pitch),
                    start_ms: n.start_us as f64 / 1000.0,
                    duration_ms: 100.0,
                    owner: if n.pitch == 36 { 1 } else { 0 },
                    auto_supported: true,
                })
                .collect();
            session.restart_virtual(100, &chart).unwrap();
            for (ms, pitch) in [(500, 60), (500 + gap, 60), (1500, 64)] {
                session.advance(frame(ms), frame(ms) + 2048).unwrap();
                session.press(pitch, frame(ms)).unwrap();
            }
            let end = frame(1600) + crate::RELEASE;
            session.advance(end, end).unwrap();
            session.finish().unwrap();
            let mut snapshot = session
                .review_snapshot(&song, ReviewOutcome::Completed)
                .unwrap();
            snapshot.events[0].actual_frame = Some(frame(500 + forbidden));
            snapshot.events[0].error_ms = Some(forbidden as f64);
            snapshot.events[0].grade = expected_grade;
            snapshot.score = Score::default();
            for event in &snapshot.events {
                snapshot.score.apply(event.grade).unwrap();
            }
            assert!(
                snapshot.validate().is_err(),
                "gap {gap}, forged delta {forbidden}"
            );
        }
    }
}
