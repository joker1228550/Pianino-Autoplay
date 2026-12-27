use super::*;

const A: PhysicalKey = PhysicalKey(30);
const B: PhysicalKey = PhysicalKey(48);
const MODIFIER: PhysicalKey = PhysicalKey(42);

fn fixture(initial: u64) -> (CaptureGuard, ProgramGate) {
    let token = Token::fixture(71, 9);
    let (mut capture, gate) = bind(
        token,
        [(1 << 30) | (1 << 48), 1 << 30],
        Arc::new(AtomicU8::new(0)),
    );
    capture.seed(initial, 0);
    (capture, gate)
}

fn send(gate: &mut ProgramGate, key: PhysicalKey, edge: Edge) -> Result<(), Error> {
    let ticket = gate.reserve(gate.token(), key, edge)?;
    gate.execute(ticket, |actual, actual_edge| {
        assert_eq!((actual, actual_edge), (key, edge));
        Delivery::Accepted
    })
}

#[test]
fn unrelated_white_holds_are_allowed_but_same_key_and_either_shift_are_not() {
    let (_capture, mut gate) = fixture(1 << 48);
    send(&mut gate, A, Edge::Down).unwrap();
    send(&mut gate, A, Edge::Up).unwrap();
    assert_eq!(gate.possible_owned(), 0);
    for held in [1 << 30, 1 << 42, 1 << 54] {
        let (_capture, mut gate) = fixture(held);
        assert_eq!(
            gate.reserve(gate.token(), A, Edge::Down),
            Err(Error::Boundary(InputError::ProgramCollision))
        );
        assert_eq!(gate.possible_owned(), 0);
    }
}

#[test]
fn global_shift_collides_in_both_directions_and_same_shift_is_not_shared() {
    for initial in [1 << 30, 1 << 42, 1 << 54] {
        let (_capture, mut gate) = fixture(initial);
        assert!(gate.reserve(gate.token(), MODIFIER, Edge::Down).is_err());
    }
    for human in [30, 48, 42, 54] {
        let (mut capture, mut gate) = fixture(0);
        send(&mut gate, MODIFIER, Edge::Down).unwrap();
        assert_eq!(
            capture.observe(human, true, 1, false),
            Err(InputError::ProgramCollision)
        );
        assert_eq!(gate.possible_owned(), 1 << 42);
    }
    for human in [42, 54] {
        let (mut capture, mut gate) = fixture(0);
        send(&mut gate, A, Edge::Down).unwrap();
        assert_eq!(
            capture.observe(human, true, 1, false),
            Err(InputError::ProgramCollision)
        );
    }
}

#[test]
fn published_reservation_catches_a_callback_before_send_without_fabricating_up() {
    let (mut capture, mut gate) = fixture(0);
    let ticket = gate.reserve(gate.token(), A, Edge::Down).unwrap();
    assert_eq!(gate.possible_owned(), 1 << 30);
    assert!(capture.cleanup_pending());
    assert_eq!(
        capture.observe(30, true, 1, false),
        Err(InputError::ProgramCollision)
    );
    let mut called = false;
    assert!(
        gate.execute(ticket, |_, _| {
            called = true;
            Delivery::Accepted
        })
        .is_err()
    );
    assert!(!called);
    assert_eq!(gate.possible_owned(), 0); // Proven not dispatched, no fake Up.
    assert_eq!(
        gate.status(),
        Err(Error::Boundary(InputError::ProgramCollision))
    );
}

#[test]
fn callback_inside_native_send_revokes_acceptance_while_retaining_possible_ownership() {
    let (mut capture, mut gate) = fixture(0);
    let ticket = gate.reserve(gate.token(), A, Edge::Down).unwrap();
    let result = gate.execute(ticket, |_, _| {
        assert_eq!(
            capture.observe(30, true, 1, false),
            Err(InputError::ProgramCollision)
        );
        Delivery::Accepted
    });
    assert_eq!(result, Err(Error::Boundary(InputError::ProgramCollision)));
    assert_eq!(gate.possible_owned(), 1 << 30);
    assert!(gate.reserve(gate.token(), A, Edge::Up).is_err());
    assert_eq!(gate.possible_owned(), 1 << 30);
    let _ = capture.observe(30, false, 2, false);
    send(&mut gate, A, Edge::Up).unwrap();
    assert_eq!(gate.possible_owned(), 0);
    assert!(gate.status().is_err());
}

#[test]
fn unknown_partial_and_panicking_sends_retain_holds_until_an_exact_release_ack() {
    for outcome in [Delivery::Unknown, Delivery::Partial] {
        let (_capture, mut gate) = fixture(0);
        let ticket = gate.reserve(gate.token(), A, Edge::Down).unwrap();
        assert!(gate.execute(ticket, |_, _| outcome).is_err());
        assert_eq!(gate.possible_owned(), 1 << 30);
        let release = gate.reserve(gate.token(), A, Edge::Up).unwrap();
        assert!(gate.execute(release, |_, _| Delivery::Unknown).is_err());
        assert_eq!(gate.possible_owned(), 1 << 30);
        send(&mut gate, A, Edge::Up).unwrap();
        assert_eq!(gate.possible_owned(), 0);
        assert!(gate.status().is_err());
    }
    let (_capture, mut gate) = fixture(0);
    let ticket = gate.reserve(gate.token(), A, Edge::Down).unwrap();
    assert!(
        gate.execute(ticket, |_, _| panic!("fixture lost native completion"))
            .is_err()
    );
    assert_eq!(gate.possible_owned(), 1 << 30);
}

#[test]
fn confirmed_zero_delivery_is_distinct_from_unknown_and_never_revives_the_epoch() {
    let (_capture, mut gate) = fixture(0);
    let ticket = gate.reserve(gate.token(), A, Edge::Down).unwrap();
    assert!(gate.execute(ticket, |_, _| Delivery::Rejected).is_err());
    assert_eq!(gate.possible_owned(), 0);
    assert!(gate.reserve(gate.token(), A, Edge::Down).is_err());

    let (_capture, mut gate) = fixture(0);
    send(&mut gate, A, Edge::Down).unwrap();
    let ticket = gate.reserve(gate.token(), A, Edge::Up).unwrap();
    assert!(gate.execute(ticket, |_, _| Delivery::Rejected).is_err());
    assert_eq!(gate.possible_owned(), 1 << 30);
}

#[test]
fn exact_tickets_reject_stale_epochs_duplicates_and_overlapping_operations() {
    let (_capture, mut old) = fixture(0);
    let ticket = old.reserve(old.token(), A, Edge::Down).unwrap();
    let (mut capture, mut next) = bind(
        Token::fixture(71, 10),
        [(1 << 30) | (1 << 48), 1 << 30],
        Arc::new(AtomicU8::new(0)),
    );
    capture.seed(0, 0);
    assert_eq!(
        next.execute(ticket, |_, _| panic!("stale send")),
        Err(Error::StaleToken)
    );
    assert_eq!(
        next.reserve(old.token(), A, Edge::Down),
        Err(Error::StaleToken)
    );
    assert!(next.status().is_ok());
    assert_eq!(next.possible_owned(), 0);
    old.execute(ticket, |_, _| Delivery::Accepted).unwrap();
    assert_eq!(
        old.execute(ticket, |_, _| panic!("duplicate send")),
        Err(Error::WrongTicket)
    );
    assert_eq!(old.possible_owned(), 1 << 30);
    let pending = next.reserve(next.token(), A, Edge::Down).unwrap();
    assert_eq!(
        next.reserve(next.token(), B, Edge::Down),
        Err(Error::InFlight)
    );
    assert!(
        next.execute(pending, |_, _| panic!("revoked send"))
            .is_err()
    );
    assert_eq!(next.possible_owned(), 0);
}

#[test]
fn stop_allows_only_known_cleanup_and_lost_capture_or_focus_keeps_the_obligation() {
    let (capture, mut gate) = fixture(0);
    send(&mut gate, A, Edge::Down).unwrap();
    capture.shared.close(InputError::Stopped);
    assert!(gate.reserve(gate.token(), B, Edge::Down).is_err());
    send(&mut gate, A, Edge::Up).unwrap();
    assert_eq!(gate.possible_owned(), 0);
    assert_eq!(gate.status(), Err(Error::Boundary(InputError::Stopped)));

    for focus in [false, true] {
        let (capture, mut gate) = fixture(0);
        send(&mut gate, A, Edge::Down).unwrap();
        if focus {
            capture.shared.close(InputError::FocusLost);
        } else {
            drop(capture);
            assert!(!gate.capture_known());
        }
        assert!(gate.reserve(gate.token(), A, Edge::Up).is_err());
        assert_eq!(gate.possible_owned(), 1 << 30);
    }
}

#[test]
fn command_clock_mapping_and_modifier_release_guards_preserve_the_same_scope() {
    for code in [1, 29, 55, 64, 255] {
        let (mut capture, gate) = fixture(0);
        assert_eq!(
            capture.observe(code, true, 1, false),
            Err(InputError::InvalidEvent)
        );
        assert!(!gate.capture_known());
    }
    let (mut capture, mut gate) = fixture(0);
    assert_eq!(
        capture.observe(255, true, 1, true),
        Err(InputError::CommandModifier)
    );
    assert!(gate.reserve(gate.token(), A, Edge::Down).is_err());
    let (mut capture, mut gate) = fixture(0);
    capture.observe(30, true, 2, false).unwrap();
    assert_eq!(
        capture.observe(30, false, 1, false),
        Err(InputError::ClockReversed)
    );
    assert!(!gate.capture_known());
    assert!(gate.reserve(gate.token(), B, Edge::Down).is_err());
    for key in [
        PhysicalKey(0),
        PhysicalKey(54),
        PhysicalKey(0xe01e),
        PhysicalKey(31),
    ] {
        let (_capture, mut gate) = fixture(0);
        assert_eq!(
            gate.reserve(gate.token(), key, Edge::Down),
            Err(Error::InvalidEdge)
        );
        assert_eq!(gate.possible_owned(), 0);
    }
    let (_capture, mut gate) = fixture(0);
    send(&mut gate, MODIFIER, Edge::Down).unwrap();
    send(&mut gate, A, Edge::Down).unwrap();
    assert!(gate.reserve(gate.token(), MODIFIER, Edge::Up).is_err());
    assert_eq!(gate.possible_owned(), (1 << 42) | (1 << 30));
    send(&mut gate, A, Edge::Up).unwrap();
    send(&mut gate, MODIFIER, Edge::Up).unwrap();
    assert_eq!(gate.possible_owned(), 0);
}
