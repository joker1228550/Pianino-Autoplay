use super::*;
use pianino_assist::fixed::Skill;

fn layout() -> [Option<(i32, i32, i32)>; 128] {
    let mut records = [None; 128];
    let mut pitch = 36;
    for (position, &key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
        records[pitch] = Some((i32::from(key), 0, position as i32));
        pitch += 1;
        if pitch <= 96 && matches!(pitch % 12, 1 | 3 | 6 | 8 | 10) {
            records[pitch] = Some((i32::from(key), 1, position as i32));
            pitch += 1;
        }
    }
    records
}

fn measured(rate: u8, offset: f64, chord: bool) -> Skill {
    measured_limits(rate, offset, chord, 140, 60)
}

fn measured_limits(rate: u8, offset: f64, chord: bool, gap: u16, travel: u8) -> Skill {
    let chord_keys = if chord { 2 } else { 1 };
    let verified = if chord { "\"0:84,89\"" } else { "" };
    Skill::decode(
        format!(
            r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
            "TestedUtc":"2026-12-26T12:00:00.0000000Z","NotesPerSecond":{rate},
            "RepeatGapMs":{gap},"MaxTravel":{travel},"ChordKeys":{chord_keys},
            "TimingOffsetMs":{offset},"TimingSpreadMs":14,"Correct":37,
            "Total":45,"Wrong":2,"VerifiedChords":[{verified}]}}"#,
        )
        .as_bytes(),
    )
    .unwrap()
}

#[test]
fn selected_skill_uses_only_verified_chords_and_preserves_original_unisons() {
    let piece = song([(0, 24), (0, 60), (0, 60), (0, 62), (1500, 60), (1500, 62)]);
    let original = piece.clone();
    let skill = measured(8, 0., true);
    let mut session = Session::with_skill(&piece, "expert", 100, &skill, &layout()).unwrap();
    assert!(session.has_measured_skill());
    assert!(session.matches_skill(&skill, &layout()));
    assert_eq!(session.total(), 4);
    assert_eq!(session.assigned(), [false, true, true, true, true, true]);
    // Folded unisons exclude both original voices from the accompaniment,
    // but matching still counts a single actual attack at each pitch/time.
    session.advance(0, 0).unwrap();
    assert_eq!(session.press(60, 0).unwrap().unwrap().grade, Grade::Perfect);
    assert_eq!(session.press(62, 0).unwrap().unwrap().grade, Grade::Perfect);
    assert_eq!(session.score().results.hits(), 2);
    assert_eq!(session.press(24, 0).unwrap(), None);
    assert_eq!(piece, original);
}

#[test]
fn measured_adaptive_phrases_simplify_only_future_part_and_never_raise_ceiling() {
    let piece = phrases(6);
    let original_piece = piece.clone();
    let skill = measured(5, 0., false);
    let mut session = Session::with_skill(&piece, "easy", 100, &skill, &layout()).unwrap();
    let initial = session.assigned().to_vec();
    play(&mut session, &[0, 0, 4, 4, 8, 8]);
    assert_eq!(
        session.take.plan.as_ref().unwrap().levels(),
        [
            Level::Easy,
            Level::Easy,
            Level::Beginner,
            Level::Beginner,
            Level::Easy,
            Level::Easy
        ]
    );
    assert_eq!(session.ceiling(), Level::Easy);
    assert_eq!(session.speed(), 100);
    assert_eq!(&session.assigned()[..32], &initial[..32]);
    assert_eq!(session.score().results.miss, 16);
    assert_eq!(session.score().results.expected(), session.total() as u64);
    assert_eq!(session.offer(), Some(Level::Medium));
    assert_eq!(piece, original_piece);
    session.restart(100).unwrap();
    assert_eq!(session.assigned(), initial);
    assert_eq!(session.ceiling(), Level::Easy);
    assert_eq!(session.offer(), None);
    assert!(session.matches_skill(&skill, &layout()));
}

#[test]
fn measured_fixed_plan_keeps_its_initial_assignments_after_misses() {
    let piece = phrases(4);
    let skill = measured(5, 0., false);
    let mut session = Session::with_skill(&piece, "easy", 100, &skill, &layout()).unwrap();
    session.restart_fixed(100).unwrap();
    let initial = session.assigned().to_vec();
    assert!(session.fixed_song());
    assert!(session.has_measured_skill());
    let end = piece
        .tempo_map
        .tick_to_frame(piece.duration_ticks, RATE)
        .unwrap();
    assert!(
        !session
            .advance(end + u64::from(RATE), end + u64::from(RATE))
            .unwrap()
    );
    session.finish().unwrap();
    assert_eq!(session.assigned(), initial);
    assert_eq!(session.score().results.hits(), 0);
    assert_eq!(session.score().results.miss as usize, session.total());
    assert_eq!(session.offer(), None);
}

#[test]
fn measured_fractional_offset_freezes_on_first_played_frame_without_regrading() {
    let skill = measured(8, 17.25, true);
    let piece = song([(0, 24), (0, 60), (0, 62), (1500, 60), (1500, 62)]);
    let mut session = Session::with_skill(&piece, "expert", 100, &skill, &layout()).unwrap();
    assert_eq!(session.applied_offset_ms(), None);
    let frame = (17.25 * f64::from(RATE) / 1000.0).round() as u64;
    session.advance(frame, frame).unwrap();
    assert_eq!(session.applied_offset_ms(), Some(17.25));
    session.stage_skill(-55.125).unwrap();
    assert_eq!(session.applied_offset_ms(), Some(17.25));
    assert_eq!(
        session.press(60, frame).unwrap().unwrap().grade,
        Grade::Perfect
    );
    let score = session.score();
    session.stage_skill(250.001).unwrap_err();
    assert_eq!(session.score(), score);
    assert_eq!(session.applied_offset_ms(), Some(17.25));
}

#[test]
fn incompatible_selection_refuses_and_changed_skill_requires_a_new_series() {
    let piece = phrases(2);
    let skill = measured(5, 0., false);
    let session = Session::with_skill(&piece, "medium", 100, &skill, &layout()).unwrap();
    assert!(session.matches_skill(&skill, &layout()));
    assert!(!session.matches_skill(&measured(6, 0., false), &layout()));
    assert!(!session.matches_skill(&measured(5, 0.125, false), &layout()));
    let mut changed = layout();
    changed[60] = Some((16, 0, 12));
    assert!(!session.matches_skill(&skill, &changed));
    assert!(Session::with_skill(&piece, "medium", 100, &skill, &changed).is_err());
    assert!(Session::with_skill(&piece, "medium", 100, &Skill::default(), &layout()).is_err());
    let default = Session::new(&piece, "medium", 100).unwrap();
    assert!(!default.has_measured_skill());
    assert!(!default.matches_skill(&skill, &layout()));
}

#[test]
fn measured_exercise_keeps_range_extremes_and_exact_source_mask() {
    let mut piece = song([(0, 24), (0, 36), (1500, 96), (3000, 60)]);
    // This preceding sustained note stays in accompaniment at the clip edge.
    piece.notes[1].end_tick = 1700;
    piece.notes[1].end_us = 1_700_000;
    let original = piece.clone();
    let skill = measured(8, 17.25, false);
    let mut take = Session::with_skill(&piece, "expert", 100, &skill, &layout()).unwrap();
    take.advance(0, 0).unwrap();
    take.stage_skill(-55.125).unwrap();
    let mask = [false, true, true, true];
    for (range, expected, pitch) in [
        (0..at(100), [false, true, false, false], 36),
        (at(1500)..at(3000), [false, false, true, false], 96),
    ] {
        let mut clip = take.exercise_selected(&piece, &mask, range, 100).unwrap();
        assert_eq!(clip.assigned(), expected);
        assert_eq!(clip.total(), 1);
        assert!(clip.matches_skill(&skill, &layout()));
        assert_eq!(clip.ceiling(), Level::Expert);
        assert_eq!(clip.score(), Score::default());
        assert!(clip.events().is_empty());
        assert_eq!(clip.applied_timing(), None);
        clip.advance(0, 0).unwrap();
        assert_eq!(clip.applied_timing(), Some((17.25, 0)));
        assert_eq!(clip.press(pitch, 0).unwrap().unwrap().grade, Grade::Perfect);
    }
    assert_eq!(take.applied_timing(), Some((17.25, 0)));
    assert_eq!(take.score(), Score::default());
    assert_eq!(piece, original);
}

#[test]
fn measured_exercise_accepts_tested_chord_and_refuses_unison_reallocation() {
    let piece = song([(0, 24), (0, 60), (0, 60), (0, 62), (1500, 64)]);
    let skill = measured(8, 0., true);
    let take = Session::with_skill(&piece, "expert", 100, &skill, &layout()).unwrap();
    let mask = [false, true, true, true, false];
    let mut clip = take
        .exercise_selected(&piece, &mask, 0..at(1500), 100)
        .unwrap();
    assert_eq!(clip.assigned(), mask);
    assert_eq!(clip.total(), 2);
    clip.advance(0, 0).unwrap();
    clip.press(60, 0).unwrap().unwrap();
    clip.press(62, 0).unwrap().unwrap();
    assert_eq!(clip.score().results.perfect, 2);
    assert_eq!(clip.events().len(), 2);
    let before = take.assigned().to_vec();
    let mut ambiguous = mask;
    ambiguous[2] = false;
    assert!(
        take.exercise_selected(&piece, &ambiguous, 0..at(1500), 100)
            .is_err()
    );
    assert_eq!(take.assigned(), before);
    assert_eq!(take.score(), Score::default());

    let untested = song([(0, 24), (0, 60), (0, 64)]);
    let take = Session::with_skill(&untested, "expert", 100, &skill, &layout()).unwrap();
    assert!(
        take.exercise_selected(&untested, &[false, true, true], 0..at(100), 100)
            .is_err()
    );
}

#[test]
fn measured_exercise_failed_speed_change_preserves_previous_take() {
    let piece = song([(0, 24), (0, 60), (100, 60)]);
    let skill = measured(8, 12.375, false);
    let take = Session::with_skill(&piece, "expert", 50, &skill, &layout()).unwrap();
    let mask = [false, true, true];
    let mut clip = take
        .exercise_selected(&piece, &mask, 0..at(200), 50)
        .unwrap();
    clip.advance(0, 0).unwrap();
    clip.press(60, 0).unwrap().unwrap();
    let score = clip.score();
    let events = clip.events().to_vec();
    let mut admitted = false;
    assert!(
        clip.restart_with(100, |_| {
            admitted = true;
            Ok(())
        })
        .is_err()
    );
    assert!(!admitted);
    assert_eq!(clip.speed(), 50);
    assert_eq!(clip.assigned(), mask);
    assert_eq!(clip.score(), score);
    assert_eq!(clip.events(), events);
    assert_eq!(clip.applied_timing(), Some((12.375, 0)));
    clip.advance(at(200), at(200)).unwrap();
    clip.press(60, at(200)).unwrap().unwrap();
    assert_eq!(clip.score().results.perfect, 2);
}

#[test]
fn measured_exercise_checks_held_density_travel_and_full_source_identity() {
    for (events, rate, travel) in [
        (vec![(0, 24), (0, 60), (1500, 64)], 8, 1), // Two keys exceed MaxTravel.
        (vec![(0, 24), (0, 60), (400, 62), (800, 60)], 2, 60), // Density.
        (vec![(0, 24), (0, 60), (0, 62), (0, 64)], 8, 60), // Held keys/chord.
    ] {
        let skill = measured_limits(rate, 0., true, 140, travel);
        let piece = song(events);
        let take = Session::with_skill(&piece, "expert", 100, &skill, &layout()).unwrap();
        let mask: Vec<_> = piece.notes.iter().map(|n| n.pitch != 24).collect();
        assert!(
            take.exercise_selected(&piece, &mask, 0..at(piece.duration_ticks), 100)
                .is_err()
        );
    }
    let skill = measured_limits(2, 0., true, 140, 1);
    let piece = song([(0, 24), (0, 60), (1500, 62)]);
    let take = Session::with_skill(&piece, "expert", 100, &skill, &layout()).unwrap();
    let before = take.assigned().to_vec();
    for index in 0..3 {
        let mut other = piece.clone();
        match index {
            0 => other.notes[1].velocity += 1,
            1 => other.notes[1].release_event_order += 1,
            _ => {
                other.notes[1].end_us -= 1000;
                other.notes[1].end_tick -= 1;
            }
        }
        assert!(
            take.exercise_selected(&other, &before, 0..at(piece.duration_ticks), 100)
                .is_err()
        );
    }
    assert_eq!(take.assigned(), before);
    assert_eq!(take.score(), Score::default());
}

#[test]
fn saved_measured_exercise_preserves_assignments_and_frozen_timing() {
    let piece = song([(0, 24), (0, 60), (0, 60), (0, 62), (1500, 36), (3000, 96)]);
    let skill = measured(8, -12.3456789, true);
    let mut take = Session::with_skill(&piece, "expert", 85, &skill, &layout()).unwrap();
    let finish = scaled_frame(at(piece.duration_ticks), 85) + crate::RELEASE;
    take.advance(finish, finish).unwrap();
    take.finish().unwrap();
    let saved = take
        .review_snapshot(&piece, ReviewOutcome::Completed)
        .unwrap();
    saved.validate().unwrap();
    assert_eq!(saved.plan.assigned(), take.assigned());
    assert!(saved.score.results.miss > 0);
    let mut clip = saved
        .plan
        .exercise_with_skill(&piece, 0..at(piece.duration_ticks), &skill, &layout())
        .unwrap();
    assert_eq!(clip.assigned(), take.assigned());
    assert!(clip.matches_skill(&skill, &layout()));
    assert_eq!(clip.speed(), saved.plan.speed);
    assert_eq!(clip.score(), Score::default());
    assert!(clip.events().is_empty());
    clip.advance(0, 0).unwrap();
    assert_eq!(
        clip.applied_timing(),
        Some((saved.plan.offset_ms, saved.plan.timing_identity))
    );
    assert_eq!(clip.applied_offset_ms(), Some(-12.3456789));
    let mut changed = layout();
    changed[60] = None;
    assert!(
        saved
            .plan
            .exercise_with_skill(&piece, 0..at(100), &skill, &changed)
            .is_err()
    );
    assert!(
        saved
            .plan
            .exercise_with_skill(&piece, 0..at(100), &Skill::default(), &layout())
            .is_err()
    );
    let mut other = piece.clone();
    other.notes[4].pitch = 37;
    assert!(
        saved
            .plan
            .exercise_with_skill(&other, 0..at(100), &skill, &layout())
            .is_err()
    );
    assert!(
        saved
            .plan
            .exercise_with_skill(&piece, 0..at(piece.duration_ticks + 1), &skill, &layout())
            .is_err()
    );
    assert_eq!(take.score(), saved.score);
}

#[test]
fn measured_exercise_keeps_source_groups_when_the_clip_excludes_the_piano_anchor() {
    let mut piece = song([(0, 24), (11, 60), (13, 62)]);
    for note in &mut piece.notes {
        note.end_tick = note.start_tick + 1;
        note.end_us = note.start_us + 1000;
    }
    piece.duration_ticks = 14;
    piece.duration_us = 14_000;
    let skill = measured_limits(8, 0., false, 140, 1);
    let take = Session::with_skill(&piece, "expert", 100, &skill, &layout()).unwrap();
    assert_eq!(take.assigned(), [false, true, true]);
    for (range, expected) in [
        (0..at(14), [false, true, true]),
        (at(11)..at(14), [false, true, true]),
        (at(12)..at(14), [false, false, true]),
    ] {
        let clip = take
            .exercise_selected(&piece, take.assigned(), range, 100)
            .unwrap();
        assert_eq!(clip.assigned(), expected);
        assert!(clip.matches_skill(&skill, &layout()));
    }
    assert_eq!(take.assigned(), [false, true, true]);
}

#[test]
fn measured_short_late_clip_keeps_its_own_duration_limit_at_slow_speed() {
    let piece = song([(0, 24), (14_399_800, 60)]);
    let skill = measured(8, 0., false);
    let take = Session::with_skill(&piece, "expert", 100, &skill, &layout()).unwrap();
    assert!(Session::with_skill(&piece, "expert", 50, &skill, &layout()).is_err());
    let mut clip = take
        .exercise_selected(&piece, take.assigned(), at(14_399_800)..at(14_399_900), 50)
        .unwrap();
    assert_eq!(clip.assigned(), [false, true]);
    clip.advance(0, 0).unwrap();
    assert_eq!(clip.press(60, 0).unwrap().unwrap().grade, Grade::Perfect);
    clip.advance(at(200), at(200)).unwrap();
    clip.finish().unwrap();
    assert_eq!(clip.score().results.perfect, 1);
}
