//! One outstanding notification for the STA's already authorized commands.
//! The generation token carries no command or element authority.
#[derive(Default)]
pub(super) struct Wake {
    outstanding: Option<usize>,
    generation: usize,
    posted: usize,
    coalesced: usize,
    consumed: usize,
    failed: usize,
}

impl Wake {
    pub(super) fn ensure(&mut self, post: impl FnOnce(usize) -> bool) -> bool {
        if self.outstanding.is_some() {
            self.coalesced = self.coalesced.saturating_add(1);
            return true;
        }
        let Some(token) = self.generation.checked_add(1) else {
            self.failed = self.failed.saturating_add(1);
            return false;
        };
        self.generation = token;
        if !post(token) {
            self.failed = self.failed.saturating_add(1);
            return false;
        }
        self.outstanding = Some(token);
        self.posted = self.posted.saturating_add(1);
        true
    }

    pub(super) fn consume(&mut self, token: usize) -> bool {
        if self.outstanding != Some(token) {
            return false;
        }
        self.outstanding = None;
        self.consumed = self.consumed.saturating_add(1);
        true
    }

    pub(super) fn metric(&self, key: usize) -> isize {
        match key {
            1020 => self.posted as isize,
            1021 => self.coalesced as isize,
            1022 => self.consumed as isize,
            1023 => self.failed as isize,
            1024 => isize::from(self.outstanding.is_some()),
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
        for generation in 1..=1000 {
            assert!(wake.ensure(|token| token == generation));
            for _ in 0..32 {
                assert!(wake.ensure(|_| panic!("duplicate native post")));
            }
            assert_eq!(wake.metric(1024), 1);
            assert!(!wake.consume(generation - 1));
            assert!(!wake.consume(generation + 1));
            // Even a nested dispatch that cannot borrow App consumes the
            // matching token. The outer owner can post a new generation.
            assert!(wake.consume(generation));
            assert!(!wake.consume(generation));
            assert_eq!(wake.metric(1024), 0);
        }
        assert_eq!(wake.metric(1020), 1000);
        assert_eq!(wake.metric(1021), 32_000);
        assert_eq!(wake.metric(1022), 1000);
        assert_eq!(wake.metric(1023), 0);
        assert!(!wake.ensure(|token| token != 1001));
        assert!(!wake.consume(1001));
        assert_eq!(wake.metric(1023), 1);
        assert!(wake.ensure(|token| token == 1002));
        assert!(!wake.consume(1001));
        assert!(wake.consume(1002));
        assert_eq!(wake.metric(1020), wake.metric(1022));
    }
}
