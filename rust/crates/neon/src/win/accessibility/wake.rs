//! One outstanding owner wake, with an immutable generation rather than
//! pointer payloads. All methods run on the owning STA. A nested modal
//! pump may consume a wake without borrowing App; the outer flush then
//! schedules remaining work. Stale or duplicate messages have no authority.

#[derive(Default)]
pub(super) struct Wake {
    next: usize,
    posted: Option<usize>,
    sent: usize,
    received: usize,
    rejected: usize,
    failed: usize,
}

impl Wake {
    pub(super) fn ensure(&mut self, post: impl FnOnce(usize) -> bool) -> bool {
        if self.posted.is_some() {
            return true;
        }
        let Some(token) = self.next.checked_add(1) else {
            self.failed = self.failed.saturating_add(1);
            return false;
        };
        self.next = token;
        if !post(token) {
            self.failed = self.failed.saturating_add(1);
            return false;
        }
        self.posted = Some(token);
        self.sent = self.sent.saturating_add(1);
        true
    }

    pub(super) fn receive(&mut self, token: usize) -> bool {
        if self.posted != Some(token) {
            self.rejected = self.rejected.saturating_add(1);
            return false;
        }
        self.posted = None;
        self.received = self.received.saturating_add(1);
        true
    }

    pub(super) fn metric(&self, key: usize) -> isize {
        match key {
            997 => self.sent as isize,
            998 => self.received as isize,
            999 => self.rejected as isize,
            1000 => self.failed as isize,
            1001 => isize::from(self.posted.is_some()),
            _ => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_token_for_many_requests_and_no_replay_after_nested_consumption() {
        let mut gate = Wake::default();
        let mut token = 0;
        assert!(gate.ensure(|id| {
            token = id;
            true
        }));
        for _ in 0..10_000 {
            assert!(gate.ensure(|_| panic!("duplicate OS wake")));
        }
        assert_eq!(gate.metric(997), 1);
        assert!(gate.receive(token));
        assert!(!gate.receive(token));
        let old = token;
        assert!(gate.ensure(|id| {
            token = id;
            true
        }));
        assert_ne!(old, token);
        assert!(!gate.receive(old));
        assert_eq!(gate.metric(1001), 1);
        assert!(gate.receive(token));
        assert_eq!(gate.metric(997), 2);
        assert_eq!(gate.metric(998), 2);
        assert_eq!(gate.metric(999), 2);
        assert_eq!(gate.metric(1001), 0);
    }

    #[test]
    fn failed_post_and_exhausted_generation_never_authorize_a_message() {
        let mut gate = Wake::default();
        let mut token = 0;
        assert!(!gate.ensure(|id| {
            token = id;
            false
        }));
        assert!(!gate.receive(token));
        assert_eq!(gate.metric(997), 0);
        assert_eq!(gate.metric(1000), 1);
        assert!(gate.ensure(|id| {
            token = id;
            true
        }));
        assert!(gate.receive(token));
        gate.next = usize::MAX;
        assert!(!gate.ensure(|_| panic!("wrapped generation")));
        assert!(!gate.receive(0));
        assert_eq!(gate.metric(1000), 2);
    }
}
