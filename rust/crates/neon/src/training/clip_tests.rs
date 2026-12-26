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
fn adaptive_clip_keeps_calibration_even_when_virtual_layout_is_selected() {
    for layout in [keys::Mapping::Studio, keys::Mapping::Virtual] {
        let (mut training, mut chart, mut player, duration) = local_clip(false);
        training.layout = layout;
        training.skill = Some(virtual_skill());
        training.calibrate(125_000, 17);
        training
            .sync(&mut player, &mut chart, Phase::Finished, duration)
            .unwrap();
        assert_eq!(training.session.applied_timing(), Some((125.0, 17)));
    }
}
