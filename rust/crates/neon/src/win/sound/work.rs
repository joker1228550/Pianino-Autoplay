//! Cancellation keeps ownership until the worker has actually joined.
//! Poll never waits for unfinished work; the explicit final drain is used
//! only after the window message loop has ended.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure<E> {
    Cancelled,
    Fault(E),
    Panicked,
}

pub(crate) struct Job<T, E> {
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<T, Failure<E>>>>,
}

impl<T: Send + 'static, E: Send + 'static> Job<T, E> {
    pub(crate) fn spawn(
        task: impl FnOnce(&AtomicBool) -> Result<T, Failure<E>> + Send + 'static,
    ) -> std::io::Result<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let thread = thread::Builder::new()
            .name("Neon sound".into())
            .spawn(move || {
                if flag.load(Ordering::Acquire) {
                    return Err(Failure::Cancelled);
                }
                // A successful publication is a fact even if cancellation
                // arrives immediately afterwards. Its consumer decides
                // whether a prepared result is still eligible to apply.
                task(&flag)
            })?;
        Ok(Self {
            cancel,
            thread: Some(thread),
        })
    }
}

impl<T, E> Job<T, E> {
    pub(crate) fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    pub(crate) fn poll(&mut self) -> Option<Result<T, Failure<E>>> {
        if !self.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            return None;
        }
        self.join()
    }

    pub(crate) fn cancel_and_join(&mut self) -> Option<Result<T, Failure<E>>> {
        self.stop();
        self.join()
    }

    fn join(&mut self) -> Option<Result<T, Failure<E>>> {
        self.thread
            .take()
            .map(|thread| thread.join().unwrap_or(Err(Failure::Panicked)))
    }
}

impl<T, E> Drop for Job<T, E> {
    fn drop(&mut self) {
        // Drop may run during a window callback or an unwinding path.
        // Normal owners explicitly drain after the message loop instead.
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn cancelled_blocked_job_retains_ownership_until_poll_can_join() {
        let (started, ready) = mpsc::channel();
        let (release, finish) = mpsc::channel();
        let mut job = Job::<_, String>::spawn(move |_| {
            started.send(()).unwrap();
            finish.recv().unwrap();
            Ok(7)
        })
        .unwrap();
        ready.recv().unwrap();
        job.stop();
        assert!(job.cancelled());
        assert_eq!(job.poll(), None);
        assert!(job.thread.is_some());
        release.send(()).unwrap();
        assert_eq!(job.cancel_and_join(), Some(Ok(7)));
        assert_eq!(job.poll(), None);
        assert_eq!(job.cancel_and_join(), None);
    }

    #[test]
    fn late_cancel_does_not_relabel_real_fault_or_worker_panic() {
        let (started, ready) = mpsc::channel();
        let (release, finish) = mpsc::channel();
        let mut fault = Job::<(), _>::spawn(move |_| {
            started.send(()).unwrap();
            finish.recv().unwrap();
            Err(Failure::Fault("Экспорт отменён".to_owned()))
        })
        .unwrap();
        ready.recv().unwrap();
        fault.stop();
        release.send(()).unwrap();
        assert_eq!(
            fault.cancel_and_join(),
            Some(Err(Failure::Fault("Экспорт отменён".to_owned())))
        );

        let (started, ready) = mpsc::channel();
        let (release, finish) = mpsc::channel();
        let mut panic = Job::<(), String>::spawn(move |_| {
            started.send(()).unwrap();
            finish.recv().unwrap();
            panic!("worker failure");
        })
        .unwrap();
        ready.recv().unwrap();
        panic.stop();
        release.send(()).unwrap();
        assert_eq!(panic.cancel_and_join(), Some(Err(Failure::Panicked)));
    }

    #[test]
    fn explicit_cancellation_stays_distinct_from_fault_text() {
        let (started, ready) = mpsc::channel();
        let (release, finish) = mpsc::channel();
        let mut job = Job::<(), String>::spawn(move |cancel| {
            started.send(()).unwrap();
            finish.recv().unwrap();
            assert!(cancel.load(Ordering::Acquire));
            Err(Failure::Cancelled)
        })
        .unwrap();
        ready.recv().unwrap();
        job.stop();
        release.send(()).unwrap();
        assert_eq!(job.cancel_and_join(), Some(Err(Failure::Cancelled)));
    }

    #[test]
    fn dropping_owner_never_waits_for_blocked_worker() {
        let (started, ready) = mpsc::channel();
        let (release, finish) = mpsc::channel();
        let (observed, observation) = mpsc::channel();
        let job = Job::<(), String>::spawn(move |cancel| {
            started.send(()).unwrap();
            finish.recv().unwrap();
            observed.send(cancel.load(Ordering::Acquire)).unwrap();
            Ok(())
        })
        .unwrap();
        ready.recv().unwrap();
        drop(job);
        // The only release is after Drop: an accidental blocking join
        // cannot satisfy this handshake.
        release.send(()).unwrap();
        assert!(observation.recv().unwrap());
    }
}
