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

fn feedback_clip() -> (Training, Chart, Player, u64) {
    let mut training = tests::fixture();
    let mut desk = Desk::new(&training.song, &training.session, false, false);
    desk.adjust(isize::MAX, true);
    training.desk = Some(desk);
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    let duration = training.start_clip(&mut chart, &mut player).unwrap();
    (training, chart, player, duration)
}

fn finish_clip_inputs(
    training: &mut Training,
    chart: &mut Chart,
    player: &mut Player,
    duration: u64,
    hits: usize,
) {
    let notes = chart
        .notes
        .iter()
        .filter(|note| note.voice == 0 && note.start < note.end)
        .take(hits)
        .map(|note| (note.pitch, note.start))
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), hits);
    for (pitch, frame) in notes {
        // The player fixture intentionally has no scheduled output worker.
        // Send real scoring edges at chart positions; production sync owns
        // natural completion, the result label and asynchronous history.
        training.session.advance(frame, frame + 2048).unwrap();
        training.press(player, pitch, frame).unwrap();
    }
    training
        .sync(player, chart, Phase::Finished, duration)
        .unwrap();
    assert_eq!(
        u64::from(training.session.score().results.perfect),
        hits as u64
    );
    assert_eq!(
        training.session.score().results.expected(),
        training.session.total() as u64
    );
    assert_eq!(training.session.events().len(), training.session.total());
    assert!(!training.active);
    training
        .review_candidate
        .as_ref()
        .unwrap()
        .validate()
        .unwrap();
}

#[test]
fn completed_clip_fact_reaches_the_existing_result_and_saved_history_without_ranking() {
    use crate::session::attempts::{
        Journal,
        catalog::{Catalog, Section},
    };
    use std::sync::atomic::AtomicBool;

    let root = std::env::temp_dir().join(format!(
        "pianino-clip-feedback-{}-{}",
        std::process::id(),
        crate::session::attempts::clock()
    ));
    let (mut training, mut chart, mut player, _) = feedback_clip();
    training.journal = Some(Journal::open(root.clone(), || {}).unwrap());
    let total = training.session.total();
    assert_eq!(total, 4);
    let original = training
        .desk
        .as_ref()
        .unwrap()
        .backup
        .as_ref()
        .unwrap()
        .score();
    let mask = training.session.assigned().to_vec();
    let mut full_score = None;
    for (speed, hits, fact) in [
        (70, 2, None),
        (70, 3, Some("На одну ноту больше. Уже 3 из 4")),
        (70, 4, Some("На одну ноту больше. Уже 4 из 4")),
        (85, 4, Some("Те же 4 из 4 уже на скорости 85%")),
    ] {
        training.desk.as_mut().unwrap().speed = speed;
        let duration = training.start_clip(&mut chart, &mut player).unwrap();
        finish_clip_inputs(&mut training, &mut chart, &mut player, duration, hits);
        assert_eq!(training.session.assigned(), mask);
        assert_eq!(training.session.message(), fact);
        if let Some(fact) = fact {
            let shown = training.status(
                &chart,
                keys::Mapping::Studio,
                Phase::Finished,
                duration,
                false,
            );
            assert!(
                shown.contains(fact),
                "completed fact must survive the ladder's result label: {shown}"
            );
        }
        assert!(training.desk.as_ref().unwrap().ladder.next.is_none());
        if hits == total {
            if let Some(previous) = full_score {
                assert_eq!(training.session.score(), previous);
            }
            full_score = Some(training.session.score());
        }
    }
    // Stop records only the new partial take, never the preceding success.
    let _ = training.start_clip(&mut chart, &mut player).unwrap();
    let first = *chart
        .notes
        .iter()
        .find(|note| note.voice == 0 && note.start < note.end)
        .unwrap();
    training
        .session
        .advance(first.start, first.start + 2048)
        .unwrap();
    training
        .press(&mut player, first.pitch, first.start)
        .unwrap();
    training.cancel(&mut player);
    assert_eq!(training.session.message(), None);
    training.leave_clip(&mut chart, &mut player).unwrap();
    assert_eq!(training.session.score(), original);
    training.journal.take().unwrap().close();

    let saved = Catalog::read(&root, &AtomicBool::new(false)).unwrap();
    assert_eq!(saved.count(Section::Attempts), 5);
    assert_eq!(saved.count(Section::Records), 0);
    let stopped = saved.selection(Section::Attempts, 0).unwrap().information;
    assert!(stopped.contains("Прервано"));
    assert!(!stopped.contains("Те же") && !stopped.contains("На одну ноту"));
    let faster = saved.selection(Section::Attempts, 1).unwrap().information;
    assert!(faster.contains("Итог: Те же 4 из 4 уже на скорости 85%"));
    let gain = saved.selection(Section::Attempts, 3).unwrap().information;
    assert!(gain.contains("Итог: На одну ноту больше. Уже 3 из 4"));
    assert!(!root.join("Records").exists());
    assert!(
        !root.join("AttemptReviews").exists(),
        "detailed events still require explicit Save"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn quiet_clip_keeps_real_counts_without_announcing_a_hidden_improvement() {
    let (mut training, mut chart, mut player, duration) = feedback_clip();
    finish_clip_inputs(&mut training, &mut chart, &mut player, duration, 2);
    training.hints = false;
    training.session.set_hints(false);
    let duration = training.start_clip(&mut chart, &mut player).unwrap();
    finish_clip_inputs(&mut training, &mut chart, &mut player, duration, 3);
    assert_eq!(training.session.message(), None);
    let shown = training.status(
        &chart,
        keys::Mapping::Studio,
        Phase::Finished,
        duration,
        false,
    );
    assert!(shown.contains("3 из 4"));
    assert!(!shown.contains("На одну ноту больше"));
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

fn restored_detail_after_retry(interrupted: bool) {
    use crate::session::attempt_review::Receipt;
    use pianino_midi::project_file::sha256;

    let mut training = tests::fixture();
    // The full player includes its 600 ms release. The shorter shared fixture
    // is sufficient for partial input, but ends before adaptive phrase grace.
    training.length += u64::from(pianino_preview::RATE) * 3 / 5;
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    let source_duration = training.apply(&mut chart, &mut player).unwrap();
    training.active = true;
    training
        .sync(&mut player, &mut chart, Phase::Finished, source_duration)
        .unwrap();
    let original = training.review_candidate.as_ref().unwrap().clone();
    let bytes = original.encode().unwrap();
    let receipt = Receipt {
        id: original.id,
        digest: sha256(&bytes),
        bytes: bytes.len() as u64,
    };
    // Attachment itself does not read or write. A real saved receipt must
    // remain an acknowledgement, rather than re-enabling duplicate Save.
    training.reviews.attach(
        Some(std::env::temp_dir().join("pianino-local-review-state-only")),
        true,
    );
    training.reviews.saved = Some(receipt.clone());
    training.reviews.status = "Разбор сохранён".into();
    assert!(!training.review_enabled(reviews::SAVE));
    let score = training.session.score();
    let events = training.session.events().to_vec();
    training.desk = Some(Desk::new(&training.song, &training.session, true, true));
    let duration = training.start_clip(&mut chart, &mut player).unwrap();
    if interrupted {
        training.session.advance(0, 2048).unwrap();
        training.session.press(84, 0).unwrap();
        training.cancel(&mut player);
    } else {
        training
            .sync(&mut player, &mut chart, Phase::Finished, duration)
            .unwrap();
    }
    let exercise = training.review_candidate.as_ref().unwrap();
    assert_ne!(exercise.id, original.id);
    assert_ne!(exercise.snapshot.plan.mode, original.snapshot.plan.mode);
    assert_eq!(
        exercise.snapshot.outcome,
        if interrupted {
            ReviewOutcome::Interrupted
        } else {
            ReviewOutcome::Completed
        }
    );
    assert!(training.review_enabled(reviews::SAVE));

    training.leave_clip(&mut chart, &mut player).unwrap();
    assert_eq!(training.review_candidate.as_ref().unwrap(), &original);
    assert_eq!(
        training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap(),
        bytes
    );
    assert_eq!(training.reviews.saved, Some(receipt));
    assert_eq!(training.reviews.status, "Разбор сохранён");
    assert!(!training.review_enabled(reviews::SAVE));
    assert_eq!(training.session.score(), score);
    assert_eq!(training.session.events(), events);
    let desk = training.desk.as_ref().unwrap();
    assert!(desk.backup.is_none());
    assert!(desk.page == Page::Review);
}

#[test]
fn completed_local_retry_restores_the_original_saved_detail_acknowledgement() {
    restored_detail_after_retry(false);
}

#[test]
fn stopped_local_retry_restores_the_original_saved_detail_acknowledgement() {
    restored_detail_after_retry(true);
}

#[test]
fn pending_review_save_refuses_fragment_start_without_replacing_the_source_take() {
    let mut training = tests::fixture();
    let root = std::env::temp_dir().join(format!(
        "pianino-clip-pending-save-{}-{}",
        std::process::id(),
        crate::session::attempts::clock()
    ));
    training.reviews.attach(Some(root.clone()), true);
    let detail = tests::partial();
    training.review_candidate = Some(detail.clone());
    training.reviews.save(detail.clone());
    assert!(training.reviews.busy());
    training.desk = Some(Desk::new(&training.song, &training.session, false, false));
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    let before = (
        player.read(),
        training.session.score(),
        training.session.events().to_vec(),
    );
    assert!(training.start_clip(&mut chart, &mut player).is_err());
    assert_eq!(
        (
            player.read(),
            training.session.score(),
            training.session.events().to_vec()
        ),
        before
    );
    assert!(!training.active);
    assert!(training.desk.as_ref().unwrap().backup.is_none());
    assert_eq!(training.review_candidate.as_ref(), Some(&detail));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !training.reviews.poll() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(
        training.reviews.saved.as_ref().map(|receipt| receipt.id),
        Some(detail.id)
    );
    assert!(
        !training.active,
        "save completion must not start the refused exercise"
    );
    std::fs::remove_dir_all(root).unwrap();
}
