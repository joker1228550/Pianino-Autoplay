use super::{channel::Channel, protocol::*, *};
use crate::{
    acapella::{
        assist_input::{CapturedEdge, Token, Watermark},
        game_clock::tests::fixture_complete,
        game_performance::Closed,
        game_session::{Admission, Context, GameScoreOwner},
        input::{
            game_final::{EndReason, FinalReceipt, StorageError},
            game_supervisor::protocol::TargetIdentity,
        },
        scheduler::{KeyPlan, TimingStats},
    },
    keys,
};
use pianino_assist::{Level, Results, Score};
use pianino_preview::{
    RATE,
    practice::{MAX_REVIEW_PREROLL_FRAMES, ReviewOutcome},
};
use std::{
    io::Cursor,
    sync::{Arc, atomic::AtomicBool},
};

fn binding() -> Binding {
    Binding::new(
        Descriptor {
            generation: LaunchGeneration::fixture(91),
            target: TargetIdentity::new(120, 7, 8).unwrap(),
            mapping: Mapping::new(&keys::Mapping::Virtual.preparation()).unwrap(),
        },
        Summary {
            digest: [3; 32],
            source_digest: [4; 32],
            document: 77,
            level: Level::Medium,
            speed: 100,
            original_notes: 9,
            human_notes: 1,
            accompaniment_notes: 8,
            expected_attacks: 1,
            program_edges: 16,
            source_duration_frames: 252_252,
        },
    )
    .unwrap()
}
fn channel() -> Channel {
    let mut channel = Channel::new(binding());
    channel.accept(Message::Prepared(binding())).unwrap();
    assert_eq!(channel.arm().unwrap(), Message::Arm(binding()));
    channel.accept(Message::Armed(binding())).unwrap();
    channel
}
fn progress(sequence: u64, score: Score) -> Progress {
    Progress::new(&binding(), sequence, Some(-2_000), score).unwrap()
}
fn closed(reason: EndReason, clean: bool, stored: bool) -> Closed {
    let token = Token::fixture(91, 7);
    let context = Context::new(77, 91).unwrap();
    let (song, session, prepared) = fixture_complete(0., true, 1000, false);
    let plan =
        KeyPlan::prepare_fixed_game_session(&prepared, 400, &AtomicBool::new(false)).unwrap();
    let mut owner = GameScoreOwner::admit(Admission {
        context,
        session,
        song: Arc::new(song),
        prepared,
        timeline: plan.timeline(),
        effective_timing: (0., 0),
        ready: Watermark::fixture(token, 1_000_000_000),
        initial_edges: Vec::new(),
        start_at_ns: 2_000_000_000,
    })
    .unwrap();
    if reason == EndReason::Normal {
        owner
            .observe(
                context,
                &[],
                Watermark::fixture(token, owner.terminal_ns() + 1),
            )
            .unwrap();
    } else {
        let at = 2_360_000_000;
        owner
            .observe(
                context,
                &[CapturedEdge::fixture(token, 1, at, Some(36), true)],
                Watermark::fixture(token, at),
            )
            .unwrap();
    }
    let output = FinalReceipt::fixture(
        91,
        token,
        reason,
        clean,
        stored,
        (clean && !stored).then_some(StorageError::CommitFailed),
    );
    Closed {
        take: owner.close(context, &output),
        output,
        scheduler: TimingStats {
            total: 16,
            processed: if reason == EndReason::Normal { 16 } else { 1 },
            delivered: if reason == EndReason::Normal { 16 } else { 1 },
            skipped: 0,
            restored: 0,
            max_due_lag_frames: 0,
            deadline_failed: false,
        },
        failure: None,
    }
}
fn finished(sequence: u64, reason: EndReason, clean: bool, stored: bool) -> Finished {
    let closed = closed(reason, clean, stored);
    let cause = if closed.take.outcome == ReviewOutcome::Completed {
        Cause::Completed
    } else if reason == EndReason::Cancelled {
        Cause::Cancelled
    } else {
        Cause::Coordinator
    };
    Finished::from_closed(&binding(), sequence, cause, &closed).unwrap()
}

#[test]
fn bounded_performance_frames_round_trip_and_reject_old_edge_transport() {
    let messages = [
        Message::Prepared(binding()),
        Message::Arm(binding()),
        Message::Armed(binding()),
        Message::Progress(progress(1, Score::default())),
        Message::Finished(finished(1, EndReason::Normal, true, true)),
        Message::Rejected(Rejected {
            binding: binding(),
            message: "Исходник изменился".into(),
            lease_clean: None,
        }),
    ];
    for message in messages {
        let bytes = message.encode();
        assert_eq!(Message::read(&mut Cursor::new(&bytes)).unwrap(), message);
        for end in 0..bytes.len() {
            assert!(Message::read(&mut Cursor::new(&bytes[..end])).is_err());
        }
        for change in [(0, b'P'), (3, b'1'), (8, 9), (9, 1)] {
            let mut bad = bytes.clone();
            bad[change.0] = change.1;
            assert!(Message::read(&mut Cursor::new(bad)).is_err());
        }
        let mut bad = bytes.clone();
        bad[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Message::read(&mut Cursor::new(bad)).is_err());
    }
    let old = super::super::protocol::Message::Prepared(binding().descriptor).encode();
    assert!(Message::read(&mut Cursor::new(old)).is_err());
}

#[test]
fn source_binding_and_explicit_arm_control_each_observation_phase() {
    let mut state = Channel::new(binding());
    assert_eq!(state.arm(), Err(Error::Phase));
    assert_eq!(state.accept(Message::Armed(binding())), Err(Error::Phase));
    assert_eq!(
        state.accept(Message::Progress(progress(1, Score::default()))),
        Err(Error::Phase)
    );
    let mut wrong = binding();
    wrong.summary.digest[0] ^= 1;
    assert_eq!(state.accept(Message::Prepared(wrong)), Err(Error::Phase));
    assert!(!state.prepared);
    state.accept(Message::Prepared(binding())).unwrap();
    assert_eq!(
        state.accept(Message::Prepared(binding())),
        Err(Error::Phase)
    );
    state.arm().unwrap();
    assert_eq!(state.arm(), Err(Error::Phase));
    state.accept(Message::Armed(binding())).unwrap();
    assert_eq!(state.accept(Message::Armed(binding())), Err(Error::Phase));
}

#[test]
fn musical_progress_cannot_rewind_repeat_or_score_more_than_the_human_part() {
    let mut state = channel();
    let score = Score {
        points: 100,
        combo: 1,
        best_combo: 1,
        results: Results::new(1, 0, 0, 0, 0),
    };
    state.accept(Message::Progress(progress(1, score))).unwrap();
    assert_eq!(
        state.accept(Message::Progress(progress(1, score))),
        Err(Error::Sequence)
    );
    assert_eq!(
        state.accept(Message::Progress(progress(3, score))),
        Err(Error::Sequence)
    );
    assert_eq!(
        state.accept(Message::Progress(progress(2, Score::default()))),
        Err(Error::Sequence)
    );
    for invalid in [
        Score {
            points: 99,
            ..score
        },
        Score { combo: 2, ..score },
        Score {
            results: Results::new(1, 0, 0, 1, 0),
            ..score
        },
    ] {
        assert!(Progress::new(&binding(), 2, Some(0), invalid).is_err());
    }
    assert_eq!(state.progress.unwrap().score(), score);
}

#[test]
fn child_musical_frames_preserve_preroll_and_cannot_rewind_disappear_or_skip_completion() {
    let mut state = channel();
    let make =
        |sequence, frame| Progress::new(&binding(), sequence, frame, Score::default()).unwrap();
    state.accept(Message::Progress(make(1, None))).unwrap();
    state
        .accept(Message::Progress(make(2, Some(-10_000))))
        .unwrap();
    assert_eq!(state.progress.unwrap().musical_frame(), Some(-10_000));
    assert_eq!(
        state.accept(Message::Progress(make(3, None))),
        Err(Error::Clock)
    );
    assert_eq!(
        state.accept(Message::Progress(make(3, Some(-10_001)))),
        Err(Error::Clock)
    );
    state.accept(Message::Progress(make(3, Some(0)))).unwrap();
    assert_eq!(
        state.accept(Message::Progress(make(4, Some(-1)))),
        Err(Error::Clock)
    );
    state.accept(Message::Progress(make(4, Some(0)))).unwrap();
    state.accept(Message::Progress(make(5, Some(800)))).unwrap();
    for frame in [
        -(MAX_REVIEW_PREROLL_FRAMES as i64) - 1,
        binding().summary.source_duration_frames as i64 + i64::from(RATE) + 1,
        i64::MAX,
    ] {
        assert_eq!(
            Progress::new(&binding(), 6, Some(frame), Score::default()),
            Err(Error::Clock)
        );
    }
    let mut complete = Message::Finished(finished(6, EndReason::Normal, true, true)).encode();
    // Final embeds the same Progress prefix: exact frame follows identity
    // and sequence. A completion cannot precede the original end marker.
    complete[72..80].copy_from_slice(&0i64.to_le_bytes());
    let decoded = Message::read(&mut Cursor::new(complete)).unwrap();
    assert_eq!(state.accept(decoded), Err(Error::Frame));
    assert_eq!(state.progress.unwrap().musical_frame(), Some(800));
}

#[test]
fn natural_completion_carries_actual_score_and_cannot_claim_a_local_journal_or_ranking() {
    let mut state = channel();
    state
        .accept(Message::Progress(progress(1, Score::default())))
        .unwrap();
    let result = finished(2, EndReason::Normal, true, true);
    state.accept(Message::Finished(result.clone())).unwrap();
    assert_eq!(result.outcome(), ReviewOutcome::Completed);
    assert_eq!(result.progress().score().results.miss, 1);
    assert!(result.program_clean() && result.lease_clean() && result.detail_captured());
    assert!(!result.detail_available());
    assert_eq!(result.scheduler().delivered, 16);
    assert_eq!(state.accept(Message::Finished(result)), Err(Error::Phase));
}

#[test]
fn cancellation_focus_fault_and_failed_storage_keep_distinct_terminal_facts() {
    for (reason, clean, stored) in [
        (EndReason::Cancelled, true, true),
        (EndReason::Fault, false, false),
        (EndReason::Normal, true, false),
    ] {
        let result = finished(1, reason, clean, stored);
        channel().accept(Message::Finished(result.clone())).unwrap();
        assert_eq!(result.outcome(), ReviewOutcome::Interrupted);
        assert_eq!(result.program_clean(), clean);
        assert_eq!(result.lease_clean(), stored);
        assert_eq!(result.storage_error(), clean && !stored);
        assert!(!result.detail_available());
        if reason == EndReason::Cancelled {
            assert_eq!(result.progress().score().results.perfect, 1);
            assert_eq!(result.progress().score().results.miss, 0);
            assert!(result.failure().is_none());
        } else {
            assert!(result.failure().is_some());
        }
    }
}

#[test]
fn a_transport_failure_still_retains_exact_final_cleanup_but_child_exit_proves_nothing() {
    let mut state = channel();
    state.exit = Some(0);
    assert!(state.finished.is_none());
    state.fail(Error::Disconnected);
    state
        .accept(Message::Progress(progress(1, Score::default())))
        .unwrap();
    let result = finished(2, EndReason::Cancelled, true, true);
    state.accept(Message::Finished(result.clone())).unwrap();
    assert_eq!(state.finished, Some(result));
    assert_eq!(state.failure, Some(Error::Disconnected));
}

#[test]
fn cleanup_after_arm_without_armed_publication_remains_available_as_interruption_only() {
    let mut state = Channel::new(binding());
    state.accept(Message::Prepared(binding())).unwrap();
    state.arm().unwrap();
    assert_eq!(
        state.accept(Message::Finished(finished(
            1,
            EndReason::Normal,
            true,
            true
        ))),
        Err(Error::Phase)
    );
    state
        .accept(Message::Finished(finished(
            1,
            EndReason::Cancelled,
            true,
            true,
        )))
        .unwrap();
    assert!(!state.armed && state.finished.as_ref().unwrap().program_clean());
}

#[test]
fn terminal_results_bind_the_same_child_document_and_frozen_source() {
    let mut wrong = binding();
    wrong.summary.document += 1;
    let closed = closed(EndReason::Normal, true, true);
    assert!(Finished::from_closed(&wrong, 1, Cause::Completed, &closed).is_err());
    let result = finished(1, EndReason::Normal, true, true);
    wrong = binding();
    wrong.summary.digest[0] ^= 1;
    assert_eq!(result.check(&wrong), Err(Error::Identity));
    wrong = binding();
    wrong.descriptor.generation = LaunchGeneration::fixture(92);
    assert_eq!(result.check(&wrong), Err(Error::Identity));
    wrong = binding();
    wrong.summary.expected_attacks = 2;
    assert!(result.check(&wrong).is_err());
}
