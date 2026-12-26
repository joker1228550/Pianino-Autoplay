use super::*;
use crate::{Level, LocalPlan, Owner, PartNote, fixed::Skill};

fn skill(rate: f64, gap: f64, travel: u8, chords: &[&str]) -> Skill {
    let held = chords
        .iter()
        .map(|c| c.split_once(':').unwrap().1.split(',').count())
        .max()
        .unwrap_or(1);
    let chords = chords
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(",");
    Skill::decode(
        format!(
            r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
            "TestedUtc":"2026-12-16T01:00:00.0000000Z","NotesPerSecond":{rate},
            "RepeatGapMs":{gap},"MaxTravel":{travel},"ChordKeys":{held},
            "TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":37,
            "Total":45,"Wrong":2,"VerifiedChords":[{chords}]}}"#,
        )
        .as_bytes(),
    )
    .unwrap()
}

fn notes(events: &[(u64, u8)]) -> Vec<PartNote> {
    events
        .iter()
        .enumerate()
        .map(|(id, &(start_us, pitch))| PartNote {
            id: id as u64,
            pitch,
            start_us,
            end_us: start_us + 10_000,
            // Deliberately wrong input: a measured plan must derive the
            // physical mapping instead of trusting a caller's pitch index.
            input: Some(Fingering {
                key: 127,
                shift: false,
            }),
            melody: pitch >= 60,
            piano_supported: true,
        })
        .collect()
}

fn plan(events: &[(u64, u8)], skill: &Skill, speed: u16) -> LocalPlan {
    LocalPlan::prepare_measured(
        &notes(events),
        &skill.local_profile(&expected_layout()).unwrap(),
        speed,
        Some(Level::Expert),
    )
    .unwrap()
}

#[test]
fn exact_layout_and_measured_origin_are_required_without_default_fallback() {
    let skill = skill(8., 120., 12, &["0:84,89"]);
    let expected = expected_layout();
    assert!(skill.compatible_layout(&expected));
    assert!(!Skill::default().compatible_layout(&expected));
    for (pitch, replacement) in [
        (60, None),
        (60, Some((84, 0, 0))),
        (61, Some((84, 0, 14))),
        (35, Some((84, 0, 14))),
    ] {
        let mut changed = expected;
        changed[pitch] = replacement;
        assert!(!skill.compatible_layout(&changed));
        assert!(matches!(
            skill.local_profile(&changed),
            Err(Error::InvalidProfile)
        ));
    }
    let profile = skill.local_profile(&expected).unwrap();
    assert_eq!(profile.profile().notes_per_second, 8.);
    assert_eq!(profile.profile().repeat_ms, 120.);
    assert_eq!(profile.profile().held_keys, 2);
    assert_eq!(
        profile.fingering(60),
        Some(Fingering {
            key: 14,
            shift: false
        })
    );
    assert_eq!(
        profile.fingering(61),
        Some(Fingering {
            key: 14,
            shift: true
        })
    );
    assert_eq!(profile.fingering(127), None);
}

#[test]
fn shifted_chord_permissions_never_grant_unshifted_combinations_or_the_reverse() {
    for mode in [0, 1] {
        let chord = format!("{mode}:84,89");
        let measured = skill(12., 90., 60, &[&chord]);
        for shift in [0, 1] {
            let notes = [(0, 24), (0, 60 + shift), (0, 62 + shift)];
            let prepared = plan(&notes, &measured, 100);
            assert_eq!(prepared.counts().human, if shift == mode { 2 } else { 1 });
            assert_eq!(prepared.owners()[0], Owner::Piano);
            assert!(prepared.counts().playable());
        }
    }
}

#[test]
fn separate_verified_chords_do_not_grant_their_union_or_a_mixed_shift_overlap() {
    let measured = skill(12., 90., 60, &["0:56,84,89", "0:57,84"]);
    // 9 and Y were never measured together, although each occurred in a
    // different approved chord. The three-key maximum is not permission.
    let unmeasured = plan(&[(0, 24), (0, 50), (0, 62)], &measured, 100);
    assert_eq!(unmeasured.counts().human, 1);
    let mut source = notes(&[(0, 24), (0, 60), (50_000, 63)]);
    source[1].end_us = 100_000;
    let mixed = LocalPlan::prepare_measured(
        &source,
        &measured.local_profile(&expected_layout()).unwrap(),
        100,
        Some(Level::Expert),
    )
    .unwrap();
    assert_eq!(mixed.owners(), [Owner::Piano, Owner::Human, Owner::Piano]);
}

#[test]
fn travel_uses_physical_positions_and_refuses_unmeasured_jumps() {
    let measured = skill(12., 90., 1, &[]);
    let prepared = plan(
        &[
            (0, 24),
            (0, 60),
            (2_000_000, 64),
            (4_000_000, 62),
            (6_000_000, 64),
        ],
        &measured,
        100,
    );
    assert_eq!(
        prepared.owners(),
        [
            Owner::Piano,
            Owner::Human,
            Owner::Piano,
            Owner::Human,
            Owner::Human
        ]
    );
    // Y -> U is one physical position despite its four-codepoint ASCII gap.
    assert_eq!(prepared.notes()[3].input.unwrap().key, 15);
    assert_eq!(prepared.notes()[4].input.unwrap().key, 16);
}

#[test]
fn repeat_and_density_follow_the_measured_limits_on_the_actual_speed_clock() {
    let repeat = plan(
        &[(0, 24), (0, 60), (199_999, 60), (200_000, 60)],
        &skill(12., 200., 60, &[]),
        100,
    );
    assert_eq!(
        repeat.owners(),
        [Owner::Piano, Owner::Human, Owner::Piano, Owner::Human]
    );
    let input = [
        (0, 24),
        (0, 60),
        (200_000, 62),
        (400_000, 64),
        (600_000, 60),
        (800_000, 62),
        (1_000_000, 64),
    ];
    let measured = skill(3., 200., 60, &[]);
    assert_eq!(plan(&input, &measured, 100).counts().human, 3);
    assert_eq!(plan(&input, &measured, 50).counts().human, 6);
}

#[test]
fn unavailable_shift_key_in_a_measured_chord_is_rejected_as_incompatible() {
    // Shift+3 has no note in piano61-v1. It cannot be relabelled as the
    // unshifted 3 or silently dropped from the recorded rollover mask.
    let measured = skill(8., 120., 12, &["1:51,84"]);
    assert!(!measured.compatible_layout(&expected_layout()));
}

#[test]
fn exact_fragment_validation_never_reallocates_a_solo_or_untested_chord() {
    for (mode, pitches) in [(0, [60, 62]), (1, [61, 63])] {
        let chord = format!("{mode}:84,89");
        let measured = skill(8., 140., 60, &[&chord])
            .local_profile(&expected_layout())
            .unwrap();
        let source = notes(&[(0, pitches[0]), (0, pitches[1])]);
        assert_eq!(measured.validate_part(&source), Ok(()));
        // The source's deliberately wrong key cannot grant an untested shape.
        let mut changed = source.clone();
        changed[1].pitch = if mode == 0 { 64 } else { 66 };
        assert!(measured.validate_part(&changed).is_err());
        changed[1].pitch = 35;
        assert!(measured.validate_part(&changed).is_err());
        assert_eq!(source[1].pitch, pitches[1]);
    }
}

#[test]
fn exact_fragment_validation_retains_inclusive_density_and_repeat_boundaries() {
    let measured = skill(1., 140., 60, &[])
        .local_profile(&expected_layout())
        .unwrap();
    assert_eq!(
        measured.validate_part(&notes(&[(0, 60), (1_012_000, 60)])),
        Ok(())
    );
    assert!(
        measured
            .validate_part(&notes(&[(0, 60), (1_011_999, 60)]))
            .is_err()
    );
    let measured = skill(8., 140., 60, &[])
        .local_profile(&expected_layout())
        .unwrap();
    assert_eq!(
        measured.validate_part(&notes(&[(0, 60), (140_000, 60)])),
        Ok(())
    );
    assert!(
        measured
            .validate_part(&notes(&[(0, 60), (139_999, 60)]))
            .is_err()
    );
}

#[test]
fn exact_assignment_keeps_source_anchors_and_all_measured_limits() {
    let measured = skill(8., 140., 1, &[])
        .local_profile(&expected_layout())
        .unwrap();
    let mut source = notes(&[(0, 24), (11_000, 60), (13_000, 62)]);
    for note in &mut source {
        note.end_us = note.start_us + 1000;
    }
    let original = source.clone();
    let mask = [false, true, true];
    let plan = LocalPlan::prepare_measured(&source, &measured, 100, Some(Level::Expert)).unwrap();
    assert_eq!(plan.owners(), [Owner::Piano, Owner::Human, Owner::Human]);
    assert_eq!(measured.validate_assignment(&source, &mask, 100), Ok(()));
    // As a new independent human-only input, the two notes share one 12ms
    // group. That constructor must keep its own stricter held-key check.
    assert!(measured.validate_part(&source[1..]).is_err());
    // Re-clustering at a different speed may not grant an untested chord.
    assert!(measured.validate_assignment(&source, &mask, 85).is_err());
    assert!(
        measured
            .validate_assignment(&source, &[true; 2], 100)
            .is_err()
    );
    assert!(
        measured
            .validate_assignment(&source, &[false; 3], 100)
            .is_err()
    );
    assert_eq!(source, original);

    let mut same_group = source.clone();
    for (note, start_us) in same_group.iter_mut().zip([0, 4000, 8000]) {
        note.start_us = start_us;
        note.end_us = start_us + 1000;
    }
    assert!(
        measured
            .validate_assignment(&same_group, &mask, 100)
            .is_err()
    );

    let tested_chord = skill(8., 140., 1, &["0:84,85"])
        .local_profile(&expected_layout())
        .unwrap();
    source[2].pitch = 64;
    assert_eq!(tested_chord.validate_part(&source[1..]), Ok(()));
    // In the original source these are separate groups, so a measured
    // simultaneous chord cannot waive the one-position travel restriction.
    assert!(
        tested_chord
            .validate_assignment(&source, &mask, 100)
            .is_err()
    );
}

fn adaptive_travel(pattern: &[(u64, u8)], expected: [Level; 6]) {
    let events: Vec<_> = (0..6)
        .flat_map(|phrase| {
            pattern
                .iter()
                .map(move |&(ms, pitch)| (phrase * 10_000_000 + ms * 1000, pitch))
        })
        .collect();
    let measured = skill(8., 140., 1, &[])
        .local_profile(&expected_layout())
        .unwrap();
    let mut plan =
        LocalPlan::prepare_measured(&notes(&events), &measured, 100, Some(Level::Easy)).unwrap();
    assert_eq!(plan.parts().len(), 6);
    let mut changed = false;
    for index in 0..6 {
        let range = plan.parts()[index].clone();
        let human = plan.owners()[range.clone()]
            .iter()
            .filter(|&&owner| owner == Owner::Human)
            .count() as u32;
        let result = if index < 2 {
            crate::Results::new(0, 0, 0, human, 0)
        } else {
            crate::Results::new(human, 0, 0, 0, 0)
        };
        let now = plan.notes()[range.end - 1].end_us + 381_000;
        plan.review(index, result, false, now).unwrap();
        let before = plan.owners().to_vec();
        let transition = plan.adapt(now, now);
        changed |= transition == crate::Transition::Safe;
        let visible = plan
            .notes()
            .partition_point(|note| note.start_us <= now + 4_250_000);
        assert_eq!(&plan.owners()[..visible], &before[..visible]);
        if transition == crate::Transition::Unsafe {
            assert_eq!(plan.owners(), before);
        }
        let selected: Vec<_> = plan
            .owners()
            .iter()
            .map(|&owner| owner == Owner::Human)
            .collect();
        assert_eq!(
            measured.validate_assignment(plan.notes(), &selected, 100),
            Ok(()),
            "invalid measured transition after phrase {index}"
        );
    }
    assert!(changed);
    assert_eq!(plan.levels(), expected);
}

#[test]
fn adaptive_recovery_rechecks_measured_travel_at_the_phrase_boundary() {
    let pattern: Vec<_> = [
        65, 64, 62, 60, 60, 62, 64, 62, 60, 62, 64, 62, 60, 60, 62, 64,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, pitch)| (index as u64 * 300, pitch))
    .collect();
    adaptive_travel(
        &pattern,
        [
            Level::Easy,
            Level::Easy,
            Level::Beginner,
            Level::Beginner,
            Level::Easy,
            Level::Easy,
        ],
    );
}

#[test]
fn adaptive_recovery_refuses_unmeasured_phrase_boundary_jump() {
    adaptive_travel(
        &[
            (0, 65),
            (300, 64),
            (600, 62),
            (900, 60),
            (1800, 62),
            (2100, 60),
            (2400, 62),
            (2700, 64),
        ],
        [
            Level::Easy,
            Level::Easy,
            Level::Beginner,
            Level::Beginner,
            Level::Beginner,
            Level::Beginner,
        ],
    );
}
