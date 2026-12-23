//! One outstanding notification for the STA's already authorized commands.
//! The notification carries no command or element authority.
#[derive(Default)]
pub(super) struct Wake {
    outstanding: bool,
    posted: usize,
    coalesced: usize,
    consumed: usize,
    failed: usize,
}

impl Wake {
    pub(super) fn ensure(&mut self, post: impl FnOnce() -> bool) -> bool {
        if self.outstanding {
            self.coalesced = self.coalesced.saturating_add(1);
            return true;
        }
        if !post() {
            self.failed = self.failed.saturating_add(1);
            return false;
        }
        self.outstanding = true;
        self.posted = self.posted.saturating_add(1);
        true
    }

    pub(super) fn consume(&mut self) -> bool {
        if !std::mem::take(&mut self.outstanding) {
            return false;
        }
        self.consumed = self.consumed.saturating_add(1);
        true
    }

    pub(super) fn metric(&self, key: usize) -> isize {
        match key {
            1020 => self.posted as isize,
            1021 => self.coalesced as isize,
            1022 => self.consumed as isize,
            1023 => self.failed as isize,
            1024 => isize::from(self.outstanding),
            _ => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_owned_wake_coalesces_bursts_and_survives_nested_consumption() {
        let mut wake = Wake::default();
        for _ in 0..1000 {
            assert!(wake.ensure(|| true));
            for _ in 0..32 {
                assert!(wake.ensure(|| panic!("duplicate native post")));
            }
            assert_eq!(wake.metric(1024), 1);
            // Even a nested dispatch that cannot borrow App consumes the
            // notification. The outer owner must be able to post another.
            assert!(wake.consume());
            assert!(!wake.consume());
            assert_eq!(wake.metric(1024), 0);
        }
        assert_eq!(wake.metric(1020), 1000);
        assert_eq!(wake.metric(1021), 32_000);
        assert_eq!(wake.metric(1022), 1000);
        assert_eq!(wake.metric(1023), 0);
        assert!(!wake.ensure(|| false));
        assert!(!wake.consume());
        assert_eq!(wake.metric(1023), 1);
        assert!(wake.ensure(|| true));
        assert!(wake.consume());
        assert_eq!(wake.metric(1020), wake.metric(1022));
    }
}
