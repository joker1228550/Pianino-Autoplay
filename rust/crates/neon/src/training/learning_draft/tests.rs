use super::*;
use crate::desk::{
    Part,
    review::{Exercise, Navigation},
};

fn prepared() -> (Project, Training) {
    let project = super::super::tests::fixture_project();
    let mut training = super::super::tests::fixture();
    let mut desk = Desk::new(&training.song, &training.session, false, false);
    desk.select_fragment(0..training.length).unwrap();
    desk.part = Part::Right;
    desk.right[1] = false;
    desk.cursor = 3;
    desk.speed = 70;
    desk.target = Some(100);
    desk.count = true;
    desk.ladder.passes = 2;
    desk.ladder.streak = 1;
    desk.ladder.message = "Локальный черновик".into();
    desk.ladder.next = Some(85);
    training.desk = Some(desk);
    (project, training)
}

#[test]
fn navigation_moves_the_full_draft_without_touching_the_source_or_starting_it() {
    let (project, mut training) = prepared();
    let source = (
        training.session.take_identity(),
        training.session.score(),
        training.session.events().to_vec(),
        training.session.assigned().to_vec(),
        training.session.speed(),
        training.reviews.owner,
        training.preparation_generation,
    );
    let desk = training.desk.as_ref().unwrap();
    let original_hands = desk.right.clone();
    let allocation = desk.right.as_ptr();
    let range = desk.range();
    let revision = training.reviews.revision;
    assert!(training.suspend_learning(&project));
    assert!(training.desk.is_none());
    assert!(
        training.panel().is_none(),
        "Studio cannot keep a hidden legacy lesson panel"
    );
    assert_ne!(training.reviews.revision, revision);
    let hidden_revision = training.reviews.revision;
    assert!(!training.suspend_learning(&project));
    assert_eq!(training.reviews.revision, hidden_revision);
    // Publishing another UIA scene must not invalidate this take's payload.
    training.reviews.advance();
    let hidden_revision = training.reviews.revision;
    assert!(training.resume_learning(&project));
    assert_ne!(training.reviews.revision, hidden_revision);
    let desk = training.desk.as_ref().unwrap();
    assert_eq!(desk.right, original_hands);
    assert_eq!(
        desk.right.as_ptr(),
        allocation,
        "move the draft, do not rebuild its hand map"
    );
    assert_eq!(desk.range(), range);
    assert_eq!(desk.cursor, 3);
    assert_eq!(desk.part, Part::Right);
    assert_eq!(
        (desk.speed, desk.target, desk.count, desk.old_count),
        (70, Some(100), true, false)
    );
    assert_eq!(
        (desk.ladder.passes, desk.ladder.streak, desk.ladder.next),
        (2, 1, Some(85))
    );
    assert_eq!(desk.ladder.message, "Локальный черновик");
    assert!(desk.page == Page::Setup);
    assert!(desk.backup.is_none());
    assert!(!training.active);
    assert_eq!(
        (
            training.session.take_identity(),
            training.session.score(),
            training.session.events().to_vec(),
            training.session.assigned().to_vec(),
            training.session.speed(),
            training.reviews.owner,
            training.preparation_generation,
        ),
        source
    );
    let revision = training.reviews.revision;
    assert!(!training.resume_learning(&project));
    assert_eq!(training.reviews.revision, revision);
}

#[test]
fn only_explicit_start_applies_the_returned_hand_map_tempo_and_count_in() {
    let (project, mut training) = prepared();
    let source = (
        training.session.take_identity(),
        training.session.assigned().to_vec(),
    );
    let expected: Vec<_> = (0..training.song.notes.len())
        .map(|i| training.desk.as_ref().unwrap().human(&training.session, i))
        .collect();
    assert_ne!(expected, source.1);
    assert!(training.suspend_learning(&project));
    assert!(training.resume_learning(&project));
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(training.length, source.1.clone());
    let phase = player.read().0;
    training.start_clip(&mut chart, &mut player).unwrap();
    assert_eq!(training.session.speed(), 70);
    assert_eq!(training.session.assigned(), expected);
    assert!(player.rehearse);
    assert_eq!(
        player.read().0,
        phase,
        "draft/clip preparation itself cannot launch output"
    );
    let backup = training.desk.as_ref().unwrap().backup.as_ref().unwrap();
    assert_eq!(backup.take_identity(), source.0);
    assert_eq!(backup.assigned(), source.1);
}

#[test]
fn equal_byte_reopen_and_document_edit_cannot_inherit_the_draft() {
    let (project, mut training) = prepared();
    let reopened = Project::new(project.bytes()).unwrap();
    assert!(training.suspend_learning(&project));
    assert!(!training.resume_learning(&reopened));
    assert!(
        !training.resume_learning(&project),
        "a rejected draft cannot resurrect later"
    );
    assert!(training.desk.is_none());

    let (mut project, mut training) = prepared();
    assert!(training.suspend_learning(&project));
    let id = project.id_at(0).unwrap();
    let mut edit = project.edit(id);
    edit.transpose = 1;
    assert!(project.set(&[(id, edit)]).unwrap());
    assert!(!training.resume_learning(&project));
    assert!(training.desk.is_none());
}

#[test]
fn restarted_take_changed_owner_and_full_preparation_retire_the_draft() {
    let (project, mut training) = prepared();
    assert!(training.suspend_learning(&project));
    training.session.restart(100).unwrap();
    assert!(!training.resume_learning(&project));

    let (project, mut training) = prepared();
    assert!(training.suspend_learning(&project));
    training.reviews = reviews::Panel::default();
    assert!(!training.resume_learning(&project));

    let (project, mut training) = prepared();
    let take = training.session.take_identity();
    assert!(training.suspend_learning(&project));
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    training.apply(&mut chart, &mut player).unwrap();
    assert_eq!(training.session.take_identity(), take);
    assert!(training.learning_draft.is_none());
    assert!(!training.resume_learning(&project));
}

#[test]
fn active_or_nested_exercise_requires_its_real_return_before_navigation() {
    let (project, mut training) = prepared();
    let revision = training.reviews.revision;
    training.active = true;
    assert!(!training.suspend_learning(&project));
    assert!(training.desk.is_some());
    assert_eq!(training.reviews.revision, revision);
    training.active = false;
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    training.start_clip(&mut chart, &mut player).unwrap();
    training.cancel(&mut player);
    let revision = training.reviews.revision;
    let source = training
        .desk
        .as_ref()
        .unwrap()
        .backup
        .as_ref()
        .unwrap()
        .take_identity();
    assert!(!training.suspend_learning(&project));
    assert_eq!(training.reviews.revision, revision);
    assert!(training.desk.as_ref().unwrap().backup.is_some());
    training.leave_clip(&mut chart, &mut player).unwrap();
    assert!(training.suspend_learning(&project));
    assert!(training.resume_learning(&project));
    assert_eq!(training.session.take_identity(), source);
}

#[test]
fn completed_and_stopped_repeat_navigation_preserves_the_parent_review_bookmark() {
    for complete in [true, false] {
        let (project, mut training) = prepared();
        let terminal = training.length + pianino_preview::RELEASE;
        training.session.advance(terminal, terminal).unwrap();
        training.session.finish().unwrap();
        let source = (
            training.session.take_identity(),
            training.session.score(),
            training.session.events().to_vec(),
        );
        let desk = training.desk.as_mut().unwrap();
        desk.prepare_review(&project, &training.song, &training.session)
            .unwrap();
        assert!(desk.navigate_review(&project, &training.session, Navigation::Problem(0)));
        assert!(desk.navigate_review(&project, &training.session, Navigation::LastNote));
        let cursor = desk.review_cursor;
        let range = desk
            .review_exercise(&project, &training.session, Exercise::Problem)
            .unwrap();
        assert!(cursor > 0);
        desk.select_fragment(range.clone()).unwrap();
        desk.part = Part::Original;
        let mut chart = Chart::new(&training.song);
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        let phase = player.read().0;
        let duration = training.start_clip(&mut chart, &mut player).unwrap();
        assert!(training.desk.as_ref().unwrap().has_parent_review(&project));
        if complete {
            let terminal = duration + pianino_preview::RELEASE;
            training.session.advance(terminal, terminal).unwrap();
            training.session.finish().unwrap();
            training.active = false;
            let desk = training.desk.as_mut().unwrap();
            desk.prepare_review(&project, &training.song, &training.session)
                .unwrap();
            desk.navigate_review(&project, &training.session, Navigation::All);
            desk.navigate_review(&project, &training.session, Navigation::FirstNote);
        } else {
            training.cancel(&mut player);
        }
        // This is Navigate's real order: resolve Return, then hide its source
        // review. Never move the repeat or reconstruct the scored Session.
        training.leave_clip(&mut chart, &mut player).unwrap();
        assert!(training.suspend_learning(&project));
        assert!(training.resume_learning(&project));
        let desk = training.desk.as_mut().unwrap();
        assert!(desk.page == Page::Review);
        assert!(desk.backup.is_none());
        assert!(desk.review_selected(&project, &training.session, Navigation::Problem(0)));
        assert_eq!(desk.review_cursor, cursor);
        assert_eq!(desk.cursor, cursor);
        assert_eq!(desk.range(), range);
        assert_eq!(
            (
                training.session.take_identity(),
                training.session.score(),
                training.session.events().to_vec()
            ),
            source
        );
        assert_eq!(player.read().0, phase);
        // The recovered review can explicitly repeat again with the same
        // parent bookmark. Navigation itself must not start that repeat.
        assert!(!training.active);
        desk.select_fragment(range).unwrap();
        training.start_clip(&mut chart, &mut player).unwrap();
        assert!(training.desk.as_ref().unwrap().has_parent_review(&project));
        training.cancel(&mut player);
        training.leave_clip(&mut chart, &mut player).unwrap();
        assert_eq!(training.desk.as_ref().unwrap().review_cursor, cursor);
    }
}

#[test]
fn calibration_invalidates_a_parked_ladder_but_keeps_its_manual_choices() {
    let (project, mut training) = prepared();
    assert!(training.suspend_learning(&project));
    training.calibrate(3_000, 1);
    assert!(training.resume_learning(&project));
    let desk = training.desk.as_ref().unwrap();
    assert_eq!(
        (desk.speed, desk.target, desk.count, desk.cursor),
        (70, Some(100), true, 3)
    );
    assert_eq!(
        (desk.ladder.passes, desk.ladder.streak, desk.ladder.next),
        (0, 0, None)
    );
    assert!(desk.ladder.message.is_empty());
}
