//! Faults are injected at the typed command-result boundary. Queue tests cover
//! the actual two-file partial commit; these tests cover the next actor turn,
//! where its message and scheduling decision previously could be lost.
use super::*;
use crate::{
    catalog_download::execution::test_support::{OS_URL, VP_ONE, VP_TWO, vp},
    catalog_queue::{Destination, Error, FILE_NAME, NewJob, Queue as SingleQueue, VP_FILE_NAME},
};
use std::path::PathBuf;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "pianino-actor-partial-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn config(&self) -> Config {
        Config {
            queue_directory: self.0.join("Catalog"),
            music_directory: Some(self.0.join("Music")),
            ci: true,
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn destination() -> Destination {
    Destination {
        id: "neon:all".into(),
        name: "All synthetic fixtures".into(),
    }
}
fn enqueue(queue: &mut Queue, url: &str, time: i64) -> String {
    queue
        .enqueue(
            &[NewJob {
                url: url.into(),
                title: "Captured fixture".into(),
            }],
            destination(),
            time,
            &never(),
        )
        .unwrap();
    queue
        .snapshot()
        .iter()
        .find(|job| job.url == url)
        .unwrap()
        .id
        .clone()
}
fn actor(config: Config, calls: Arc<AtomicUsize>) -> Actor {
    let queue = Queue::open(&config.queue_directory).unwrap();
    let shared = Arc::new(Shared::new());
    shared.running.store(true, Ordering::Release);
    Actor {
        store: Store::new(&config.queue_directory),
        config,
        shared,
        queue: Some(queue),
        saved: None,
        published: None,
        flight: None,
        prepare: Arc::new(move |_, _, _| {
            calls.fetch_add(1, Ordering::AcqRel);
            Err("Synthetic worker should not be dispatched after a partial command".into())
        }),
        view: View::default(),
        recovery_error: false,
        advance: true,
        previously_running: true,
        publication_notified: false,
    }
}
fn next_turn(actor: &mut Actor) {
    actor.controls();
    actor.finish_worker();
    actor.progress();
    actor.publish();
}
fn fail_partial(actor: &mut Actor, cause: Error) -> String {
    let error = QueuesError::Partial {
        committed: 1,
        cause,
    };
    actor.finish_command(None, Err(CommandError::Queue(error)));
    error.to_string()
}
fn queue_bytes(config: &Config) -> [Vec<u8>; 2] {
    [FILE_NAME, VP_FILE_NAME].map(|name| fs::read(config.queue_directory.join(name)).unwrap())
}

#[test]
fn partial_mixed_retry_keeps_the_committed_view_and_stops_next_job() {
    let temp = Temp::new();
    let config = temp.config();
    let mut queues = Queue::open(&config.queue_directory).unwrap();
    let os = enqueue(&mut queues, OS_URL, 1);
    let virtual_piano = enqueue(&mut queues, VP_ONE, 2);
    queues.cancel(&[&os, &virtual_piano], 3, &never()).unwrap();
    drop(queues);
    // The first store was durably retried; the VP half remains canceled.
    // The storage-level fault is covered in combined_transaction_tests.
    let mut online = SingleQueue::open(&config.queue_directory).unwrap();
    online.retry(&[&os], 4, &never()).unwrap();
    drop(online);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut actor = actor(config.clone(), calls.clone());
    let snapshot = actor.queue.as_ref().unwrap().snapshot();
    let bytes = queue_bytes(&config);
    assert_eq!(snapshot[0].state, State::Waiting);
    assert_eq!(snapshot[1].state, State::Canceled);
    let message = fail_partial(&mut actor, Error::Busy);
    next_turn(&mut actor);

    assert!(!actor.shared.running.load(Ordering::Acquire));
    assert!(!actor.advance);
    assert!(actor.flight.is_none());
    assert_eq!(calls.load(Ordering::Acquire), 0);
    assert!(Arc::ptr_eq(&snapshot, &actor.view.jobs));
    assert_eq!(actor.view.jobs[0].attempts, 0);
    assert_eq!(actor.view.jobs[1].state, State::Canceled);
    assert_eq!(queue_bytes(&config), bytes);
    assert!(actor.view.error);
    assert_eq!(actor.view.message, message);
    assert!(
        Library::open(config.music_directory.unwrap())
            .unwrap()
            .songs()
            .is_empty()
    );
}

#[test]
fn partial_clear_preserves_published_song_and_does_not_start_remaining_waiter() {
    let temp = Temp::new();
    let config = temp.config();
    let mut queues = Queue::open(&config.queue_directory).unwrap();
    let canceled = enqueue(&mut queues, OS_URL, 1);
    queues.cancel(&[&canceled], 2, &never()).unwrap();
    enqueue(&mut queues, VP_ONE, 3);
    let lease = queues.start_next(4, &never()).unwrap().unwrap();
    let snapshot = vp(VP_ONE, VP_TWO);
    let music = config.music_directory.clone().unwrap();
    let mut library = Library::open(music.clone()).unwrap();
    let published = library
        .save_snapshot(&snapshot, "Confirmed VP result", None, None)
        .unwrap();
    let path = library
        .songs()
        .iter()
        .find(|song| song.id == published)
        .unwrap()
        .path
        .clone();
    queues
        .complete(&lease, &format!("neon:{published}"), 5, &never())
        .unwrap();
    enqueue(&mut queues, "https://onlinesequencer.net/318702", 6);
    drop(queues);
    // Clear committed the OS canceled row, then failed before clearing VP.
    let mut online = SingleQueue::open(&config.queue_directory).unwrap();
    assert_eq!(online.clear_finished(&never()), Ok(1));
    drop(online);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut actor = actor(config.clone(), calls.clone());
    let jobs = actor.queue.as_ref().unwrap().snapshot();
    let bytes = queue_bytes(&config);
    let message = fail_partial(&mut actor, Error::Io);
    next_turn(&mut actor);

    assert!(!actor.view.running);
    assert!(actor.view.active.is_none());
    assert_eq!(calls.load(Ordering::Acquire), 0);
    assert_eq!(actor.view.jobs.as_ref(), jobs.as_ref());
    assert!(
        actor
            .view
            .jobs
            .iter()
            .any(|job| job.state == State::Complete
                && job.entry_id.as_deref() == Some(format!("neon:{published}").as_str()))
    );
    assert!(
        actor
            .view
            .jobs
            .iter()
            .any(|job| job.state == State::Waiting && job.attempts == 0)
    );
    assert_eq!(queue_bytes(&config), bytes);
    assert_eq!(fs::read(&path).unwrap(), snapshot);
    let reopened = Library::open(music).unwrap();
    assert_eq!(reopened.songs().len(), 1);
    assert_eq!(reopened.songs()[0].id, published);
    assert_eq!(actor.view.message, message);
    assert!(actor.view.error);
}

#[test]
fn partial_other_retry_retains_receipt_pending_intent_and_published_result() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let mut actor = actor(config.clone(), calls.clone());
    let queue = actor.queue.as_mut().unwrap();
    enqueue(queue, VP_ONE, 1);
    enqueue(queue, OS_URL, 2);
    let canceled = enqueue(queue, VP_TWO, 3);
    queue.cancel(&[&canceled], 4, &never()).unwrap();
    let lease = queue.start_next(5, &never()).unwrap().unwrap();
    let snapshot: Arc<[u8]> = vp(VP_ONE, VP_TWO).into();
    let music = config.music_directory.clone().unwrap();
    let saved = actor
        .store
        .install(
            Record::new(
                lease.job(),
                None,
                path_key(&music).unwrap(),
                snapshot.clone(),
            ),
            &never(),
        )
        .unwrap();
    let mut library = Library::open(music.clone()).unwrap();
    let published = library
        .save_snapshot(&snapshot, "Confirmed receipt result", None, None)
        .unwrap();
    let saved = actor.store.published(&saved, published).unwrap();
    let path = library.songs()[0].path.clone();
    let signal = Signal {
        id: lease.job().id.clone(),
        cancel: Arc::new(AtomicBool::new(false)),
        stage: Arc::new(AtomicUsize::new(Stage::ReceiptPending as usize)),
    };
    *actor.shared.active.lock().unwrap() = Some(signal.clone());
    actor.flight = Some(Flight {
        lease: lease.clone(),
        signal: signal.clone(),
        destination: None,
        work: None,
    });
    actor.saved = Some(saved.clone());
    actor.published = Some(published);
    actor.publication_notified = true;
    actor.view.library_revision = 7;
    let bytes = queue_bytes(&config);
    let intent_path = config.queue_directory.join(super::super::intent::FILE_NAME);
    let intent_bytes = fs::read(&intent_path).unwrap();
    let message = fail_partial(&mut actor, Error::Io);
    next_turn(&mut actor);

    assert!(!actor.view.running);
    assert!(!actor.advance);
    assert_eq!(actor.published, Some(published));
    assert_eq!(actor.flight.as_ref().unwrap().lease, lease);
    assert!(!signal.cancel.load(Ordering::Acquire));
    assert_eq!(
        actor.view.active.as_ref().unwrap().stage,
        Stage::ReceiptPending
    );
    assert_eq!(
        actor.view.active.as_ref().unwrap().published_id,
        Some(published)
    );
    assert_eq!(actor.view.library_revision, 7);
    assert_eq!(calls.load(Ordering::Acquire), 0);
    assert_eq!(
        actor.saved.as_ref().unwrap().record.digest(),
        saved.record.digest()
    );
    actor.store.verify(&saved).unwrap();
    assert_eq!(fs::read(intent_path).unwrap(), intent_bytes);
    assert_eq!(queue_bytes(&config), bytes);
    assert_eq!(fs::read(path).unwrap().as_slice(), snapshot.as_ref());
    assert_eq!(Library::open(music).unwrap().songs().len(), 1);
    assert_eq!(actor.view.message, message);
    assert!(actor.view.error);
}

#[test]
fn ordinary_command_errors_keep_the_previous_scheduling_behavior() {
    for error in [
        CommandError::Queue(QueuesError::Queue(Error::Busy)),
        CommandError::from("Synthetic validation error"),
    ] {
        let temp = Temp::new();
        let config = temp.config();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut actor = actor(config, calls.clone());
        enqueue(actor.queue.as_mut().unwrap(), OS_URL, 1);
        actor.finish_command(None, Err(error));
        assert!(actor.shared.running.load(Ordering::Acquire));
        assert!(actor.advance);
        next_turn(&mut actor);
        let flight = actor
            .flight
            .as_mut()
            .expect("ordinary error must not pause unrelated waiting work");
        assert_eq!(flight.lease.job().attempts, 1);
        assert!(flight.work.take().unwrap().join().unwrap().is_err());
        assert_eq!(calls.load(Ordering::Acquire), 1);
        assert!(actor.saved.is_none());
        assert!(actor.published.is_none());
    }
}
