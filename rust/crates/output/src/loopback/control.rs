//! Explicit capture ownership. Cancellation is terminal and wins over Stop.
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Signal {
    #[default]
    Continue,
    Stop,
    Cancel,
}

#[derive(Default)]
pub struct Control(AtomicU8);
impl Control {
    pub fn stop(&self) {
        let _ = self
            .0
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
    }
    pub fn cancel(&self) {
        self.0.store(2, Ordering::Release);
    }
    pub fn signal(&self) -> Signal {
        match self.0.load(Ordering::Acquire) {
            0 => Signal::Continue,
            1 => Signal::Stop,
            _ => Signal::Cancel,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Countdown(u8),
    Recording { frames: u64, packets: u32 },
    Finishing,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_cannot_be_revoked_by_a_late_stop() {
        let c = Control::default();
        assert_eq!(c.signal(), Signal::Continue);
        c.stop();
        assert_eq!(c.signal(), Signal::Stop);
        c.cancel();
        c.stop();
        assert_eq!(c.signal(), Signal::Cancel);
    }
}
