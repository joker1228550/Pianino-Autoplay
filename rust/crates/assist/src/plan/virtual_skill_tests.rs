use super::*;
use crate::fixed::Skill;

fn skill(rate: f64, repeat: f64, travel: u8, chords: &[&str]) -> Skill {
    let largest = chords
        .iter()
        .map(|s| s.split(',').count())
        .max()
        .unwrap_or(1);
    let chords = chords
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(",");
    Skill::decode(
        format!(
            r#"{{
        "Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
        "TestedUtc":"2026-12-27T00:00:00.0000000Z","NotesPerSecond":{rate},
        "RepeatGapMs":{repeat},"MaxTravel":{travel},"ChordKeys":{largest},
        "TimingOffsetMs":0,"TimingSpreadMs":10,"Correct":72,"Total":72,"Wrong":0,
        "VerifiedChords":[{chords}]
    }}"#
        )
        .as_bytes(),
    )
    .unwrap()
}

fn note(id: u64, pitch: u8, at: u64) -> PartNote {
    PartNote {
        id,
        pitch,
        start_us: at,
        end_us: at + 80_000,
        input: Some(Fingering {
            key: pitch,
            shift: false,
        }),
        melody: true,
        piano_supported: true,
    }
}

#[test]
fn measured_chord_permission_never_crosses_shift_mode_or_unions_records() {
    let plain = skill(12., 70., 60, &["0:49,50"]);
    let shifted = skill(12., 70., 60, &["1:49,50"]);
    for (profile, allowed, forbidden) in
        [(&plain, [36, 38], [37, 39]), (&shifted, [37, 39], [36, 38])]
    {
        let permitted = [note(0, allowed[0], 0), note(1, allowed[1], 0)];
        let rejected = [note(0, forbidden[0], 0), note(1, forbidden[1], 0)];
        assert!(LocalPlan::verify_virtual_skill_part(&permitted, profile, 100).is_ok());
        assert!(LocalPlan::verify_virtual_skill_part(&rejected, profile, 100).is_err());
        // Physical base-key overlap and Shift conflicts are never separate
        // keys merely because the MIDI pitches differ.
        assert!(
            LocalPlan::verify_virtual_skill_part(&[note(0, 36, 0), note(1, 37, 0)], profile, 100)
                .is_err()
        );
    }
    let separate = skill(12., 70., 60, &["0:49,50", "0:50,51"]);
    assert!(
        LocalPlan::verify_virtual_skill_part(&[note(0, 36, 0), note(1, 40, 0)], &separate, 100)
            .is_err()
    );
    assert!(LocalPlan::verify_virtual_skill_part(&[note(0, 35, 0)], &plain, 100).is_err());
    assert!(LocalPlan::verify_virtual_skill_part(&[note(0, 97, 0)], &plain, 100).is_err());
}

#[test]
fn measured_rate_repeat_and_travel_restrict_the_real_plan_at_each_tempo() {
    let measured = skill(3., 200., 1, &[]);
    let repeat = [note(0, 60, 0), note(1, 60, 120_000)];
    assert!(LocalPlan::verify_virtual_skill_part(&repeat, &measured, 100).is_err());
    assert!(LocalPlan::verify_virtual_skill_part(&repeat, &measured, 50).is_ok());
    let distant = [note(0, 36, 0), note(1, 60, 1_000_000)];
    assert!(LocalPlan::verify_virtual_skill_part(&distant, &measured, 100).is_err());
    // A genuine rest allows repositioning without granting an unmeasured
    // fast transition. It is also the boundary used by adaptive suffixes.
    let rested = [note(0, 36, 0), note(1, 60, 2_000_000)];
    assert!(LocalPlan::verify_virtual_skill_part(&rested, &measured, 100).is_ok());
    let dense: Vec<_> = (0..4).map(|i| note(i, 60, i * 250_000)).collect();
    assert!(LocalPlan::verify_virtual_skill_part(&dense, &measured, 100).is_err());
    assert!(LocalPlan::verify_virtual_skill_part(&dense, &measured, 50).is_ok());

    let input: Vec<_> = (0..64)
        .map(|i| {
            note(
                i,
                60 + (i % 3) as u8 * 2,
                i / 16 * 10_000_000 + i % 16 * 140_000,
            )
        })
        .collect();
    let original = input.clone();
    for tempo in [50, 70, 85, 100] {
        let plan = LocalPlan::prepare_with_virtual_skill(
            &input,
            &skill(8., 100., 60, &[]),
            tempo,
            Some(Level::Medium),
        )
        .unwrap();
        for pair in Level::ALL.windows(2) {
            for (lower, higher) in plan.fixed(pair[0]).iter().zip(plan.fixed(pair[1])) {
                assert!(lower != &Owner::Human || higher == &Owner::Human);
            }
        }
        assert_eq!(
            plan.notes()[0].input,
            Some(Fingering {
                key: 14,
                shift: false
            })
        );
        assert_eq!(plan.notes().len(), original.len());
    }
    assert_eq!(input, original);
}

#[test]
fn measured_fragment_duration_does_not_relax_full_song_or_source_limits() {
    let measured = skill(12., 70., 60, &[]);
    let late = [note(1, 60, 3 * 3600 * 1_000_000)];
    assert!(LocalPlan::verify_virtual_skill_part(&late, &measured, 50).is_ok());
    assert!(
        LocalPlan::prepare_with_virtual_skill(&late, &measured, 50, Some(Level::Expert)).is_err()
    );
    let long_selection = [note(0, 60, 0), late[0]];
    assert!(LocalPlan::verify_virtual_skill_part(&long_selection, &measured, 50).is_err());

    let mut outside = late;
    outside[0].start_us = MAX_US;
    outside[0].end_us = MAX_US + 1;
    assert!(LocalPlan::verify_virtual_skill_part(&outside, &measured, 100).is_err());
    outside[0].start_us = u64::MAX - 1;
    outside[0].end_us = u64::MAX;
    assert!(LocalPlan::verify_virtual_skill_part(&outside, &measured, 100).is_err());
    let backward = [late[0], note(1, 60, 0)];
    assert!(LocalPlan::verify_virtual_skill_part(&backward, &measured, 100).is_err());
}

#[test]
fn measured_late_fragment_preserves_absolute_fractional_repeat_rounding() {
    let measured = skill(12., 200.125, 60, &[]);
    let base = 3 * 3600 * 1_000_000;
    let mut accepted = 0;
    let mut refused = 0;
    for origin in base..base + 35 {
        for delta in [140_086, 140_087, 140_088, 140_089] {
            let selected = [note(0, 60, origin), note(1, 60, origin + delta)];
            let original = selected;
            let scaled = |value: u64| (value * 100 + 35) / 70;
            let expected = scaled(origin + delta) - scaled(origin) >= 200_125;
            let actual = LocalPlan::verify_virtual_skill_part(&selected, &measured, 70).is_ok();
            assert_eq!(actual, expected, "origin={origin}; delta={delta}");
            assert_eq!(selected, original);
            accepted += usize::from(actual);
            refused += usize::from(!actual);
        }
    }
    assert!(accepted > 0 && refused > 0);
}

#[test]
fn personalized_adaptation_waits_for_two_phrases_and_preserves_every_visible_owner() {
    let source: Vec<_> = (0..8 * 16)
        .map(|i| {
            note(
                i,
                60 + (i % 3) as u8 * 2,
                i / 16 * 10_000_000 + i % 16 * 100_000,
            )
        })
        .collect();
    let measured = skill(12., 70., 60, &[]);
    let mut plan =
        LocalPlan::prepare_with_virtual_skill(&source, &measured, 100, Some(Level::Medium))
            .unwrap();
    assert_eq!(plan.parts().len(), 8);
    let original = plan.notes().to_vec();
    let initial = plan.owners().to_vec();
    let mut lowered = false;
    let mut raised = false;
    for i in 0..plan.parts.len() {
        let range = plan.parts[i].clone();
        let human = plan.owners[range.clone()]
            .iter()
            .filter(|&&o| o == Owner::Human)
            .count() as u32;
        assert!(human >= 4);
        let result = if i < 2 {
            Results::new(0, 0, 0, human, 0)
        } else {
            Results::new(human, 0, 0, 0, 0)
        };
        let now = plan.index.end[i] + 381_000;
        let before = plan.owners.clone();
        let prior = plan.control.current();
        plan.review(i, result, false, now).unwrap();
        let shown = if i == 1 { 20_000_000 } else { now };
        let changed = plan.adapt(now, shown);
        let committed = plan
            .notes
            .partition_point(|n| n.start_us <= plan.visible_us);
        assert_eq!(&before[..committed], &plan.owners[..committed]);
        assert!(plan.levels.iter().all(|&level| level <= Level::Medium));
        assert_eq!(plan.notes, original);
        if i == 0 {
            assert_eq!(changed, Transition::SamePlan);
            assert_eq!(plan.owners, initial);
        }
        if changed == Transition::Safe {
            lowered |= plan.control.current() < prior;
            raised |= plan.control.current() > prior;
        }
        assert_eq!(plan.counts(), count(&plan.notes, &plan.owners));
    }
    assert!(lowered && raised);
    assert_eq!(plan.control.current(), Level::Medium);
}

#[test]
fn interrupted_measured_phrase_cannot_form_a_weak_streak() {
    let source: Vec<_> = (0..4 * 16)
        .map(|i| {
            note(
                i,
                60 + (i % 3) as u8 * 2,
                i / 16 * 10_000_000 + i % 16 * 100_000,
            )
        })
        .collect();
    let mut plan = LocalPlan::prepare_with_virtual_skill(
        &source,
        &skill(12., 70., 60, &[]),
        100,
        Some(Level::Medium),
    )
    .unwrap();
    let original = plan.owners.clone();
    for i in 0..3 {
        let n = plan.owners[plan.parts[i].clone()]
            .iter()
            .filter(|&&o| o == Owner::Human)
            .count() as u32;
        let now = plan.index.end[i] + 381_000;
        let interrupted = i == 1;
        plan.review(i, Results::new(0, 0, 0, n, 0), interrupted, now)
            .unwrap();
        assert_ne!(plan.adapt(now, now), Transition::Safe);
        assert_eq!(plan.owners, original);
    }
}
