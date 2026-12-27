use super::*;
use super::{
    capture::{CaptureCursor, MAX_EDGES, ObservedBatch},
    channel::{CAPTURE_BATCHES, Channel},
    protocol::{Descriptor, Message},
};
use crate::acapella::{
    assist_input::{CapturedEdge, InputError, Token, Watermark},
    game_collision::{self, Delivery},
    input::{
        Edge, PhysicalKey,
        game_accepted::{DeliveryFact, GameAccepted},
        game_wire::{Command, Endpoint, Identity, Reply, Request},
    },
};
use std::{
    cell::RefCell,
    io::Cursor,
    rc::Rc,
    sync::{Arc, atomic::AtomicU8},
};

const GENERATION: u64 = 907;
const EPOCH: u64 = 11;

fn mapping() -> Mapping {
    let mut layout = [None; 128];
    layout[60] = Some(Key {
        code: 30,
        shift: false,
    });
    layout[61] = Some(Key {
        code: 30,
        shift: true,
    });
    Mapping::new(&layout).unwrap()
}
fn descriptor() -> Descriptor {
    Descriptor {
        generation: LaunchGeneration::fixture(GENERATION),
        target: TargetIdentity::new(44, 123, 456).unwrap(),
        mapping: mapping(),
    }
}
fn token() -> Token {
    Token::fixture(GENERATION, EPOCH)
}
fn identity() -> Identity {
    Identity::from_token(token())
}
fn ready() -> ObservedReady {
    ObservedReady::checked(LaunchGeneration::fixture(GENERATION), identity(), 10).unwrap()
}
fn channel() -> Channel {
    let mut channel = Channel::new(descriptor());
    channel.accept(Message::Prepared(descriptor())).unwrap();
    assert_eq!(channel.arm().unwrap(), Message::Arm(descriptor()));
    channel.accept(Message::Armed(ready())).unwrap();
    channel
}
fn batch(sequence: u64, edges: &[CapturedEdge], through: u64) -> ObservedBatch {
    ObservedBatch::from_source(
        LaunchGeneration::fixture(GENERATION),
        sequence,
        edges,
        Watermark::fixture(token(), through),
    )
    .unwrap()
}
fn cursor() -> CaptureCursor {
    CaptureCursor::new(
        LaunchGeneration::fixture(GENERATION),
        identity(),
        mapping(),
        10,
    )
    .unwrap()
}
fn roundtrip(message: Message) -> Message {
    let decoded = Message::read(&mut Cursor::new(message.encode())).unwrap();
    assert_eq!(decoded, message);
    decoded
}

fn terminal(reply: Reply, cause: TerminalCause, clean_lease: bool, batches: u64) -> Message {
    let mut bytes = vec![0u8; 16 + 112];
    bytes[..4].copy_from_slice(b"G9S1");
    bytes[4..8].copy_from_slice(&112u32.to_le_bytes());
    bytes[8] = 7;
    bytes[16..24].copy_from_slice(&GENERATION.to_le_bytes());
    bytes[24] = cause as u8;
    bytes[25] = u8::from(cause == TerminalCause::Cancelled);
    bytes[26] = u8::from(reply.snapshot().possible_owned() == 0);
    bytes[27] = u8::from(clean_lease);
    bytes[32..40].copy_from_slice(&batches.to_le_bytes());
    bytes[48..].copy_from_slice(&reply.encode());
    Message::read(&mut Cursor::new(bytes)).unwrap()
}

#[test]
fn exact_mapping_rejects_aliases_unknown_codes_and_empty_scope() {
    assert_eq!(Mapping::new(&[None; 128]), Err(Error::Mapping));
    let expected = mapping();
    assert_eq!(Mapping::new(&expected.layout()), Ok(expected.clone()));
    let mut layout = expected.layout();
    layout[62] = layout[60];
    assert_eq!(Mapping::new(&layout), Err(Error::Mapping));
    for code in [0, 1, 12, 29, 42, 43, 54, 255] {
        let mut invalid = expected.layout();
        invalid[60] = Some(Key { code, shift: true });
        assert_eq!(Mapping::new(&invalid), Err(Error::Mapping));
    }
    let mut zero = expected.layout();
    zero[60] = Some(Key {
        code: 0,
        shift: false,
    });
    assert_eq!(Mapping::new(&zero), Err(Error::Mapping));
}

#[test]
fn envelope_rejects_downgrade_reserved_fields_and_oversize_before_body_read() {
    let message = Message::Prepared(descriptor());
    roundtrip(message.clone());
    let bytes = message.encode();
    for magic in [b"P9I2", b"P9H2", b"G9I1", b"G9S0"] {
        let mut invalid = bytes.clone();
        invalid[..4].copy_from_slice(magic);
        assert_eq!(Message::read(&mut Cursor::new(invalid)), Err(Error::Frame));
    }
    for at in 9..16 {
        let mut invalid = bytes.clone();
        invalid[at] = 1;
        assert_eq!(Message::read(&mut Cursor::new(invalid)), Err(Error::Frame));
    }
    for length in [0, 1, 279, 281, u32::MAX] {
        let mut invalid = bytes.clone();
        invalid[4..8].copy_from_slice(&length.to_le_bytes());
        let mut reader = Cursor::new(invalid);
        assert_eq!(Message::read(&mut reader), Err(Error::Capacity));
        assert_eq!(reader.position(), 16);
    }
    for length in [0, 3, 15, 16, bytes.len() - 1] {
        assert!(Message::read(&mut Cursor::new(&bytes[..length])).is_err());
    }
}

#[test]
fn prepared_arm_is_single_use_and_bound_to_exact_target_mapping_generation() {
    let mut state = Channel::new(descriptor());
    assert_eq!(state.arm(), Err(Error::Phase));
    assert_eq!(state.accept(Message::Armed(ready())), Err(Error::Phase));
    let mut wrong = descriptor();
    wrong.generation = LaunchGeneration::fixture(GENERATION + 1);
    assert_eq!(state.accept(Message::Prepared(wrong)), Err(Error::Phase));
    assert!(!state.prepared);
    let mut wrong = descriptor();
    wrong.target = TargetIdentity::new(48, 123, 456).unwrap();
    assert!(state.accept(Message::Prepared(wrong)).is_err());
    let mut wrong = descriptor();
    wrong.mapping.0[120] = 31;
    assert!(state.accept(Message::Prepared(wrong)).is_err());
    state.accept(Message::Prepared(descriptor())).unwrap();
    state.arm().unwrap();
    assert_eq!(state.arm(), Err(Error::Phase));
    let stale = ObservedReady::checked(
        LaunchGeneration::fixture(GENERATION + 1),
        Identity::new(GENERATION + 1, EPOCH).unwrap(),
        10,
    )
    .unwrap();
    assert_eq!(state.accept(Message::Armed(stale)), Err(Error::Phase));
    assert!(state.ready.is_none());
    state.accept(Message::Armed(ready())).unwrap();
    assert_eq!(state.accept(Message::Armed(ready())), Err(Error::Phase));
}

#[test]
fn capture_preserves_shift_up_and_equal_timestamp_sequence() {
    let edges = [
        CapturedEdge::fixture(token(), 1, 10, None, true),
        CapturedEdge::fixture(token(), 2, 10, Some(61), true),
        CapturedEdge::fixture(token(), 3, 11, None, false),
        CapturedEdge::fixture(token(), 4, 12, Some(61), false),
    ];
    let Message::Capture(decoded) = roundtrip(Message::Capture(batch(1, &edges, 12))) else {
        unreachable!()
    };
    let mut cursor = cursor();
    cursor.accept(&decoded).unwrap();
    assert_eq!(cursor.last_event_sequence(), 4);
    assert_eq!(cursor.through_ns(), 12);
    assert_eq!(
        decoded
            .edges()
            .iter()
            .map(|e| (e.code(), e.down(), e.pitch()))
            .collect::<Vec<_>>(),
        vec![
            (42, true, None),
            (30, true, Some(61)),
            (42, false, None),
            (30, false, Some(61))
        ]
    );
    cursor.accept(&batch(2, &[], 12)).unwrap();
    assert_eq!(cursor.last_event_sequence(), 4);
}

#[test]
fn capture_wrong_identity_gaps_replay_and_regressing_time_commit_nothing() {
    let good = batch(
        1,
        &[CapturedEdge::fixture(token(), 1, 12, Some(60), true)],
        13,
    );
    let mut cursor = cursor();
    let original = cursor.clone();
    let base = Message::Capture(good.clone()).encode();
    for (at, value) in [
        (16usize, GENERATION + 1),
        (32, EPOCH + 1),
        (40, 2),
        (48, 9),
        (64, 2),
        (72, 9),
        (72, 14),
    ] {
        let mut invalid = base.clone();
        invalid[at..at + 8].copy_from_slice(&value.to_le_bytes());
        let result = Message::read(&mut Cursor::new(invalid));
        if let Ok(Message::Capture(batch)) = result {
            assert!(cursor.accept(&batch).is_err());
        } else {
            assert!(result.is_err());
        }
        assert_eq!(cursor, original, "field {at} value {value}");
    }
    cursor.accept(&good).unwrap();
    let after = cursor.clone();
    assert_eq!(cursor.accept(&good), Err(Error::Sequence));
    assert_eq!(cursor, after);
    assert_eq!(
        cursor.accept(&batch(
            2,
            &[CapturedEdge::fixture(token(), 2, 12, Some(60), false)],
            14
        )),
        Err(Error::Clock)
    );
    assert_eq!(cursor, after);
}

#[test]
fn capture_decoder_rejects_alt_reserved_pitch_and_out_of_scope_codes() {
    let good = Message::Capture(batch(
        1,
        &[CapturedEdge::fixture(token(), 1, 10, Some(60), true)],
        10,
    ))
    .encode();
    for (at, value) in [(57, 1), (81, 2), (82, 128), (83, 1)] {
        let mut invalid = good.clone();
        invalid[at] = value;
        assert!(
            Message::read(&mut Cursor::new(invalid)).is_err(),
            "field {at}"
        );
    }
    for (code, pitch) in [(31, 60), (42, 60), (255, 255), (54, 60)] {
        let mut invalid = good.clone();
        invalid[80] = code;
        invalid[82] = pitch;
        let Message::Capture(batch) = Message::read(&mut Cursor::new(invalid)).unwrap() else {
            unreachable!()
        };
        assert_eq!(cursor().accept(&batch), Err(Error::Capture));
    }
    let mut unmapped_shift_state = good;
    unmapped_shift_state[82] = 255;
    let Message::Capture(batch) = Message::read(&mut Cursor::new(unmapped_shift_state)).unwrap()
    else {
        unreachable!()
    };
    cursor().accept(&batch).unwrap();
}

#[test]
fn capture_queue_plus_pending_limit_is_exact_and_memory_bounded() {
    let edges: Vec<_> = (1..=MAX_EDGES)
        .map(|sequence| CapturedEdge::fixture(token(), sequence as u64, 10, Some(60), true))
        .collect();
    let maximum = batch(1, &edges, 10);
    let Message::Capture(maximum) = roundtrip(Message::Capture(maximum)) else {
        unreachable!()
    };
    cursor().accept(&maximum).unwrap();
    let mut oversized = edges.clone();
    oversized.push(CapturedEdge::fixture(
        token(),
        MAX_EDGES as u64 + 1,
        10,
        Some(60),
        true,
    ));
    assert_eq!(
        ObservedBatch::from_source(
            LaunchGeneration::fixture(GENERATION),
            1,
            &oversized,
            Watermark::fixture(token(), 10)
        ),
        Err(Error::Capacity)
    );
    let mut state = channel();
    for sequence in 1..=CAPTURE_BATCHES {
        state
            .accept(Message::Capture(batch(sequence as u64, &[], 10)))
            .unwrap();
    }
    assert_eq!(
        state.accept(Message::Capture(batch(CAPTURE_BATCHES as u64 + 1, &[], 10))),
        Err(Error::Capacity)
    );
    let mut retained = Vec::new();
    state.drain_capture(&mut retained);
    assert_eq!(retained.len(), CAPTURE_BATCHES);
    assert_eq!(retained.last().unwrap().sequence(), CAPTURE_BATCHES as u64);
    state
        .accept(Message::Capture(batch(CAPTURE_BATCHES as u64 + 1, &[], 10)))
        .unwrap();
}

#[test]
fn typed_accepted_with_revoked_boundary_and_late_ack_keeps_actual_delivery() {
    let (mut guard, gate) =
        game_collision::bind(token(), [1 << 30, 1 << 30], Arc::new(AtomicU8::new(0)));
    guard.seed(0, 0);
    let guard = Rc::new(RefCell::new(guard));
    let callback = Rc::clone(&guard);
    let mut endpoint = Endpoint::new(GameAccepted::new(gate, move |key: PhysicalKey, _: Edge| {
        assert_eq!(
            callback.borrow_mut().observe(key.0 as u8, true, 1, false),
            Err(InputError::ProgramCollision)
        );
        Delivery::Accepted
    }));
    let request = Request::new(
        identity(),
        1,
        Command::Edge(PhysicalKey(30), Edge::Down),
        1_000,
    )
    .unwrap();
    let mut state = channel();
    state.begin(request).unwrap();
    state.fail(Error::Timeout);
    let reply = endpoint.apply(request, || 20).unwrap();
    state.accept(roundtrip(Message::Reply(reply))).unwrap();
    let checked = state.take_response().unwrap().unwrap().reply();
    let Reply::Edge(edge) = checked else {
        unreachable!()
    };
    assert_eq!(edge.delivery(), DeliveryFact::Accepted);
    assert!(edge.result().is_err());
    assert!(edge.snapshot().boundary().is_err());
    assert_eq!(edge.snapshot().possible_owned(), 1 << 30);
    assert_eq!(state.failure, Some(Error::Timeout));
    assert!(state.stopped);
}

#[test]
fn clean_terminal_cannot_acknowledge_exact_pending_up_or_revive_channel() {
    let (mut guard, gate) = game_collision::bind(token(), [1 << 30, 0], Arc::new(AtomicU8::new(0)));
    guard.seed(0, 0);
    let mut endpoint = Endpoint::new(GameAccepted::new(gate, |_, _| Delivery::Accepted));
    let mut state = channel();
    state
        .begin(
            Request::new(
                identity(),
                1,
                Command::Edge(PhysicalKey(30), Edge::Up),
                1_000,
            )
            .unwrap(),
        )
        .unwrap();
    let final_message = terminal(
        endpoint.interrupt(1_000, || 20).unwrap(),
        TerminalCause::Cancelled,
        true,
        0,
    );
    state.accept(roundtrip(final_message)).unwrap();
    assert!(state.final_receipt.as_ref().unwrap().program_clean());
    assert!(state.final_receipt.as_ref().unwrap().lease_clean());
    assert!(state.take_response().unwrap().is_none());
    assert_eq!(
        state.begin(
            Request::new(
                identity(),
                2,
                Command::Edge(PhysicalKey(30), Edge::Down),
                1_000
            )
            .unwrap()
        ),
        Err(Error::Phase)
    );
    let mut untouched = channel();
    let stale = Request::new(
        Identity::new(GENERATION, EPOCH + 1).unwrap(),
        999,
        Command::Stop,
        1_000,
    )
    .unwrap();
    assert_eq!(untouched.begin(stale), Err(Error::Identity));
    assert!(!untouched.stopped);
}

#[test]
fn terminal_requires_exact_capture_frontier_and_consistent_durable_facts() {
    let (mut guard, gate) = game_collision::bind(token(), [1 << 30, 0], Arc::new(AtomicU8::new(0)));
    guard.seed(0, 0);
    let mut endpoint = Endpoint::new(GameAccepted::new(gate, |_, _| Delivery::Accepted));
    let message = terminal(
        endpoint.interrupt(1_000, || 20).unwrap(),
        TerminalCause::Cancelled,
        true,
        0,
    );
    let bytes = message.encode();
    for (at, value) in [(24, 0), (25, 2), (26, 0), (28, 1), (29, 1), (40, 1)] {
        let mut invalid = bytes.clone();
        invalid[at] = value;
        assert!(
            Message::read(&mut Cursor::new(invalid)).is_err(),
            "field {at}"
        );
    }
    let mut future = bytes;
    future[32..40].copy_from_slice(&1u64.to_le_bytes());
    let mut state = channel();
    assert_eq!(
        state.accept(Message::read(&mut Cursor::new(future)).unwrap()),
        Err(Error::Identity)
    );
    assert!(!state.stopped);
    assert!(state.final_receipt.is_none());
    state.accept(message).unwrap();
}

#[test]
fn a_process_exit_alone_never_creates_ready_receipt_or_clean_final() {
    let mut state = Channel::new(descriptor());
    state.exit = Some(0);
    assert!(state.ready.is_none());
    assert!(state.final_receipt.is_none());
    let mut armed = channel();
    armed.exit = Some(0);
    assert!(armed.final_receipt.is_none());
    assert!(armed.take_response().unwrap().is_none());
}

#[test]
fn arming_failure_preserves_its_own_cleanup_and_storage_diagnostic_after_exit() {
    let refusal = ObservedFailure::new(
        LaunchGeneration::fixture(GENERATION),
        TerminalCause::Arming,
        false,
        "Наблюдение недоступно",
        Some("Не удалось сохранить закрытие"),
    )
    .unwrap();
    let mut state = Channel::new(descriptor());
    state.accept(Message::Prepared(descriptor())).unwrap();
    state.arm().unwrap();
    state.exit = Some(73); // The exit watcher may win over the pipe reader.
    state
        .accept(roundtrip(Message::Failed(refusal.clone())))
        .unwrap();
    assert!(state.ready.is_none());
    assert!(state.final_receipt.is_none());
    let diagnostic = state.arm_failure.unwrap();
    assert_eq!(diagnostic, refusal);
    assert!(!diagnostic.lease_clean());
    assert_eq!(diagnostic.message(), "Наблюдение недоступно");
    assert_eq!(
        diagnostic.storage_diagnostic(),
        Some("Не удалось сохранить закрытие")
    );
    assert_eq!(state.failure, Some(Error::Phase));
}

#[test]
fn failure_diagnostics_are_utf8_bounded_and_cannot_invent_clean_storage() {
    let generation = LaunchGeneration::fixture(GENERATION);
    for (cause, clean, message, storage) in [
        (TerminalCause::Arming, true, "refused", Some("disk failure")),
        (TerminalCause::Preparation, true, "refused", None),
        (
            TerminalCause::Preparation,
            false,
            "refused",
            Some("disk failure"),
        ),
        (TerminalCause::Cancelled, false, "refused", None),
        (TerminalCause::Arming, false, "", None),
        (TerminalCause::Arming, false, "bad\0message", None),
    ] {
        assert!(ObservedFailure::new(generation, cause, clean, message, storage).is_err());
    }
    let failure = ObservedFailure::new(
        generation,
        TerminalCause::Arming,
        true,
        &"я".repeat(400),
        None,
    )
    .unwrap();
    assert_eq!(failure.message().len(), 512);
    let encoded = Message::Failed(failure).encode();
    let Message::Failed(decoded) = Message::read(&mut Cursor::new(&encoded)).unwrap() else {
        unreachable!()
    };
    assert!(decoded.lease_clean());
    assert!(decoded.storage_diagnostic().is_none());
    for (at, value) in [(25, 2), (26, 1), (27, 1), (28, 1), (32, 0), (32, 255)] {
        let mut invalid = encoded.clone();
        invalid[at] = value;
        assert!(
            Message::read(&mut Cursor::new(invalid)).is_err(),
            "diagnostic field {at}"
        );
    }
    let mut oversized = encoded;
    oversized[4..8].copy_from_slice(&1041u32.to_le_bytes());
    let mut reader = Cursor::new(oversized);
    assert_eq!(Message::read(&mut reader), Err(Error::Capacity));
    assert_eq!(reader.position(), 16);
}

#[test]
fn terminal_storage_diagnostic_keeps_program_clean_and_refuses_malformed_suffix() {
    let (mut guard, gate) = game_collision::bind(token(), [1 << 30, 0], Arc::new(AtomicU8::new(0)));
    guard.seed(0, 0);
    let mut endpoint = Endpoint::new(GameAccepted::new(gate, |_, _| Delivery::Accepted));
    let message = terminal(
        endpoint.interrupt(1_000, || 20).unwrap(),
        TerminalCause::Cancelled,
        false,
        0,
    );
    let diagnostic = "Маркер завершения не сохранён";
    let mut encoded = message.encode();
    encoded[4..8].copy_from_slice(&(112u32 + diagnostic.len() as u32).to_le_bytes());
    encoded[28] = 1;
    encoded[30..32].copy_from_slice(&(diagnostic.len() as u16).to_le_bytes());
    encoded.extend(diagnostic.as_bytes());
    let Message::Final(receipt) = Message::read(&mut Cursor::new(&encoded)).unwrap() else {
        unreachable!()
    };
    assert!(receipt.program_clean());
    assert!(!receipt.lease_clean());
    assert!(receipt.storage_error());
    assert_eq!(receipt.storage_diagnostic(), Some(diagnostic));
    assert_eq!(roundtrip(Message::Final(receipt)).encode(), encoded);
    for (at, value) in [(27, 1), (28, 0), (29, 1), (30, 0), (128, 0), (128, 255)] {
        let mut invalid = encoded.clone();
        invalid[at] = value;
        assert!(
            Message::read(&mut Cursor::new(invalid)).is_err(),
            "terminal diagnostic field {at}"
        );
    }
}
