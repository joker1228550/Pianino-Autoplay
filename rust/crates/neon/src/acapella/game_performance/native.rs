use super::*;
use crate::acapella::input::{
    game_supervisor::{LaunchGeneration, owner::Owner},
    windows::WindowInput,
};
use std::path::Path;

impl Boundary for Owner {
    fn ready(&self) -> Watermark {
        Owner::ready(self).watermark()
    }
    fn elapsed_ns(&self) -> Result<u64, String> {
        Owner::elapsed_ns(self).map_err(|error| error.to_string())
    }
    fn drain(&mut self, edges: &mut Vec<CapturedEdge>) -> Result<Watermark, String> {
        self.drain_capture(edges).map_err(|error| error.to_string())
    }
    fn apply(&mut self, request: Request) -> Result<Reply, String> {
        Owner::apply(self, request).map_err(|error| error.to_string())
    }
    fn terminal(&mut self, reason: EndReason, deadline_ns: u64) -> FinalReceipt {
        Owner::terminal(self, reason, deadline_ns).receipt()
    }
}

/// Runs on the independent helper's owner thread. The exact retained target
/// and launch generation come from its validated preparation/ARM message.
/// This is not a second parent-side InputBackend or a legacy P09 adapter.
pub struct Native {
    inner: Option<Running<Owner>>,
    closed: Option<Closed>,
    clock_observation: Option<ClockObservation>,
}

/// Actual coordinator clocks retained before terminal cleanup can consume
/// additional time. Native diagnostics never substitute them for a fence.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ClockObservation {
    pub start_at_ns: u64,
    pub watermark_ns: u64,
    pub last_clock_ns: u64,
    pub next_event_frame: Option<u64>,
    pub max_due_lag_frames: u64,
    pub poll_work_ns: u64,
    pub work: WorkObservation,
}

impl Native {
    pub fn arm(
        prepared: Prepared,
        root: &Path,
        target: WindowInput,
        generation: LaunchGeneration,
        authorized: bool,
    ) -> Result<Self, Box<Rejected>> {
        if !authorized || !root.is_absolute() {
            return Err(Box::new(Rejected {
                error: "Явный старт игрового Assist не подтверждён.".into(),
                session: prepared.session,
                song: prepared.song,
                cleanup: None,
            }));
        }
        let owner = match Owner::arm(root, target, &prepared.layout, generation) {
            Ok(owner) => owner,
            Err(error) => {
                return Err(Box::new(Rejected {
                    error: error.to_string(),
                    session: prepared.session,
                    song: prepared.song,
                    cleanup: None,
                }));
            }
        };
        Ok(Self {
            inner: Some(Running::arm(prepared, owner)?),
            closed: None,
            clock_observation: None,
        })
    }

    pub fn context(&self) -> Context {
        self.inner.as_ref().map_or_else(
            || {
                self.closed
                    .as_ref()
                    .expect("retained terminal run")
                    .take
                    .context
            },
            Running::context,
        )
    }
    pub fn session(&self) -> &Session {
        self.inner.as_ref().map_or_else(
            || {
                &self
                    .closed
                    .as_ref()
                    .expect("retained terminal run")
                    .take
                    .session
            },
            |run| run.score.session(),
        )
    }
    pub fn poll(&mut self, current: Context) -> Result<bool, String> {
        if let Some(closed) = &self.closed {
            return if closed.take.outcome == pianino_preview::practice::ReviewOutcome::Completed {
                Ok(true)
            } else {
                Err(closed
                    .failure
                    .clone()
                    .unwrap_or_else(|| "Игровой Assist уже остановлен.".into()))
            };
        }
        let started = Instant::now();
        let result = self.inner.as_mut().expect("live native run").poll(current);
        let poll_work_ns = work_ns(started);
        {
            let run = self.inner.as_ref().expect("observed native run");
            let stats = run.driver.stats();
            self.clock_observation = Some(ClockObservation {
                start_at_ns: run.start_at_ns,
                watermark_ns: run.watermark_ns,
                last_clock_ns: run.last_clock_ns,
                next_event_frame: run.events.get(stats.processed).map(|event| event.frame),
                max_due_lag_frames: stats.max_due_lag_frames,
                poll_work_ns,
                work: run.work,
            });
        }
        if result.as_ref().is_ok_and(|&done| done) || result.is_err() {
            let reason = if result.is_ok() {
                EndReason::Normal
            } else {
                EndReason::Fault
            };
            let closed = self
                .inner
                .take()
                .expect("live native run")
                .close(current, reason);
            let accepted =
                closed.take.outcome == pianino_preview::practice::ReviewOutcome::Completed;
            let error = closed
                .failure
                .clone()
                .or_else(|| closed.take.error.as_ref().map(ToString::to_string));
            self.closed = Some(closed);
            return if accepted {
                Ok(true)
            } else {
                Err(error.unwrap_or_else(|| "Завершение игрового Assist не подтверждено.".into()))
            };
        }
        result
    }

    pub(crate) fn clock_observation(&self) -> Option<ClockObservation> {
        self.clock_observation
    }
    pub fn close(mut self, current: Context, reason: EndReason) -> Closed {
        self.closed.take().unwrap_or_else(|| {
            self.inner
                .take()
                .expect("live native run")
                .close(current, reason)
        })
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        if let Some(mut run) = self.inner.take() {
            // The same native Owner also has Drop cleanup. Close explicitly
            // while the scoring take and its optional review remain retained.
            run.score.interrupt(game_session::Error::InputUnavailable);
            let current = run.context();
            let _ = run.close(current, EndReason::Fault);
        }
    }
}
