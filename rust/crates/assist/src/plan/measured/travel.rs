//! Safe rests reset time, held-key and density budgets, but an explicitly
//! measured travel distance still constrains the next attack group. Retain
//! small immutable transfer tables so adaptive admission does not scan notes.
use super::super::{GROUP, Level, Owner, PartNote};
use std::ops::Range;

const NO_KEY: u8 = 36;
type Transfer = [Option<u8>; NO_KEY as usize + 1];

fn identity() -> Transfer {
    std::array::from_fn(|key| Some(key as u8))
}

fn phrase(notes: &[PartNote], owners: &[Owner], limit: u8) -> Transfer {
    let mut transfer = identity();
    let mut selected = Vec::with_capacity(5);
    let mut from = 0;
    while from < notes.len() {
        let anchor = notes[from].start_us;
        let mut to = from + 1;
        while to < notes.len() && notes[to].start_us - anchor <= GROUP {
            to += 1;
        }
        selected.clear();
        for (note, &owner) in notes[from..to].iter().zip(&owners[from..to]) {
            if owner == Owner::Human {
                selected.push((note, note.input.expect("prepared measured human note")));
            }
        }
        if let Some(last_at) = selected.iter().map(|(note, _)| note.start_us).max() {
            for state in &mut transfer {
                let Some(previous) = *state else { continue };
                let order = |(note, input): &&(&PartNote, super::Fingering)| {
                    let jump = if previous == NO_KEY {
                        0
                    } else {
                        previous.abs_diff(input.key)
                    };
                    (!note.melody, jump, note.id)
                };
                let first = selected.iter().min_by_key(order).unwrap();
                if previous != NO_KEY && previous.abs_diff(first.1.key) > limit {
                    *state = None;
                    continue;
                }
                // Match variant's latest accepted onset, including its
                // deterministic chord tie order at the same onset.
                *state = selected
                    .iter()
                    .filter(|(note, _)| note.start_us == last_at)
                    .min_by_key(order)
                    .map(|(_, input)| input.key);
            }
        }
        from = to;
    }
    transfer
}

pub(in crate::plan) struct TravelIndex {
    parts: [Vec<Transfer>; 5],
    suffix: [Vec<Transfer>; 5],
}

impl TravelIndex {
    pub(in crate::plan) fn new(
        notes: &[PartNote],
        parts: &[Range<usize>],
        fixed: &[Vec<Owner>; 5],
        limit: u8,
    ) -> Self {
        let parts: [Vec<Transfer>; 5] = std::array::from_fn(|level| {
            parts
                .iter()
                .map(|part| phrase(&notes[part.clone()], &fixed[level][part.clone()], limit))
                .collect()
        });
        let suffix = std::array::from_fn(|level| {
            let mut rows = vec![identity(); parts[level].len() + 1];
            for from in (0..parts[level].len()).rev() {
                for key in 0..=usize::from(NO_KEY) {
                    rows[from][key] =
                        parts[level][from][key].and_then(|next| rows[from + 1][usize::from(next)]);
                }
            }
            rows
        });
        Self { parts, suffix }
    }

    pub(in crate::plan) fn accepts(&self, levels: &[Level], from: usize, next: Level) -> bool {
        let before = levels[..from]
            .iter()
            .enumerate()
            .try_fold(NO_KEY, |key, (index, &level)| {
                self.parts[level as usize][index][usize::from(key)]
            });
        before
            .and_then(|key| self.suffix[next as usize][from][usize::from(key)])
            .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::measured::{MeasuredProfile, expected_layout};

    #[test]
    fn phrase_transfers_match_full_validation_for_each_entry_and_chord_tie() {
        let records = expected_layout();
        let measured = MeasuredProfile::new(
            12.,
            140.,
            1,
            3,
            &[(0, (1u128 << 84) | (1u128 << 85) | (1u128 << 89))],
            &records,
        )
        .unwrap();
        let note = |id, pitch, start_us, melody| PartNote {
            id,
            pitch,
            start_us,
            end_us: start_us + 10_000,
            input: measured.fingering(pitch),
            melody,
            piano_supported: true,
        };
        for staggered in [false, true] {
            for priority in [false, true] {
                for exit in [36, 59, 60, 62, 64, 65, 67, 96] {
                    let source = vec![
                        note(1, 60, 2_000_000, priority),
                        note(2, 62, 2_000_000, false),
                        note(3, 64, 2_000_000 + 4000 * u64::from(staggered), false),
                        note(4, exit, 3_500_000, false),
                    ];
                    let fixed = std::array::from_fn(|_| vec![Owner::Human; source.len()]);
                    let index = TravelIndex::new(&source, &[0..3, 3..4], &fixed, 1);
                    for previous in 0..=NO_KEY {
                        let mut input = Vec::new();
                        if previous != NO_KEY {
                            let pitch = records
                                .iter()
                                .position(|key| {
                                    key.is_some_and(|(_, shift, position)| {
                                        shift == 0 && position == i32::from(previous)
                                    })
                                })
                                .unwrap() as u8;
                            input.push(note(0, pitch, 0, false));
                        }
                        input.extend_from_slice(&source);
                        assert_eq!(
                            index.suffix[Level::Expert as usize][0][usize::from(previous)]
                                .is_some(),
                            measured.validate_part(&input).is_ok(),
                            "entry={previous}, exit={exit}, staggered={staggered}, priority={priority}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn backing_group_anchor_stays_in_transfers_for_every_entry() {
        let records = expected_layout();
        let measured = MeasuredProfile::new(8., 140., 1, 1, &[], &records).unwrap();
        let note = |id, pitch, start_us| PartNote {
            id,
            pitch,
            start_us,
            end_us: start_us + 1000,
            input: measured.fingering(pitch),
            melody: pitch >= 60,
            piano_supported: true,
        };
        let source = [
            note(1, 24, 2_000_000),
            note(2, 60, 2_011_000),
            note(3, 62, 2_013_000),
        ];
        let transfer = phrase(&source, &[Owner::Piano, Owner::Human, Owner::Human], 1);
        for previous in 0..=NO_KEY {
            let mut input = Vec::new();
            let mut assigned = Vec::new();
            if previous != NO_KEY {
                let pitch = records
                    .iter()
                    .position(|key| {
                        key.is_some_and(|(_, shift, position)| {
                            shift == 0 && position == i32::from(previous)
                        })
                    })
                    .unwrap() as u8;
                input.push(note(0, pitch, 0));
                assigned.push(true);
            }
            input.extend_from_slice(&source);
            assigned.extend([false, true, true]);
            assert_eq!(
                transfer[usize::from(previous)].is_some(),
                measured.validate_assignment(&input, &assigned, 100).is_ok(),
                "entry={previous}"
            );
        }
    }
}
