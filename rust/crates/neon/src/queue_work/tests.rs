use super::*;
use std::{
    sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn wait<T>(task: Task<T>) -> Reply<T> {
    let mut slot = Some(task);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(value) = Task::take(&mut slot) {
            return value;
        }
        assert!(Instant::now() < deadline, "worker did not return");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn completion_wake_observes_published_reply_and_never_holds_the_lane_lock() {
    let mut lane = Lane::new("history-wake");
    assert_eq!(wait(lane.submit(|_| 0).unwrap()).unwrap(), 0);
    let shared = lane.owner.as_ref().unwrap().shared.clone();
    let (notify, ready) = mpsc::channel();
    let task = lane
        .submit_notified(
            |_| 42,
            move || {
                let unlocked = shared.state.try_lock().is_ok();
                notify.send((unlocked, thread::current().id())).unwrap();
            },
        )
        .unwrap();
    let (unlocked, worker) = ready.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(unlocked);
    assert_ne!(worker, thread::current().id());
    // The UI can poll exactly once on this wake. No later timer/event is
    // required to discover a reply published after an early notification.
    let mut slot = Some(task);
    assert_eq!(Task::take(&mut slot), Some(Ok(42)));
    assert!(Task::take(&mut slot).is_none());
}

#[test]
fn work_and_wake_panics_preserve_ready_results_and_the_persistent_reader() {
    let mut lane = Lane::new("history-panic-wake");
    let (notify, ready) = mpsc::channel();
    let task = lane
        .submit_notified(|_| panic!("read failed"), move || notify.send(()).unwrap())
        .unwrap();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut slot = Some(task);
    assert!(matches!(Task::take(&mut slot), Some(Err(_))));
    let task = lane
        .submit_notified(|_| 17, || panic!("wake failed"))
        .unwrap();
    assert_eq!(wait(task).unwrap(), 17);
    assert_eq!(wait(lane.submit(|_| 23).unwrap()).unwrap(), 23);
}

#[test]
fn replacing_pending_history_views_never_runs_their_read_or_wake() {
    let mut lane = Lane::new("history-reopen-wake");
    let started = Arc::new(Barrier::new(2));
    let released = Arc::new(Barrier::new(2));
    let entered = started.clone();
    let finish = released.clone();
    let (notify, ready) = mpsc::channel();
    let first_notify = notify.clone();
    let active = lane
        .submit_notified(
            move |stop| {
                entered.wait();
                finish.wait();
                assert!(stop.load(Ordering::Acquire));
                0
            },
            move || first_notify.send(0).unwrap(),
        )
        .unwrap();
    started.wait();
    let worker = lane.owner.as_ref().unwrap().worker.thread().id();
    drop(active);
    for _ in 0..8 {
        let cancelled = lane
            .submit_notified(
                |_| panic!("closed pending view read archive"),
                || panic!("closed pending view posted a wake"),
            )
            .unwrap();
        drop(cancelled);
    }
    let latest = lane
        .submit_notified(|_| 9, move || notify.send(9).unwrap())
        .unwrap();
    assert_eq!(lane.owner.as_ref().unwrap().worker.thread().id(), worker);
    released.wait();
    assert_eq!(ready.recv_timeout(Duration::from_secs(5)).unwrap(), 0);
    assert_eq!(ready.recv_timeout(Duration::from_secs(5)).unwrap(), 9);
    let mut slot = Some(latest);
    assert_eq!(Task::take(&mut slot), Some(Ok(9)));
    assert!(ready.try_recv().is_err());
}

#[test]
fn thousand_replacements_run_only_active_and_latest_without_stale_results() {
    let mut lane = Lane::new("queue-test");
    assert!(lane.owner.is_none());
    let started = Arc::new(Barrier::new(2));
    let released = Arc::new(Barrier::new(2));
    let calls = Arc::new(AtomicUsize::new(0));
    let a = started.clone();
    let b = released.clone();
    let count = calls.clone();
    let first = lane
        .submit(move |stop| {
            count.fetch_add(1, Ordering::AcqRel);
            a.wait();
            b.wait();
            assert!(stop.load(Ordering::Acquire));
            0
        })
        .unwrap();
    started.wait();
    let mut latest = None;
    for i in 1..=1000 {
        let count = calls.clone();
        latest = Some(
            lane.submit(move |_| {
                count.fetch_add(1, Ordering::AcqRel);
                i
            })
            .unwrap(),
        );
    }
    assert_eq!(calls.load(Ordering::Acquire), 1);
    released.wait();
    assert!(wait(first).is_err());
    assert_eq!(wait(latest.unwrap()).unwrap(), 1000);
    assert_eq!(calls.load(Ordering::Acquire), 2);
}

#[test]
fn dropped_pending_request_does_not_execute_and_panic_does_not_poison_lane() {
    let mut lane = Lane::new("queue-test");
    let started = Arc::new(Barrier::new(2));
    let released = Arc::new(Barrier::new(2));
    let a = started.clone();
    let b = released.clone();
    let first = lane
        .submit(move |_| {
            a.wait();
            b.wait();
            1
        })
        .unwrap();
    started.wait();
    let pending = lane
        .submit(|_| panic!("cancelled pending request executed"))
        .unwrap();
    drop(pending);
    released.wait();
    assert!(wait(first).is_err());
    assert!(wait(lane.submit(|_| panic!("test panic")).unwrap()).is_err());
    assert_eq!(wait(lane.submit(|_| 3).unwrap()).unwrap(), 3);
}

#[test]
fn separate_lanes_allow_play_while_duration_scan_waits() {
    let mut info = Lane::new("queue-length");
    let mut play = Lane::new("queue-play");
    let started = Arc::new(Barrier::new(2));
    let released = Arc::new(Barrier::new(2));
    let a = started.clone();
    let b = released.clone();
    let lengths = info
        .submit(move |_| {
            a.wait();
            b.wait();
            17
        })
        .unwrap();
    started.wait();
    let selected = play.submit(|_| 42).unwrap();
    assert_eq!(wait(selected).unwrap(), 42);
    released.wait();
    assert_eq!(wait(lengths).unwrap(), 17);
}

#[test]
fn dropping_lane_cancels_active_and_pending_and_retires_worker() {
    let mut lane = Lane::new("queue-drop");
    let started = Arc::new(Barrier::new(2));
    let released = Arc::new(Barrier::new(2));
    let a = started.clone();
    let b = released.clone();
    let active = lane
        .submit(move |stop| {
            a.wait();
            b.wait();
            assert!(stop.load(Ordering::Acquire));
            1
        })
        .unwrap();
    started.wait();
    let pending = lane
        .submit(|_| panic!("retired lane executed work"))
        .unwrap();
    let shared = lane.owner.as_ref().unwrap().shared.clone();
    let before = Instant::now();
    drop(lane);
    assert!(before.elapsed() < Duration::from_secs(1));
    released.wait();
    assert!(wait(active).is_err());
    assert!(wait(pending).is_err());
    let deadline = Instant::now() + Duration::from_secs(5);
    while Arc::strong_count(&shared) != 1 {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn repeated_panel_close_and_reopen_reuses_one_owner_and_retires_all_old_replies() {
    let mut lane = Lane::new("cover-owner-test");
    let started = Arc::new(Barrier::new(2));
    let released = Arc::new(Barrier::new(2));
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let a = started.clone();
    let b = released.clone();
    let first = lane
        .submit(move |stop| {
            count.fetch_add(1, Ordering::AcqRel);
            a.wait();
            b.wait();
            assert!(stop.load(Ordering::Acquire));
            "old page"
        })
        .unwrap();
    started.wait();
    let worker = lane.owner.as_ref().unwrap().worker.thread().id();
    first.cancel();
    assert!(first.cancelled());
    drop(first);
    for _ in 0..50 {
        let retired = lane
            .submit(|_| panic!("closed panel may not decode"))
            .unwrap();
        retired.cancel();
        drop(retired);
        assert_eq!(lane.owner.as_ref().unwrap().worker.thread().id(), worker);
    }
    let count = calls.clone();
    let current = lane
        .submit(move |stop| {
            assert!(!stop.load(Ordering::Acquire));
            count.fetch_add(1, Ordering::AcqRel);
            "current page"
        })
        .unwrap();
    assert_eq!(calls.load(Ordering::Acquire), 1);
    released.wait();
    assert_eq!(wait(current).unwrap(), "current page");
    assert_eq!(calls.load(Ordering::Acquire), 2);
}

// A discarded request's captured resources must be destroyed with the
// owner lock available, even if active work is blocked in an OS read.
struct CheckDisposal {
    shared: Arc<Shared<usize>>,
    drops: Arc<AtomicUsize>,
}

impl Drop for CheckDisposal {
    fn drop(&mut self) {
        let state = self
            .shared
            .state
            .try_lock()
            .expect("disposal held the lane lock");
        assert!(state.closed || state.pending.is_some());
        self.drops.fetch_add(1, Ordering::AcqRel);
    }
}

#[test]
fn replaced_and_closed_requests_dispose_outside_owner_lock() {
    let mut lane = Lane::new("queue-disposal");
    let started = Arc::new(Barrier::new(2));
    let released = Arc::new(Barrier::new(2));
    let a = started.clone();
    let b = released.clone();
    let active = lane
        .submit(move |_| {
            a.wait();
            b.wait();
            1
        })
        .unwrap();
    started.wait();
    let shared = lane.owner.as_ref().unwrap().shared.clone();
    let drops = Arc::new(AtomicUsize::new(0));
    let resource = || CheckDisposal {
        shared: shared.clone(),
        drops: drops.clone(),
    };
    let first = resource();
    let pending = lane
        .submit(move |_| {
            drop(first);
            panic!("retired pending work ran")
        })
        .unwrap();
    let second = resource();
    let newest = lane
        .submit(move |_| {
            drop(second);
            panic!("closed pending work ran")
        })
        .unwrap();
    assert_eq!(drops.load(Ordering::Acquire), 1);
    assert!(pending.cancelled());
    drop(lane);
    assert_eq!(drops.load(Ordering::Acquire), 2);
    assert!(newest.cancelled());
    released.wait();
    assert_eq!(wait(active), Err(CANCELLED.into()));
    assert_eq!(wait(pending), Err(CANCELLED.into()));
    assert_eq!(wait(newest), Err(CANCELLED.into()));
}
