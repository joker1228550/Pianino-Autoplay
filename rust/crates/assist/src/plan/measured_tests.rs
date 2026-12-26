use super::*;
use crate::fixed::Skill;

fn skill(rate: u8, repeat: u16, travel: u8, chords: &str) -> Skill {
    let keys = if chords.is_empty() { 1 } else { 2 };
    Skill::decode(format!(r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":{rate},"RepeatGapMs":{repeat},"MaxTravel":{travel},"ChordKeys":{keys},"TimingOffsetMs":0,"TimingSpreadMs":1,"Correct":12,"Total":12,"Wrong":0,"VerifiedChords":[{chords}]}}"#).as_bytes()).unwrap()
}

fn notes(values: &[(u64, u8)]) -> Vec<PartNote> {
    values
        .iter()
        .enumerate()
        .map(|(i, &(start_us, pitch))| PartNote {
            id: i as u64,
            pitch,
            start_us,
            end_us: start_us + 100_000,
            input: Skill::fingering(pitch),
            melody: pitch >= 36,
            piano_supported: true,
        })
        .collect()
}

#[test]
fn measured_max_travel_uses_white_key_positions_not_ascii_distance() {
    let profile = skill(8, 100, 1, "");
    // T -> Y is one position despite ASCII 84 -> 89. T -> U is two
    // positions despite ASCII 84 -> 85; it must remain accompaniment.
    for (next, expected) in [(62, Owner::Human), (64, Owner::Piano)] {
        let source = notes(&[(0, 24), (0, 60), (2_000_000, next)]);
        let plan =
            LocalPlan::prepare_measured_skill(&source, &profile, 100, Some(Level::Expert)).unwrap();
        assert_eq!(plan.owners()[1], Owner::Human);
        assert_eq!(plan.owners()[2], expected);
    }
}

#[test]
fn measured_rollover_is_specific_to_the_confirmed_shift_mode() {
    for shifted in [false, true] {
        let profile = skill(
            8,
            100,
            60,
            if shifted {
                "\"1:84,89\""
            } else {
                "\"0:84,89\""
            },
        );
        for pitches in [[60, 62], [61, 63]] {
            let source = notes(&[(0, 24), (0, pitches[0]), (0, pitches[1])]);
            let plan =
                LocalPlan::prepare_measured_skill(&source, &profile, 100, Some(Level::Expert))
                    .unwrap();
            assert_eq!(
                plan.counts().human,
                if shifted == (pitches[0] == 61) { 2 } else { 1 }
            );
            assert_eq!(plan.owners()[0], Owner::Piano);
        }
    }
}

#[test]
fn measured_repeat_and_speed_restrict_every_nested_difficulty_variant() {
    let source = notes(&[
        (0, 24),
        (0, 60),
        (150_000, 60),
        (300_000, 60),
        (450_000, 60),
    ]);
    let slow = skill(8, 240, 60, "");
    let fast = skill(8, 100, 60, "");
    let a = LocalPlan::prepare_measured_skill(&source, &slow, 100, Some(Level::Expert)).unwrap();
    let b = LocalPlan::prepare_measured_skill(&source, &fast, 100, Some(Level::Expert)).unwrap();
    assert!(a.counts().human < b.counts().human);
    for level in Level::ALL {
        let mut prior = None;
        for (note, owner) in a.notes().iter().zip(a.fixed(level)) {
            if *owner == Owner::Human {
                if let Some(at) = prior {
                    assert!(note.start_us - at >= 240_000);
                }
                prior = Some(note.start_us);
            }
        }
        if let Some(upper) = level.next() {
            assert!(
                a.fixed(level)
                    .iter()
                    .zip(a.fixed(upper))
                    .all(|(lo, hi)| *lo != Owner::Human || *hi == Owner::Human)
            );
        }
    }
    assert!(LocalPlan::measured_part_playable(&source[1..], &slow, 50).unwrap());
    assert!(!LocalPlan::measured_part_playable(&source[1..], &slow, 100).unwrap());
}

#[test]
fn measured_plan_refuses_another_physical_mapping() {
    let profile = skill(8, 100, 60, "");
    let mut source = notes(&[(0, 24), (0, 60), (1_000_000, 62)]);
    source[1].input = Some(Fingering {
        key: 60,
        shift: false,
    });
    assert!(matches!(
        LocalPlan::prepare_measured_skill(&source, &profile, 100, None),
        Err(Error::InvalidNote)
    ));
}

#[test]
fn measured_sustained_lower_voice_yields_only_when_it_blocks_the_verified_upper_line() {
    let mut source = notes(&[(0, 24), (0, 60), (500_000, 62), (1_100_000, 62)]);
    source[1].end_us = 2_000_000;
    for (verified, lower_is_human) in [("", false), ("\"0:84,89\"", true)] {
        let profile = skill(8, 100, 1, verified);
        let plan =
            LocalPlan::prepare_measured_skill(&source, &profile, 100, Some(Level::Expert)).unwrap();
        assert_eq!(plan.owners()[1] == Owner::Human, lower_is_human);
        assert_eq!(plan.owners()[2..], [Owner::Human, Owner::Human]);
        for level in Level::ALL {
            let capacity = level
                .limits(8.0, if lower_is_human { 2 } else { 1 }, 100.0)
                .unwrap();
            if capacity.held_keys == 1 {
                assert_eq!(plan.fixed(level)[1], Owner::Piano);
            }
        }
    }
}
