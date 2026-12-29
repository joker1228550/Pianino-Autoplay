//! Adjacent failure paths: cancellation is admitted outside the disk FIFO,
//! and a single cancel batch can contain a refused prepared/published item.
use super::*;

#[test]
fn terminated_owner_keeps_accepted_cancel_failure_visible() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let owner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&owner);
    enqueue(&owner, vec![item(318701)]);
    let original = fs::read(config.queue_directory.join(FILE_NAME)).unwrap();
    let observed = owner.view();
    let id = observed.jobs[0].id.clone();
    let (runner, release) = shutdown::paused(config.clone(), calls.clone());
    *runner.shared.view.lock().unwrap() = observed;
    runner.send(Command::Cancel(vec![id])).unwrap();
    assert_eq!(runner.shared.pending.load(Ordering::Acquire), 0);
    assert_eq!(runner.shared.cancellations.lock().unwrap().len(), 1);
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !runner.work.as_ref().unwrap().is_finished() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let failure = runner.view().message.clone();
    let shown = runner
        .close_blocker()
        .expect("terminated owner hid an accepted cancellation");
    assert!(shown.contains(&failure));
    assert!(runner.close_blocker().is_none());
    assert_eq!(
        fs::read(config.queue_directory.join(FILE_NAME)).unwrap(),
        original
    );
    assert_eq!(calls.load(Ordering::Acquire), 0);
}

#[test]
fn mixed_cancel_keeps_first_failure_when_another_job_is_cancelled() {
    for boundary in [0, 2] {
        let temp = Temp::new();
        let config = temp.config();
        let (saved_id, published) = seed(&config, boundary);
        let calls = Arc::new(AtomicUsize::new(0));
        let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
        ready(&runner);
        runner
            .send(Command::Enqueue {
                request: None,
                songs: vec![item(318702)],
                destination: all(),
            })
            .unwrap();
        let view = wait(&runner, |view| {
            view.jobs.len() == 2 && !view.commands_pending
        });
        let waiting_id = view
            .jobs
            .iter()
            .find(|job| job.id != saved_id)
            .unwrap()
            .id
            .clone();
        let intent_path = config.queue_directory.join(intent::FILE_NAME);
        if boundary == 0 {
            fs::write(&intent_path, b"foreign modified intent must be preserved").unwrap();
        }
        let intent_before = fs::read(&intent_path).unwrap();
        runner
            .send(Command::Cancel(vec![saved_id.clone(), waiting_id.clone()]))
            .unwrap();
        let partial = wait(&runner, |view| {
            !view.commands_pending
                && view
                    .jobs
                    .iter()
                    .any(|job| job.id == waiting_id && job.state == State::Canceled)
        });
        assert!(
            partial.error,
            "successful later cancellation hid a partial failure"
        );
        assert!(runner.close_blocker().unwrap().contains(&partial.message));
        assert!(runner.close_blocker().is_none());
        assert!(!partial.running);
        assert_eq!(
            partial
                .jobs
                .iter()
                .find(|job| job.id == saved_id)
                .unwrap()
                .state,
            State::Waiting
        );
        assert_eq!(fs::read(intent_path).unwrap(), intent_before);
        if let Some(published) = published {
            assert_eq!(
                fs::read(config.music_directory.as_ref().unwrap().join("music.pnlib")).unwrap(),
                published
            );
        }
        assert_eq!(calls.load(Ordering::Acquire), 0);
    }
}
