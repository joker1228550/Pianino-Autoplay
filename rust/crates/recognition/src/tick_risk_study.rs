//! Research-host-only MIDI half-tick proximity for original Dettato notes.
//! Never changes note times, model weights, SMF events or acceptance scores.
//! Only bounded counts (not original note positions) leave this process.
use pianino_recognition::dettato::Stitched;
use pianino_recognition::writer::TICKS_PER_SECOND;

const BINS: usize = 7;
// Fixed *diagnostic* distances in MIDI ticks. They are not quality tolerances.
const EDGES: [f64; 6] = [0., 1e-12, 1e-10, 1e-8, 1e-6, 1e-4];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    name: &'static str,
    notes: u64,
    onset_half_tick_distance: [u64; BINS],
    offset_half_tick_distance: [u64; BINS],
    onset_one_ulp_tick_flip: u64,
    offset_one_ulp_tick_flip: u64,
}

impl Group {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            notes: 0,
            onset_half_tick_distance: [0; BINS],
            offset_half_tick_distance: [0; BINS],
            onset_one_ulp_tick_flip: 0,
            offset_one_ulp_tick_flip: 0,
        }
    }

    fn note(&mut self, on: f64, off: f64) {
        self.notes += 1;
        let (on_bucket, on_flips) = bucket(on);
        let (off_bucket, off_flips) = bucket(off);
        self.onset_half_tick_distance[on_bucket] += 1;
        self.offset_half_tick_distance[off_bucket] += 1;
        self.onset_one_ulp_tick_flip += u64::from(on_flips);
        self.offset_one_ulp_tick_flip += u64::from(off_flips);
    }

    fn valid(&self) -> bool {
        self.onset_half_tick_distance.iter().sum::<u64>() == self.notes
            && self.offset_half_tick_distance.iter().sum::<u64>() == self.notes
            && self.onset_one_ulp_tick_flip <= self.notes
            && self.offset_one_ulp_tick_flip <= self.notes
    }

    fn json(&self) -> String {
        format!(
            r#"{{"scope":"{}","notes":{},"onset_half_tick_bins":{:?},"offset_half_tick_bins":{:?},"onset_one_ulp_tick_flip":{},"offset_one_ulp_tick_flip":{}}}"#,
            self.name,
            self.notes,
            self.onset_half_tick_distance,
            self.offset_half_tick_distance,
            self.onset_one_ulp_tick_flip,
            self.offset_one_ulp_tick_flip
        )
    }
}

fn ticks(seconds: f64) -> u64 {
    (seconds * f64::from(TICKS_PER_SECOND)).round_ties_even() as u64
}

/// The *existing* MIDI writer's round-ties-even rule; this code never
/// changes the rounded value or substitutes an alternative writer.
fn bucket(seconds: f64) -> (usize, bool) {
    let scaled = seconds * f64::from(TICKS_PER_SECOND);
    let distance = (scaled - (scaled.floor() + 0.5)).abs();
    let index = EDGES
        .iter()
        .position(|&edge| distance <= edge)
        .unwrap_or(BINS - 1);
    let original = ticks(seconds);
    let previous = if seconds > 0. {
        ticks(f64::from_bits(seconds.to_bits() - 1)) != original
    } else {
        false
    };
    let next = ticks(f64::from_bits(seconds.to_bits() + 1)) != original;
    (index, previous || next)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Survey {
    groups: [Group; 4],
}

impl Survey {
    pub fn collect(song: &Stitched) -> Result<Self, String> {
        if song.notes.is_empty() || song.notes.len() > 200_000 {
            return Err("Original MIDI timing survey requires bounded notes".into());
        }
        if !(0.0..=32.).contains(&song.duration) {
            return Err("Invalid original song clock".into());
        }
        let mut groups = [
            Group::new("all"),
            Group::new("gm42"),
            Group::new("other_melodic"),
            Group::new("drums"),
        ];
        for event in &song.notes {
            let on = event.note.start;
            let off = event.note.end;
            if !on.is_finite()
                || !off.is_finite()
                || !(0.0..off).contains(&on)
                || off > song.duration
                || !(1..=127).contains(&event.note.velocity)
            {
                return Err("Invalid original Dettato note or source clock".into());
            }
            groups[0].note(on, off);
            let partition = if event.drum {
                3
            } else if event.program == 42 {
                1
            } else {
                2
            };
            groups[partition].note(on, off);
        }
        if !groups.iter().all(Group::valid)
            || groups[0].notes != groups[1..].iter().map(|g| g.notes).sum::<u64>()
        {
            return Err("Incomplete original MIDI timing histogram".into());
        }
        Ok(Self { groups })
    }

    pub fn json(&self) -> String {
        format!(
            r#"{{"schema":"pianino-dettato-original-tick-risk-v1","tick_rate":{},"diagnostic_edges_ticks":{:?},"groups":[{}],"original_notes_unchanged":true,"raw_note_times_retained":false,"midi_rewritten":false,"thresholds_modified":false,"production_activation":false,"promotion_allowed":false}}"#,
            TICKS_PER_SECOND,
            EDGES,
            self.groups
                .iter()
                .map(Group::json)
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_recognition::{Note, dettato::Event};
    use std::sync::Arc;

    fn event(start: f64, end: f64, program: u8, drum: bool) -> Event {
        Event {
            note: Note {
                start,
                end,
                pitch: 60,
                velocity: 80,
            },
            program,
            drum,
            name: None::<Arc<str>>,
        }
    }

    #[test]
    fn original_one_ulp_writer_boundary_is_counted_without_modifying_notes() {
        let rate = f64::from(TICKS_PER_SECOND);
        let half = 300.5 / rate;
        let above = f64::from_bits(half.to_bits() + 1);
        assert_ne!(ticks(half), ticks(above));
        let original = Stitched {
            notes: vec![
                event(100. / rate, half, 42, false),
                event(above, 500. / rate, 0, false),
                event(0.1, 0.2, 0, true),
            ],
            duration: 1.,
            duplicates: 0,
            continuations: 0,
        };
        let snapshot = original.notes.clone();
        let survey = Survey::collect(&original).unwrap();
        assert_eq!(survey.groups[0].notes, 3);
        assert_eq!(survey.groups[1].notes, 1);
        assert_eq!(survey.groups[2].notes, 1);
        assert_eq!(survey.groups[3].notes, 1);
        assert_eq!(survey.groups[0].offset_one_ulp_tick_flip, 1);
        assert_eq!(survey.groups[0].onset_one_ulp_tick_flip, 1);
        assert_eq!(original.notes, snapshot);
        assert!(survey.json().contains(r#""midi_rewritten":false"#));
    }

    #[test]
    fn far_from_half_ticks_stays_exact_and_bad_sources_are_rejected() {
        let normal = Stitched {
            notes: vec![event(0.1, 0.4, 42, false)],
            duration: 1.,
            duplicates: 0,
            continuations: 0,
        };
        let report = Survey::collect(&normal).unwrap();
        assert_eq!(report.groups[0].onset_one_ulp_tick_flip, 0);
        assert_eq!(report.groups[0].offset_one_ulp_tick_flip, 0);
        let mut wrong = normal.clone();
        wrong.notes[0].note.start = f64::NAN;
        assert!(Survey::collect(&wrong).is_err());
        wrong = normal;
        wrong.notes[0].note.end = 2.;
        assert!(Survey::collect(&wrong).is_err());
    }
}
