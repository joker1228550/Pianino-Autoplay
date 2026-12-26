use super::*;

fn target() -> TargetIdentity {
    TargetIdentity::new(91, 82, 73).unwrap()
}
fn stream() -> Stream {
    Stream::new(11, target()).unwrap()
}
const A: PhysicalKey = PhysicalKey(0x1e);
const LOOP_GAP: Fault = Fault::Gap(GapObservation::LoopInterval {
    previous_ns: 100,
    current_ns: 50_000_101,
});

#[test]
fn transport_keeps_a_complete_short_f4_pulse_between_polls() {
    use crate::acapella::{live_input::Command, midi_only::MidiCommands};
    let commands = MidiCommands::from_shortcuts([0x71, 0x72, 0x73]);
    let mut stream = stream();
    stream.commands = Some(commands::Queue::new(
        commands::Scope::new(commands).unwrap(),
    ));
    let mut events = Vec::new();
    let before = stream.snapshot(0).unwrap();
    let boundary = stream.drain_commands(&mut events).unwrap();
    let mut controls = CommandCursor::admit(before, boundary).unwrap();
    stream.record(1, PhysicalKey(0x3e), Edge::Down, Origin::Physical);
    stream.record(2, PhysicalKey(0x3e), Edge::Up, Origin::Physical);
    let after = stream.snapshot(3).unwrap();
    assert!(!after.held.contains(PhysicalKey(0x3e)));
    let boundary = stream.drain_commands(&mut events).unwrap();
    assert_eq!(
        controls.reduce(after, boundary, &events, 3).unwrap(),
        Some(Command::Stop),
    );
}

#[test]
fn physical_repeat_requires_release_before_a_fresh_down() {
    let mut s = stream();
    s.record(1, A, Edge::Down, Origin::Physical);
    s.record(2, A, Edge::Down, Origin::Physical);
    s.record(3, A, Edge::Up, Origin::Physical);
    s.record(4, A, Edge::Down, Origin::Physical);
    let snapshot = s.snapshot(5).unwrap();
    let mut events = Vec::with_capacity(MAX_INPUT_EVENTS);
    s.drain(&mut events);
    assert_eq!(
        events.iter().map(|event| event.repeat).collect::<Vec<_>>(),
        [false, true, false, false]
    );
    assert!(snapshot.held.contains(A));
    assert_eq!(snapshot.session, 11);
    assert_eq!(snapshot.target, target());
    assert_eq!(snapshot.through_sequence, 4);
    assert!(
        events
            .iter()
            .all(|event| event.session == snapshot.session && event.target == snapshot.target)
    );
}

#[test]
fn injected_edges_neither_press_nor_release_physical_keys() {
    let mut s = stream();
    s.record(1, A, Edge::Down, Origin::Injected);
    assert!(!s.snapshot(2).unwrap().held.contains(A));
    s.record(3, A, Edge::Down, Origin::Physical);
    s.record(4, A, Edge::Up, Origin::Injected);
    assert!(s.snapshot(5).unwrap().held.contains(A));
    s.record(6, A, Edge::Up, Origin::Physical);
    let mut events = Vec::new();
    s.drain(&mut events);
    assert_eq!(
        events
            .iter()
            .map(|event| event.sequence)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event.origin == Origin::Injected)
            .count(),
        2
    );
    assert!(!s.snapshot(7).unwrap().held.contains(A));
}

#[test]
fn fresh_current_snapshots_do_not_consume_capture_or_reset_watermark() {
    let mut s = stream();
    s.record(10, A, Edge::Down, Origin::Physical);
    assert_eq!(s.snapshot(20).unwrap().at_ns, 20);
    assert_eq!(s.snapshot(30).unwrap().through_sequence, 1);
    assert_eq!(s.count, 1);
    let mut events = Vec::new();
    s.drain(&mut events);
    assert_eq!(events[0].at_ns, 10);
    assert_eq!(events[0].sequence, 1);
    s.record(40, A, Edge::Up, Origin::Physical);
    assert_eq!(s.snapshot(41).unwrap().through_sequence, 2);
    s.drain(&mut events);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].sequence, 2);
    s.drain(&mut events);
    assert!(events.is_empty());
    assert_eq!(s.snapshot(50).unwrap().through_sequence, 2);
}

#[test]
fn overflow_is_terminal_and_never_presents_a_partial_prefix_as_complete() {
    let mut s = stream();
    for i in 0..MAX_INPUT_EVENTS {
        s.record(
            i as u64,
            A,
            if i % 2 == 0 { Edge::Down } else { Edge::Up },
            Origin::Physical,
        );
    }
    assert_eq!(s.snapshot(256).unwrap().through_sequence, 256);
    s.record(257, A, Edge::Down, Origin::Physical);
    assert_eq!(s.snapshot(258), Err(Fault::Overflow));
    assert_eq!(s.count, MAX_INPUT_EVENTS);
    assert_eq!(s.sequence, 256);
    let mut events = Vec::new();
    s.drain(&mut events);
    s.record(300, A, Edge::Down, Origin::Physical);
    assert_eq!(s.snapshot(301), Err(Fault::Overflow));
    assert_eq!(s.sequence, 256);
}

#[test]
fn sequence_exhaustion_and_clock_reversal_fail_before_mutating_held_keys() {
    let mut s = stream();
    s.sequence = u64::MAX;
    s.record(1, A, Edge::Down, Origin::Physical);
    assert_eq!(s.snapshot(2), Err(Fault::Overflow));
    assert!(!s.held.contains(A));
    let mut s = stream();
    s.snapshot(100).unwrap();
    s.record(99, A, Edge::Down, Origin::Physical);
    assert_eq!(s.snapshot(101), Err(Fault::Clock));
    assert!(!s.held.contains(A));
    assert_eq!(s.sequence, 0);
}

#[test]
fn a_brief_focus_leave_remains_terminal_after_focus_returns() {
    let mut s = stream();
    s.record(1, A, Edge::Down, Origin::Physical);
    s.fail(Fault::Focus);
    s.record(2, A, Edge::Up, Origin::Physical);
    s.fail(LOOP_GAP);
    assert_eq!(s.snapshot(3), Err(Fault::Focus));
    assert_eq!(s.sequence, 1);
    assert_eq!(s.count, 1);
}

#[test]
fn unknown_provenance_and_unsupported_codes_never_enter_the_physical_stream() {
    for (key, origin) in [
        (A, Origin::Unknown),
        (PhysicalKey(0), Origin::Physical),
        (PhysicalKey(0xe100), Origin::Physical),
    ] {
        let mut s = stream();
        s.record(1, key, Edge::Down, origin);
        assert_eq!(s.snapshot(2), Err(Fault::Unsupported));
        assert_eq!(s.sequence, 0);
        assert_eq!(s.held, PhysicalKeys::default());
    }
    assert!(Stream::new(0, target()).is_err());
}

#[test]
fn extended_modifiers_and_keys_retain_their_physical_identity() {
    let mut s = stream();
    for (i, key) in [0x1d, 0xe01d, 0x38, 0xe038, 0x52, 0xe052]
        .into_iter()
        .enumerate()
    {
        s.record(i as u64, PhysicalKey(key), Edge::Down, Origin::Physical);
    }
    let snapshot = s.snapshot(10).unwrap();
    assert!(snapshot.held.contains(PhysicalKey(0x52)));
    assert!(snapshot.held.contains(PhysicalKey(0xe052)));
    s.record(11, PhysicalKey(0x52), Edge::Up, Origin::Physical);
    assert!(s.snapshot(12).unwrap().held.contains(PhysicalKey(0xe052)));
}

#[test]
fn native_decoder_distinguishes_both_injected_flags_and_keeps_shift_and_e0() {
    assert_eq!(
        decode(0x100, 0x2a, 0),
        Ok((PhysicalKey(0x2a), Edge::Down, Origin::Physical))
    );
    assert_eq!(
        decode(0x101, 0x1d, 0x81),
        Ok((PhysicalKey(0xe01d), Edge::Up, Origin::Physical))
    );
    assert_eq!(
        decode(0x104, 0x1e, 0x30),
        Ok((A, Edge::Down, Origin::Injected))
    );
    assert_eq!(
        decode(0x105, 0x1e, 0xb2),
        Ok((A, Edge::Up, Origin::Injected))
    );
}

#[test]
fn native_decoder_rejects_transition_reserved_flag_and_provenance_ambiguity() {
    for (message, scan, flags) in [
        (0x100, 30, 0x80),
        (0x101, 30, 0),
        (0x100, 30, 2),
        (0x100, 30, 4),
        (0x100, 30, 64),
        (0x100, 0, 0),
        (0x100, 128, 0),
        (0x102, 30, 0),
    ] {
        assert_eq!(decode(message, scan, flags), Err(Fault::Unsupported));
    }
}

#[test]
fn all_native_failure_paths_have_a_stable_user_message() {
    for fault in [
        Fault::Closed,
        Fault::Focus,
        Fault::Clock,
        LOOP_GAP,
        packet_fresh(51, 0).unwrap_err(),
        Fault::Overflow,
        Fault::Unsupported,
        Fault::Baseline,
        Fault::Native,
        Fault::Reentrant,
        Fault::Timeout,
        Fault::Cleanup,
    ] {
        assert!(!fault.message().is_empty());
    }
}

#[test]
fn message_pump_delay_and_backwards_time_are_terminal_at_the_actual_boundary() {
    assert_eq!(continuous(100, 100), Ok(()));
    assert_eq!(continuous(100, 50_000_100), Ok(()));
    assert_eq!(continuous(100, 50_000_101), Err(LOOP_GAP));
    assert_eq!(continuous(100, 99), Err(Fault::Clock));
    assert_eq!(continuous(u64::MAX - 100, u64::MAX), Ok(()));
}

#[test]
fn worker_first_fault_survives_closed_reads_and_later_cleanup_failure() {
    let mut terminal = TerminalFault::default();
    assert_eq!(terminal.reason(Fault::Closed), Fault::Closed);
    assert_eq!(terminal.cleanup(Ok(())), Ok(()));
    terminal.record(LOOP_GAP);
    terminal.record(Fault::Cleanup);
    assert_eq!(terminal.reason(Fault::Closed), LOOP_GAP);
    assert_eq!(terminal.reason(Fault::Timeout), LOOP_GAP);
    assert_eq!(terminal.cleanup(Err(Fault::Cleanup)), Err(LOOP_GAP));
    assert_eq!(terminal.cleanup(Ok(())), Err(LOOP_GAP));
}

#[test]
fn packet_gap_retains_actual_wrapping_ticks_without_moving_the_fifty_ms_boundary() {
    assert_eq!(packet_fresh(100, 100), Ok(()));
    assert_eq!(packet_fresh(150, 100), Ok(()));
    assert_eq!(
        packet_fresh(151, 100),
        Err(Fault::Gap(GapObservation::PacketAge {
            sampled_tick_ms: 151,
            packet_tick_ms: 100,
        }))
    );
    assert_eq!(packet_fresh(24, u32::MAX - 25), Ok(()));
    assert_eq!(
        packet_fresh(25, u32::MAX - 25),
        Err(Fault::Gap(GapObservation::PacketAge {
            sampled_tick_ms: 25,
            packet_tick_ms: u32::MAX - 25,
        }))
    );
    // The hook continues to reject a timestamp ahead of its sampled low
    // DWORD; diagnostic classification cannot make that packet admissible.
    assert!(packet_fresh(100, 101).is_err());
}

#[test]
fn first_observed_gap_and_clean_worker_join_remain_independent() {
    let packet = packet_fresh(75, 20).unwrap_err();
    let mut stream = stream();
    stream.fail(LOOP_GAP);
    stream.fail(packet);
    let mut observed = TerminalFault::default();
    observed.record(stream.snapshot(51_000_000).unwrap_err());
    observed.record(Fault::Closed);
    assert_eq!(
        observed.gap(),
        Some(GapObservation::LoopInterval {
            previous_ns: 100,
            current_ns: 50_000_101,
        })
    );
    // Reading a terminal stream does not change whether hooks really closed.
    let worker = TerminalFault::default();
    assert_eq!(worker.cleanup(Ok(())), Ok(()));
    for first in [Fault::Focus, Fault::Timeout, Fault::Reentrant] {
        let mut earlier = TerminalFault::default();
        earlier.record(first);
        earlier.record(packet);
        assert_eq!(earlier.gap(), None);
        assert_eq!(earlier.reason(Fault::Closed), first);
    }
    let mut packet_first = TerminalFault::default();
    packet_first.record(packet);
    packet_first.record(LOOP_GAP);
    assert_eq!(
        packet_first.gap(),
        Some(GapObservation::PacketAge {
            sampled_tick_ms: 75,
            packet_tick_ms: 20,
        })
    );
    assert_eq!(LOOP_GAP.message(), packet.message());
}

#[test]
fn worker_termination_publishes_fault_before_the_read_control_wakes() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    };
    let terminal = Arc::new(Mutex::new(TerminalFault::default()));
    let stopped = Arc::new(AtomicBool::new(false));
    let thread_terminal = Arc::clone(&terminal);
    let thread_stopped = Arc::clone(&stopped);
    let (sent, received) = mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        thread_terminal.lock().unwrap().record(Fault::Clock);
        thread_stopped.store(true, Ordering::Release);
        sent.send(()).unwrap();
        Err(Fault::Clock)
    });
    received
        .recv_timeout(std::time::Duration::from_secs(1))
        .unwrap();
    assert!(stopped.load(Ordering::Acquire));
    assert_eq!(terminal.lock().unwrap().reason(Fault::Closed), Fault::Clock);
    let joined = worker.join().unwrap();
    assert_eq!(terminal.lock().unwrap().cleanup(joined), Err(Fault::Clock));
    // A separate, ordinary stopped observer has no invented failure.
    assert_eq!(TerminalFault::default().cleanup(Ok(())), Ok(()));
}
