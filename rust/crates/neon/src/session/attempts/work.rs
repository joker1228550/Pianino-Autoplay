//! Accepted history operations belong to one bounded publisher, independent
//! of the current document and its reply receiver. A replaced Journal only
//! retires its UI; the original profile, operation and ordering stay owned.
use super::{BUSY, Completion, IO, Job, Update, perform};
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Sender, SyncSender},
    },
    thread::{self, JoinHandle},
};

const CLOSING: &str = "Дождитесь завершения сохранения истории перед закрытием приложения";
// Preserve the existing admission bound: eight queued operations and one
// executing operation, now shared by every replacement on this UI thread.
const QUEUED: usize = 8;

pub(super) type Wake = Arc<Mutex<Box<dyn Fn() + Send + 'static>>>;

pub(super) struct Request {
    pub dir: PathBuf,
    pub job: Job,
    pub reply: Sender<Completion>,
    pub wake: Wake,
}

struct Failure {
    first: &'static str,
    count: u32,
}

#[derive(Default)]
struct Shared {
    pending: AtomicUsize,
    // Retain one bounded report even when the originating Journal is gone.
    failure: Mutex<Option<Failure>>,
}

struct Writer {
    tx: SyncSender<Request>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct Writes {
    writer: Option<Writer>,
    shared: Arc<Shared>,
    close_requested: bool,
}

impl Writes {
    fn open(&mut self) -> Result<(), &'static str> {
        if self.close_requested {
            return Err(CLOSING);
        }
        if self.writer.is_none() {
            let (tx, jobs) = mpsc::sync_channel(QUEUED);
            let shared = Arc::clone(&self.shared);
            let thread = thread::Builder::new()
                .name("practice-history".into())
                .spawn(move || {
                    for request in jobs {
                        complete(&shared, request);
                    }
                })
                .map_err(|_| IO)?;
            self.writer = Some(Writer { tx, thread });
        }
        if self.writer.as_ref().is_some_and(|w| w.thread.is_finished()) {
            Err(IO)
        } else {
            Ok(())
        }
    }

    fn submit(&mut self, request: Request) -> Result<(), &'static str> {
        self.open()?;
        let writer = self.writer.as_ref().ok_or(IO)?;
        self.shared.pending.fetch_add(1, Ordering::AcqRel);
        if writer.tx.try_send(request).is_err() {
            self.shared.pending.fetch_sub(1, Ordering::AcqRel);
            return Err(BUSY);
        }
        Ok(())
    }

    fn busy(&self) -> bool {
        self.shared.pending.load(Ordering::Acquire) != 0
    }

    fn failure_pending(&self) -> bool {
        self.shared
            .failure
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
    }

    fn take_failure(&mut self) -> Option<String> {
        let failure = self
            .shared
            .failure
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()?;
        self.close_requested = false;
        Some(if failure.count == 1 {
            format!("Операция с историей не завершена: {}", failure.first)
        } else {
            format!(
                "Не завершены операции с историей: {}. Первая ошибка: {}",
                failure.count, failure.first
            )
        })
    }

    fn close_guard(&mut self) -> bool {
        // Completion publishes failures before decreasing pending. Acquire
        // that count first so a finished failed write cannot appear idle.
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
        self.close_requested = false;
        !self.failure_pending()
    }

    fn close_writer(&mut self) -> Option<JoinHandle<()>> {
        self.close_requested = false;
        let Writer { tx, thread } = self.writer.take()?;
        // Journal clients never own this sender. Closing it lets the worker
        // drain every accepted request, including abandoned UI receivers.
        drop(tx);
        Some(thread)
    }

    fn drain(&mut self) {
        if let Some(thread) = self.close_writer() {
            let _ = thread.join();
        }
    }
}

impl Drop for Writes {
    fn drop(&mut self) {
        // Windows TLS teardown runs under the loader lock: never join here.
        // The worker owns its shared state and drains after graceful closure.
        // AppOwner explicitly joins after the native message pump unwinds.
        drop(self.close_writer());
    }
}

fn complete(shared: &Shared, request: Request) {
    let result =
        catch_unwind(AssertUnwindSafe(|| perform(&request.dir, request.job))).unwrap_or(Err(IO));
    if let Err(error) = &result {
        let mut failure = shared.failure.lock().unwrap_or_else(|p| p.into_inner());
        match &mut *failure {
            Some(failure) => failure.count = failure.count.saturating_add(1),
            None => {
                *failure = Some(Failure {
                    first: error,
                    count: 1,
                });
            }
        }
    }
    // The wake is only a hint. Publish a Preview, including validation
    // errors, before notifying; the current owner still checks its ID.
    let preview_ready = matches!(result, Ok(Update::Confirm(..)));
    // Unbounded per-owner replies never block publication. Losing the UI
    // receiver has no authority to cancel this or the next accepted job.
    let _ = request.reply.send(result);
    shared.pending.fetch_sub(1, Ordering::AcqRel);
    if preview_ready {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            (request.wake.lock().unwrap_or_else(|p| p.into_inner()))();
        }));
    }
}

thread_local! {
    static WRITES: RefCell<Writes> = RefCell::new(Writes::default());
}

pub(super) fn open() -> Result<(), &'static str> {
    WRITES.with(|owner| owner.try_borrow_mut().map_err(|_| BUSY)?.open())
}

pub(super) fn submit(request: Request) -> Result<(), &'static str> {
    WRITES.with(|owner| owner.try_borrow_mut().map_err(|_| BUSY)?.submit(request))
}

pub(crate) fn writes_busy() -> bool {
    WRITES.with(|owner| owner.borrow().busy())
}

pub(crate) fn write_failure_pending() -> bool {
    WRITES.with(|owner| owner.borrow().failure_pending())
}

pub(crate) fn take_write_failure() -> Option<String> {
    WRITES.with(|owner| owner.borrow_mut().take_failure())
}

pub(crate) fn close_pending() -> bool {
    WRITES.with(|owner| owner.borrow().close_requested)
}

pub(crate) fn close_guard() -> bool {
    WRITES.with(|owner| owner.borrow_mut().close_guard())
}

pub(crate) fn cancel_close_request() {
    WRITES.with(|owner| owner.borrow_mut().close_requested = false);
}

pub(crate) fn take_close_ready() -> bool {
    WRITES.with(|owner| owner.borrow_mut().take_close_ready())
}

pub(crate) fn drain_writes_on_shutdown() {
    WRITES.with(|owner| owner.borrow_mut().drain());
}

#[cfg(test)]
#[path = "work/tests.rs"]
mod tests;
