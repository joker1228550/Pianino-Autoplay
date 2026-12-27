use super::*;
use crate::{
    acapella::{
        game_clock::tests::fixture_complete, input::game_final::StorageError, scheduler::KeyPlan,
    },
    keys::Mapping,
};
use pianino_preview::practice::Grade;
use std::sync::atomic::AtomicBool;

const START: u64 = 1_000_000_000;
const ZERO: u64 = START + 400_000_000;

fn token() -> Token {
    Token::fixture(91, 7)
}
fn context() -> Context {
    Context::new(77, 91).unwrap()
}
fn watermark(at_ns: u64) -> Watermark {
    Watermark::fixture(token(), at_ns)
}
fn attack(sequence: u64, at_ns: u64) -> CapturedEdge {
    CapturedEdge::fixture(token(), sequence, at_ns, Some(36), true)
}
fn request(offset: f64) -> Admission {
    let (song, session, prepared) = fixture_complete(offset, true, 1000, false);
    let timeline = KeyPlan::prepare_fixed_game_session(&prepared, 400, &AtomicBool::new(false))
        .unwrap()
        .timeline();
    Admission {
        context: context(),
        session,
        song: Arc::new(song),
        prepared,
        timeline,
        effective_timing: (offset, 0),
        ready: watermark(START),
        initial_edges: Vec::new(),
        start_at_ns: START,
    }
}
fn output(reason: EndReason) -> FinalReceipt {
    FinalReceipt::fixture(91, token(), reason, true, true, None)
}
fn owner() -> GameScoreOwner {
    GameScoreOwner::admit(request(0.0)).unwrap()
}
fn early_hit(owner: &mut GameScoreOwner) {
    owner
        .observe(
            context(),
            &[attack(1, ZERO - 40_000_000)],
            watermark(ZERO - 20_000_000),
        )
        .unwrap();
}

#[test]
fn admission_refusal_returns_original_session_without_scoring_or_cancelling_it() {
    assert_eq!(Context::new(0, 91), Err(Error::ContextChanged));
    assert_eq!(Context::new(77, 0), Err(Error::ContextChanged));
    for mutate in [
        (|r: &mut Admission| r.context = Context::new(77, 90).unwrap()) as fn(&mut Admission),
        |r| r.effective_timing = (1.0, 0),
        |r| r.start_at_ns = START - 1,
        |r| r.initial_edges.push(attack(1, START)),
    ] {
        let mut request = request(0.0);
        let assigned = request.session.assigned().to_vec();
        let old = Arc::clone(&request.song);
        mutate(&mut request);
        let rejected = match GameScoreOwner::admit(request) {
            Ok(_) => panic!("invalid admission succeeded"),
            Err(rejected) => rejected,
        };
        let (session, song) = rejected.recover();
        assert!(Arc::ptr_eq(&old, &song));
        assert_eq!(session.assigned(), assigned);
        assert!(session.events().is_empty());
        assert!(session.applied_timing().is_none());
        assert!(
            session
                .prepare_game_fixed_virtual(
                    &song,
                    &Mapping::Virtual.preparation(),
                    (0.0, 0),
                    &AtomicBool::new(false),
                )
                .is_ok(),
            "a failed admission cancelled the original take"
        );
    }
}

#[test]
fn exact_confirmed_fractional_timing_replaces_pending_preference_only_after_admission() {
    let mut request = request(0.0);
    let offset = -12.345_678_901;
    request.effective_timing = (offset, 88);
    request.prepared = request
        .session
        .prepare_game_fixed_virtual(
            &request.song,
            &Mapping::Virtual.preparation(),
            request.effective_timing,
            &AtomicBool::new(false),
        )
        .unwrap();
    request.timeline =
        KeyPlan::prepare_fixed_game_session(&request.prepared, 400, &AtomicBool::new(false))
            .unwrap()
            .timeline();
    let mut owner = GameScoreOwner::admit(request).unwrap();
    early_hit(&mut owner);
    assert_eq!(owner.session().applied_timing(), Some((offset, 88)));
    assert_eq!(
        owner.session().events()[0].error_ms.unwrap().to_bits(),
        (-40.0 - offset).to_bits()
    );
    let closed = owner.close(context(), &output(EndReason::Cancelled));
    let snapshot = closed.snapshot.unwrap();
    assert_eq!(snapshot.plan.offset_ms.to_bits(), offset.to_bits());
    assert_eq!(snapshot.plan.timing_identity, 88);
    assert_eq!(snapshot.events[0].expected_frame, Some(0));
}

#[test]
fn cancellation_saves_negative_history_before_clearing_the_live_journal() {
    let mut owner = owner();
    early_hit(&mut owner);
    assert_eq!(owner.session().events()[0].grade, Grade::Perfect);
    let closed = owner.close(context(), &output(EndReason::Cancelled));
    assert_eq!(closed.outcome, ReviewOutcome::Interrupted);
    assert_eq!(closed.error, None);
    assert_eq!(closed.archive_error, None);
    let snapshot = closed.snapshot.unwrap();
    assert_eq!(snapshot.events[0].actual_source_frame(), Some(-1764));
    assert_eq!(snapshot.reached_source_frame(), Some(-882));
    assert_eq!(snapshot.score.results.perfect, 1);
    assert_eq!(snapshot.score.results.miss, 0);
    snapshot.validate().unwrap();
    assert!(closed.session.events().is_empty());
}

#[test]
fn a_bad_batch_never_scores_its_prefix_and_permanently_interrupts_the_owner() {
    let mut owner = owner();
    let at = ZERO - 40_000_000;
    let result = owner.observe(context(), &[attack(1, at), attack(3, at)], watermark(at));
    assert_eq!(result, Err(Error::Clock(game_clock::Error::Sequence)));
    assert_eq!(owner.phase(), Phase::Interrupted);
    assert!(owner.session().events().is_empty());
    assert_eq!(
        owner.observe(context(), &[attack(1, at)], watermark(at)),
        Err(Error::Closed)
    );
    let closed = owner.close(context(), &output(EndReason::Normal));
    assert_eq!(closed.outcome, ReviewOutcome::Interrupted);
    assert_eq!(
        closed.error,
        Some(Error::Clock(game_clock::Error::Sequence))
    );
    assert!(closed.snapshot.is_none());
    assert!(closed.archive_error.is_none());
}

#[test]
fn document_change_or_input_loss_preserves_only_the_resolved_partial_take() {
    for changed_document in [false, true] {
        let mut owner = owner();
        early_hit(&mut owner);
        if changed_document {
            assert_eq!(
                owner.observe(Context::new(78, 91).unwrap(), &[], watermark(ZERO)),
                Err(Error::ContextChanged)
            );
        } else {
            owner.interrupt(Error::InputUnavailable);
        }
        let closed = owner.close(context(), &output(EndReason::Normal));
        assert_eq!(closed.outcome, ReviewOutcome::Interrupted);
        let snapshot = closed.snapshot.unwrap();
        assert_eq!(snapshot.events.len(), 1);
        assert_eq!(snapshot.reached_source_frame(), Some(-882));
        assert_eq!(snapshot.score.results.miss, 0);
        assert!(closed.error.is_some());
    }
}

#[test]
fn natural_completion_requires_strict_capture_frontier_and_matching_clean_output() {
    let mut owner = owner();
    early_hit(&mut owner);
    let end = owner.terminal_ns();
    owner.observe(context(), &[], watermark(end)).unwrap();
    assert_eq!(owner.phase(), Phase::Running);
    owner.observe(context(), &[], watermark(end + 1)).unwrap();
    assert_eq!(owner.phase(), Phase::AwaitingOutputClosure);
    let closed = owner.close(context(), &output(EndReason::Normal));
    assert_eq!(closed.outcome, ReviewOutcome::Completed);
    assert_eq!(closed.error, None);
    assert_eq!(closed.archive_error, None);
    let snapshot = closed.snapshot.unwrap();
    assert_eq!(snapshot.events[0].actual_source_frame(), Some(-1764));
    assert_eq!(snapshot.score.results.perfect, 1);
    assert_eq!(snapshot.score.results.miss, 0);
    assert_eq!(snapshot.reached_before_source, None);
    snapshot.validate().unwrap();
    assert_eq!(closed.session.events().len(), 1);
}

#[test]
fn clean_receipt_cannot_complete_early_or_turn_explicit_cancellation_into_success() {
    let mut early = owner();
    early_hit(&mut early);
    let closed = early.close(context(), &output(EndReason::Normal));
    assert_eq!(closed.outcome, ReviewOutcome::Interrupted);
    assert_eq!(closed.error, Some(Error::PrematureCompletion));
    assert_eq!(closed.snapshot.unwrap().reached_source_frame(), Some(-882));

    let mut cancelled = owner();
    let end = cancelled.terminal_ns();
    cancelled
        .observe(context(), &[], watermark(end + 1))
        .unwrap();
    let closed = cancelled.close(context(), &output(EndReason::Cancelled));
    assert_eq!(closed.outcome, ReviewOutcome::Interrupted);
    assert_eq!(closed.error, None);
    assert_eq!(closed.snapshot.unwrap().score.results.miss, 1);
}

#[test]
fn foreign_unclean_faulted_or_uncommitted_output_never_awards_a_completed_take() {
    for receipt in [
        FinalReceipt::fixture(
            92,
            Token::fixture(92, 7),
            EndReason::Normal,
            true,
            true,
            None,
        ),
        FinalReceipt::fixture(
            91,
            Token::fixture(91, 8),
            EndReason::Normal,
            true,
            true,
            None,
        ),
        FinalReceipt::fixture(91, token(), EndReason::Normal, false, false, None),
        FinalReceipt::fixture(
            91,
            token(),
            EndReason::Normal,
            true,
            false,
            Some(StorageError::CommitFailed),
        ),
        output(EndReason::Fault),
    ] {
        let mut owner = owner();
        early_hit(&mut owner);
        owner
            .observe(context(), &[], watermark(owner.terminal_ns() + 1))
            .unwrap();
        let closed = owner.close(context(), &receipt);
        assert_eq!(closed.outcome, ReviewOutcome::Interrupted);
        assert!(closed.error.is_some());
        if receipt.storage_error().is_some() {
            assert_eq!(closed.error, Some(Error::StorageUncommitted));
            assert!(receipt.program_clean());
        }
        assert_eq!(closed.snapshot.unwrap().score.results.perfect, 1);
        assert!(closed.session.events().is_empty());
    }
}

#[test]
fn final_document_revalidation_preserves_the_original_source_and_refuses_completion() {
    let request = request(0.0);
    let original = Arc::clone(&request.song);
    let mut owner = GameScoreOwner::admit(request).unwrap();
    early_hit(&mut owner);
    owner
        .observe(context(), &[], watermark(owner.terminal_ns() + 1))
        .unwrap();
    assert_eq!(owner.phase(), Phase::AwaitingOutputClosure);
    // A document switch after the last observer poll must still veto final
    // publication without borrowing metadata from the newly active song.
    let closed = owner.close(Context::new(78, 91).unwrap(), &output(EndReason::Normal));
    assert_eq!(closed.outcome, ReviewOutcome::Interrupted);
    assert_eq!(closed.error, Some(Error::ContextChanged));
    assert_eq!(closed.context, context());
    assert!(Arc::ptr_eq(&closed.song, &original));
    assert_eq!(
        closed.snapshot.unwrap().events[0].actual_source_frame(),
        Some(-1764)
    );
}

#[test]
fn empty_cancel_is_not_an_archive_or_cleanup_error() {
    let closed = owner().close(context(), &output(EndReason::Cancelled));
    assert_eq!(closed.outcome, ReviewOutcome::Interrupted);
    assert!(closed.snapshot.is_none());
    assert!(closed.archive_error.is_none());
    assert!(closed.error.is_none());
}
