//! A bounded model-work watchdog. Audio length is independently limited
//! to 1800 seconds. Basic Pitch keeps its original fixed wall limit.
//! Dettato may take much longer on a slow CPU: only a newly completed
//! context, never a restored block or a textual stage, renews the idle
//! budget. An absolute limit still bounds each explicitly started attempt.
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_secs(1800);
const HARD: Duration = Duration::from_secs(6 * 3600);
const MAX_SEGMENTS: usize = pianino_recognition::dettato::checkpoint::MAX_SEGMENTS;

struct Budget {
    extended: bool,
    start: Option<Instant>,
    last: Option<Instant>,
    completed: usize,
    total: Option<usize>,
    timed_out: bool,
    finished: bool,
}

impl Budget {
    fn new(extended: bool) -> Self {
        Self {
            extended,
            start: None,
            last: None,
            completed: 0,
            total: None,
            timed_out: false,
            finished: false,
        }
    }

    fn start(&mut self, now: Instant) {
        // The attempt owns exactly one started transition.
        if self.start.is_none() && !self.finished {
            self.start = Some(now);
            self.last = Some(now);
        }
    }

    fn expired(&mut self, now: Instant) -> bool {
        if self.finished || self.timed_out {
            return self.timed_out;
        }
        if let Some(start) = self.start {
            let limit = if self.extended { HARD } else { IDLE };
            self.timed_out = now.saturating_duration_since(start) >= limit
                || self
                    .last
                    .is_some_and(|last| now.saturating_duration_since(last) >= IDLE);
        }
        self.timed_out
    }

    fn segment(&mut self, now: Instant, done: usize, total: usize, restored: bool) {
        // Never revive an expired clock. No progress before startup,
        // after finish, across an unexpected segment gap, or with a
        // changed total. Basic Pitch never enters this extension path.
        if !self.extended
            || self.start.is_none()
            || self.finished
            || self.expired(now)
            || total == 0
            || total > MAX_SEGMENTS
            || done > total
            || done != self.completed + 1
            || self.total.is_some_and(|previous| previous != total)
        {
            return;
        }
        self.total = Some(total);
        self.completed = done;
        // The final context and one-context runs retain their original
        // bounded completion window; only genuine newly computed progress
        // in a multi-context task permits more time for the next work.
        if !restored && done < total {
            self.last = Some(now);
        }
    }

    fn finish(&mut self, now: Instant) -> bool {
        let result = self.expired(now);
        self.finished = true;
        result
    }
}

/// Owned by one CLI attempt. The watcher and the trusted graph callback
/// share this tiny clock, not a channel or an external timestamp. No
/// user or environment value can extend the fixed bounds.
pub(super) struct Runtime(Mutex<Budget>);

impl Runtime {
    pub(super) fn new(extended: bool) -> Self {
        Self(Mutex::new(Budget::new(extended)))
    }

    pub(super) fn start(&self) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .start(Instant::now());
    }

    pub(super) fn expired(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .expired(Instant::now())
    }

    pub(super) fn segment(&self, done: usize, total: usize, restored: bool) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).segment(
            Instant::now(),
            done,
            total,
            restored,
        );
    }

    pub(super) fn finish(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .finish(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_pitch_and_single_context_keep_fixed_limit() {
        let t = Instant::now();
        for extended in [false, true] {
            let mut b = Budget::new(extended);
            assert!(!b.expired(t + HARD));
            b.segment(t, 1, 2, false);
            assert_eq!(b.completed, 0);
            b.start(t);
            b.segment(t + IDLE / 2, 1, 1, false);
            assert!(!b.expired(t + IDLE - Duration::from_millis(1)));
            assert!(b.expired(t + IDLE));
        }
    }

    #[test]
    fn actual_new_contexts_extend_idle_but_not_absolute_bound() {
        let t = Instant::now();
        let mut b = Budget::new(true);
        b.start(t);
        for i in 1..=14 {
            let now = t + Duration::from_secs(i as u64 * 1500);
            assert!(!b.expired(now));
            b.segment(now, i, MAX_SEGMENTS, false);
            assert_eq!(b.completed, i);
        }
        assert!(!b.expired(t + HARD - Duration::from_millis(1)));
        assert!(b.expired(t + HARD));
        b.segment(t + HARD, 15, MAX_SEGMENTS, false);
        assert_eq!(b.completed, 14);
        assert!(b.finish(t + HARD));
    }

    #[test]
    fn restored_duplicate_skipped_and_changed_total_cannot_extend_deadline() {
        let t = Instant::now();
        let mut b = Budget::new(true);
        b.start(t);
        b.segment(t + Duration::from_secs(1600), 1, 4, true);
        assert_eq!(b.completed, 1);
        assert_eq!(b.last, Some(t));
        b.segment(t + Duration::from_secs(1700), 1, 4, false);
        b.segment(t + Duration::from_secs(1700), 3, 4, false);
        b.segment(t + Duration::from_secs(1700), 2, 5, false);
        b.segment(t + Duration::from_secs(1700), 2, MAX_SEGMENTS + 1, false);
        assert_eq!(b.completed, 1);
        assert!(b.expired(t + IDLE));
        b.segment(t + IDLE, 2, 4, false);
        assert_eq!(b.completed, 1);
    }

    #[test]
    fn final_stitch_and_late_timer_are_bounded() {
        let t = Instant::now();
        let mut b = Budget::new(true);
        b.start(t);
        b.segment(t + Duration::from_secs(1000), 1, 2, false);
        b.segment(t + Duration::from_secs(2000), 2, 2, false);
        assert_eq!(b.completed, 2);
        assert_eq!(b.last, Some(t + Duration::from_secs(1000)));
        assert!(!b.finish(t + Duration::from_secs(2700)));
        assert!(!b.expired(t + HARD * 2));
        b.segment(t + HARD * 2, 3, 3, false);
        assert_eq!(b.completed, 2);

        let mut late = Budget::new(true);
        late.start(t);
        assert!(late.finish(t + IDLE));
        assert!(late.expired(t + IDLE));
    }

    #[test]
    fn new_computation_after_verified_prefix_renews_idle() {
        let t = Instant::now();
        let mut b = Budget::new(true);
        b.start(t);
        b.segment(t + Duration::from_secs(10), 1, 3, true);
        b.segment(t + Duration::from_secs(1700), 2, 3, false);
        assert!(!b.expired(t + IDLE));
        b.segment(t + Duration::from_secs(2000), 3, 3, false);
        assert!(!b.finish(t + Duration::from_secs(2100)));
    }
}
