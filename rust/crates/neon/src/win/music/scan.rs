//! One read-only library batch. Cancellation keeps its join handle until
//! the reader finishes; moving the owner between views never starts a reader.
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
};

type Files = Vec<(PathBuf, [u8; 32])>;

#[derive(Default)]
pub(crate) struct Counts {
    done: AtomicUsize,
    total: AtomicUsize,
}
impl Counts {
    pub(crate) fn update(&self, done: usize, total: usize) {
        if done == 0 {
            self.total.store(total, Ordering::Relaxed);
        }
        self.done.store(done, Ordering::Release);
    }
}

pub(crate) enum Completed {
    Cancelled,
    Ready(Result<Files, String>),
}

pub(crate) struct Scan {
    counts: Arc<Counts>,
    cancelled: Arc<AtomicBool>,
    job: Option<JoinHandle<Result<Files, String>>>,
}

impl Scan {
    pub(crate) fn spawn(
        read: impl FnOnce(&AtomicBool, &Counts) -> Result<Files, String> + Send + 'static,
    ) -> Result<Self, String> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let counts = Arc::new(Counts::default());
        let worker = counts.clone();
        let job = std::thread::Builder::new()
            .name("music-import".into())
            .spawn(move || {
                if flag.load(Ordering::Acquire) {
                    return Err("Импорт отменён".into());
                }
                read(&flag, &worker)
            })
            .map_err(|_| "Не удалось начать проверку файлов")?;
        Ok(Self {
            counts,
            cancelled,
            job: Some(job),
        })
    }

    /// Returns true only for the first cancellation. The view may close on
    /// a subsequent Back while another owner continues polling this reader.
    pub(crate) fn cancel(&self) -> bool {
        !self.cancelled.swap(true, Ordering::AcqRel)
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub(crate) fn progress(&self) -> Option<(usize, usize)> {
        if self.cancelled() {
            return None;
        }
        let done = self.counts.done.load(Ordering::Acquire);
        Some((done, self.counts.total.load(Ordering::Relaxed)))
    }

    /// A running filesystem read is never joined by the UI. Even a success
    /// produced immediately before cancellation cannot be committed later.
    pub(crate) fn take_finished(slot: &mut Option<Self>) -> Option<Completed> {
        if !slot.as_ref()?.job.as_ref()?.is_finished() {
            return None;
        }
        let mut scan = slot.take()?;
        let result = scan
            .job
            .take()?
            .join()
            .unwrap_or_else(|_| Err("Проверка файлов прервалась".into()));
        Some(if scan.cancelled() {
            Completed::Cancelled
        } else {
            Completed::Ready(result)
        })
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel();
        if self.job.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.job.take()
        {
            let _ = job.join();
        }
        // Normal view closes transfer this owner to App instead of dropping
        // it. Final process teardown must not hang on removable/network I/O;
        // a still-running reader has no index, player or window authority.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    fn finish(slot: &mut Option<Scan>) -> Completed {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(done) = Scan::take_finished(slot) {
                return done;
            }
            assert!(Instant::now() < deadline, "reader did not terminate");
            std::thread::yield_now();
        }
    }

    #[test]
    fn cancelled_import_retains_blocked_reader_across_close_reopen_and_discards_late_success() {
        let (entered, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let mut visible = Some(
            Scan::spawn(move |_, counts| {
                counts.update(0, 2);
                counts.update(1, 2);
                entered.send(std::thread::current().id()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                // Deliberately return a prepared value after cancellation:
                // the UI owner, not a cooperative reader, enforces discard.
                Ok(vec![(PathBuf::from("late.mid"), [7; 32])])
            })
            .unwrap(),
        );
        let thread = ready.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_ne!(thread, std::thread::current().id());
        assert_eq!(visible.as_ref().unwrap().progress(), Some((1, 2)));
        assert!(visible.as_ref().unwrap().cancel());
        assert!(!visible.as_ref().unwrap().cancel());
        assert_eq!(visible.as_ref().unwrap().progress(), None);
        assert!(Scan::take_finished(&mut visible).is_none());
        // Same single-owner moves as close/open: no new worker, no join of
        // the blocked worker, and no premature vacancy for another import.
        let mut retired = visible.take();
        assert!(Scan::take_finished(&mut retired).is_none());
        visible = retired.take();
        assert!(retired.is_none());
        assert_eq!(
            visible
                .as_ref()
                .unwrap()
                .job
                .as_ref()
                .unwrap()
                .thread()
                .id(),
            thread
        );
        assert!(visible.is_some());
        release.send(()).unwrap();
        assert!(matches!(finish(&mut visible), Completed::Cancelled));
        assert!(visible.is_none());
        visible =
            Some(Scan::spawn(|_, _| Ok(vec![(PathBuf::from("fresh.mid"), [9; 32])])).unwrap());
        let Completed::Ready(Ok(files)) = finish(&mut visible) else {
            panic!("fresh import did not become available after drain");
        };
        assert_eq!(files, vec![(PathBuf::from("fresh.mid"), [9; 32])]);
        assert!(visible.is_none());
    }

    #[test]
    fn import_terminal_panic_and_ready_cancel_are_drained_once() {
        let mut failed = Some(Scan::spawn(|_, _| panic!("synthetic read failure")).unwrap());
        assert!(matches!(finish(&mut failed), Completed::Ready(Err(_))));
        assert!(Scan::take_finished(&mut failed).is_none());

        let mut ready = Some(Scan::spawn(|_, _| Ok(Vec::new())).unwrap());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready.as_ref().unwrap().job.as_ref().unwrap().is_finished() {
            assert!(Instant::now() < deadline, "ready reader did not terminate");
            std::thread::yield_now();
        }
        assert!(ready.as_ref().unwrap().cancel());
        assert!(matches!(finish(&mut ready), Completed::Cancelled));
        assert!(Scan::take_finished(&mut ready).is_none());
    }

    #[test]
    fn final_shutdown_cancels_a_blocked_import_without_waiting_for_filesystem() {
        let (entered, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (cancelled, result) = mpsc::channel();
        let scan = Scan::spawn(move |flag, _| {
            entered.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            cancelled.send(flag.load(Ordering::Acquire)).unwrap();
            Ok(Vec::new())
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        // Final App teardown is the only drop of a live owner. Returning
        // here before release proves it cannot wait on this blocked read.
        drop(scan);
        release.send(()).unwrap();
        assert!(result.recv_timeout(Duration::from_secs(5)).unwrap());
    }
}
