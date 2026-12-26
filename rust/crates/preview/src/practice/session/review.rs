//! P03. The journal is local to one take. Retain only resolved musical
//! events, never keyboard scan codes, OS messages or automatic playback.
use super::archive::{check_read, check_read_at};
use super::{Attack, Grade, Match, RATE, Session, Song, Source, scaled_frame};
use pianino_assist::Results;
use std::collections::BTreeMap;

mod sorting;

/// Frame positions are relative to this take at its actual playback speed.
/// Wrong lacks an expected note and Miss lacks a physical input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReviewEvent {
    pub id: u64,
    pub attack_id: Option<u64>,
    pub expected_frame: Option<u64>,
    pub actual_frame: Option<u64>,
    pub expected_pitch: Option<u8>,
    pub actual_pitch: Option<u8>,
    pub error_ms: Option<f64>,
    pub grade: Grade,
}

impl ReviewEvent {
    /// A hit belongs to the expected bar even if the key was slightly early
    /// or late. Only an extra input is assigned by its actual frame.
    fn position(&self) -> u64 {
        self.expected_frame
            .or(self.actual_frame)
            .expect("musical event")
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
    origin_frame: u64,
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
            origin_frame: 0,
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

    pub(super) fn with_origin(total: usize, origin_frame: u64) -> Self {
        let mut journal = Self::new(total);
        journal.origin_frame = origin_frame;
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
        self.record(source, speed, hit, Some((pitch, frame)));
    }

    fn record(&mut self, source: &Source, speed: u8, hit: Match, actual: Option<(u8, u64)>) {
        let expected = hit.attack_id.map(|id| {
            let i = source.mapping[id as usize];
            let origin = source.fixed.as_ref().map_or(0, |clip| clip.range.start);
            (
                source.attacks[i].pitch,
                scaled_frame(source.frames[i] - origin, speed) + self.origin_frame,
            )
        });
        self.push(ReviewEvent {
            id: self.last.map_or(1, |event| event.id + 1),
            attack_id: hit.attack_id,
            expected_pitch: expected.map(|n| n.0),
            expected_frame: expected.map(|n| n.1),
            actual_pitch: actual.map(|n| n.0),
            actual_frame: actual.map(|n| n.1),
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
    ranked_cancellable(events, speed, boundaries, metered, &|| false)
        .expect("uncancellable review ranking")
}

pub(super) fn ranked_cancellable(
    events: &[ReviewEvent],
    speed: u8,
    boundaries: &[u64],
    metered: bool,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<Problem>, &'static str> {
    check_read(cancelled)?;
    if boundaries.len() < 2 {
        return Ok(Vec::new());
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
    for (index, event) in events.iter().enumerate() {
        check_read_at(index, cancelled)?;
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
    let compare = |(i, a): &(usize, Results), (j, b): &(usize, Results)| {
        (errors(b) * total(a))
            .cmp(&(errors(a) * total(b)))
            .then_with(|| timing(b).cmp(&timing(a)))
            .then_with(|| i.cmp(j))
    };
    // Only three windows can be shown. Select them with a bounded four-item
    // sort, instead of an uninterrupted sort of every populated window.
    let mut spans = Vec::with_capacity(4);
    for (index, entry) in summaries.into_iter().enumerate() {
        check_read_at(index, cancelled)?;
        let r = &entry.1;
        if total(r) > 0 && (errors(r) > 0 || timing(r) > 0) {
            spans.push(entry);
            spans.sort_unstable_by(compare);
            spans.truncate(3);
        }
    }
    check_read(cancelled)?;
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
        return Ok(out);
    }
    for (index, event) in events.iter().enumerate() {
        check_read_at(index, cancelled)?;
        let start = boundaries[bucket(event)];
        if let Some(part) = out.iter_mut().find(|p| p.start == start) {
            part.events.push(*event);
        }
    }
    for part in &mut out {
        sorting::events(&mut part.events, cancelled)?;
    }
    check_read(cancelled)?;
    Ok(out)
}
