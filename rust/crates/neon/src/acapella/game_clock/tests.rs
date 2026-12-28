use super::*;
use crate::{acapella::scheduler::KeyPlan, keys::Mapping};
use pianino_assist::{Grade, fixed::Assignment};
use pianino_preview::practice::Session;
use std::sync::atomic::AtomicBool;

const READY: u64 = 1_000_000_000;
const START: u64 = 2_000_000_000;

fn token() -> Token {
    Token::fixture(17, 3)
}

fn watermark(at_ns: u64) -> Watermark {
    Watermark::fixture(token(), at_ns)
}

fn edge(sequence: u64, at_ns: u64, pitch: Option<u8>, down: bool) -> CapturedEdge {
    CapturedEdge::fixture(token(), sequence, at_ns, pitch, down)
}

fn vlq(mut value: u64, bytes: &mut Vec<u8>) {
    let mut out = [0u8; 10];
    let mut at = out.len() - 1;
    out[at] = (value & 127) as u8;
    value >>= 7;
    while value != 0 {
        at -= 1;
        out[at] = (value & 127) as u8 | 128;
        value >>= 7;
    }
    bytes.extend_from_slice(&out[at..]);
}

/// Original technical fixture: a bass hold and eight isolated repeated
/// attacks. No external composition, recording or physical input is used.
fn fixture(
    offset_ms: f64,
    human_bass: bool,
    rest_ms: u64,
    shifted: bool,
) -> (Session, PreparedGameFixed) {
    let (_, session, prepared) = fixture_complete(offset_ms, human_bass, rest_ms, shifted);
    (session, prepared)
}

pub(crate) fn fixture_project(
    human_bass: bool,
    rest_ms: u64,
    shifted: bool,
) -> pianino_midi::Project {
    let bass_pitch = if shifted && !human_bass { 37 } else { 36 };
    let bass_end = if shifted { 20 } else { 4500 };
    let mut events = vec![
        (0, [0x90, bass_pitch, 70]),
        (bass_end, [0x80, bass_pitch, 0]),
    ];
    let mut end = 0;
    for index in 0..8 {
        let start = 500 + index * 600;
        let pitch = if shifted && human_bass && index == 7 {
            61
        } else {
            60
        };
        end = start + if index == 7 && !human_bass { 1 } else { 20 };
        events.push((start, [0x90, pitch, 80]));
        events.push((end, [0x80, pitch, 0]));
    }
    events.sort_unstable_by_key(|(tick, bytes)| (*tick, bytes[0]));
    let mut track = vec![0, 255, 81, 3, 0x0f, 0x42, 0x40]; // 1 ms per tick.
    let mut previous = 0;
    for (tick, bytes) in events {
        vlq(tick - previous, &mut track);
        track.extend(bytes);
        previous = tick;
    }
    vlq(end + rest_ms - previous, &mut track);
    track.extend([255, 47, 0]);
    let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\x03\xe8MTrk".to_vec();
    midi.extend((track.len() as u32).to_be_bytes());
    midi.extend(track);
    pianino_midi::Project::new(&midi).unwrap()
}

/// Original nine-note timing exercise with either the Human bass or the
/// Program's last repeated note holding through the source's final tick.
pub(crate) fn adaptive_tail_song(human_tail: bool, rest_ticks: u64) -> pianino_midi::Song {
    let mut events = vec![
        (0, [0x90, 36, 70]),
        (if human_tail { 4800 } else { 4500 }, [0x80, 36, 0]),
    ];
    for index in 0..8 {
        let start = 500 + index * 600;
        let end = if index == 7 && !human_tail {
            4800
        } else {
            start + 20
        };
        events.push((start, [0x90, 60, 80]));
        events.push((end, [0x80, 60, 0]));
    }
    events.sort_unstable_by_key(|(tick, bytes)| (*tick, bytes[0]));
    // Fractional microseconds per tick exercise the original LocalPlan and
    // frame-rounded physical scheduler without assuming they are identical.
    let mut track = vec![0, 255, 81, 3, 0x0f, 0x42, 0x43];
    let mut previous = 0;
    for (tick, bytes) in events {
        vlq(tick - previous, &mut track);
        track.extend(bytes);
        previous = tick;
    }
    vlq(rest_ticks, &mut track);
    track.extend([255, 47, 0]);
    let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\x03\xe8MTrk".to_vec();
    midi.extend((track.len() as u32).to_be_bytes());
    midi.extend(track);
    pianino_midi::Project::new(&midi).unwrap().song().clone()
}

pub(crate) fn fixture_complete(
    offset_ms: f64,
    human_bass: bool,
    rest_ms: u64,
    shifted: bool,
) -> (pianino_midi::Song, Session, PreparedGameFixed) {
    let song = fixture_project(human_bass, rest_ms, shifted).song().clone();
    let rows: Vec<_> = song
        .notes
        .iter()
        .enumerate()
        .map(|(index, note)| {
            let human = if human_bass { index == 0 } else { index == 8 };
            Assignment {
                id: index as i64 + 1,
                pitch: i32::from(note.pitch),
                key: if note.pitch < 40 { 49 } else { 84 },
                modifier: if note.pitch == 37 || note.pitch == 61 {
                    16
                } else {
                    0
                },
                key_position: if note.pitch < 40 { 0 } else { 14 },
                start_ms: note.start_us as f64 / 1000.0,
                duration_ms: (note.end_us - note.start_us) as f64 / 1000.0,
                owner: i32::from(!human),
                auto_supported: true,
            }
        })
        .collect();
    let mut session = Session::new(&song, "medium", 100).unwrap();
    session.restart_virtual(100, &rows).unwrap();
    session.stage_skill(offset_ms).unwrap();
    let prepared = session
        .prepare_game_fixed_virtual(
            &song,
            &Mapping::Virtual.preparation(),
            (offset_ms, 0),
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(prepared.plan().part().report().human, 1);
    assert_eq!(prepared.plan().part().report().program, 8);
    (song, session, prepared)
}

fn timeline(prepared: &PreparedGameFixed, lead_ms: u16) -> Timeline {
    KeyPlan::prepare_fixed_game_session(prepared, lead_ms, &AtomicBool::new(false))
        .unwrap()
        .timeline()
}

fn clock(prepared: &PreparedGameFixed) -> GameClock {
    GameClock::new(
        prepared,
        timeline(prepared, 400),
        watermark(READY),
        &[],
        START,
    )
    .unwrap()
}

fn source_ns(clock: &GameClock, frame: u64) -> u64 {
    absolute_ns(clock.start_at_ns(), clock.source_lead_frames() + frame).unwrap()
}

#[test]
fn readiness_does_not_confuse_hook_origin_with_transport_start_or_drop_input() {
    let (_, prepared) = fixture(0.0, false, 0, false);
    let timeline = timeline(&prepared, 400);
    let clock = GameClock::new(&prepared, timeline, watermark(READY), &[], START).unwrap();
    assert_eq!(clock.token(), token());
    assert_eq!(clock.start_at_ns(), START);
    assert_eq!(
        clock.position(START).unwrap(),
        Position::BeforeSource(-17_640)
    );
    assert_eq!(
        GameClock::new(&prepared, timeline, watermark(READY), &[], READY - 1),
        Err(Error::StartBeforeReady)
    );
    assert_eq!(
        GameClock::new(
            &prepared,
            timeline,
            watermark(READY),
            &[edge(1, READY, Some(60), true)],
            START,
        ),
        Err(Error::NonEmptyReadiness)
    );
    for bad in [Token::fixture(0, 3), Token::fixture(17, 0)] {
        assert_eq!(
            GameClock::new(
                &prepared,
                timeline,
                Watermark::fixture(bad, READY),
                &[],
                START
            ),
            Err(Error::StaleToken)
        );
    }
}

#[test]
fn readiness_and_transport_wait_share_the_signed_session_limit_without_clamping() {
    let (mut session, prepared) = fixture(0.0, true, 0, false);
    let maximum = MAX_REVIEW_PREROLL_FRAMES;
    let largest = timeline(&prepared, u16::MAX);
    assert_eq!(largest.midi_start(), maximum);
    let mut admitted = GameClock::new(&prepared, largest, watermark(READY), &[], READY).unwrap();
    let batch = admitted
        .admit(&[edge(1, READY, Some(36), true)], watermark(READY))
        .unwrap();
    let Position::BeforeSource(frame) = batch.attacks()[0].position() else {
        panic!("the maximum lead must keep its negative position");
    };
    assert_eq!(frame.unsigned_abs(), maximum);
    session.advance_game_pre_roll(frame).unwrap();
    assert_eq!(
        session
            .press_game_pre_roll(36, frame)
            .unwrap()
            .unwrap()
            .grade,
        Grade::Wrong
    );
    assert_eq!(session.events()[0].actual_source_frame(), Some(frame));
    assert_eq!(
        GameClock::new(&prepared, largest, watermark(READY), &[], READY + 1),
        Err(Error::PreRollTooLong)
    );

    let ordinary = timeline(&prepared, 400);
    let slack = maximum - ordinary.midi_start();
    let last_wait_ns = u64::try_from(u128::from(slack) * 1_000_000_000 / u128::from(RATE)).unwrap();
    let last_start = READY + last_wait_ns;
    let exact = GameClock::new(&prepared, ordinary, watermark(READY), &[], last_start).unwrap();
    assert_eq!(
        exact.position(READY).unwrap(),
        Position::BeforeSource(-(maximum as i64))
    );
    assert_eq!(
        GameClock::new(&prepared, ordinary, watermark(READY), &[], last_start + 1),
        Err(Error::PreRollTooLong)
    );
    let oversized =
        Timeline::midi_only_with_lead(prepared.source_duration_frames(), maximum + 1).unwrap();
    assert_eq!(
        GameClock::new(&prepared, oversized, watermark(READY), &[], READY),
        Err(Error::PreRollTooLong)
    );
}

#[test]
fn source_duration_and_negative_shift_lead_are_checked_without_retiming() {
    let (_, prepared) = fixture(0.0, false, 1000, true);
    assert_eq!(prepared.plan().required_lead_us(), 8000);
    let good = timeline(&prepared, 8);
    assert_eq!(good.midi_start(), 353);
    assert!(GameClock::new(&prepared, good, watermark(READY), &[], START).is_ok());
    let duration = prepared.source_duration_frames();
    for bad in [
        Timeline::midi_only(duration).unwrap(),
        Timeline::midi_only_with_lead(duration - 1, 353).unwrap(),
        Timeline::new(duration, 1, -400).unwrap(),
    ] {
        assert_eq!(
            GameClock::new(&prepared, bad, watermark(READY), &[], START),
            Err(Error::InvalidTimeline)
        );
    }
    assert!(
        duration > frames_ceil(prepared.plan().source().notes().last().unwrap().end_us).unwrap()
    );
}

#[test]
fn negative_pre_source_positions_keep_their_sign_and_never_advance_frame_zero() {
    let (_, prepared) = fixture(-250.0, true, 0, false);
    let mut clock = clock(&prepared);
    let zero = source_ns(&clock, 0);
    let first = clock
        .admit(
            &[
                edge(1, START - 1, Some(36), true),
                edge(2, START, Some(36), false),
                edge(3, START + 100_000_000, Some(36), true),
            ],
            watermark(zero - 1),
        )
        .unwrap();
    assert_eq!(
        first.attacks()[0].position(),
        Position::BeforeSource(-17_641)
    );
    assert_eq!(
        first.attacks()[1].position(),
        Position::BeforeSource(-13_230)
    );
    assert_eq!(first.frontier(), Position::BeforeSource(-1));
    assert_eq!(first.advance_source_frame(), None);
    assert!(!first.finish_time_ready());
    assert_eq!(prepared.timing(), (-250.0, 0)); // Lead did not alter calibration.
    let zero_batch = clock
        .admit(&[edge(4, zero, Some(36), true)], watermark(zero))
        .unwrap();
    assert_eq!(zero_batch.attacks()[0].position(), Position::InSource(0));
    assert_eq!(zero_batch.advance_source_frame(), Some(0));
}

#[test]
fn captured_negative_attack_reaches_signed_session_without_adding_lead_or_clamping_time() {
    for offset in [0.0, -12.345_678_901] {
        let (mut session, prepared) = fixture(offset, true, 0, false);
        let assigned = session.assigned().to_vec();
        let mut clock = clock(&prepared);
        let zero = source_ns(&clock, 0);
        let batch = clock
            .admit(
                &[
                    edge(1, zero - 40_000_000, Some(36), true),
                    edge(2, zero - 30_000_000, Some(36), false),
                ],
                watermark(zero - 20_000_000),
            )
            .unwrap();
        assert_eq!(batch.attacks().len(), 1);
        assert_eq!(batch.advance_source_frame(), None);
        let attack = batch.attacks()[0];
        let Position::BeforeSource(frame) = attack.position() else {
            panic!("negative capture was clamped to source zero");
        };
        assert_eq!(frame, -1764);
        session.advance_game_pre_roll(frame).unwrap();
        let hit = session
            .press_game_pre_roll(attack.pitch(), frame)
            .unwrap()
            .unwrap();
        assert_eq!(hit.grade, Grade::Perfect);
        assert_eq!(hit.error_ms.unwrap().to_bits(), (-40.0 - offset).to_bits());
        let Position::BeforeSource(frontier) = batch.frontier() else {
            panic!("negative watermark was clamped to source zero");
        };
        assert_eq!(frontier, -882);
        session.advance_game_pre_roll(frontier).unwrap();
        assert_eq!(session.applied_timing(), Some((offset, 0)));
        assert_eq!(session.assigned(), assigned);
        assert_eq!(session.events().len(), 1);
        assert_eq!(session.events()[0].expected_frame, Some(0));
        assert_eq!(session.events()[0].actual_frame, None);
        assert_eq!(session.events()[0].actual_source_frame(), Some(-1764));
        assert_eq!(session.score().results.miss, 0);

        let opened = clock.admit(&[], watermark(zero)).unwrap();
        let source_frame = opened.advance_source_frame().unwrap();
        assert_eq!(source_frame, 0);
        session.advance(source_frame, source_frame).unwrap();
        assert!(session.advance_game_pre_roll(-1).is_err());
        assert_eq!(session.events()[0].actual_source_frame(), Some(-1764));
    }
}

#[test]
fn last_short_human_note_remains_open_after_musical_eof_and_scores_at_inclusive_boundary() {
    let (mut premature, original) = fixture(250.0, false, 0, false);
    let eof = original.source_duration_frames();
    premature.advance(eof, eof).unwrap();
    premature.finish().unwrap();
    assert_eq!(premature.score().results.miss, 1); // Existing finish has no own grace.

    let (mut session, prepared) = fixture(250.0, false, 0, false);
    let mut clock = clock(&prepared);
    let last = 4700 * u64::from(RATE) / 1000;
    let boundary = last + 380 * u64::from(RATE) / 1000;
    assert_eq!(clock.terminal_source_frame(), boundary + 1);
    let at_ns = source_ns(&clock, boundary);
    let batch = clock
        .admit(&[edge(1, at_ns, Some(60), true)], watermark(at_ns))
        .unwrap();
    assert!(batch.musical_eof_elapsed());
    assert!(batch.program_tail_elapsed());
    assert!(!batch.finish_time_ready());
    assert_eq!(batch.attacks()[0].position(), Position::InSource(boundary));
    assert_eq!(batch.advance_source_frame(), Some(boundary));
    session.advance(boundary, boundary).unwrap();
    let hit = session.press(60, boundary).unwrap().unwrap();
    assert_eq!(hit.grade, Grade::Good);
    assert_eq!(hit.error_ms, Some(130.0));
    let done = clock
        .admit(&[], watermark(clock.terminal_ns() + 1))
        .unwrap();
    assert!(done.finish_time_ready());
    let final_frame = done.advance_source_frame().unwrap();
    session.advance(final_frame, final_frame).unwrap();
    session.finish().unwrap();
    assert_eq!(session.score().results.good, 1);
    assert_eq!(session.score().results.miss, 0);
}

#[test]
fn extreme_and_fractional_offsets_leave_at_least_one_frame_after_the_actual_session_window() {
    for offset in [-250.0, -130.0, -0.125, 0.0, 1.234_567_890_123, 130.0, 250.0] {
        let (mut session, prepared) = fixture(offset, false, 0, false);
        let clock = clock(&prepared);
        let boundary = ((4700.0 + offset + 130.0) * f64::from(RATE) / 1000.0).floor() as u64;
        assert!(clock.terminal_source_frame() > boundary, "offset={offset}");
        session.advance(boundary, boundary).unwrap();
        let hit = session.press(60, boundary).unwrap().unwrap();
        assert_eq!(hit.grade, Grade::Good, "offset={offset}, hit={hit:?}");
        assert_eq!(session.score().results.miss, 0, "offset={offset}");

        let (mut expired, _) = fixture(offset, false, 0, false);
        let terminal = clock.terminal_source_frame();
        expired.advance(terminal, terminal).unwrap();
        assert_eq!(expired.score().results.miss, 1, "offset={offset}");
    }
}

#[test]
fn equality_at_terminal_watermark_is_not_input_completeness() {
    let (_, prepared) = fixture(250.0, false, 0, false);
    let mut clock = clock(&prepared);
    let terminal = clock.terminal_ns();
    let same = clock.admit(&[], watermark(terminal)).unwrap();
    assert!(!same.finish_time_ready());
    // The observer explicitly permits a future callback at the previous
    // watermark. It is classified after the scoring terminal, not replayed.
    let later = clock
        .admit(
            &[edge(1, terminal, Some(60), true)],
            watermark(terminal + 1),
        )
        .unwrap();
    assert!(later.finish_time_ready());
    assert_eq!(
        later.attacks()[0].position(),
        Position::AfterTerminal(clock.terminal_source_frame())
    );
    assert_eq!(
        later.advance_source_frame(),
        Some(clock.terminal_source_frame())
    );
}

#[test]
fn complete_rest_tail_is_preserved_independently_of_last_human_attack() {
    let (_, prepared) = fixture(250.0, false, 2000, false);
    let mut clock = clock(&prepared);
    assert_eq!(
        clock.terminal_source_frame(),
        prepared.source_duration_frames()
    );
    let last = 4700 * u64::from(RATE) / 1000;
    let still_rest = clock
        .admit(&[], watermark(source_ns(&clock, last + u64::from(RATE))))
        .unwrap();
    assert!(!still_rest.musical_eof_elapsed());
    assert!(!still_rest.finish_time_ready());
    let done = clock
        .admit(&[], watermark(clock.terminal_ns() + 1))
        .unwrap();
    assert!(done.musical_eof_elapsed());
    assert!(done.finish_time_ready());
}

#[test]
fn program_shift_tail_uses_the_actual_joint_scheduler_rounding() {
    let (_, prepared) = fixture(0.0, true, 0, true);
    let plan = KeyPlan::prepare_fixed_game_session(&prepared, 1, &AtomicBool::new(false)).unwrap();
    let timeline = plan.timeline();
    assert_eq!(timeline.midi_start(), 45);
    // At a 1 ms origin the last Shift release needs 352 more source frames.
    // KeyPlan then retains one further frame for draining that final edge.
    // Recomputing ceil(8 ms) + drain independently would add a 354th frame.
    let last_edge = plan.events().last().unwrap().frame;
    assert_eq!(
        last_edge - timeline.midi_start() - timeline.midi_frames(),
        352
    );
    assert_eq!(timeline.duration(), last_edge + 1);
    assert_eq!(
        timeline.duration() - timeline.midi_start() - timeline.midi_frames(),
        353
    );
    let mut clock = GameClock::new(&prepared, timeline, watermark(READY), &[], START).unwrap();
    let at_eof = absolute_ns(START, timeline.midi_start() + timeline.midi_frames()).unwrap();
    let eof = clock.admit(&[], watermark(at_eof)).unwrap();
    assert!(eof.musical_eof_elapsed());
    assert!(!eof.program_tail_elapsed());
    assert!(!eof.finish_time_ready());
    let exact = clock.admit(&[], watermark(clock.terminal_ns())).unwrap();
    assert!(exact.program_tail_elapsed());
    assert!(!exact.finish_time_ready());
    let done = clock
        .admit(&[], watermark(clock.terminal_ns() + 1))
        .unwrap();
    assert!(done.finish_time_ready());
}

#[test]
fn bad_batch_never_exposes_a_valid_prefix_or_changes_the_cursor() {
    let (_, prepared) = fixture(0.0, false, 0, false);
    let clock = clock(&prepared);
    let at = source_ns(&clock, 100);
    let good = edge(1, at, Some(60), true);
    let other = Token::fixture(17, 2);
    let cases = [
        (vec![good], Watermark::fixture(other, at), Error::StaleToken),
        (
            vec![
                good,
                CapturedEdge::fixture(other, 2, at + 1, Some(60), true),
            ],
            watermark(at + 1),
            Error::StaleToken,
        ),
        (
            vec![good, edge(3, at + 1, Some(60), true)],
            watermark(at + 1),
            Error::Sequence,
        ),
        (
            vec![good, edge(2, at - 1, Some(60), true)],
            watermark(at + 1),
            Error::ClockReversed,
        ),
        (
            vec![good, edge(2, at + 2, Some(60), true)],
            watermark(at + 1),
            Error::BeyondWatermark,
        ),
        (
            vec![good, edge(2, at + 1, Some(255), false)],
            watermark(at + 1),
            Error::InvalidEvent,
        ),
        (vec![], watermark(READY - 1), Error::ClockReversed),
        (
            vec![edge(1, READY - 1, Some(60), true)],
            watermark(READY),
            Error::ClockReversed,
        ),
    ];
    for (edges, through, expected) in cases {
        let mut candidate = clock.clone();
        assert_eq!(candidate.admit(&edges, through), Err(expected));
        assert_eq!(
            candidate, clock,
            "rejected batch changed cursor: {expected:?}"
        );
        assert_eq!(
            candidate
                .admit(&[good], watermark(at))
                .unwrap()
                .attacks()
                .len(),
            1
        );
    }
}

#[test]
fn shift_and_release_sequences_are_validated_but_only_note_attacks_are_exposed() {
    let (_, prepared) = fixture(0.0, false, 0, false);
    let mut clock = clock(&prepared);
    let at = source_ns(&clock, 100);
    let edges = [
        edge(1, at, None, true),
        edge(2, at, Some(61), true),
        edge(3, at + 1, None, false),
        edge(4, at + 2, Some(61), false),
        edge(5, at + 3, Some(60), true),
    ];
    let first = clock.admit(&edges, watermark(at + 10)).unwrap();
    assert_eq!(
        first
            .attacks()
            .iter()
            .map(|a| (a.sequence(), a.pitch(), a.at_ns()))
            .collect::<Vec<_>>(),
        [(2, 61, at), (5, 60, at + 3)]
    );
    let next = clock
        .admit(&[edge(6, at + 10, Some(60), false)], watermark(at + 10))
        .unwrap();
    assert!(next.attacks().is_empty());
    assert_eq!(next.watermark().through_ns(), at + 10);
    let before = clock.clone();
    assert_eq!(
        clock.admit(&[edge(7, at + 9, Some(60), true)], watermark(at + 11)),
        Err(Error::ClockReversed)
    );
    assert_eq!(clock, before);
}

#[test]
fn pending_plus_queue_capacity_is_bounded_without_rejecting_a_valid_inbox_batch() {
    let (_, prepared) = fixture(0.0, false, 0, false);
    let mut clock = clock(&prepared);
    let edges: Vec<_> = (1..=MAX_BATCH + 1)
        .map(|sequence| edge(sequence as u64, READY, None, false))
        .collect();
    let before = clock.clone();
    assert_eq!(
        clock.admit(&edges, watermark(READY)),
        Err(Error::BatchTooLarge)
    );
    assert_eq!(clock, before);
    let batch = clock.admit(&edges[..MAX_BATCH], watermark(READY)).unwrap();
    assert!(batch.attacks().is_empty());
    assert_eq!(clock.last_sequence, MAX_BATCH as u64);
}

#[test]
fn absolute_clock_overflow_refuses_and_a_late_watermark_never_advances_past_terminal() {
    let (_, prepared) = fixture(0.0, false, 0, false);
    assert_eq!(
        GameClock::new(
            &prepared,
            timeline(&prepared, 400),
            watermark(READY),
            &[],
            u64::MAX
        ),
        Err(Error::Overflow)
    );
    let mut clock = clock(&prepared);
    let through = clock.terminal_ns() + 1_000_000_000;
    let batch = clock.admit(&[], watermark(through)).unwrap();
    assert!(
        matches!(batch.frontier(), Position::AfterTerminal(frame) if frame > clock.terminal_source_frame())
    );
    assert_eq!(
        batch.advance_source_frame(),
        Some(clock.terminal_source_frame())
    );
    assert!(batch.finish_time_ready());
    let advanced = source_ns(&clock, batch.advance_source_frame().unwrap());
    assert!(advanced < batch.watermark().through_ns());
}
