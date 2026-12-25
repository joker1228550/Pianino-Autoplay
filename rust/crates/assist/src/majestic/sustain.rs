//! MajesticSustain3179. Plan optional re-attacks on an immutable, grouped
//! keyboard projection. Times and identities always belong to that projection.
//! The historical 3.17.9 policy remains reproducible. Current Studio can
//! explicitly select the owner's measured two-second game note model.
use super::Layout;
use pianino_midi::{MAX_NOTES, Note, Song};

/// User-measured acoustic duration of one triggered Majestic note.
pub const MEASURED_NOTE_US: u64 = 2_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Policy {
    #[default]
    Legacy3179,
    MeasuredTwoSeconds,
}

impl Policy {
    pub const fn tail_us(self) -> u64 {
        match self {
            Self::Legacy3179 => 2_250_000,
            Self::MeasuredTwoSeconds => MEASURED_NOTE_US,
        }
    }

    pub const fn gap_us(self) -> u64 {
        MEASURED_NOTE_US
    }
}

const GRID_LIMIT: u64 = 100_000;
const REPEAT_LIMIT: usize = 500_000;
const WIDTH: usize = 6;
const MAX_DURATION: u64 = 86_400_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeat {
    /// Index of the original projected attack, never another repeat.
    pub index: usize,
    /// Absolute source microseconds, before the playback speed multiplier.
    pub at_us: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// In ascending time and then projection order.
    pub repeats: Vec<Repeat>,
    /// Positions blocked by a chord wider than six or nearby attacks.
    pub skipped_dense: usize,
    /// Positions blocked by a same-key attack or an unsafe chord member.
    pub skipped_conflict: usize,
    /// Number of original notes with no resolved key.
    pub skipped_unmapped: usize,
    /// The legacy grid-visit limit was reached before the last release.
    pub grid_limited: bool,
}

/// A summary per projected note. Keep it separate from Plan: retained
/// repetitions are still compared by their musical identity and time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reason {
    Short,
    NextKey,
    NoBeat,
    NoOnset,
    GridEnd,
    Wide,
    Dense,
    Chord,
    Added,
    PartDense,
    PartConflict,
    Generated,
    Layout,
    Overload,
    RejectedTiming,
    RejectedSpacing,
    RejectedCopy,
}

impl Reason {
    pub(super) fn label(self, policy: Policy) -> &'static str {
        match self {
            Self::Short if policy == Policy::MeasuredTwoSeconds => {
                "Автоповтор требует не менее 4 с: два полных звучания по 2 с."
            }
            Self::Short => "Для повтора нота должна звучать не меньше 4,25 с.",
            Self::NextKey => "До следующего нажатия той же клавиши не хватает времени.",
            Self::NoBeat if policy == Policy::MeasuredTwoSeconds => {
                "Нет подходящей доли с запасом полного звучания 2 с до конца ноты."
            }
            Self::NoBeat => "Нет подходящей доли с запасом 2,25 с до конца ноты.",
            Self::NoOnset => "Нет подходящего нажатия, с которым можно совместить повтор.",
            Self::GridEnd => "До конца ноты не удалось проверить всю сетку долей.",
            Self::Wide => "В аккорде одновременно звучит больше шести нот.",
            Self::Dense => "С повтором в пределах ±120 мс было бы больше шести нажатий.",
            Self::Chord => "Нельзя повторить все звучащие ноты аккорда вместе.",
            Self::Added => "Повтор поддерживает звучание длинной ноты.",
            Self::PartDense => "Часть повторов пропущена в плотных местах.",
            Self::PartConflict => "Часть повторов пропущена, чтобы не мешать другим нотам.",
            Self::Generated => "Автоповтор продлевает звучание исходной ноты.",
            Self::Layout => "Повторы отключены из-за назначений клавиш в партии.",
            Self::Overload => "Партия перегружена даже без повторов.",
            Self::RejectedTiming => "Все повторы сняты после проверки времени нажатий.",
            Self::RejectedSpacing => "После записи в MIDI интервалы повторов слишком короткие.",
            Self::RejectedCopy => "Игровую MIDI-копию удалось создать только без повторов.",
        }
    }

    // Preserve the first concrete reason for skipping a position. If a
    // different position passes, report the partial result in either order.
    fn skipped(&mut self, why: Self) {
        *self = match *self {
            Self::Added => why.accepted(),
            Self::NoBeat | Self::NoOnset | Self::GridEnd => why,
            current => current,
        };
    }

    fn accepted(self) -> Self {
        match self {
            Self::Wide | Self::Dense | Self::PartDense => Self::PartDense,
            Self::NextKey | Self::Chord | Self::PartConflict => Self::PartConflict,
            _ => Self::Added,
        }
    }
}

// All four real-time thresholds in µs divide exactly by 100. Scale the
// thresholds, never the events, so a single source microsecond still matters.
struct Limits {
    gap: u64,
    tail: u64,
    near: u64,
    snap: u64,
}

impl Limits {
    fn at(speed: u16, policy: Policy) -> Self {
        let pct = u64::from(speed);
        Self {
            gap: policy.gap_us() / 100 * pct,
            tail: policy.tail_us() / 100 * pct,
            near: 1_200 * pct,
            snap: 100 * pct,
        }
    }
}

fn snap(notes: &[Note], at: u64, window: u64) -> u64 {
    let right = notes.partition_point(|n| n.start_us < at);
    let left = right.checked_sub(1).map(|i| notes[i].start_us);
    left.into_iter()
        .chain(notes.get(right).map(|n| n.start_us))
        .min_by_key(|&us| at.abs_diff(us))
        .filter(|&us| at.abs_diff(us) <= window)
        .unwrap_or(at)
}

/// Pick the smallest power-of-two multiple of the first quarter note
/// reaching the required real-time gap. Later tempo changes move the beat
/// grid but do not restart it. The per-voice checks still run at every beat.
fn grid(
    notes: &[Note],
    source: Option<&Song>,
    gap: u64,
    until: u64,
) -> Result<(Vec<u64>, bool), &'static str> {
    let mut points = Vec::new();
    if let Some(song) = source
        && song.ppq > 0
        && let Some(first) = song.tempo_map.tick_to_us(u64::from(song.ppq))
        && first > 0
    {
        let mut multiple = 1;
        while first.saturating_mul(multiple) < gap {
            multiple *= 2;
        }
        let step = u64::from(song.ppq) * multiple;
        for k in 1..=GRID_LIMIT + 1 {
            let at = song
                .tempo_map
                .tick_to_us(step * k)
                .ok_or("Слишком длинная карта темпа")?;
            if at >= until {
                return Ok((points, false));
            }
            if k > GRID_LIMIT {
                return Ok((points, true));
            }
            points.push(at);
        }
    }
    // A recording without a trusted map can borrow actual attack positions.
    // Only a single, isolated attack group gets a real-time interval.
    let first = notes[0].start_us;
    if notes[notes.len() - 1].start_us != first {
        points.extend(notes.iter().map(|n| n.start_us));
        points.dedup();
        return Ok((points, false));
    }
    let count = (until - first - 1) / gap;
    points.extend((1..=count.min(GRID_LIMIT)).map(|k| first + gap * k));
    Ok((points, count > GRID_LIMIT))
}

/// Extra positions for recordings without a beat map, only by explicit
/// request. Keep all real onsets. Consider a group in isolation only after
/// every other group has ended and if no later onset can support this one.
/// The two latest ends suffice throughout each gap.
fn isolated_tails(notes: &[Note], until: &[u64], limits: &Limits, points: &mut Vec<u64>) -> bool {
    let mut longest = (0u64, 0u64);
    let mut second = 0;
    let mut index = 0;
    let mut count = 0;
    while index < notes.len() {
        let onset = notes[index].start_us;
        let mut end = 0;
        while index < notes.len() && notes[index].start_us == onset {
            end = end.max(until[index]);
            index += 1;
        }
        if end > longest.0 {
            second = longest.0;
            longest = (end, onset);
        } else {
            second = second.max(end);
        }
        let (stop, start) = longest;
        let next = notes.get(index).map_or(MAX_DURATION, |n| n.start_us);
        if next + limits.tail <= stop || stop < start + limits.gap + limits.tail {
            continue;
        }
        // An early grace note is not a new pulse. A later onset may
        // already contain a re-attack, so leave a full gap after it.
        let anchor = if onset - start < limits.gap {
            start
        } else {
            onset
        };
        let mut at = anchor + limits.gap;
        while at + limits.tail <= stop && at + limits.near < next {
            if at >= second && at > onset + limits.near {
                if count == GRID_LIMIT {
                    return true;
                }
                points.push(at);
                count += 1;
            }
            at += limits.gap;
        }
    }
    false
}

/// The same game key may have different source pitches after remapping.
/// Its next authored attack supersedes the previous voice permanently.
/// An unmapped member retains a separate slot so it blocks a partial chord.
fn bounds(notes: &[Note], layout: &Layout, plan: &mut Plan) -> Vec<u64> {
    let mut next = [u64::MAX; 512 + 128];
    let mut until = vec![0; notes.len()];
    for (i, n) in notes.iter().enumerate().rev() {
        let pitch = usize::from(n.pitch);
        let slot = if let Some(key) = layout[pitch] {
            2 * usize::from(key.code) + usize::from(key.shift)
        } else {
            plan.skipped_unmapped += 1;
            512 + pitch
        };
        until[i] = n.end_us.min(next[slot]);
        next[slot] = n.start_us;
    }
    until
}

/// Pass the pre-repeat projection on every call. With a verified retained
/// list, recheck only those exact (index, time) pairs. An empty retained
/// list forbids all additions. Only a fresh explicit review passes None.
/// The caller owns document identity and must discard stale indices on edits.
pub fn plan(
    notes: &[Note],
    layout: &Layout,
    source: Option<&Song>,
    speed: u16,
    retained: Option<&[Repeat]>,
) -> Result<Plan, &'static str> {
    evaluate(notes, layout, source, speed, retained).map(|(plan, _)| plan)
}

pub(super) fn evaluate(
    notes: &[Note],
    layout: &Layout,
    source: Option<&Song>,
    speed: u16,
    retained: Option<&[Repeat]>,
) -> Result<(Plan, Vec<Reason>), &'static str> {
    evaluate_mode(notes, layout, source, speed, retained, false)
}

pub(super) fn evaluate_mode(
    notes: &[Note],
    layout: &Layout,
    source: Option<&Song>,
    speed: u16,
    retained: Option<&[Repeat]>,
    fill_tails: bool,
) -> Result<(Plan, Vec<Reason>), &'static str> {
    evaluate_policy(
        notes,
        layout,
        source,
        speed,
        retained,
        fill_tails,
        Policy::Legacy3179,
    )
}

/// Current Studio selects the measured tail without changing legacy calls.
pub(super) fn evaluate_policy(
    notes: &[Note],
    layout: &Layout,
    source: Option<&Song>,
    speed: u16,
    retained: Option<&[Repeat]>,
    fill_tails: bool,
    policy: Policy,
) -> Result<(Plan, Vec<Reason>), &'static str> {
    if speed == 0 {
        return Err("Скорость должна быть больше нуля");
    }
    if notes.len() > MAX_NOTES || retained.is_some_and(|r| r.len() > REPEAT_LIMIT) {
        return Err("Слишком много нот или повторов");
    }
    if !notes.is_sorted_by_key(|n| n.start_us)
        || notes
            .iter()
            .any(|n| n.pitch > 127 || n.end_us <= n.start_us || n.end_us > MAX_DURATION)
    {
        return Err("Проверьте порядок и длительность клавиатурных нот");
    }
    let mut out = Plan::default();
    let Some(end) = notes.iter().map(|n| n.end_us).max() else {
        return Ok((out, Vec::new()));
    };
    let limits = Limits::at(speed, policy);
    let until = bounds(notes, layout, &mut out);
    let mut reviewed = Vec::new();
    let points = if let Some(saved) = retained {
        reviewed.extend(
            saved
                .iter()
                .filter(|r| {
                    notes
                        .get(r.index)
                        .is_some_and(|n| n.start_us < r.at_us && r.at_us < n.end_us)
                })
                .map(|r| (r.at_us, r.index)),
        );
        reviewed.sort_unstable();
        let mut times: Vec<_> = reviewed.iter().map(|r| r.0).collect();
        times.dedup();
        times
    } else {
        let (mut times, limited) = grid(notes, source, limits.gap, end)?;
        out.grid_limited = limited;
        // In a tie the earlier original attack wins. Never snap a saved
        // repeat to a different attack after a tempo or mapping change.
        for at in &mut times {
            *at = snap(notes, *at, limits.snap);
        }
        if fill_tails && source.is_none() && notes[0].start_us != notes.last().unwrap().start_us {
            out.grid_limited |= isolated_tails(notes, &until, &limits, &mut times);
            times.sort_unstable();
        }
        times.dedup();
        times
    };
    let mut reasons: Vec<_> = notes
        .iter()
        .zip(&until)
        .map(|(n, &stop)| {
            let earliest_end = n.start_us + limits.gap + limits.tail;
            if n.end_us < earliest_end {
                Reason::Short
            } else if stop < earliest_end {
                Reason::NextKey
            } else if out.grid_limited && points.last().is_some_and(|&p| p + limits.tail < stop) {
                Reason::GridEnd
            } else if source.is_some() {
                Reason::NoBeat
            } else {
                Reason::NoOnset
            }
        })
        .collect();
    let mut last: Vec<_> = notes.iter().map(|n| n.start_us).collect();
    let mut active = Vec::<usize>::new();
    let mut candidates = Vec::new();
    let (mut cursor, mut left, mut right, mut reviewed_start) = (0, 0, 0, 0);
    for at in points {
        // At most one active voice per resolved key. Indices remain in
        // original onset order, so a chord is one contiguous slice.
        active.retain(|&i| until[i] > at);
        while cursor < notes.len() && notes[cursor].start_us <= at {
            if until[cursor] > at {
                active.push(cursor);
            }
            cursor += 1;
        }
        while left < notes.len() && notes[left].start_us < at.saturating_sub(limits.near) {
            left += 1;
        }
        while right < notes.len() && notes[right].start_us <= at + limits.near {
            right += 1;
        }
        let mut reviewed_end = reviewed_start;
        while reviewed_end < reviewed.len() && reviewed[reviewed_end].0 == at {
            reviewed_end += 1;
        }
        let allowed = &reviewed[reviewed_start..reviewed_end];
        reviewed_start = reviewed_end;
        candidates.clear();
        let mut dense = false;
        let mut conflict = false;
        for chord in active.chunk_by(|&a, &b| notes[a].start_us == notes[b].start_us) {
            let potential = |i: usize| {
                at - last[i] >= limits.gap
                    && notes[i].end_us - at >= limits.tail
                    && (retained.is_none() || allowed.binary_search(&(at, i)).is_ok())
            };
            if !chord.iter().any(|&i| potential(i)) {
                continue;
            }
            if chord.len() > WIDTH {
                dense = true;
                for &i in chord {
                    if potential(i) {
                        reasons[i].skipped(Reason::Wide);
                    }
                }
            } else if chord.iter().any(|&i| {
                !potential(i)
                    || until[i] - at < limits.tail
                    || layout[usize::from(notes[i].pitch)].is_none()
            }) {
                conflict = true;
                for &i in chord {
                    if potential(i) {
                        reasons[i].skipped(if until[i] - at < limits.tail {
                            Reason::NextKey
                        } else {
                            Reason::Chord
                        });
                    }
                }
            } else {
                candidates.extend_from_slice(chord);
            }
        }
        out.skipped_conflict += usize::from(conflict);
        let over_capacity = !candidates.is_empty() && right - left + candidates.len() > WIDTH;
        out.skipped_dense += usize::from(dense || over_capacity);
        if over_capacity {
            for &i in &candidates {
                reasons[i].skipped(Reason::Dense);
            }
            continue;
        }
        if out.repeats.len() + candidates.len() > REPEAT_LIMIT {
            return Err("Слишком много повторов длинных нот");
        }
        for &index in &candidates {
            last[index] = at;
            reasons[index] = reasons[index].accepted();
            out.repeats.push(Repeat { index, at_us: at });
        }
    }
    Ok((out, reasons))
}

#[cfg(test)]
mod tests;
