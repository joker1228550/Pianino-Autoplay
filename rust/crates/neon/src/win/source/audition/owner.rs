//! One preparation and one retained private output owner. UI cancellation
//! revokes publication immediately; only a completed handle is joined there.
use super::Prepared;
use crate::runtime::{Player, ShutdownError};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

pub(crate) type Task = Box<dyn FnOnce() -> Result<Prepared, String> + Send>;

pub(crate) enum FailureKind {
    Preparation,
    PreparationPanic,
    Output,
    OutputPanic,
}
pub(crate) struct Failure {
    pub generation: u64,
    pub kind: FailureKind,
    pub message: String,
}
enum Outcome {
    Cancelled,
    Prepared(Prepared),
    Failed(String),
}
struct Request {
    generation: u64,
    which: u8,
    task: Task,
}
struct Work {
    generation: u64,
    which: u8,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<Outcome>,
}

#[derive(Default)]
pub(crate) struct Owner {
    generation: u64,
    pending: Option<Request>,
    work: Option<Work>,
    ready: Option<(u64, u8, Prepared)>,
    retired: Option<(u64, Player)>,
    pub failures: Vec<Failure>,
}

impl Owner {
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
            || self.work.is_some()
            || self.ready.is_some()
            || self.retired.is_some()
    }
    pub fn which(&self) -> Option<u8> {
        self.pending
            .as_ref()
            .map(|r| r.which)
            .or_else(|| self.ready.as_ref().map(|(_, which, _)| *which))
            .or_else(|| {
                self.work
                    .as_ref()
                    .filter(|w| {
                        w.generation == self.generation && !w.cancel.load(Ordering::Acquire)
                    })
                    .map(|w| w.which)
            })
    }
    #[cfg(all(test, windows))]
    pub fn ready_for_test(&self) -> bool {
        self.ready.is_some()
    }
    pub fn cancel(&mut self) {
        if let Some(work) = &self.work {
            work.cancel.store(true, Ordering::Release);
        }
        self.pending = None;
        self.ready = None;
    }
    pub fn request(&mut self, which: u8, task: Task) -> Result<u64, &'static str> {
        self.cancel();
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("Повторно откройте студию для прослушивания.")?;
        self.pending = Some(Request {
            generation: self.generation,
            which,
            task,
        });
        Ok(self.generation)
    }
    pub fn retire(&mut self, generation: u64, mut player: Player) {
        // A successor is published only when take_ready confirms no retired
        // owner. Thus there can be at most one private output to retain.
        assert!(self.retired.is_none(), "overlapping source audition owners");
        player.request_shutdown();
        self.retired = Some((generation, player));
    }
    pub fn take_ready(&mut self) -> Option<(u64, u8, Prepared)> {
        if self.retired.is_some() || self.work.is_some() {
            return None;
        }
        self.ready.take()
    }
    pub fn poll(&mut self) {
        self.finish(false);
    }
    pub fn drain(&mut self) {
        self.cancel();
        self.finish(true);
    }
    fn finish(&mut self, blocking: bool) {
        if self
            .retired
            .as_ref()
            .is_some_and(|(_, p)| blocking || !p.shutdown_pending())
        {
            let (generation, mut player) = self.retired.take().unwrap();
            match player.finish_shutdown() {
                Ok(()) => {}
                Err(ShutdownError::Output(message)) => self.failures.push(Failure {
                    generation,
                    kind: FailureKind::Output,
                    message,
                }),
                Err(ShutdownError::WorkerPanic) => self.failures.push(Failure {
                    generation,
                    kind: FailureKind::OutputPanic,
                    message: "Прослушивание источника аварийно завершилось.".into(),
                }),
            }
        }
        if self
            .work
            .as_ref()
            .is_some_and(|w| blocking || w.handle.is_finished())
        {
            let work = self.work.take().unwrap();
            match work.handle.join() {
                Ok(Outcome::Prepared(prepared))
                    if work.generation == self.generation
                        && !work.cancel.load(Ordering::Acquire) =>
                {
                    self.ready = Some((work.generation, work.which, prepared))
                }
                Ok(Outcome::Failed(message)) => self.failures.push(Failure {
                    generation: work.generation,
                    kind: FailureKind::Preparation,
                    message,
                }),
                Err(_) => self.failures.push(Failure {
                    generation: work.generation,
                    kind: FailureKind::PreparationPanic,
                    message: "Подготовка прослушивания прервалась.".into(),
                }),
                _ => {}
            }
        }
        if !blocking
            && self.work.is_none()
            && self.retired.is_none()
            && let Some(request) = self.pending.take()
        {
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            match thread::Builder::new()
                .name("source-audition-prepare".into())
                .spawn(move || {
                    if flag.load(Ordering::Acquire) {
                        return Outcome::Cancelled;
                    }
                    // An observed failure wins over a later cancellation token.
                    match (request.task)() {
                        Err(error) => Outcome::Failed(error),
                        Ok(_) if flag.load(Ordering::Acquire) => Outcome::Cancelled,
                        Ok(prepared) => Outcome::Prepared(prepared),
                    }
                }) {
                Ok(handle) => {
                    self.work = Some(Work {
                        generation: request.generation,
                        which: request.which,
                        cancel,
                        handle,
                    })
                }
                Err(_) => self.failures.push(Failure {
                    generation: request.generation,
                    kind: FailureKind::Preparation,
                    message: "Не удалось начать подготовку прослушивания.".into(),
                }),
            }
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.drain();
    }
}

#[cfg(test)]
#[path = "owner_tests.rs"]
mod tests;
