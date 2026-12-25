//! Measured Majestic note envelope: a new attack sounds for 2,000 ms.
//! Do not confuse acoustic duration with the much shorter key hold. Schedule
//! per authored chord in the *encoded* real-time tempo map, never on an
//! arbitrary bar grid. A complete repeat may not extend past its authored
//! release or the next attack of the resolved key. Incomplete tails are
//! reported, not silently extended. This is an owner-supplied measurement,
//! not a new hardware or live-game acceptance result.
use super::{
    Layout,
    file::{Export, position_at_least},
    sustain::{Plan, Reason, Repeat},
};
use pianino_midi::{MAX_NOTES, Note, Song};
use std::{cmp::Reverse, collections::BinaryHeap};

pub const SOUND_US: u64 = 2_000_000;
const ROUND_LIMIT_US: u64 = 10_000;
const NEAR: u64 = 120_000;
const WIDTH: usize = 6;
const VISIT_LIMIT: usize = 500_000;
const MAX_DURATION: u64 = 86_400_000_000;
const BAD: &str = "Не удалось проверить двухсекундное звучание";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AcousticReport {
    /// Original projected attacks whose effective span is shorter than 2 s.
    /// Actual note-off behavior in the game is not assumed to be controllable.
    pub short_notes: usize,
    /// Projected notes with some intended sounding interval not covered by
    /// an original or generated two-second envelope.
    pub uncovered_notes: usize,
    /// Largest sum of uncovered microseconds for any one projected note.
    pub max_uncovered_us: u64,
}

impl AcousticReport {
    pub fn label(self) -> String {
        format!(
            "Звук 2 с · непокрытых нот: {} (до {:.2} с) · короче 2 с: {}",
            self.uncovered_notes,
            self.max_uncovered_us as f64 / 1_000_000.,
            self.short_notes
        )
    }
}

fn ends(notes: &[Note], layout: &Layout) -> Vec<u64> {
    let mut next = [u64::MAX; 512 + 128];
    let mut ends = vec![0; notes.len()];
    for (i, note) in notes.iter().enumerate().rev() {
        let pitch = usize::from(note.pitch);
        let slot = layout[pitch]
            .map_or(512 + pitch, |key| usize::from(key.code) * 2 + usize::from(key.shift));
        ends[i] = note.end_us.min(next[slot]);
        next[slot] = note.start_us;
    }
    ends
}

fn authored_window(notes: &[Note], at: u64) -> (usize, usize) {
    (
        notes.partition_point(|n| n.start_us < at.saturating_sub(NEAR)),
        notes.partition_point(|n| n.start_us <= at.saturating_add(NEAR)),
    )
}

fn generated_window(times: &[u64], at: u64) -> (usize, usize) {
    (
        times.partition_point(|&v| v < at.saturating_sub(NEAR)),
        times.partition_point(|&v| v <= at.saturating_add(NEAR)),
    )
}

/// Check both the new window and every existing event whose window would
/// gain the new attack. A later group cannot invalidate an earlier one.
fn capacity(notes: &[Note], generated: &[u64], at: u64, count: usize) -> bool {
    let fits = |time| {
        let (l, r) = authored_window(notes, time);
        let (a, b) = generated_window(generated, time);
        r - l + b - a + count <= WIDTH
    };
    if !fits(at) {
        return false;
    }
    let (l, r) = authored_window(notes, at);
    let (a, b) = generated_window(generated, at);
    notes[l..r].iter().all(|n| fits(n.start_us))
        && generated[a..b].iter().all(|&time| fits(time))
}

fn valid(baseline: &Export) -> bool {
    let notes = &baseline.song.notes;
    notes.len() == baseline.order.len()
        && notes.len() <= MAX_NOTES
        && baseline.generated.iter().all(|&v| !v)
        && notes.is_sorted_by_key(|n| n.start_us)
        && notes.iter().all(|n| n.pitch < 128 && n.start_us < n.end_us && n.end_us <= MAX_DURATION)
        && baseline.order.iter().all(|&i| i < notes.len())
}

pub(super) fn evaluate(
    source: &Song,
    baseline: &Export,
    layout: &Layout,
) -> Result<(Plan, Vec<Reason>), &'static str> {
    if !valid(baseline) {
        return Err(BAD);
    }
    let notes = &baseline.song.notes;
    let until = ends(notes, layout);
    let mut out = Plan::default();
    let mut why = vec![Reason::MeasuredPending; notes.len()];
    let mut groups = Vec::new();
    let mut queue = BinaryHeap::new();
    let mut first = 0;
    while first < notes.len() {
        let onset = notes[first].start_us;
        let end = first + notes[first..].partition_point(|n| n.start_us == onset);
        let last = until[first..end].iter().copied().max().ok_or(BAD)?;
        let index = groups.len();
        groups.push((first, end, last));
        for i in first..end {
            why[baseline.order[i]] = if notes[i].end_us - onset < SOUND_US * 2 {
                Reason::MeasuredShort
            } else if until[i].saturating_sub(onset) < SOUND_US * 2 {
                Reason::NextKey
            } else {
                Reason::MeasuredPending
            };
        }
        if last >= onset + SOUND_US * 2 {
            queue.push(Reverse((onset + SOUND_US, index)));
        }
        first = end;
    }
    let mut times = Vec::new();
    let mut visits = 0;
    while let Some(Reverse((deadline, group))) = queue.pop() {
        if visits == VISIT_LIMIT {
            out.grid_limited = true;
            break;
        }
        visits += 1;
        let (first, end, last) = groups[group];
        let tick = position_at_least(&baseline.song, deadline)?;
        let at = baseline.song.tempo_map.tick_to_us(tick).ok_or(BAD)?;
        let in_grid = at - deadline <= ROUND_LIMIT_US;
        let next = if in_grid { at } else { deadline } + SOUND_US;
        if last >= next + SOUND_US {
            queue.push(Reverse((next, group)));
        }
        // A voice that has already ended is not part of this active chord.
        // Never re-attack only part of an active chord whose other members
        // cannot safely sustain the same complete acoustic envelope.
        let active: Vec<_> = (first..end).filter(|&i| until[i] > at).collect();
        let eligible = |i: usize| {
            until[i] - at >= SOUND_US && layout[usize::from(notes[i].pitch)].is_some()
        };
        if !active.iter().any(|&i| eligible(i)) {
            continue;
        }
        let skip = if !in_grid {
            Some(Reason::MeasuredClock)
        } else if active.len() > WIDTH {
            out.skipped_dense += 1;
            Some(Reason::Wide)
        } else if !active.iter().all(|&i| eligible(i)) {
            out.skipped_conflict += 1;
            Some(Reason::Chord)
        } else if !capacity(notes, &times, at, active.len()) {
            out.skipped_dense += 1;
            Some(Reason::Dense)
        } else {
            None
        };
        if let Some(reason) = skip {
            for i in active.into_iter().filter(|&i| eligible(i)) {
                why[baseline.order[i]].skipped(reason);
            }
            continue;
        }
        if out.repeats.len() + active.len() + notes.len() > MAX_NOTES
            || out.repeats.len() + active.len() > VISIT_LIMIT
        {
            out.grid_limited = true;
            break;
        }
        let at_us = source.tempo_map.tick_to_us(tick).ok_or(BAD)?;
        for i in active {
            let index = baseline.order[i];
            why[index] = why[index].accepted();
            out.repeats.push(Repeat { index, at_us });
            times.push(at);
        }
    }
    out.repeats.sort_unstable_by_key(|r| (r.at_us, r.index));
    Ok((out, why))
}

pub(super) fn coverage(
    baseline: &Export,
    actual: &Export,
    layout: &Layout,
) -> Result<AcousticReport, &'static str> {
    if !valid(baseline) || actual.song.notes.len() != actual.order.len() {
        return Err(BAD);
    }
    let notes = &baseline.song.notes;
    let until = ends(notes, layout);
    let mut state = vec![None; notes.len()];
    let mut report = AcousticReport::default();
    for (i, note) in notes.iter().enumerate() {
        let stop = until[i].max(note.start_us);
        let audible = (note.start_us + SOUND_US).min(stop);
        report.short_notes += usize::from(stop - note.start_us < SOUND_US);
        let slot = state.get_mut(baseline.order[i]).ok_or(BAD)?;
        if slot.replace((stop, audible, 0u64)).is_some() {
            return Err(BAD);
        }
    }
    for (note, &index) in actual.song.notes.iter().zip(&actual.order) {
        let (stop, cursor, missing) = state.get_mut(index).and_then(Option::as_mut).ok_or(BAD)?;
        let onset = note.start_us.min(*stop);
        *missing += onset.saturating_sub(*cursor);
        *cursor = (*cursor).max((onset + SOUND_US).min(*stop));
    }
    for entry in state {
        let (stop, cursor, missing) = entry.ok_or(BAD)?;
        let missing = missing + stop.saturating_sub(cursor);
        report.uncovered_notes += usize::from(missing != 0);
        report.max_uncovered_us = report.max_uncovered_us.max(missing);
    }
    Ok(report)
}
