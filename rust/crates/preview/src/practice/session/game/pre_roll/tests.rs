use super::*;
use crate::practice::session::virtual_skill_tests::unmeasured_virtual_c2;
use crate::practice::{Grade, ReviewOutcome};

fn before(ms: u64) -> i64 {
    -i64::try_from(ms * u64::from(crate::RATE) / 1000).unwrap()
}

#[test]
fn early_first_note_keeps_signed_position_and_existing_inclusive_grade_windows() {
    for (ms, grade) in [
        (40, Grade::Perfect),
        (85, Grade::Great),
        (130, Grade::Good),
        (131, Grade::Wrong),
    ] {
        let (song, mut session) = unmeasured_virtual_c2();
        let frame = before(ms);
        let assigned = session.assigned().to_vec();
        session.advance_game_pre_roll(frame).unwrap();
        assert_eq!(session.take.frame, 0);
        let hit = session.press_game_pre_roll(36, frame).unwrap().unwrap();
        assert_eq!(hit.grade, grade, "early={ms}");
        let event = session.events()[0];
        assert_eq!(event.actual_frame, None);
        assert_eq!(event.actual_before_source, Some(frame.unsigned_abs()));
        assert_eq!(event.actual_source_frame(), Some(frame));
        assert_eq!(session.assigned(), assigned);
        let snapshot = session
            .review_snapshot(&song, ReviewOutcome::Interrupted)
            .unwrap();
        assert_eq!(snapshot.reached_before_source, event.actual_before_source);
        assert_eq!(snapshot.reached_source_frame(), Some(frame));
        snapshot.validate().unwrap();
        let previous = session.score();
        assert!(session.press(36, 0).is_err());
        assert_eq!(
            session.score(),
            previous,
            "unsigned zero bypass changed score"
        );
    }
}

#[test]
fn first_signed_advance_freezes_timing_without_retiming_notes_or_pending_choice() {
    let (song, mut session) = unmeasured_virtual_c2();
    session.stage_timing(-250_000, 9).unwrap();
    let assigned = session.assigned().to_vec();
    session.advance_game_pre_roll(before(300)).unwrap();
    assert_eq!(session.applied_timing(), Some((-250.0, 9)));
    session.stage_timing(125_123, 22).unwrap();
    session.advance_game_pre_roll(before(250)).unwrap();
    let hit = session
        .press_game_pre_roll(36, before(250))
        .unwrap()
        .unwrap();
    assert_eq!((hit.grade, hit.error_ms), (Grade::Perfect, Some(0.0)));
    let snapshot = session
        .review_snapshot(&song, ReviewOutcome::Interrupted)
        .unwrap();
    assert_eq!(snapshot.plan.offset_ms.to_bits(), (-250.0f64).to_bits());
    assert_eq!(snapshot.plan.timing_identity, 9);
    assert_eq!(snapshot.events[0].expected_frame, Some(0));
    assert_eq!(snapshot.events[0].actual_before_source, Some(11_025));
    assert_eq!(session.assigned(), assigned);
    assert_eq!(f64::from_bits(session.pending.offset_bits), 125.123);
}

#[test]
fn fractional_calibration_is_applied_once_to_the_signed_physical_clock() {
    let (song, mut session) = unmeasured_virtual_c2();
    let offset = -12.345_678_901;
    session.stage_skill(offset).unwrap();
    let frame = before(10);
    session.advance_game_pre_roll(frame).unwrap();
    let hit = session.press_game_pre_roll(36, frame).unwrap().unwrap();
    assert_eq!(hit.grade, Grade::Perfect);
    assert_eq!(hit.error_ms.unwrap().to_bits(), (-10.0 - offset).to_bits());
    let snapshot = session
        .review_snapshot(&song, ReviewOutcome::Interrupted)
        .unwrap();
    assert_eq!(snapshot.plan.offset_ms.to_bits(), offset.to_bits());
    assert_eq!(snapshot.events[0].actual_source_frame(), Some(-441));
    assert_eq!(snapshot.events[0].expected_frame, Some(0));
}

#[test]
fn negative_expiry_and_interrupted_miss_use_signed_reached_time() {
    let (song, mut session) = unmeasured_virtual_c2();
    session.stage_timing(-250_000, 8).unwrap();
    session.advance_game_pre_roll(before(200)).unwrap();
    assert_eq!(
        session.score().results.miss,
        0,
        "UI zero must not expire the note"
    );
    session.advance_game_pre_roll(before(100)).unwrap();
    assert_eq!(session.score().results.miss, 1);
    let snapshot = session
        .review_snapshot(&song, ReviewOutcome::Interrupted)
        .unwrap();
    snapshot.validate().unwrap();
    assert_eq!(snapshot.events[0].grade, Grade::Miss);
    let mut premature = snapshot.clone();
    premature.reached_before_source = Some(before(200).unsigned_abs());
    assert!(
        premature.validate().is_err(),
        "too-early Miss used the clamped UI zero"
    );
}

#[test]
fn source_zero_irreversibly_closes_pre_roll_and_completed_review_retains_early_hit() {
    let (song, mut session) = unmeasured_virtual_c2();
    session.advance_game_pre_roll(before(40)).unwrap();
    session.press_game_pre_roll(36, before(40)).unwrap();
    session.advance(0, 0).unwrap();
    assert!(session.advance_game_pre_roll(-1).is_err());
    assert!(session.press_game_pre_roll(36, -1).is_err());
    let end = song
        .tempo_map
        .tick_to_frame(song.duration_ticks, crate::RATE)
        .unwrap();
    session
        .advance(end + crate::RELEASE, end + crate::RELEASE)
        .unwrap();
    session.finish().unwrap();
    let snapshot = session
        .review_snapshot(&song, ReviewOutcome::Completed)
        .unwrap();
    assert_eq!(snapshot.reached_before_source, None);
    assert_eq!(snapshot.events[0].actual_source_frame(), Some(before(40)));
    assert_eq!(snapshot.score.results.perfect, 1);
    assert_eq!(snapshot.score.results.miss, 0);
}

#[test]
fn bad_phase_scope_range_and_clock_order_refuse_without_changing_the_take() {
    let (song, mut session) = unmeasured_virtual_c2();
    for frame in [0, 1, i64::MIN, -(MAX_REVIEW_PREROLL_FRAMES as i64) - 1] {
        assert!(session.advance_game_pre_roll(frame).is_err());
        assert!(session.applied_timing().is_none());
        assert_eq!(session.take.clock, ClockPhase::Unstarted);
    }
    let mut studio = Session::new(&song, "medium", 100).unwrap();
    assert!(studio.advance_game_pre_roll(-1).is_err());
    assert!(studio.applied_timing().is_none());
    let mut fragment = Session::exercise_virtual(
        &song,
        session.assigned(),
        0..u64::from(crate::RATE),
        crate::practice::Level::Medium,
        100,
    )
    .unwrap();
    assert!(fragment.advance_game_pre_roll(-1).is_err());
    assert!(fragment.applied_timing().is_none());
    session.set_paused(true);
    assert!(session.advance_game_pre_roll(-1).is_err());
    session.set_paused(false);
    session.advance_game_pre_roll(before(100)).unwrap();
    assert!(session.advance_game_pre_roll(before(101)).is_err());
    assert_eq!(session.take.clock, ClockPhase::BeforeSource(before(100)));
    assert!(session.press_game_pre_roll(36, before(99)).is_err());
    assert!(session.events().is_empty());
    // No resolved musical event means no historical detail, as before.
    assert!(
        session
            .review_snapshot(&song, ReviewOutcome::Interrupted)
            .is_err()
    );
    session.cancel();
    assert!(session.advance_game_pre_roll(-1).is_err());
}

#[test]
fn signed_archive_rejects_dual_zero_reversed_future_and_foreign_context_times() {
    let (song, mut session) = unmeasured_virtual_c2();
    session.advance_game_pre_roll(before(200)).unwrap();
    session.press_game_pre_roll(60, before(200)).unwrap();
    session.advance_game_pre_roll(before(100)).unwrap();
    session.press_game_pre_roll(60, before(100)).unwrap();
    let snapshot = session
        .review_snapshot(&song, ReviewOutcome::Interrupted)
        .unwrap();
    assert_eq!(snapshot.score.results.wrong, 2);
    let problems = snapshot.problems().unwrap();
    assert_eq!(problems[0].start, 0);
    assert_eq!(problems[0].events, snapshot.events);
    let mutations: [fn(&mut crate::practice::ReviewSnapshot); 9] = [
        |s| s.events[0].actual_frame = Some(0),
        |s| s.events[0].actual_before_source = Some(0),
        |s| s.events[0].actual_before_source = Some(MAX_REVIEW_PREROLL_FRAMES + 1),
        |s| s.events[1].actual_before_source = Some(before(300).unsigned_abs()),
        |s| s.events[1].actual_before_source = Some(before(50).unsigned_abs()),
        |s| s.reached_before_source = Some(0),
        |s| s.reached_frame = 1,
        |s| s.outcome = ReviewOutcome::Completed,
        |s| s.plan.virtual_keys = false,
    ];
    for mutate in mutations {
        let mut bad = snapshot.clone();
        mutate(&mut bad);
        assert!(bad.validate().is_err());
    }
}
