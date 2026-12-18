use super::proto::{Marker, Parsed};
use super::{Error, Event, MAX_DURATION_MS, Note, Stats, check};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

const DRUMS: [i32; 9] = [2, 31, 36, 39, 40, 42, 53, 60, 64];

struct ValueTrack {
    initial: f64,
    markers: Vec<Marker>,
}
impl ValueTrack {
    fn new(initial: f64) -> Self {
        Self {
            initial,
            markers: Vec::new(),
        }
    }
    fn at(&self, time: f64) -> f64 {
        let lo = self.markers.partition_point(|m| m.time <= time);
        let (mut value, start) = if lo == 0 {
            (self.initial, 0.)
        } else {
            (self.markers[lo - 1].value, self.markers[lo - 1].time)
        };
        if let Some(next) = self.markers.get(lo).filter(|m| m.blend && m.time > start) {
            value += (next.value - value) * (time - start) / (next.time - start);
        }
        value
    }
}

type Built = (u16, Vec<Note>, Vec<Event>, f64, Stats);

pub(super) fn build(mut input: Parsed, cancel: &AtomicBool) -> Result<Built, Error> {
    check(cancel)?;
    let mut stats = Stats {
        source_notes: input.notes.len() as u32,
        markers: input.markers.len() as u32,
        has_stack: input.instruments.values().any(|i| i.stack),
        ..Stats::default()
    };
    let mut tempo = ValueTrack::new(f64::from(input.bpm));
    let mut volume = ValueTrack::new(input.master_volume);
    let mut instrument_volume: HashMap<i32, ValueTrack> = HashMap::new();
    let mut detune: HashMap<i32, ValueTrack> = HashMap::new();
    input.markers.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap()
            .then(a.index.cmp(&b.index))
    });
    check(cancel)?;
    // Classify once rather than rescanning all markers for every instrument.
    // The stable global order is also each individual track's exact order.
    for (i, marker) in input.markers.into_iter().enumerate() {
        if i & 1023 == 0 {
            check(cancel)?;
        }
        let settings = input
            .instruments
            .get(&marker.instrument)
            .copied()
            .unwrap_or_default();
        match marker.setting {
            0 => tempo.markers.push(marker),
            8 => volume.markers.push(marker),
            1 => instrument_volume
                .entry(marker.instrument)
                .or_insert_with(|| ValueTrack::new(settings.volume))
                .markers
                .push(marker),
            11 => detune
                .entry(marker.instrument)
                .or_insert_with(|| ValueTrack::new(settings.detune))
                .markers
                .push(marker),
            _ => stats.unsupported_markers = true,
        }
    }
    let max_column = input
        .notes
        .iter()
        .map(|n| n.time.floor() as usize)
        .max()
        .unwrap_or(0);
    let mut columns = Vec::with_capacity(max_column + 1);
    let mut start = 0.;
    let mut previous_length = 0.;
    for column in 0..=max_column {
        if column & 1023 == 0 {
            check(cancel)?;
        }
        let length = 15_000. / tempo.at(column as f64);
        if column > 0 {
            start += previous_length;
        }
        if start > MAX_DURATION_MS {
            return Err(Error::TooLong);
        }
        columns.push((start, length));
        previous_length = length;
    }
    input.notes.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap()
            .then(a.index.cmp(&b.index))
    });
    check(cancel)?;
    let mut notes = Vec::with_capacity(input.notes.len());
    let mut duration_ms: f64 = 0.;
    for note in input.notes {
        check(cancel)?;
        if note.annotation || note.instrument == -1 {
            stats.annotations += 1;
            continue;
        }
        // Rust's signed remainder matches C# here, including negative IDs.
        if DRUMS.contains(&(note.instrument % 10_000)) {
            stats.drums += 1;
            continue;
        }
        if note.length <= 0. {
            stats.zero_length += 1;
            continue;
        }
        let settings = input
            .instruments
            .get(&note.instrument)
            .copied()
            .unwrap_or_default();
        let iv = instrument_volume
            .get(&note.instrument)
            .map_or(settings.volume, |t| t.at(note.time));
        let tuning = detune
            .get(&note.instrument)
            .map_or(settings.detune, |t| t.at(note.time))
            / 100.;
        let loudness = note.volume * iv * volume.at(note.time);
        if loudness <= 0. {
            stats.muted += 1;
            continue;
        }
        if (tuning - tuning.round_ties_even()).abs() > 0.00001 {
            stats.microtones += 1;
        }
        let pitch = f64::from(note.pitch) + (tuning + 0.5).floor();
        if !(0. ..=127.).contains(&pitch) {
            return Err(Error::PitchRange);
        }
        let column = note.time.floor() as usize;
        let (column_start, column_length) = columns[column];
        let start_ms = column_start + (note.time - column as f64) * column_length;
        // Deliberately use the starting column's tempo throughout the hold.
        // Integrating subsequent tempo changes would differ from the player.
        let duration = note.length * column_length;
        let end = start_ms + duration;
        if !end.is_finite() || end > MAX_DURATION_MS {
            return Err(Error::TooLong);
        }
        duration_ms = duration_ms.max(end);
        notes.push(Note {
            start_ms,
            duration_ms: duration,
            pitch: pitch as u8,
            velocity: (loudness.min(1000.) * 100.)
                .round_ties_even()
                .clamp(1., 127.) as u8,
            source_index: note.index,
            instrument: note.instrument,
        });
    }
    if notes.is_empty() {
        return Err(Error::NoMelody);
    }
    stats.melodic_notes = notes.len() as u32;
    let mut events = Vec::with_capacity(notes.len() * 2);
    let mut releases = [[0.; 16]; 128];
    for note in &notes {
        check(cancel)?;
        let lanes = &mut releases[usize::from(note.pitch)];
        let channel = lanes
            .iter()
            .position(|&time| time <= note.start_ms)
            .ok_or(Error::TooManyOverlaps)?;
        let end = note.start_ms + note.duration_ms;
        lanes[channel] = end;
        events.push(Event {
            time_ms: note.start_ms,
            status: 0x90 | channel as u8,
            data1: note.pitch,
            data2: note.velocity,
        });
        events.push(Event {
            time_ms: end,
            status: 0x80 | channel as u8,
            data1: note.pitch,
            data2: 0,
        });
    }
    // `sort_by` is stable: equally timed messages of the same kind keep the
    // source insertion order, exactly like LINQ OrderBy / ThenBy.
    events.sort_by(|a, b| {
        a.time_ms
            .partial_cmp(&b.time_ms)
            .unwrap()
            .then((a.status & 0xf0).cmp(&(b.status & 0xf0)))
    });
    check(cancel)?;
    Ok((input.bpm as u16, notes, events, duration_ms, stats))
}
