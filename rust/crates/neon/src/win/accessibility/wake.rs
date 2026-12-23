//! At most one queued wake for the current owner. Tokens are process-wide
//! and cannot be reused after another Runtime is attached.
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn allocate(counter: &AtomicUsize) -> Option<usize> {
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .ok()
        .map(|n| n + 1)
}

#[derive(Default)]
pub(super) struct Wake {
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
        let Some(token) = allocate(&NEXT) else {
            self.failed = self.failed.saturating_add(1);
            return false;
        };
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

    pub(super) fn cancel(&mut self) {
        self.posted = None;
    }

    pub(super) fn metric(&self, key: usize) -> isize {
        let count = match key {
            997 => self.sent,
            998 => self.received,
            999 => self.rejected,
            1000 => self.failed,
            1001 => usize::from(self.posted.is_some()),
            _ => return -1,
        };
        isize::try_from(count).unwrap_or(isize::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_requests_share_one_post_and_retired_owner_tokens_never_rebind() {
        let mut a = Wake::default();
        let mut b = Wake::default();
        let mut first = 0;
        assert!(a.ensure(|token| {
            first = token;
            true
        }));
        for _ in 0..10_000 {
            assert!(a.ensure(|_| panic!("duplicate wake")));
        }
        assert_eq!(a.metric(997), 1);
        a.cancel();
        assert!(!a.receive(first));
        let mut second = 0;
        assert!(b.ensure(|token| {
            second = token;
            true
        }));
        assert_ne!(first, second);
        assert!(!b.receive(first));
        assert_eq!(b.metric(1001), 1);
        assert!(b.receive(second));
        assert!(!b.receive(second));
        assert_eq!(b.metric(998), 1);
        assert_eq!(b.metric(999), 2);
        assert_eq!(b.metric(1001), 0);
    }

    #[test]
    fn failed_post_and_exhausted_global_counter_grant_no_authority() {
        let mut gate = Wake::default();
        let mut failed = 0;
        assert!(!gate.ensure(|token| {
            failed = token;
            false
        }));
        assert!(!gate.receive(failed));
        assert_eq!(gate.metric(1000), 1);
        let mut accepted = 0;
        assert!(gate.ensure(|token| {
            accepted = token;
            true
        }));
        assert_ne!(failed, accepted);
        assert!(gate.receive(accepted));
        let bound = AtomicUsize::new(usize::MAX - 1);
        assert_eq!(allocate(&bound), Some(usize::MAX));
        assert_eq!(allocate(&bound), None);
        assert_eq!(bound.load(Ordering::Relaxed), usize::MAX);
    }
}
