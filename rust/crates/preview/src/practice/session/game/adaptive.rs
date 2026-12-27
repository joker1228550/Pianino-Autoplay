//! Exact, fresh Virtual Piano adaptive preparation. The immutable envelope
//! contains every physical variant; only the child scorer may later select
//! future phrases from it. This module owns no input or output endpoint.
use super::super::{ClockPhase, INVALID, MAX_REVIEW_PREROLL_FRAMES, Match, Series, Source};
use super::*;
use pianino_assist::{GameAdaptivePlan, Level};

const SCOPE: &str =
    "Для адаптивной игровой подготовки нужна новая целая партия Virtual Piano при темпе 100%.";

pub struct PreparedGameAdaptive {
    plan: GameAdaptivePlan,
    duration_frames: u64,
    max_program_edge_us: i64,
    last_possible_human_frame: u64,
    initial: Vec<bool>,
    source_identity: [u8; 32],
    tempo: pianino_midi::TempoMap,
    timing: Timing,
    pending: Timing,
}

fn fresh(session: &Session) -> bool {
    session.source.fixed.is_none()
        && session.take.plan.is_some()
        && session.take.virtual_keys
        && session.speed() == 100
        && session.take.timing.is_none()
        && !session.take.closed
        && !session.take.paused
        && session.take.clock == ClockPhase::Unstarted
        && session.take.frame == 0
        && session.take.input_id == 0
        && session.events().is_empty()
}

impl PreparedGameAdaptive {
    pub fn plan(&self) -> &GameAdaptivePlan {
        &self.plan
    }
    pub fn source_duration_frames(&self) -> u64 {
        self.duration_frames
    }
    pub fn max_program_edge_us(&self) -> i64 {
        self.max_program_edge_us
    }
    pub fn last_possible_human_frame(&self) -> u64 {
        self.last_possible_human_frame
    }
    pub fn assigned(&self) -> &[bool] {
        &self.initial
    }
    pub fn timing(&self) -> (f64, u64) {
        (
            f64::from_bits(self.timing.offset_bits),
            self.timing.identity,
        )
    }
    pub fn phrase_start_frame(&self, phrase: usize) -> Option<u64> {
        let range = self.plan.phrase(phrase, self.plan.selected())?.range();
        let us = self.plan.source().notes().get(range.start)?.start_us;
        u64::try_from((u128::from(us) * u128::from(RATE)).div_ceil(1_000_000)).ok()
    }
    fn same_source(&self, session: &Session) -> bool {
        session.source.identity == self.source_identity
            && session.source.tempo == self.tempo
            && session.source.fixed.is_none()
            && session.take.virtual_keys
            && session.speed() == 100
            && session.ceiling() == self.plan.selected()
            && session.virtual_skill_identity().as_deref() == self.plan.source().skill_identity()
    }
    pub fn matches(&self, session: &Session, song: &Song, effective_timing: (f64, u64)) -> bool {
        fresh(session)
            && self.same_source(session)
            && session.source.matches_song(song)
            && session.assigned() == self.initial
            && session.pending == self.pending
            && timing(effective_timing.0, effective_timing.1) == Ok(self.timing)
            && self
                .phrase_levels(session)
                .is_ok_and(|levels| levels.iter().all(|&level| level == self.plan.selected()))
    }
    /// Read only the Session-owned selected levels. The LocalPlan's prepared
    /// variants cannot be mutated through this API or supplied by the parent.
    pub fn phrase_levels<'a>(&self, session: &'a Session) -> Result<&'a [Level], &'static str> {
        if !self.same_source(session) {
            return Err(CONTEXT);
        }
        let local = session.take.plan.as_ref().ok_or(CONTEXT)?;
        if local.parts().len() != self.plan.phrase_count()
            || local.parts().iter().enumerate().any(|(index, range)| {
                self.plan
                    .phrase(index, self.plan.selected())
                    .is_none_or(|part| part.range() != *range)
            })
            || local
                .levels()
                .iter()
                .any(|&level| level > self.plan.selected())
        {
            return Err(CONTEXT);
        }
        Ok(local.levels())
    }
}

impl Session {
    /// A conservative unmeasured profile remains unmeasured. A supplied Skill
    /// retains its exact physical identity and fractional timing correction.
    pub fn adaptive_virtual(
        song: &Song,
        ceiling: Level,
        skill: Option<&Skill>,
    ) -> Result<Self, &'static str> {
        let source = match skill {
            Some(skill) => Source::with_virtual_skill(song, skill)?,
            None => Source::with_virtual_baseline(song)?,
        };
        let mut session = Self::prepare(source, ceiling, 100)?;
        session.take.virtual_keys = true;
        if let Some(skill) = skill {
            session.stage_skill(skill.offset_ms())?;
        }
        Ok(session)
    }

    pub fn prepare_game_adaptive_virtual(
        &self,
        song: &Song,
        mapping: &Layout,
        effective_timing: (f64, u64),
        lookahead_ms: u32,
        stop: &AtomicBool,
    ) -> Result<PreparedGameAdaptive, &'static str> {
        if stop.load(Ordering::Relaxed) {
            return Err("Подготовка игровой партии отменена.");
        }
        if !fresh(self) {
            return Err(SCOPE);
        }
        if !self.source.matches_song(song)
            || self.source.mapping.len() > pianino_assist::game_plan::MAX_ADAPTIVE_NOTES
        {
            return Err(CONTEXT);
        }
        let timing = timing(effective_timing.0, effective_timing.1)?;
        if self.source.virtual_skill.as_ref().is_some_and(|skill| {
            skill.offset_ms().to_bits() != timing.offset_bits || timing.identity != 0
        }) {
            return Err(CONTEXT);
        }
        let duration_frames = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .ok_or(CONTEXT)?;
        if duration_frames == 0 || duration_frames > u64::from(RATE) * 4 * 3600 {
            return Err(CONTEXT);
        }
        let mut notes = Vec::with_capacity(self.source.attacks.len());
        for (index, note) in self.source.attacks.iter().enumerate() {
            if index % 1024 == 0 && stop.load(Ordering::Relaxed) {
                return Err("Подготовка игровой партии отменена.");
            }
            let start = self.source.frames[index];
            let end = self.source.ends[index];
            if start >= end || end > duration_frames {
                return Err(CONTEXT);
            }
            notes.push(pianino_assist::PartNote {
                start_us: micros(start),
                end_us: micros(end),
                input: Skill::virtual_fingering(note.pitch),
                ..*note
            });
        }
        let local = self.take.plan.as_ref().ok_or(SCOPE)?;
        let plan = GameAdaptivePlan::from_virtual_canonical(
            local,
            &notes,
            mapping,
            self.source.virtual_skill.as_ref(),
            GameVirtualTiming {
                speed_percent: 100,
                offset_ms: effective_timing.0,
            },
            lookahead_ms,
            stop,
        )
        .map_err(|error| error.message())?;
        let mut max_program_edge_us = i64::MIN;
        let mut last_possible_human_frame = None;
        for phrase in 0..plan.phrase_count() {
            for level in Level::ALL {
                let part = plan.phrase(phrase, level).ok_or(CONTEXT)?;
                for edge in part.edges() {
                    max_program_edge_us = max_program_edge_us.max(edge.at_us);
                }
                for (index, owner) in part.range().zip(part.owners()) {
                    if *owner == Owner::Human {
                        let frame = self.source.frames[index];
                        last_possible_human_frame = Some(
                            last_possible_human_frame.map_or(frame, |old: u64| old.max(frame)),
                        );
                    }
                }
            }
        }
        if max_program_edge_us == i64::MIN {
            return Err(CONTEXT);
        }
        Ok(PreparedGameAdaptive {
            plan,
            duration_frames,
            max_program_edge_us,
            last_possible_human_frame: last_possible_human_frame.ok_or(CONTEXT)?,
            initial: self.assigned().to_vec(),
            source_identity: self.source.identity,
            tempo: self.source.tempo.clone(),
            timing,
            pending: self.pending,
        })
    }

    pub fn stage_prepared_game_adaptive_timing(
        &mut self,
        prepared: &PreparedGameAdaptive,
        song: &Song,
        effective_timing: (f64, u64),
    ) -> Result<(), &'static str> {
        if !prepared.matches(self, song, effective_timing) {
            return Err(CONTEXT);
        }
        self.pending = prepared.timing;
        Ok(())
    }

    /// The dedicated adaptive opening keeps the fixed-game pre-roll contract
    /// unchanged. Only this same admitted source may use the signed clock.
    pub fn advance_game_adaptive_pre_roll(
        &mut self,
        prepared: &PreparedGameAdaptive,
        frame: i64,
    ) -> Result<(), &'static str> {
        if frame >= 0
            || frame.unsigned_abs() > MAX_REVIEW_PREROLL_FRAMES
            || !prepared.same_source(self)
            || self.take.plan.is_none()
        {
            return Err(CONTEXT);
        }
        let t = &mut self.take;
        if t.closed || t.paused {
            return Err(CONTEXT);
        }
        match t.clock {
            ClockPhase::Source => return Err(CONTEXT),
            ClockPhase::BeforeSource(previous) if frame < previous => return Err(INVALID),
            ClockPhase::Unstarted if t.timing.is_some() || t.frame != 0 || t.input_id != 0 => {
                return Err(CONTEXT);
            }
            _ => {}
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
        t.clock = ClockPhase::BeforeSource(frame);
        t.expire(&self.source, false)
    }

    pub fn press_game_adaptive_pre_roll(
        &mut self,
        prepared: &PreparedGameAdaptive,
        pitch: u8,
        frame: i64,
    ) -> Result<Option<Match>, &'static str> {
        if frame >= 0
            || frame.unsigned_abs() > MAX_REVIEW_PREROLL_FRAMES
            || !prepared.same_source(self)
            || self.take.plan.is_none()
        {
            return Err(CONTEXT);
        }
        let t = &mut self.take;
        if t.closed || t.paused {
            return Ok(None);
        }
        if t.clock != ClockPhase::BeforeSource(frame) || pitch > 127 {
            return Err(INVALID);
        }
        if !(36..=96).contains(&pitch) {
            return Ok(None);
        }
        let next_id = t.input_id.checked_add(1).ok_or(INVALID)?;
        let hit = t
            .section
            .rhythm
            .observe(
                next_id,
                pitch,
                t.timing.ok_or(INVALID)?.score_signed_ms(frame),
                true,
            )
            .map_err(|_| INVALID)?;
        t.input_id = next_id;
        if let Some(hit) = hit {
            t.score.apply(hit.grade).map_err(|_| INVALID)?;
            t.journal
                .press_before_source(&self.source, t.speed, hit, pitch, frame.unsigned_abs());
        }
        Ok(hit)
    }
}

#[cfg(test)]
mod tests;
