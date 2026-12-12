use crate::{Level, Outcome, Results, Strength, Transition};

/// Fingerprints are computed by the host from canonical project data. The
/// chart covers unique assigned note IDs, pitches and *musical* times before
/// scaling. Context covers hand, input method, device, profile, calibration,
/// scoring rules and actual help. Never use a display title as an identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Material {
    pub song_revision: [u8; 32],
    pub fragment: [u8; 32],
    pub chart: [u8; 32],
    pub context: [u8; 32],
    pub level: Level,
    pub simplified: bool,
}

/// One closed exercise or review window, not necessarily the entire song.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Attempt {
    pub id: u64,
    pub material: Material,
    pub tempo_percent: u8,
    pub results: Results,
    pub outcome: Outcome,
}

impl Attempt {
    fn valid(self) -> bool {
        self.outcome == Outcome::Completed
            && self.results.expected() > 0
            && matches!(self.tempo_percent, 50 | 70 | 85 | 100)
    }

    fn comparable(self, previous: Self) -> bool {
        previous.valid()
            && self.valid()
            && previous.id < self.id
            && self.material == previous.material
            && self.results.expected() == previous.results.expected()
    }

    /// Only for short or legato pieces lacking two independent phrases. A UI
    /// should offer the returned preview once, after both complete attempts.
    pub fn short_piece_offer(self, previous: Self, next_plan: Transition) -> Option<Level> {
        let earlier = self.comparable(previous).then(|| previous.performance());
        self.performance()
            .short_piece_offer(earlier, self.material.level, next_plan)
    }

    fn performance(self) -> Performance {
        Performance {
            tempo_percent: self.tempo_percent,
            results: self.results,
            simplified: self.material.simplified,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fact {
    MoreHits { added: u64, hits: u64, total: u64 },
    Faster { hits: u64, tempo_percent: u8 },
    SimplifiedComplete { hits: u64 },
    PartialChord { hits: u64, total: u64 },
    BothRepeats,
    FirstHit,
    Practice,
}

impl Fact {
    /// Resolve localized text outside the audio and input callbacks.
    pub fn message(self) -> String {
        match self {
            Self::MoreHits {
                added: 1,
                hits,
                total,
            } => {
                format!("На одну ноту больше. Уже {hits} из {total}")
            }
            Self::MoreHits { added, hits, total } => {
                let noun = match (added % 100, added % 10) {
                    (11..=14, _) => "нот",
                    (_, 1) => "ноту",
                    (_, 2..=4) => "ноты",
                    _ => "нот",
                };
                format!("На {added} {noun} больше. Уже {hits} из {total}")
            }
            Self::Faster {
                hits,
                tempo_percent,
            } => format!("Те же {hits} из {hits} уже на скорости {tempo_percent}%"),
            Self::SimplifiedComplete { hits } => {
                format!("Облегчённая партия — все {hits} из {hits}")
            }
            Self::PartialChord { hits, total } => format!("Аккорд — сыграно {hits} из {total}"),
            Self::BothRepeats => "Оба повтора получились".into(),
            Self::FirstHit => "Первое попадание в этом фрагменте".into(),
            Self::Practice => "Попробуем короткий фрагмент в удобном темпе".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Exercise {
    Phrase,
    Chord,
    RepeatedPair,
}

/// One instance per practice series. IDs increase across the series, including
/// changes of material. The caller must use a fresh series when importing a
/// different session's ID space. No method here writes competitive records.
#[derive(Default)]
pub struct Feedback {
    previous: Option<Attempt>,
    progress: Progress,
    last_id: Option<u64>,
}

impl Feedback {
    /// A hidden result still advances the comparison baseline, never the score.
    pub fn record(&mut self, attempt: Attempt, exercise: Exercise, hints: bool) -> Option<Fact> {
        if self.last_id.is_some_and(|id| attempt.id <= id) {
            return None;
        }
        self.last_id = Some(attempt.id);
        if !attempt.valid() {
            self.previous = None;
            self.progress = Progress::default();
            return None;
        }
        let previous = self.previous.filter(|&p| attempt.comparable(p));
        let fact = self.progress.compare(
            attempt.performance(),
            previous.map(Attempt::performance),
            exercise,
        );
        self.previous = Some(attempt);
        if hints { fact } else { None }
    }
}

/// One completed exercise. Callers with the original plan in memory can
/// compare the actual assignments instead of serializing fingerprints.
#[derive(Clone, Copy, Debug)]
pub struct Performance {
    pub tempo_percent: u8,
    pub results: Results,
    pub simplified: bool,
}
impl Performance {
    fn comparable(self, earlier: Self) -> bool {
        self.simplified == earlier.simplified
            && self.results.expected() == earlier.results.expected()
            && matches!(earlier.tempo_percent, 50 | 70 | 85 | 100)
            && matches!(self.tempo_percent, 50 | 70 | 85 | 100)
    }

    /// Supply an earlier performance only on exactly the same material.
    pub fn short_piece_offer(
        self,
        earlier: Option<Self>,
        level: Level,
        next_plan: Transition,
    ) -> Option<Level> {
        let previous = earlier?;
        if self.comparable(previous)
            && self.tempo_percent == previous.tempo_percent
            && !self.simplified
            && next_plan == Transition::Safe
            && self.results.strength() == Strength::Strong
            && previous.results.strength() == Strength::Strong
        {
            level.next()
        } else {
            None
        }
    }
}

#[derive(Default)]
pub struct Progress {
    failed_pairs: u8,
}
impl Progress {
    /// Supply the last completed result iff the caller has verified matching
    /// song, range, profile, scoring, layout, assigned attacks and assistance.
    pub fn compare(
        &mut self,
        attempt: Performance,
        previous: Option<Performance>,
        exercise: Exercise,
    ) -> Option<Fact> {
        if attempt.results.expected() == 0 || !matches!(attempt.tempo_percent, 50 | 70 | 85 | 100) {
            self.failed_pairs = 0;
            return None;
        }
        let previous = previous.filter(|&p| attempt.comparable(p));
        let same_speed = previous.filter(|p| p.tempo_percent == attempt.tempo_percent);
        let hits = attempt.results.hits();
        let total = attempt.results.expected();
        let pair = exercise == Exercise::RepeatedPair && total == 2;
        if !pair || same_speed.is_none() {
            self.failed_pairs = 0;
        }
        let fact = if hits == 0 {
            Some(Fact::Practice)
        } else if pair && hits == 2 && self.failed_pairs >= 2 {
            Some(Fact::BothRepeats)
        } else if exercise == Exercise::Chord && hits < total {
            Some(Fact::PartialChord { hits, total })
        } else if let Some(p) = same_speed.filter(|p| hits > p.results.hits()) {
            Some(Fact::MoreHits {
                added: hits - p.results.hits(),
                hits,
                total,
            })
        } else if previous.is_some_and(|p| {
            p.tempo_percent < attempt.tempo_percent && p.results.hits() == total && hits == total
        }) {
            Some(Fact::Faster {
                hits,
                tempo_percent: attempt.tempo_percent,
            })
        } else if attempt.simplified && hits == total {
            Some(Fact::SimplifiedComplete { hits })
        } else if previous.is_none() && !attempt.simplified && hits == 1 {
            Some(Fact::FirstHit)
        } else {
            None
        };
        self.failed_pairs = if pair && hits < 2 {
            (self.failed_pairs + 1).min(2)
        } else {
            0
        };
        fact
    }
}
