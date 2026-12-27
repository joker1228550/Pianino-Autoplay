//! A progress deadline belongs only to a nonempty accepted-input ledger.
//! No queued pulse can revive an expired owner. This module has no worker
//! timer, transport, OS dependency or authority to emit input.
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub(in crate::acapella::input) const PULSE_INTERVAL: Duration = Duration::from_millis(250);
pub(in crate::acapella::input) const STALL_TIMEOUT: Duration = Duration::from_secs(2);
pub(in crate::acapella::input) const OWNER_POLL: Duration = Duration::from_millis(50);

#[derive(Default)]
pub(in crate::acapella::input) struct PulseBudget {
    last: Cell<Option<Instant>>,
}

impl PulseBudget {
    pub fn claim(&self, now: Instant) -> bool {
        if self
            .last
            .get()
            .is_some_and(|last| now.saturating_duration_since(last) < PULSE_INTERVAL)
        {
            return false;
        }
        self.last.set(Some(now));
        true
    }
}

#[derive(Default)]
pub(in crate::acapella::input) struct Watchdog {
    deadline: Option<Instant>,
    next_probe: Option<Instant>,
    expired: bool,
}

impl Watchdog {
    /// Check this BEFORE consuming a pulse or accepting another Down.
    /// Eight missing pulse periods tolerate ordinary scheduler variation;
    /// the owner's existing 50ms poll bounds the next expiry observation.
    pub fn expired(&mut self, now: Instant, held: bool) -> bool {
        if self.expired {
            return true;
        }
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.expired = true;
            return true;
        }
        if !held {
            self.deadline = None;
            self.next_probe = None;
            return false;
        }
        self.deadline.get_or_insert_with(|| now + STALL_TIMEOUT);
        if self.next_probe.is_none() {
            self.next_probe = Some(now);
        }
        self.expired
    }

    /// A bounded probe also prevents a continuously busy command pipe
    /// from starving the independent progress event. No per-note wait.
    pub fn probe_due(&mut self, now: Instant) -> bool {
        if self.expired || self.next_probe.is_none_or(|next| now < next) {
            return false;
        }
        self.next_probe = Some(now + OWNER_POLL);
        true
    }

    pub fn pulse(&mut self, now: Instant) {
        if self.deadline.is_some() && !self.expired(now, true) {
            self.deadline = Some(now + STALL_TIMEOUT);
            self.next_probe = Some(now + OWNER_POLL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_input_has_no_deadline_and_late_pulses_never_revive_expiry() {
        let start = Instant::now();
        let mut watchdog = Watchdog::default();
        watchdog.pulse(start);
        assert!(!watchdog.expired(start + Duration::from_secs(120), false));
        let first_down = start + Duration::from_secs(121);
        assert!(!watchdog.expired(first_down, true));
        assert!(!watchdog.expired(first_down + STALL_TIMEOUT - Duration::from_nanos(1), true));
        assert!(watchdog.expired(first_down + STALL_TIMEOUT, true));
        watchdog.pulse(first_down + STALL_TIMEOUT);
        assert!(watchdog.expired(first_down + STALL_TIMEOUT, false));
        assert!(watchdog.expired(first_down + STALL_TIMEOUT + PULSE_INTERVAL, true));
    }

    #[test]
    fn real_progress_keeps_paused_holds_live_and_last_up_disarms_deadline() {
        let start = Instant::now();
        let mut watchdog = Watchdog::default();
        for step in 0..24 {
            let now = start + PULSE_INTERVAL * step;
            assert!(!watchdog.expired(now, true));
            watchdog.pulse(now);
        }
        let last_up = start + Duration::from_secs(6);
        assert!(!watchdog.expired(last_up, false));
        assert!(!watchdog.expired(last_up + Duration::from_secs(300), false));
        assert!(!watchdog.expired(last_up + Duration::from_secs(301), true));
    }

    #[test]
    fn late_last_up_cannot_erase_the_deadline_that_expired_while_held() {
        let start = Instant::now();
        let mut watchdog = Watchdog::default();
        assert!(!watchdog.expired(start, true));
        assert!(watchdog.expired(start + STALL_TIMEOUT, false));
        watchdog.pulse(start + STALL_TIMEOUT);
        assert!(watchdog.expired(start + STALL_TIMEOUT + PULSE_INTERVAL, true));
    }

    #[test]
    fn pulse_emission_and_busy_owner_probes_have_fixed_budgets() {
        let start = Instant::now();
        let budget = PulseBudget::default();
        let emitted = (0..=200)
            .filter(|step| budget.claim(start + Duration::from_millis(5) * *step))
            .count();
        assert_eq!(emitted, 5); // Initial pulse, then one every 250ms.
        assert!(!budget.claim(start));
        let mut watchdog = Watchdog::default();
        assert!(!watchdog.probe_due(start));
        assert!(!watchdog.expired(start, true));
        assert!(watchdog.probe_due(start));
        assert!(!watchdog.probe_due(start + OWNER_POLL - Duration::from_nanos(1)));
        assert!(watchdog.probe_due(start + OWNER_POLL));
    }
}
