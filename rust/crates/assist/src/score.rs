use crate::Error;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Grade {
    Perfect,
    Great,
    Good,
    Miss,
    Wrong,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rank {
    S,
    A,
    B,
    C,
    D,
}

/// Counts refer to unique user attacks, after collapsing simultaneous unisons.
/// Wrong is an extra physical attack, not an expected note.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Results {
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub miss: u32,
    pub wrong: u32,
}

impl Results {
    pub const fn new(perfect: u32, great: u32, good: u32, miss: u32, wrong: u32) -> Self {
        Self {
            perfect,
            great,
            good,
            miss,
            wrong,
        }
    }

    pub fn hits(self) -> u64 {
        u64::from(self.perfect) + u64::from(self.great) + u64::from(self.good)
    }

    pub fn expected(self) -> u64 {
        self.hits() + u64::from(self.miss)
    }

    pub(crate) fn weight(self) -> u64 {
        100 * u64::from(self.perfect) + 75 * u64::from(self.great) + 50 * u64::from(self.good)
    }

    pub(crate) fn total(self) -> u64 {
        self.expected() + u64::from(self.wrong)
    }

    pub fn accuracy(self) -> Option<f64> {
        (self.expected() != 0).then(|| self.weight() as f64 / (100 * self.total()) as f64)
    }

    pub fn coverage(self) -> Option<f64> {
        (self.expected() != 0).then(|| self.hits() as f64 / self.expected() as f64)
    }

    pub fn rank(self) -> Option<Rank> {
        if self.expected() == 0 {
            return None;
        }
        let weight = self.weight();
        let total = self.total();
        Some(if weight >= 95 * total {
            Rank::S
        } else if weight >= 90 * total {
            Rank::A
        } else if weight >= 80 * total {
            Rank::B
        } else if weight >= 65 * total {
            Rank::C
        } else {
            Rank::D
        })
    }
}

pub const fn multiplier(combo: u64) -> i64 {
    match combo {
        0..=9 => 1,
        10..=24 => 2,
        25..=49 => 3,
        _ => 4,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Score {
    pub points: i64,
    pub combo: u64,
    pub best_combo: u64,
    pub results: Results,
}

impl Score {
    /// Apply a resolved grade exactly once. Overflow leaves the snapshot unchanged.
    pub fn apply(&mut self, grade: Grade) -> Result<(), Error> {
        let mut next = *self;
        let (count, base) = match grade {
            Grade::Perfect => (&mut next.results.perfect, 100),
            Grade::Great => (&mut next.results.great, 75),
            Grade::Good => (&mut next.results.good, 50),
            Grade::Miss => (&mut next.results.miss, 0),
            Grade::Wrong => (&mut next.results.wrong, 0),
        };
        *count = count.checked_add(1).ok_or(Error::Overflow)?;
        next.combo = if base == 0 {
            0
        } else {
            self.combo.checked_add(1).ok_or(Error::Overflow)?
        };
        next.best_combo = self.best_combo.max(next.combo);
        next.points = self
            .points
            .checked_add(base * multiplier(next.combo))
            .ok_or(Error::Overflow)?;
        *self = next;
        Ok(())
    }
}

/// One entry on the already scaled musical clock. Pass *only* committed user
/// notes. Program notes never enter the lanes, even when their pitch matches.
#[derive(Clone, Copy, Debug)]
pub struct Attack {
    pub id: u64,
    pub pitch: u8,
    pub time_ms: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    pub attack_id: Option<u64>,
    pub error_ms: Option<f64>,
    pub grade: Grade,
}

#[derive(Clone, Copy, Debug)]
struct Target {
    attack: Attack,
    window: f64,
    done: bool,
}

/// Finite fixed chart or one already committed independent phrase. Time must
/// be nondecreasing. Delivery IDs are strictly increasing within the session.
pub struct Rhythm {
    targets: Vec<Target>,
    lanes: [Vec<usize>; 128],
    deadlines: Vec<usize>,
    expired: usize,
    offset: f64,
    now: f64,
    last_input: Option<u64>,
    score: Score,
    paused: bool,
    finished: bool,
}

impl Rhythm {
    pub fn new(mut attacks: Vec<Attack>, offset_ms: f64) -> Result<Self, Error> {
        if !offset_ms.is_finite() || offset_ms.abs() > 250.0 {
            return Err(Error::InvalidProfile);
        }
        if attacks.len() > 2_000_000
            || attacks
                .iter()
                .any(|a| a.pitch > 127 || !a.time_ms.is_finite() || a.time_ms < 0.0)
        {
            return Err(Error::InvalidNote);
        }
        attacks.sort_unstable_by_key(|a| a.id);
        if attacks.windows(2).any(|p| p[0].id == p[1].id) {
            return Err(Error::InvalidNote);
        }
        for a in &mut attacks {
            if a.time_ms == 0.0 {
                a.time_ms = 0.0;
            }
        }
        attacks.sort_unstable_by(|a, b| {
            a.time_ms
                .total_cmp(&b.time_ms)
                .then(a.pitch.cmp(&b.pitch))
                .then(a.id.cmp(&b.id))
        });
        attacks.dedup_by(|a, b| a.pitch == b.pitch && a.time_ms == b.time_ms);
        let mut targets: Vec<_> = attacks
            .into_iter()
            .map(|attack| Target {
                attack,
                window: 130.0,
                done: false,
            })
            .collect();
        let mut lanes: [Vec<usize>; 128] = std::array::from_fn(|_| Vec::new());
        for (i, t) in targets.iter().enumerate() {
            lanes[t.attack.pitch as usize].push(i);
        }
        for lane in &lanes {
            for pair in lane.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let window = (targets[b].attack.time_ms - targets[a].attack.time_ms) * 0.49;
                targets[a].window = targets[a].window.min(window);
                targets[b].window = targets[b].window.min(window);
            }
        }
        let mut deadlines: Vec<_> = (0..targets.len()).collect();
        deadlines.sort_unstable_by(|&a, &b| {
            let end = |i: usize| targets[i].attack.time_ms + targets[i].window;
            end(a).total_cmp(&end(b)).then(a.cmp(&b))
        });
        Ok(Self {
            targets,
            lanes,
            deadlines,
            expired: 0,
            offset: offset_ms,
            now: f64::NEG_INFINITY,
            last_input: None,
            score: Score::default(),
            paused: false,
            finished: false,
        })
    }

    pub fn snapshot(&self) -> Score {
        self.score
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn advance(&mut self, song_ms: f64) -> Result<(), Error> {
        self.advance_recording(song_ms, |_| {})
    }

    /// Publish each expired target once, exactly where its score changes.
    pub fn advance_recording(
        &mut self,
        song_ms: f64,
        mut missed: impl FnMut(Attack),
    ) -> Result<(), Error> {
        if self.finished {
            return Err(Error::Finished);
        }
        if self.paused {
            return Ok(());
        }
        if !song_ms.is_finite() || song_ms < self.now {
            return Err(Error::InvalidTime);
        }
        self.now = song_ms;
        while let Some(&i) = self.deadlines.get(self.expired) {
            let t = &mut self.targets[i];
            if song_ms - self.offset <= t.attack.time_ms + t.window {
                break;
            }
            if !t.done {
                self.score.apply(Grade::Miss)?;
                t.done = true;
                missed(t.attack);
            }
            self.expired += 1;
        }
        Ok(())
    }

    /// Set physical_edge only for a fresh human note-on, never for synthetic,
    /// held, repeated or program events. Input delivery never restarts the clock.
    pub fn observe(
        &mut self,
        input_id: u64,
        pitch: u8,
        song_ms: f64,
        physical_edge: bool,
    ) -> Result<Option<Match>, Error> {
        if !physical_edge || self.finished || self.last_input.is_some_and(|id| input_id <= id) {
            return Ok(None);
        }
        if pitch > 127 {
            return Err(Error::InvalidNote);
        }
        if self.paused {
            self.last_input = Some(input_id);
            return Ok(None);
        }
        self.advance(song_ms)?;
        self.last_input = Some(input_id);
        let corrected = song_ms - self.offset;
        let lane = &self.lanes[pitch as usize];
        // Adjacent windows never intersect: each occupies at most 49% of the gap.
        let index = lane.partition_point(|&i| self.targets[i].attack.time_ms < corrected);
        let found = lane[index.saturating_sub(1)..(index + 1).min(lane.len())]
            .iter()
            .copied()
            .find(|&i| {
                let t = &self.targets[i];
                !t.done && (corrected - t.attack.time_ms).abs() <= t.window
            });
        let result = if let Some(i) = found {
            let t = &mut self.targets[i];
            let delta = corrected - t.attack.time_ms;
            let grade = if delta.abs() <= 40.0 {
                Grade::Perfect
            } else if delta.abs() <= 85.0 {
                Grade::Great
            } else {
                Grade::Good
            };
            t.done = true;
            Match {
                attack_id: Some(t.attack.id),
                error_ms: Some(delta),
                grade,
            }
        } else {
            Match {
                attack_id: None,
                error_ms: None,
                grade: Grade::Wrong,
            }
        };
        self.score.apply(result.grade)?;
        Ok(Some(result))
    }

    /// Only natural completion closes the remaining notes as misses. Drop
    /// a stopped/failed session or read snapshot() without calling finish().
    pub fn finish(&mut self) -> Result<Score, Error> {
        self.finish_recording(|_| {})
    }

    /// A fixed clip can end before the last matching window would normally close.
    pub fn finish_recording(&mut self, mut missed: impl FnMut(Attack)) -> Result<Score, Error> {
        if self.paused && !self.finished {
            return Err(Error::InvalidOrder);
        }
        for t in &mut self.targets {
            if !t.done {
                self.score.apply(Grade::Miss)?;
                t.done = true;
                missed(t.attack);
            }
        }
        self.finished = true;
        Ok(self.score)
    }
}
