//! Provider integration on tiny, deterministic sources. No network or player.
use super::*;
use crate::{catalog::SourceId, catalog_queue::Queues};

const FINAL_URL: &str = "https://virtualpiano.net/music-sheet/fixture-vp-two/";
const HTML: &[u8] =
    include_bytes!("../catalog_virtual_fetch/fixtures/virtual-piano-fixture-vp-two.html");

fn vp(url: &str) -> NewJob {
    NewJob {
        url: url.into(),
        title: "Captured Virtual Piano title".into(),
    }
}

fn virtual_snapshot(job: &Job, signal: &Signal) -> Result<Arc<[u8]>, String> {
    let material =
        crate::catalog_virtual_fetch::parse(HTML.into(), &job.url, FINAL_URL, &signal.cancel)?;
    crate::catalog_project::prepare_virtual_piano(&material, &signal.cancel)
        .map(|prepared| prepared.snapshot.into())
}

#[test]
fn both_providers_share_one_owner_and_follow_captured_fifo_without_autostart() {
    let temp = Temp::new();
    let config = temp.config();
    let mut queue = Queues::open(&config.queue_directory).unwrap();
    for (time, song) in [(1, item(318701)), (2, vp(FINAL_URL)), (3, item(318702))] {
        queue
            .enqueue(&[song], all(), time, &AtomicBool::new(false))
            .unwrap();
    }
    let expected: Vec<_> = queue.snapshot().iter().map(|job| job.url.clone()).collect();
    assert_eq!(
        expected,
        [item(318701).url, FINAL_URL.into(), item(318702).url]
    );
    drop(queue);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let running = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let workers = running.clone();
    let worker: actor::Prepare = Arc::new(move |job, signal, _| {
        assert_eq!(workers.fetch_add(1, Ordering::AcqRel), 0);
        observed.lock().unwrap().push(job.url.clone());
        let result = match provider(&job.url)? {
            SourceId::OnlineSequencer => snapshot(job, signal),
            SourceId::VirtualPiano => virtual_snapshot(job, signal),
            _ => unreachable!(),
        };
        assert_eq!(workers.fetch_sub(1, Ordering::AcqRel), 1);
        result
    });
    let runner = Runner::spawn_using(config.clone(), worker).unwrap();
    ready(&runner);
    assert!(!runner.view().running);
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(songs(config.music_directory.as_ref().unwrap()), 0);
    runner.send(Command::Start).unwrap();
    wait(&runner, |view| {
        view.active.is_none() && view.jobs.iter().all(|job| job.state == State::Complete)
    });
    assert_eq!(*calls.lock().unwrap(), expected);
    assert_eq!(running.load(Ordering::Acquire), 0);
    let library = Library::open(config.music_directory.clone().unwrap()).unwrap();
    assert_eq!(library.songs().len(), 3);
    let mut providers = Vec::new();
    for song in library.songs() {
        let bytes = fs::read(&song.path).unwrap();
        let (loaded, _, _) = pianino_midi::project_file::decode_layers(&bytes).unwrap();
        let original = crate::catalog_project::original(&loaded.project)
            .unwrap()
            .unwrap();
        if original.provider == SourceId::VirtualPiano {
            assert_eq!(original.bytes.as_ref(), HTML);
            assert_eq!(original.url, FINAL_URL);
        }
        providers.push(original.provider);
    }
    assert_eq!(
        providers
            .iter()
            .filter(|p| **p == SourceId::VirtualPiano)
            .count(),
        1
    );
    assert_eq!(
        providers
            .iter()
            .filter(|p| **p == SourceId::OnlineSequencer)
            .count(),
        2
    );
}

#[test]
fn redirected_long_vp_intent_recovers_at_four_publication_boundaries_without_refetch() {
    for boundary in 0..4 {
        let temp = Temp::new();
        let config = temp.config();
        let cancel = AtomicBool::new(false);
        // A legacy OS queue remains readable and byte-identical throughout VP recovery.
        let mut legacy = Queue::open(&config.queue_directory).unwrap();
        legacy.enqueue(&[item(318701)], all(), 1, &cancel).unwrap();
        let sentinel = legacy.snapshot()[0].id.clone();
        legacy.cancel(&[&sentinel], 2, &cancel).unwrap();
        let os_path = config.queue_directory.join(FILE_NAME);
        let os_bytes = fs::read(&os_path).unwrap();
        drop(legacy);

        let requested = format!(
            "https://virtualpiano.net/music-sheet/fixture-{}/",
            "a".repeat(180)
        );
        let mut queue = Queue::open_virtual(&config.queue_directory).unwrap();
        queue.enqueue(&[vp(&requested)], all(), 3, &cancel).unwrap();
        let lease = queue.start_next(4, &cancel).unwrap().unwrap();
        let id = lease.job().id.clone();
        let signal = Signal {
            id: id.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            stage: Arc::new(AtomicUsize::new(0)),
        };
        let image = virtual_snapshot(lease.job(), &signal).unwrap();
        let music = config.music_directory.as_ref().unwrap();
        let record = intent::Record::new(
            lease.job(),
            None,
            actor::path_key(music).unwrap(),
            image.clone(),
        );
        let store = intent::Store::new(&config.queue_directory);
        let mut saved = store.install(record, &cancel).unwrap();
        assert!(
            fs::read(config.queue_directory.join(intent::FILE_NAME))
                .unwrap()
                .starts_with(b"PNCDL002")
        );
        let mut index_before = None;
        if boundary >= 1 {
            let mut library = Library::open(music.clone()).unwrap();
            let entry = library
                .save_snapshot(&image, saved.record.title(), None, None)
                .unwrap();
            index_before = Some(fs::read(music.join("music.pnlib")).unwrap());
            if boundary >= 2 {
                saved = store.published(&saved, entry).unwrap();
            }
            if boundary >= 3 {
                queue
                    .complete(&lease, &format!("neon:{entry}"), 5, &cancel)
                    .unwrap();
            }
        }
        assert_eq!(saved.record.url, requested);
        drop(queue);
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let worker: actor::Prepare = Arc::new(move |_, _, _| {
            observed.fetch_add(1, Ordering::AcqRel);
            Err("recovery must use the durable image".into())
        });
        let runner = Runner::spawn_using(config.clone(), worker).unwrap();
        ready(&runner);
        assert!(!runner.view().running);
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert_eq!(songs(music), usize::from(boundary >= 1));
        if boundary < 3 {
            runner.send(Command::Start).unwrap();
        }
        let done = wait(&runner, |view| {
            view.active.is_none()
                && view
                    .jobs
                    .iter()
                    .any(|job| job.id == id && job.state == State::Complete)
        });
        let job = done.jobs.iter().find(|job| job.id == id).unwrap();
        assert_eq!(job.url, requested);
        assert_eq!(job.attempts, 1);
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert_eq!(fs::read(&os_path).unwrap(), os_bytes);
        let library = Library::open(music.clone()).unwrap();
        assert_eq!(library.songs().len(), 1);
        assert_eq!(fs::read(&library.songs()[0].path).unwrap(), image.as_ref());
        if let Some(before) = index_before {
            assert_eq!(fs::read(music.join("music.pnlib")).unwrap(), before);
        }
        assert!(!config.queue_directory.join(intent::FILE_NAME).exists());
    }
}

#[test]
fn mixed_or_noncanonical_enqueue_is_rejected_before_any_store_mutation() {
    let temp = Temp::new();
    let config = temp.config();
    let calls = Arc::new(AtomicUsize::new(0));
    let runner = Runner::spawn_using(config.clone(), prepare(calls.clone())).unwrap();
    ready(&runner);
    for batch in [
        vec![item(318701), vp(FINAL_URL)],
        vec![vp(
            "https://virtualpiano.net/music-sheet/fixture-vp-two/?changed=1",
        )],
        vec![vp("https://other.example/music-sheet/fixture-vp-two/")],
    ] {
        assert!(
            runner
                .send(Command::Enqueue {
                    request: Some(1),
                    songs: batch,
                    destination: all(),
                })
                .is_err()
        );
        assert!(runner.view().jobs.is_empty());
        assert!(!config.queue_directory.exists());
        assert_eq!(calls.load(Ordering::Acquire), 0);
    }
}
