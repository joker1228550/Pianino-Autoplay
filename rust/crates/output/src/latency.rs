//! Shared render buffer policy. Neither the requested duration nor the
//! accepted capacity is a measurement of physical sound latency.
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BufferProfile {
    #[default]
    Stable,
    LowLatency,
}

impl BufferProfile {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Устойчивый",
            Self::LowLatency => "Малая задержка",
        }
    }

    /// REFERENCE_TIME uses 100 ns units. GetDevicePeriod's second output is
    /// an exclusive-mode minimum and must never select a shared period.
    /// https://learn.microsoft.com/windows/win32/api/audioclient/nf-audioclient-iaudioclient-initialize
    pub fn shared_duration(self, shared_period: i64) -> Option<i64> {
        (shared_period > 0).then(|| match self {
            Self::Stable => shared_period.saturating_mul(4).clamp(400_000, 1_000_000),
            // In shared mode zero requests the engine's minimum buffer.
            // GetBufferSize after Initialize remains the accepted capacity.
            Self::LowLatency => 0,
        })
    }

    /// Preserve every existing Stable key. Even when Windows accepts the
    /// same capacity, another policy must not inherit a saved calibration.
    pub fn identity(self, endpoint: &str, negotiated: &str) -> String {
        let mut key = format!("{endpoint} | {negotiated}");
        if self == Self::LowLatency {
            key.push_str(" | buffer-profile=low-latency-v1");
        }
        key
    }

    /// Keep the established Stable cadence. A smaller accepted buffer must
    /// be serviced within half of both its span and the shared engine period.
    /// This is a requested worker wait, not a real-time scheduling guarantee.
    pub fn poll_interval(self, shared_period: i64, frames: u32, rate: u32) -> Duration {
        let established = Duration::from_millis(3);
        if self == Self::Stable || shared_period <= 0 || frames == 0 || rate == 0 {
            return established;
        }
        let period_ns = (shared_period as u64).saturating_mul(100);
        let buffer_ns = u64::from(frames) * 1_000_000_000 / u64::from(rate);
        established.min(Duration::from_nanos((period_ns.min(buffer_ns) / 2).max(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_requests_and_keys_remain_exact_while_low_latency_is_explicit() {
        for (period, request) in [
            (1, 400_000),
            (100_000, 400_000),
            (200_000, 800_000),
            (300_000, 1_000_000),
            (i64::MAX, 1_000_000),
        ] {
            assert_eq!(BufferProfile::Stable.shared_duration(period), Some(request));
            assert_eq!(BufferProfile::LowLatency.shared_duration(period), Some(0));
        }
        for period in [0, -1, i64::MIN] {
            assert_eq!(BufferProfile::Stable.shared_duration(period), None);
            assert_eq!(BufferProfile::LowLatency.shared_duration(period), None);
        }
        let old = "endpoint-A | WASAPI · 48000 Гц · 2 кан. · 32 бит · буфер 1764 кадров при 44100 Гц · период 10.00 мс · источник 2 кан.";
        let negotiated = old.split_once(" | ").unwrap().1;
        assert_eq!(
            BufferProfile::Stable.identity("endpoint-A", negotiated),
            old
        );
        assert_ne!(
            BufferProfile::LowLatency.identity("endpoint-A", negotiated),
            old
        );
        assert_ne!(
            BufferProfile::LowLatency.identity("endpoint-A", negotiated),
            BufferProfile::LowLatency.identity("endpoint-B", negotiated)
        );
    }

    #[test]
    fn small_shared_buffer_adjusts_only_low_latency_worker_wait() {
        let stable = BufferProfile::Stable;
        let low = BufferProfile::LowLatency;
        assert_eq!(
            stable.poll_interval(10_000, 44, 44_100),
            Duration::from_millis(3)
        );
        assert_eq!(
            low.poll_interval(100_000, 441, 44_100),
            Duration::from_millis(3)
        );
        assert_eq!(
            low.poll_interval(10_000, 441, 44_100),
            Duration::from_micros(500)
        );
        assert_eq!(
            low.poll_interval(100_000, 44, 44_100),
            Duration::from_nanos(498_866)
        );
    }
}
