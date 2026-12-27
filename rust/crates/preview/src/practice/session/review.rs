//! P03. The journal is local to one take. Retain only resolved musical
//! events, never keyboard scan codes, OS messages or automatic playback.
use super::{Attack, Grade, Match, RATE, Session, Song, Source, scaled_frame};
use pianino_assist::Results;
use std::collections::BTreeMap;

/// Frame positions are relative to this take at its actual playback speed.
/// Wrong lacks an expected note and Miss lacks a physical input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReviewEvent {
    pub id: u64,
    pub attack_id: Option<u64>,
    pub expected_frame: Option<u64>,
    pub actual_frame: Option<u64>,
    /// Magnitude of a strictly negative source position. Mutually exclusive
    /// with actual_frame; retaining it never shifts the expected note clock.
    pub actual_before_source: Option<u64>,
    pub expected_pitch: Option<u8>,
    pub actual_pitch: Option<u8>,
    pub error_ms: Option<f64>,
    pub grade: Grade,
}

impl ReviewEvent {
    /// The exact signed input position, or None for a Miss/invalid pair.
    /// Validators distinguish a missing input from a malformed pair before
    /// displaying or applying any historical evidence.
    pub fn actual_source_frame(&self) -> Option<i64> {
        match (self.actual_frame, self.actual_before_source) {
            (Some(frame), None) => i64::try_from(frame).ok(),
            (None, Some(before)) if before != 0 => i64::try_from(before).ok()?.checked_neg(),
            _ => None,
        }
    }

    /// A hit belongs to the expected bar even if the key was slightly early
    /// or late. Only an extra input is assigned by its actual frame.
    fn position(&self) -> u64 {
        self.expected_frame
            .or(self.actual_frame)
            // A pre-source extra belongs to the first review window. Its
            // exact negative timestamp remains in actual_before_source.
            .unwrap_or(0)
    }
}

/// The one-based measure number is absent for time-based fallback windows.
/// Half-open bounds refer to the original song before speed scaling and can
/// be passed directly to Session::exercise without a round trip through ms.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub bar: Option<usize>,
    pub start: u64,
    pub end: u64,
    pub results: Results,
    pub events: Vec<ReviewEvent>,
}

/// Score accounting and the live hit indicator must not depend on the
/// optional detailed archive fitting its existing storage limit.
pub(super) struct Journal {
    events: Vec<ReviewEvent>,
    last: Option<ReviewEvent>,
    limit: usize,
    complete: bool,
}

#[derive(Clone, Copy)]
enum ActualTime {
    At(u64),
    Before(u64),
}

impl Journal {
    pub(super) fn new(total: usize) -> Self {
        Self::with_limit(total, super::MAX_REVIEW_EVENTS)
    }

    pub(super) fn with_limit(total: usize, limit: usize) -> Self {
        let mut journal = Self {
            events: Vec::new(),
            last: None,
            limit: limit.min(super::MAX_REVIEW_EVENTS),
            complete: true,
        };
        // Grow on demand rather than reserving millions of entries up front.
        if journal
            .events
            .try_reserve_exact(total.min(journal.limit).min(16_384))
            .is_err()
        {
            journal.abandon_details();
        }
        journal
    }

    fn abandon_details(&mut self) {
        self.complete = false;
        // A prefix cannot be presented as the complete review.
        self.events = Vec::new();
    }

    pub(super) fn complete(&self) -> bool {
        self.complete
    }

    pub(super) fn clear(&mut self) {
        self.events.clear();
        self.last = None;
        self.complete = true;
    }

    fn push(&mut self, event: ReviewEvent) {
        self.last = Some(event);
        if !self.complete {
            return;
        }
        if self.events.len() >= self.limit {
            self.abandon_details();
            return;
        }
        if self.events.len() == self.events.capacity() {
            let additional = self.events.len().max(1).min(self.limit - self.events.len());
            if self.events.try_reserve_exact(additional).is_err() {
                self.abandon_details();
                return;
            }
        }
        self.events.push(event);
    }

    pub(super) fn miss(&mut self, source: &Source, speed: u8, attack: Attack) {
        self.record(
            source,
            speed,
            Match {
                attack_id: Some(attack.id),
                error_ms: None,
                grade: Grade::Miss,
            },
            None,
        );
    }

    pub(super) fn press(&mut self, source: &Source, speed: u8, hit: Match, pitch: u8, frame: u64) {
        self.record(source, speed, hit, Some((pitch, ActualTime::At(frame))));
    }

    pub(super) fn press_before_source(
        &mut self,
        source: &Source,
        speed: u8,
        hit: Match,
        pitch: u8,
        before: u64,
    ) {
        self.record(
            source,
            speed,
            hit,
            Some((pitch, ActualTime::Before(before))),
        );
    }

    fn record(&mut self, source: &Source, speed: u8, hit: Match, actual: Option<(u8, ActualTime)>) {
        let expected = hit.attack_id.map(|id| {
            let i = source.mapping[id as usize];
            let origin = source.fixed.as_ref().map_or(0, |clip| clip.range.start);
            (
                source.attacks[i].pitch,
                scaled_frame(source.frames[i] - origin, speed),
            )
        });
        self.push(ReviewEvent {
            id: self.last.map_or(1, |event| event.id + 1),
            attack_id: hit.attack_id,
            expected_pitch: expected.map(|n| n.0),
            expected_frame: expected.map(|n| n.1),
            actual_pitch: actual.map(|n| n.0),
            actual_frame: actual.and_then(|n| match n.1 {
                ActualTime::At(frame) => Some(frame),
                ActualTime::Before(_) => None,
            }),
            actual_before_source: actual.and_then(|n| match n.1 {
                ActualTime::Before(before) => Some(before),
                ActualTime::At(_) => None,
            }),
            error_ms: hit.error_ms,
            grade: hit.grade,
        });
    }
}

impl Session {
    /// Complete retained detail only. An exhausted journal deliberately
    /// exposes no partial prefix as a complete set of events.
    pub fn events(&self) -> &[ReviewEvent] {
        &self.take.journal.events
    }

    /// Latest resolved musical event, independent of detail retention.
    pub fn last_review_event(&self) -> Option<ReviewEvent> {
        self.take.journal.last
    }

    /// Resolve only completed, full performances. A clip has its own
    /// journal but must never replace a user's original review.
    pub fn review(&self, song: &Song) -> Vec<Problem> {
        if !self.take.closed
            || !self.take.journal.complete()
            || self.source.fixed.is_some()
            || self.events().is_empty()
            || !self.source.matches_song(song)
        {
            return Vec::new();
        }
        let Some(end) = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .filter(|&v| v > 0)
        else {
            return Vec::new();
        };
        let bars = song.bar_boundaries(RATE);
        let metered = bars.is_some();
        let boundaries =
            bars.unwrap_or_else(|| (0..end).step_by(4 * RATE as usize).chain([end]).collect());
        ranked(self.events(), self.speed(), &boundaries, metered)
    }
}

pub(super) fn ranked(
    events: &[ReviewEvent],
    speed: u8,
    boundaries: &[u64],
    metered: bool,
) -> Vec<Problem> {
    if boundaries.len() < 2 {
        return Vec::new();
    }
    let bucket = |event: &ReviewEvent| {
        // Attribute extras in the natural release tail to the closing bar.
        let frame = event.position();
        boundaries
            .partition_point(|&edge| scaled_frame(edge, speed) <= frame)
            .saturating_sub(1)
            .min(boundaries.len() - 2)
    };
    // Omit silent spans. Retain detailed event copies only for the final
    // three windows, including their correct hits for musical context.
    let mut summaries = BTreeMap::<usize, Results>::new();
    for event in events {
        let r = summaries.entry(bucket(event)).or_default();
        match event.grade {
            Grade::Perfect => r.perfect += 1,
            Grade::Great => r.great += 1,
            Grade::Good => r.good += 1,
            Grade::Miss => r.miss += 1,
            Grade::Wrong => r.wrong += 1,
        }
    }
    let errors = |r: &Results| u128::from(r.miss) + u128::from(r.wrong);
    let total = |r: &Results| u128::from(r.expected()) + u128::from(r.wrong);
    let timing = |r: &Results| u64::from(r.great) + u64::from(r.good);
    let mut spans: Vec<_> = summaries
        .into_iter()
        .filter(|(_, r)| total(r) > 0 && (errors(r) > 0 || timing(r) > 0))
        .collect();
    spans.sort_unstable_by(|(i, a), (j, b)| {
        (errors(b) * total(a))
            .cmp(&(errors(a) * total(b)))
            .then_with(|| timing(b).cmp(&timing(a)))
            .then_with(|| i.cmp(j))
    });
    let mut out: Vec<_> = spans
        .into_iter()
        .take(3)
        .map(|(i, results)| Problem {
            bar: metered.then_some(i + 1),
            start: boundaries[i],
            end: boundaries[i + 1],
            results,
            events: Vec::with_capacity(total(&results) as usize),
        })
        .collect();
    if out.is_empty() {
        return out;
    }
    for event in events {
        let start = boundaries[bucket(event)];
        if let Some(part) = out.iter_mut().find(|p| p.start == start) {
            part.events.push(*event);
        }
    }
    for part in &mut out {
        part.events.sort_unstable_by_key(|e| (e.position(), e.id));
    }
    out
}
