use super::*;
use crate::acapella::game_collision::{self, CaptureGuard, Delivery, ProgramGate};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, atomic::AtomicU8},
};

const A: PhysicalKey = PhysicalKey(30);
const B: PhysicalKey = PhysicalKey(48);
const A_BIT: u64 = 1 << 30;
type Calls = Rc<RefCell<Vec<(PhysicalKey, Edge)>>>;

fn fixture(initial: u64) -> (Rc<RefCell<CaptureGuard>>, ProgramGate) {
    let (mut capture, gate) = game_collision::bind(
        Token::fixture(419, 7),
        [A_BIT | (1 << 48), A_BIT],
        Arc::new(AtomicU8::new(0)),
    );
    capture.seed(initial, 0);
    (Rc::new(RefCell::new(capture)), gate)
}

fn endpoint(
    gate: ProgramGate,
    mut run: impl FnMut(PhysicalKey, Edge) -> Delivery,
) -> (Endpoint<impl Writer>, Calls) {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let trace = Rc::clone(&calls);
    let owner = GameAccepted::new(gate, move |key, edge| {
        trace.borrow_mut().push((key, edge));
        run(key, edge)
    });
    (Endpoint::new(owner), calls)
}

fn request<W: Writer>(owner: &Endpoint<W>, sequence: u64, command: Command) -> Request {
    Request::new(owner.identity(), sequence, command, 1_000).unwrap()
}

fn edge(reply: Reply) -> EdgeReply {
    let Reply::Edge(reply) = reply else {
        panic!("expected exact edge receipt")
    };
    reply
}

fn state(reply: Reply) -> StateReply {
    let Reply::State(reply) = reply else {
        panic!("expected global state, not edge acknowledgement")
    };
    reply
}

fn roundtrip(reply: Reply) -> Reply {
    let decoded = Reply::decode(&reply.encode()).unwrap();
    assert_eq!(decoded, reply);
    decoded
}

#[test]
fn request_frames_are_fixed_bounded_and_never_downgrade_to_p09() {
    let identity = Identity::new(419, 7).unwrap();
    let request = Request::new(identity, 1, Command::Edge(A, Edge::Down), 100).unwrap();
    let bytes = request.encode();
    assert_eq!(Request::decode(&bytes), Ok(request));
    for length in 0..FRAME {
        assert!(Request::decode(&bytes[..length]).is_err());
    }
    assert!(Request::decode(&[bytes.as_slice(), &[0]].concat()).is_err());
    for magic in [b"P9I2", b"P9H2", b"G9I0", b"G9I2"] {
        let mut invalid = bytes;
        invalid[..4].copy_from_slice(magic);
        assert_eq!(Request::decode(&invalid), Err(Error::InvalidFrame));
        assert_eq!(Reply::decode(&invalid), Err(Error::InvalidFrame));
    }
    for at in 32..64 {
        let mut invalid = bytes;
        invalid[at] = 1;
        assert!(Request::decode(&invalid).is_err(), "request field {at}");
    }
    for at in 72..FRAME {
        let mut invalid = bytes;
        invalid[at] = 1;
        assert!(Request::decode(&invalid).is_err(), "reserved field {at}");
    }
    assert!(Request::new(identity, 0, Command::Stop, 1).is_err());
    assert!(Request::new(identity, 1, Command::Stop, 0).is_err());
    for key in [0, 1, 12, 29, 43, 54, 0xe01d] {
        assert!(
            Request::new(
                identity,
                1,
                Command::Edge(PhysicalKey(key), Edge::Down),
                100
            )
            .is_err()
        );
    }
}

#[test]
fn accepted_but_revoked_down_keeps_all_delivery_and_ownership_facts_on_wire() {
    let (capture, gate) = fixture(0);
    let callback = Rc::clone(&capture);
    let (mut owner, calls) = endpoint(gate, move |key, _| {
        let _ = callback.borrow_mut().observe(key.0 as u8, true, 1, false);
        Delivery::Accepted
    });
    let request = request(&owner, 1, Command::Edge(A, Edge::Down));
    let reply = owner.apply(request, || 10).unwrap();
    let receipt = edge(roundtrip(reply));
    assert_eq!(receipt.delivery(), DeliveryFact::Accepted);
    assert_eq!(
        receipt.result(),
        Err(OwnerError::Gate(GateError::Boundary(
            InputError::ProgramCollision
        )))
    );
    assert_eq!(
        receipt.snapshot().boundary(),
        Err(GateError::Boundary(InputError::ProgramCollision))
    );
    assert_eq!(receipt.snapshot().possible_owned(), A_BIT);
    assert!(receipt.snapshot().terminal());
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down)]);
    let mut collapsed = reply.encode();
    collapsed[32] = delivery_code(DeliveryFact::DefinitelyNotSent);
    assert!(Reply::decode(&collapsed).is_err());
    let mut lost_mask = reply.encode();
    lost_mask[40..48].fill(0);
    assert!(Reply::decode(&lost_mask).is_err());
    let mut lost_revocation = reply.encode();
    lost_revocation[33] = 0; // Accepted Down cannot hide its captured boundary error.
    assert!(Reply::decode(&lost_revocation).is_err());
}

#[test]
fn late_actual_accepted_delivery_is_terminal_without_becoming_not_sent() {
    let (_capture, gate) = fixture(0);
    let (mut owner, calls) = endpoint(gate, |_, _| Delivery::Accepted);
    let issued = Request::new(owner.identity(), 1, Command::Edge(A, Edge::Down), 100).unwrap();
    let mut times = [90, 101].into_iter();
    let reply = edge(roundtrip(
        owner.apply(issued, || times.next().unwrap()).unwrap(),
    ));
    assert_eq!(reply.delivery(), DeliveryFact::Accepted);
    assert_eq!(reply.result(), Ok(()));
    assert_eq!(reply.snapshot().transport(), TransportStatus::Expired);
    assert_eq!(
        (
            reply.snapshot().received_ns(),
            reply.snapshot().finished_ns(),
            reply.snapshot().deadline_ns()
        ),
        (90, 101, 100)
    );
    assert!(reply.snapshot().terminal());
    assert_eq!(owner.possible_owned(), A_BIT);
    let denied = request(&owner, 2, Command::Edge(B, Edge::Down));
    assert_eq!(
        edge(owner.apply(denied, || 110).unwrap()).delivery(),
        DeliveryFact::WriterNotCalled
    );
    let cleanup = request(&owner, 3, Command::Cleanup);
    assert!(state(roundtrip(owner.apply(cleanup, || 120).unwrap())).clean());
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down), (A, Edge::Up)]);
}

#[test]
fn an_expired_request_never_calls_writer_and_cannot_revive_after_a_new_deadline() {
    let (_capture, gate) = fixture(0);
    let (mut owner, calls) = endpoint(gate, |_, _| panic!("expired writer"));
    let expired = Request::new(owner.identity(), 1, Command::Edge(A, Edge::Down), 100).unwrap();
    let reply = edge(roundtrip(owner.apply(expired, || 100).unwrap()));
    assert_eq!(reply.delivery(), DeliveryFact::WriterNotCalled);
    assert_eq!(reply.snapshot().transport(), TransportStatus::Expired);
    let next = request(&owner, 2, Command::Edge(A, Edge::Down));
    assert_eq!(
        edge(owner.apply(next, || 101).unwrap()).delivery(),
        DeliveryFact::WriterNotCalled
    );
    assert!(calls.borrow().is_empty());
}

#[test]
fn all_ambiguous_delivery_variants_roundtrip_with_retained_possible_ownership() {
    for (delivery, fact) in [
        (Delivery::Rejected, DeliveryFact::DefinitelyNotSent),
        (Delivery::Unknown, DeliveryFact::Unknown),
        (Delivery::Partial, DeliveryFact::Partial),
    ] {
        let (_capture, gate) = fixture(0);
        let (mut owner, calls) = endpoint(gate, move |_, _| delivery);
        let request = request(&owner, 1, Command::Edge(A, Edge::Down));
        let reply = edge(roundtrip(owner.apply(request, || 10).unwrap()));
        assert_eq!(reply.delivery(), fact);
        assert_eq!(
            reply.snapshot().possible_owned(),
            if delivery == Delivery::Rejected {
                0
            } else {
                A_BIT
            }
        );
        assert!(reply.result().is_err());
        assert_eq!(calls.borrow().len(), 1);
    }
    let (_capture, gate) = fixture(0);
    let (mut owner, _) = endpoint(gate, |_, _| panic!("ambiguous fixture writer"));
    let request = request(&owner, 1, Command::Edge(A, Edge::Down));
    let reply = edge(roundtrip(owner.apply(request, || 10).unwrap()));
    assert_eq!(reply.delivery(), DeliveryFact::Panicked);
    assert_eq!(reply.snapshot().possible_owned(), A_BIT);
}

#[test]
fn stale_identity_is_rejected_before_clock_sequence_and_stop_mutations() {
    let (_capture, gate) = fixture(0);
    let (mut owner, calls) = endpoint(gate, |_, _| Delivery::Accepted);
    for identity in [
        Identity::new(419, 6).unwrap(),
        Identity::new(420, 7).unwrap(),
    ] {
        let stale = Request::new(identity, u64::MAX, Command::Stop, 1).unwrap();
        assert_eq!(
            owner.apply(stale, || panic!("stale request queried current clock")),
            Err(Error::StaleIdentity)
        );
    }
    let current = request(&owner, 1, Command::Edge(A, Edge::Down));
    assert_eq!(
        edge(owner.apply(current, || 10).unwrap()).delivery(),
        DeliveryFact::Accepted
    );
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down)]);
}

#[test]
fn duplicate_or_skipped_sequence_stops_without_replaying_the_program_edge() {
    for sequence in [1, 3] {
        let (_capture, gate) = fixture(0);
        let (mut owner, calls) = endpoint(gate, |_, _| Delivery::Accepted);
        let down = request(&owner, 1, Command::Edge(A, Edge::Down));
        owner.apply(down, || 10).unwrap();
        let wrong = request(&owner, sequence, Command::Edge(B, Edge::Down));
        let reply = edge(roundtrip(owner.apply(wrong, || 20).unwrap()));
        assert_eq!(reply.delivery(), DeliveryFact::WriterNotCalled);
        assert_eq!(reply.snapshot().transport(), TransportStatus::OutOfOrder);
        assert_eq!(reply.snapshot().possible_owned(), A_BIT);
        let cleanup = request(&owner, 2, Command::Cleanup);
        assert!(state(owner.apply(cleanup, || 30).unwrap()).clean());
        assert_eq!(&*calls.borrow(), &[(A, Edge::Down), (A, Edge::Up)]);
    }
}

#[test]
fn pending_binds_every_request_field_and_accepts_each_receipt_only_once() {
    let (_capture, gate) = fixture(0);
    let (mut owner, _) = endpoint(gate, |_, _| Delivery::Accepted);
    let original = request(&owner, 1, Command::Edge(A, Edge::Down));
    let reply = roundtrip(owner.apply(original, || 10).unwrap());
    for other in [
        Request::new(Identity::new(420, 7).unwrap(), 1, original.command(), 1_000).unwrap(),
        Request::new(Identity::new(419, 8).unwrap(), 1, original.command(), 1_000).unwrap(),
        Request::new(original.identity(), 2, original.command(), 1_000).unwrap(),
        Request::new(original.identity(), 1, Command::Edge(B, Edge::Down), 1_000).unwrap(),
        Request::new(original.identity(), 1, Command::Edge(A, Edge::Up), 1_000).unwrap(),
        Request::new(original.identity(), 1, original.command(), 1_001).unwrap(),
    ] {
        assert_eq!(Pending::new(other).accept(reply), Err(Error::WrongReply));
    }
    let mut pending = Pending::new(original);
    assert_eq!(pending.accept(reply).unwrap().reply(), reply);
    assert_eq!(pending.accept(reply), Err(Error::DuplicateReply));
}

#[test]
fn lost_ack_and_global_clean_state_never_fabricate_an_exact_pending_up_receipt() {
    let (_capture, gate) = fixture(0);
    let (mut owner, calls) = endpoint(gate, |_, _| Delivery::Accepted);
    let down = request(&owner, 1, Command::Edge(A, Edge::Down));
    owner.apply(down, || 10).unwrap();
    let mut pending_up = Pending::new(request(&owner, 2, Command::Edge(A, Edge::Up)));
    let terminal = roundtrip(owner.interrupt(100, || 20).unwrap());
    assert!(state(terminal).clean());
    assert_eq!(pending_up.accept(terminal), Err(Error::WrongReply));
    let cleanup = request(&owner, 2, Command::Cleanup);
    let clean = roundtrip(owner.apply(cleanup, || 30).unwrap());
    assert!(state(clean).clean());
    assert_eq!(pending_up.accept(clean), Err(Error::WrongReply));
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down), (A, Edge::Up)]);
}

#[test]
fn retained_cleanup_is_a_global_state_without_edge_delivery_authority() {
    let (capture, gate) = fixture(0);
    let (mut owner, calls) = endpoint(gate, |_, _| Delivery::Accepted);
    let down = request(&owner, 1, Command::Edge(A, Edge::Down));
    owner.apply(down, || 10).unwrap();
    let _ = capture.borrow_mut().observe(30, true, 1, false);
    let cleanup = request(&owner, 2, Command::Cleanup);
    let reply = roundtrip(owner.apply(cleanup, || 20).unwrap());
    let retained = state(reply);
    assert!(!retained.clean());
    assert_eq!(retained.snapshot().possible_owned(), A_BIT);
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down)]);
    let mut false_edge = reply.encode();
    false_edge[32] = delivery_code(DeliveryFact::Accepted);
    assert!(Reply::decode(&false_edge).is_err());
    let _ = capture.borrow_mut().observe(30, false, 2, false);
    let cleanup = request(&owner, 3, Command::Cleanup);
    assert!(state(roundtrip(owner.apply(cleanup, || 30).unwrap())).clean());
}

#[test]
fn strict_reply_reader_rejects_reserved_enums_masks_and_inconsistent_timing() {
    let (_capture, gate) = fixture(0);
    let (mut owner, _) = endpoint(gate, |_, _| Delivery::Accepted);
    let request = request(&owner, 1, Command::Edge(A, Edge::Down));
    let reply = owner.apply(request, || 10).unwrap();
    let bytes = reply.encode();
    let mut invented_expiry = bytes;
    invented_expiry[35] = 1;
    invented_expiry[36] = 1;
    assert!(Reply::decode(&invented_expiry).is_err());
    for (at, value) in [
        (4, 0xff),
        (5, 3),
        (32, 7),
        (33, 63),
        (34, 64),
        (35, 4),
        (36, 2),
        (37, 1),
        (79, 1),
    ] {
        let mut invalid = bytes;
        invalid[at] = value;
        assert!(Reply::decode(&invalid).is_err(), "byte {at}");
    }
    for (at, value) in [
        (8, 0),
        (16, 0),
        (24, 0),
        (40, 1u64 << 63),
        (56, 1_001),
        (64, 0),
    ] {
        let mut invalid = bytes;
        invalid[at..at + 8].copy_from_slice(&value.to_le_bytes());
        assert!(Reply::decode(&invalid).is_err(), "word {at}");
    }
    for length in 0..FRAME {
        assert!(Reply::decode(&bytes[..length]).is_err());
    }
    assert!(Reply::decode(&[bytes.as_slice(), &[0]].concat()).is_err());
}

#[test]
fn reversed_clock_after_dispatch_retains_fact_and_independent_deadline_bounds_cleanup() {
    let (_capture, gate) = fixture(0);
    let (mut owner, calls) = endpoint(gate, |_, _| Delivery::Accepted);
    let request = request(&owner, 1, Command::Edge(A, Edge::Down));
    let mut times = [90, 89].into_iter();
    let receipt = edge(roundtrip(
        owner.apply(request, || times.next().unwrap()).unwrap(),
    ));
    assert_eq!(receipt.delivery(), DeliveryFact::Accepted);
    assert_eq!(
        receipt.snapshot().transport(),
        TransportStatus::ClockReversed
    );
    assert_eq!(receipt.snapshot().finished_ns(), 89);
    let expired = state(roundtrip(owner.interrupt(100, || 100).unwrap()));
    assert!(!expired.clean());
    assert_eq!(expired.snapshot().transport(), TransportStatus::Expired);
    assert_eq!(expired.snapshot().possible_owned(), A_BIT);
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down)]);
    assert_eq!(
        owner.interrupt(0, || panic!("invalid deadline")),
        Err(Error::InvalidDeadline)
    );
    let terminal = state(roundtrip(owner.interrupt(200, || 101).unwrap()));
    assert!(terminal.clean());
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down), (A, Edge::Up)]);
}
