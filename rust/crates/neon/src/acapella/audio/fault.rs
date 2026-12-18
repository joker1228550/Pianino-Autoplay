//! Bounded observations from actual P09 audio failure boundaries. No path,
//! endpoint identity, decoder text or panic payload enters this journal.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// Append-only wire assignments. Existing bits must never be repurposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Fault {
    Decoder = 0,
    Underrun = 1,
    SourceInvariant = 2,
    CableOpen = 3,
    CablePadding = 4,
    CableSubmit = 5,
    CableStart = 6,
    CablePause = 7,
    CableReset = 8,
    CableQueueInvariant = 9,
    CableStalled = 10,
    CableFrozenQueue = 11,
    MonitorOpen = 12,
    MonitorPadding = 13,
    MonitorSubmit = 14,
    MonitorStart = 15,
    MonitorPause = 16,
    MonitorReset = 17,
    MonitorQueueInvariant = 18,
    MonitorStalled = 19,
    MonitorFrozenQueue = 20,
    DeviceClockRead = 21,
    ClockDiscontinuity = 22,
    RouteSkew = 23,
    BufferOverflow = 24,
    TransportInvariant = 25,
    SeekTimeout = 26,
    SeekPosition = 27,
    EndpointEnumeration = 28,
    CableUnavailable = 29,
    MonitorUnavailable = 30,
}

const ALL: [Fault; 31] = [
    Fault::Decoder,
    Fault::Underrun,
    Fault::SourceInvariant,
    Fault::CableOpen,
    Fault::CablePadding,
    Fault::CableSubmit,
    Fault::CableStart,
    Fault::CablePause,
    Fault::CableReset,
    Fault::CableQueueInvariant,
    Fault::CableStalled,
    Fault::CableFrozenQueue,
    Fault::MonitorOpen,
    Fault::MonitorPadding,
    Fault::MonitorSubmit,
    Fault::MonitorStart,
    Fault::MonitorPause,
    Fault::MonitorReset,
    Fault::MonitorQueueInvariant,
    Fault::MonitorStalled,
    Fault::MonitorFrozenQueue,
    Fault::DeviceClockRead,
    Fault::ClockDiscontinuity,
    Fault::RouteSkew,
    Fault::BufferOverflow,
    Fault::TransportInvariant,
    Fault::SeekTimeout,
    Fault::SeekPosition,
    Fault::EndpointEnumeration,
    Fault::CableUnavailable,
    Fault::MonitorUnavailable,
];

impl Fault {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Decoder => "decoder",
            Self::Underrun => "underrun",
            Self::SourceInvariant => "source_invariant",
            Self::CableOpen => "cable_open",
            Self::CablePadding => "cable_padding",
            Self::CableSubmit => "cable_submit",
            Self::CableStart => "cable_start",
            Self::CablePause => "cable_pause",
            Self::CableReset => "cable_reset",
            Self::CableQueueInvariant => "cable_queue_invariant",
            Self::CableStalled => "cable_stalled",
            Self::CableFrozenQueue => "cable_frozen_queue",
            Self::MonitorOpen => "monitor_open",
            Self::MonitorPadding => "monitor_padding",
            Self::MonitorSubmit => "monitor_submit",
            Self::MonitorStart => "monitor_start",
            Self::MonitorPause => "monitor_pause",
            Self::MonitorReset => "monitor_reset",
            Self::MonitorQueueInvariant => "monitor_queue_invariant",
            Self::MonitorStalled => "monitor_stalled",
            Self::MonitorFrozenQueue => "monitor_frozen_queue",
            Self::DeviceClockRead => "device_clock_read",
            Self::ClockDiscontinuity => "clock_discontinuity",
            Self::RouteSkew => "route_skew",
            Self::BufferOverflow => "buffer_overflow",
            Self::TransportInvariant => "transport_invariant",
            Self::SeekTimeout => "seek_timeout",
            Self::SeekPosition => "seek_position",
            Self::EndpointEnumeration => "endpoint_enumeration",
            Self::CableUnavailable => "cable_unavailable",
            Self::MonitorUnavailable => "monitor_unavailable",
        }
    }

    const fn bit(self) -> u64 {
        1 << self as u8
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults(u64);

impl Faults {
    /// Reject unknown future/private fields instead of treating them as a
    /// trusted observation. Zero means observed with no recorded failure.
    pub const fn from_bits(bits: u64) -> Option<Self> {
        if bits & !((1 << ALL.len()) - 1) == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    pub const fn bits(self) -> u64 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, fault: Fault) -> bool {
        self.0 & fault.bit() != 0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn insert(&mut self, fault: Fault) {
        self.0 |= fault.bit();
    }

    pub fn iter(self) -> impl Iterator<Item = Fault> {
        ALL.into_iter().filter(move |&fault| self.contains(fault))
    }
}

/// One sticky bitset shared by decoder and owner. Publishing a failure
/// never waits for PCM, allocates a message or clears an earlier cause.
#[derive(Clone, Debug, Default)]
pub struct FaultLog(Arc<AtomicU64>);

impl FaultLog {
    pub fn snapshot(&self) -> Faults {
        Faults(self.0.load(Ordering::Acquire))
    }

    pub fn record(&self, fault: Fault) {
        self.0.fetch_or(fault.bit(), Ordering::AcqRel);
    }

    pub(super) fn extend(&self, faults: Faults) {
        if !faults.is_empty() {
            self.0.fetch_or(faults.bits(), Ordering::AcqRel);
        }
    }

    pub(super) fn observe<T>(&self, result: Result<T, String>, fault: Fault) -> Result<T, String> {
        result.inspect_err(|_| self.record(fault))
    }

    pub(super) fn fallback<T>(&self, result: Result<T, String>) -> Result<T, String> {
        result.inspect_err(|_| {
            if self.snapshot().is_empty() {
                self.record(Fault::TransportInvariant);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_wire_bits_are_strict_unique_and_sticky_across_threads() {
        let log = FaultLog::default();
        let worker = log.clone();
        std::thread::spawn(move || {
            worker.record(Fault::Decoder);
            worker.record(Fault::Underrun);
        })
        .join()
        .unwrap();
        log.record(Fault::MonitorReset);
        log.record(Fault::Underrun);
        let observed = log.snapshot();
        assert_eq!(observed.iter().count(), 3);
        assert!(observed.contains(Fault::Decoder));
        assert!(observed.contains(Fault::Underrun));
        assert!(observed.contains(Fault::MonitorReset));
        assert_eq!(Faults::from_bits(observed.bits()), Some(observed));
        assert_eq!(Faults::from_bits(1 << ALL.len()), None);
        assert_eq!(Faults::from_bits(u64::MAX), None);
        let all = Faults::from_bits((1 << ALL.len()) - 1).unwrap();
        assert_eq!(all.iter().count(), ALL.len());
        let mut codes = all.iter().map(Fault::code).collect::<Vec<_>>();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), ALL.len());
    }
}
