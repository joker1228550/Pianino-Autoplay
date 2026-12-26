use super::*;
use crate::fixed::Skill;

fn skill(rate: u8, chord: bool, travel: u8) -> Skill {
    Skill::decode(format!(r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T12:00:00.0000000Z","NotesPerSecond":{rate},"RepeatGapMs":70,"MaxTravel":{travel},"ChordKeys":{},"TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":72,"Total":72,"Wrong":0,"VerifiedChords":[{}]}}"#,
        if chord { 2 } else { 1 }, if chord { "\"0:84,89\"" } else { "" }).as_bytes()).unwrap()
}

fn note(id: u64, pitch: u8, start_us: u64, end_us: u64) -> PartNote {
    PartNote {
        id,
        pitch,
        start_us,
        end_us,
        input: Skill::local_fingering(pitch),
        melody: true,
        piano_supported: true,
    }
}

#[test]
fn defaults_and_foreign_mapping_never_become_personal_measurements() {
    let mut notes = vec![note(0, 60, 0, 50_000), note(1, 62, 500_000, 550_000)];
    assert!(matches!(
        LocalPlan::prepare_measured(&notes, &Skill::default(), 100, None),
        Err(Error::InvalidProfile)
    ));
    notes[0].input = Some(Fingering {
        key: 60,
        shift: false,
    });
    assert!(matches!(
        LocalPlan::prepare_measured(&notes, &skill(8, false, 8), 100, None),
        Err(Error::InvalidProfile)
    ));
    assert_eq!(
        skill(8, false, 8).tested_utc(),
        Some("2026-12-26T12:00:00.0000000Z")
    );
}

#[test]
fn physical_modifiers_chords_and_maximum_reach_use_the_selected_measurement() {
    let measured = skill(12, true, 1);
    let notes = vec![
        note(0, 60, 0, 100_000),
        note(1, 62, 0, 100_000),
        note(2, 61, 2_000_000, 2_100_000),
        note(3, 63, 2_000_000, 2_100_000),
        note(4, 84, 4_000_000, 4_100_000),
    ];
    let plan = LocalPlan::prepare_measured(&notes, &measured, 100, Some(Level::Expert)).unwrap();
    assert_eq!(&plan.owners()[..2], &[Owner::Human, Owner::Human]);
    assert_eq!(
        plan.owners()[2..4]
            .iter()
            .filter(|&&o| o == Owner::Human)
            .count(),
        1,
        "an unshifted measured chord cannot authorize its shifted counterpart"
    );
    assert_eq!(
        plan.owners()[4],
        Owner::Piano,
        "a long rest does not invent an unmeasured reach"
    );
}

#[test]
fn every_level_is_nested_and_the_measured_speed_changes_the_actual_mask() {
    let notes: Vec<_> = (0..40)
        .map(|i| note(i, 60 + 2 * (i % 2) as u8, i * 80_000, i * 80_000 + 40_000))
        .collect();
    let fast = LocalPlan::prepare_measured(&notes, &skill(12, false, 8), 100, Some(Level::Expert))
        .unwrap();
    let slow =
        LocalPlan::prepare_measured(&notes, &skill(2, false, 8), 100, Some(Level::Expert)).unwrap();
    assert!(fast.counts().human > slow.counts().human);
    for level in Level::ALL.into_iter().take(4) {
        assert!(
            fast.fixed(level)
                .iter()
                .zip(fast.fixed(level.next().unwrap()))
                .all(|(&low, &high)| low != Owner::Human || high == Owner::Human)
        );
    }
    let slower_tempo =
        LocalPlan::prepare_measured(&notes, &skill(2, false, 8), 50, Some(Level::Expert)).unwrap();
    assert!(slower_tempo.counts().human > slow.counts().human);
    assert_eq!(
        notes[1].start_us, 80_000,
        "preparation cannot retime the caller's source"
    );
}

#[test]
fn personal_adaptation_changes_only_unseen_phrases_after_two_complete_weak_phrases() {
    let notes: Vec<_> = (0..120)
        .map(|i| {
            let start = (i / 24) * 6_000_000 + (i % 24) * 60_000;
            note(i, 60 + 2 * (i % 2) as u8, start, start + 30_000)
        })
        .collect();
    let mut plan =
        LocalPlan::prepare_measured(&notes, &skill(12, false, 8), 100, Some(Level::Expert))
            .unwrap();
    assert_eq!(plan.parts().len(), 5);
    let original = plan.owners().to_vec();
    let mut now = 0;
    for index in 0..2 {
        let part = plan.parts()[index].clone();
        let count = plan.owners()[part.clone()]
            .iter()
            .filter(|&&o| o == Owner::Human)
            .count();
        now = plan.notes()[part].iter().map(|n| n.end_us).max().unwrap() + 400_000;
        let results = Results {
            miss: count as u32,
            ..Results::default()
        };
        assert_eq!(
            plan.review(index, results, false, now).unwrap(),
            Review::Assessed(crate::Strength::Weak)
        );
    }
    assert_eq!(plan.adapt(now, 12_500_000), Transition::Safe);
    assert_eq!(
        &plan.owners()[..72],
        &original[..72],
        "already shown third phrase stays immutable"
    );
    assert_eq!(&plan.levels()[..3], &[Level::Expert; 3]);
    assert_eq!(&plan.levels()[3..], &[Level::Hard; 2]);
}

#[test]
fn an_exact_measured_exercise_keeps_all_targets_and_refuses_unsafe_acceleration() {
    let notes = vec![note(0, 60, 0, 10_000), note(1, 60, 50_000, 60_000)];
    let measured = skill(12, false, 8);
    assert!(LocalPlan::validate_measured_assignment(&notes, &measured, 50, &[true, true]).is_ok());
    assert!(
        LocalPlan::validate_measured_assignment(&notes, &measured, 100, &[true, true]).is_err()
    );
    let chord = vec![note(0, 60, 0, 100_000), note(1, 62, 0, 100_000)];
    assert!(
        LocalPlan::validate_measured_assignment(&chord, &skill(12, true, 8), 100, &[true, true])
            .is_ok()
    );
    assert!(
        LocalPlan::validate_measured_assignment(&chord, &measured, 100, &[true, true]).is_err()
    );
    assert_eq!(notes[1].start_us, 50_000);
}
