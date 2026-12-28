//! P02 uses the selected attacks exactly as heard in P03. The user can
//! change the hand or speed before starting, never the mask during a take.
use super::{
    Attack, Level, RATE, Range, Rhythm, Section, Session, Song, Source, millis, preset,
    scaled_frame,
};
use std::collections::VecDeque;

pub(in crate::practice) struct Fragment {
    pub(super) range: Range<u64>,
    pub(super) human: Vec<bool>,
    pub(super) count: usize,
}

impl Session {
    /// Preserve the selected take's exact timing profile for a new exercise.
    /// This only stages future scoring; it cannot revive old events or score.
    pub fn stage_exercise_timing(
        &mut self,
        offset_ms: f64,
        identity: u64,
    ) -> Result<(), &'static str> {
        if self.source.fixed.is_none() || !offset_ms.is_finite() || offset_ms.abs() > 250.0 {
            return Err(super::INVALID);
        }
        self.pending = super::Timing {
            offset_bits: offset_ms.to_bits(),
            identity,
        };
        Ok(())
    }

    /// Supply the full original MIDI, a mask in MIDI order and a half-open
    /// range in original frames. All subsequent positions are clip-local.
    /// A sustained note from before the left boundary remains in the mix.
    pub fn exercise(
        song: &Song,
        assigned: &[bool],
        range: Range<u64>,
        level: Level,
        speed: u8,
    ) -> Result<Self, &'static str> {
        Self::exercise_source(
            song,
            Source::read(song, preset())?,
            assigned,
            range,
            level,
            speed,
        )
    }

    /// Fixed-mask exercise for the explicitly selected piano61-v1 keyboard
    /// with its unmeasured conservative capacity. This does not create or
    /// claim a measured Skill identity.
    pub fn exercise_virtual(
        song: &Song,
        assigned: &[bool],
        range: Range<u64>,
        level: Level,
        speed: u8,
    ) -> Result<Self, &'static str> {
        Self::exercise_source(
            song,
            Source::with_virtual_baseline(song)?,
            assigned,
            range,
            level,
            speed,
        )
    }

    /// Build a fixed-mask exercise using the same immutable measured input
    /// profile as the selected take. No score, adaptive streak or offer moves
    /// into the new exercise, and a faster unsafe mask is refused unchanged.
    pub fn exercise_like(
        &self,
        song: &Song,
        assigned: &[bool],
        range: Range<u64>,
        level: Level,
        speed: u8,
    ) -> Result<Self, &'static str> {
        if !self.source.matches_song(song) {
            return Err("Фрагмент относится к другой версии композиции");
        }
        let mut session = if let Some(skill) = &self.source.virtual_skill {
            Self::exercise_with_virtual_skill(song, assigned, range, level, speed, skill)?
        } else if self.source.virtual_baseline || self.take.virtual_keys {
            Self::exercise_virtual(song, assigned, range, level, speed)?
        } else {
            Self::exercise(song, assigned, range, level, speed)?
        };
        let timing = self.take.timing.unwrap_or(self.pending);
        session.stage_exercise_timing(f64::from_bits(timing.offset_bits), timing.identity)?;
        session.set_hints(self.hints);
        Ok(session)
    }

    /// The owner of a saved review must first verify that this profile and
    /// piano61-v1 input context match its recorded identity. The supplied mask
    /// is then verified, never regenerated from the current difficulty.
    pub fn exercise_with_virtual_skill(
        song: &Song,
        assigned: &[bool],
        range: Range<u64>,
        level: Level,
        speed: u8,
        skill: &pianino_assist::fixed::Skill,
    ) -> Result<Self, &'static str> {
        let mut session = Self::exercise_source(
            song,
            Source::with_virtual_skill(song, skill)?,
            assigned,
            range,
            level,
            speed,
        )?;
        session.stage_skill(skill.offset_ms())?;
        Ok(session)
    }

    fn exercise_source(
        song: &Song,
        mut source: Source,
        assigned: &[bool],
        range: Range<u64>,
        level: Level,
        speed: u8,
    ) -> Result<Self, &'static str> {
        let end = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .ok_or("Неизвестна длина композиции")?;
        if range.is_empty() || range.end > end || song.notes.len() != assigned.len() {
            return Err("Проверьте границы фрагмента и версию партии");
        }
        let mut human = vec![false; source.attacks.len()];
        for (&i, &wanted) in source.mapping.iter().zip(assigned) {
            if wanted && range.contains(&source.frames[i]) {
                human[i] = true;
            }
        }
        let count = human.iter().filter(|&&h| h).count();
        if count == 0 {
            return Err("На этом отрезке нет нот выбранной партии");
        }
        source.fixed = Some(Fragment {
            range,
            human,
            count,
        });
        Self::prepare(source, level, speed)
    }
}

impl Fragment {
    pub(super) fn duration(&self, speed: u8) -> u64 {
        scaled_frame(self.range.end - self.range.start, speed)
    }

    /// Use the actual keyboard capacity regardless of difficulty label.
    /// The score and the mixer use the same frame rounding and start origin.
    pub(super) fn section(&self, source: &Source, speed: u8) -> Result<Section, &'static str> {
        if !matches!(speed, 50 | 70 | 85 | 100) || self.duration(speed) > u64::from(RATE) * 14_400 {
            return Err("Выберите допустимую скорость и отрезок до четырёх часов");
        }
        let baseline = pianino_assist::fixed::Skill::default();
        if let Some(skill) = source
            .virtual_skill
            .as_ref()
            .or(source.virtual_baseline.then_some(&baseline))
        {
            let clip_end_us =
                u64::try_from((u128::from(self.range.end) * 1_000_000).div_ceil(u128::from(RATE)))
                    .map_err(|_| "Слишком длинная партия")?;
            let mut notes = Vec::with_capacity(self.count);
            let mut targets = Vec::with_capacity(self.count);
            for (i, n) in source.attacks.iter().enumerate() {
                if !self.human[i] {
                    continue;
                }
                let end = source.ends[i].min(self.range.end);
                if end <= source.frames[i] {
                    return Err("Проверьте длительности нот");
                }
                let mut note = *n;
                note.end_us = note.end_us.min(clip_end_us);
                notes.push(note);
                targets.push(Attack {
                    id: n.id,
                    pitch: n.pitch,
                    time_ms: millis(scaled_frame(source.frames[i] - self.range.start, speed)),
                });
            }
            pianino_assist::LocalPlan::verify_virtual_skill_part(&notes, skill, u16::from(speed))
                .map_err(|_| {
                    if source.virtual_skill.is_some() {
                        "Фрагмент превышает измеренные возможности. Уменьшите скорость или измените партию"
                    } else {
                        "Фрагмент превышает базовые возможности Virtual Piano. Уменьшите скорость или измените партию"
                    }
                })?;
            let exercise = Section::exercise(&targets);
            return Ok(Section {
                index: 0,
                due_us: super::micros(self.duration(speed)),
                rhythm: Rhythm::new(targets, 0.0).map_err(|_| super::INVALID)?,
                exercise,
            });
        }
        let p = &source.profile;
        // Check physical limits in the same absolute microseconds as the
        // original planner. A score exactly at 1012 ms must survive the
        // fractional-frame truncation used for playback and hit tests.
        let divisor = u64::from(speed);
        let mut previous: Option<(u8, u64, u64)> = None;
        let mut last = [None::<u64>; 128];
        let mut recent = VecDeque::with_capacity(5);
        let mut targets = Vec::with_capacity(self.count);
        for (i, n) in source.attacks.iter().enumerate() {
            if !self.human[i] {
                continue;
            }
            if !(p.lowest..=p.highest).contains(&n.pitch) {
                return Err("Часть нот вне диапазона клавиатуры. Выберите другую партию");
            }
            let frame = scaled_frame(source.frames[i] - self.range.start, speed);
            let at = n
                .start_us
                .checked_mul(100)
                .and_then(|t| t.checked_add(divisor / 2))
                .ok_or("Слишком длинная партия")?
                / divisor;
            if let Some((pitch, on, off)) = previous {
                if frame < off || at < on {
                    return Err("В партии пересекаются удержания. Выберите одну линию");
                }
                if at - on < u64::from(p.travel_us) * u64::from(n.pitch.abs_diff(pitch)) {
                    return Err("Слишком быстрый переход. Уменьшите скорость");
                }
            }
            let same = &mut last[usize::from(n.pitch)];
            if same.is_some_and(|on| at - on < (p.repeat_ms * 1000.0).ceil() as u64) {
                return Err("Слишком частый повтор ноты. Уменьшите скорость");
            }
            while recent.front().is_some_and(|&on| at - on >= 1_012_000) {
                recent.pop_front();
            }
            if recent.len() >= p.notes_per_second as usize {
                return Err("Слишком много нот подряд. Уменьшите скорость");
            }
            let end = source.ends[i].min(self.range.end);
            if end <= source.frames[i] {
                return Err("Проверьте длительности нот");
            }
            previous = Some((n.pitch, at, scaled_frame(end - self.range.start, speed)));
            recent.push_back(at);
            *same = Some(at);
            targets.push(Attack {
                id: n.id,
                pitch: n.pitch,
                time_ms: millis(frame),
            });
        }
        let exercise = Section::exercise(&targets);
        Ok(Section {
            index: 0,
            due_us: super::micros(self.duration(speed)),
            rhythm: Rhythm::new(targets, 0.0).map_err(|_| super::INVALID)?,
            exercise,
        })
    }
}
