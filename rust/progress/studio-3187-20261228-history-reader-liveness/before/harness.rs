//! Includes the unmodified production reader.rs. Only archive IO and the
//! Win32 wake boundary are replaced, so Drop, cancellation and joining are real.
#![allow(dead_code, non_snake_case)]
use std::{
    sync::{Barrier, OnceLock, atomic::{AtomicUsize, Ordering}, mpsc},
    thread,
    time::{Duration, Instant},
};

struct Gate {
    entered: Barrier,
    release: Barrier,
    cancelled: mpsc::Sender<()>,
    wake_calls: AtomicUsize,
}
static GATE: OnceLock<Gate> = OnceLock::new();

mod session {
    pub mod attempt_review {
        pub struct Receipt;
        pub struct Summary;
    }
}

mod host {
    use super::*;
    pub type Handle = isize;
    pub unsafe fn PostMessageW(_: Handle, message: u32, wparam: usize, lparam: isize) -> i32 {
        assert_eq!(message, reader::READY);
        assert_eq!((wparam, lparam), (0, 0));
        crate::GATE.get().unwrap().wake_calls.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        1
    }
    pub mod catalog {
        use std::{path::Path, sync::atomic::{AtomicBool, Ordering}};
        pub struct Catalog;
        impl Catalog {
            pub fn read(_: &Path, cancelled: &AtomicBool) -> Result<Self, &'static str> {
                let gate = crate::GATE.get().unwrap();
                // This observer proves production Drop actually entered and set
                // cancellation; the read itself stays held at a real barrier.
                std::thread::scope(|scope| {
                    scope.spawn(|| {
                        while !cancelled.load(Ordering::Acquire) {
                            std::thread::yield_now();
                        }
                        gate.cancelled.send(()).unwrap();
                    });
                    gate.entered.wait();
                    gate.release.wait();
                });
                Ok(Self)
            }
        }
        pub mod detail {
            use crate::session::attempt_review::{Receipt, Summary};
            use std::{path::Path, sync::atomic::AtomicBool};
            pub struct Opened;
            pub fn open_detail(_: &Path, _: &Receipt, _: &[Summary], _: &AtomicBool) -> Result<Opened, &'static str> {
                unreachable!("catalog request only")
            }
        }
    }
    pub mod reader {
        include!("reader.rs");
    }
    fn start() -> reader::Job {
        reader::Job::start(std::path::PathBuf::from("held-read"), reader::Request::Catalog, 47, 1).unwrap()
    }

    pub fn run() {
    let (cancelled_tx, cancelled_rx) = mpsc::channel();
    assert!(GATE.set(Gate {
        entered: Barrier::new(2),
        release: Barrier::new(2),
        cancelled: cancelled_tx,
        wake_calls: AtomicUsize::new(0),
    }).is_ok());
    let gate = GATE.get().unwrap();
    let job = start();
    assert_eq!(job.revision, 47);
    gate.entered.wait();
    assert!(job.poll().is_none());
    let (closed_tx, closed_rx) = mpsc::channel();
    let ui = thread::spawn(move || {
        drop(job); // This is the exact production Job::Drop.
        closed_tx.send(()).unwrap();
    });
    cancelled_rx.recv_timeout(Duration::from_secs(5)).expect("production Drop sets cancellation");
    let timeout_ms = 250;
    let drop_completed_while_read_held = match closed_rx.recv_timeout(Duration::from_millis(timeout_ms)) {
        Ok(()) => true,
        Err(mpsc::RecvTimeoutError::Timeout) => false,
        Err(error) => panic!("teardown worker disconnected: {error}"),
    };
    let released_at = Instant::now();
    gate.release.wait();
    if !drop_completed_while_read_held {
        closed_rx.recv_timeout(Duration::from_secs(5)).expect("teardown completes after held read released");
    }
    ui.join().unwrap();
    let release_to_teardown_us = released_at.elapsed().as_micros();
    let wakes = gate.wake_calls.load(Ordering::Acquire);
    assert_eq!(wakes, 1);
    println!("{{\n  \"test\": \"history reader production Drop while catalog read is held\",\n  \"production_source\": \"reader.rs\",\n  \"cancellation_observed_before_release\": true,\n  \"read_held_during_observation\": true,\n  \"observation_timeout_ms\": {timeout_ms},\n  \"drop_completed_while_read_held\": {drop_completed_while_read_held},\n  \"drop_completed_after_release\": true,\n  \"release_to_teardown_us\": {release_to_teardown_us},\n  \"harmless_wake_calls\": {wakes},\n  \"liveness_requirement_passed\": {drop_completed_while_read_held},\n  \"baseline_failure_reproduced\": {}\n}}", !drop_completed_while_read_held);
    assert!(!drop_completed_while_read_held, "the captured baseline should reproduce its blocking teardown");
}

}

fn main() { host::run(); }
