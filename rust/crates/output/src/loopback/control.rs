//! Explicit capture ownership. Cancellation is terminal and wins over Stop.
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Signal {
    #[default]
    Continue,
    Stop,
    Cancel,
}

/// Distinguish the requested frame limit from a wall-clock timeout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Termination {
    Finished,
    Stopped,
    Cancelled,
    DeviceError,
    NoPackets,
    Incomplete,
}

impl Termination {
    /// Resolve once after the native client has stopped. A cancellation
    /// already accepted by the owner takes precedence over normal completion.
    pub fn resolve(signal: Signal, device_error: bool, frames: usize, full: bool) -> Self {
        if signal == Signal::Cancel {
            Self::Cancelled
        } else if device_error {
            Self::DeviceError
        } else if frames == 0 {
            Self::NoPackets
        } else if signal == Signal::Stop {
            Self::Stopped
        } else if full {
            Self::Finished
        } else {
            Self::Incomplete
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Finished => "finished",
            Self::Stopped => "stopped",
            Self::Cancelled => "cancelled",
            Self::DeviceError => "device-error",
            Self::NoPackets => "no-packets",
            Self::Incomplete => "incomplete",
        }
    }

    pub fn user_stopped(self) -> bool {
        matches!(self, Self::Stopped | Self::Cancelled)
    }

    pub fn failed(self) -> bool {
        matches!(self, Self::DeviceError | Self::Cancelled | Self::Incomplete)
    }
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
    fn terminal_capture_reason_never_confuses_elapsed_time_with_received_frames() {
        use Termination::*;
        for (signal, error, frames, full, expected) in [
            (Signal::Continue, false, 44100, true, Finished),
            (Signal::Continue, false, 44099, false, Incomplete),
            (Signal::Continue, false, 0, false, NoPackets),
            (Signal::Stop, false, 100, false, Stopped),
            (Signal::Stop, false, 0, false, NoPackets),
            (Signal::Stop, true, 100, false, DeviceError),
            (Signal::Continue, true, 44100, true, DeviceError),
            (Signal::Cancel, false, 44100, true, Cancelled),
            (Signal::Cancel, true, 0, false, Cancelled),
        ] {
            assert_eq!(Termination::resolve(signal, error, frames, full), expected);
        }
        assert!(Incomplete.failed());
        assert!(!Incomplete.user_stopped());
        assert_eq!(Incomplete.label(), "incomplete");
        assert!(!Stopped.failed() && Stopped.user_stopped());
    }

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
