use crate::{Error, Results};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Level {
    Beginner,
    Easy,
    #[default]
    Medium,
    Hard,
    Expert,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capacity {
    pub density: u32,
    pub held_keys: u32,
    pub repeat_ms: f64,
}

impl Level {
    pub const ALL: [Self; 5] = [
        Self::Beginner,
        Self::Easy,
        Self::Medium,
        Self::Hard,
        Self::Expert,
    ];

    pub fn label(self) -> &'static str {
        ["Новичок", "Лёгкий", "Средний", "Сложный", "Эксперт"][self as usize]
    }

    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self as usize + 1).copied()
    }

    pub fn limits(
        self,
        notes_per_second: f64,
        keys: u32,
        repeat_ms: f64,
    ) -> Result<Capacity, Error> {
        if !notes_per_second.is_finite()
            || notes_per_second <= 0.0
            || notes_per_second > 30.0
            || !(1..=10).contains(&keys)
            || !(15.0..=2000.0).contains(&repeat_ms)
        {
            return Err(Error::InvalidProfile);
        }
        let k = [0.30_f64, 0.50, 0.72, 0.90, 1.0][self as usize];
        let cap = |value: f64| (value * k).floor().max(1.0) as u32;
        Ok(Capacity {
            density: cap(notes_per_second),
            held_keys: cap(f64::from(keys)),
            repeat_ms: repeat_ms / k.max(0.5),
        })
    }
}

/// Pass None for local playback. Reject out-of-range game HUD settings before playback.
pub fn commit_horizon_ms(game_lookahead: Option<u32>) -> Result<u32, Error> {
    let ahead = game_lookahead.unwrap_or_default();
    if ahead > 8250 {
        return Err(Error::InvalidTime);
    }
    Ok(4250.max(ahead + 250))
}

/// A gap is measured from the last *release* across all sounding voices.
pub fn safe_rest(notes: usize, gap_ms: f64, profile_repeat_ms: f64) -> bool {
    notes >= 8
        && gap_ms.is_finite()
        && (15.0..=2000.0).contains(&profile_repeat_ms)
        && gap_ms >= 1200.0_f64.max(2.0 * profile_repeat_ms + 24.0)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Strength {
    Short,
    Weak,
    Neutral,
    Strong,
}

impl Results {
    /// Exact rational cutoffs. Each counter is at most u32::MAX.
    pub fn strength(self) -> Strength {
        if self.expected() < 4 {
            Strength::Short
        } else if self.weight() >= 92 * self.total() && self.hits() * 100 >= 95 * self.expected() {
            Strength::Strong
        } else if self.weight() <= 65 * self.total() || self.hits() * 100 < 75 * self.expected() {
            Strength::Weak
        } else {
            Strength::Neutral
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Phrase {
    pub id: u64,
    pub played: Level,
    pub end_ms: f64,
    pub results: Results,
    pub interrupted: bool,
}

impl Phrase {
    pub fn new(id: u64, played: Level, end_ms: f64, results: Results) -> Self {
        Self {
            id,
            played,
            end_ms,
            results,
            interrupted: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Review {
    Waiting,
    AlreadyReviewed,
    Interrupted,
    Frozen,
    Assessed(Strength),
}

/// Output of the caller's plan comparison and safety preflight for the next
/// uncommitted phrase. Safe requires distinct assignments and a safe rest.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transition {
    Safe,
    AlreadyVisible,
    NoRest,
    SamePlan,
    Unsafe,
    DensityAndChordIncrease,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Completed,
    Stopped,
    Failed,
}

/// A new instance per song. Committed note ownership lives in the caller's
/// plan. This controller never touches already visible or sounding notes.
#[derive(Debug)]
pub struct Adaptive {
    ceiling: Level,
    current: Level,
    pending: Option<Level>,
    last: Option<(u64, f64)>,
    strong: u8,
    weak: u8,
    paused: bool,
    finished: bool,
    interrupted: bool,
}

impl Adaptive {
    pub fn new(ceiling: Level) -> Self {
        Self {
            ceiling,
            current: ceiling,
            pending: None,
            last: None,
            strong: 0,
            weak: 0,
            paused: false,
            finished: false,
            interrupted: false,
        }
    }

    pub fn ceiling(&self) -> Level {
        self.ceiling
    }
    pub fn current(&self) -> Level {
        self.current
    }
    pub fn pending(&self) -> Option<Level> {
        self.pending
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Submit completed phrases in timeline order, with monotonically increasing
    /// IDs. A Waiting response does not consume a phrase.
    pub fn review(&mut self, phrase: Phrase, song_ms: f64) -> Result<Review, Error> {
        if self.finished {
            return Err(Error::Finished);
        }
        if !phrase.end_ms.is_finite() || phrase.end_ms < 0.0 || !song_ms.is_finite() {
            return Err(Error::InvalidTime);
        }
        if phrase.played > self.ceiling {
            return Err(Error::InvalidLevel);
        }
        if self.paused || song_ms <= phrase.end_ms + 380.0 {
            return Ok(Review::Waiting);
        }
        if let Some((id, end)) = self.last {
            if phrase.id <= id {
                return Ok(Review::AlreadyReviewed);
            }
            if phrase.end_ms < end {
                return Err(Error::InvalidOrder);
            }
        }
        self.last = Some((phrase.id, phrase.end_ms));
        if phrase.interrupted {
            self.strong = 0;
            self.weak = 0;
            self.pending = None;
            self.interrupted = true;
            return Ok(Review::Interrupted);
        }
        if self.pending.is_some() || phrase.played != self.current {
            return Ok(Review::Frozen);
        }
        let strength = phrase.results.strength();
        self.strong = if strength == Strength::Strong {
            (self.strong + 1).min(2)
        } else {
            0
        };
        self.weak = if strength == Strength::Weak {
            (self.weak + 1).min(2)
        } else {
            0
        };
        if self.weak == 2 && self.current > Level::Beginner {
            self.pending = Some(Level::ALL[self.current as usize - 1]);
        } else if self.strong == 2 && self.current < self.ceiling {
            self.pending = self.current.next();
        }
        Ok(Review::Assessed(strength))
    }

    /// Call only when assigning the next phrase. Do not modify tempo here.
    pub fn commit(&mut self, transition: Transition) -> Level {
        if !self.paused && !self.finished && transition == Transition::Safe {
            if let Some(next) = self.pending.take() {
                self.current = next;
                self.strong = 0;
                self.weak = 0;
            }
        }
        self.current
    }

    /// A one-shot invitation for a preflight, never an automatic level change.
    /// For one-phrase pieces the caller may use short_piece_offer instead.
    pub fn finish(&mut self, outcome: Outcome, next_plan: Transition) -> Option<Level> {
        if self.finished {
            return None;
        }
        self.finished = true;
        self.pending = None;
        if outcome == Outcome::Completed
            && !self.paused
            && !self.interrupted
            && self.current == self.ceiling
            && self.strong == 2
            && next_plan == Transition::Safe
        {
            self.ceiling.next()
        } else {
            None
        }
    }
}
