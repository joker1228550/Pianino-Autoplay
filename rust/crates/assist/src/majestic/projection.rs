//! KeyboardMidiAdapter and KeyboardArrangement3175 on an immutable MIDI view.
//! Only pitch by whole octaves and reviewed group timing may change. Key
//! aliases and Shift conflicts are for the feasibility pass, never a reason
//! to discard one of two different pitches here.
use super::Layout;
use pianino_midi::{MAX_NOTES, Note, Song};

const INVALID: &str = "Проверьте ноты и шкалу времени MIDI";
const DRUM: &str = "Ударные остаются в исходном MIDI";
const UNMAPPED: &str = "В выбранном регистре нет назначения для этой высоты";

/// Indexed by the current Song::notes position. The editor can map this index
/// back to its permanent track/ordinal identity without relying on pitch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    pub destination: Option<usize>,
    /// Pitch after explicit register changes, before folding into the layout.
    pub requested: i16,
    pub pulse: bool,
    pub reason: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Projection {
    pub notes: Vec<Note>,
    /// For each projected attack, all original indices, including unisons.
    pub sources: Vec<Vec<usize>>,
    pub routes: Vec<Route>,
    pub duration_ticks: u64,
    pub duration_us: u64,
    pub folded: usize,
    pub register_changed: usize,
    pub merged: usize,
    /// Subset of merged, from the optional 60 ms pass.
    pub sustained: usize,
    pub shifted: usize,
    pub drums: usize,
    pub unavailable: usize,
    pub pulses: usize,
}

/// Exact source time in microseconds * PPQ. Comparing already truncated
/// microseconds would accept events just beyond a grouping boundary. An
/// inverse map is needed for the old one-millisecond minimum note length.
struct Clock {
    ppq: u128,
    points: Vec<(u64, u128, u32)>,
}

impl Clock {
    fn new(song: &Song) -> Self {
        let mut points = Vec::with_capacity(song.tempo_map.changes().len());
        let (mut from, mut time, mut tempo) = (0, 0, 0u32);
        for (tick, next) in song.tempo_map.changes() {
            time += u128::from(tick - from) * u128::from(tempo);
            points.push((tick, time, next));
            (from, tempo) = (tick, next);
        }
        Self {
            ppq: song.ppq.into(),
            points,
        }
    }

    fn at(&self, tick: u64) -> u128 {
        let i = self.points.partition_point(|p| p.0 <= tick);
        let (from, time, tempo) = self.points[i - 1];
        time + u128::from(tick - from) * u128::from(tempo)
    }

    fn tick_at_least(&self, target: u128) -> Result<u64, &'static str> {
        let i = self.points.partition_point(|p| p.1 <= target);
        let (from, time, tempo) = self.points[i - 1];
        u64::try_from(u128::from(from) + (target - time).div_ceil(tempo.into()))
            .map_err(|_| INVALID)
    }

    fn within(&self, from: u64, to: u64, ms: u32, speed: u16) -> bool {
        (self.at(to) - self.at(from)) * 100 <= u128::from(ms) * 1000 * self.ppq * u128::from(speed)
    }

    fn sustained(&self, first: &Note, next: &Note, speed: u16) -> bool {
        if first.end_tick <= next.start_tick
            || !self.within(first.start_tick, next.start_tick, 60, speed)
        {
            return false;
        }
        let (a, b) = (self.at(first.start_tick), self.at(first.end_tick));
        let (c, d) = (self.at(next.start_tick), self.at(next.end_tick));
        let shorter = (b - a).min(d - c);
        shorter * 100 >= 250_000 * self.ppq * u128::from(speed) && (b.min(d) - c) * 5 >= shorter * 4
    }
}

fn fold(requested: i16, first: i16, last: i16, layout: &Layout) -> Option<u8> {
    let pitch = if requested < first {
        first + (requested - first).rem_euclid(12)
    } else if requested > last {
        last - (last - requested).rem_euclid(12)
    } else {
        requested
    };
    if !(first..=last).contains(&pitch) || layout[pitch as usize].is_none() {
        return None;
    }
    Some(pitch as u8)
}

struct Attack {
    note: Note,
    sources: Vec<usize>,
    // Unextended source release distinguishes a new articulation from a
    // doubled layer, even if the one-ms pulse now overlaps the next attack.
    source_end: u64,
    last_on: u64,
}

fn merge(note: &mut Note, next: &Note) {
    note.velocity = note.velocity.max(next.velocity);
    if (next.end_tick, next.release_order) > (note.end_tick, note.release_order) {
        note.end_tick = next.end_tick;
        note.end_us = next.end_us;
        note.release_order = next.release_order;
        note.release_event_order = next.release_event_order;
        note.release_velocity = next.release_velocity;
    }
}

/// First pass. Chords use one fixed anchor. An explicit release followed by
/// a short same-pitch attack stays separate even inside the chord window.
pub fn group_only(song: &Song, layout: &Layout, speed: u16) -> Result<Projection, &'static str> {
    project_with_offsets(song, layout, speed, 0, &[], false)
}

/// Second candidate for an overloaded grouping. Start from the same source
/// each time. Only overlapping long unisons qualify for further coalescing.
pub fn project(song: &Song, layout: &Layout, speed: u16) -> Result<Projection, &'static str> {
    project_with_offsets(song, layout, speed, 0, &[], true)
}

/// Octave offsets are additive. The slice uses the zero-based source track,
/// with omitted entries treated as zero. Speed is the selected percentage
/// before any suggested slowdown. Output timestamps stay in source ticks.
pub fn project_with_offsets(
    song: &Song,
    layout: &Layout,
    speed: u16,
    global: i8,
    track_octaves: &[i8],
    coalesce: bool,
) -> Result<Projection, &'static str> {
    if speed == 0 || song.ppq == 0 || song.notes.len() > MAX_NOTES {
        return Err(INVALID);
    }
    let clock = Clock::new(song);
    let low = layout.iter().position(Option::is_some).unwrap_or(128) as i16;
    let high = layout.iter().rposition(Option::is_some).unwrap_or(0) as i16;
    let mut out = Projection {
        duration_ticks: song.duration_ticks,
        routes: Vec::with_capacity(song.notes.len()),
        ..Projection::default()
    };
    let mut grouped = Vec::<Attack>::new();
    let mut last = [None::<usize>; 128];
    let mut anchor = None::<(u64, u64)>;
    let mut previous = 0;
    for (index, src) in song.notes.iter().enumerate() {
        if src.pitch > 127
            || src.channel > 15
            || !(1..=127).contains(&src.velocity)
            || src.start_tick < previous
            || src.end_tick < src.start_tick
            || src.end_tick > song.duration_ticks
        {
            return Err(INVALID);
        }
        previous = src.start_tick;
        let track = track_octaves
            .get(usize::from(src.track))
            .copied()
            .unwrap_or(0);
        let requested = i16::from(src.pitch) + 12 * (i16::from(global) + i16::from(track));
        out.routes.push(Route {
            requested,
            destination: None,
            pulse: false,
            reason: None,
        });
        if src.channel == 9 {
            out.drums += 1;
            out.routes[index].reason = Some(DRUM);
            continue;
        }
        let Some(pitch) = fold(requested, low, high, layout) else {
            out.unavailable += 1;
            out.routes[index].reason = Some(UNMAPPED);
            continue;
        };
        out.folded += usize::from(i16::from(pitch) != requested);
        out.register_changed += usize::from(pitch != src.pitch);
        let mut n = src.clone();
        n.pitch = pitch;
        let start = clock.at(src.start_tick);
        n.start_us = u64::try_from(start / clock.ppq).map_err(|_| INVALID)?;
        let minimum = start + 1000 * clock.ppq;
        if clock.at(n.end_tick) < minimum {
            n.end_tick = clock.tick_at_least(minimum)?;
            out.routes[index].pulse = true;
            out.pulses += 1;
        }
        n.end_us = song.tempo_map.tick_to_us(n.end_tick).ok_or(INVALID)?;
        out.duration_ticks = out.duration_ticks.max(n.end_tick);
        if anchor.is_none_or(|(tick, _)| !clock.within(tick, n.start_tick, 10, speed)) {
            anchor = Some((n.start_tick, n.start_us));
        }
        let (tick, us) = anchor.unwrap();
        let slot = &mut last[usize::from(pitch)];
        let mut detached = false;
        if let Some(a) = slot.map(|i| &mut grouped[i]) {
            let same = a.last_on == n.start_tick;
            if same || (a.note.start_tick >= tick && a.source_end > n.start_tick) {
                // Exact source unisons count once in the 10 ms pass.
                out.shifted += usize::from(!same);
                merge(&mut a.note, &n);
                a.last_on = n.start_tick;
                a.source_end = a.source_end.max(src.end_tick);
                a.sources.push(index);
                continue;
            }
            // Never snap a detached repeat backwards across the preceding
            // release, even if another pitch started this group earlier.
            detached =
                a.source_end <= n.start_tick && (a.source_end > tick || a.note.start_tick >= tick);
        }
        if !detached {
            out.shifted += usize::from(n.start_tick != tick);
            n.start_tick = tick;
            n.start_us = us;
        }
        *slot = Some(grouped.len());
        grouped.push(Attack {
            note: n,
            sources: vec![index],
            source_end: src.end_tick,
            last_on: src.start_tick,
        });
    }
    grouped.sort_unstable_by_key(|a| (a.note.start_tick, a.note.pitch));
    last.fill(None);
    for attack in grouped {
        let n = &attack.note;
        let slot = &mut last[usize::from(n.pitch)];
        if coalesce
            && let Some(i) = *slot
            && clock.sustained(&out.notes[i], n, speed)
        {
            merge(&mut out.notes[i], n);
            out.sources[i].extend(attack.sources);
            out.sustained += 1;
        } else {
            *slot = Some(out.notes.len());
            out.notes.push(attack.note);
            out.sources.push(attack.sources);
        }
    }
    for (index, members) in out.sources.iter().enumerate() {
        out.merged += members.len() - 1;
        for &source in members {
            out.routes[source].destination = Some(index);
        }
    }
    out.duration_us = song
        .tempo_map
        .tick_to_us(out.duration_ticks)
        .ok_or(INVALID)?;
    Ok(out)
}

#[cfg(test)]
mod tests;
