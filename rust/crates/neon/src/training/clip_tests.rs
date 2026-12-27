//! Exercise the real Session/Player admission boundary without an output device.
use super::*;

fn virtual_skill() -> pianino_assist::fixed::Skill {
    pianino_assist::fixed::Skill::decode(
        br#"{
            "Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
            "TestedUtc":"2026-12-16T01:00:00.1234567Z","NotesPerSecond":3,
            "RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,
            "TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":20,
            "Total":24,"Wrong":2,"VerifiedChords":[]
        }"#,
    )
    .unwrap()
}

#[test]
fn inline_problem_range_and_clip_review_restore_the_exact_completed_source() {
    use crate::desk::review::{Exercise, Navigation};
    let project = tests::fixture_project();
    let mut training = tests::fixture();
    let terminal = training.length + pianino_preview::RELEASE;
    training.session.advance(terminal, terminal).unwrap();
    training.session.finish().unwrap();
    let original = (
        training.session.take_identity(),
        training.session.score(),
        training.session.events().to_vec(),
        training.session.assigned().to_vec(),
        training.reviews.owner,
        training.review_context(),
    );
    let mut desk = Desk::new(&training.song, &training.session, true, false);
    desk.prepare_review(&project, &training.song, &training.session)
        .unwrap();
    assert!(desk.navigate_review(&project, &training.session, Navigation::Problem(1)));
    let range = desk
        .review_exercise(&project, &training.session, Exercise::Problem)
        .unwrap();
    desk.select_fragment(range.clone()).unwrap();
    desk.page = Page::Setup;
    training.desk = Some(desk);
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    let phase = player.read().0;
    assert_eq!(training.session.take_identity(), original.0);
    assert_eq!(training.session.score(), original.1);
    let duration = training.start_clip(&mut chart, &mut player).unwrap();
    assert_eq!(player.read().0, phase);
    let terminal = duration + pianino_preview::RELEASE;
    training.session.advance(terminal, terminal).unwrap();
    training.session.finish().unwrap();
    let desk = training.desk.as_mut().unwrap();
    desk.prepare_review(&project, &training.song, &training.session)
        .unwrap();
    assert_eq!(
        desk.review_range(&project, &training.session),
        Some(range.clone())
    );
    assert!(
        desk.problems
            .iter()
            .all(|p| p.start >= range.start && p.end <= range.end)
    );
    training.leave_clip(&mut chart, &mut player).unwrap();
    assert_eq!(
        (
            training.session.take_identity(),
            training.session.score(),
            training.session.events().to_vec(),
            training.session.assigned().to_vec(),
            training.reviews.owner,
            training.review_context()
        ),
        original
    );
    assert_eq!(player.read().0, phase);
    let desk = training.desk.as_mut().unwrap();
    assert!(desk.review_matches(&project, &training.session));
    assert_eq!(desk.problems, training.session.review(&training.song));
    desk.prepare_review(&project, &training.song, &training.session)
        .unwrap();
    assert_eq!(
        desk.review_range(&project, &training.session),
        Some(range.clone())
    );
    assert!(desk.review_selected(&project, &training.session, Navigation::Problem(1)));
    assert_eq!(desk.range(), range);
}

#[test]
fn review_return_keeps_the_source_note_across_completed_and_cancelled_repeats() {
    use crate::desk::review::{Exercise, Navigation};
    let project = tests::fixture_project();
    let reopened = pianino_midi::Project::new(project.bytes()).unwrap();
    let mut training = tests::fixture();
    let terminal = training.length + pianino_preview::RELEASE;
    training.session.advance(terminal, terminal).unwrap();
    training.session.finish().unwrap();
    let source = (
        training.session.take_identity(),
        training.session.score(),
        training.session.events().to_vec(),
    );
    let mut desk = Desk::new(&training.song, &training.session, true, false);
    desk.prepare_review(&project, &training.song, &training.session)
        .unwrap();
    assert!(desk.navigate_review(&project, &training.session, Navigation::Problem(0)));
    assert!(desk.navigate_review(&project, &training.session, Navigation::LastNote));
    let cursor = desk.review_cursor;
    assert!(cursor > 0);
    let event = desk.review_events(&project, &training.session)[cursor];
    let range = desk
        .review_exercise(&project, &training.session, Exercise::Problem)
        .unwrap();
    desk.select_fragment(range.clone()).unwrap();
    training.desk = Some(desk);
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    for complete in [true, false, true] {
        let duration = training.start_clip(&mut chart, &mut player).unwrap();
        let desk = training.desk.as_ref().unwrap();
        assert!(desk.has_parent_review(&project));
        assert!(!desk.has_parent_review(&reopened));
        if complete {
            let end = duration + pianino_preview::RELEASE;
            training.session.advance(end, end).unwrap();
            training.session.finish().unwrap();
            training.active = false;
            let desk = training.desk.as_mut().unwrap();
            desk.prepare_review(&project, &training.song, &training.session)
                .unwrap();
            // The repeat has an independent cursor and set of ranked places.
            desk.navigate_review(&project, &training.session, Navigation::All);
            desk.navigate_review(&project, &training.session, Navigation::FirstNote);
        } else {
            training.cancel(&mut player);
        }
        let review_visit = (training.reviews.owner, training.reviews.revision);
        training.leave_clip(&mut chart, &mut player).unwrap();
        assert_eq!(training.reviews.owner, review_visit.0);
        assert_ne!(training.reviews.revision, review_visit.1);
        let restored_revision = training.reviews.revision;
        assert!(training.leave_clip(&mut chart, &mut player).is_err());
        assert_eq!(training.reviews.revision, restored_revision);
        assert_eq!(
            (
                training.session.take_identity(),
                training.session.score(),
                training.session.events().to_vec()
            ),
            source
        );
        let desk = training.desk.as_mut().unwrap();
        assert!(!desk.has_parent_review(&project));
        assert!(desk.review_matches(&project, &training.session));
        assert!(desk.review_selected(&project, &training.session, Navigation::Problem(0)));
        assert_eq!(desk.review_cursor, cursor);
        assert_eq!(
            desk.review_events(&project, &training.session)[cursor],
            event
        );
        assert_eq!(
            desk.review_range(&project, &training.session),
            Some(range.clone())
        );
        assert!(desk.review_events(&reopened, &training.session).is_empty());
        desk.select_fragment(range.clone()).unwrap();
    }
}

#[test]
fn review_return_refuses_a_replaced_parent_take_and_failed_preparation_keeps_its_cursor() {
    use crate::desk::{Part, review::Navigation};
    let project = tests::fixture_project();
    let mut training = tests::fixture();
    let terminal = training.length + pianino_preview::RELEASE;
    training.session.advance(terminal, terminal).unwrap();
    training.session.finish().unwrap();
    let mut desk = Desk::new(&training.song, &training.session, true, false);
    desk.prepare_review(&project, &training.song, &training.session)
        .unwrap();
    desk.navigate_review(&project, &training.session, Navigation::LastNote);
    let cursor = desk.review_cursor;
    let range = desk.range();
    desk.select_fragment(range).unwrap();
    desk.part = Part::Right;
    desk.right.fill(false);
    training.desk = Some(desk);
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    assert!(training.start_clip(&mut chart, &mut player).is_err());
    let desk = training.desk.as_mut().unwrap();
    assert!(desk.backup.is_none());
    assert!(!desk.has_parent_review(&project));
    assert!(desk.review_matches(&project, &training.session));
    assert_eq!(desk.review_cursor, cursor);
    desk.part = Part::Original;
    training.start_clip(&mut chart, &mut player).unwrap();
    let desk = training.desk.as_mut().unwrap();
    assert!(desk.has_parent_review(&project));
    desk.backup.as_mut().unwrap().restart(70).unwrap();
    assert!(!desk.has_parent_review(&project));
    training.cancel(&mut player);
    training.leave_clip(&mut chart, &mut player).unwrap();
    let desk = training.desk.as_ref().unwrap();
    assert!(!desk.has_parent_review(&project));
    assert!(!desk.review_matches(&project, &training.session));
}

#[test]
fn review_repeat_keeps_the_played_hand_mask_after_restoring_its_parent() {
    use crate::desk::{Part, review::Exercise};
    let project = tests::fixture_project();
    let mut training = tests::fixture();
    let terminal = training.length + pianino_preview::RELEASE;
    training.session.advance(terminal, terminal).unwrap();
    training.session.finish().unwrap();
    let source = (
        training.session.take_identity(),
        training.session.assigned().to_vec(),
        training.session.events().to_vec(),
        training.session.score(),
    );
    let mut desk = Desk::new(&training.song, &training.session, true, false);
    desk.part = Part::Left;
    desk.speed = 70;
    desk.count = true;
    training.desk = Some(desk);
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(training.length, source.1.clone());
    let duration = training.start_clip(&mut chart, &mut player).unwrap();
    training
        .sync(&mut player, &mut chart, Phase::Finished, duration)
        .unwrap();
    let assigned = training.session.assigned().to_vec();
    assert_ne!(assigned, source.1);
    assert!(assigned.iter().any(|&human| human));
    let desk = training.desk.as_mut().unwrap();
    desk.prepare_review(&project, &training.song, &training.session)
        .unwrap();
    let range = desk
        .review_exercise(&project, &training.session, Exercise::WholeTake)
        .unwrap();
    let speed = training.session.speed();
    let count = player.rehearse;
    training.leave_clip(&mut chart, &mut player).unwrap();
    let desk = training.desk.as_mut().unwrap();
    desk.select_review_fragment(range, assigned.clone(), speed, count)
        .unwrap();
    assert_eq!(desk.part, Part::Original);
    assert_eq!(desk.speed, 70);
    assert!(desk.count && desk.target.is_none());
    assert_eq!(
        (
            training.session.take_identity(),
            training.session.assigned().to_vec(),
            training.session.events().to_vec(),
            training.session.score(),
        ),
        source
    );
    training.start_clip(&mut chart, &mut player).unwrap();
    assert_eq!(training.session.assigned(), assigned);
    assert_eq!(training.session.speed(), speed);
    assert!(player.rehearse);
    assert_eq!(training.session.score().points, 0);
    assert!(training.session.events().is_empty());
}

fn local_clip(virtual_keys: bool) -> (Training, Chart, Player, u64) {
    let mut training = tests::fixture();
    if virtual_keys {
        training.skill = Some(virtual_skill());
        training.fixed(keys::Mapping::Virtual, 100).unwrap();
    }
    training.desk = Some(Desk::new(&training.song, &training.session, false, false));
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    let duration = training.start_clip(&mut chart, &mut player).unwrap();
    (training, chart, player, duration)
}

#[test]
fn fragment_selection_and_return_preserve_the_scored_source_take() {
    for finished in [false, true] {
        let mut training = tests::fixture();
        training.session.stage_timing(-12_345, 7).unwrap();
        let index = training
            .session
            .assigned()
            .iter()
            .position(|&human| human)
            .unwrap();
        let at = training.original[index].0;
        training.session.advance(at, at + 2048).unwrap();
        training
            .session
            .press(training.song.notes[index].pitch, at)
            .unwrap();
        if finished {
            // A full take finishes after the preview's release tail, once
            // the last attack's calibrated scoring deadline has expired.
            let terminal = training.length + pianino_preview::RELEASE;
            training.session.advance(terminal, terminal).unwrap();
            training.session.finish().unwrap();
        }
        let identity = training.session.take_identity();
        let score = training.session.score();
        let events = training.session.events().to_vec();
        let assigned = training.session.assigned().to_vec();
        let timing = training.session.applied_timing();
        assert_eq!(timing, Some((-12.345, 7)));
        assert!(score.results.hits() > 0 && !events.is_empty());
        let owner = training.reviews.owner;
        let context = training.review_context();
        let source_notes = training.original.clone();
        let range = source_notes[2].0..source_notes[5].1;
        let mut player = crate::runtime::training_player_fixture(training.length, assigned.clone());
        let mut chart = Chart::new(&training.song);
        let phase = player.read().0;
        let mut desk = Desk::new(&training.song, &training.session, finished, true);
        desk.select_fragment(range.clone()).unwrap();
        training.desk = Some(desk);

        assert_eq!(training.session.take_identity(), identity);
        assert_eq!(training.session.events(), events);
        assert_eq!(training.session.score(), score);
        assert_eq!(player.read().0, phase);
        assert!(training.desk.as_ref().unwrap().backup.is_none());

        training.start_clip(&mut chart, &mut player).unwrap();
        assert_eq!(training.desk.as_ref().unwrap().range(), range);
        assert_ne!(training.session.take_identity(), identity);
        assert_eq!(player.read().0, phase);
        training.leave_clip(&mut chart, &mut player).unwrap();
        assert_eq!(training.session.take_identity(), identity);
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert_eq!(training.session.assigned(), assigned);
        assert_eq!(training.session.applied_timing(), timing);
        assert_eq!(training.reviews.owner, owner);
        assert_eq!(training.review_context(), context);
        assert_eq!(training.original, source_notes);
        assert_eq!(training.desk.as_ref().unwrap().range(), range);
        assert_eq!(training.restored, finished);
        assert_eq!(player.read().0, phase);
    }
}

#[test]
fn exercise_note_hand_edit_is_applied_only_to_the_clip_and_retains_the_scored_source() {
    let mut training = tests::fixture();
    let index = training
        .session
        .assigned()
        .iter()
        .position(|&human| human)
        .unwrap();
    let at = training.original[index].0;
    training.session.advance(at, at + 2048).unwrap();
    training
        .session
        .press(training.song.notes[index].pitch, at)
        .unwrap();
    let identity = training.session.take_identity();
    let score = training.session.score();
    let events = training.session.events().to_vec();
    let assigned = training.session.assigned().to_vec();
    let owner = training.reviews.owner;
    let context = training.review_context();
    let mut desk = Desk::new(&training.song, &training.session, false, false);
    let range = training.original[2].0..training.original[5].1;
    desk.select_fragment(range.clone()).unwrap();
    desk.part = crate::desk::Part::Right;
    desk.move_note(&training.original, true);
    desk.flip_selected_note(&training.song, &training.original)
        .unwrap();
    let right = desk.right.clone();
    let expected = (0..assigned.len())
        .map(|i| (2..6).contains(&i) && desk.human(&training.session, i))
        .collect::<Vec<_>>();
    training.desk = Some(desk);
    assert_eq!(training.session.take_identity(), identity);
    assert_eq!(training.session.assigned(), assigned);
    assert_eq!(training.session.score(), score);
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(training.length, assigned.clone());
    let phase = player.read().0;
    training.start_clip(&mut chart, &mut player).unwrap();
    assert_ne!(training.session.take_identity(), identity);
    assert_eq!(training.session.assigned(), expected);
    assert_eq!(player.read().0, phase);
    assert!(
        training
            .desk
            .as_mut()
            .unwrap()
            .flip_selected_note(&training.song, &training.original)
            .is_err()
    );
    training.leave_clip(&mut chart, &mut player).unwrap();
    assert_eq!(training.session.take_identity(), identity);
    assert_eq!(training.session.score(), score);
    assert_eq!(training.session.events(), events);
    assert_eq!(training.session.assigned(), assigned);
    assert_eq!(training.reviews.owner, owner);
    assert_eq!(training.review_context(), context);
    let desk = training.desk.as_ref().unwrap();
    assert_eq!(desk.range(), range);
    assert_eq!(desk.right, right);
    assert_eq!(player.read().0, phase);
}

fn refusal_preserves_take(virtual_keys: bool) {
    let (mut training, mut chart, mut player, _) = local_clip(virtual_keys);
    training
        .session
        .stage_exercise_timing(-12.3456789, 7)
        .unwrap();
    let index = training
        .session
        .assigned()
        .iter()
        .position(|&human| human)
        .unwrap();
    let at = chart.notes[index].start;
    training.session.advance(at, at + 2048).unwrap();
    training
        .session
        .press(chart.notes[index].pitch, at)
        .unwrap();
    let score = training.session.score();
    let events = training.session.events().to_vec();
    let assigned = training.session.assigned().to_vec();
    let timing = training.session.applied_timing();
    let summary = training.attempt_binding.clone();
    let detail = training.review_binding.as_ref().map(ReviewBinding::context);
    assert!(!events.is_empty());
    assert!(score.results.hits() > 0);
    player.action(0);
    assert_eq!(player.read().0, Phase::Opening);
    training.desk.as_mut().unwrap().speed = 70;

    assert!(training.start_clip(&mut chart, &mut player).is_err());

    assert_eq!(training.session.score(), score);
    assert_eq!(training.session.events(), events);
    assert_eq!(training.session.assigned(), assigned);
    assert_eq!(training.session.applied_timing(), timing);
    assert_eq!(training.session.speed(), 100);
    assert_eq!(training.attempt_binding, summary);
    assert_eq!(
        training.review_binding.as_ref().map(ReviewBinding::context),
        detail
    );
    assert_eq!(player.read().0, Phase::Opening);
    assert!(training.desk.as_ref().unwrap().backup.is_some());

    player.action(2);
    training.start_clip(&mut chart, &mut player).unwrap();
    assert_eq!(training.session.speed(), 70);
    assert_eq!(training.session.score(), Default::default());
    assert!(training.session.events().is_empty());
    assert_eq!(training.session.applied_timing(), None);
}

#[test]
fn refused_studio_clip_restart_retains_score_events_timing_and_bindings() {
    refusal_preserves_take(false);
}

#[test]
fn refused_virtual_clip_restart_retains_score_events_timing_and_bindings() {
    refusal_preserves_take(true);
}

#[test]
fn ordinary_virtual_clip_keeps_fractional_skill_timing_on_every_pass() {
    let (mut training, mut chart, mut player, duration) = local_clip(true);
    training.calibrate(125_000, 17);
    training
        .sync(&mut player, &mut chart, Phase::Finished, duration)
        .unwrap();
    assert_eq!(training.session.applied_timing(), Some((-12.3456789, 0)));
    assert!(!training.session.fixed_song());

    training.desk.as_mut().unwrap().speed = 70;
    let duration = training.start_clip(&mut chart, &mut player).unwrap();
    training
        .sync(&mut player, &mut chart, Phase::Finished, duration)
        .unwrap();
    assert_eq!(training.session.applied_timing(), Some((-12.3456789, 0)));
    assert_eq!(training.session.speed(), 70);
}

#[test]
fn measured_adaptive_clip_keeps_selected_fractional_timing_on_every_pass() {
    let mut training = tests::fixture();
    training.skill = Some(virtual_skill());
    training.adaptive(keys::Mapping::Virtual, 100).unwrap();
    assert!(training.session.has_measured_skill());
    assert!(!training.session.fixed_song());
    training.desk = Some(Desk::new(&training.song, &training.session, false, false));
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    training.calibrate(125_000, 17);
    for speed in [100, 70] {
        training.desk.as_mut().unwrap().speed = speed;
        let duration = training.start_clip(&mut chart, &mut player).unwrap();
        training
            .sync(&mut player, &mut chart, Phase::Finished, duration)
            .unwrap();
        assert_eq!(training.session.applied_timing(), Some((-12.3456789, 0)));
        assert!(!training.session.fixed_song());
        assert_eq!(training.session.speed(), speed);
    }
}

#[test]
fn selecting_next_skill_after_first_frame_keeps_frozen_adaptive_calibration() {
    for layout in [keys::Mapping::Studio, keys::Mapping::Virtual] {
        let (mut training, mut chart, mut player, duration) = local_clip(false);
        training.calibrate(125_000, 17);
        training.session.stage_timing(125_000, 17).unwrap();
        training.session.advance(0, 2048).unwrap();
        training.layout = layout;
        training.skill = Some(virtual_skill());
        training
            .sync(&mut player, &mut chart, Phase::Finished, duration)
            .unwrap();
        assert_eq!(training.session.applied_timing(), Some((125.0, 17)));
    }
}

#[test]
fn changed_measured_profile_refuses_clip_and_apply_without_mutating_the_take() {
    for change in 0..5 {
        let mut training = tests::fixture();
        if change < 3 {
            training.skill = Some(virtual_skill());
            training.adaptive(keys::Mapping::Virtual, 100).unwrap();
        }
        training.desk = Some(Desk::new(&training.song, &training.session, false, false));
        let mut chart = Chart::new(&training.song);
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        match change {
            0 => {
                training.skill =
                    Some(pianino_assist::fixed::Skill::decode(&profile::fixture(31.125)).unwrap())
            }
            1 => training.skill = None,
            2 => training.layout = keys::Mapping::Studio,
            3 => {
                training.layout = keys::Mapping::Virtual;
                training.skill = Some(virtual_skill());
            }
            _ => {
                // A syntactically valid measurement may name a physically
                // unavailable Shift chord. It must not turn into the preset.
                let raw = String::from_utf8(profile::fixture(31.125))
                    .unwrap()
                    .replace("\"ChordKeys\":1", "\"ChordKeys\":2")
                    .replace("\"VerifiedChords\":[]", "\"VerifiedChords\":[\"1:51,84\"]");
                let skill = pianino_assist::fixed::Skill::decode(raw.as_bytes()).unwrap();
                assert!(skill.is_measured());
                assert!(!skill.compatible_layout(&keys::Mapping::Virtual.record_keys()));
                training.layout = keys::Mapping::Virtual;
                training.skill = Some(skill);
            }
        }
        let assigned = training.session.assigned().to_vec();
        let score = training.session.score();
        let chart_before: Vec<_> = chart
            .notes
            .iter()
            .map(|n| (n.start, n.end, n.voice))
            .collect();
        let phase = player.read().0;
        assert!(training.start_clip(&mut chart, &mut player).is_err());
        assert!(training.apply(&mut chart, &mut player).is_err());
        assert_eq!(training.session.assigned(), assigned);
        assert_eq!(training.session.score(), score);
        assert!(training.session.events().is_empty());
        assert_eq!(training.session.applied_timing(), None);
        assert_eq!(player.read().0, phase);
        assert!(training.desk.as_ref().unwrap().backup.is_none());
        assert_eq!(
            chart
                .notes
                .iter()
                .map(|n| (n.start, n.end, n.voice))
                .collect::<Vec<_>>(),
            chart_before,
        );
    }
}

#[test]
fn measured_profile_change_before_first_frame_never_scores_with_another_binding() {
    for change in 0..3 {
        let (mut training, mut chart, mut player, duration) = local_clip(true);
        let binding = training.attempt_binding.clone();
        let review = training.review_binding.as_ref().map(ReviewBinding::context);
        let assigned = training.session.assigned().to_vec();
        match change {
            0 => {
                training.skill =
                    Some(pianino_assist::fixed::Skill::decode(&profile::fixture(31.125)).unwrap())
            }
            1 => training.skill = None,
            _ => training.layout = keys::Mapping::Studio,
        }
        assert!(
            training
                .sync(&mut player, &mut chart, Phase::Finished, duration)
                .is_err()
        );
        assert!(training.session.events().is_empty());
        assert_eq!(training.session.score(), Default::default());
        assert_eq!(training.session.applied_timing(), None);
        assert_eq!(training.session.assigned(), assigned);
        assert_eq!(training.attempt_binding, binding);
        assert_eq!(
            training.review_binding.as_ref().map(ReviewBinding::context),
            review
        );
        assert!(training.desk.as_ref().unwrap().backup.is_some());
    }
}
