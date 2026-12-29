use super::*;
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn poll(panel: &mut Panel) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !panel.poll() {
        assert!(Instant::now() < deadline, "review result was not delivered");
        thread::yield_now();
    }
}

struct Roots(PathBuf);
impl Roots {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Self(std::env::temp_dir().join(format!(
            "pianino-review-lifetime-{}-{nonce}",
            std::process::id()
        )))
    }
    fn profile(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn store(&self, name: &str) -> Store {
        Store::open(self.profile(name).join("AttemptReviews")).unwrap()
    }
}
impl Drop for Roots {
    fn drop(&mut self) {
        drain_writes_on_shutdown();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn blocked_read_close_and_profile_replacement_keep_only_latest_request_without_waiting() {
    let roots = Roots::new();
    let mut panel = Panel::default();
    panel.attach(Some(roots.profile("old")), true);
    panel.view = View::List;
    let (receipt, detail) = tests::saved();
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let runs = Arc::new(AtomicUsize::new(0));
    let first_runs = Arc::clone(&runs);
    panel.job = Some(
        Job::spawn(
            true,
            || {},
            move |_| {
                first_runs.fetch_add(1, Ordering::Relaxed);
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(Update::Loaded(receipt, detail, Vec::new()))
            },
        )
        .unwrap(),
    );
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let before = Instant::now();
    panel.close();
    panel.attach(Some(roots.profile("new")), true);
    // Successive reopen requests share one worker, even if the first read
    // is blocked in an uninterruptible filesystem operation.
    for _ in 0..32 {
        let pending_runs = Arc::clone(&runs);
        panel.view = View::List;
        panel.job = Some(
            Job::spawn(
                true,
                || {},
                move |_| {
                    pending_runs.fetch_add(1, Ordering::Relaxed);
                    Ok(Update::Listed(Vec::new()))
                },
            )
            .unwrap(),
        );
        panel.close();
    }
    let last_runs = Arc::clone(&runs);
    panel.view = View::List;
    panel.job = Some(
        Job::spawn(
            true,
            || {},
            move |_| {
                last_runs.fetch_add(1, Ordering::Relaxed);
                Ok(Update::Listed(Vec::new()))
            },
        )
        .unwrap(),
    );
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "UI waited for read I/O"
    );
    assert_eq!(runs.load(Ordering::Relaxed), 1);
    assert!(panel.detail.is_none());
    assert!(panel.saved.is_none());
    release.send(()).unwrap();
    poll(&mut panel);
    assert_eq!(
        runs.load(Ordering::Relaxed),
        2,
        "retired requests must not run"
    );
    assert_eq!(panel.view, View::List);
    assert!(panel.rows.is_empty() && panel.detail.is_none() && panel.saved.is_none());
    assert_eq!(
        panel.root,
        Some(roots.profile("new").join("AttemptReviews"))
    );
}

#[test]
fn dropping_panel_does_not_wait_for_blocked_read_or_apply_its_late_error() {
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let (notify, notified) = mpsc::sync_channel(1);
    let mut panel = Panel::default();
    panel.job = Some(
        Job::spawn(
            true,
            move || notify.send(()).unwrap(),
            move |_| {
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                Err("old profile failure")
            },
        )
        .unwrap(),
    );
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let before = Instant::now();
    drop(panel);
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "Drop joined read I/O"
    );
    let mut replacement = Panel::default();
    release.send(()).unwrap();
    notified.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!replacement.poll());
    assert!(replacement.status.is_empty());
    assert_eq!(replacement.view, View::Closed);
}

#[test]
fn profile_replacement_retains_authorized_save_and_never_rebinds_its_receipt() {
    let roots = Roots::new();
    let old = roots.profile("old").join("AttemptReviews");
    let (receipt, detail) = tests::saved();
    let expected = receipt.clone();
    let mut panel = Panel::default();
    panel.attach(Some(roots.profile("old")), true);
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    panel.job = Some(
        Job::spawn(
            false,
            || {},
            move |_| {
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                Store::open(old)?.save(&detail).map(Update::Saved)
            },
        )
        .unwrap(),
    );
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let before = Instant::now();
    panel.attach(Some(roots.profile("new")), true);
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "profile rebind joined write I/O"
    );
    assert!(writes_busy());
    assert!(panel.saved.is_none() && !panel.busy());
    assert!(!panel.poll());
    drop(panel);
    assert!(
        writes_busy(),
        "dropping a panel lost durable write ownership"
    );
    release.send(()).unwrap();
    drain_writes_on_shutdown();
    assert!(!writes_busy());
    assert_eq!(roots.store("old").list().unwrap()[0].receipt, expected);
    assert!(roots.store("new").list().unwrap().is_empty());
    assert!(roots.store("old").load(&receipt).is_ok());
}

#[test]
fn retired_delete_keeps_exact_original_receipt_and_never_deletes_new_profiles_copy() {
    let roots = Roots::new();
    let (_, detail) = tests::saved();
    let old = roots.store("old");
    let receipt = old.save(&detail).unwrap();
    let new_receipt = roots.store("new").save(&detail).unwrap();
    let mut panel = Panel::default();
    panel.attach(Some(roots.profile("old")), true);
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    panel.job = Some(
        Job::spawn(
            false,
            || {},
            move |_| {
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                old.delete(&receipt)?;
                Ok(Update::Deleted(receipt, old.list()))
            },
        )
        .unwrap(),
    );
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    panel.close();
    assert!(
        panel.busy(),
        "close must retain the current authorized write result"
    );
    let before = Instant::now();
    panel.attach(Some(roots.profile("new")), true);
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "rebind joined deletion"
    );
    panel.saved = Some(new_receipt.clone());
    release.send(()).unwrap();
    drain_writes_on_shutdown();
    assert!(!panel.poll());
    assert_eq!(panel.saved, Some(new_receipt.clone()));
    assert!(roots.store("old").list().unwrap().is_empty());
    assert!(roots.store("new").load(&new_receipt).is_ok());
    assert_eq!(panel.view, View::Closed);
}

#[test]
fn old_profile_write_error_survives_retired_receiver_without_changing_new_profile_receipt() {
    let roots = Roots::new();
    let mut panel = Panel::default();
    panel.attach(Some(roots.profile("old")), true);
    let (release, blocked) = mpsc::sync_channel(1);
    let (notify, notified) = mpsc::sync_channel(1);
    panel.job = Some(
        Job::spawn(
            false,
            move || notify.send(()).unwrap(),
            move |_| {
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                Err("original review publication failed")
            },
        )
        .unwrap(),
    );
    assert!(!close_guard());
    assert!(close_pending());
    panel.attach(Some(roots.profile("new")), true);
    let (receipt, _) = tests::saved();
    panel.saved = Some(receipt.clone());
    release.send(()).unwrap();
    notified.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        !panel.poll(),
        "old failure must not enter the new panel channel"
    );
    assert!(panel.status.is_empty());
    assert_eq!(panel.saved, Some(receipt));
    assert!(write_failure_pending());
    let visible = take_write_failure().expect("retired publisher failure was lost");
    assert!(visible.contains("original review publication failed"));
    assert!(!close_pending());
    assert!(!take_close_ready());
    assert!(!write_failure_pending());
    assert!(
        close_guard(),
        "explicit close after reporting error remains available"
    );
}

#[test]
fn history_failure_cancels_both_close_intents_before_a_later_review_save_completes() {
    use crate::{session::attempts, training::persistence};
    let roots = Roots::new();
    let (history_started, history_entered) = mpsc::sync_channel(1);
    let (history_release, history_blocked) = mpsc::sync_channel(1);
    let mut history = attempts::Journal::open(roots.profile("missing-history"), move || {
        history_started.send(()).unwrap();
        history_blocked
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
    })
    .unwrap();
    history.request_clear(None).unwrap();
    history_entered
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    history.export().unwrap(); // Real publication failure: no source history.

    let (_, detail) = tests::saved();
    let old = roots.store("review");
    let (review_started, review_entered) = mpsc::sync_channel(1);
    let (review_release, review_blocked) = mpsc::sync_channel(1);
    let (review_notify, review_notified) = mpsc::sync_channel(1);
    let review = Job::spawn(
        false,
        move || review_notify.send(()).unwrap(),
        move |_| {
            review_started.send(()).unwrap();
            review_blocked.recv_timeout(Duration::from_secs(5)).unwrap();
            old.save(&detail).map(Update::Saved)
        },
    )
    .unwrap();
    review_entered.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!persistence::close_guard());
    assert!(
        attempts::work::close_pending() && close_pending(),
        "both publishers must retain the close request"
    );
    drop(history);
    drop(review);
    history_release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while attempts::work::writes_busy() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert!(
        writes_busy(),
        "the independent review publication is still blocked"
    );
    let visible = persistence::take_write_failure().expect("retired history error was hidden");
    assert!(visible.contains("Нет истории"));
    assert!(!attempts::work::close_pending() && !close_pending());
    review_release.send(()).unwrap();
    review_notified
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert_eq!(roots.store("review").list().unwrap().len(), 1);
    assert!(
        !persistence::take_close_ready(),
        "the later successful save cannot hide the earlier failed operation by exiting"
    );
    assert!(persistence::close_guard());
    persistence::drain_writes_on_shutdown();
}
