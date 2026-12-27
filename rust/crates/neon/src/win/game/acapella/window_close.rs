//! Ordinary exit intent belongs to the user who requested it. A refused
//! updater request cannot create or replace that independent intent.

#[derive(Default)]
pub(super) struct WindowClose {
    pub(super) waiting: bool,
}

impl WindowClose {
    pub(super) fn request(&mut self, work: bool, ordinary: bool, uncertain: bool) -> bool {
        if ordinary {
            self.waiting = work;
        }
        work || (!ordinary && uncertain)
    }

    pub(super) fn ready(&mut self, work: bool, uncertain: bool) -> bool {
        if work {
            return false;
        }
        std::mem::take(&mut self.waiting) && !uncertain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_window_close_waits_for_join_and_continues_exactly_once() {
        let mut close = WindowClose::default();
        assert!(!close.ready(false, false));
        assert!(!close.request(false, true, false));
        assert!(close.request(true, true, false));
        assert!(close.waiting);
        for _ in 0..3 {
            assert!(!close.ready(true, false));
            assert!(close.request(true, true, false));
        }
        assert!(!close.ready(true, true));
        assert!(close.ready(false, false));
        assert!(!close.ready(false, false));
        assert!(!close.waiting);
    }

    #[test]
    fn ordinary_request_survives_updater_refusal_until_join() {
        let mut close = WindowClose::default();
        assert!(close.request(true, true, false));
        for _ in 0..3 {
            assert!(close.request(true, false, false));
            assert!(close.waiting);
            assert!(!close.ready(true, false));
        }
        // An updater request after work finishes still cannot consume the
        // earlier user's request. The caller separately waits for the active
        // update route to finish before invoking ready.
        assert!(!close.request(false, false, false));
        assert!(close.waiting);
        assert!(close.ready(false, false));
        assert!(!close.ready(false, false));
    }

    #[test]
    fn updater_close_never_becomes_ordinary_exit() {
        let mut close = WindowClose::default();
        assert!(close.request(true, false, false));
        assert!(!close.waiting);
        assert!(!close.ready(false, false));
        assert!(!close.request(false, false, false));
        assert!(!close.ready(false, false));
    }

    #[test]
    fn uncertain_cleanup_requires_a_new_explicit_ordinary_close() {
        let mut close = WindowClose::default();
        assert!(close.request(true, true, false));
        assert!(close.request(true, false, false));
        assert!(!close.ready(false, true));
        assert!(!close.waiting);
        assert!(close.request(false, false, true));
        assert!(!close.ready(false, true));
        // The user may explicitly exit after seeing the terminal failure.
        // The deferred request itself must not hide uncertain key/audio cleanup.
        assert!(!close.request(false, true, true));
        assert!(!close.ready(false, false));
    }
}
