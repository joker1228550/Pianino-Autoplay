use super::*;
use crate::acapella::{
    game_collision::{self, CaptureGuard, Delivery},
    input::{
        Edge, PhysicalKey,
        game_accepted::{DeliveryFact, GameAccepted},
    },
};
#[cfg(windows)]
use crate::acapella::{
    recovery::{self, RecoveryState},
    test_fs::TestDir,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

const A: PhysicalKey = PhysicalKey(30);
const SHIFT: PhysicalKey = PhysicalKey(42);
const A_BIT: u64 = 1 << 30;

#[derive(Default)]
struct Store {
    commits: usize,
    fail: bool,
}

struct MemoryLease(Rc<RefCell<Store>>);

impl DurableLease for MemoryLease {
    fn finish(&mut self) -> Result<(), String> {
        let mut store = self.0.borrow_mut();
        store.commits += 1;
        if store.fail {
            Err("fixture durable commit failed".into())
        } else {
            Ok(())
        }
    }
}

struct Capture {
    token: Rc<Cell<Token>>,
    target_current: Rc<Cell<bool>>,
    stops: Rc<Cell<usize>>,
    error: Arc<AtomicU8>,
    guard: Rc<RefCell<CaptureGuard>>,
}

impl CaptureBoundary for Capture {
    fn token(&self) -> Token {
        self.token.get()
    }
    fn healthy(&self) -> bool {
        self.target_current.get()
            && self.error.load(Ordering::Acquire) == 0
            && self.guard.borrow().validity().load(Ordering::SeqCst)
    }
    fn stop(&self, expected: Token) -> Result<(), InputError> {
        if expected != self.token.get() {
            return Err(InputError::StaleToken);
        }
        self.stops.set(self.stops.get() + 1);
        let _ = self.error.compare_exchange(
            0,
            InputError::Stopped as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        Ok(())
    }
}

struct Sender {
    calls: Rc<RefCell<Vec<(PhysicalKey, Edge, usize)>>>,
    stops: Rc<Cell<usize>>,
    down: Rc<Cell<Delivery>>,
    up: Rc<Cell<Delivery>>,
    lease_probe: Option<Box<dyn Fn()>>,
}

impl Writer for Sender {
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Delivery {
        if let Some(probe) = &self.lease_probe {
            probe();
        }
        self.calls.borrow_mut().push((key, edge, self.stops.get()));
        if edge == Edge::Down {
            self.down.get()
        } else {
            self.up.get()
        }
    }
}

struct Fixture<L: DurableLease> {
    owner: Lifecycle<Capture, Sender, L>,
    calls: Rc<RefCell<Vec<(PhysicalKey, Edge, usize)>>>,
    capture: Rc<RefCell<CaptureGuard>>,
    capture_token: Rc<Cell<Token>>,
    target_current: Rc<Cell<bool>>,
    source_stops: Rc<Cell<usize>>,
    down: Rc<Cell<Delivery>>,
    up: Rc<Cell<Delivery>>,
}

fn fixture_with<L: DurableLease>(lease: L, lease_probe: Option<Box<dyn Fn()>>) -> Fixture<L> {
    let token = Token::fixture(91, 7);
    let error = Arc::new(AtomicU8::new(0));
    let (mut guard, gate) = game_collision::bind(token, [A_BIT, A_BIT], Arc::clone(&error));
    guard.seed(0, 0);
    let capture = Rc::new(RefCell::new(guard));
    let capture_token = Rc::new(Cell::new(token));
    let target_current = Rc::new(Cell::new(true));
    let source_stops = Rc::new(Cell::new(0));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let down = Rc::new(Cell::new(Delivery::Accepted));
    let up = Rc::new(Cell::new(Delivery::Accepted));
    let sender = Sender {
        calls: Rc::clone(&calls),
        stops: Rc::clone(&source_stops),
        down: Rc::clone(&down),
        up: Rc::clone(&up),
        lease_probe,
    };
    Fixture {
        owner: Lifecycle {
            generation: 91,
            token,
            capture: Capture {
                token: Rc::clone(&capture_token),
                target_current: Rc::clone(&target_current),
                stops: Rc::clone(&source_stops),
                error,
                guard: Rc::clone(&capture),
            },
            endpoint: Endpoint::new(GameAccepted::new(gate, sender)),
            lease,
            faulted: false,
            finalized: None,
        },
        calls,
        capture,
        capture_token,
        target_current,
        source_stops,
        down,
        up,
    }
}

fn fixture() -> (Fixture<MemoryLease>, Rc<RefCell<Store>>) {
    let store = Rc::new(RefCell::new(Store::default()));
    (fixture_with(MemoryLease(Rc::clone(&store)), None), store)
}

fn request<L: DurableLease>(
    fixture: &Fixture<L>,
    sequence: u64,
    key: PhysicalKey,
    edge: Edge,
) -> Request {
    Request::new(
        fixture.owner.endpoint.identity(),
        sequence,
        Command::Edge(key, edge),
        u64::MAX,
    )
    .unwrap()
}

fn edge(reply: Reply) -> crate::acapella::input::game_wire::EdgeReply {
    let Reply::Edge(reply) = reply else {
        panic!("exact edge receipt required")
    };
    reply
}

#[test]
fn no_hot_path_commit_then_source_stop_guarded_up_and_one_terminal_commit() {
    let (mut f, store) = fixture();
    let down_request = request(&f, 1, A, Edge::Down);
    let accepted = edge(f.owner.apply(down_request, || 10).unwrap());
    assert_eq!(accepted.delivery(), DeliveryFact::Accepted);
    assert_eq!(store.borrow().commits, 0);
    let done = f.owner.terminal(
        EndReason::Cancelled,
        1_000,
        || 20,
        || panic!("no retry needed"),
    );
    assert!(done.program_clean() && done.lease_clean());
    assert_eq!(done.receipt().token(), f.owner.token);
    assert_eq!(done.receipt().generation(), 91);
    assert_eq!(f.source_stops.get(), 1);
    assert_eq!(&*f.calls.borrow(), &[(A, Edge::Down, 0), (A, Edge::Up, 1)]);
    assert_eq!(store.borrow().commits, 1);
    assert_eq!(accepted.delivery(), DeliveryFact::Accepted);
    let again = f.owner.terminal(
        EndReason::Fault,
        0,
        || panic!("cached terminal clock"),
        || panic!("cached wait"),
    );
    assert_eq!(again.receipt(), done.receipt());
    assert_eq!(store.borrow().commits, 1);
    let denied = request(&f, 2, A, Edge::Down);
    assert_eq!(
        f.owner.apply(denied, || panic!("closed owner clock")),
        Err(Error::Closed)
    );
    assert_eq!(f.calls.borrow().len(), 2);
}

#[test]
fn actual_accepted_up_and_storage_failure_remain_separate_without_a_repeated_up() {
    let (mut f, store) = fixture();
    let down = request(&f, 1, A, Edge::Down);
    f.owner.apply(down, || 10).unwrap();
    let up = request(&f, 2, A, Edge::Up);
    let accepted = edge(f.owner.apply(up, || 20).unwrap());
    assert_eq!(accepted.delivery(), DeliveryFact::Accepted);
    assert_eq!(accepted.snapshot().possible_owned(), 0);
    store.borrow_mut().fail = true;
    let done = f.owner.terminal(
        EndReason::Normal,
        1_000,
        || 30,
        || panic!("already released"),
    );
    assert!(done.program_clean());
    assert!(!done.lease_clean());
    assert_eq!(
        done.receipt().storage_error(),
        Some(StorageError::CommitFailed)
    );
    assert!(done.persistence_error().unwrap().contains("commit failed"));
    assert_eq!(accepted.delivery(), DeliveryFact::Accepted);
    assert_eq!(f.calls.borrow().len(), 2);
    store.borrow_mut().fail = false;
    let again = f.owner.terminal(
        EndReason::Normal,
        2_000,
        || panic!("no second commit"),
        || {},
    );
    assert_eq!(again.receipt(), done.receipt());
    assert_eq!(store.borrow().commits, 1);
    assert_eq!(f.calls.borrow().len(), 2);
}

#[test]
fn unknown_up_keeps_the_possible_mask_and_does_not_write_clean_at_timeout() {
    let (mut f, store) = fixture();
    let down = request(&f, 1, A, Edge::Down);
    f.owner.apply(down, || 10).unwrap();
    f.up.set(Delivery::Unknown);
    let now = Cell::new(20);
    let done = f
        .owner
        .terminal(EndReason::Fault, 21, || now.get(), || now.set(21));
    assert!(!done.program_clean() && !done.lease_clean());
    assert_eq!(done.receipt().possible_owned(), A_BIT);
    assert_eq!(store.borrow().commits, 0);
    assert_eq!(&*f.calls.borrow(), &[(A, Edge::Down, 0), (A, Edge::Up, 1)]);
    assert_eq!(f.owner.endpoint.possible_owned(), A_BIT);
}

#[test]
fn a_confirmed_guarded_up_can_resolve_ambiguous_down_without_changing_its_receipt() {
    let (mut f, store) = fixture();
    f.down.set(Delivery::Unknown);
    let down = request(&f, 1, A, Edge::Down);
    let ambiguous = edge(f.owner.apply(down, || 10).unwrap());
    assert_eq!(ambiguous.delivery(), DeliveryFact::Unknown);
    assert_eq!(ambiguous.snapshot().possible_owned(), A_BIT);
    let done = f.owner.terminal(
        EndReason::Fault,
        1_000,
        || 20,
        || panic!("one known cleanup"),
    );
    assert!(done.program_clean() && done.lease_clean());
    assert_eq!(store.borrow().commits, 1);
    assert_eq!(ambiguous.delivery(), DeliveryFact::Unknown);
    assert_eq!(&*f.calls.borrow(), &[(A, Edge::Down, 0), (A, Edge::Up, 1)]);
}

#[test]
fn lost_capture_retains_the_active_lease_and_never_invokes_the_up_writer() {
    let (mut f, store) = fixture();
    let down = request(&f, 1, A, Edge::Down);
    f.owner.apply(down, || 10).unwrap();
    f.capture.borrow().invalidate();
    let done = f.owner.terminal(
        EndReason::Fault,
        1_000,
        || 20,
        || panic!("unknown capture cannot heal"),
    );
    assert_eq!(
        done.reply().snapshot().boundary(),
        Err(GateError::CaptureUnknown)
    );
    assert_eq!(done.receipt().possible_owned(), A_BIT);
    assert!(!done.lease_clean());
    assert_eq!(store.borrow().commits, 0);
    assert_eq!(&*f.calls.borrow(), &[(A, Edge::Down, 0)]);
}

#[test]
fn human_release_is_observed_by_the_same_capture_before_cleanup_can_continue() {
    let (mut f, store) = fixture();
    let down = request(&f, 1, A, Edge::Down);
    f.owner.apply(down, || 10).unwrap();
    let _ = f.capture.borrow_mut().observe(30, true, 1, false);
    let capture = Rc::clone(&f.capture);
    let pauses = Cell::new(0);
    let done = f.owner.terminal(
        EndReason::Cancelled,
        1_000,
        || 20,
        || {
            pauses.set(pauses.get() + 1);
            let _ = capture.borrow_mut().observe(30, false, 2, false);
        },
    );
    assert_eq!(pauses.get(), 1);
    assert!(done.program_clean() && done.lease_clean());
    assert_eq!(f.capture_token.get(), Token::fixture(91, 7));
    assert_eq!(store.borrow().commits, 1);
    assert_eq!(&*f.calls.borrow(), &[(A, Edge::Down, 0), (A, Edge::Up, 1)]);
}

#[test]
fn cleanup_releases_notes_before_shift_and_only_then_commits_clean() {
    let (mut f, store) = fixture();
    for (sequence, key) in [(1, SHIFT), (2, A)] {
        let issued = request(&f, sequence, key, Edge::Down);
        f.owner.apply(issued, || 10).unwrap();
    }
    let done = f.owner.terminal(
        EndReason::Cancelled,
        1_000,
        || 20,
        || panic!("one ordered pass"),
    );
    assert!(done.lease_clean());
    assert_eq!(
        &*f.calls.borrow(),
        &[
            (SHIFT, Edge::Down, 0),
            (A, Edge::Down, 0),
            (A, Edge::Up, 1),
            (SHIFT, Edge::Up, 1),
        ]
    );
    assert_eq!(store.borrow().commits, 1);
}

#[test]
fn a_changed_capture_epoch_cannot_release_or_clean_the_old_owner() {
    let (mut f, store) = fixture();
    let down = request(&f, 1, A, Edge::Down);
    f.owner.apply(down, || 10).unwrap();
    f.capture_token.set(Token::fixture(91, 8));
    let done = f.owner.terminal(
        EndReason::Normal,
        1_000,
        || 20,
        || panic!("replacement capture"),
    );
    assert_eq!(done.receipt().reason(), EndReason::Fault);
    assert_eq!(done.receipt().token(), Token::fixture(91, 7));
    assert_eq!(done.receipt().possible_owned(), A_BIT);
    assert_eq!(f.source_stops.get(), 0);
    assert_eq!(store.borrow().commits, 0);
    assert_eq!(&*f.calls.borrow(), &[(A, Edge::Down, 0)]);
}

#[test]
fn stale_requests_do_not_poison_the_current_child_or_consume_its_sequence() {
    let (mut f, store) = fixture();
    let stale = Request::new(Identity::new(91, 8).unwrap(), 99, Command::Stop, 1).unwrap();
    assert_eq!(
        f.owner.apply(stale, || panic!("stale request clock")),
        Err(Error::Wire(WireError::StaleIdentity))
    );
    assert!(!f.owner.faulted);
    assert_eq!(store.borrow().commits, 0);
    let down = request(&f, 1, A, Edge::Down);
    assert_eq!(
        edge(f.owner.apply(down, || 10).unwrap()).delivery(),
        DeliveryFact::Accepted
    );
}

#[test]
fn normal_completion_requires_a_healthy_target_and_no_prior_terminal_command() {
    for unhealthy_target in [true, false] {
        let (mut f, _) = fixture();
        if unhealthy_target {
            f.target_current.set(false);
        } else {
            let stop = Request::new(f.owner.endpoint.identity(), 1, Command::Stop, 1_000).unwrap();
            f.owner.apply(stop, || 10).unwrap();
        }
        let done = f
            .owner
            .terminal(EndReason::Normal, 1_000, || 20, || panic!("empty owner"));
        assert_eq!(done.receipt().reason(), EndReason::Fault);
        assert!(done.program_clean() && done.lease_clean());
        assert!(f.calls.borrow().is_empty());
    }
}

#[test]
fn capture_revoked_after_pre_stop_health_cannot_publish_normal_completion() {
    let (mut f, store) = fixture();
    let down = request(&f, 1, A, Edge::Down);
    f.owner.apply(down, || 10).unwrap();
    let up = request(&f, 2, A, Edge::Up);
    let accepted = edge(f.owner.apply(up, || 20).unwrap());
    assert_eq!(accepted.delivery(), DeliveryFact::Accepted);
    assert_eq!(accepted.snapshot().possible_owned(), 0);
    let invalidated = Cell::new(false);
    let done = f.owner.terminal(
        EndReason::Normal,
        1_000,
        || {
            // Equivalent to the callback losing focus after the initial
            // healthy check, while the expected Stop is already latched.
            assert_eq!(f.source_stops.get(), 1);
            if !invalidated.replace(true) {
                f.capture.borrow_mut().invalidate();
            }
            30
        },
        || panic!("empty ownership requires no cleanup retry"),
    );
    assert_eq!(done.receipt().reason(), EndReason::Fault);
    assert_eq!(
        done.reply().snapshot().boundary(),
        Err(GateError::CaptureUnknown)
    );
    assert!(done.program_clean() && done.lease_clean());
    assert_eq!(store.borrow().commits, 1);
    assert_eq!(accepted.delivery(), DeliveryFact::Accepted);
    assert_eq!(f.calls.borrow().len(), 2, "no repeated confirmed Up");
}

#[test]
fn cleanup_lifetime_is_capped_even_when_the_parent_deadline_is_unbounded() {
    let (mut f, store) = fixture();
    let down = request(&f, 1, A, Edge::Down);
    f.owner.apply(down, || 10).unwrap();
    let _ = f.capture.borrow_mut().observe(30, true, 1, false);
    let now = Cell::new(20);
    let pauses = Cell::new(0);
    let done = f.owner.terminal(
        EndReason::Fault,
        u64::MAX,
        || now.get(),
        || {
            pauses.set(pauses.get() + 1);
            now.set(now.get() + 500_000_000);
        },
    );
    assert_eq!(pauses.get(), 4);
    assert_eq!(done.reply().snapshot().deadline_ns(), 20 + CLEANUP_NS);
    assert_eq!(done.receipt().possible_owned(), A_BIT);
    assert_eq!(store.borrow().commits, 0);
    assert_eq!(&*f.calls.borrow(), &[(A, Edge::Down, 0)]);
}

#[test]
#[cfg(windows)]
fn the_real_coarse_lease_blocks_restart_after_unconfirmed_cleanup() {
    for accepted_up in [true, false] {
        let root = TestDir::new("game-owner-coarse-lease");
        let name = format!(
            "Local\\PianinoStudio.GameOwner.Test.{}",
            root.0.file_name().unwrap().to_string_lossy()
        );
        let lease = Lease::for_test(&root.0, &name).unwrap();
        let checked_root = root.0.clone();
        let mut f = fixture_with(
            lease,
            Some(Box::new(move || {
                assert_eq!(recovery::status(&checked_root), RecoveryState::Unavailable);
            })),
        );
        let down = request(&f, 1, A, Edge::Down);
        f.owner.apply(down, || 10).unwrap();
        f.up.set(if accepted_up {
            Delivery::Accepted
        } else {
            Delivery::Unknown
        });
        let now = Cell::new(20);
        let done = f
            .owner
            .terminal(EndReason::Cancelled, 21, || now.get(), || now.set(21));
        assert_eq!(done.lease_clean(), accepted_up);
        // The exclusive handle is retained through final receipt access.
        assert_eq!(recovery::status(&root.0), RecoveryState::Unavailable);
        drop(f);
        assert_eq!(
            std::fs::read(root.0.join("active-session.p09")).unwrap(),
            if accepted_up {
                b"PNP09S01C"
            } else {
                b"PNP09S01A"
            }
        );
        assert_eq!(
            recovery::status(&root.0),
            if accepted_up {
                RecoveryState::Ready
            } else {
                RecoveryState::Interrupted
            }
        );
        let next = Lease::for_test(&root.0, &name);
        assert_eq!(next.is_ok(), accepted_up);
        if let Ok(mut next) = next {
            next.finish(true).unwrap();
        }
    }
}
