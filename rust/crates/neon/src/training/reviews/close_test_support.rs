//! Hold the existing durable publisher before one real Store::save. Only
//! scheduling is controlled; admission, publication and its reply are real.
use super::*;
use std::{
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    time::Duration,
};

pub(crate) struct HeldReview {
    job: Job,
    release: Option<SyncSender<()>>,
    completed: Receiver<()>,
    expected: Receipt,
}

impl HeldReview {
    pub(crate) fn new(root: &Path) -> Self {
        let store = Store::open(root.join("AttemptReviews")).unwrap();
        let (expected, detail) = tests::saved();
        let (started, entered) = mpsc::sync_channel(1);
        let (release, blocked) = mpsc::sync_channel(1);
        let (finished, completed) = mpsc::sync_channel(1);
        let job = Job::spawn(
            false,
            move || {
                let _ = finished.send(());
            },
            move |_| {
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(15)).unwrap();
                store.save(&detail).map(Update::Saved)
            },
        )
        .unwrap();
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(writes_busy());
        Self {
            job,
            release: Some(release),
            completed,
            expected,
        }
    }

    pub(crate) fn finish(&mut self) {
        self.release.take().unwrap().send(()).unwrap();
        self.completed.recv_timeout(Duration::from_secs(5)).unwrap();
        match self.job.poll() {
            Some(Ok(Update::Saved(receipt))) => assert_eq!(receipt, self.expected),
            _ => panic!("held review did not publish its accepted save"),
        }
        assert!(!writes_busy() && !write_failure_pending());
    }
}

impl Drop for HeldReview {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
        // Also releases a baseline assertion failure without leaving a
        // blocked publisher or a worker panic during process teardown.
        drain_writes_on_shutdown();
    }
}
