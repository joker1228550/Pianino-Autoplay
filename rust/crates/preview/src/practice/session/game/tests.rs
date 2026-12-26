fn measured_fixture() -> Skill {
    Skill::decode(br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":3,"RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":0,"TimingSpreadMs":1,"Correct":12,"Total":12,"Wrong":0,"VerifiedChords":[]}"#).unwrap()
}

use super::super::tests::song;
use super::*;
use crate::practice::Grade;
use pianino_assist::{Owner, fixed::Skill, game::PianoKey};

fn projection() -> Projection {
    let mut keys = [None; 128];
    for (position, &key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
        keys[position] = PianoKey::from_legacy_vk(key);
    }
    Projection::new(keys).unwrap()
}

fn attempt() -> GameAttempt {
    let source = song([(0, 60), (2000, 62)]);
    let session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    GameAttempt::prepare(session, &projection(), 8000, 3000, &AtomicBool::new(false)).unwrap()
}

fn at(ms: u64) -> u64 {
    ms * u64::from(RATE) / 1000
}

#[test]
fn early_human_attack_is_scored_at_source_minus_twenty_ms_without_clamping() {
    let mut game = attempt();
    assert_eq!(game.prepared().notes()[0].start_us, 0);
    assert_eq!(game.origin_frame(), at(3000));
    assert_eq!(
        game.prepared().phrases()[0]
            .variant(Level::Expert)
            .unwrap()
            .owners(),
        [Owner::Human, Owner::Piano]
    );
    let input = game.origin_frame() - at(20);
    game.advance(input, input).unwrap();
    let hit = game.press(60, input).unwrap().unwrap();
    assert_eq!(hit.grade, Grade::Perfect);
    assert_eq!(hit.error_ms, Some(-20.0));
    assert_eq!(game.score().points, 100);
    let event = game.session.events()[0];
    assert_eq!(event.expected_frame, Some(at(3000)));
    assert_eq!(event.actual_frame, Some(at(2980)));
    assert_eq!(event.error_ms, Some(-20.0));
    assert_eq!(game.prepared().notes()[0].start_us, 0);
    assert_eq!(game.session.source.attacks[0].start_us, 0);
    game.advance(game.duration_frame(), game.duration_frame())
        .unwrap();
    game.finish().unwrap();
    assert_eq!(game.score().results.hits(), 1);
    assert_eq!(game.score().results.miss, 0);
}

#[test]
fn calibration_and_origin_are_distinct_and_both_frozen() {
    let source = song([(0, 60), (2000, 62)]);
    let mut session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    session.stage_skill(21.125).unwrap();
    let mut game =
        GameAttempt::prepare(session, &projection(), 0, 3000, &AtomicBool::new(false)).unwrap();
    let input = game.origin_frame() - at(20);
    game.advance(input, input).unwrap();
    let hit = game.press(60, input).unwrap().unwrap();
    assert_eq!(hit.error_ms, Some(-41.125));
    assert_eq!(hit.grade, Grade::Great);
    assert_eq!(game.prepared().offset_ms(), 21.125);
    assert_eq!(game.session.applied_offset_ms(), Some(21.125));
    assert_eq!(game.session.take.origin_frame, at(3000));
}

#[test]
fn game_binding_consumes_only_a_fresh_take_and_all_five_original_variants() {
    let source = song([(0, 60), (2000, 62)]);
    let mut used = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    used.advance(0, 0).unwrap();
    assert!(matches!(
        GameAttempt::prepare(used, &projection(), 0, 3000, &AtomicBool::new(false)),
        Err(GameError::State)
    ));
    let fresh = || {
        Session::with_skill(
            &source,
            "expert",
            100,
            &measured_fixture(),
            &pianino_assist::fixed::Skill::record_layout(),
        )
        .unwrap()
    };
    let unmeasured = Session::new(&source, "expert", 100).unwrap();
    assert!(matches!(
        GameAttempt::prepare(unmeasured, &projection(), 0, 3000, &AtomicBool::new(false)),
        Err(GameError::UnmeasuredProfile)
    ));
    assert!(matches!(
        GameAttempt::prepare(fresh(), &projection(), 0, 5001, &AtomicBool::new(false)),
        Err(GameError::Clock)
    ));
    assert!(matches!(
        GameAttempt::prepare(fresh(), &projection(), 0, 3000, &AtomicBool::new(true)),
        Err(GameError::Cancelled)
    ));
    let game = attempt();
    for tier in Level::ALL {
        assert_eq!(
            game.prepared().variant(0, tier).unwrap().owners(),
            game.session.take.plan.as_ref().unwrap().fixed(tier)
        );
    }
    assert_eq!(game.prepared().checked_variants(), 5);
}

#[test]
fn game_rejects_local_practice_speed_instead_of_changing_the_original_tempo() {
    let source = song([(0, 60), (2000, 62)]);
    for speed in [50, 70, 85] {
        let session = Session::with_skill(
            &source,
            "expert",
            speed,
            &measured_fixture(),
            &pianino_assist::fixed::Skill::record_layout(),
        )
        .unwrap();
        assert!(
            matches!(
                GameAttempt::prepare(session, &projection(), 0, 3000, &AtomicBool::new(false)),
                Err(GameError::State)
            ),
            "game admitted local practice speed {speed}"
        );
        let fixed = Session::with_skill(
            &source,
            "expert",
            speed,
            &measured_fixture(),
            &pianino_assist::fixed::Skill::record_layout(),
        )
        .unwrap();
        assert!(matches!(
            GameAttempt::prepare_fixed(fixed, &projection(), 0, 3000, &AtomicBool::new(false)),
            Err(GameError::State)
        ));
    }
}

#[test]
fn fixed_game_keeps_every_selected_assignment_after_misses_and_pause() {
    let source = song((0..6).flat_map(|phrase| {
        (0..16).map(move |i| {
            (
                phrase * 10_000 + i * 300,
                [60, 62, 64, 65, 67, 69, 71, 72][i as usize % 8],
            )
        })
    }));
    for selected in ["beginner", "easy", "medium", "hard", "expert"] {
        let session = Session::with_skill(
            &source,
            selected,
            100,
            &measured_fixture(),
            &pianino_assist::fixed::Skill::record_layout(),
        )
        .unwrap();
        let level = session.ceiling();
        let assigned = session.assigned().to_vec();
        let count = session.total();
        let mut game =
            GameAttempt::prepare_fixed(session, &projection(), 8250, 3000, &AtomicBool::new(false))
                .unwrap();
        assert!(game.is_fixed());
        assert_eq!(game.prepared().checked_variants(), 6);
        assert_eq!(game.advance(0, 0).unwrap(), 0..6);
        assert_eq!(game.frozen_until_frame(), game.duration_frame());
        game.set_paused(true).unwrap();
        game.advance(game.duration_frame(), game.duration_frame())
            .unwrap();
        assert_eq!(game.frame(), 0);
        assert_eq!(game.score(), Score::default());
        game.set_paused(false).unwrap();
        for ms in (0..=54_600).step_by(100) {
            let frame = game.origin_frame() + at(ms);
            game.advance(frame, frame).unwrap();
            assert_eq!(game.session.assigned(), assigned);
            assert_eq!(
                game.session.take.plan.as_ref().unwrap().levels(),
                [level; 6]
            );
            assert_eq!(game.total(), count);
        }
        game.advance(game.duration_frame(), game.duration_frame())
            .unwrap();
        game.finish().unwrap();
        assert!(game.is_finished());
        assert_eq!(game.score().results.miss as usize, count);
        assert_eq!(game.score().results.hits(), 0);
        assert_eq!(game.offer(), None);
        assert!(
            !game.session.fixed_song(),
            "game must not create a fixed local rank"
        );
        assert!(
            game.session
                .review_snapshot(&source, super::super::ReviewOutcome::Completed)
                .is_err()
        );
    }
}

#[test]
fn fixed_game_scores_early_attacks_without_rewriting_source_or_calibration() {
    let source = song([(0, 60), (2000, 62)]);
    let mut session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    session.stage_skill(21.125).unwrap();
    let mut game =
        GameAttempt::prepare_fixed(session, &projection(), 0, 3000, &AtomicBool::new(false))
            .unwrap();
    let frame = game.origin_frame() - at(20);
    game.advance(frame, frame).unwrap();
    let hit = game.press(60, frame).unwrap().unwrap();
    assert_eq!(hit.error_ms, Some(-41.125));
    assert_eq!(hit.grade, Grade::Great);
    assert_eq!(game.prepared().notes()[0].start_us, 0);
    assert_eq!(game.session.source.attacks[0].start_us, 0);
    assert_eq!(game.prepared().offset_ms(), 21.125);
    game.advance(game.duration_frame(), game.duration_frame())
        .unwrap();
    game.finish().unwrap();
    assert_eq!(game.score().results.hits(), 1);
    assert_eq!(game.score().results.miss, 0);
    assert_eq!(game.offer(), None);
}

#[test]
fn fixed_game_cannot_reuse_a_local_rank_or_cancelled_game_attempt() {
    let source = song([(0, 60), (2000, 62)]);
    let mut session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    session.restart_fixed(100).unwrap();
    assert!(matches!(
        GameAttempt::prepare_fixed(session, &projection(), 0, 3000, &AtomicBool::new(false)),
        Err(GameError::State)
    ));
    let session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    let mut game =
        GameAttempt::prepare_fixed(session, &projection(), 0, 3000, &AtomicBool::new(false))
            .unwrap();
    game.advance(0, 0).unwrap();
    game.cancel();
    assert!(!game.is_fresh());
    assert_eq!(
        game.advance(game.duration_frame(), 0),
        Err(GameError::State)
    );
    assert_eq!(game.finish(), Err(GameError::State));
    assert_eq!(game.offer(), None);
}

#[test]
fn game_cue_uses_exact_committed_human_onset_without_advancing_score() {
    let mut game = attempt();
    assert_eq!(game.cue(), None);
    game.advance(0, 0).unwrap();
    let cue = game.cue().unwrap();
    assert_eq!(cue.frame, game.origin_frame());
    assert_eq!(cue.pitches, 1u128 << 60);
    assert_eq!(cue.remaining, cue.pitches);
    for _ in 0..1000 {
        assert_eq!(game.cue(), Some(cue));
        assert_eq!(game.frame(), 0);
        assert_eq!(game.score(), Score::default());
    }
    game.set_paused(true).unwrap();
    assert_eq!(game.cue(), Some(cue));
    game.set_paused(false).unwrap();
    let frame = game.origin_frame() - at(20);
    game.advance(frame, frame).unwrap();
    game.press(60, frame).unwrap();
    assert_eq!(
        game.cue(),
        None,
        "automatic pitch 62 must never become a human cue"
    );
    game.advance(game.duration_frame(), game.duration_frame())
        .unwrap();
    game.finish().unwrap();
    assert_eq!(game.cue(), None);
}

#[test]
fn game_cue_never_exposes_uncommitted_or_cancelled_parties() {
    let source = song([(20_000, 60), (22_000, 62)]);
    let session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    let mut game =
        GameAttempt::prepare(session, &projection(), 0, 3000, &AtomicBool::new(false)).unwrap();
    game.advance(0, 0).unwrap();
    assert_eq!(game.committed_count(), 0);
    assert_eq!(game.cue(), None);
    let near = game.origin_frame() + at(19_000);
    game.advance(near, near).unwrap();
    assert_eq!(game.cue().unwrap().frame, game.origin_frame() + at(20_000));
    game.cancel();
    assert_eq!(game.cue(), None);
}

#[test]
fn preroll_must_represent_every_human_early_window_including_calibration() {
    let source = song([(0, 60), (2000, 62)]);
    for (offset, rejected, accepted) in [(0.0, 129, 130), (-250.0, 379, 380)] {
        let session = || {
            let mut session = Session::with_skill(
                &source,
                "expert",
                100,
                &measured_fixture(),
                &pianino_assist::fixed::Skill::record_layout(),
            )
            .unwrap();
            session.stage_skill(offset).unwrap();
            session
        };
        for lead in [0, rejected] {
            assert!(matches!(
                GameAttempt::prepare(session(), &projection(), 0, lead, &AtomicBool::new(false)),
                Err(GameError::Clock)
            ));
        }
        let mut admitted = GameAttempt::prepare(
            session(),
            &projection(),
            0,
            accepted,
            &AtomicBool::new(false),
        )
        .unwrap();
        admitted.advance(0, 0).unwrap();
        let hit = admitted.press(60, 0).unwrap().unwrap();
        assert_eq!(hit.error_ms, Some(-130.0));
        assert_eq!(hit.grade, Grade::Good);
    }
}

#[test]
fn pause_freezes_score_and_game_horizon_even_for_a_long_wall_pause() {
    let mut game = attempt();
    game.advance(game.origin_frame() - at(20), 0).unwrap();
    game.set_paused(true).unwrap();
    let before = (game.frame(), game.frozen_until_frame(), game.score());
    game.advance(game.duration_frame(), game.duration_frame())
        .unwrap();
    assert_eq!(
        (game.frame(), game.frozen_until_frame(), game.score()),
        before
    );
    assert_eq!(game.press(60, game.frame()).unwrap(), None);
    game.set_paused(false).unwrap();
    let hit = game.press(60, game.frame()).unwrap().unwrap();
    assert_eq!(hit.grade, Grade::Perfect);
    assert_eq!(game.score().results.miss, 0);
}

#[test]
fn only_uncommitted_future_phrases_can_change_under_the_game_horizon() {
    let source = song((0..6).flat_map(|phrase| {
        (0..16).map(move |i| {
            (
                phrase * 10_000 + i * 300,
                [60, 62, 64, 65, 67, 69, 71, 72][i as usize % 8],
            )
        })
    }));
    let session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    let mut game =
        GameAttempt::prepare(session, &projection(), 8250, 3000, &AtomicBool::new(false)).unwrap();
    assert_eq!(game.prepared().phrases().len(), 6);
    assert_eq!(game.prepared().commit_horizon_ms(), 8500);
    let first = game.advance(0, 0).unwrap();
    assert_eq!(first, 0..1);
    let committed = game.committed.clone();
    for ms in (0..=26_000).step_by(100) {
        let frame = game.origin_frame() + at(ms);
        game.advance(frame, frame).unwrap();
        assert_eq!(game.committed[0], committed[0]);
        let plan = game.session.take.plan.as_ref().unwrap();
        for index in 0..game.committed_count() {
            assert_eq!(game.committed_level(index), Some(plan.levels()[index]));
            assert_eq!(
                game.prepared()
                    .variant(index, plan.levels()[index])
                    .unwrap()
                    .owners(),
                &plan.owners()[plan.parts()[index].clone()]
            );
        }
    }
    let plan = game.session.take.plan.as_ref().unwrap();
    assert_eq!(&plan.levels()[..3], &[Level::Expert; 3]);
    assert_eq!(plan.levels()[3], Level::Hard);
    assert!(game.frozen_until_frame() >= game.origin_frame() + at(34_500));
}

#[test]
fn local_default_clock_and_review_frames_keep_the_original_contract() {
    let source = song([(0, 60), (2000, 62)]);
    let mut local = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    assert_eq!(local.take.origin_frame, 0);
    local.advance(at(20), 0).unwrap();
    let hit = local.press(60, at(20)).unwrap().unwrap();
    assert_eq!(hit.error_ms, Some(20.0));
    assert_eq!(local.events()[0].expected_frame, Some(0));
    assert_eq!(local.events()[0].actual_frame, Some(at(20)));
    assert_eq!(local.events()[0].grade, Grade::Perfect);
    assert_eq!(local.take.plan.as_ref().unwrap().notes()[0].start_us, 0);
}

#[test]
fn negative_shift_deadline_is_represented_without_moving_the_source() {
    let origin = at(3000);
    let placed = GameAttempt::place_edge(origin, -8000).unwrap();
    assert!(placed < origin);
    assert_eq!(placed, origin - 352);
    assert_eq!(GameAttempt::place_edge(0, -8000), Err(GameError::Clock));
    assert_eq!(GameAttempt::place_edge(origin, 0), Ok(origin));
}

#[test]
fn fixed_selected_game_does_not_require_unreachable_adaptive_tiers() {
    let source = song([(0, 60), (200, 60), (2000, 60)]);
    let session = || {
        Session::with_skill(
            &source,
            "expert",
            100,
            &measured_fixture(),
            &pianino_assist::fixed::Skill::record_layout(),
        )
        .unwrap()
    };
    let mut fixed =
        GameAttempt::prepare_fixed(session(), &projection(), 0, 3000, &AtomicBool::new(false))
            .unwrap_or_else(|error| panic!("selected fixed party was refused: {error:?}"));
    assert_eq!(fixed.advance(0, 0).unwrap(), 0..1);
    assert_eq!(fixed.session.assigned(), [true, true, false]);
    assert!(matches!(
        GameAttempt::prepare(session(), &projection(), 0, 3000, &AtomicBool::new(false)),
        Err(GameError::Preparation(game::Failure {
            issue: game::Issue::Conflict { .. },
            ..
        }))
    ));
}

#[test]
fn fixed_game_accepts_one_note_above_adaptive_limit_without_switching_adaptive() {
    let pitches = (36..=96)
        .filter(|&pitch| Skill::fingering(pitch).is_some_and(|key| !key.shift))
        .collect::<Vec<_>>();
    let count = game::MAX_NOTES + 1;
    let source = song((0..count).map(|index| (index as u64 * 100, pitches[index % pitches.len()])));
    let fresh = || {
        Session::with_skill(
            &source,
            "medium",
            100,
            &measured_fixture(),
            &pianino_assist::fixed::Skill::record_layout(),
        )
        .unwrap()
    };
    let mut fixed =
        GameAttempt::prepare_fixed(fresh(), &projection(), 0, 3000, &AtomicBool::new(false))
            .unwrap_or_else(|error| panic!("explicit fixed fallback was refused: {error:?}"));
    assert!(fixed.is_fixed());
    assert_eq!(fixed.prepared().notes().len(), count);
    fixed.advance(0, 0).unwrap();
    assert_eq!(fixed.committed_count(), fixed.prepared().phrases().len());
    assert!(fixed.total() > 0 && fixed.total() < count);
    assert!(matches!(
        GameAttempt::prepare(fresh(), &projection(), 0, 3000, &AtomicBool::new(false)),
        Err(GameError::Preparation(game::Failure { issue: game::Issue::TooManyNotes { actual, maximum }, .. }))
        if actual == count && maximum == 100_000
    ));
}
