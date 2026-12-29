use super::*;
use crate::runtime::{Phase, Player, training_player_fixture};
use pianino_preview::practice::{ReviewOutcome, ReviewSnapshot};

fn completed(
    project: &Project,
    keyboard: keys::Mapping,
    fixed: bool,
    perfect: bool,
) -> (Training, Chart, Player) {
    let song = project.song();
    let mut chart = Chart::new(song);
    let length = song
        .tempo_map
        .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
        .unwrap()
        + u64::from(pianino_preview::RATE) * 3 / 5;
    let mut training = Options {
        level: "easy".into(),
        speed: 100,
        hints: true,
        fixed,
        keyboard,
        skill: None,
    }
    .prepare(song, &chart, length, project)
    .unwrap();
    training.source = pianino_midi::project_file::sha256(project.bytes());
    training.set_title("Full Assist admission fixture");
    let mut player = training_player_fixture(length, training.session.assigned().to_vec());
    let duration = training.apply(&mut chart, &mut player).unwrap();
    if perfect {
        // Actual human note-on observations enter the real rhythm scorer.
        // No grades, scores or future offers are supplied by the fixture.
        training.session.stage_timing(0, 0).unwrap();
        let plan = training.session.review_plan(song, (0., 0)).unwrap();
        for target in plan.targets.iter().filter(|target| target.human) {
            training
                .session
                .advance(target.start, target.start + 2048)
                .unwrap();
            training.session.press(target.pitch, target.start).unwrap();
        }
    }
    training.active = true;
    training
        .sync(&mut player, &mut chart, Phase::Finished, duration)
        .unwrap();
    assert!(
        training.completed_review_available(),
        "completed fixture: {} events, review status {}",
        training.session.events().len(),
        training.reviews.status
    );
    (training, chart, player)
}

#[derive(Debug, PartialEq)]
struct Retained {
    performance: ReviewSnapshot,
    detail: Vec<u8>,
    choice: Choice,
    layout: keys::Mapping,
    owner: u64,
    revision: u64,
    chart: Vec<(u64, u64, u8, u8, u8)>,
    channels: [bool; 16],
}

fn retained(training: &Training, chart: &Chart, project: &Project) -> Retained {
    Retained {
        performance: training
            .session
            .review_snapshot(project.song(), ReviewOutcome::Completed)
            .unwrap(),
        detail: training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap(),
        choice: Choice::current(training),
        layout: training.layout,
        owner: training.reviews.owner,
        revision: training.reviews.revision,
        chart: chart
            .notes
            .iter()
            .map(|n| (n.start, n.end, n.pitch, n.voice, n.velocity))
            .collect(),
        channels: chart.channels,
    }
}

#[test]
fn refused_full_take_restart_keeps_the_completed_score_events_and_review() {
    let project = super::tests::short_native_project();
    let song = project.song();
    let (mut training, mut chart, mut player) =
        completed(&project, keys::Mapping::Studio, false, false);
    let before = training
        .session
        .review_snapshot(song, ReviewOutcome::Completed)
        .unwrap();
    let detail = training
        .review_candidate
        .as_ref()
        .unwrap()
        .encode()
        .unwrap();
    assert!(!before.events.is_empty());

    // The output has begun opening since the UI's last idle observation.
    // Use the actual player admission, not an injected test-only error.
    player.action(0);
    assert_eq!(player.read().0, Phase::Opening);
    let result = training.prepare_full(
        keys::Mapping::Studio,
        Transition::Speed(70),
        &mut chart,
        &mut player,
    );
    assert!(result.is_err());
    assert_eq!(training.session.events(), before.events);
    assert_eq!(
        training
            .session
            .review_snapshot(song, ReviewOutcome::Completed)
            .unwrap(),
        before,
        "a rejected setup must not erase the last completed performance"
    );
    assert_eq!(
        training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap(),
        detail
    );
    assert!(training.completed_review_available());
}

#[test]
fn full_setup_admission_covers_both_modes_layouts_and_retry_without_autostart() {
    let project = super::tests::short_native_project();
    let original = project.bytes().to_vec();
    for keyboard in [keys::Mapping::Studio, keys::Mapping::Virtual] {
        for fixed in [false, true] {
            for request in [
                Transition::Play,
                Transition::SwitchMode,
                Transition::Speed(70),
            ] {
                for wrong_mask in [false, true] {
                    let (mut training, mut chart, mut player) =
                        completed(&project, keyboard, fixed, false);
                    let before = retained(&training, &chart, &project);
                    if wrong_mask {
                        player = training_player_fixture(training.length, vec![false]);
                    } else {
                        player.action(0);
                        assert_eq!(player.read().0, Phase::Opening);
                    }
                    let output_before = player.read();
                    assert!(
                        training
                            .prepare_full(keyboard, request, &mut chart, &mut player)
                            .is_err(),
                        "{keyboard:?}, fixed={fixed}, {request:?}, wrong mask={wrong_mask}"
                    );
                    assert_eq!(retained(&training, &chart, &project), before);
                    assert_eq!(player.read(), output_before);
                    assert!(training.completed_review_available());

                    // Explicit retry with an admitted idle output is the
                    // only point where the old live take may be replaced.
                    player = training_player_fixture(
                        training.length,
                        training.session.assigned().to_vec(),
                    );
                    let duration = training
                        .prepare_full(keyboard, request, &mut chart, &mut player)
                        .unwrap();
                    let expected_speed = if matches!(request, Transition::Speed(_)) {
                        70
                    } else {
                        100
                    };
                    let expected_fixed = if matches!(request, Transition::SwitchMode) {
                        !fixed
                    } else {
                        fixed
                    };
                    assert_eq!(
                        Choice::current(&training),
                        Choice {
                            level: Level::Easy,
                            fixed: expected_fixed,
                            speed: expected_speed,
                        }
                    );
                    assert_eq!(
                        duration,
                        pianino_preview::scaled_frame(training.length, expected_speed)
                    );
                    assert_eq!(player.read(), (Phase::Ready, 0));
                    assert_eq!(player.diagnostic_speed(), expected_speed);
                    assert!(training.session.events().is_empty());
                    assert!(training.review_candidate.is_none());
                    assert!(!training.active);
                    assert_eq!(project.bytes(), original);
                }
            }
        }
    }
}

#[test]
fn new_layout_and_profile_plans_keep_the_previous_take_until_output_admits() {
    let project = super::tests::short_native_project();
    for fixed in [false, true] {
        let (mut training, mut chart, mut player) =
            completed(&project, keys::Mapping::Studio, fixed, false);
        let before = retained(&training, &chart, &project);
        training.skill = Some(super::tests::measured_skill(3));
        // An incompatible layout rejects before touching the output owner.
        assert!(
            training
                .prepare_full(
                    keys::Mapping::Studio,
                    Transition::Play,
                    &mut chart,
                    &mut player,
                )
                .is_err()
        );
        assert_eq!(player.read().0, Phase::Ready);
        assert_eq!(retained(&training, &chart, &project), before);
        player.action(0);
        assert!(
            training
                .prepare_full(
                    keys::Mapping::Virtual,
                    Transition::Play,
                    &mut chart,
                    &mut player,
                )
                .is_err()
        );
        assert_eq!(retained(&training, &chart, &project), before);
        assert_eq!(player.read().0, Phase::Opening);
        player = training_player_fixture(training.length, training.session.assigned().to_vec());
        training
            .prepare_full(
                keys::Mapping::Virtual,
                Transition::Play,
                &mut chart,
                &mut player,
            )
            .unwrap();
        assert_eq!(training.layout, keys::Mapping::Virtual);
        assert_eq!(training.session.fixed_song(), fixed);
        assert_eq!(player.read().0, Phase::Ready);
        assert!(training.review_candidate.is_none());
        assert!(!training.active);
    }
}

#[test]
fn offered_level_survives_output_refusal_and_acceptance_stays_silent() {
    let project = Project::new(include_bytes!(
        "../../../../../fixtures/p09/assist-adaptive-exercise.mid"
    ))
    .unwrap();
    let (mut training, mut chart, mut player) =
        completed(&project, keys::Mapping::Studio, false, true);
    let offer = training
        .session
        .offer()
        .expect("actual strong phrases offer a new level");
    let next_total = training.session.offer_total();
    let before = retained(&training, &chart, &project);
    player.action(0);
    assert_eq!(player.read().0, Phase::Opening);
    assert!(
        training
            .prepare_full(
                keys::Mapping::Studio,
                Transition::Accept,
                &mut chart,
                &mut player,
            )
            .is_err()
    );
    assert_eq!(retained(&training, &chart, &project), before);
    assert_eq!(training.session.offer(), Some(offer));
    assert_eq!(training.session.offer_total(), next_total);
    player = training_player_fixture(training.length, training.session.assigned().to_vec());
    training
        .prepare_full(
            keys::Mapping::Studio,
            Transition::Accept,
            &mut chart,
            &mut player,
        )
        .unwrap();
    assert_eq!(training.session.ceiling(), offer);
    assert_eq!(training.session.speed(), 100);
    assert!(training.session.offer().is_none());
    assert!(training.session.events().is_empty());
    assert_eq!(player.read(), (Phase::Ready, 0));
    assert!(!training.active);
}
