use super::*;
use crate::notes::loading::observation::{self, Stage};
use pianino_midi::project_file::sha256;
use pianino_preview::queue_timing;
use std::{
    fs,
    sync::{
        Mutex,
        atomic::{AtomicU64, AtomicUsize},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Fixture {
    directory: PathBuf,
    files: HashMap<u64, (PathBuf, [u8; 32], u8)>,
    bank: Arc<Bank>,
    bytes: usize,
}

fn vlq(mut value: u32, target: &mut Vec<u8>) {
    let mut bytes = [0_u8; 4];
    let mut at = 3;
    bytes[at] = (value & 127) as u8;
    while value > 127 {
        value >>= 7;
        at -= 1;
        bytes[at] = (value as u8 & 127) | 128;
    }
    target.extend_from_slice(&bytes[at..]);
}

// Original diagnostic SMF: one isolated note plus a bounded text event.
// Metadata makes real file reading observable without a dense musical score.
fn midi(padding: usize, pitch: u8) -> Vec<u8> {
    let mut track = vec![0, 0xff, 1];
    vlq(padding as u32, &mut track);
    track.resize(track.len() + padding, b'x');
    track.extend_from_slice(&[
        0, 0x90, pitch, 100, 0x83, 0x60, 0x80, pitch, 0, 0, 0xff, 0x2f, 0,
    ]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    bytes
}

impl Fixture {
    fn new(padding: usize) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "pianino-queue-source-cancel-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        let large = midi(padding, 60);
        let small = midi(0, 64);
        assert_eq!(pianino_midi::parse(&large).unwrap().notes.len(), 1);
        let bytes = large.len();
        let files = [(1, large, 100), (2, small, 125)]
            .into_iter()
            .map(|(id, bytes, speed)| {
                let path = directory.join(format!("{id}.mid"));
                fs::write(&path, &bytes).unwrap();
                (id, (path, sha256(&bytes), speed))
            })
            .collect();
        Self {
            directory,
            files,
            bank: Arc::new(super::super::tests::bank()),
            bytes,
        }
    }

    fn sources(&self, id: u64) -> Sources {
        Sources {
            bank: self.bank.clone(),
            tone: Tone::Classic,
            files: [(id, self.files[&id].clone())].into(),
            failures: None,
        }
    }

    fn assert_unchanged(&self) {
        for (path, digest, _) in self.files.values() {
            assert_eq!(&sha256(&fs::read(path).unwrap()), digest);
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[derive(Default)]
struct Counts {
    bytes: AtomicUsize,
    decoded: AtomicUsize,
    hashed: AtomicUsize,
}

fn finish<T>(task: &mut Option<Task<T>>) -> Result<T, String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(result) = Task::take(task) {
            return result;
        }
        assert!(Instant::now() < deadline, "queue reader did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn cancel_after_first_read<T: Send + 'static>(
    label: &str,
    fixture: &Fixture,
    drop_handle: bool,
    launch: impl Fn(Sources, u64, &mut Lane<T>) -> Task<T>,
) -> T {
    let counts = Arc::new(Counts::default());
    let observed = counts.clone();
    let (started, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let _first = observation::watch(&fixture.files[&1].0, move |stage| match stage {
        Stage::Read(count) => {
            if observed.bytes.fetch_add(count, Ordering::AcqRel) == 0 {
                started.send(()).unwrap();
                wait.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap();
            }
        }
        Stage::Decoding => {
            observed.decoded.fetch_add(1, Ordering::Relaxed);
        }
        Stage::Hashing => {
            observed.hashed.fetch_add(1, Ordering::Relaxed);
        }
    });
    let admitted = Arc::new(Mutex::new(None));
    let admission = admitted.clone();
    let _next = observation::watch(&fixture.files[&2].0, move |stage| {
        if matches!(stage, Stage::Read(_)) {
            admission.lock().unwrap().get_or_insert_with(Instant::now);
        }
    });
    let mut lane = Lane::new("queue-cancel-regression");
    let mut old = Some(launch(fixture.sources(1), 1, &mut lane));
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    let requested = Instant::now();
    if drop_handle {
        old = None;
    } else {
        old.as_ref().unwrap().cancel();
    }
    // The real persistent lane must finish the obsolete read before it can
    // admit the next explicit request. No extra worker or fake reader exists.
    let mut next = Some(launch(fixture.sources(2), 2, &mut lane));
    release.send(()).unwrap();
    let result = finish(&mut next).unwrap();
    let delivered = requested.elapsed();
    if old.is_some() {
        assert!(finish(&mut old).is_err(), "cancelled result was published");
    }
    let bytes = counts.bytes.load(Ordering::Acquire);
    let decoded = counts.decoded.load(Ordering::Acquire);
    let hashed = counts.hashed.load(Ordering::Acquire);
    let next_read = admitted.lock().unwrap().unwrap().duration_since(requested);
    println!(
        "QUEUE_READ_CANCEL {label} source_bytes={} cancelled_read_bytes={bytes} decode_entries={decoded} hash_entries={hashed} next_read_us={} next_delivered_us={}",
        fixture.bytes,
        next_read.as_micros(),
        delivered.as_micros()
    );
    fixture.assert_unchanged();
    // These are deterministic checkpoint assertions, not a wall-clock gate.
    assert_eq!(bytes, 64 * 1024, "cancelled source kept reading the file");
    assert_eq!(decoded, 0, "cancelled source entered the full decoder");
    assert_eq!(hashed, 0, "cancelled source entered the full checksum");
    result
}

#[test]
fn stopped_pick_releases_the_lane_before_decoding_the_cancelled_source() {
    let fixture = Fixture::new(8 * 1024 * 1024);
    let next = cancel_after_first_read("pick", &fixture, false, |source, id, lane| {
        source.pick(vec![id], lane).unwrap()
    })
    .unwrap();
    assert_eq!((next.id, next.speed, next.skipped), (2, 125, 0));
    assert_eq!(next.song.notes.len(), 1);
    assert_eq!(next.song.notes[0].pitch, 64);
}

#[test]
fn dropped_duration_scan_releases_the_lane_without_publishing_partial_lengths() {
    let fixture = Fixture::new(8 * 1024 * 1024);
    let next = cancel_after_first_read("lengths-drop", &fixture, true, |source, _, lane| {
        source.lengths(lane).unwrap()
    });
    assert_eq!(next.len(), 1);
    assert!(next.get(&2).is_some_and(|length| *length > 0));
}

#[test]
fn successful_source_keeps_the_captured_notes_identity_and_personal_speed() {
    let fixture = Fixture::new(0);
    let cancel = AtomicBool::new(false);
    let track = fixture.sources(2).read(2, &cancel).unwrap();
    let bytes = fs::read(&fixture.files[&2].0).unwrap();
    let project = pianino_midi::Project::open(&bytes).unwrap();
    let timing = queue_timing(project.song(), &fixture.bank, 125, Tone::Classic, &cancel).unwrap();
    assert_eq!(track.song, *project.song());
    assert_eq!((track.id, track.speed, track.skipped), (2, 125, 0));
    assert_eq!(track.frames, timing.source_frames);
    assert_eq!(track.length, timing.playback_frames);
    fixture.assert_unchanged();
}

#[test]
fn cancelled_before_read_never_enters_the_file_reader() {
    let fixture = Fixture::new(0);
    let events = Arc::new(AtomicUsize::new(0));
    let observed = events.clone();
    let _watch = observation::watch(&fixture.files[&1].0, move |_| {
        observed.fetch_add(1, Ordering::Relaxed);
    });
    assert!(fixture.sources(1).read(1, &AtomicBool::new(true)).is_none());
    assert_eq!(events.load(Ordering::Acquire), 0);
    fixture.assert_unchanged();
}

#[test]
fn changed_content_and_strict_reader_errors_cannot_become_a_prepared_track() {
    let fixture = Fixture::new(0);
    let path = &fixture.files[&1].0;
    let original = fs::read(path).unwrap();
    let cancel = AtomicBool::new(false);
    let mut sources = fixture.sources(1);
    fs::write(path, midi(0, 72)).unwrap();
    assert!(
        sources.read(1, &cancel).is_none(),
        "captured digest changed"
    );

    let bad = b"MThd\0\0\0\x06\0";
    fs::write(path, bad).unwrap();
    sources.files.get_mut(&1).unwrap().1 = sha256(bad);
    assert!(sources.read(1, &cancel).is_none());
    let failure = loading::read(path, true, &cancel).err().unwrap();
    assert_ne!(failure, loading::CANCELLED, "real source error was lost");
    assert!(failure.contains("обрывается"), "{failure}");

    fs::write(path, &original).unwrap();
    sources.files.get_mut(&1).unwrap().0 = PathBuf::from("relative.mid");
    assert!(sources.read(1, &cancel).is_none());
    sources.files.get_mut(&1).unwrap().0 = fixture.directory.clone();
    assert!(sources.read(1, &cancel).is_none());
    fixture.assert_unchanged();
}

#[test]
fn pick_skips_only_unavailable_candidates_and_preserves_the_captured_next_id() {
    let fixture = Fixture::new(0);
    let mut sources = fixture.sources(2);
    sources.files.insert(1, fixture.files[&1].clone());
    sources.files.get_mut(&1).unwrap().1 = [0; 32];
    let mut lane = Lane::new("queue-source-refusal");
    let mut task = Some(sources.pick(vec![99, 1, 2], &mut lane).unwrap());
    let track = finish(&mut task).unwrap().unwrap();
    assert_eq!((track.id, track.speed, track.skipped), (2, 125, 2));
    fixture.assert_unchanged();
}

#[test]
fn cancellation_after_one_duration_never_delivers_the_partial_map() {
    let fixture = Fixture::new(0);
    let count = Arc::new(AtomicUsize::new(0));
    let (started, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = Arc::new(Mutex::new(wait));
    let _observed: Vec<_> = fixture
        .files
        .values()
        .map(|(path, _, _)| {
            let count = count.clone();
            let started = started.clone();
            let wait = wait.clone();
            observation::watch(path, move |stage| {
                if matches!(stage, Stage::Read(_)) && count.fetch_add(1, Ordering::AcqRel) == 1 {
                    started.send(()).unwrap();
                    wait.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(10))
                        .unwrap();
                }
            })
        })
        .collect();
    let sources = Sources {
        bank: fixture.bank.clone(),
        tone: Tone::Classic,
        files: fixture.files.clone(),
        failures: None,
    };
    let mut lane = Lane::new("queue-lengths-partial-refusal");
    let mut task = Some(sources.lengths(&mut lane).unwrap());
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    task.as_ref().unwrap().cancel();
    release.send(()).unwrap();
    assert!(finish(&mut task).is_err());
    fixture.assert_unchanged();
}

#[test]
fn cancellation_during_failed_decode_retains_the_real_fault_after_receiver_is_gone() {
    let fixture = Fixture::new(0);
    fs::write(&fixture.files[&1].0, b"Malformed local queue fixture").unwrap();
    let (entered, ready) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    let waiting = Mutex::new(waiting);
    let _watch = observation::watch(&fixture.files[&1].0, move |stage| {
        if matches!(stage, Stage::Decoding) {
            entered.send(()).unwrap();
            waiting
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    });
    let mut deck = super::super::Deck::new(None);
    let source = fixture
        .sources(1)
        .tracked(37, deck.ownership.reader_failures.clone());
    deck.loading = Some(source.pick(vec![1], &mut deck.play_lane).unwrap());
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    deck.halt();
    assert!(deck.play_lane.busy());
    assert!(deck.loading.is_none());
    release.send(()).unwrap();
    deck.play_lane.finish_shutdown();
    deck.reap(false);
    assert_eq!(deck.ownership.failures.len(), 1);
    assert_eq!(deck.ownership.failures[0].generation, 37);
    assert_eq!(deck.ownership.failures[0].kind, FailureKind::Read);
    assert!(!deck.ownership.failures[0].message.is_empty());
    assert_eq!(deck.ownership.starts, 0);
}

#[test]
fn cancelled_source_is_neutral_and_changed_identity_keeps_its_verification_stage() {
    let fixture = Fixture::new(0);
    let mut deck = super::super::Deck::new(None);
    let mut source = fixture
        .sources(1)
        .tracked(41, deck.ownership.reader_failures.clone());
    assert!(source.read(1, &AtomicBool::new(true)).is_none());
    deck.reap(false);
    assert!(deck.ownership.failures.is_empty());
    source.files.get_mut(&1).unwrap().1 = [0; 32];
    assert!(source.read(1, &AtomicBool::new(false)).is_none());
    deck.reap(false);
    assert_eq!(deck.ownership.failures.len(), 1);
    assert_eq!(deck.ownership.failures[0].generation, 41);
    assert_eq!(deck.ownership.failures[0].kind, FailureKind::Verification);
    fixture.assert_unchanged();
}
