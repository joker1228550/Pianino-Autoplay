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

/// Read-only view of the earliest unresolved human onset. A resolved note
/// stays in `pitches` for a partially played chord, but not in `remaining`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingChord {
    pub attack_id: u64,
    pub pitches: u128,
    pub remaining: u128,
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
    first_pending: usize,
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
            first_pending: 0,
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

    /// This never advances time or changes a grade. The retained cursor
    /// skips each resolved target once; reads inspect at most one 128-pitch
    /// onset after a binary search, rather than rescanning a whole song.
    pub fn pending_chord(&self) -> Option<PendingChord> {
        if self.finished {
            return None;
        }
        let first = self.targets.get(self.first_pending)?.attack;
        let start = self
            .targets
            .partition_point(|t| t.attack.time_ms < first.time_ms);
        let mut chord = PendingChord {
            attack_id: first.id,
            pitches: 0,
            remaining: 0,
        };
        for target in self.targets[start..]
            .iter()
            .take_while(|t| t.attack.time_ms == first.time_ms)
        {
            let bit = 1u128 << target.attack.pitch;
            chord.pitches |= bit;
            if !target.done {
                chord.remaining |= bit;
            }
        }
        Some(chord)
    }

    fn skip_resolved(&mut self) {
        while self
            .targets
            .get(self.first_pending)
            .is_some_and(|target| target.done)
        {
            self.first_pending += 1;
        }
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
        self.skip_resolved();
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
        self.skip_resolved();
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
        self.first_pending = self.targets.len();
        Ok(self.score)
    }
}

#[cfg(test)]
mod cue_tests {
    use super::*;

    fn target(id: u64, pitch: u8, time_ms: f64) -> Attack {
        Attack { id, pitch, time_ms }
    }

    #[test]
    fn partial_chord_keeps_accepted_pitch_but_never_reinvites_it() {
        let mut rhythm = Rhythm::new(
            vec![
                target(0, 60, 1000.0),
                target(1, 64, 1000.0),
                target(2, 67, 2000.0),
            ],
            0.0,
        )
        .unwrap();
        let before = rhythm.pending_chord().unwrap();
        assert_eq!(before.pitches, (1u128 << 60) | (1u128 << 64));
        assert_eq!(before.remaining, before.pitches);
        for _ in 0..1000 {
            assert_eq!(rhythm.pending_chord(), Some(before));
            assert_eq!(rhythm.snapshot(), Score::default());
        }
        rhythm.observe(1, 60, 1000.0, true).unwrap();
        let partial = rhythm.pending_chord().unwrap();
        assert_eq!(partial.pitches, before.pitches);
        assert_eq!(partial.remaining, 1u128 << 64);
        rhythm.set_paused(true);
        rhythm.advance(5000.0).unwrap();
        assert_eq!(rhythm.pending_chord(), Some(partial));
        rhythm.set_paused(false);
        rhythm.observe(2, 64, 1000.0, true).unwrap();
        assert_eq!(rhythm.pending_chord().unwrap().pitches, 1u128 << 67);
        rhythm.advance(2131.0).unwrap();
        assert_eq!(rhythm.pending_chord(), None);
        assert_eq!(rhythm.snapshot().results.hits(), 2);
        assert_eq!(rhythm.snapshot().results.miss, 1);
    }

    #[test]
    fn future_early_hit_and_injected_input_cannot_skip_an_earlier_pending_note() {
        let mut rhythm =
            Rhythm::new(vec![target(0, 60, 1000.0), target(1, 64, 1100.0)], 0.0).unwrap();
        rhythm.observe(1, 60, 1000.0, false).unwrap();
        assert_eq!(rhythm.pending_chord().unwrap().attack_id, 0);
        rhythm.observe(2, 64, 1000.0, true).unwrap();
        assert_eq!(rhythm.pending_chord().unwrap().attack_id, 0);
        rhythm.observe(3, 60, 1000.0, true).unwrap();
        assert_eq!(rhythm.pending_chord(), None);
        rhythm.finish().unwrap();
        assert_eq!(rhythm.pending_chord(), None);
    }
}
