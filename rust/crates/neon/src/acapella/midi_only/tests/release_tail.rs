//! Regressions from the actual Windows MIDI probe's final held note.
use super::*;

fn edge(at_ms: u64, code: u8, down: bool) -> KeyDeadline {
    KeyDeadline {
        at_us: at_ms * 1000,
        code,
        down,
    }
}

fn prepared(edges: &[KeyDeadline], hold_ms: u16) -> (Transport<Backend>, Rc<RefCell<Mock>>) {
    let (mut transport, state) = fixture();
    let timing = Timing {
        hold_ms,
        key_gap_ms: 8,
        modifier_lead_ms: 2,
        max_notes_per_burst: 128,
        burst_gap_ms: 2,
        ..Timing::default()
    };
    let plan =
        KeyPlan::from_deadlines_with_timeline(edges, 92_610, timing, Timeline::midi_only).unwrap();
    assert_eq!(plan.timeline().duration(), 92_611);
    transport.driver = plan.driver(90).unwrap();
    (transport, state)
}

fn notes() -> (Transport<Backend>, Rc<RefCell<Mock>>) {
    prepared(
        &[
            edge(0, 30, true),
            edge(500, 30, false),
            edge(1600, 31, true),
            edge(2100, 31, false),
        ],
        500,
    )
}

fn tick(
    transport: &mut Transport<Backend>,
    state: &Rc<RefCell<Mock>>,
    at_ms: u64,
) -> Result<(), OperationError> {
    state.borrow_mut().now_ms = at_ms;
    transport.tick_cancellable(|| state.borrow().now_ms * 1_000_000)
}

fn held_tail() -> (Transport<Backend>, Rc<RefCell<Mock>>) {
    let (mut transport, state) = notes();
    transport.start(0, true).unwrap();
    tick(&mut transport, &state, 0).unwrap();
    tick(&mut transport, &state, 500).unwrap();
    tick(&mut transport, &state, 1605).unwrap();
    tick(&mut transport, &state, 2101).unwrap();
    assert_eq!(transport.state(), State::Playing);
    assert_eq!(transport.frame(), transport.duration());
    assert_eq!(state.borrow().edges.len(), 3);
    (transport, state)
}

#[test]
fn final_release_after_pause_seek_retains_actual_hold_and_original_deadline() {
    let (mut transport, state) = notes();
    transport.start(0, true).unwrap();
    tick(&mut transport, &state, 0).unwrap();
    state.borrow_mut().now_ms = 37;
    transport.pause(37_000_000, || 37).unwrap();
    let paused = transport.frame();
    tick(&mut transport, &state, 157).unwrap();
    assert_eq!(transport.frame(), paused);
    transport.seek(157_000_000, 0).unwrap();
    transport.resume(157_000_000).unwrap();
    tick(&mut transport, &state, 157).unwrap();
    tick(&mut transport, &state, 657).unwrap();
    tick(&mut transport, &state, 1762).unwrap();
    // Source position is now beyond its reviewed duration, but the final
    // note has only been held for 496 ms after its accepted Down.
    tick(&mut transport, &state, 2258).unwrap();
    assert_eq!(transport.state(), State::Playing);
    assert_eq!(transport.frame(), 92_611);
    assert_eq!(transport.stats().processed, 3);
    assert_eq!(transport.stats().delivered, 4);
    assert_eq!(state.borrow().edges.len(), 5);
    tick(&mut transport, &state, 2262).unwrap();
    assert_eq!(transport.state(), State::Closed);
    assert!(transport.cleanup_confirmed());
    assert_eq!(transport.stats().processed, 4);
    assert_eq!(transport.stats().delivered, 5);
    assert_eq!(transport.stats().skipped, 0);
    assert_eq!(transport.stats().restored, 0);
    assert!(!transport.stats().deadline_failed);
    assert_eq!(
        state.borrow().edges,
        [
            (PhysicalKey(30), Edge::Down),
            (PhysicalKey(30), Edge::Up),
            (PhysicalKey(30), Edge::Down),
            (PhysicalKey(30), Edge::Up),
            (PhysicalKey(31), Edge::Down),
            (PhysicalKey(31), Edge::Up),
        ]
    );
}

#[test]
fn final_release_counts_unclamped_lateness_and_keeps_the_ninety_ms_limit() {
    for (ack_ms, release_ms, accepted) in [(90, 2190, true), (91, 2191, false)] {
        let (mut transport, state) = notes();
        transport.start(0, true).unwrap();
        tick(&mut transport, &state, 0).unwrap();
        tick(&mut transport, &state, 500).unwrap();
        state.borrow_mut().attack_delay_ms = ack_ms;
        tick(&mut transport, &state, 1600).unwrap();
        let result = tick(&mut transport, &state, release_ms);
        assert_eq!(result.is_ok(), accepted);
        assert_eq!(transport.frame(), transport.duration());
        assert_eq!(transport.stats().deadline_failed, !accepted);
        assert_eq!(
            transport.stats().max_due_lag_frames,
            (release_ms - 2100) * u64::from(RATE) / 1000
        );
        assert_eq!(transport.stats().processed, if accepted { 4 } else { 3 });
        assert_eq!(transport.stats().delivered, if accepted { 4 } else { 3 });
        assert!(transport.cleanup_confirmed());
        assert_eq!(
            state.borrow().edges.last(),
            Some(&(PhysicalKey(31), Edge::Up))
        );
    }
}

#[test]
fn final_release_window_never_authorizes_a_new_attack_or_restored_sustain() {
    let (mut transport, state) = prepared(&[edge(2080, 30, true), edge(2100, 30, false)], 20);
    transport.start(0, true).unwrap();
    assert!(tick(&mut transport, &state, 2101).is_err());
    assert!(transport.stats().deadline_failed);
    assert!(state.borrow().edges.is_empty());

    for shifted in [false, true] {
        let edges = if shifted {
            vec![
                edge(0, 42, true),
                edge(2, 30, true),
                edge(2098, 30, false),
                edge(2100, 42, false),
            ]
        } else {
            vec![edge(0, 30, true), edge(2100, 30, false)]
        };
        let (mut transport, state) = prepared(&edges, 20);
        transport.start(0, true).unwrap();
        transport.pause(0, || 0).unwrap();
        transport.seek(100_000_000, 92_433).unwrap(); // 2096 ms, inside the note.
        transport.resume(100_000_000).unwrap();
        assert!(tick(&mut transport, &state, 105).is_err());
        assert_eq!(transport.stats().restored, 0);
        assert!(transport.stats().deadline_failed);
        assert!(state.borrow().edges.is_empty());
    }
}

#[test]
fn final_release_ack_crossing_end_cannot_dispatch_the_next_chord_attack() {
    let (mut transport, state) = prepared(
        &[
            edge(2080, 30, true),
            edge(2080, 31, true),
            edge(2100, 30, false),
            edge(2100, 31, false),
        ],
        20,
    );
    transport.start(0, true).unwrap();
    state.borrow_mut().attack_delay_ms = 30;
    assert!(tick(&mut transport, &state, 2080).is_err());
    assert_eq!(transport.stats().delivered, 1);
    assert!(transport.stats().deadline_failed);
    assert!(transport.cleanup_confirmed());
    assert_eq!(
        state.borrow().edges,
        [(PhysicalKey(30), Edge::Down), (PhysicalKey(30), Edge::Up)]
    );
}

#[test]
fn final_release_pause_resume_retains_raw_anchor_without_replaying_a_note() {
    let (mut transport, state) = held_tail();
    state.borrow_mut().now_ms = 2102;
    transport.pause(2_102_000_000, || 2102).unwrap();
    assert_eq!(transport.frame(), transport.duration());
    let released = state.borrow().edges.clone();
    transport.resume(3_102_000_000).unwrap();
    tick(&mut transport, &state, 3102).unwrap();
    assert_eq!(transport.state(), State::Closed);
    assert_eq!(transport.stats().processed, 4);
    assert_eq!(transport.stats().skipped, 1);
    assert!(!transport.stats().deadline_failed);
    assert_eq!(state.borrow().edges, released);
    assert!(transport.cleanup_confirmed());
}

#[test]
fn final_release_stop_focus_and_missing_up_ack_preserve_typed_cleanup() {
    for reason in ["stop", "focus", "up-ack"] {
        let (mut transport, state) = held_tail();
        match reason {
            "stop" => state.borrow_mut().stopped = true,
            "focus" => state.borrow_mut().focus = false,
            _ => state.borrow_mut().fail_edge = Some(Edge::Up),
        }
        let result = tick(&mut transport, &state, 2105);
        if reason == "stop" {
            assert_eq!(result, Err(OperationError::Cancelled));
            assert_eq!(transport.state(), State::Closed);
        } else {
            assert_eq!(
                result,
                Err(OperationError::Fault(if reason == "focus" {
                    "focus fault".into()
                } else {
                    "edge ACK fault".into()
                }))
            );
            assert_eq!(transport.state(), State::Faulted);
        }
        assert_eq!(transport.stats().processed, 3);
        assert_eq!(transport.stats().delivered, 3);
        assert_eq!(transport.cleanup_confirmed(), reason != "up-ack");
        state.borrow_mut().fail_edge = None;
        transport.stop_cancellable().unwrap();
        assert!(transport.cleanup_confirmed());
        assert_eq!(state.borrow().edges.len(), 4);
        assert_eq!(
            state.borrow().edges.last(),
            Some(&(PhysicalKey(31), Edge::Up))
        );
    }
}
