use super::tests::{play, song};
use super::*;
use pianino_assist::fixed::Skill;

fn skill(chords: bool, offset: f64) -> Skill {
    let keys = if chords { 2 } else { 1 };
    let verified = if chords { "\"0:84,89\"" } else { "" };
    Skill::decode(format!(r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":8,"RepeatGapMs":100,"MaxTravel":60,"ChordKeys":{keys},"TimingOffsetMs":{offset},"TimingSpreadMs":1,"Correct":12,"Total":12,"Wrong":0,"VerifiedChords":[{verified}]}}"#).as_bytes()).unwrap()
}

#[test]
fn measured_session_uses_the_complete_compatible_keyboard_and_keeps_its_profile() {
    let original = song([(0, 24), (500, 90), (2_000, 92), (3_500, 90)]);
    assert!(Session::new(&original, "expert", 100).is_err());
    let mut selected = skill(false, -0.125);
    let identity = selected.identity_bytes();
    let mut take = Session::with_skill(
        &original,
        "expert",
        100,
        &selected,
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    let mask = take.assigned().to_vec();
    assert_eq!(mask, [false, true, true, true]);
    selected = skill(true, 25.0);
    assert_ne!(selected.identity_bytes(), identity);
    take.restart(70).unwrap();
    assert_eq!(take.measured_skill().unwrap().identity_bytes(), identity);
    assert_eq!(take.assigned(), mask);
    let end = original
        .tempo_map
        .tick_to_frame(original.duration_ticks, RATE)
        .unwrap();
    let lesson = take.exercise_from(&original, &mask, 0..end, 70).unwrap();
    assert_eq!(lesson.measured_skill().unwrap().identity_bytes(), identity);
    let mut changed = original.clone();
    changed.notes[1].pitch = 89;
    assert!(take.exercise_from(&changed, &mask, 0..end, 70).is_err());
}

#[test]
fn measured_adaptation_preserves_scored_and_visible_attacks_and_recovers_only_to_ceiling() {
    let original = song((0..6).flat_map(|phrase| {
        std::iter::once((10_000 * phrase, 24))
            .chain((0..16).map(move |i| (10_000 * phrase + 500 + i * 140, 60 + (i % 5) as u8)))
    }));
    let selected = skill(false, 0.0);
    let mut take = Session::with_skill(
        &original,
        "hard",
        100,
        &selected,
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    let before = take.assigned().to_vec();
    let transcript = play(
        &mut take,
        &[0, 0, usize::MAX, usize::MAX, usize::MAX, usize::MAX],
    );
    assert!(transcript.contains("new owners from"));
    let plan = take.take.plan.as_ref().unwrap();
    assert_eq!(
        plan.levels(),
        &[
            Level::Hard,
            Level::Hard,
            Level::Medium,
            Level::Medium,
            Level::Hard,
            Level::Hard
        ]
    );
    assert_eq!(&take.assigned()[..34], &before[..34]);
    assert!(
        take.assigned()
            .iter()
            .enumerate()
            .all(|(i, &human)| original.notes[i].pitch != 24 || !human)
    );
    assert_eq!(take.score().results.expected(), take.total() as u64);
    assert!(take.score().results.miss > 0);
    let snapshot = take
        .review_snapshot(&original, ReviewOutcome::Completed)
        .unwrap();
    snapshot.validate().unwrap();
    assert_eq!(snapshot.plan.mode, ReviewMode::Adaptive);
    assert!(
        !snapshot.plan.virtual_keys,
        "legacy wire flag is Fixed-only"
    );
    assert!(
        take.take.virtual_keys,
        "runtime still accepts Virtual Piano input"
    );
    let mut invalid = snapshot.clone();
    invalid.plan.virtual_keys = true;
    assert!(invalid.validate().is_err());
}

#[test]
fn measured_chords_survive_restart_saved_review_and_exact_lesson_without_preset_fallback() {
    let original = song([
        (0, 24),
        (500, 60),
        (500, 62),
        (2_000, 24),
        (2_000, 60),
        (2_000, 62),
    ]);
    let selected = skill(true, -0.125);
    let mut take = Session::with_skill(
        &original,
        "expert",
        100,
        &selected,
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    let mask = take.assigned().to_vec();
    assert_eq!(mask, [false, true, true, false, true, true]);
    let end = original
        .tempo_map
        .tick_to_frame(original.duration_ticks, RATE)
        .unwrap();
    assert!(Session::exercise(&original, &mask, 0..end, Level::Expert, 100).is_err());
    let mut lesson = take.exercise_from(&original, &mask, 0..end, 100).unwrap();
    lesson.restart(85).unwrap();
    assert_eq!(lesson.assigned(), mask);
    assert!(lesson.measured_skill().is_some());
    take.stage_skill(selected.offset_ms()).unwrap();
    take.advance(end + crate::RELEASE, end + crate::RELEASE)
        .unwrap();
    take.finish().unwrap();
    assert_eq!(take.applied_offset_ms(), Some(-0.125));
    assert_eq!(take.score().results.miss, 4);
    assert_eq!(
        take.assigned(),
        mask,
        "a miss never reassigns an already committed human note"
    );
    let snapshot = take
        .review_snapshot(&original, ReviewOutcome::Completed)
        .unwrap();
    snapshot.validate().unwrap();
    let saved_lesson = snapshot
        .plan
        .exercise_with_optional_skill(&original, 0..end, Some(&selected))
        .unwrap();
    assert_eq!(saved_lesson.assigned(), mask);
    assert_eq!(
        saved_lesson.measured_skill().unwrap().identity_bytes(),
        selected.identity_bytes()
    );
    assert!(
        snapshot
            .plan
            .exercise_with_optional_skill(&original, 0..end, Some(&skill(false, 0.0)))
            .is_err()
    );
}
