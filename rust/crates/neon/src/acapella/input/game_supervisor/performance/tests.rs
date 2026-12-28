use super::{channel::Channel, protocol::*, *};
use crate::{
    acapella::{
        assist_input::{CapturedEdge, Token, Watermark},
        game_clock::tests::{fixture_complete, fixture_project},
        game_performance::{Closed, Settings, payload::Payload},
        game_performance_live::guide::Guide,
        game_session::{Admission, Context, GameScoreOwner},
        input::{
            game_final::{EndReason, FinalReceipt, StorageError},
            game_supervisor::protocol::TargetIdentity,
        },
        scheduler::{KeyPlan, TimingStats},
    },
    keys,
};
use pianino_assist::{Level, Owner, Results, Score};
use pianino_midi::{Project, Song};
use pianino_preview::{
    RATE,
    practice::{MAX_REVIEW_PREROLL_FRAMES, PreparedGameFixed, ReviewOutcome, Session},
};
use std::{
    io::Cursor,
    sync::{Arc, atomic::AtomicBool},
};

fn fixture_payload() -> Payload {
    let project = fixture_project(true, 1000, false);
    let (song, session, _) = fixture_complete(0., true, 1000, false);
    assert_eq!(project.song().notes, song.notes);
    Payload::capture(
        &project,
        &session,
        &keys::Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0., 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        true,
        &AtomicBool::new(false),
    )
    .unwrap()
}

fn adaptive_fixture() -> (Payload, Session, PreparedGameFixed, Song) {
    let project = Project::new(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/p09/assist-adaptive-exercise.mid"
    )))
    .unwrap();
    let session = Session::new_virtual_adaptive(project.song(), "medium", 100, None).unwrap();
    let layout = keys::Mapping::Virtual.preparation();
    let payload = Payload::capture(
        &project,
        &session,
        &layout,
        Settings {
            document: 77,
            timing: (0., 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let prepared = session
        .prepare_game_adaptive_virtual(project.song(), &layout, (0., 0), &AtomicBool::new(false))
        .unwrap();
    (payload, session, prepared, project.song().clone())
}

fn payload_binding(payload: &Payload) -> Binding {
    Binding::new(
        Descriptor {
            generation: LaunchGeneration::fixture(91),
            target: TargetIdentity::new(120, 7, 8).unwrap(),
            mapping: Mapping::new(&keys::Mapping::Virtual.preparation()).unwrap(),
        },
        payload.summary(),
    )
    .unwrap()
}

fn payload_channel(payload: &Payload) -> Channel {
    let binding = payload_binding(payload);
    let mut channel = Channel::with_contract(
        binding.clone(),
        payload.review_contract(),
        Guide::prepare(payload.fixed_plan()).unwrap(),
    )
    .unwrap();
    channel.accept(Message::Prepared(binding.clone())).unwrap();
    assert_eq!(channel.arm().unwrap(), Message::Arm(binding.clone()));
    channel.accept(Message::Armed(binding)).unwrap();
    channel
}

fn binding() -> Binding {
    Binding::new(
        Descriptor {
            generation: LaunchGeneration::fixture(91),
            target: TargetIdentity::new(120, 7, 8).unwrap(),
            mapping: Mapping::new(&keys::Mapping::Virtual.preparation()).unwrap(),
        },
        fixture_payload().summary(),
    )
    .unwrap()
}
fn channel() -> Channel {
    let payload = fixture_payload();
    let mut channel = Channel::with_contract(
        binding(),
        payload.review_contract(),
        Guide::prepare(payload.fixed_plan()).unwrap(),
    )
    .unwrap();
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

fn rewrite_detail(
    result: &Finished,
    alter: impl FnOnce(&mut crate::review_archive::Detail),
) -> Message {
    let mut bytes = Message::Finished(result.clone()).encode();
    let mut at = 16 + 228;
    for _ in 0..2 {
        let size = u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize;
        at += 2 + size;
    }
    let mut detail = result.review().unwrap().unwrap();
    alter(&mut detail);
    let detail = detail.encode().unwrap();
    bytes.truncate(at);
    bytes.extend((detail.len() as u32).to_le_bytes());
    bytes.extend(detail);
    let size = bytes.len() - 16;
    bytes[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    Message::read(&mut Cursor::new(bytes)).unwrap()
}

#[test]
fn actual_game_detail_rejects_changed_source_plan_score_and_outcome() {
    let full = finished(1, EndReason::Normal, true, true);
    let mutations: [fn(&mut crate::review_archive::Detail); 5] = [
        |d| d.context.source_digest[0] ^= 1,
        |d| d.context.project_digest[0] ^= 1,
        |d| d.context.input_digest[0] ^= 1,
        |d| d.snapshot.plan.hints = !d.snapshot.plan.hints,
        |d| d.snapshot.plan.level = Level::Easy,
    ];
    for (index, alter) in mutations.into_iter().enumerate() {
        // Level also appears in the single fixed phrase, so retain a valid
        // alternate plan to ensure rejection comes from the frozen binding.
        let message = rewrite_detail(&full, |d| {
            alter(d);
            if index == 4 {
                d.snapshot.plan.phrases[0].level = d.snapshot.plan.level;
            }
        });
        assert!(channel().accept(message).is_err(), "mutation {index}");
    }
    let partial = finished(1, EndReason::Cancelled, true, true);
    let message = rewrite_detail(&partial, |d| {
        d.snapshot.outcome = ReviewOutcome::Completed;
        d.snapshot.reached_before_source = None;
        d.snapshot.reached_frame = 0;
    });
    assert!(channel().accept(message).is_err());
    let message = rewrite_detail(&full, |d| {
        let event = &mut d.snapshot.events[0];
        event.grade = pianino_preview::practice::Grade::Perfect;
        event.actual_frame = event.expected_frame;
        event.actual_pitch = event.expected_pitch;
        event.error_ms = Some(0.0);
        d.snapshot.score = Score::default();
        d.snapshot.score.apply(event.grade).unwrap();
    });
    assert!(channel().accept(message).is_err());
    let mut bad = Message::Finished(full).encode();
    *bad.last_mut().unwrap() ^= 1;
    assert!(
        channel()
            .accept(Message::read(&mut Cursor::new(bad)).unwrap())
            .is_err()
    );
}

#[test]
fn game_review_publication_keeps_partial_details_and_never_writes_local_records() {
    use crate::acapella::game_performance_live::archive::{Destination, Publication, publish};
    use crate::review_archive::Store;
    let full = finished(1, EndReason::Normal, true, true);
    let partial = finished(1, EndReason::Cancelled, true, true);
    let dir = std::env::temp_dir().join(format!(
        "pianino-game-review-{}-{}",
        std::process::id(),
        full.review().unwrap().unwrap().id
    ));
    std::fs::create_dir(&dir).unwrap();
    let destination = Destination {
        root: dir.clone(),
        title: "Сохранённый игровой этюд".into(),
    };
    let contract = fixture_payload().review_contract();
    let first = publish(&full, binding().summary, &contract, Some(&destination));
    let Publication::Saved { receipt, .. } = &first else {
        panic!("publication failed: {first:?}")
    };
    use crate::acapella::game_performance_live::{Phase, Snapshot, Terminal};
    let mut navigation = Snapshot {
        summary: binding().summary,
        phase: Phase::Closed,
        started: true,
        progress: Some(full.progress()),
        terminal: Some(Terminal::Returned(Arc::new(full.clone()))),
        error: None,
        review: first.clone(),
    };
    assert_eq!(navigation.saved_review(), Some(receipt));
    for phase in [
        Phase::Preparing,
        Phase::AwaitingStart,
        Phase::Arming,
        Phase::Playing,
        Phase::Cleaning,
    ] {
        navigation.phase = phase;
        assert!(navigation.saved_review().is_none());
    }
    navigation.phase = Phase::Closed;
    for terminal in [Terminal::NotStarted, Terminal::Unconfirmed] {
        navigation.terminal = Some(terminal);
        assert!(navigation.saved_review().is_none());
    }
    navigation.terminal = Some(Terminal::Returned(Arc::new(full.clone())));
    navigation.review = Publication::Failed("disk unavailable".into());
    assert!(navigation.saved_review().is_none());
    navigation.review = Publication::Unavailable;
    assert!(navigation.saved_review().is_none());
    assert_eq!(
        publish(&full, binding().summary, &contract, Some(&destination)),
        first
    );
    navigation.terminal = Some(Terminal::Returned(Arc::new(partial.clone())));
    navigation.review = publish(&partial, binding().summary, &contract, Some(&destination));
    assert!(navigation.saved_review().is_some());
    assert!(!navigation.completed());
    let store = Store::open(dir.join("AttemptReviews")).unwrap();
    let rows = store.list().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows.iter()
            .filter(|row| row.outcome == ReviewOutcome::Interrupted)
            .count(),
        1
    );
    let restored = store.load(receipt).unwrap();
    assert_eq!(restored.snapshot, full.review().unwrap().unwrap().snapshot);
    assert_eq!(restored.title, destination.title);
    assert!(!dir.join("Records").exists());
    assert!(!dir.join("practice.pnh").exists());
    let mut stale = binding().summary;
    stale.project_digest[0] ^= 1;
    assert!(matches!(
        publish(&full, stale, &contract, Some(&destination)),
        Publication::Failed(_)
    ));
    assert_eq!(store.list().unwrap().len(), 2);
    for (clean, stored) in [(false, false), (true, false)] {
        let failed = finished(1, EndReason::Fault, clean, stored);
        navigation.review = first.clone();
        navigation.terminal = Some(Terminal::Returned(Arc::new(failed.clone())));
        assert!(navigation.saved_review().is_none());
        assert_eq!(
            publish(&failed, binding().summary, &contract, Some(&destination)),
            Publication::Unavailable
        );
    }
    assert!(matches!(
        publish(&full, binding().summary, &contract, None),
        Publication::Failed(_)
    ));
    assert_eq!(store.list().unwrap().len(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn game_final_allocation_is_bounded_before_reading_or_allocating_a_review() {
    for kind in 1..=6 {
        let mut header = b"G9F4".to_vec();
        let size = if kind == 5 {
            MAX_GAME_REVIEW + 2049
        } else {
            2049
        };
        header.extend((size as u32).to_le_bytes());
        header.extend([kind, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            Message::read(&mut Cursor::new(header)),
            Err(Error::Capacity)
        );
    }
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
        for change in [(0, b'P'), (3, b'1'), (3, b'2'), (3, b'3'), (8, 9), (9, 1)] {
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
fn retired_performance_flags_include_all_previous_wire_versions() {
    use std::ffi::OsStr;
    for version in 1..=3 {
        assert!(super::super::retired_performance_flag(OsStr::new(
            &format!("--game-performance-owner-v{version}")
        )));
    }
    assert!(!super::super::retired_performance_flag(OsStr::new(FLAG)));
    assert!(!super::super::retired_performance_flag(OsStr::new(
        "song.mid"
    )));
}

#[test]
fn adaptive_guidance_uses_child_decisions_and_hides_unfrozen_future() {
    use crate::acapella::continuous_cue::CuePosition;
    let (payload, mut session, prepared, song) = adaptive_fixture();
    let binding = payload_binding(&payload);
    let mut child_guide = Guide::prepare(&prepared).unwrap();
    let parent_guide = child_guide.clone();
    let mut channel = payload_channel(&payload);
    assert!(parent_guide.at(Some(-1)).is_none());
    assert!(parent_guide.at(Some(0)).is_none());
    assert!(parent_guide.from_progress(None).unwrap().is_none());
    session
        .stage_prepared_game_timing(&prepared, &song, (0., 0))
        .unwrap();
    session.advance_game_pre_roll(-4410).unwrap();
    let first = Progress::from_session(&binding, 1, &session, &mut child_guide).unwrap();
    channel.accept(Message::Progress(first)).unwrap();
    assert_eq!(
        parent_guide.from_progress(Some(first)).unwrap(),
        first.guide_cue()
    );
    let mut sequence = 1;
    let mut changed = false;
    let mut actual_mask_observed = false;
    let mut future_hidden = false;
    let source = prepared.plan().source().notes();
    for ms in (0..song.duration_us / 1000).step_by(10) {
        let frame = ms * u64::from(RATE) / 1000;
        session.advance(frame, frame).unwrap();
        if ms % 50 != 0 {
            continue;
        }
        sequence += 1;
        let progress =
            Progress::from_session(&binding, sequence, &session, &mut child_guide).unwrap();
        let wire = Message::Progress(progress).encode();
        assert_eq!(
            wire.len(),
            172,
            "bounded observation size is independent of phrase count"
        );
        channel
            .accept(Message::read(&mut Cursor::new(wire)).unwrap())
            .unwrap();
        let cue = parent_guide.from_progress(Some(progress)).unwrap().unwrap();
        assert_eq!(Some(cue), progress.guide_cue());
        assert!(progress.admitted_horizon() <= frame + 187430);
        let levels = session.game_phrase_levels().unwrap();
        changed |= levels.iter().any(|level| *level < Level::Medium);
        let mut expected_pitches = 0;
        let mut onsets = std::collections::BTreeSet::new();
        let mut future = false;
        for (index, level) in levels.iter().enumerate() {
            let phrase = prepared
                .adaptive_plan()
                .unwrap()
                .phrase(index, *level)
                .unwrap();
            for (note, owner) in source[phrase.range()].iter().zip(phrase.owners()) {
                if *owner != Owner::Human {
                    continue;
                }
                let onset =
                    (u128::from(note.start_us) * u128::from(RATE)).div_ceil(1_000_000) as u64;
                onsets.insert(onset);
                future |= onset >= progress.admitted_horizon();
                if onset == cue.onset {
                    expected_pitches |= 1u64 << (note.pitch - 36);
                }
            }
        }
        assert_eq!(
            cue.total,
            onsets.len(),
            "cue groups use the actual admitted mask"
        );
        if cue.pitches != 0 {
            assert_eq!(cue.pitches, expected_pitches);
            assert!(cue.onset < progress.admitted_horizon());
            actual_mask_observed |=
                changed && progress.expected_attacks() != binding.summary.expected_attacks;
        }
        future_hidden |= cue.position == CuePosition::Rest && future;
    }
    assert!(
        changed && actual_mask_observed,
        "the exercise must expose a genuinely changed child mask"
    );
    assert!(
        future_hidden,
        "a long rest must not advertise an unfrozen next phrase"
    );
}

#[test]
fn adaptive_progress_rejects_foreign_cues_unbounded_horizons_and_old_versions() {
    let (payload, mut session, prepared, song) = adaptive_fixture();
    let binding = payload_binding(&payload);
    session
        .stage_prepared_game_timing(&prepared, &song, (0., 0))
        .unwrap();
    session.advance_game_pre_roll(-4410).unwrap();
    let mut guide = Guide::prepare(&prepared).unwrap();
    let progress = Progress::from_session(&binding, 1, &session, &mut guide).unwrap();
    assert!(progress.guide_cue().is_some());
    let valid = Message::Progress(progress).encode();
    payload_channel(&payload)
        .accept(Message::read(&mut Cursor::new(&valid)).unwrap())
        .unwrap();
    let mutations: [(usize, Vec<u8>); 6] = [
        (
            16 + 108,
            ((binding.summary.maximum_expected_attacks + 1) as u32)
                .to_le_bytes()
                .to_vec(),
        ),
        (16 + 112, 187431u64.to_le_bytes().to_vec()),
        (16 + 121, vec![1]),
        (16 + 132, (1u64 << 61).to_le_bytes().to_vec()),
        (16 + 132, (1u64 << 1).to_le_bytes().to_vec()),
        (16 + 140, progress.admitted_horizon().to_le_bytes().to_vec()),
    ];
    for (offset, bytes) in mutations {
        let mut bad = valid.clone();
        bad[offset..offset + bytes.len()].copy_from_slice(&bytes);
        assert!(
            Message::read(&mut Cursor::new(bad))
                .and_then(|message| payload_channel(&payload).accept(message))
                .is_err(),
            "offset {offset}"
        );
    }
    for version in b'1'..=b'3' {
        let mut bad = valid.clone();
        bad[3] = version;
        assert!(Message::read(&mut Cursor::new(bad)).is_err());
    }
    let mut unbound = Channel::new(binding.clone());
    unbound.accept(Message::Prepared(binding)).unwrap();
    assert_eq!(unbound.arm(), Err(Error::Phase));
}

#[test]
fn adaptive_terminal_requires_the_retained_exact_plan_contract() {
    let (payload, session, prepared, song) = adaptive_fixture();
    let binding = payload_binding(&payload);
    let contract = payload.review_contract();
    let token = Token::fixture(91, 7);
    let context = Context::new(77, 91).unwrap();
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
    let terminal = owner.terminal_ns();
    for now in (2_000_000_000..terminal).step_by(10_000_000) {
        owner
            .observe(context, &[], Watermark::fixture(token, now))
            .unwrap();
    }
    owner
        .observe(context, &[], Watermark::fixture(token, terminal + 1))
        .unwrap();
    let output = FinalReceipt::fixture(91, token, EndReason::Normal, true, true, None);
    let take = owner.close(context, &output);
    let snapshot = take.snapshot.as_ref().unwrap();
    assert!(
        snapshot
            .plan
            .phrases
            .iter()
            .any(|phrase| phrase.level < Level::Medium)
    );
    let total = contract.program_edges(&snapshot.plan).unwrap();
    let closed = Closed {
        take,
        output,
        scheduler: TimingStats {
            total,
            processed: total,
            delivered: total,
            skipped: 0,
            restored: 0,
            max_due_lag_frames: 0,
            deadline_failed: false,
        },
        failure: None,
    };
    let finished = Finished::from_closed(&binding, 1, Cause::Completed, &closed).unwrap();
    payload_channel(&payload)
        .accept(Message::Finished(finished.clone()))
        .unwrap();
    let changed_geometry = rewrite_detail(&finished, |detail| {
        detail
            .snapshot
            .plan
            .targets
            .iter_mut()
            .find(|target| !target.human)
            .unwrap()
            .end += 1;
    });
    // This is a well-formed same-source archive with the same score, mode,
    // level ceiling and Human count. Only the retained source contract can
    // reject its substituted Program-note geometry.
    let Message::Finished(changed) = &changed_geometry else {
        unreachable!()
    };
    assert!(changed.check(&binding).is_ok());
    assert_eq!(
        payload_channel(&payload).accept(changed_geometry),
        Err(Error::Identity)
    );
}

#[test]
fn source_binding_and_explicit_arm_control_each_observation_phase() {
    let mut declined = Channel::new(binding());
    declined
        .accept(Message::Rejected(Rejected {
            binding: binding(),
            message: "Подсказки не подготовлены до ARM.".into(),
            lease_clean: None,
        }))
        .unwrap();
    assert!(declined.rejected.is_some());
    assert!(!declined.prepared && !declined.armed);
    assert!(declined.progress.is_none() && declined.finished.is_none());
    assert_eq!(declined.arm(), Err(Error::Phase));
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
    assert!(result.detail_available());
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
        assert_eq!(result.detail_available(), clean && stored);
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
