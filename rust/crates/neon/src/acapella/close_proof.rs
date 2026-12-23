//! Development-only bounded synthetic owner synchronization.
//! This module has no access to an input target or audio endpoint.
use std::{
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

pub(super) fn await_close(
    gate: &AtomicU64,
    stopped: impl Fn() -> bool,
) -> Result<(), String> {
    gate.store(1, Ordering::Release);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !stopped() {
        if Instant::now() >= deadline {
            return Err("Synthetic close did not reach owner".into());
        }
        thread::park_timeout(Duration::from_millis(5));
    }
    gate.store(2, Ordering::Release);
    let deadline = Instant::now() + Duration::from_secs(15);
    while gate.load(Ordering::Acquire) != 3 {
        if Instant::now() >= deadline {
            return Err("Synthetic cleanup gate timed out".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}
