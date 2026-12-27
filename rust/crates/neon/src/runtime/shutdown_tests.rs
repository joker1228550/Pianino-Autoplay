//! Actual held worker handles, without a hardware endpoint or musical source.
use super::*;
use std::sync::mpsc;

/// A real held owner for the catalog integration tests. The terminal result
/// becomes visible only after the test releases actual worker teardown.
#[cfg(windows)]
pub(crate) fn held_player(
    phase: Phase,
    outcome: Result<(), ShutdownError>,
) -> (Player, mpsc::Sender<()>, Arc<AtomicBool>) {
    let mut player = tests::fixture();
    if phase != Phase::Ready {
        player.action(0);
        player.run.as_ref().unwrap().publish(phase, 100);
    }
    let run = player.run.clone();
    let mailbox = player.mailbox.clone();
    let (release, waiting) = mpsc::channel();
    let completed = Arc::new(AtomicBool::new(false));
    let terminal = completed.clone();
    player.worker = Some(thread::spawn(move || {
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(mailbox.closing.load(Acquire));
        match outcome {
            Ok(()) => {}
            Err(ShutdownError::Output(message)) => {
                let run = run.unwrap();
                run.error.set(message).unwrap();
                run.publish(Phase::Error, 0);
            }
            Err(ShutdownError::WorkerPanic) => panic!("late private audition panic"),
        }
        terminal.store(true, Release);
    }));
    (player, release, completed)
}

fn wait_finished(player: &Player) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while player.shutdown_pending() {
        assert!(Instant::now() < deadline, "retired audition did not finish");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn idle_playing_and_paused_owners_retire_without_waiting_or_restarting() {
    for phase in [Phase::Ready, Phase::Playing, Phase::Paused] {
        let mut player = tests::fixture();
        if phase != Phase::Ready {
            player.action(0);
            player.run.as_ref().unwrap().publish(phase, 100);
        }
        let (entered, ready) = mpsc::channel();
        let (release, waiting) = mpsc::channel();
        let released = Arc::new(AtomicBool::new(false));
        let dropped = released.clone();
        let mailbox = player.mailbox.clone();
        player.worker = Some(thread::spawn(move || {
            entered.send(()).unwrap();
            waiting.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(mailbox.closing.load(Acquire));
            dropped.store(true, Release);
        }));
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        player.request_shutdown();
        assert!(player.shutdown_pending());
        assert!(player.worker.is_some());
        assert!(player.mailbox.take().is_none());
        assert!(!released.load(Acquire));
        player.action(0);
        player.action(1);
        player.tick(Instant::now() + Duration::from_secs(10));
        assert!(player.mailbox.take().is_none());
        assert!(player.count.is_none());
        release.send(()).unwrap();
        wait_finished(&player);
        assert_eq!(player.finish_shutdown(), Ok(()));
        assert!(released.load(Acquire));
        assert!(player.worker.is_none());
        assert_eq!(player.read().0, Phase::Stopped);
        assert_eq!(player.finish_shutdown(), Ok(()));
    }
}

#[test]
fn retired_count_in_never_enqueues_a_later_start() {
    for paused in [false, true] {
        let mut player = tests::fixture();
        player.rehearse = true;
        player.action(0);
        if paused {
            player.action(1);
        }
        assert!(player.count.is_some());
        player.request_shutdown();
        player.tick(Instant::now() + Duration::from_secs(20));
        player.action(0);
        assert!(player.mailbox.take().is_none());
        assert!(player.count.is_none());
        assert_eq!(player.finish_shutdown(), Ok(()));
    }
}

#[test]
fn late_output_failure_is_read_after_join_and_consumed_once() {
    let mut player = tests::fixture();
    player.action(0);
    let run = player.run.as_ref().unwrap().clone();
    let (release, waiting) = mpsc::channel();
    player.worker = Some(thread::spawn(move || {
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        run.error.set("late reset failure".into()).unwrap();
        run.publish(Phase::Error, 0);
    }));
    player.request_shutdown();
    assert!(player.shutdown_pending());
    release.send(()).unwrap();
    wait_finished(&player);
    assert_eq!(
        player.finish_shutdown(),
        Err(ShutdownError::Output("late reset failure".into()))
    );
    assert!(player.worker.is_none());
    assert_eq!(player.finish_shutdown(), Ok(()));
}

#[test]
fn delayed_open_failure_survives_retirement_and_success_never_starts_output() {
    struct Opened(Arc<AtomicBool>);
    impl Drop for Opened {
        fn drop(&mut self) {
            self.0.store(true, Release);
        }
    }
    for fail in [false, true] {
        let mut player = tests::fixture();
        player.action(0);
        let job = player.mailbox.take().unwrap();
        let run = job.run.clone();
        let gate = player.gate.clone();
        let (entered, ready) = mpsc::channel();
        let (release, waiting) = mpsc::channel();
        let started = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicBool::new(false));
        let did_start = started.clone();
        let did_drop = dropped.clone();
        player.worker = Some(thread::spawn(move || {
            let result = open_current_output(
                || {
                    entered.send(()).unwrap();
                    waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                    if fail {
                        Err("delayed endpoint open failure".into())
                    } else {
                        Ok(Opened(did_drop))
                    }
                },
                &run,
                &gate,
            )
            .map(|stream| {
                if let Some(_stream) = stream {
                    did_start.store(true, Release);
                }
            });
            // Use the actual worker completion boundary, not a test-side
            // assignment to the player's terminal error cell.
            complete_output(&run, &gate, result);
        }));
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        player.request_shutdown();
        assert!(player.shutdown_pending());
        assert!(job.run.error.get().is_none());
        release.send(()).unwrap();
        wait_finished(&player);
        assert_eq!(
            player.finish_shutdown(),
            if fail {
                Err(ShutdownError::Output(
                    "delayed endpoint open failure".into(),
                ))
            } else {
                Ok(())
            }
        );
        assert!(!started.load(Acquire));
        assert_eq!(dropped.load(Acquire), !fail);
        assert!(player.mailbox.take().is_none());
        assert_eq!(player.finish_shutdown(), Ok(()));
    }
}

#[test]
fn late_audition_worker_panic_is_not_lost_at_shutdown() {
    let mut player = tests::fixture();
    let (release, waiting) = mpsc::channel();
    player.worker = Some(thread::spawn(move || {
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        panic!("late audition teardown panic");
    }));
    player.request_shutdown();
    assert!(player.shutdown_pending());
    release.send(()).unwrap();
    wait_finished(&player);
    assert_eq!(player.finish_shutdown(), Err(ShutdownError::WorkerPanic));
    assert!(player.worker.is_none());
    assert_eq!(player.finish_shutdown(), Ok(()));
}

#[test]
fn final_audition_drain_joins_real_teardown_before_returning() {
    let mut player = tests::fixture();
    let mailbox = player.mailbox.clone();
    let completed = Arc::new(AtomicBool::new(false));
    let terminal = completed.clone();
    player.worker = Some(thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !mailbox.closing.load(Acquire) {
            assert!(Instant::now() < deadline);
            thread::park_timeout(Duration::from_millis(1));
        }
        terminal.store(true, Release);
    }));
    assert_eq!(player.finish_shutdown(), Ok(()));
    assert!(completed.load(Acquire));
    assert!(player.worker.is_none());
}
