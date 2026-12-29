use super::*;
#[path = "virtual_queue_tests.rs"]
mod virtual_queue;
use crate::{
    catalog_queue::{FILE_NAME, Queue, State},
    library::Library,
};
use std::{
    fs,
    path::Path,
    sync::atomic::AtomicUsize,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "pianino-download-{}-{stamp}-{}",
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

fn item(id: u32) -> NewJob {
    NewJob {
        url: format!("https://onlinesequencer.net/{id}"),
        title: format!("Fixture {id}"),
    }
}
fn all() -> Destination {
    Destination {
        id: "neon:all".into(),
        name: "Все композиции".into(),
    }
}
fn snapshot(job: &Job, signal: &Signal) -> Result<Arc<[u8]>, String> {
    let bytes: Arc<[u8]> =
        include_bytes!("../catalog_material/fixtures/online-sequencer-318701-r7.sequence")
            .as_slice()
            .into();
    let sequence = pianino_neon::catalog_sequence::decode(bytes, &signal.cancel)
        .map_err(|error| error.to_string())?;
    crate::catalog_project::prepare(&sequence, &job.url, &signal.cancel)
        .map(|prepared| prepared.snapshot.into())
}
fn prepare(calls: Arc<AtomicUsize>) -> actor::Prepare {
    Arc::new(move |job, signal, _| {
        calls.fetch_add(1, Ordering::AcqRel);
        snapshot(job, signal)
    })
}
fn wait(runner: &Runner, check: impl Fn(&View) -> bool) -> Arc<View> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let view = runner.view();
        if check(&view) {
            return view;
        }
        assert!(
            Instant::now() < deadline,
            "queue did not reach expected state: {view:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn enqueue(runner: &Runner, songs: Vec<NewJob>) {
    let length = songs.len();
    runner
        .send(Command::Enqueue {
            request: None,
            songs,
            destination: all(),
        })
        .unwrap();
    wait(runner, |view| {
        !view.commands_pending && view.jobs.len() == length
    });
}
fn ready(runner: &Runner) {
    wait(runner, |view| !view.loading && view.available);
}
fn songs(music: &Path) -> usize {
    Library::open(music.into()).unwrap().songs().len()
}

#[test]
fn explicit_start_block_and_pause_preserve_the_current_attempt() {
    let temp = Temp::new();
    let config = temp.config();
    let release = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let worker_release = release.clone();
    let worker_calls = calls.clone();
    let worker: actor::Prepare = Arc::new(move |job, signal, _| {
        worker_calls.fetch_add(1, Ordering::AcqRel);
        while !worker_release.load(Ordering::Acquire) && !signal.cancel.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(2));
        }
        snapshot(job, signal)
    });
    let runner = Runner::spawn_using(config.clone(), worker).unwrap();
    ready(&runner);
    runner.set_blocked(true);
    enqueue(&runner, vec![item(318701), item(318702)]);
    assert!(!runner.view().running);
    assert_eq!(calls.load(Ordering::Acquire), 0);
    runner.send(Command::Start).unwrap();
    assert!(
        runner.view().running,
        "accepted Start must not expose an idle UI snapshot"
    );
    wait(&runner, |view| {
        view.running && view.blocked && !view.commands_pending
    });
    assert_eq!(calls.load(Ordering::Acquire), 0);
    runner.set_blocked(false);
    wait(&runner, |view| {
        view.active
            .as_ref()
            .is_some_and(|active| active.stage == Stage::Fetching)
    });
    runner.send(Command::Pause).unwrap();
    release.store(true, Ordering::Release);
    let paused = wait(&runner, |view| {
        view.jobs[0].state == State::Complete && view.active.is_none() && !view.running
    });
    assert_eq!(paused.jobs[1].state, State::Waiting);
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert_eq!(songs(config.music_directory.as_ref().unwrap()), 1);
    runner.send(Command::Start).unwrap();
    let done = wait(&runner, |view| {
        view.jobs.iter().all(|job| job.state == State::Complete) && !view.running
    });
    assert_eq!(done.library_revision, 2);
    assert_eq!(calls.load(Ordering::Acquire), 2);
    assert_eq!(songs(config.music_directory.as_ref().unwrap()), 2);
    assert!(!config.queue_directory.join(intent::FILE_NAME).exists());
}

#[test]
fn cancel_during_acquisition_never_publishes_and_second_owner_cannot_recover_it() {
    let temp = Temp::new();
    let config = temp.config();
    let worker: actor::Prepare = Arc::new(|_, signal, _| {
        while !signal.cancel.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Err("canceled local acquisition".into())
    });
    let runner = Runner::spawn_using(config.clone(), worker.clone()).unwrap();
    ready(&runner);
    enqueue(&runner, vec![item(318701)]);
    runner.send(Command::Start).unwrap();
    let active = wait(&runner, |view| view.active.is_some());
    let id = active.jobs[0].id.clone();
    let queue_before = fs::read(config.queue_directory.join(FILE_NAME)).unwrap();
    let second = Runner::spawn_using(config.clone(), worker).unwrap();
    let refused = wait(&second, |view| !view.loading && view.error);
    assert!(!refused.available);
    assert_eq!(
        fs::read(config.queue_directory.join(FILE_NAME)).unwrap(),
        queue_before
    );
    drop(second);
    runner.send(Command::Cancel(vec![id])).unwrap();
    wait(&runner, |view| {
        view.jobs[0].state == State::Canceled && view.active.is_none()
    });
    assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
    assert!(!config.queue_directory.join(intent::FILE_NAME).exists());
}

#[test]
fn published_result_survives_receipt_failure_cancel_and_retry_without_fetch() {
    let temp = Temp::new();
    let config = temp.config();
    let blocker = config
        .queue_directory
        .join(format!("{FILE_NAME}.queue-writing"));
    let worker_blocker = blocker.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let worker_calls = calls.clone();
    let worker: actor::Prepare = Arc::new(move |job, signal, _| {
        worker_calls.fetch_add(1, Ordering::AcqRel);
        fs::write(&worker_blocker, b"foreign fixed writer").unwrap();
        snapshot(job, signal)
    });
    let runner = Runner::spawn_using(config.clone(), worker).unwrap();
    ready(&runner);
    enqueue(&runner, vec![item(318701)]);
    runner.send(Command::Start).unwrap();
    let pending = wait(&runner, |view| {
        view.error
            && view
                .active
                .as_ref()
                .is_some_and(|active| active.published_id == Some(1))
    });
    assert_eq!(pending.jobs[0].state, State::Downloading);
    let id = pending.jobs[0].id.clone();
    assert!(runner.send(Command::Cancel(vec![id.clone()])).is_err());
    let library_path = config.music_directory.as_ref().unwrap().join("music.pnlib");
    let library_before = fs::read(&library_path).unwrap();
    assert_eq!(songs(config.music_directory.as_ref().unwrap()), 1);
    fs::remove_file(blocker).unwrap();
    runner.send(Command::Retry(vec![id])).unwrap();
    wait(&runner, |view| {
        view.jobs[0].state == State::Complete && view.active.is_none()
    });
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert_eq!(fs::read(library_path).unwrap(), library_before);
    assert!(!config.queue_directory.join(intent::FILE_NAME).exists());
}

fn seed(config: &Config, boundary: usize) -> (String, Option<Vec<u8>>) {
    let mut queue = Queue::open(&config.queue_directory).unwrap();
    queue
        .enqueue(&[item(318701)], all(), 1, &AtomicBool::new(false))
        .unwrap();
    let lease = queue
        .start_next(2, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let signal = Signal {
        id: lease.job().id.clone(),
        cancel: Arc::new(AtomicBool::new(false)),
        stage: Arc::new(AtomicUsize::new(0)),
    };
    let project = snapshot(lease.job(), &signal).unwrap();
    let music = config.music_directory.as_ref().unwrap();
    let record = intent::Record::new(lease.job(), None, actor::path_key(music).unwrap(), project);
    let store = intent::Store::new(&config.queue_directory);
    let mut saved = store.install(record, &AtomicBool::new(false)).unwrap();
    let mut before = None;
    if boundary >= 1 {
        let mut library = Library::open(music.clone()).unwrap();
        let id = library
            .save_snapshot(&saved.record.snapshot, saved.record.title(), None, None)
            .unwrap();
        before = Some(fs::read(music.join("music.pnlib")).unwrap());
        if boundary >= 2 {
            saved = store.published(&saved, id).unwrap();
        }
        if boundary >= 3 {
            queue
                .complete(&lease, &format!("neon:{id}"), 3, &AtomicBool::new(false))
                .unwrap();
        }
    }
    assert_eq!(saved.record.attempts, 1);
    (lease.job().id.clone(), before)
}

#[test]
fn restart_at_four_publication_boundaries_keeps_snapshot_identity_and_never_fetches() {
    for boundary in 0..4 {
        let temp = Temp::new();
        let config = temp.config();
        let (id, before) = seed(&config, boundary);
        let calls = Arc::new(AtomicUsize::new(0));
        let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
        ready(&runner);
        let initial = runner.view();
        assert!(!initial.running);
        assert_eq!(calls.load(Ordering::Acquire), 0);
        if boundary < 3 {
            assert_eq!(initial.jobs[0].state, State::Waiting);
            assert!(initial.active.is_some());
            assert_eq!(
                songs(config.music_directory.as_ref().unwrap()),
                usize::from(boundary >= 1)
            );
            runner.send(Command::Start).unwrap();
        }
        let done = wait(&runner, |view| {
            view.jobs[0].state == State::Complete && view.active.is_none()
        });
        assert_eq!(done.jobs[0].id, id);
        assert_eq!(done.jobs[0].attempts, 1);
        assert_eq!(done.jobs[0].entry_id.as_deref(), Some("neon:1"));
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert_eq!(songs(config.music_directory.as_ref().unwrap()), 1);
        if let Some(before) = before {
            assert_eq!(
                fs::read(config.music_directory.as_ref().unwrap().join("music.pnlib")).unwrap(),
                before
            );
        }
        assert!(!config.queue_directory.join(intent::FILE_NAME).exists());
    }
}

#[test]
fn cancel_recovered_prepared_intent_precedes_any_library_write() {
    let temp = Temp::new();
    let config = temp.config();
    let (id, _) = seed(&config, 0);
    let calls = Arc::new(AtomicUsize::new(0));
    let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&runner);
    runner.send(Command::Cancel(vec![id])).unwrap();
    wait(&runner, |view| {
        view.jobs[0].state == State::Canceled && view.active.is_none()
    });
    assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
    assert_eq!(calls.load(Ordering::Acquire), 0);
    assert!(!config.queue_directory.join(intent::FILE_NAME).exists());
}

#[test]
fn modified_or_mismatched_intent_is_preserved_without_automatic_publication() {
    for mismatch in [false, true] {
        let temp = Temp::new();
        let config = temp.config();
        seed(&config, 0);
        let path = config.queue_directory.join(intent::FILE_NAME);
        if mismatch {
            let store = intent::Store::new(&config.queue_directory);
            let saved = store.load().unwrap().unwrap();
            let mut record = saved.record.clone();
            record.id = "another-job".into();
            store.clear(&saved).unwrap();
            store.install(record, &AtomicBool::new(false)).unwrap();
        } else {
            let mut bytes = fs::read(&path).unwrap();
            let last = bytes.len() - 1;
            bytes[last] ^= 1;
            fs::write(&path, bytes).unwrap();
        }
        let before = fs::read(&path).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
        wait(&runner, |view| !view.loading && view.error);
        runner.send(Command::Start).unwrap();
        wait(&runner, |view| {
            view.error && !view.running && !view.commands_pending
        });
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
        assert_eq!(fs::read(path).unwrap(), before);
    }
}

#[test]
fn queue_import_and_local_crud_need_no_music_directory_and_never_start_downloads() {
    let temp = Temp::new();
    let mut config = temp.config();
    config.music_directory = None;
    let source = temp.0.join("Legacy");
    let mut queue = Queue::open(&source).unwrap();
    queue
        .enqueue(&[item(318701)], all(), 1, &AtomicBool::new(false))
        .unwrap();
    let original = fs::read(source.join(FILE_NAME)).unwrap();
    drop(queue);
    let calls = Arc::new(AtomicUsize::new(0));
    let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&runner);
    assert!(!runner.view().library_available);
    assert!(!config.queue_directory.exists());
    runner.send(Command::Import(source.clone())).unwrap();
    let imported = wait(&runner, |view| {
        view.jobs.len() == 1 && !view.commands_pending
    });
    let id = imported.jobs[0].id.clone();
    runner.send(Command::Cancel(vec![id.clone()])).unwrap();
    wait(&runner, |view| view.jobs[0].state == State::Canceled);
    runner.send(Command::Retry(vec![id.clone()])).unwrap();
    wait(&runner, |view| view.jobs[0].state == State::Waiting);
    runner.send(Command::Start).unwrap();
    wait(&runner, |view| {
        view.error && !view.running && !view.commands_pending
    });
    assert_eq!(calls.load(Ordering::Acquire), 0);
    runner.send(Command::Cancel(vec![id])).unwrap();
    wait(&runner, |view| view.jobs[0].state == State::Canceled);
    runner.send(Command::ClearFinished).unwrap();
    wait(&runner, |view| {
        view.jobs.is_empty() && !view.commands_pending
    });
    assert_eq!(fs::read(source.join(FILE_NAME)).unwrap(), original);
}

#[test]
fn prepared_lease_preserves_attempt_and_refuses_changed_identity_or_old_owner() {
    let temp = Temp::new();
    let config = temp.config();
    let mut queue = Queue::open(&config.queue_directory).unwrap();
    queue
        .enqueue(&[item(318701)], all(), 1, &AtomicBool::new(false))
        .unwrap();
    let old = queue
        .start_next(2, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    drop(queue);
    let mut queue = Queue::open(&config.queue_directory).unwrap();
    let original = queue.snapshot()[0].clone();
    let mut changed = original.clone();
    changed.title = Some("Changed identity".into());
    assert_eq!(
        queue.resume_prepared(&changed, 3, &AtomicBool::new(false)),
        Err(crate::catalog_queue::Error::Changed)
    );
    let resumed = queue
        .resume_prepared(&original, 3, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(resumed.job().attempts, 1);
    assert!(
        !queue
            .complete(&old, "neon:1", 4, &AtomicBool::new(false))
            .unwrap()
    );
    assert!(
        queue
            .complete(&resumed, "neon:1", 4, &AtomicBool::new(false))
            .unwrap()
    );
}

#[test]
fn canceled_intent_finishes_only_cancel_and_cleanup_across_both_commit_boundaries() {
    for queue_canceled in [false, true] {
        let temp = Temp::new();
        let config = temp.config();
        let (id, _) = seed(&config, 0);
        let store = intent::Store::new(&config.queue_directory);
        let saved = store.load().unwrap().unwrap();
        store.canceled(&saved).unwrap();
        if queue_canceled {
            let mut queue = Queue::open(&config.queue_directory).unwrap();
            queue.cancel(&[&id], 4, &AtomicBool::new(false)).unwrap();
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
        let done = wait(&runner, |view| {
            !view.loading
                && view
                    .jobs
                    .first()
                    .is_some_and(|job| job.state == State::Canceled)
                && view.active.is_none()
        });
        assert!(!done.running);
        assert_eq!(done.jobs[0].attempts, 1);
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
        assert!(!config.queue_directory.join(intent::FILE_NAME).exists());
    }
}

#[test]
fn exact_completed_stage_recovers_but_foreign_and_truncated_stages_stay_untouched() {
    for kind in 0..5 {
        let temp = Temp::new();
        let config = temp.config();
        seed(&config, usize::from(kind == 1));
        let store = intent::Store::new(&config.queue_directory);
        let path = config.queue_directory.join(intent::FILE_NAME);
        let stage = config
            .queue_directory
            .join("catalog-download-prepared.writing");
        let before = fs::read(&path).unwrap();
        match kind {
            0 => fs::rename(&path, &stage).unwrap(),
            1 | 2 => {
                let saved = store.load().unwrap().unwrap();
                if kind == 1 {
                    store.published(&saved, 1).unwrap();
                } else {
                    store.canceled(&saved).unwrap();
                }
                let written = fs::read(&path).unwrap();
                fs::write(&path, &before).unwrap();
                fs::write(&stage, written).unwrap();
            }
            3 => fs::write(&stage, b"PNCDL001 truncated").unwrap(),
            _ => {
                let mut record = store.load().unwrap().unwrap().record;
                record.id = "foreign-job".into();
                let other = config.queue_directory.join("foreign");
                intent::Store::new(&other)
                    .install(record, &AtomicBool::new(false))
                    .unwrap();
                fs::copy(other.join(intent::FILE_NAME), &stage).unwrap();
            }
        }
        let stage_before = fs::read(&stage).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
        let initial = wait(&runner, |view| !view.loading);
        if kind >= 3 {
            assert!(initial.error);
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(fs::read(&stage).unwrap(), stage_before);
            assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
        } else if kind == 2 {
            assert_eq!(initial.jobs[0].state, State::Canceled);
            assert!(!path.exists());
            assert!(!stage.exists());
            assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
        } else {
            assert!(!initial.running);
            assert!(!initial.error);
            assert!(path.exists());
            assert!(!stage.exists());
            runner.send(Command::Start).unwrap();
            wait(&runner, |view| {
                view.jobs[0].state == State::Complete && view.active.is_none()
            });
            assert_eq!(songs(config.music_directory.as_ref().unwrap()), 1);
            assert!(!path.exists());
        }
        assert_eq!(calls.load(Ordering::Acquire), 0);
    }
}

#[test]
fn process_shutdown_drains_fetch_and_next_owner_recovers_waiting_without_auto_start() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let worker_calls = calls.clone();
    let worker: actor::Prepare = Arc::new(move |_, signal, _| {
        worker_calls.fetch_add(1, Ordering::AcqRel);
        while !signal.cancel.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Err("shutdown".into())
    });
    let runner = Runner::spawn_using(config.clone(), worker).unwrap();
    ready(&runner);
    enqueue(&runner, vec![item(318701)]);
    runner.send(Command::Start).unwrap();
    wait(&runner, |view| view.active.is_some());
    drop(runner);
    let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&runner);
    let view = runner.view();
    assert_eq!(view.jobs[0].state, State::Waiting);
    assert_eq!(view.jobs[0].attempts, 1);
    assert!(!view.running);
    assert!(view.active.is_none());
    assert_eq!(calls.load(Ordering::Acquire), 1);
}

#[test]
fn late_music_block_and_external_queue_change_each_prevent_library_publication() {
    for external in [false, true] {
        let temp = Temp::new();
        let config = temp.config();
        let release = Arc::new(AtomicBool::new(false));
        let worker_release = release.clone();
        let worker: actor::Prepare = Arc::new(move |job, signal, _| {
            while !worker_release.load(Ordering::Acquire) && !signal.cancel.load(Ordering::Acquire)
            {
                std::thread::sleep(Duration::from_millis(2));
            }
            snapshot(job, signal)
        });
        let runner = Runner::spawn_using(config.clone(), worker).unwrap();
        ready(&runner);
        enqueue(&runner, vec![item(318701)]);
        runner.send(Command::Start).unwrap();
        let current = wait(&runner, |view| view.active.is_some());
        if external {
            // Simulate a legacy CAS writer that does not participate in the
            // new actor ownership lease. It must be detected before Library.
            let mut legacy = Queue::open(&config.queue_directory).unwrap();
            legacy
                .cancel(&[&current.jobs[0].id], 10, &AtomicBool::new(false))
                .unwrap();
        } else {
            runner.set_blocked(true);
        }
        release.store(true, Ordering::Release);
        if external {
            wait(&runner, |view| {
                view.error
                    && !view.running
                    && view
                        .active
                        .as_ref()
                        .is_some_and(|a| a.stage == Stage::Prepared)
            });
            assert!(config.queue_directory.join(intent::FILE_NAME).exists());
            assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
        } else {
            wait(&runner, |view| {
                view.blocked
                    && view
                        .active
                        .as_ref()
                        .is_some_and(|a| a.stage == Stage::Prepared)
            });
            assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
            runner.set_blocked(false);
            wait(&runner, |view| {
                view.jobs[0].state == State::Complete && view.active.is_none()
            });
            assert_eq!(songs(config.music_directory.as_ref().unwrap()), 1);
        }
    }
}

#[test]
fn cancel_after_unmarked_publication_only_completes_its_receipt() {
    let temp = Temp::new();
    let config = temp.config();
    let (id, before) = seed(&config, 1);
    let calls = Arc::new(AtomicUsize::new(0));
    let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&runner);
    let restored = runner.view();
    assert_eq!(restored.active.as_ref().unwrap().published_id, Some(1));
    let _ = runner.send(Command::Cancel(vec![id.clone()]));
    wait(&runner, |view| !view.commands_pending);
    assert_ne!(runner.view().jobs[0].state, State::Canceled);
    runner.send(Command::Retry(vec![id])).unwrap();
    wait(&runner, |view| {
        view.jobs[0].state == State::Complete && view.active.is_none()
    });
    assert_eq!(calls.load(Ordering::Acquire), 0);
    assert_eq!(
        fs::read(config.music_directory.as_ref().unwrap().join("music.pnlib")).unwrap(),
        before.unwrap()
    );
}

#[test]
#[ignore = "disposable child for the bounded OS ownership test"]
fn process_owner_child() {
    let root =
        PathBuf::from(std::env::var_os("PIANINO_QUEUE_OWNER_CHILD").expect("isolated child root"));
    assert!(root.is_absolute());
    let _owner = owner::Owner::acquire(&root.join("Catalog")).unwrap();
    fs::write(root.join("ready"), b"owned").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !root.join("exit").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Deliberately bypass Drop: the OS, not a cleanup/delete convention,
    // releases the profile lease after an abruptly ended process.
    std::process::exit(0);
}

#[test]
fn operating_system_owner_blocks_other_process_and_recovers_after_abrupt_exit() {
    let temp = Temp::new();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "catalog_download::tests::process_owner_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIANINO_QUEUE_OWNER_CHILD", &temp.0)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !temp.0.join("ready").exists() {
        assert!(Instant::now() < deadline && child.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(owner::Owner::acquire(&temp.0.join("Catalog")).is_err());
    fs::write(temp.0.join("exit"), b"exit").unwrap();
    assert!(child.wait().unwrap().success());
    let _owner = owner::Owner::acquire(&temp.0.join("Catalog")).unwrap();
}

#[test]
fn enqueue_ack_confirms_durable_result_and_survives_unrelated_commands() {
    let temp = Temp::new();
    let config = temp.config();
    let runner =
        Runner::spawn_using(config.clone(), prepare(Arc::new(AtomicUsize::new(0)))).unwrap();
    ready(&runner);
    runner
        .send(Command::Enqueue {
            request: Some(7),
            songs: vec![item(318701)],
            destination: all(),
        })
        .unwrap();
    let immediate = runner.view();
    assert!(
        immediate.commands_pending
            || immediate
                .last_enqueue
                .as_ref()
                .is_some_and(|ack| ack.request == 7)
    );
    let accepted = wait(&runner, |view| {
        view.last_enqueue
            .as_ref()
            .is_some_and(|ack| ack.request == 7)
    });
    assert!(accepted.last_enqueue.as_ref().unwrap().accepted);
    assert_eq!(accepted.jobs.len(), 1);
    let blocker = config
        .queue_directory
        .join(format!("{FILE_NAME}.queue-writing"));
    fs::write(&blocker, b"another writer").unwrap();
    runner
        .send(Command::Enqueue {
            request: Some(8),
            songs: vec![item(318702)],
            destination: all(),
        })
        .unwrap();
    let refused = wait(&runner, |view| {
        view.last_enqueue
            .as_ref()
            .is_some_and(|ack| ack.request == 8)
    });
    assert!(!refused.last_enqueue.as_ref().unwrap().accepted);
    assert_eq!(refused.jobs.len(), 1);
    fs::remove_file(blocker).unwrap();
    runner.send(Command::Reload).unwrap();
    wait(&runner, |view| !view.commands_pending);
    assert_eq!(runner.view().last_enqueue, refused.last_enqueue);
    drop(runner);

    let temp = Temp::new();
    let config = temp.config();
    seed(&config, 0);
    let intent = config.queue_directory.join(intent::FILE_NAME);
    let mut bytes = fs::read(&intent).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(&intent, bytes).unwrap();
    let runner =
        Runner::spawn_using(config.clone(), prepare(Arc::new(AtomicUsize::new(0)))).unwrap();
    ready(&runner);
    let before = fs::read(config.queue_directory.join(FILE_NAME)).unwrap();
    runner
        .send(Command::Enqueue {
            request: Some(9),
            songs: vec![item(318702)],
            destination: all(),
        })
        .unwrap();
    let guarded = wait(&runner, |view| {
        view.last_enqueue
            .as_ref()
            .is_some_and(|ack| ack.request == 9)
    });
    assert!(!guarded.last_enqueue.as_ref().unwrap().accepted);
    assert_eq!(
        fs::read(config.queue_directory.join(FILE_NAME)).unwrap(),
        before
    );
}

#[path = "shutdown_tests.rs"]
mod shutdown;

#[path = "close_tests.rs"]
mod close;

#[path = "shutdown_failure_tests.rs"]
mod shutdown_failures;
