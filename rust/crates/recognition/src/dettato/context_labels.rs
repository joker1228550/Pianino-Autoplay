//! Experimental projection of whole-context instrument decisions onto the
//! ordinary native SMF's existing attacks. This is an explicit research
//! operation, not the queue's default recognition or a user MIDI editor.
use crate::{Note, check, writer};
use pianino_midi::ControlMessage;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::AtomicBool,
};

pub const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_NOTES: usize = 8192;
const ONSET: u64 = 384; // 40 ms: existing cross-context anchor bound
const OFFSET: u64 = 1440; // 150 ms: existing cross-context release bound
const INVALID: &str = "Некорректный MIDI исследования инструментов";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Row {
    drum: bool,
    program: u8,
    pitch: u8,
    on: u64,
    velocity: u8,
    off: u64,
}

struct Song {
    duration: u64,
    rows: Vec<Row>,
}

fn read(bytes: &[u8], stop: &AtomicBool) -> Result<Song, String> {
    check(stop)?;
    if bytes.len() > MAX_BYTES {
        return Err(INVALID.into());
    }
    let song = pianino_midi::parse(bytes).map_err(|_| INVALID)?;
    if song.format != 1
        || song.ppq != writer::PPQ
        || !(1..=24 * u64::from(writer::TICKS_PER_SECOND)).contains(&song.duration_ticks)
        || song.notes.is_empty()
        || song.notes.len() > MAX_NOTES
        || !song.tempo_map.changes().eq([(0, 500_000)])
    {
        return Err(INVALID.into());
    }
    let mut programs = BTreeMap::new();
    let mut gm = BTreeSet::new();
    for c in song.controls() {
        check(stop)?;
        let ControlMessage::Program(program) = c.message else {
            return Err(INVALID.into());
        };
        if c.tick != 0
            || c.channel == 9
            || programs.insert((c.port, c.channel), program).is_some()
            || !gm.insert(program)
        {
            return Err(INVALID.into());
        }
    }
    let mut rows = Vec::with_capacity(song.notes.len());
    for n in &song.notes {
        check(stop)?;
        let drum = n.channel == 9;
        let program = if drum {
            if n.port != 0 {
                return Err(INVALID.into());
            }
            0
        } else {
            *programs.get(&(n.port, n.channel)).ok_or(INVALID)?
        };
        if n.start_tick >= n.end_tick || n.end_tick > song.duration_ticks || n.release_velocity != 0
        {
            return Err(INVALID.into());
        }
        rows.push(Row {
            drum,
            program,
            pitch: n.pitch,
            on: n.start_tick,
            velocity: n.velocity,
            off: n.end_tick,
        });
    }
    Ok(Song {
        duration: song.duration_ticks,
        rows,
    })
}

type Lanes = [Vec<(u64, usize)>; 128];

fn lanes(rows: &[Row]) -> Lanes {
    let mut lanes: Lanes = std::array::from_fn(|_| Vec::new());
    for (i, r) in rows.iter().enumerate() {
        if !r.drum {
            lanes[usize::from(r.pitch)].push((r.on, i));
        }
    }
    for lane in &mut lanes {
        lane.sort_unstable();
    }
    lanes
}

fn near(lane: &[(u64, usize)], on: u64) -> &[(u64, usize)] {
    let lo = lane.partition_point(|&(tick, _)| tick < on.saturating_sub(ONSET));
    let hi = lane.partition_point(|&(tick, _)| tick <= on.saturating_add(ONSET));
    &lane[lo..hi]
}

fn blocked_pitches(rows: &[Row], stop: &AtomicBool) -> Result<BTreeSet<u8>, String> {
    // Same ordering as the ordinary SMF writer's attack order and FIFO
    // note-off pairing. Equal tick/velocity attacks are indistinguishable.
    let mut sorted = rows.to_vec();
    sorted.sort_unstable();
    let mut blocked = BTreeSet::new();
    for pair in sorted.windows(2) {
        check(stop)?;
        let (a, b) = (pair[0], pair[1]);
        if (a.drum, a.program, a.pitch) == (b.drum, b.program, b.pitch) && a.off > b.off {
            blocked.insert(a.pitch);
        }
    }
    Ok(blocked)
}

fn geometry(rows: &[Row]) -> Vec<(bool, u8, u64, u64, u8)> {
    let mut result: Vec<_> = rows
        .iter()
        .map(|r| (r.drum, r.pitch, r.on, r.off, r.velocity))
        .collect();
    result.sort_unstable();
    result
}

fn midi(rows: &[Row], duration: u64) -> Result<Vec<u8>, String> {
    let rate = f64::from(writer::TICKS_PER_SECOND);
    let notes: Vec<_> = rows
        .iter()
        .map(|r| writer::InstrumentNote {
            note: Note {
                start: r.on as f64 / rate,
                end: r.off as f64 / rate,
                pitch: r.pitch,
                velocity: r.velocity,
            },
            program: r.program,
            drum: r.drum,
            name: if r.drum {
                Some("Drums")
            } else {
                super::instruments::TABLE
                    .iter()
                    .find(|r2| r2.1 == r.program)
                    .map(|r2| r2.0)
            },
        })
        .collect();
    Ok(writer::dettato(&notes, duration as f64 / rate)?.transcription)
}

#[derive(Debug)]
pub struct ResultMidi {
    pub midi: Vec<u8>,
    pub notes: usize,
    pub matched: usize,
    pub unmatched: usize,
    pub ambiguous: usize,
    pub offset_rejected: usize,
    pub changed: usize,
    pub blocked_pitches: Vec<u8>,
}

/// Change only the label of a mutually unique pitch/onset match with a
/// compatible release. Never insert a donor note or delete a baseline one.
/// If changing labels makes a pitch's FIFO intervals ambiguous, retain
/// every original label for that pitch. Verify the actual written MIDI
/// against the intended multiset; do not assume a writer is lossless.
pub fn project(baseline: &[u8], donor: &[u8], stop: &AtomicBool) -> Result<ResultMidi, String> {
    let original = read(baseline, stop)?;
    let whole = read(donor, stop)?;
    if original.duration != whole.duration || !blocked_pitches(&original.rows, stop)?.is_empty() {
        return Err(INVALID.into());
    }
    let mut rows = original.rows.clone();
    let left = lanes(&original.rows);
    let right = lanes(&whole.rows);
    let (mut matched, mut unmatched, mut ambiguous, mut offset_rejected) = (0, 0, 0, 0);
    for (i, row) in original.rows.iter().enumerate() {
        check(stop)?;
        if row.drum {
            continue;
        }
        let pitch = usize::from(row.pitch);
        let others = near(&right[pitch], row.on);
        let [(_, j)] = others else {
            if others.is_empty() {
                unmatched += 1;
            } else {
                ambiguous += 1;
            }
            continue;
        };
        let evidence = whole.rows[*j];
        if near(&left[pitch], evidence.on) != [(row.on, i)] {
            ambiguous += 1;
            continue;
        }
        if row.off.abs_diff(evidence.off) > OFFSET {
            offset_rejected += 1;
            continue;
        }
        matched += 1;
        rows[i].program = evidence.program;
    }
    let blocked = blocked_pitches(&rows, stop)?;
    for (row, old) in rows.iter_mut().zip(&original.rows) {
        if blocked.contains(&row.pitch) {
            row.program = old.program;
        }
    }
    let changed = rows
        .iter()
        .zip(&original.rows)
        .filter(|(a, b)| a.program != b.program)
        .count();
    check(stop)?;
    let output = if changed == 0 {
        baseline.to_vec()
    } else {
        midi(&rows, original.duration)?
    };
    let actual = read(&output, stop)?;
    let mut expected = rows;
    expected.sort_unstable();
    let mut observed = actual.rows;
    observed.sort_unstable();
    if actual.duration != original.duration
        || expected != observed
        || geometry(&observed) != geometry(&original.rows)
    {
        return Err("Изменились интервалы MIDI при переносе инструментов".into());
    }
    check(stop)?;
    Ok(ResultMidi {
        midi: output,
        notes: observed.len(),
        matched,
        unmatched,
        ambiguous,
        offset_rejected,
        changed,
        blocked_pitches: blocked.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(program: u8, pitch: u8, on: u64, off: u64) -> Row {
        Row {
            drum: false,
            program,
            pitch,
            on,
            off,
            velocity: 80,
        }
    }

    #[test]
    fn projection_changes_only_labels_on_mutually_unique_attacks() {
        let stop = AtomicBool::new(false);
        let a = vec![
            row(0, 60, 1000, 2000),
            row(0, 61, 3000, 4000),
            row(40, 62, 5000, 6000),
            row(40, 63, 7000, 8000),
        ];
        let b = vec![
            row(40, 60, 1100, 2100),
            row(60, 61, 3010, 7000),
            row(0, 63, 7010, 8010),
            row(40, 63, 7020, 8040),
            row(0, 64, 10000, 11000),
        ];
        let result = project(&midi(&a, 12000).unwrap(), &midi(&b, 12000).unwrap(), &stop).unwrap();
        assert_eq!(
            (
                result.matched,
                result.unmatched,
                result.ambiguous,
                result.offset_rejected,
                result.changed
            ),
            (1, 1, 1, 1, 1)
        );
        let out = read(&result.midi, &stop).unwrap();
        assert_eq!(geometry(&a), geometry(&out.rows));
        assert_eq!(out.rows.iter().find(|r| r.pitch == 60).unwrap().program, 40);
        assert_eq!(out.rows.iter().find(|r| r.pitch == 61).unwrap().program, 0);
    }

    #[test]
    fn collision_restores_only_affected_pitch_and_keeps_other_evidence() {
        let stop = AtomicBool::new(false);
        let a = vec![
            row(0, 60, 1000, 6000),
            row(40, 60, 2000, 4000),
            row(0, 61, 7000, 8000),
        ];
        let b = vec![
            row(40, 60, 1000, 5000),
            row(40, 60, 2000, 6000),
            row(40, 61, 7000, 8000),
        ];
        // The donor's second release is too different. Moving only the
        // first attack would make the baseline intervals descend.
        let result = project(&midi(&a, 10000).unwrap(), &midi(&b, 10000).unwrap(), &stop).unwrap();
        assert_eq!(result.blocked_pitches, [60]);
        assert_eq!(result.changed, 1);
        let out = read(&result.midi, &stop).unwrap();
        assert_eq!(geometry(&a), geometry(&out.rows));
        assert!(out.rows.contains(&a[0]));
        assert!(out.rows.contains(&a[1]));
    }

    #[test]
    fn drums_reciprocal_ambiguity_duration_and_cancel_remain_protected() {
        let stop = AtomicBool::new(false);
        let a = vec![
            row(0, 60, 1000, 2000),
            row(0, 60, 1200, 2200),
            Row {
                drum: true,
                ..row(0, 36, 5000, 6000)
            },
        ];
        let b = vec![
            row(40, 60, 1100, 2100),
            Row {
                drum: true,
                ..row(0, 40, 5200, 6200)
            },
        ];
        let original = midi(&a, 8000).unwrap();
        let donor = midi(&b, 8000).unwrap();
        let result = project(&original, &donor, &stop).unwrap();
        assert_eq!(result.ambiguous, 2);
        assert_eq!(result.changed, 0);
        assert_eq!(result.midi, original);
        assert!(project(&original, &midi(&b, 8001).unwrap(), &stop).is_err());
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert_eq!(
            project(&original, &donor, &stop).unwrap_err(),
            crate::CANCELLED
        );
    }
}
