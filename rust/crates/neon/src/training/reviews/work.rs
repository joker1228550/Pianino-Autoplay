//! Read cancellation and durable writes have different owners. A discarded
//! panel cancels only its read. Accepted writes retain their original action
//! and reply until completion, including after a profile or panel is replaced.
use super::Completion;
use pianino_neon::queue_work::{Lane, Task};
use std::{
    cell::RefCell,
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread::{self, JoinHandle},
};

const FAILED: &str = "Работа с разбором прервана";
const FULL: &str = "Дождитесь завершения сохранения или удаления предыдущего разбора";
const CLOSING: &str = "Дождитесь завершения сохранения перед закрытием приложения";
// One executing write and at most one queued write. Repeatedly replacing
// a training panel cannot create unbounded workers or retained snapshots.
const MAX_WRITES: usize = 2;

type Action = Box<dyn FnOnce() -> Completion + Send + 'static>;
type Wake = Box<dyn FnOnce() + Send + 'static>;

struct WriteRequest {
    action: Action,
    reply: SyncSender<Completion>,
    wake: Wake,
}

struct WriteFailure {
    first: &'static str,
    count: u32,
}

#[derive(Default)]
struct State {
    closing: bool,
    queue: VecDeque<WriteRequest>,
    // One bounded report survives the original panel/receiver. The first
    // error is retained until the owner visibly reports it; later failures
    // increase only a saturating scalar, never an unbounded error list.
    failure: Option<WriteFailure>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    pending: AtomicUsize,
}

struct Writer {
    shared: Arc<Shared>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct Writes {
    writer: Option<Writer>,
    close_requested: bool,
}

impl Writes {
    fn busy(&self) -> bool {
        self.writer
            .as_ref()
            .is_some_and(|w| w.shared.pending.load(Ordering::Acquire) != 0)
    }

    fn submit(
        &mut self,
        action: impl FnOnce() -> Completion + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> Result<Receiver<Completion>, &'static str> {
        if self.close_requested {
            return Err(CLOSING);
        }
        if self.writer.is_none() {
            let shared = Arc::new(Shared {
                state: Mutex::new(State::default()),
                changed: Condvar::new(),
                pending: AtomicUsize::new(0),
            });
            let owned = Arc::clone(&shared);
            let thread = thread::Builder::new()
                .name("Neon review publisher".into())
                .spawn(move || write_loop(&owned))
                .map_err(|_| "Не удалось начать сохранение разбора")?;
            self.writer = Some(Writer { shared, thread });
        }
        let writer = self.writer.as_ref().ok_or(FAILED)?;
        if writer.thread.is_finished() {
            return Err(FAILED);
        }
        let (reply, result) = mpsc::sync_channel(1);
        {
            let mut state = writer
                .shared
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if state.closing {
                return Err(CLOSING);
            }
            if writer.shared.pending.load(Ordering::Acquire) >= MAX_WRITES {
                return Err(FULL);
            }
            writer.shared.pending.fetch_add(1, Ordering::AcqRel);
            state.queue.push_back(WriteRequest {
                action: Box::new(action),
                reply,
                wake: Box::new(wake),
            });
        }
        writer.shared.changed.notify_one();
        Ok(result)
    }

    fn failure_pending(&self) -> bool {
        self.writer.as_ref().is_some_and(|writer| {
            writer
                .shared
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .failure
                .is_some()
        })
    }

    fn take_failure(&mut self) -> Option<String> {
        let writer = self.writer.as_ref()?;
        let failure = writer
            .shared
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .failure
            .take()?;
        // A failed save must not turn its deferred exit into a successful
        // automatic close merely because the UI has consumed this report.
        // After displaying it, a later explicit close is a new decision.
        self.close_requested = false;
        Some(if failure.count == 1 {
            format!(
                "Операция с сохранённым разбором не завершена: {}",
                failure.first
            )
        } else {
            format!(
                "Не завершены операции с сохранёнными разборами: {}. Первая ошибка: {}",
                failure.count, failure.first
            )
        })
    }

    fn close_guard(&mut self) -> bool {
        // Acquire the completion count before looking for its failure.
        // A worker records an error before decrementing that count, so a
        // completed failed write can never be mistaken for successful idle.
        let busy = self.busy();
        if self.failure_pending() {
            self.close_requested = false;
            false
        } else {
            self.close_requested = busy;
            !busy
        }
    }

    fn take_close_ready(&mut self) -> bool {
        if !self.close_requested || self.busy() {
            return false;
        }
        // The count reached zero only after every write published either
        // success or a retained failure. Never hide a failure by exiting.
        self.close_requested = false;
        !self.failure_pending()
    }

    fn close_writer(&mut self) -> Option<Writer> {
        self.close_requested = false;
        let writer = self.writer.take()?;
        {
            let mut state = writer
                .shared
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            state.closing = true;
        }
        writer.shared.changed.notify_one();
        Some(writer)
    }

    fn drain(&mut self) {
        let Some(writer) = self.close_writer() else {
            return;
        };
        // Only explicit final application cleanup calls this, after the
        // window callback/pump has unwound. Accepted writes are not cancelled
        // or removed from the queue. No UI borrow or state lock is held.
        let _ = writer.thread.join();
    }
}

impl Drop for Writes {
    fn drop(&mut self) {
        // WRITES is thread-local. Windows runs TLS destructors under its
        // loader lock, so joining a worker here prevents that worker from
        // exiting. Only signal graceful closure and detach the handle. The
        // worker owns its Arc and drains every already accepted request.
        // Ordinary Studio shutdown explicitly drains before updater Commit,
        // outside callbacks and before this destructor can run.
        // Rust 1.88: library/std/src/thread/local.rs, synchronization caveat.
        drop(self.close_writer());
    }
}

fn write_loop(shared: &Shared) {
    loop {
        let request = {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            while state.queue.is_empty() && !state.closing {
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(|p| p.into_inner());
            }
            // Closing drains every accepted request before the worker exits.
            match state.queue.pop_front() {
                Some(request) => request,
                None => return,
            }
        };
        let result = catch_unwind(AssertUnwindSafe(request.action)).unwrap_or(Err(FAILED));
        if let Err(error) = &result {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            match &mut state.failure {
                Some(failure) => failure.count = failure.count.saturating_add(1),
                None => {
                    state.failure = Some(WriteFailure {
                        first: error,
                        count: 1,
                    });
                }
            }
        }
        // Each request owns a separate one-slot reply. A replaced panel may
        // drop that receiver without blocking or cancelling publication.
        let _ = request.reply.send(result);
        shared.pending.fetch_sub(1, Ordering::AcqRel);
        // Notification has no result/action authority. It must not prevent
        // other accepted writes from running if a callback fails.
        let _ = catch_unwind(AssertUnwindSafe(request.wake));
    }
}

thread_local! {
    static READS: RefCell<Lane<Completion>> = RefCell::new(Lane::new("Neon review reader"));
    static WRITES: RefCell<Writes> = RefCell::new(Writes::default());
}

pub(super) enum Job {
    Read(Option<Task<Completion>>),
    Write(Receiver<Completion>),
}

impl Job {
    pub(super) fn spawn(
        read_only: bool,
        wake: impl FnOnce() + Send + 'static,
        action: impl FnOnce(&AtomicBool) -> Completion + Send + 'static,
    ) -> Result<Self, &'static str> {
        if read_only {
            READS.with(|lane| {
                lane.try_borrow_mut()
                    .map_err(|_| "Чтение разбора уже подготавливается")?
                    .submit_notified(action, wake)
                    .map(|task| Self::Read(Some(task)))
                    .map_err(|_| "Не удалось начать чтение разбора")
            })
        } else {
            WRITES.with(|owner| {
                owner
                    .try_borrow_mut()
                    .map_err(|_| "Сохранение разбора уже подготавливается")?
                    .submit(move || action(&AtomicBool::new(false)), wake)
                    .map(Self::Write)
            })
        }
    }

    pub(super) fn read_only(&self) -> bool {
        matches!(self, Self::Read(_))
    }

    pub(super) fn poll(&mut self) -> Option<Completion> {
        match self {
            Self::Read(task) => Task::take(task).map(|r| r.unwrap_or(Err(FAILED))),
            Self::Write(result) => match result.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(FAILED)),
            },
        }
    }
}

pub(super) fn writes_busy() -> bool {
    WRITES.with(|owner| owner.borrow().busy())
}

pub(super) fn write_failure_pending() -> bool {
    WRITES.with(|owner| owner.borrow().failure_pending())
}

pub(super) fn take_write_failure() -> Option<String> {
    WRITES.with(|owner| owner.borrow_mut().take_failure())
}

pub(super) fn close_pending() -> bool {
    WRITES.with(|owner| owner.borrow().close_requested)
}

pub(super) fn close_guard() -> bool {
    WRITES.with(|owner| owner.borrow_mut().close_guard())
}

pub(super) fn cancel_close_request() {
    WRITES.with(|owner| owner.borrow_mut().close_requested = false);
}

pub(super) fn take_close_ready() -> bool {
    WRITES.with(|owner| owner.borrow_mut().take_close_ready())
}

pub(super) fn drain_writes_on_shutdown() {
    WRITES.with(|owner| owner.borrow_mut().drain());
}

#[cfg(test)]
mod tests;
