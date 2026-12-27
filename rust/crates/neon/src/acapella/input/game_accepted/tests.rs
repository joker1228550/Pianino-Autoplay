use super::*;
use crate::acapella::{
    assist_input::InputError,
    game_collision::{self, CaptureGuard},
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, atomic::AtomicU8},
};

const A: PhysicalKey = PhysicalKey(30);
const B: PhysicalKey = PhysicalKey(48);
const SHIFT: PhysicalKey = PhysicalKey(LEFT_SHIFT);
const A_BIT: u64 = 1 << 30;
const B_BIT: u64 = 1 << 48;
type Calls = Rc<RefCell<Vec<(PhysicalKey, Edge)>>>;

fn fixture(initial: u64) -> (Rc<RefCell<CaptureGuard>>, ProgramGate) {
    let (mut capture, gate) = game_collision::bind(
        Token::fixture(731, 11),
        [A_BIT | B_BIT, A_BIT],
        Arc::new(AtomicU8::new(0)),
    );
    capture.seed(initial, 0);
    (Rc::new(RefCell::new(capture)), gate)
}

struct FakeWriter<F> {
    calls: Calls,
    run: F,
}

impl<F: FnMut(PhysicalKey, Edge) -> Delivery> Writer for FakeWriter<F> {
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Delivery {
        self.calls.borrow_mut().push((key, edge));
        (self.run)(key, edge)
    }
}

fn writer<F: FnMut(PhysicalKey, Edge) -> Delivery>(run: F) -> (FakeWriter<F>, Calls) {
    let calls = Rc::new(RefCell::new(Vec::new()));
    (
        FakeWriter {
            calls: Rc::clone(&calls),
            run,
        },
        calls,
    )
}

fn accepted<W: Writer>(owner: &mut GameAccepted<W>, key: PhysicalKey, edge: Edge) -> Receipt {
    let receipt = owner.edge(owner.token(), key, edge);
    assert_eq!(receipt.delivery(), DeliveryFact::Accepted);
    assert_eq!(receipt.result(), Ok(()));
    receipt
}

#[test]
fn accepted_down_then_callback_revocation_never_becomes_an_empty_clean_ledger() {
    let (capture, gate) = fixture(0);
    let callback = Rc::clone(&capture);
    let (writer, calls) = writer(move |key, edge| {
        if edge == Edge::Down {
            assert_eq!(
                callback.borrow_mut().observe(key.0 as u8, true, 1, false),
                Err(InputError::ProgramCollision)
            );
        }
        Delivery::Accepted
    });
    let mut owner = GameAccepted::new(gate, writer);
    let receipt = owner.edge(owner.token(), A, Edge::Down);
    assert_eq!(receipt.delivery(), DeliveryFact::Accepted);
    assert_eq!(
        receipt.result(),
        Err(Error::Gate(GateError::Boundary(
            InputError::ProgramCollision
        )))
    );
    assert_eq!(
        receipt.boundary(),
        Err(GateError::Boundary(InputError::ProgramCollision))
    );
    assert_eq!(receipt.possible_owned(), A_BIT);
    assert_eq!(owner.count(), 1);
    assert!(!owner.clean());

    let blocked = owner.cleanup();
    assert!(!blocked.complete());
    assert_eq!(blocked.remaining(), A_BIT);
    assert_eq!(
        blocked.receipts()[0].delivery(),
        DeliveryFact::WriterNotCalled
    );
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down)]);
    let _ = capture.borrow_mut().observe(30, false, 2, false);
    let cleanup = owner.cleanup();
    assert!(cleanup.complete());
    assert_eq!(cleanup.receipts()[0].delivery(), DeliveryFact::Accepted);
    assert!(owner.clean());
    assert!(owner.status().is_err());
    assert_eq!(receipt.possible_owned(), A_BIT); // Historical receipt is immutable.
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down), (A, Edge::Up)]);
}

#[test]
fn a_guard_refusal_is_writer_not_called_and_never_releases_a_human_hold() {
    let (_capture, gate) = fixture(A_BIT);
    let (writer, calls) = writer(|_, _| panic!("guarded writer must not run"));
    let mut owner = GameAccepted::new(gate, writer);
    let receipt = owner.edge(owner.token(), A, Edge::Down);
    assert_eq!(receipt.delivery(), DeliveryFact::WriterNotCalled);
    assert_eq!(receipt.possible_owned(), 0);
    assert!(receipt.result().is_err());
    assert_eq!(owner.count(), 0);
    let cleanup = owner.cleanup();
    assert!(cleanup.complete());
    assert!(cleanup.receipts().is_empty());
    assert!(calls.borrow().is_empty());
}

#[test]
fn rejected_unknown_and_partial_down_receipts_preserve_distinct_delivery_facts() {
    for (result, fact, remaining) in [
        (Delivery::Rejected, DeliveryFact::DefinitelyNotSent, 0),
        (Delivery::Unknown, DeliveryFact::Unknown, A_BIT),
        (Delivery::Partial, DeliveryFact::Partial, A_BIT),
    ] {
        let (_capture, gate) = fixture(0);
        let (writer, calls) = writer(move |_, edge| {
            if edge == Edge::Down {
                result
            } else {
                Delivery::Accepted
            }
        });
        let mut owner = GameAccepted::new(gate, writer);
        let receipt = owner.edge(owner.token(), A, Edge::Down);
        assert_eq!(receipt.delivery(), fact);
        assert!(receipt.result().is_err());
        assert_eq!(receipt.possible_owned(), remaining);
        assert_eq!(owner.possible_owned(), remaining);
        let cleanup = owner.cleanup();
        assert!(cleanup.complete());
        assert_eq!(calls.borrow().len(), if remaining == 0 { 1 } else { 2 });
        assert!(owner.clean());
        assert_eq!(receipt.possible_owned(), remaining);
    }
}

#[test]
fn a_panicking_writer_is_an_ambiguous_attempt_with_retained_cleanup() {
    let (_capture, gate) = fixture(0);
    let (writer, calls) = writer(|_, edge| {
        if edge == Edge::Down {
            panic!("fixture lost writer completion after possible native Down");
        }
        Delivery::Accepted
    });
    let mut owner = GameAccepted::new(gate, writer);
    let receipt = owner.edge(owner.token(), A, Edge::Down);
    assert_eq!(receipt.delivery(), DeliveryFact::Panicked);
    assert_eq!(receipt.possible_owned(), A_BIT);
    assert!(!owner.clean());
    assert!(owner.cleanup().complete());
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down), (A, Edge::Up)]);
}

#[test]
fn human_held_note_blocks_both_its_release_and_the_program_shift_release() {
    let (capture, gate) = fixture(0);
    let (writer, calls) = writer(|_, _| Delivery::Accepted);
    let mut owner = GameAccepted::new(gate, writer);
    accepted(&mut owner, SHIFT, Edge::Down);
    accepted(&mut owner, A, Edge::Down);
    let _ = capture.borrow_mut().observe(30, true, 1, false);
    let cleanup = owner.cleanup();
    assert_eq!(cleanup.remaining(), SHIFT_BIT | A_BIT);
    assert_eq!(cleanup.receipts().len(), 1);
    assert_eq!(cleanup.receipts()[0].key(), A);
    assert_eq!(
        cleanup.receipts()[0].delivery(),
        DeliveryFact::WriterNotCalled
    );
    assert_eq!(&*calls.borrow(), &[(SHIFT, Edge::Down), (A, Edge::Down)]);
    let _ = capture.borrow_mut().observe(30, false, 2, false);
    let cleanup = owner.cleanup();
    assert!(cleanup.complete());
    assert_eq!(
        cleanup
            .receipts()
            .iter()
            .map(|r| r.key())
            .collect::<Vec<_>>(),
        vec![A, SHIFT]
    );
    assert_eq!(
        &*calls.borrow(),
        &[
            (SHIFT, Edge::Down),
            (A, Edge::Down),
            (A, Edge::Up),
            (SHIFT, Edge::Up)
        ]
    );
}

#[test]
fn rejected_unknown_or_partial_note_up_retains_shift_until_exact_release() {
    for failed in [Delivery::Rejected, Delivery::Unknown, Delivery::Partial] {
        let (_capture, gate) = fixture(0);
        let mut replies = VecDeque::from([failed, Delivery::Accepted, Delivery::Accepted]);
        let (writer, calls) = writer(move |_, edge| {
            if edge == Edge::Up {
                replies.pop_front().unwrap()
            } else {
                Delivery::Accepted
            }
        });
        let mut owner = GameAccepted::new(gate, writer);
        accepted(&mut owner, SHIFT, Edge::Down);
        accepted(&mut owner, A, Edge::Down);
        let cleanup = owner.cleanup();
        assert_eq!(cleanup.receipts().len(), 1);
        assert_eq!(cleanup.receipts()[0].delivery(), failed.into());
        assert_eq!(cleanup.remaining(), SHIFT_BIT | A_BIT);
        assert_eq!(owner.count(), 2);
        assert_eq!(
            &*calls.borrow(),
            &[(SHIFT, Edge::Down), (A, Edge::Down), (A, Edge::Up)]
        );
        assert!(owner.cleanup().complete());
        assert_eq!(&calls.borrow()[3..], &[(A, Edge::Up), (SHIFT, Edge::Up)]);
    }
}

#[test]
fn lost_capture_keeps_possible_down_and_never_calls_blind_cleanup() {
    let (capture, gate) = fixture(0);
    let (writer, calls) = writer(|_, _| Delivery::Accepted);
    let mut owner = GameAccepted::new(gate, writer);
    accepted(&mut owner, A, Edge::Down);
    owner.stop();
    capture.borrow().invalidate();
    for _ in 0..2 {
        let cleanup = owner.cleanup();
        assert_eq!(cleanup.remaining(), A_BIT);
        assert_eq!(cleanup.receipts().len(), 1);
        assert_eq!(
            cleanup.receipts()[0].delivery(),
            DeliveryFact::WriterNotCalled
        );
        assert_eq!(
            cleanup.receipts()[0].result(),
            Err(Error::Gate(GateError::CaptureUnknown))
        );
        assert!(!owner.clean());
    }
    drop(capture);
    assert!(!owner.cleanup().complete());
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down)]);
}

#[test]
fn stale_epochs_neither_stop_the_current_owner_nor_acknowledge_its_keys() {
    let (_capture, gate) = fixture(0);
    let (writer, calls) = writer(|_, _| Delivery::Accepted);
    let mut owner = GameAccepted::new(gate, writer);
    let stale = Token::fixture(owner.token().session(), owner.token().epoch() - 1);
    let receipt = owner.edge(stale, A, Edge::Down);
    assert_eq!(receipt.token(), stale);
    assert_eq!(receipt.delivery(), DeliveryFact::WriterNotCalled);
    assert_eq!(receipt.result(), Err(Error::Gate(GateError::StaleToken)));
    assert_eq!(owner.status(), Ok(()));
    assert!(calls.borrow().is_empty());
    accepted(&mut owner, A, Edge::Down);
    let receipt = owner.edge(stale, A, Edge::Up);
    assert_eq!(receipt.delivery(), DeliveryFact::WriterNotCalled);
    assert_eq!(receipt.possible_owned(), A_BIT);
    assert_eq!(owner.status(), Ok(()));
    assert!(owner.cleanup().complete());
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down), (A, Edge::Up)]);
}

#[test]
fn local_stop_with_empty_mask_prevents_down_before_observer_stop_arrives() {
    let (_capture, gate) = fixture(0);
    let (writer, calls) = writer(|_, _| panic!("stopped owner must not dispatch"));
    let mut owner = GameAccepted::new(gate, writer);
    assert!(!owner.clean());
    let cleanup = owner.cleanup();
    assert!(cleanup.complete());
    assert!(cleanup.receipts().is_empty());
    assert_eq!(owner.boundary(), Ok(())); // Observer has not been stopped.
    assert_eq!(owner.status(), Err(Error::Stopped));
    assert!(owner.clean());
    let receipt = owner.edge(owner.token(), A, Edge::Down);
    assert_eq!(receipt.delivery(), DeliveryFact::WriterNotCalled);
    assert_eq!(receipt.result(), Err(Error::Stopped));
    assert_eq!(owner.possible_owned(), 0);
    assert!(calls.borrow().is_empty());
}

#[test]
fn bounded_cleanup_can_release_an_unrelated_note_without_releasing_a_human_hold() {
    let (capture, gate) = fixture(0);
    let (writer, calls) = writer(|_, _| Delivery::Accepted);
    let mut owner = GameAccepted::new(gate, writer);
    accepted(&mut owner, A, Edge::Down);
    accepted(&mut owner, B, Edge::Down);
    let _ = capture.borrow_mut().observe(30, true, 1, false);
    let cleanup = owner.cleanup();
    assert_eq!(cleanup.receipts().len(), 2);
    assert_eq!(cleanup.remaining(), A_BIT);
    assert_eq!(
        cleanup.receipts()[0].delivery(),
        DeliveryFact::WriterNotCalled
    );
    assert_eq!(cleanup.receipts()[1].delivery(), DeliveryFact::Accepted);
    assert_eq!(
        &*calls.borrow(),
        &[(A, Edge::Down), (B, Edge::Down), (B, Edge::Up)]
    );
    assert_eq!(owner.cleanup().receipts().len(), 1);
    assert_eq!(calls.borrow().len(), 3);
}

#[test]
fn validity_revocation_inside_accepted_down_is_terminal_before_error_latch() {
    let (capture, gate) = fixture(0);
    let callback = Rc::clone(&capture);
    let (writer, calls) = writer(move |_, _| {
        callback.borrow().invalidate();
        Delivery::Accepted
    });
    let mut owner = GameAccepted::new(gate, writer);
    let receipt = owner.edge(owner.token(), A, Edge::Down);
    assert_eq!(receipt.delivery(), DeliveryFact::Accepted);
    assert_eq!(
        receipt.result(),
        Err(Error::Gate(GateError::CaptureUnknown))
    );
    assert_eq!(receipt.boundary(), Err(GateError::CaptureUnknown));
    assert_eq!(receipt.possible_owned(), A_BIT);
    assert_eq!(owner.count(), 1);
    assert!(!owner.cleanup().complete());
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down)]);
}

#[test]
fn accepted_cleanup_up_can_clear_ownership_without_reviving_a_revoked_epoch() {
    let (capture, gate) = fixture(0);
    let callback = Rc::clone(&capture);
    let (writer, calls) = writer(move |_, edge| {
        if edge == Edge::Up {
            assert_eq!(
                callback.borrow_mut().observe(30, true, 1, false),
                Err(InputError::ProgramCollision)
            );
        }
        Delivery::Accepted
    });
    let mut owner = GameAccepted::new(gate, writer);
    accepted(&mut owner, A, Edge::Down);
    let cleanup = owner.cleanup();
    assert!(cleanup.complete());
    let receipt = cleanup.receipts()[0];
    assert_eq!(receipt.edge(), Edge::Up);
    assert_eq!(receipt.delivery(), DeliveryFact::Accepted);
    assert_eq!(receipt.result(), Ok(()));
    assert_eq!(
        receipt.boundary(),
        Err(GateError::Boundary(InputError::ProgramCollision))
    );
    assert_eq!(receipt.possible_owned(), 0);
    assert!(owner.clean());
    let down = owner.edge(owner.token(), B, Edge::Down);
    assert_eq!(down.delivery(), DeliveryFact::WriterNotCalled);
    assert!(down.result().is_err());
    assert_eq!(&*calls.borrow(), &[(A, Edge::Down), (A, Edge::Up)]);
}
