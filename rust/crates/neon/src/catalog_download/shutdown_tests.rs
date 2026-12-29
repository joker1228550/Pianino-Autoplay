//! Schedule the ordinary owner only after command admission and Drop. No
//! request can reach disk early, so this exercises the shutdown boundary
//! without sleeps, external servers, decoded music or native UI dependencies.
use super::*;

pub(super) fn paused(config: Config, calls: Arc<AtomicUsize>) -> (Runner, mpsc::SyncSender<()>) {
    let shared = Arc::new(Shared::new());
    let owner = shared.clone();
    let (tx, rx) = mpsc::sync_channel(COMMANDS);
    let (release, paused) = mpsc::sync_channel(0);
    let worker = prepare(calls);
    let work = std::thread::spawn(move || {
        paused.recv().unwrap();
        actor::run(config, owner, rx, worker);
    });
    (
        Runner {
            tx,
            shared,
            work: Some(work),
        },
        release,
    )
}

pub(super) fn close(runner: Runner, release: mpsc::SyncSender<()>) -> Arc<Shared> {
    let shared = runner.shared.clone();
    let closing = std::thread::spawn(move || drop(runner));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !shared.stop.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    release.send(()).unwrap();
    closing.join().unwrap();
    shared
}

#[test]
fn accepted_catalog_commands_survive_orderly_shutdown_without_starting_acquisition() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let (runner, release) = paused(config.clone(), calls.clone());
    for index in 0..COMMANDS {
        runner
            .send(Command::Enqueue {
                request: Some(index as u64 + 1),
                songs: vec![item(318701 + index as u32)],
                destination: all(),
            })
            .unwrap();
    }
    assert_eq!(runner.shared.pending.load(Ordering::Acquire), COMMANDS);
    assert_eq!(runner.send(Command::Reload).unwrap_err(), BUSY);
    eprintln!("PN_CATALOG_SHUTDOWN_COMMANDS_BOUNDARY");
    let shared = close(runner, release);
    let reopened = Queue::open(&config.queue_directory).unwrap();
    let jobs = reopened.snapshot();
    assert_eq!(
        jobs.len(),
        COMMANDS,
        "accepted disk commands were discarded during ordinary close"
    );
    assert!(
        jobs.iter()
            .all(|job| job.state == State::Waiting && job.attempts == 0)
    );
    assert_eq!(shared.pending.load(Ordering::Acquire), 0);
    assert_eq!(calls.load(Ordering::Acquire), 0);
    assert!(!shared.running.load(Ordering::Acquire));
    eprintln!("PN_CATALOG_SHUTDOWN_COMMANDS_AFTER");
}

#[test]
fn accepted_catalog_cancel_survives_orderly_shutdown_without_starting_acquisition() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let mut saved = Queue::open(&config.queue_directory).unwrap();
    saved
        .enqueue(&[item(318701)], all(), 1, &AtomicBool::new(false))
        .unwrap();
    let jobs = saved.snapshot();
    let id = jobs[0].id.clone();
    drop(saved);
    let (runner, release) = paused(config.clone(), calls.clone());
    // The normal UI can only cancel a job from an already observed snapshot.
    // Supply that exact disk snapshot while scheduling the owner is held.
    *runner.shared.view.lock().unwrap() = Arc::new(View {
        jobs,
        loading: false,
        available: true,
        ..View::default()
    });
    runner.send(Command::Cancel(vec![id])).unwrap();
    eprintln!("PN_CATALOG_SHUTDOWN_CANCEL_BOUNDARY");
    let shared = close(runner, release);
    let reopened = Queue::open(&config.queue_directory).unwrap();
    assert_eq!(
        reopened.snapshot()[0].state,
        State::Canceled,
        "accepted cancellation was discarded during ordinary close"
    );
    assert_eq!(calls.load(Ordering::Acquire), 0);
    assert!(shared.cancellations.lock().unwrap().is_empty());
    eprintln!("PN_CATALOG_SHUTDOWN_CANCEL_AFTER");
}
