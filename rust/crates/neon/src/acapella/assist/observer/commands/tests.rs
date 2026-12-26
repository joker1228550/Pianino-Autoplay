use super::*;
use crate::acapella::assist::observer::Stream;

const START: PhysicalKey = PhysicalKey(0x3c);
const PAUSE: PhysicalKey = PhysicalKey(0x3d);
const STOP: PhysicalKey = PhysicalKey(0x3e);
const NOTE: PhysicalKey = PhysicalKey(0x1e);

fn target() -> TargetIdentity {
    TargetIdentity::new(91, 82, 73).unwrap()
}
fn raw(commands: [u16; 3]) -> Stream {
    let mut stream = Stream::new(11, target()).unwrap();
    stream.commands = Some(Queue::new(
        Scope::new(MidiCommands::from_shortcuts(commands)).unwrap(),
    ));
    stream
}
fn admit(stream: &mut Stream, at_ns: u64) -> CommandCursor {
    let snapshot = stream.snapshot(at_ns).unwrap();
    let boundary = stream.drain_commands(&mut Vec::new()).unwrap();
    CommandCursor::admit(snapshot, boundary).unwrap()
}
fn fixture() -> (Stream, CommandCursor) {
    let mut stream = raw([0x71, 0x72, 0x73]);
    let cursor = admit(&mut stream, 0);
    (stream, cursor)
}
fn poll(
    stream: &mut Stream,
    cursor: &mut CommandCursor,
    at_ns: u64,
) -> Result<Option<Command>, String> {
    let snapshot = stream.snapshot(at_ns).map_err(|fault| fault.message())?;
    let mut events = Vec::new();
    let boundary = stream
        .drain_commands(&mut events)
        .map_err(|fault| fault.message())?;
    cursor.reduce(snapshot, boundary, &events, at_ns)
}
fn pulse(stream: &mut Stream, at_ns: u64, key: PhysicalKey, origin: Origin) {
    stream.record(at_ns, key, Edge::Down, origin);
    stream.record(at_ns + 1, key, Edge::Up, origin);
}

#[test]
fn every_short_command_is_kept_on_the_first_read_after_admission() {
    for (key, expected) in [
        (START, Command::Start),
        (PAUSE, Command::Pause),
        (STOP, Command::Stop),
    ] {
        let (mut stream, mut cursor) = fixture();
        pulse(&mut stream, 1, key, Origin::Physical);
        assert_eq!(poll(&mut stream, &mut cursor, 3).unwrap(), Some(expected));
        assert_eq!(poll(&mut stream, &mut cursor, 4).unwrap(), None);
    }
}

#[test]
fn pre_admission_repeat_or_complete_tap_never_becomes_a_new_command() {
    let mut stream = raw([0x71, 0x72, 0x73]);
    // The first visible Down may be an auto-repeat of a pre-hook hold.
    // Admission cannot identify that first edge, so discards this prefix.
    stream.record(1, START, Edge::Down, Origin::Physical);
    stream.record(2, START, Edge::Down, Origin::Physical);
    stream.record(3, START, Edge::Up, Origin::Physical);
    let mut cursor = admit(&mut stream, 4);
    assert_eq!(poll(&mut stream, &mut cursor, 5).unwrap(), None);
    pulse(&mut stream, 6, START, Origin::Physical);
    assert_eq!(
        poll(&mut stream, &mut cursor, 8).unwrap(),
        Some(Command::Start)
    );
}

#[test]
fn a_held_baseline_is_a_veto_and_never_a_command_seed() {
    let mut stream = raw([0x71, 0x72, 0x73]);
    stream.record(1, START, Edge::Down, Origin::Physical);
    let snapshot = stream.snapshot(2).unwrap();
    let boundary = stream.drain_commands(&mut Vec::new()).unwrap();
    assert!(CommandCursor::admit(snapshot, boundary).is_err());
    stream.record(3, START, Edge::Up, Origin::Physical);
    let mut cursor = admit(&mut stream, 4);
    assert_eq!(poll(&mut stream, &mut cursor, 5).unwrap(), None);
    // A held snapshot alone, with no edge, cannot manufacture Stop.
    let mut snapshot = stream.snapshot(6).unwrap();
    snapshot.held.set(STOP, true).unwrap();
    let boundary = stream.drain_commands(&mut Vec::new()).unwrap();
    assert_eq!(cursor.reduce(snapshot, boundary, &[], 6).unwrap(), None);
}

#[test]
fn stop_wins_every_order_of_pending_start_pause_and_stop() {
    for order in [
        [START, PAUSE, STOP],
        [START, STOP, PAUSE],
        [PAUSE, START, STOP],
        [PAUSE, STOP, START],
        [STOP, START, PAUSE],
        [STOP, PAUSE, START],
    ] {
        let (mut stream, mut cursor) = fixture();
        for (i, key) in order.into_iter().enumerate() {
            pulse(&mut stream, i as u64 * 2 + 1, key, Origin::Physical);
        }
        assert_eq!(
            poll(&mut stream, &mut cursor, 7).unwrap(),
            Some(Command::Stop)
        );
        assert_eq!(poll(&mut stream, &mut cursor, 8).unwrap(), None);
    }
    let (mut stream, mut cursor) = fixture();
    pulse(&mut stream, 1, PAUSE, Origin::Physical);
    pulse(&mut stream, 3, START, Origin::Physical);
    assert_eq!(
        poll(&mut stream, &mut cursor, 5).unwrap(),
        Some(Command::Pause)
    );
}

#[test]
fn physical_repeat_and_injected_up_cannot_create_another_command() {
    let (mut stream, mut cursor) = fixture();
    stream.record(1, STOP, Edge::Down, Origin::Physical);
    assert_eq!(
        poll(&mut stream, &mut cursor, 2).unwrap(),
        Some(Command::Stop)
    );
    stream.record(3, STOP, Edge::Up, Origin::Injected);
    stream.record(4, STOP, Edge::Down, Origin::Physical);
    pulse(&mut stream, 5, START, Origin::Injected);
    assert_eq!(poll(&mut stream, &mut cursor, 7).unwrap(), None);
    assert!(stream.held.contains(STOP));
    stream.record(8, STOP, Edge::Up, Origin::Physical);
    pulse(&mut stream, 9, STOP, Origin::Physical);
    assert_eq!(
        poll(&mut stream, &mut cursor, 11).unwrap(),
        Some(Command::Stop)
    );
}

#[test]
fn modifiers_are_read_at_the_physical_edge_even_if_released_before_poll() {
    for code in [0x1d, 0xe01d, 0x38, 0xe038, 0xe05b, 0xe05c] {
        let (mut stream, mut cursor) = fixture();
        let modifier = PhysicalKey(code);
        stream.record(1, modifier, Edge::Down, Origin::Physical);
        pulse(&mut stream, 2, STOP, Origin::Physical);
        stream.record(4, modifier, Edge::Up, Origin::Physical);
        assert_eq!(poll(&mut stream, &mut cursor, 5).unwrap(), None);
        pulse(&mut stream, 6, STOP, Origin::Physical);
        assert_eq!(
            poll(&mut stream, &mut cursor, 8).unwrap(),
            Some(Command::Stop)
        );
    }
    // Shift belongs to the musical owner and retains the existing policy.
    let (mut stream, mut cursor) = fixture();
    stream.record(1, PhysicalKey(0x2a), Edge::Down, Origin::Physical);
    pulse(&mut stream, 2, STOP, Origin::Physical);
    assert_eq!(
        poll(&mut stream, &mut cursor, 4).unwrap(),
        Some(Command::Stop)
    );
}

#[test]
fn command_music_and_current_reads_have_independent_cursors() {
    for music_first in [false, true] {
        let (mut stream, mut cursor) = fixture();
        pulse(&mut stream, 1, NOTE, Origin::Physical);
        pulse(&mut stream, 3, PAUSE, Origin::Physical);
        assert_eq!(stream.snapshot(5).unwrap().through_sequence, 4);
        let mut music = Vec::new();
        if music_first {
            stream.drain(&mut music);
        }
        assert_eq!(
            poll(&mut stream, &mut cursor, 6).unwrap(),
            Some(Command::Pause)
        );
        if !music_first {
            stream.drain(&mut music);
        }
        assert_eq!(
            music.iter().map(|event| event.sequence).collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        // An event after command capture survives a later musical drain.
        pulse(&mut stream, 7, STOP, Origin::Physical);
        stream.drain(&mut music);
        assert_eq!(
            music.iter().map(|event| event.sequence).collect::<Vec<_>>(),
            [5, 6]
        );
        assert_eq!(
            poll(&mut stream, &mut cursor, 9).unwrap(),
            Some(Command::Stop)
        );
        assert_eq!(stream.snapshot(10).unwrap().through_sequence, 6);
    }
}

#[test]
fn command_overflow_is_terminal_even_with_continuous_musical_drain() {
    let (mut stream, mut cursor) = fixture();
    let mut music = Vec::new();
    for i in 0..MAX_INPUT_EVENTS {
        stream.record(
            i as u64 + 1,
            STOP,
            if i % 2 == 0 { Edge::Down } else { Edge::Up },
            Origin::Physical,
        );
        stream.drain(&mut music);
    }
    assert_eq!(stream.commands.as_ref().unwrap().count, MAX_INPUT_EVENTS);
    assert_eq!(stream.count, 0);
    assert_eq!(stream.snapshot(257).unwrap().through_sequence, 256);
    stream.record(258, STOP, Edge::Down, Origin::Physical);
    assert_eq!(stream.snapshot(259), Err(Fault::Overflow));
    assert!(!stream.held.contains(STOP));
    assert_eq!(stream.sequence, 256);
    assert!(poll(&mut stream, &mut cursor, 260).is_err());
    assert!(stream.drain_commands(&mut Vec::new()).is_err());
}

#[test]
fn full_command_capacity_is_valid_before_the_next_event_would_overflow() {
    let (mut stream, mut cursor) = fixture();
    for i in 0..MAX_INPUT_EVENTS {
        stream.record(
            i as u64 + 1,
            STOP,
            if i % 2 == 0 { Edge::Down } else { Edge::Up },
            Origin::Physical,
        );
        stream.drain(&mut Vec::new());
    }
    assert_eq!(
        poll(&mut stream, &mut cursor, 257).unwrap(),
        Some(Command::Stop)
    );
    pulse(&mut stream, 258, PAUSE, Origin::Physical);
    assert_eq!(
        poll(&mut stream, &mut cursor, 260).unwrap(),
        Some(Command::Pause)
    );
}

#[test]
fn unconfigured_music_never_fills_transport_queue_and_disabled_slots_stay_disabled() {
    let mut stream = raw([0, 0x72, 0]);
    let mut cursor = admit(&mut stream, 0);
    for i in 0..512 {
        pulse(&mut stream, i * 2 + 1, NOTE, Origin::Physical);
        stream.drain(&mut Vec::new());
    }
    assert_eq!(stream.commands.as_ref().unwrap().count, 0);
    pulse(&mut stream, 1025, STOP, Origin::Physical);
    pulse(&mut stream, 1027, START, Origin::Physical);
    assert_eq!(poll(&mut stream, &mut cursor, 1029).unwrap(), None);
    pulse(&mut stream, 1030, PAUSE, Origin::Physical);
    assert_eq!(
        poll(&mut stream, &mut cursor, 1032).unwrap(),
        Some(Command::Pause)
    );
    assert!(Scope::new(MidiCommands::from_shortcuts([0x71, 0x71, 0x73])).is_err());
    assert!(Scope::new(MidiCommands::from_shortcuts([0x171, 0x72, 0x73])).is_err());
    let mut unconfigured = Stream::new(11, target()).unwrap();
    assert!(unconfigured.drain_commands(&mut Vec::new()).is_err());
}

#[test]
fn focus_clock_and_gap_failure_never_yield_the_pending_stop_prefix() {
    for fault in [
        Fault::Focus,
        Fault::Clock,
        super::super::continuous(0, 50_000_001).unwrap_err(),
        Fault::Closed,
        Fault::Cleanup,
    ] {
        let (mut stream, mut cursor) = fixture();
        pulse(&mut stream, 1, STOP, Origin::Physical);
        stream.fail(fault);
        assert!(poll(&mut stream, &mut cursor, 3).is_err());
        stream.drain(&mut Vec::new());
        stream.record(4, STOP, Edge::Down, Origin::Physical);
        assert_eq!(stream.snapshot(5), Err(fault));
        assert!(stream.drain_commands(&mut Vec::new()).is_err());
    }
}

#[test]
fn cursor_rejects_foreign_scope_session_target_gaps_replay_and_malformed_tail() {
    for mutation in 0..16 {
        let (mut stream, mut cursor) = fixture();
        pulse(&mut stream, 1, STOP, Origin::Physical);
        let mut snapshot = stream.snapshot(3).unwrap();
        let mut events = Vec::new();
        let mut boundary = stream.drain_commands(&mut events).unwrap();
        match mutation {
            0 => snapshot.session += 1,
            1 => snapshot.target = TargetIdentity::new(92, 82, 73).unwrap(),
            2 => boundary.scope.generation += 1,
            3 => boundary.scope.keys.swap(0, 2),
            4 => boundary.after_sequence += 1,
            5 => snapshot.through_sequence = 1,
            6 => events[1].physical.session += 1,
            7 => events[1].physical.target = TargetIdentity::new(91, 83, 73).unwrap(),
            8 => events[1].physical.sequence = events[0].physical.sequence,
            9 => events[1].physical.at_ns = 4,
            10 => events[1].physical.at_ns = 0,
            11 => events[1].physical.key = NOTE,
            12 => events[1].physical.origin = Origin::Unknown,
            13 => events[1].physical.repeat = true,
            14 => events[1].held.set(STOP, true).unwrap(),
            15 => {
                events[1].physical.origin = Origin::Injected;
                events[1].physical.repeat = true;
            }
            _ => unreachable!(),
        }
        assert!(
            cursor.reduce(snapshot, boundary, &events, 3).is_err(),
            "mutation {mutation}"
        );
        // Even a valid following batch cannot revive a faulted cursor.
        pulse(&mut stream, 4, STOP, Origin::Physical);
        assert!(poll(&mut stream, &mut cursor, 6).is_err());
    }
}

#[test]
fn same_session_reinstalled_observer_cannot_reuse_old_cursor() {
    let (_, mut old) = fixture();
    let (mut replacement, _) = fixture();
    pulse(&mut replacement, 1, STOP, Origin::Physical);
    assert!(poll(&mut replacement, &mut old, 3).is_err());
}

#[test]
fn snapshot_freshness_clock_and_cursor_replay_are_checked_at_boundaries() {
    for delta in [MAX_AGE_NS, MAX_AGE_NS + 1] {
        let (mut stream, mut cursor) = fixture();
        pulse(&mut stream, 1, STOP, Origin::Physical);
        let snapshot = stream.snapshot(3).unwrap();
        let mut events = Vec::new();
        let boundary = stream.drain_commands(&mut events).unwrap();
        let result = cursor.reduce(snapshot, boundary, &events, 3 + delta);
        assert_eq!(result.is_ok(), delta == MAX_AGE_NS);
        if result.is_ok() {
            assert_eq!(result.unwrap(), Some(Command::Stop));
            assert!(
                cursor
                    .reduce(snapshot, boundary, &events, 3 + delta)
                    .is_err()
            );
        }
    }
    let (mut stream, mut cursor) = fixture();
    let snapshot = stream.snapshot(3).unwrap();
    let boundary = stream.drain_commands(&mut Vec::new()).unwrap();
    assert!(cursor.reduce(snapshot, boundary, &[], 2).is_err());
    let (mut stream, mut cursor) = fixture();
    assert_eq!(poll(&mut stream, &mut cursor, 10).unwrap(), None);
    let mut snapshot = stream.snapshot(11).unwrap();
    let boundary = stream.drain_commands(&mut Vec::new()).unwrap();
    snapshot.at_ns = 9;
    assert!(cursor.reduce(snapshot, boundary, &[], 11).is_err());
}
