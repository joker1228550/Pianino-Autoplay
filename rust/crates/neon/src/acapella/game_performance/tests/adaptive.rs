//! Same private Boundary/Endpoint fixture as fixed execution. Human scores
//! come from timestamped capture attacks; no test supplies phrase grades.
use super::super::adaptive as core;
use super::*;
use pianino_assist::{GameKeyEdge, Level};
use pianino_midi::Note;

fn song() -> Song {
    source(false)
}

fn source(near_shift: bool) -> Song {
    let mut song =
        pianino_midi::parse(b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk\0\0\0\x04\0\xff\x2f\0").unwrap();
    let mut notes = Vec::new();
    for phrase in 0..8 {
        let base = if near_shift && phrase >= 2 {
            22_234 + (phrase - 2) * 12_000
        } else {
            phrase * 12_000
        };
        if near_shift && phrase == 2 {
            notes.push((base, 37));
        }
        for beat in 0..12 {
            for pitch in [48, 60] {
                notes.push((
                    base + (beat + u64::from(near_shift && phrase == 2)) * 500,
                    pitch,
                ));
            }
        }
    }
    for (ms, pitch) in notes {
        let order = song.notes.len() as u32;
        song.notes.push(Note {
            pitch,
            velocity: 80,
            release_velocity: 0,
            attack_order: order,
            attack_event_order: order * 2,
            release_order: 0,
            release_event_order: order * 2 + 1,
            channel: 0,
            track: 0,
            port: 0,
            start_tick: ms,
            end_tick: ms + 100,
            start_us: ms * 1000,
            end_us: (ms + 100) * 1000,
        });
        song.duration_ticks = ms + 1100;
        song.duration_us = (ms + 1100) * 1000;
    }
    song
}

#[test]
fn changed_capture_callback_cannot_emit_the_old_mutable_suffix_before_outer_commit() {
    let (prepared, _, _) = prepared();
    let (boundary, control) = Fake::new(&Mapping::Virtual.preparation());
    let mut run = core::Running::arm(prepared, boundary).unwrap();
    for ms in (0..=18_470).step_by(10) {
        control.now.set(ms * 1_000_000);
        assert!(!run.poll(run.context()).unwrap());
    }
    let sent = control.calls.borrow().len();
    control
        .now
        .set(START_WAIT_NS + 400_000_000 + 17_990_000_000);
    let refusal = core::probe_uncommitted_dispatch(&mut run).unwrap_err();
    assert!(refusal.contains("не зафиксирована"));
    assert_eq!(
        control.calls.borrow().len(),
        sent,
        "guard runs before the real Endpoint receives any stale edge"
    );
    let context = run.context();
    let closed = run.close(context, EndReason::Fault);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(closed.output.program_clean());
}

#[test]
fn physical_lead_margin_keeps_the_near_phrase_and_changes_a_later_safe_phrase() {
    let source = Arc::new(source(true));
    let session = Session::adaptive_virtual(&source, Level::Medium, None).unwrap();
    let witness = session
        .prepare_game_adaptive_virtual(
            &source,
            &Mapping::Virtual.preparation(),
            (0.0, 0),
            4000,
            &AtomicBool::new(false),
        )
        .unwrap();
    let range = witness.plan().phrase(2, Level::Medium).unwrap().range();
    assert_eq!(witness.plan().source().notes()[range.start].pitch, 37);
    // The phrase's onset is four milliseconds beyond the display horizon,
    // inside the additional eight-millisecond physical lead reservation.
    assert!(witness.phrase_start_frame(2).unwrap() > 22_230 * u64::from(RATE) / 1000);
    let prepared = core::Prepared::new(
        session,
        Arc::clone(&source),
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0.0, 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        4000,
        &AtomicBool::new(false),
    )
    .unwrap();
    let (boundary, control) = Fake::new(&Mapping::Virtual.preparation());
    let mut run = core::Running::arm(prepared, boundary).unwrap();
    for ms in (0..=18_470).step_by(10) {
        control.now.set(ms * 1_000_000);
        assert!(!run.poll(run.context()).unwrap());
    }
    control
        .now
        .set(START_WAIT_NS + 400_000_000 + 17_980_100_000);
    assert!(!run.poll(run.context()).unwrap());
    let levels = witness.phrase_levels(run.session()).unwrap();
    assert_eq!(&levels[..3], &[Level::Medium, Level::Medium, Level::Medium]);
    assert!(levels[3..].iter().all(|&level| level == Level::Easy));
    let context = run.context();
    let closed = run.close(context, EndReason::Cancelled);
    assert!(closed.output.program_clean() && closed.output.lease_clean());
}

type Variants = Vec<Vec<Vec<GameKeyEdge>>>;

fn prepared() -> (core::Prepared, Arc<Song>, Variants) {
    let source = Arc::new(song());
    let session = Session::adaptive_virtual(&source, Level::Medium, None).unwrap();
    let prepared = core::Prepared::new(
        session,
        Arc::clone(&source),
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0.0, 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        4000,
        &AtomicBool::new(false),
    )
    .unwrap();
    let plan = prepared.plan().plan();
    let variants = (0..plan.phrase_count())
        .map(|phrase| {
            Level::ALL
                .iter()
                .map(|&level| plan.phrase(phrase, level).unwrap().edges().to_vec())
                .collect()
        })
        .collect();
    (prepared, source, variants)
}

#[test]
fn actual_capture_adapts_future_program_and_human_ownership_together_without_replaying_prefix() {
    let (prepared, song, variants) = prepared();
    let original = (*song).clone();
    let (boundary, control) = Fake::new(&Mapping::Virtual.preparation());
    let mut run = core::Running::arm(prepared, boundary).unwrap();
    let zero = START_WAIT_NS + 400_000_000;
    let token = Token::fixture(GENERATION, 7);
    let mut sequence = 0;
    let mut inputs = 0;
    let mut next_note = 0;
    let mut finished = false;
    for ms in (0..=94_000).step_by(10) {
        let now = ms * 1_000_000;
        while let Some(note) = song.notes.get(next_note) {
            let at = zero + note.start_us * 1000;
            if at > now {
                break;
            }
            if note.start_us >= 24_000_000 && run.session().assigned()[next_note] {
                sequence += 1;
                inputs += 1;
                control
                    .capture
                    .borrow_mut()
                    .push_back(CapturedEdge::fixture(
                        token,
                        sequence,
                        at,
                        Some(note.pitch),
                        true,
                    ));
            }
            next_note += 1;
        }
        control.now.set(now);
        if run.poll(run.context()).unwrap() {
            finished = true;
            break;
        }
    }
    assert!(finished);
    let current = run.context();
    let closed = run.close(current, EndReason::Normal);
    assert!(closed.failure.is_none());
    assert_eq!(closed.take.outcome, ReviewOutcome::Completed);
    assert!(closed.output.program_clean() && closed.output.lease_clean());
    assert_eq!(control.cleanup_count.get(), 1);
    assert!(
        closed.take.snapshot.is_none(),
        "the fixed archive codec must not accept this adaptive game take"
    );
    assert!(closed.take.archive_error.is_some());
    assert_eq!(closed.take.session.score().results.hits(), inputs);
    assert!(!closed.take.session.events().is_empty());
    let levels: Vec<_> = closed.commits.iter().map(|phrase| phrase.level).collect();
    assert_eq!(
        &levels[..4],
        &[Level::Medium, Level::Medium, Level::Easy, Level::Easy]
    );
    assert!(levels[4..].iter().all(|&level| level == Level::Medium));
    assert!(levels.iter().all(|&level| level <= Level::Medium));
    assert_eq!(closed.commits.len(), 8);
    assert_eq!(
        closed
            .commits
            .iter()
            .map(|commit| commit.level)
            .collect::<Vec<_>>(),
        levels
    );
    assert!(!closed.revisions.is_empty());
    assert!(closed.revisions.len() <= 256);
    let expected: Vec<_> = levels
        .iter()
        .enumerate()
        .flat_map(|(phrase, &level)| {
            variants[phrase][level as usize].iter().map(|edge| {
                (
                    PhysicalKey(u16::from(edge.code)),
                    if edge.down { Edge::Down } else { Edge::Up },
                )
            })
        })
        .collect();
    assert_eq!(
        *control.calls.borrow(),
        expected,
        "exact selected program edges, with no human echo or replaced-prefix replay"
    );
    assert_eq!(closed.scheduler.delivered, expected.len());
    assert_eq!(closed.scheduler.processed, closed.scheduler.total);
    assert_eq!(closed.scheduler.skipped, 0);
    assert_eq!(closed.take.session.speed(), 100);
    assert_eq!(*song, original);
    let program_ids: std::collections::BTreeSet<_> = levels
        .iter()
        .enumerate()
        .flat_map(|(phrase, &level)| variants[phrase][level as usize].iter())
        .filter(|edge| edge.down)
        .filter_map(|edge| edge.note_id)
        .collect();
    for (id, &human) in closed.take.session.assigned().iter().enumerate() {
        assert_eq!(
            human,
            !program_ids.contains(&(id as u64)),
            "Session and actual program owner disagree at {id}"
        );
    }
    assert_eq!(
        closed.take.session.score().results.expected(),
        closed
            .take
            .session
            .assigned()
            .iter()
            .filter(|&&human| human)
            .count() as u64
    );
}

#[test]
fn adaptive_bad_capture_batch_rejects_its_entire_prefix_before_score_or_output() {
    let (prepared, _, _) = prepared();
    let (boundary, control) = Fake::new(&Mapping::Virtual.preparation());
    let mut run = core::Running::arm(prepared, boundary).unwrap();
    let at = START_WAIT_NS + 400_000_000;
    let token = Token::fixture(GENERATION, 7);
    control.capture.borrow_mut().extend([
        CapturedEdge::fixture(token, 1, at, Some(60), true),
        CapturedEdge::fixture(token, 3, at, Some(60), true),
    ]);
    control.now.set(at);
    assert!(run.poll(run.context()).is_err());
    assert_eq!(
        run.session().score(),
        pianino_preview::practice::Score::default()
    );
    assert!(run.session().events().is_empty());
    assert!(control.calls.borrow().is_empty());
    let context = run.context();
    let closed = run.close(context, EndReason::Fault);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(closed.take.snapshot.is_none());
    assert_eq!(control.cleanup_count.get(), 1);
}

#[test]
fn adaptive_clean_stop_keeps_actual_partial_score_and_refuses_unversioned_archive() {
    let (prepared, _, _) = prepared();
    let (boundary, control) = Fake::new(&Mapping::Virtual.preparation());
    let mut run = core::Running::arm(prepared, boundary).unwrap();
    for ms in (0..=1150).step_by(10) {
        control.now.set(ms * 1_000_000);
        assert!(!run.poll(run.context()).unwrap());
    }
    assert!(run.session().score().results.miss > 0);
    let partial = run.session().score();
    let context = run.context();
    let closed = run.close(context, EndReason::Cancelled);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(closed.output.program_clean() && closed.output.lease_clean());
    assert_eq!(closed.take.session.score(), partial);
    assert!(closed.take.snapshot.is_none());
    assert!(closed.take.archive_error.is_some());
    assert!(closed.take.session.events().is_empty());
    assert!(closed.take.session.offer().is_none());
    assert_eq!(control.cleanup_count.get(), 1);
}

#[test]
fn adaptive_capture_loss_during_program_hold_preserves_uncertain_cleanup() {
    let (prepared, _, _) = prepared();
    let (boundary, control) = Fake::new(&Mapping::Virtual.preparation());
    let mut run = core::Running::arm(prepared, boundary).unwrap();
    for ms in (0..=1000).step_by(10) {
        control.now.set(ms * 1_000_000);
        assert!(!run.poll(run.context()).unwrap());
    }
    control.fail_capture.set(true);
    assert!(run.poll(run.context()).is_err());
    let context = run.context();
    let closed = run.close(context, EndReason::Fault);
    assert_eq!(closed.take.outcome, ReviewOutcome::Interrupted);
    assert!(!closed.output.program_clean());
    assert!(!closed.output.lease_clean());
    assert!(closed.output.possible_owned() != 0);
    assert!(closed.take.snapshot.is_none());
    assert_eq!(control.cleanup_count.get(), 1);
}
