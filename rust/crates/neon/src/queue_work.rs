//! Bounded latest-request worker for read-only playback queue preparation.
//! One executing request and one replaceable pending request per lane.
//! The owner never waits for filesystem/preview work on its UI thread.
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread::{Builder, JoinHandle},
};

const FAILED: &str = "Чтение очереди прервано.";
const CANCELLED: &str = "Чтение очереди отменено.";

type Work<T> = Box<dyn FnOnce(&AtomicBool) -> T + Send + 'static>;
type Reply<T> = Result<T, String>;

struct Request<T> {
    id: u64,
    work: Work<T>,
    cancel: Arc<AtomicBool>,
    reply: SyncSender<Reply<T>>,
}

struct State<T> {
    closed: bool,
    active: Option<Arc<AtomicBool>>,
    pending: Option<Request<T>>,
}

impl<T> Default for State<T> {
    fn default() -> Self {
        Self {
            closed: false,
            active: None,
            pending: None,
        }
    }
}

impl<T> State<T> {
    fn cancel(&mut self) -> Option<Request<T>> {
        if let Some(flag) = &self.active {
            flag.store(true, Ordering::Release);
        }
        let retired = self.pending.take();
        if let Some(request) = &retired {
            request.cancel.store(true, Ordering::Release);
        }
        // A boxed task may own file handles, buffers or a destructor
        // that calls back into its owner. Do not destroy it under state.
        retired
    }
}

struct Shared<T> {
    state: Mutex<State<T>>,
    wake: Condvar,
    failures: Mutex<Vec<Failure>>,
}

/// A worker failure remains owned even when its obsolete receiver has gone.
/// User cancellation is intentionally absent from this list.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub request: u64,
    pub message: String,
}

struct Owner<T> {
    shared: Arc<Shared<T>>,
    worker: JoinHandle<()>,
}

/// A lane persists across opening/closing the queue within one Deck. It
/// starts lazily, sleeps on a condition variable, and has no access to
/// writable UI state. Separate lanes keep Play independent of duration scan.
pub struct Lane<T> {
    name: &'static str,
    owner: Option<Owner<T>>,
    next: u64,
    failures: Vec<Failure>,
}

impl<T> Lane<T> {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            owner: None,
            next: 0,
            failures: Vec::new(),
        }
    }

    /// Work, including a cancelled operation still inside an OS call, is
    /// distinct from the idle persistent reader thread.
    pub fn busy(&self) -> bool {
        self.owner.as_ref().is_some_and(|owner| {
            let state = owner.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            state.active.is_some() || state.pending.is_some()
        })
    }

    pub fn request_shutdown(&mut self) {
        if let Some(owner) = &self.owner {
            let retired = {
                let mut state = owner.shared.state.lock().unwrap_or_else(|p| p.into_inner());
                state.closed = true;
                state.cancel()
            };
            owner.shared.wake.notify_one();
            drop(retired);
        }
    }

    /// A caller retaining this lane may join only an already exited owner
    /// from its UI callback. An idle live thread still needs shutdown.
    pub fn poll_shutdown(&mut self) -> bool {
        if self.owner.as_ref().is_some_and(|o| o.worker.is_finished()) {
            self.join();
        }
        self.owner.is_none()
    }

    pub fn shutdown_pending(&self) -> bool {
        self.owner.is_some()
    }

    /// Only the post-pump owner may wait for a blocked filesystem operation.
    pub fn finish_shutdown(&mut self) {
        self.request_shutdown();
        self.join();
    }

    fn join(&mut self) {
        let Some(owner) = self.owner.take() else {
            return;
        };
        if owner.worker.join().is_err() {
            self.failures.push(Failure {
                request: 0,
                message: FAILED.into(),
            });
        }
        self.failures.extend(std::mem::take(
            &mut *owner
                .shared
                .failures
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        ));
    }

    pub fn take_failures(&mut self) -> Vec<Failure> {
        if let Some(owner) = &self.owner {
            self.failures.extend(std::mem::take(
                &mut *owner
                    .shared
                    .failures
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()),
            ));
        }
        std::mem::take(&mut self.failures)
    }
}

impl<T: Send + 'static> Lane<T> {
    pub fn submit(
        &mut self,
        work: impl FnOnce(&AtomicBool) -> T + Send + 'static,
    ) -> Result<Task<T>, String> {
        if self.owner.is_none() {
            let shared = Arc::new(Shared {
                state: Mutex::new(State::default()),
                wake: Condvar::new(),
                failures: Mutex::new(Vec::new()),
            });
            let worker_shared = shared.clone();
            let worker = Builder::new()
                .name(self.name.into())
                .spawn(move || run(&worker_shared))
                .map_err(|_| "Не удалось начать чтение очереди.")?;
            self.owner = Some(Owner { shared, worker });
        }
        let owner = self.owner.as_ref().ok_or(FAILED)?;
        if owner.worker.is_finished() {
            return Err(FAILED.into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (reply, result) = mpsc::sync_channel(1);
        let id = self.next.checked_add(1).ok_or(FAILED)?;
        let retired = {
            let mut state = owner.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.closed {
                return Err(FAILED.into());
            }
            let retired = state.cancel();
            state.pending = Some(Request {
                id,
                work: Box::new(work),
                cancel: cancel.clone(),
                reply,
            });
            retired
        };
        self.next = id;
        owner.shared.wake.notify_one();
        drop(retired);
        Ok(Task { cancel, result })
    }
}

impl<T> Drop for Lane<T> {
    fn drop(&mut self) {
        self.request_shutdown();
        // Never join a blocked filesystem read in a window callback. The
        // single owned worker exits after that read returns; it owns no UI
        // or output authority, and all unstarted work has been discarded.
        // Retained product owners call finish_shutdown before dropping their
        // lane; the legacy read-only callers keep their existing Drop policy.
    }
}

fn run<T>(shared: &Shared<T>) {
    loop {
        let request = {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            while !state.closed && state.pending.is_none() {
                state = shared.wake.wait(state).unwrap_or_else(|p| p.into_inner());
            }
            if state.closed {
                return;
            }
            let request = state.pending.take().expect("pending request");
            state.active = Some(request.cancel.clone());
            request
        };
        let Request {
            id,
            work,
            cancel,
            reply,
        } = request;
        let result = if cancel.load(Ordering::Acquire) {
            Err(CANCELLED.into())
        } else {
            catch_unwind(AssertUnwindSafe(|| work(&cancel))).map_err(|_| {
                shared
                    .failures
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(Failure {
                        request: id,
                        message: FAILED.into(),
                    });
                FAILED.into()
            })
        };
        let result = match result {
            Err(error) => Err(error),
            Ok(_) if cancel.load(Ordering::Acquire) => Err(CANCELLED.into()),
            Ok(value) => Ok(value),
        };
        // Exactly one result slot; a retired/dropped receiver cannot
        // block the worker or publish into a newer request's receiver.
        {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            state.active = None;
        }
        let _ = reply.send(result);
    }
}

/// The only handle the UI retains. Dropping it cancels that request, not
/// another newer request; no worker join or blocking channel receive.
pub struct Task<T> {
    cancel: Arc<AtomicBool>,
    result: Receiver<Reply<T>>,
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl<T> Task<T> {
    /// Cancel only this request; the persistent owner can finish its
    /// current operation without blocking the UI or starting a rival.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    pub fn take(slot: &mut Option<Self>) -> Option<Reply<T>> {
        let task = slot.as_ref()?;
        let result = match task.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) if task.cancelled() => Err(CANCELLED.into()),
            Err(TryRecvError::Disconnected) => Err(FAILED.into()),
        };
        let result = match result {
            Err(error) => Err(error),
            Ok(_) if task.cancel.load(Ordering::Acquire) => Err(CANCELLED.into()),
            Ok(value) => Ok(value),
        };
        *slot = None;
        Some(result)
    }
}

#[cfg(test)]
mod tests;
