//! The native WM_CLOSE adapter consumes this same product guard. These tests
//! exercise real queue writes and failures while acquisition remains idle.
use super::*;

#[test]
fn catalog_close_waits_for_accepted_disk_outcome() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let (runner, release) = shutdown::paused(config.clone(), calls.clone());
    runner
        .send(Command::Enqueue {
            request: Some(1),
            songs: vec![item(318701)],
            destination: all(),
        })
        .unwrap();
    assert!(
        runner.close_blocker().is_some(),
        "an accepted unsaved job must block WM_CLOSE"
    );
    release.send(()).unwrap();
    wait(&runner, |view| {
        view.jobs.len() == 1 && !view.commands_pending
    });
    assert!(runner.close_blocker().is_none());
    assert_eq!(calls.load(Ordering::Acquire), 0);
    drop(runner);
    assert_eq!(
        Queue::open(&config.queue_directory)
            .unwrap()
            .snapshot()
            .len(),
        1
    );
}

#[test]
fn catalog_close_reports_first_failed_write_after_later_success() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&runner);
    let blocker = config
        .queue_directory
        .join(format!("{FILE_NAME}.queue-writing"));
    fs::create_dir_all(&config.queue_directory).unwrap();
    fs::write(&blocker, b"foreign writer must remain untouched").unwrap();
    runner
        .send(Command::Enqueue {
            request: Some(1),
            songs: vec![item(318701)],
            destination: all(),
        })
        .unwrap();
    let failure = wait(&runner, |view| {
        !view.commands_pending
            && view
                .last_enqueue
                .as_ref()
                .is_some_and(|ack| ack.request == 1 && !ack.accepted)
    });
    let error = failure.last_enqueue.as_ref().unwrap().message.clone();
    assert!(failure.jobs.is_empty());
    assert_eq!(
        fs::read(&blocker).unwrap(),
        b"foreign writer must remain untouched"
    );
    fs::remove_file(blocker).unwrap();
    runner
        .send(Command::Enqueue {
            request: Some(2),
            songs: vec![item(318702)],
            destination: all(),
        })
        .unwrap();
    let success = wait(&runner, |view| {
        !view.commands_pending
            && view
                .last_enqueue
                .as_ref()
                .is_some_and(|ack| ack.request == 2 && ack.accepted)
    });
    assert!(!success.error);
    assert_eq!(success.jobs.len(), 1);
    assert!(
        runner.close_blocker().unwrap().contains(&error),
        "later success must not hide the first failed disk action on close"
    );
    assert!(
        runner.close_blocker().is_none(),
        "a second explicit close follows the visible error"
    );
    assert_eq!(calls.load(Ordering::Acquire), 0);
}

#[test]
fn catalog_close_reports_cancel_write_failure_after_reload() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&runner);
    enqueue(&runner, vec![item(318701)]);
    let id = runner.view().jobs[0].id.clone();
    let original = fs::read(config.queue_directory.join(FILE_NAME)).unwrap();
    let blocker = config
        .queue_directory
        .join(format!("{FILE_NAME}.queue-writing"));
    fs::write(&blocker, b"foreign writer").unwrap();
    runner.send(Command::Cancel(vec![id])).unwrap();
    let failure = wait(&runner, |view| view.error && !view.commands_pending);
    assert_eq!(
        fs::read(config.queue_directory.join(FILE_NAME)).unwrap(),
        original
    );
    let error = failure.message.clone();
    fs::remove_file(blocker).unwrap();
    runner.send(Command::Reload).unwrap();
    wait(&runner, |view| !view.error && !view.commands_pending);
    assert!(runner.close_blocker().unwrap().contains(&error));
    assert!(runner.close_blocker().is_none());
    assert_eq!(runner.view().jobs[0].state, State::Waiting);
    assert_eq!(calls.load(Ordering::Acquire), 0);
}

#[test]
fn catalog_close_reports_terminated_owner_once_instead_of_waiting_forever() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let owner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&owner);
    enqueue(&owner, vec![item(318701)]);
    let original = fs::read(config.queue_directory.join(FILE_NAME)).unwrap();
    let (runner, release) = shutdown::paused(config.clone(), calls.clone());
    runner
        .send(Command::Enqueue {
            request: Some(1),
            songs: vec![item(318702)],
            destination: all(),
        })
        .unwrap();
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !runner.work.as_ref().unwrap().is_finished() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let failure = runner.view().message.clone();
    assert!(runner.close_blocker().unwrap().contains(&failure));
    assert!(runner.close_blocker().is_none());
    assert_eq!(
        fs::read(config.queue_directory.join(FILE_NAME)).unwrap(),
        original
    );
    assert_eq!(calls.load(Ordering::Acquire), 0);
}
