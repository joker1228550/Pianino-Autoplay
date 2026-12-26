//! P02 uses the selected attacks exactly as heard in P03. The user can
//! change the hand or speed before starting, never the mask during a take.
use super::{
    Attack, Exercise, Level, RATE, Range, Rhythm, Section, Session, Song, Source, millis, preset,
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
            Source::read(song, preset())?,
            song,
            assigned,
            range,
            level,
            speed,
        )
    }

    /// Prepare a new fragment under this take's immutable input measurement.
    /// Changing the hand or speed never reallocates the selected attacks.
    /// Reject another source before using its same-sized ownership mask.
    pub fn exercise_selected(
        &self,
        song: &Song,
        assigned: &[bool],
        range: Range<u64>,
        speed: u8,
    ) -> Result<Self, &'static str> {
        if !self.source.matches_song(song) {
            return Err("Проверьте исходную версию партии перед тренировкой фрагмента");
        }
        let mut source = Source::read(song, self.source.profile.clone())?;
        source.measured = self.source.measured.clone();
        source.measured_skill = self.source.measured_skill.clone();
        source.measured_identity = self.source.measured_identity.clone();
        let mut exercise =
            Self::exercise_source(source, song, assigned, range, self.ceiling(), speed)?;
        exercise.pending = self.take.timing.unwrap_or(self.pending);
        Ok(exercise)
    }

    pub fn exercise_from(
        &self,
        song: &Song,
        assigned: &[bool],
        range: Range<u64>,
        speed: u8,
    ) -> Result<Self, &'static str> {
        self.exercise_selected(song, assigned, range, speed)
    }

    /// The caller has verified the saved review's full input context. Recheck
    /// the explicitly selected measurement and preserve the exact saved mask.
    pub(super) fn measured_exercise(
        song: &Song,
        assigned: &[bool],
        range: Range<u64>,
        level: Level,
        speed: u8,
        skill: &pianino_assist::fixed::Skill,
        layout: &[Option<(i32, i32, i32)>; 128],
    ) -> Result<Self, &'static str> {
        let measured = skill
            .local_profile(layout)
            .map_err(|_| "Профиль навыков несовместим с выбранной раскладкой")?;
        let mut source = Source::read(song, measured.profile().clone())?;
        source.measured = Some(measured);
        source.measured_skill = Some(skill.clone());
        source.measured_identity = Some(skill.identity_bytes());
        Self::exercise_source(source, song, assigned, range, level, speed)
    }

    fn exercise_source(
        mut source: Source,
        song: &Song,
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
        let mut folded = vec![None; source.attacks.len()];
        for (&i, &wanted) in source.mapping.iter().zip(assigned) {
            if range.contains(&source.frames[i]) {
                if source.measured.is_some()
                    && folded[i]
                        .replace(wanted)
                        .is_some_and(|previous| previous != wanted)
                {
                    return Err("Унисон назначен разным партиям. Проверьте выбранные ноты");
                }
                if wanted {
                    human[i] = true;
                }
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
        if let Some(measured) = &source.measured {
            return self.measured_section(source, measured, speed);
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
        Ok(Section {
            index: 0,
            due_us: super::micros(self.duration(speed)),
            rhythm: Rhythm::new(targets, 0.0).map_err(|_| super::INVALID)?,
            exercise: Exercise::Phrase,
        })
    }

    fn measured_section(
        &self,
        source: &Source,
        measured: &pianino_assist::MeasuredProfile,
        speed: u8,
    ) -> Result<Section, &'static str> {
        let mut targets = Vec::with_capacity(self.count);
        for (i, original) in source.attacks.iter().enumerate() {
            if !self.human[i] {
                continue;
            }
            let end = source.ends[i].min(self.range.end);
            if end <= source.frames[i] {
                return Err("Проверьте длительности нот");
            }
            targets.push(Attack {
                id: original.id,
                pitch: original.pitch,
                time_ms: millis(scaled_frame(source.frames[i] - self.range.start, speed)),
            });
        }
        // Keep every original anchor, including accompaniment before the
        // left boundary. Filtering the source first can merge attack groups
        // and invent a chord which this take never assigned to the player.
        measured
            .validate_assignment(&source.attacks, &self.human, u16::from(speed))
            .map_err(|_| {
                "Выбранная партия превышает измеренный навык. Уменьшите темп или измените выделение"
            })?;
        Ok(Section {
            index: 0,
            due_us: super::micros(self.duration(speed)),
            rhythm: Rhythm::new(targets, 0.0).map_err(|_| super::INVALID)?,
            exercise: Exercise::Phrase,
        })
    }
}
