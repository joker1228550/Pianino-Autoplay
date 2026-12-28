//! Fixed-size timing observations. No recording or formatting occurs in a
//! scheduler callback; one diagnostic line is written after terminal cleanup.
use super::super::protocol::Cause;
use crate::acapella::game_performance::ClockObservation;
use std::{io::Write, time::Instant};

pub(super) struct Timing {
    wait_mode: &'static str,
    started: Instant,
    previous_end: Option<Instant>,
    last: Option<ClockObservation>,
    polls: u64,
    max_gap_ns: u64,
    max_call_ns: u64,
    max_poll_work_ns: u64,
    max_frontier_step_ns: u64,
    max_capture_age_ns: u64,
    waits: u64,
    poll_wakes: u64,
    max_wait_ns: u64,
    wait_failed: bool,
    progress: u64,
    max_progress_ns: u64,
}

fn nanos(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

impl Timing {
    pub(super) fn new(wait_mode: &'static str) -> Self {
        Self {
            wait_mode,
            started: Instant::now(),
            previous_end: None,
            last: None,
            polls: 0,
            max_gap_ns: 0,
            max_call_ns: 0,
            max_poll_work_ns: 0,
            max_frontier_step_ns: 0,
            max_capture_age_ns: 0,
            waits: 0,
            poll_wakes: 0,
            max_wait_ns: 0,
            wait_failed: false,
            progress: 0,
            max_progress_ns: 0,
        }
    }

    pub(super) fn begin_poll(&mut self) -> Instant {
        let now = Instant::now();
        if let Some(previous) = self.previous_end {
            let gap = u64::try_from(now.duration_since(previous).as_nanos()).unwrap_or(u64::MAX);
            self.max_gap_ns = self.max_gap_ns.max(gap);
        }
        self.polls = self.polls.saturating_add(1);
        now
    }

    pub(super) fn end_poll(&mut self, started: Instant, clock: Option<ClockObservation>) {
        self.max_call_ns = self.max_call_ns.max(nanos(started));
        self.previous_end = Some(Instant::now());
        if let Some(clock) = clock {
            self.max_poll_work_ns = self.max_poll_work_ns.max(clock.poll_work_ns);
            if let Some(previous) = self.last {
                self.max_frontier_step_ns = self
                    .max_frontier_step_ns
                    .max(clock.watermark_ns.saturating_sub(previous.watermark_ns));
            }
            self.max_capture_age_ns = self
                .max_capture_age_ns
                .max(clock.last_clock_ns.saturating_sub(clock.watermark_ns));
            self.last = Some(clock);
        }
    }

    pub(super) fn progressed(&mut self, started: Instant) {
        self.progress = self.progress.saturating_add(1);
        self.max_progress_ns = self.max_progress_ns.max(nanos(started));
    }

    pub(super) fn waited(&mut self, started: Instant, result: &Result<u32, ()>) {
        self.waits = self.waits.saturating_add(1);
        self.max_wait_ns = self.max_wait_ns.max(nanos(started));
        self.poll_wakes = self.poll_wakes.saturating_add(u64::from(*result == Ok(4)));
        self.wait_failed |= result.is_err();
    }

    /// Called only after `finish` has released output and attempted terminal
    /// publication. An unavailable diagnostic sink never changes the result.
    pub(super) fn report(&self, cause: Cause) {
        let clock = self.last.unwrap_or_default();
        let _ = writeln!(
            std::io::stderr().lock(),
            concat!(
                "GAME_ASSIST_CHILD_TIMING version=1 wait_mode={} cause={:?} observed={} ",
                "elapsed_ns={} polls={} max_poll_gap_ns={} max_poll_call_ns={} ",
                "max_poll_work_ns={} waits={} poll_wakes={} max_wait_ns={} wait_failed={} ",
                "progress={} max_progress_ns={} start_at_ns={} last_watermark_ns={} ",
                "last_clock_ns={} next_event_frame={:?} max_due_lag_frames={} ",
                "max_frontier_step_ns={} max_capture_age_ns={} observations={} ",
                "max_observe_ns={} max_capture_drain_ns={} max_score_ns={} max_emit_ns={} ",
                "max_plan_work_ns={} last_plan_work_ns={} replacements={}"
            ),
            self.wait_mode,
            cause,
            self.last.is_some(),
            nanos(self.started),
            self.polls,
            self.max_gap_ns,
            self.max_call_ns,
            self.max_poll_work_ns,
            self.waits,
            self.poll_wakes,
            self.max_wait_ns,
            self.wait_failed,
            self.progress,
            self.max_progress_ns,
            clock.start_at_ns,
            clock.watermark_ns,
            clock.last_clock_ns,
            clock.next_event_frame,
            clock.max_due_lag_frames,
            self.max_frontier_step_ns,
            self.max_capture_age_ns,
            clock.work.observations,
            clock.work.max_observe_ns,
            clock.work.max_capture_drain_ns,
            clock.work.max_score_ns,
            clock.work.max_emit_ns,
            clock.work.max_plan_work_ns,
            clock.work.last_plan_work_ns,
            clock.work.replacements,
        );
    }
}
