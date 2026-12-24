//! Explicit research-only gate. Raw proposals are still retained for
//! diagnosis; a refused proposal can never be reported as admitted.
use super::{INVALID, Stitched, Track, check};
use std::sync::atomic::AtomicBool;

type RawIdentity = (bool, u8, u64, u64, u64, u64);
type MidiIdentity = (bool, u8, u64, u64, u8, u8);

const MAX_ROWS: usize = 200_000;

fn local_keys(tracks: &[Track], stop: &AtomicBool) -> Result<Vec<RawIdentity>, String> {
    let mut out = Vec::new();
    for track in tracks {
        for note in &track.notes {
            check(stop)?;
            if out.len() == MAX_ROWS || note.iter().any(|x| !x.is_finite()) {
                return Err(INVALID.into());
            }
            out.push((
                track.drum,
                if track.drum { track.program } else { 0 },
                note[0].to_bits(),
                note[1].to_bits(),
                note[2].to_bits(),
                note[3].to_bits(),
            ));
        }
    }
    out.sort_unstable();
    check(stop)?;
    Ok(out)
}

pub(super) fn local_exact(
    baseline: &[Track],
    candidate: &[Track],
    stop: &AtomicBool,
) -> Result<bool, String> {
    Ok(local_keys(baseline, stop)? == local_keys(candidate, stop)?)
}

fn source_keys(song: &Stitched, stop: &AtomicBool) -> Result<Vec<RawIdentity>, String> {
    check(stop)?;
    if song.notes.len() > MAX_ROWS || !song.duration.is_finite() {
        return Err(INVALID.into());
    }
    let mut out = Vec::with_capacity(song.notes.len());
    for event in &song.notes {
        check(stop)?;
        let n = event.note;
        if !n.start.is_finite() || !n.end.is_finite() {
            return Err(INVALID.into());
        }
        out.push((
            event.drum,
            if event.drum { event.program } else { 0 },
            n.start.to_bits(),
            n.end.to_bits(),
            f64::from(n.pitch).to_bits(),
            f64::from(n.velocity).to_bits(),
        ));
    }
    out.sort_unstable();
    check(stop)?;
    Ok(out)
}

fn midi_keys(
    bytes: Option<&[u8]>,
    stop: &AtomicBool,
) -> Result<(u64, Vec<MidiIdentity>), String> {
    check(stop)?;
    let Some(bytes) = bytes else {
        return Ok((0, Vec::new()));
    };
    if bytes.len() > 512 * 1024 {
        return Err(INVALID.into());
    }
    let song = pianino_midi::parse(bytes).map_err(|_| INVALID)?;
    if song.format != 1 || song.ppq != crate::writer::PPQ || song.notes.len() > MAX_ROWS {
        return Err(INVALID.into());
    }
    let mut out = Vec::with_capacity(song.notes.len());
    for note in song.notes {
        check(stop)?;
        let drum = note.channel == 9;
        if drum && note.port != 0 {
            return Err(INVALID.into());
        }
        out.push((
            drum,
            note.pitch,
            note.start_tick,
            note.end_tick,
            note.velocity,
            note.release_velocity,
        ));
    }
    out.sort_unstable();
    check(stop)?;
    Ok((song.duration_ticks, out))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guard {
    pub internal_exact: bool,
    pub serialized_exact: bool,
}

impl Guard {
    pub fn accepted(self) -> bool {
        self.internal_exact && self.serialized_exact
    }
}

pub fn compare(
    baseline: &Stitched,
    candidate: &Stitched,
    baseline_midi: Option<&[u8]>,
    candidate_midi: Option<&[u8]>,
    stop: &AtomicBool,
) -> Result<Guard, String> {
    let internal_exact = baseline.duration.to_bits() == candidate.duration.to_bits()
        && source_keys(baseline, stop)? == source_keys(candidate, stop)?;
    let serialized_exact = baseline_midi.is_some() == candidate_midi.is_some()
        && midi_keys(baseline_midi, stop)? == midi_keys(candidate_midi, stop)?;
    check(stop)?;
    Ok(Guard {
        internal_exact,
        serialized_exact,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Note, dettato::Event};

    fn event(start: f64, end: f64, program: u8, drum: bool) -> Event {
        Event {
            note: Note {
                start,
                end,
                pitch: 60,
                velocity: 90,
            },
            program,
            drum,
            name: None,
        }
    }

    fn song(notes: Vec<Event>) -> Stitched {
        Stitched {
            notes,
            duration: 4.,
            duplicates: 0,
            continuations: 0,
        }
    }

    fn measure(a: &Stitched, b: &Stitched, stop: &AtomicBool) -> Result<Guard, String> {
        let first = a.midi()?.map(|m| m.transcription);
        let second = b.midi()?.map(|m| m.transcription);
        compare(a, b, first.as_deref(), second.as_deref(), stop)
    }

    #[test]
    fn replay_guard_distinguishes_stitch_and_fifo_from_valid_label_change() {
        let stop = AtomicBool::new(false);
        let a = song(vec![event(0., 3., 41, false), event(1., 2., 42, false)]);
        let b = song(vec![event(0., 3., 43, false), event(1., 2., 42, false)]);
        assert!(measure(&a, &b, &stop).unwrap().accepted());

        // The original writer uses one route per GM program. Nested
        // same-key releases on the same route get paired FIFO by the SMF
        // reader even though the internal note intervals remain identical.
        let nested = song(vec![event(0., 3., 42, false), event(1., 2., 42, false)]);
        assert_eq!(
            measure(&a, &nested, &stop).unwrap(),
            Guard {
                internal_exact: true,
                serialized_exact: false,
            }
        );
        let shortened = song(vec![event(0., 2.9, 41, false), event(1., 2., 42, false)]);
        assert_eq!(
            measure(&a, &shortened, &stop).unwrap(),
            Guard {
                internal_exact: false,
                serialized_exact: false,
            }
        );
        let changed_drum = song(vec![event(0., 3., 41, true), event(1., 2., 42, false)]);
        assert!(!measure(&a, &changed_drum, &stop).unwrap().accepted());
        let mut duplicate = b.clone();
        duplicate.notes.push(duplicate.notes[0].clone());
        assert!(!measure(&a, &duplicate, &stop).unwrap().accepted());
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(measure(&a, &b, &stop).is_err());
    }

    #[test]
    fn replay_guard_local_multiset_is_exact_and_ignores_only_melodic_program() {
        let stop = AtomicBool::new(false);
        let track = |program, notes| Track {
            program,
            drum: false,
            name: None,
            notes,
        };
        let a = [track(41, vec![[0., 1., 60., 90.], [1., 2., 62., 80.]])];
        let b = [
            track(42, vec![[1., 2., 62., 80.]]),
            track(43, vec![[0., 1., 60., 90.]]),
        ];
        assert!(local_exact(&a, &b, &stop).unwrap());
        let c = [track(42, vec![[0., 1., 60., 90.]])];
        assert!(!local_exact(&a, &c, &stop).unwrap());
    }
}
