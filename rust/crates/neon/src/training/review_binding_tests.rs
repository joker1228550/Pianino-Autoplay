use super::*;
use crate::session::attempt_review::Receipt;
use pianino_midi::{Project, project_file};

fn started(timing: (i64, u64)) -> (Training, Project, ReviewContext) {
    let project = tests::fixture_project();
    let mut training = tests::fixture();
    training.calibrate(timing.0, timing.1);
    let mut chart = Chart::new(&training.song);
    training.reset_chart(&mut chart, 0..training.length);
    let context = training.review_context();
    training.session.stage_timing(timing.0, timing.1).unwrap();
    training.session.advance(0, 2048).unwrap();
    training.session.press(84, 0).unwrap();
    (training, project, context)
}

fn show_captured(training: &mut Training) {
    let detail = training.review_candidate.as_ref().unwrap().clone();
    let raw = detail.encode().unwrap();
    let receipt = Receipt {
        id: detail.id,
        digest: project_file::sha256(&raw),
        bytes: raw.len() as u64,
    };
    training.reviews.problems = detail.snapshot.problems().unwrap();
    assert!(!training.reviews.problems.is_empty());
    training.reviews.detail = Some((receipt, Box::new(detail)));
    training.reviews.view = reviews::View::Detail;
}

#[test]
fn review_details_keep_the_scored_context_after_live_profile_changes() {
    let (mut training, _, context) = started((-125, 7));
    let events = training.session.events().to_vec();
    training.source[0] ^= 1;
    training.review_project.as_mut().unwrap()[0] ^= 1;
    training.layout = keys::Mapping::Virtual;
    training.skill = Some(pianino_assist::fixed::Skill::default());
    training.calibrate(48_000, 8);
    training.record_attempt(false);
    let detail = training.review_candidate.as_ref().unwrap();
    detail.validate().unwrap();
    assert_eq!(detail.snapshot.events, events);
    assert_eq!(detail.snapshot.plan.offset_ms, -0.125);
    assert_eq!(detail.snapshot.plan.timing_identity, 7);
    assert_eq!(
        detail.context, context,
        "review detail must retain the scored take context"
    );
}

#[test]
fn profile_changed_after_first_frame_cannot_authorize_saved_clip() {
    let (mut training, project, _) = started((-125, 7));
    training.calibrate(48_000, 8);
    training.record_attempt(false);
    show_captured(&mut training);
    assert!(training.reviews.enabled(reviews::REPEAT));
    assert!(
        !training.can_saved_clip(),
        "saved-clip admission must refuse a profile changed after scoring began"
    );
    assert!(training.prepare_saved_clip(&project, false).is_err());
}

#[test]
fn endpoint_rejection_before_first_frame_updates_only_unstarted_calibration() {
    let mut training = tests::fixture();
    training.calibrate(-125, 7);
    let mut chart = Chart::new(&training.song);
    training.reset_chart(&mut chart, 0..training.length);
    let selected = training.review_context();
    training.calibrate(0, 0);
    let accepted = training.review_context();
    assert_ne!(selected, accepted);
    training.session.stage_timing(0, 0).unwrap();
    training.session.advance(0, 2048).unwrap();
    training.session.press(84, 0).unwrap();
    training.calibrate(48_000, 8);
    training.record_attempt(false);
    let detail = training.review_candidate.as_ref().unwrap();
    assert_eq!(detail.snapshot.plan.offset_ms, 0.0);
    assert_eq!(detail.snapshot.plan.timing_identity, 0);
    assert_eq!(detail.context, accepted);
}

#[test]
fn abort_preserves_old_detail_and_restart_binds_the_next_profile() {
    let (mut training, _, original) = started((-125, 7));
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    training.active = true;
    training.calibrate(48_000, 8);
    training.cancel(&mut player);
    let old = training.review_candidate.as_ref().unwrap().clone();
    assert_eq!(old.context, original);
    assert_eq!(old.snapshot.outcome, ReviewOutcome::Interrupted);
    assert!(!training.active);
    assert!(training.session.events().is_empty());
    let old_raw = old.encode().unwrap();

    training.session.restart(100).unwrap();
    let mut chart = Chart::new(&training.song);
    training.apply(&mut chart, &mut player).unwrap();
    let next = training.review_context();
    assert_ne!(next, original);
    training.session.stage_timing(48_000, 8).unwrap();
    training.session.advance(0, 2048).unwrap();
    training.session.press(84, 0).unwrap();
    training.record_attempt(false);
    let detail = training.review_candidate.as_ref().unwrap();
    assert_eq!(detail.context, next);
    assert_eq!(detail.snapshot.plan.offset_ms, 48.0);
    assert_eq!(detail.snapshot.plan.timing_identity, 8);
    assert_eq!(old.encode().unwrap(), old_raw);
}

#[test]
fn returning_from_local_clip_restores_original_take_provenance() {
    let (mut training, _, original) = started((-125, 7));
    let original_summary_binding = training.attempt_binding.clone();
    training.record_attempt(false);
    let raw = training
        .review_candidate
        .as_ref()
        .unwrap()
        .encode()
        .unwrap();
    training.desk = Some(Desk::new(&training.song, &training.session, false, false));
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    training.start_clip(&mut chart, &mut player).unwrap();
    training.session.stage_timing(-125, 7).unwrap();
    training.session.advance(0, 2048).unwrap();
    training.calibrate(48_000, 8);
    training.cancel(&mut player);
    training.leave_clip(&mut chart, &mut player).unwrap();
    assert_eq!(training.attempt_binding, original_summary_binding);
    assert_eq!(
        training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap(),
        raw
    );
    training.record_attempt(false);
    assert_eq!(
        training.review_candidate.as_ref().unwrap().context,
        original
    );
}

#[test]
fn returning_from_saved_clip_restores_original_take_provenance() {
    let (mut training, project, original) = started((-125, 7));
    training.record_attempt(false);
    show_captured(&mut training);
    let raw = training
        .reviews
        .detail
        .as_ref()
        .unwrap()
        .1
        .encode()
        .unwrap();
    let prepared = training.prepare_saved_clip(&project, false).unwrap();
    let mut chart = Chart::new(&training.song);
    let (visit, _) = training
        .commit_saved_clip(prepared, &project, &mut chart)
        .unwrap();
    training.calibrate(48_000, 8);
    training.exit_saved_clip(visit, &project).unwrap();
    assert_eq!(
        training
            .reviews
            .detail
            .as_ref()
            .unwrap()
            .1
            .encode()
            .unwrap(),
        raw
    );
    training.record_attempt(false);
    assert_eq!(
        training.review_candidate.as_ref().unwrap().context,
        original
    );
    assert!(!training.can_saved_clip());
}

#[test]
fn a_project_bound_after_scoring_cannot_invent_a_missing_take_context() {
    let project = tests::fixture_project();
    let mut training = tests::fixture();
    training.review_project = None;
    let mut chart = Chart::new(&training.song);
    training.reset_chart(&mut chart, 0..training.length);
    training.session.advance(0, 2048).unwrap();
    training.session.press(84, 0).unwrap();
    training.bind_review_project(&project).unwrap();
    training.record_attempt(false);
    assert!(training.review_candidate.is_none());
}

#[test]
fn current_context_retains_the_original_serialized_input_layout() {
    let mut training = tests::fixture();
    training.layout = keys::Mapping::Virtual;
    training.calibrate(-125, 7);
    training.skill = Some(pianino_assist::fixed::Skill::default());
    // Retain the pre-change PNREVIEW1 input recipe as the compatibility oracle.
    // The take binding must not version or reinterpret previously saved hashes.
    let mut input = b"Pianino.AttemptInput.v1\0".to_vec();
    input.push(1);
    for key in keys::Mapping::Virtual.record_keys() {
        input.push(u8::from(key.is_some()));
        if let Some((code, modifier, position)) = key {
            input.extend(code.to_le_bytes());
            input.extend(modifier.to_le_bytes());
            input.extend(position.to_le_bytes());
        }
    }
    input.extend((-125i64).to_le_bytes());
    input.extend(7u64.to_le_bytes());
    input.push(1);
    let skill = training.skill.as_ref().unwrap().identity_bytes();
    input.extend((skill.len() as u32).to_le_bytes());
    input.extend(skill);
    assert_eq!(
        training.review_context(),
        ReviewContext {
            source_digest: training.source,
            project_digest: training.review_project.unwrap(),
            input_digest: project_file::sha256(&input),
        }
    );
}

#[test]
fn measured_local_repeat_binds_the_applied_skill_after_selection_changes() {
    let mut training = tests::fixture();
    training.skill =
        Some(pianino_assist::fixed::Skill::decode(&super::profile::fixture(0.0)).unwrap());
    training.restart(keys::Mapping::Virtual, 100).unwrap();
    let mut chart = Chart::new(&training.song);
    training.reset_chart(&mut chart, 0..training.length);
    let applied = training.review_context();
    let applied_input = training.attempt_binding.as_ref().unwrap().input;
    let identity = training.session.measured_skill().unwrap().identity_bytes();
    training.session.stage_skill(0.0).unwrap();
    training.session.advance(0, 2048).unwrap();
    training.session.press(84, 0).unwrap();
    training.record_attempt(false);
    let old_events = training.session.events().to_vec();
    training.desk = Some(Desk::new(&training.song, &training.session, false, false));
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    training.skill = None;
    assert_ne!(training.review_context(), applied);
    training.layout = keys::Mapping::Studio;
    assert!(training.start_clip(&mut chart, &mut player).is_err());
    assert_eq!(training.session.events(), old_events);
    training.layout = keys::Mapping::Virtual;
    let duration = training.start_clip(&mut chart, &mut player).unwrap();
    assert_eq!(
        training.session.measured_skill().unwrap().identity_bytes(),
        identity
    );
    assert_eq!(
        training.attempt_binding.as_ref().unwrap().input,
        applied_input
    );
    training
        .sync(&mut player, &mut chart, Phase::Finished, duration)
        .unwrap();
    let detail = training.review_candidate.as_ref().unwrap();
    assert_eq!(detail.context, applied);
    assert_eq!(
        detail.snapshot.plan.mode,
        pianino_preview::practice::ReviewMode::Fragment
    );
    assert!(!detail.context.matches(&training.review_context()));
    assert!(
        training.skill.is_none(),
        "selection for the next full take remains unchanged"
    );
}
