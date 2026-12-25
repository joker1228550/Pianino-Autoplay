//! The actual queue store, separate child workers and a deterministic
//! stand-in for slow inference. The full Windows reference test separately
//! runs the pinned model and compares the musical result byte for byte.
use super::*;
#[path = "recognition_dettato_tests.rs"]
mod dettato_recovery;
#[path = "recognition_result_tests.rs"]
mod dual_result;
#[path = "recognition_options_tests.rs"]
mod explicit_options;
use std::{
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering as AtomicOrdering},
    thread,
};

pub(super) const ID: &str = "00000000000000000000000000000088";
const OTHER: &str = "00000000000000000000000000000089";
const WORKER: &str = "plan::recognition_queue::tests::worker";

pub(super) struct Fixture {
    pub(super) root: PathBuf,
    pub(super) queue: PathBuf,
    pub(super) wav: PathBuf,
    pub(super) bytes: Vec<u8>,
}
impl Fixture {
    pub(super) fn new() -> Self {
        Self::with_samples(2205)
    }

    fn with_samples(samples: usize) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-recognition-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, AtomicOrdering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let queue = root.join("Queue");
        init(&queue).unwrap();
        let wav = root.join("Музыка.wav");
        let mut bytes = b"RIFF".to_vec();
        let pcm_bytes = (samples * 2) as u32;
        bytes.extend((36u32 + pcm_bytes).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(22050u32.to_le_bytes());
        bytes.extend(44100u32.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(pcm_bytes.to_le_bytes());
        bytes.resize(44 + pcm_bytes as usize, 0);
        fs::write(&wav, &bytes).unwrap();
        add(&queue, ID, &wav, &hex(&sha256(&bytes))).unwrap();
        Self {
            root,
            queue,
            wav,
            bytes,
        }
    }

    fn phase(&self, n: u32) -> Phase {
        let q = Queue::open(&self.queue).unwrap();
        let j = q.job(ID).unwrap();
        Attempt::open(&j, n).unwrap().status().unwrap()
    }

    fn attempt(&self, n: u32) -> PathBuf {
        self.queue
            .join("jobs")
            .join(ID)
            .join("attempts")
            .join(attempt_name(n))
    }

    fn child(&self, n: u32) -> Worker {
        self.child_at(&self.queue, WORKER, n)
    }

    fn child_at(&self, queue: &Path, worker_name: &str, n: u32) -> Worker {
        let ready = self.root.join(format!("worker-ready-{n}"));
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", worker_name, "--ignored", "--nocapture"])
            .env("PN_QUEUE_TEST_ROOT", queue)
            .env("PN_QUEUE_TEST_ATTEMPT", n.to_string())
            .env("PN_QUEUE_TEST_READY", &ready)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut worker = Worker(child);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.is_file() {
            assert!(
                worker.0.try_wait().unwrap().is_none(),
                "Worker failed before start"
            );
            assert!(Instant::now() < deadline, "Worker did not acquire lease");
            thread::sleep(Duration::from_millis(10));
        }
        worker
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn recognized() -> Analysis {
    let notes = [pianino_recognition::Note {
        start: 0.0,
        end: 0.05,
        pitch: 60,
        velocity: 70,
    }];
    Analysis::Notes {
        samples: 2205,
        notes: 1,
        midi: writer::basic(&notes, 0.1).unwrap(),
    }
}

#[test]
fn selected_job_preserves_whole_source_and_rederives_exact_pcm_after_reopen() {
    let mut f = Fixture::with_samples(3 * 22050);
    for (i, frame) in f.bytes[44..].chunks_exact_mut(2).enumerate() {
        frame.copy_from_slice(&((i % 20001) as i16).to_le_bytes());
    }
    fs::write(&f.wav, &f.bytes).unwrap();
    let request = Selection {
        start_us: 1_000_000,
        end_us: Some(2_000_000),
    };
    let planned = range_plan(&Queue::open(&f.queue).unwrap(), &f.wav, request).unwrap();
    let expected = planned.prepared.bytes.clone();
    assert_eq!(&expected[44..], &f.bytes[44 + 22050 * 2..44 + 44100 * 2]);
    assert!(!f.queue.join("jobs").join(OTHER).exists());
    add_range(&f.queue, OTHER, &f.wav, &hex(&planned.digest), request).unwrap();
    let job = Queue::open(&f.queue).unwrap().job(OTHER).unwrap();
    assert!(
        job.spec
            .encode()
            .starts_with(b"PIANINO-RECOGNITION-JOB-2\n")
    );
    assert_eq!(job.input().unwrap(), expected);
    let mut verified = job.verified_input().unwrap();
    let mut actual = Vec::new();
    verified.read_to_end(&mut actual).unwrap();
    drop(verified);
    assert_eq!(actual, expected);
    assert_eq!(fs::read(job.path.join("source.wav")).unwrap(), f.bytes);
    assert_eq!(job.generations().unwrap(), 1);
    assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Queued);
    fs::remove_file(&f.wav).unwrap();
    assert_eq!(
        Queue::open(&f.queue)
            .unwrap()
            .job(OTHER)
            .unwrap()
            .input()
            .unwrap(),
        expected
    );
    let original = job.path.join("source.wav");
    let mut changed = fs::read(&original).unwrap();
    changed[44] ^= 1;
    fs::write(&original, changed).unwrap();
    assert!(job.input().is_err());
    assert!(job.verified_input().is_err());
    fs::write(&original, &f.bytes).unwrap();
    let input = job.path.join("input.wav");
    let mut changed = fs::read(&input).unwrap();
    changed[44] ^= 1;
    fs::write(input, changed).unwrap();
    assert!(job.input().is_err());
    assert!(job.verified_input().is_err());
}

#[test]
fn queued_cancel_interrupts_preparation_and_stale_attempt_never_loads() {
    let f = Fixture::new();
    let result = run_context_with(
        &f.queue,
        ID,
        1,
        EngineKind::BasicPitch,
        |_, stop| {
            cancel(&f.queue, ID, 1)?;
            let deadline = Instant::now() + Duration::from_secs(2);
            while !stop.load(Ordering::Acquire) {
                assert!(
                    Instant::now() < deadline,
                    "preparation stop was not observed"
                );
                thread::sleep(Duration::from_millis(1));
            }
            Err::<(), String>("cancelled preparation".into())
        },
        |_, _, _, _| panic!("a cancelled preparation reached inference"),
    );
    assert!(matches!(result, Ok(Phase::Cancelled)));
    assert_eq!(f.phase(1), Phase::Cancelled);
    assert!(!f.attempt(1).join("started.manifest").exists());
    assert!(!f.attempt(1).join("transcription.mid").exists());
    assert!(
        run_context_with(
            &f.queue,
            ID,
            1,
            EngineKind::BasicPitch,
            |_, _| panic!("stale attempt read its source"),
            |_, _: &mut (), _, _| panic!("stale attempt started"),
        )
        .is_err()
    );
}

#[test]
fn selected_plan_binds_source_and_range_before_any_directory_is_created() {
    let f = Fixture::with_samples(3 * 22050);
    let request = Selection {
        start_us: 1_000_000,
        end_us: Some(2_000_000),
    };
    let planned = range_plan(&Queue::open(&f.queue).unwrap(), &f.wav, request).unwrap();
    let changed = Selection {
        start_us: 500_000,
        end_us: Some(1_500_000),
    };
    // Silence yields equal selected PCM; the different origin still revokes
    // approval instead of being accepted solely by the prepared WAV digest.
    let alternative = range_plan(&Queue::open(&f.queue).unwrap(), &f.wav, changed).unwrap();
    assert_eq!(planned.prepared.bytes, alternative.prepared.bytes);
    assert_ne!(planned.digest, alternative.digest);
    assert!(add_range(&f.queue, OTHER, &f.wav, &hex(&planned.digest), changed).is_err());
    assert!(!f.queue.join("jobs").join(OTHER).exists());
    let mut original = f.bytes.clone();
    original[44] ^= 1;
    fs::write(&f.wav, original).unwrap();
    assert!(add_range(&f.queue, OTHER, &f.wav, &hex(&planned.digest), request).is_err());
    assert!(!f.queue.join("jobs").join(OTHER).exists());
    let before = Queue::open(&f.queue)
        .unwrap()
        .job(ID)
        .unwrap()
        .spec
        .encode();
    assert!(before.starts_with(b"PIANINO-RECOGNITION-JOB-1\n"));
    assert_eq!(Spec::decode(&before, ID).unwrap().encode(), before);
    assert_eq!(
        Queue::open(&f.queue)
            .unwrap()
            .job(ID)
            .unwrap()
            .input()
            .unwrap(),
        f.bytes
    );
}

#[test]
#[ignore]
fn worker() {
    let root = PathBuf::from(std::env::var_os("PN_QUEUE_TEST_ROOT").unwrap());
    let n = std::env::var("PN_QUEUE_TEST_ATTEMPT")
        .unwrap()
        .parse()
        .unwrap();
    let signal = PathBuf::from(std::env::var_os("PN_QUEUE_TEST_READY").unwrap());
    let phase = run_with(&root, ID, n, |_, stop| {
        fs::write(signal, b"started").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        if stop.load(Ordering::Acquire) {
            Analysis::Cancelled
        } else {
            Analysis::Failed
        }
    })
    .unwrap();
    assert_eq!(phase, Phase::Cancelled);
}

#[test]
fn queue_rejects_changed_input_duplicate_and_stale_attempt_without_starting() {
    let f = Fixture::new();
    let digest = hex(&sha256(&f.bytes));
    assert!(add(&f.queue, OTHER, &f.wav, &digest).is_err());
    assert!(add(&f.queue, OTHER, &f.wav, &"0".repeat(64)).is_err());
    assert!(add(&f.queue, "../escape", &f.wav, &digest).is_err());
    assert!(run_with(&f.queue, ID, 2, |_, _| panic!("stale worker")).is_err());
    let copied = f.queue.join("jobs").join(ID).join("input.wav");
    let mut bad = f.bytes.clone();
    bad[44] = 1;
    fs::write(&copied, bad).unwrap();
    assert!(run_with(&f.queue, ID, 1, |_, _| panic!("tampered worker")).is_err());
    assert_eq!(f.phase(1), Phase::Queued);
    fs::write(copied, &f.bytes).unwrap();
    cancel(&f.queue, ID, 1).unwrap();
    assert_eq!(f.phase(1), Phase::Cancelled);
    assert!(run_with(&f.queue, ID, 1, |_, _| panic!("cancelled worker")).is_err());
    retry(&f.queue, ID, 1).unwrap();
    assert_eq!(f.phase(2), Phase::Queued);
    assert!(retry(&f.queue, ID, 1).is_err());
    assert_eq!(fs::read(&f.wav).unwrap(), f.bytes);
}

#[test]
fn result_is_exact_and_ready_never_reuses_or_overwrites_attempt() {
    let f = Fixture::new();
    // Source may disappear after the exact immutable input snapshot exists.
    fs::remove_file(&f.wav).unwrap();
    let phase = run_with(&f.queue, ID, 1, |bytes, stop| {
        assert_eq!(bytes, f.bytes);
        assert!(!stop.load(Ordering::Acquire));
        recognized()
    })
    .unwrap();
    assert_eq!(phase, Phase::Ready);
    check_result(&f.queue, ID, 1).unwrap();
    let midi = f.attempt(1).join("transcription.mid");
    let expected = fs::read(&midi).unwrap();
    assert_eq!(pianino_midi::parse(&expected).unwrap().notes.len(), 1);
    assert!(retry(&f.queue, ID, 1).is_err());
    assert!(cancel(&f.queue, ID, 1).is_err());
    assert!(run_with(&f.queue, ID, 1, |_, _| panic!("ready worker")).is_err());
    let mut altered = expected.clone();
    altered[0] ^= 1;
    fs::write(&midi, altered).unwrap();
    assert!(check_result(&f.queue, ID, 1).is_err());
    fs::write(&midi, &expected).unwrap();
    check_result(&f.queue, ID, 1).unwrap();
    assert_eq!(fs::read(&midi).unwrap(), expected);
    let out = f.root.join("Export");
    assert!(result_export::export(&f.queue, ID, 1, &"0".repeat(64), &out, None).is_err());
    assert!(!out.exists());
    let digest = hex(&sha256(&expected));
    result_export::export(&f.queue, ID, 1, &digest, &out, None).unwrap();
    let receipt = hex(&sha256(
        &fs::read(out.join("recognition-result.manifest")).unwrap(),
    ));
    assert_eq!(fs::read(out.join("transcription.mid")).unwrap(), expected);
    assert!(!out.join("input.wav").exists());
    assert!(result_export::export(&f.queue, ID, 1, &digest, &out, None).is_err());
    fs::rename(&f.queue, f.root.join("Offline")).unwrap();
    result_export::check(&out, &receipt).unwrap();
    fs::write(out.join("transcription.mid"), b"damaged").unwrap();
    assert!(result_export::check(&out, &receipt).is_err());
}

#[test]
fn real_second_process_cancel_and_forced_exit_recover_only_by_explicit_request() {
    let f = Fixture::new();
    let mut first = f.child(1);
    assert_eq!(f.phase(1), Phase::Running);
    assert!(recover(&f.queue, ID, 1).is_err());
    assert!(retry(&f.queue, ID, 1).is_err());
    assert!(run_with(&f.queue, ID, 1, |_, _| panic!("second worker")).is_err());
    cancel(&f.queue, ID, 1).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = first.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(f.phase(1), Phase::Cancelled);
    assert!(!f.attempt(1).join("transcription.mid").exists());
    retry(&f.queue, ID, 1).unwrap();
    let mut second = f.child(2);
    second.0.kill().unwrap();
    second.0.wait().unwrap();
    assert_eq!(f.phase(2), Phase::Running);
    assert!(retry(&f.queue, ID, 2).is_err());
    recover(&f.queue, ID, 2).unwrap();
    assert_eq!(f.phase(2), Phase::Interrupted);
    retry(&f.queue, ID, 2).unwrap();
    assert_eq!(f.phase(3), Phase::Queued);
    assert_eq!(
        run_with(&f.queue, ID, 3, |_, _| Analysis::Empty { samples: 2205 }).unwrap(),
        Phase::NoNotes
    );
    assert!(!f.attempt(3).join("transcription.mid").exists());
}

#[test]
fn studio_result_is_exact_reusable_and_never_replaces_damaged_or_stale_data() {
    let f = Fixture::new();
    assert!(result_export::stage(&f.queue, ID, 1, &"0".repeat(64), None).is_err());
    assert!(!f.queue.join("studio-results").exists());
    run_with(&f.queue, ID, 1, |_, _| recognized()).unwrap();
    let midi = fs::read(f.attempt(1).join("transcription.mid")).unwrap();
    let hash = hex(&sha256(&midi));
    for (id, n, expected) in [
        (OTHER, 1, hash.clone()),
        (ID, 2, hash.clone()),
        (ID, 1, "0".repeat(64)),
    ] {
        assert!(result_export::stage(&f.queue, id, n, &expected, None).is_err());
    }
    assert!(!f.queue.join("studio-results").exists());
    let terminal = fs::read(f.attempt(1).join("outcome.manifest")).unwrap();
    result_export::stage(&f.queue, ID, 1, &hash, None).unwrap();
    let out = f
        .queue
        .join("studio-results")
        .join(format!("{ID}-1-{hash}"));
    let receipt = fs::read(out.join("recognition-result.manifest")).unwrap();
    let timestamp = fs::metadata(out.join("transcription.mid"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(fs::read(out.join("transcription.mid")).unwrap(), midi);
    assert_eq!(fs::read_dir(&out).unwrap().count(), 3);
    assert!(!out.join("input.wav").exists());
    let projects = f
        .queue
        .join("studio-projects")
        .join(format!("{ID}-1-{hash}"));
    let first = projects.join("open-00000001");
    assert_eq!(fs::read(first.join("transcription.mid")).unwrap(), midi);
    fs::write(first.join("transcription.pianino"), b"preserved user edits").unwrap();
    result_export::stage(&f.queue, ID, 1, &hash, None).unwrap();
    let second = projects.join("open-00000002");
    assert_eq!(fs::read(second.join("transcription.mid")).unwrap(), midi);
    assert!(!second.join("transcription.pianino").exists());
    assert_eq!(
        fs::read(first.join("transcription.pianino")).unwrap(),
        b"preserved user edits"
    );
    assert_eq!(
        fs::metadata(out.join("transcription.mid"))
            .unwrap()
            .modified()
            .unwrap(),
        timestamp
    );
    assert_eq!(
        fs::read(out.join("recognition-result.manifest")).unwrap(),
        receipt
    );
    fs::write(out.join("transcription.mid"), b"damaged").unwrap();
    assert!(result_export::stage(&f.queue, ID, 1, &hash, None).is_err());
    assert!(!projects.join("open-00000003").exists());
    assert_eq!(fs::read(out.join("transcription.mid")).unwrap(), b"damaged");
    assert_eq!(
        fs::read(f.attempt(1).join("outcome.manifest")).unwrap(),
        terminal
    );
    assert_eq!(
        fs::read(f.attempt(1).join("transcription.mid")).unwrap(),
        midi
    );
    assert_eq!(f.phase(1), Phase::Ready);
}

#[test]
fn interrupted_publication_and_failed_model_keep_old_attempts() {
    let f = Fixture::new();
    // Simulate an ordinary process interruption after a short write.
    {
        let q = Queue::open(&f.queue).unwrap();
        let j = q.job(ID).unwrap();
        let a = j.current(1).unwrap();
        a.mark("started").unwrap();
    }
    let pending = f.attempt(1).join("outcome.manifest.pending");
    fs::write(&pending, b"partial terminal").unwrap();
    recover(&f.queue, ID, 1).unwrap();
    assert_eq!(fs::read(&pending).unwrap(), b"partial terminal");
    assert_eq!(f.phase(1), Phase::Interrupted);
    retry(&f.queue, ID, 1).unwrap();
    assert_eq!(
        run_with(&f.queue, ID, 2, |bytes, stop| infer(
            &f.root.join("absent.onnx"),
            bytes,
            stop
        ))
        .unwrap(),
        Phase::Failed
    );
    retry(&f.queue, ID, 2).unwrap();
    assert_eq!(f.phase(3), Phase::Queued);
    assert_eq!(f.phase(1), Phase::Interrupted);
    assert_eq!(f.phase(2), Phase::Failed);
}

#[test]
fn worker_waits_for_the_cancellation_writers_short_lease() {
    let f = Fixture::new();
    let mut worker = f.child(1);
    let queue = Queue::open(&f.queue).unwrap();
    let job = queue.job(ID).unwrap();
    let attempt = job.current(1).unwrap();
    {
        let _lease = attempt.lock().unwrap();
        attempt.mark("cancel").unwrap();
        // Keep the cancelling process's lease after publishing. The worker
        // can see the cancellation before the writer returns from commit.
        thread::sleep(Duration::from_millis(250));
        assert!(worker.0.try_wait().unwrap().is_none());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = worker.0.try_wait().unwrap() {
            assert!(status.success(), "Cancellation commit failed: {status}");
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(f.phase(1), Phase::Cancelled);
    assert!(!f.attempt(1).join("transcription.mid").exists());
}

#[test]
fn native_checkpoint_store_preserves_pending_and_refuses_corruption() {
    use pianino_recognition::{
        Activations, HOP,
        checkpoint::{Identity, Windows},
    };
    let f = Fixture::with_samples(HOP + 1);
    let q = Queue::open(&f.queue).unwrap();
    let _lease = q.lock().unwrap();
    let job = q.job(ID).unwrap();
    let stop = AtomicBool::new(false);
    let pcm = audio::read_wav_bytes(&job.input().unwrap(), &stop).unwrap();
    let identity = || Identity::new(job.hash, job.spec.input, &pcm, &stop).unwrap();
    let mut cache = recognition_checkpoint::Store::open(&job, 1, false, identity()).unwrap();
    let cancelled = AtomicBool::new(true);
    assert!(matches!(
        cache.validate_all(&cancelled),
        Err(error) if error == CANCELLED
    ));
    let map = |n| Activations {
        notes: vec![[0.25; 88]; n],
        onsets: vec![[0.5; 88]; n],
    };
    assert!(cache.read(0).unwrap().is_none());
    cache.save(0, &map(142)).unwrap();
    assert_eq!(cache.completed(), 1);
    assert_eq!(cache.total(), 2);
    let dir = job.path.join("basic-pitch-checkpoints");
    let pending = dir.join("window-000001-attempt-00000001.pending");
    fs::write(&pending, b"partial").unwrap();
    let first = fs::read(dir.join("window-000000.pchk")).unwrap();
    drop(cache);
    assert!(recognition_checkpoint::Store::open(&job, 2, false, identity()).is_err());
    let mut cache = recognition_checkpoint::Store::open(&job, 2, true, identity()).unwrap();
    cache.validate_all(&stop).unwrap();
    assert_eq!(cache.read(0).unwrap().unwrap().notes, map(142).notes);
    assert!(cache.read(1).unwrap().is_none());
    let bytes = cache.bytes();
    let current_pending = dir.join("window-000001-attempt-00000002.pending");
    let next = dir.join("window-000001.pchk");
    for index in [0, 1] {
        assert!(matches!(
            cache.read_cancellable(index, &cancelled),
            Err(error) if error == CANCELLED
        ));
    }
    assert!(matches!(
        cache.save_cancellable(1, &map(1), &cancelled),
        Err(error) if error == CANCELLED
    ));
    assert_eq!(cache.completed(), 1);
    assert_eq!(cache.bytes(), bytes);
    assert!(!current_pending.exists() && !next.exists());
    assert_eq!(fs::read(&pending).unwrap(), b"partial");
    assert_eq!(fs::read(dir.join("window-000000.pchk")).unwrap(), first);
    cache.save_cancellable(1, &map(1), &stop).unwrap();
    assert_eq!(cache.completed(), 2);
    assert_eq!(fs::read(&pending).unwrap(), b"partial");
    assert_eq!(fs::read(dir.join("window-000000.pchk")).unwrap(), first);
    assert!(cache.save(0, &map(142)).is_err());
    let file = dir.join("window-000001.pchk");
    let mut bad = fs::read(&file).unwrap();
    *bad.last_mut().unwrap() ^= 1;
    fs::write(&file, &bad).unwrap();
    drop(cache);
    let mut cache = recognition_checkpoint::Store::open(&job, 3, true, identity()).unwrap();
    assert!(cache.validate_all(&stop).is_err());
    assert!(cache.read(1).is_err());
    assert_eq!(fs::read(&file).unwrap(), bad);
    assert!(
        recognition_checkpoint::Store::open(
            &job,
            3,
            true,
            Identity::new(job.hash, [9; 32], &pcm, &stop).unwrap()
        )
        .is_err()
    );
}

#[test]
fn basic_checkpoint_rejects_wrong_engine_attempt_and_inspection_write_without_mutation() {
    use pianino_recognition::{
        Activations, HOP,
        checkpoint::{Identity, Windows},
    };
    let f = Fixture::with_samples(HOP + 1);
    let q = Queue::open(&f.queue).unwrap();
    let _lease = q.lock().unwrap();
    let job = q.job(ID).unwrap();
    let stop = AtomicBool::new(false);
    let pcm = audio::read_wav_bytes(&job.input().unwrap(), &stop).unwrap();
    let identity = || Identity::new(job.hash, job.spec.input, &pcm, &stop).unwrap();
    let dir = job.path.join("basic-pitch-checkpoints");
    for attempt in [0, MAX_ATTEMPTS + 1, MAX_ATTEMPTS + 2, u32::MAX] {
        assert!(recognition_checkpoint::Store::open(&job, attempt, false, identity()).is_err());
        assert!(!dir.exists());
    }
    let mut cache = recognition_checkpoint::Store::open(&job, 1, false, identity()).unwrap();
    let map = |frames| Activations {
        notes: vec![[0.25; 88]; frames],
        onsets: vec![[0.5; 88]; frames],
    };
    let manifest_path = dir.join("basic-pitch-checkpoints.manifest");
    let manifest = fs::read(&manifest_path).unwrap();
    fs::write(&manifest_path, b"changed empty cache").unwrap();
    assert!(cache.validate_all(&stop).is_err());
    assert_eq!(fs::read(&manifest_path).unwrap(), b"changed empty cache");
    fs::write(&manifest_path, manifest).unwrap();
    cache.save(0, &map(142)).unwrap();
    drop(cache);
    let first = fs::read(dir.join("window-000000.pchk")).unwrap();
    let mut inspect =
        recognition_checkpoint::Store::open(&job, MAX_ATTEMPTS + 1, true, identity()).unwrap();
    inspect.validate_all(&stop).unwrap();
    assert!(inspect.save(1, &map(1)).is_err());
    assert_eq!(inspect.completed(), 1);
    assert_eq!(fs::read(dir.join("window-000000.pchk")).unwrap(), first);
    assert!(!dir.join("window-000001.pchk").exists());
    assert!(!dir.join("window-000001-attempt-00000065.pending").exists());

    let other = f.root.join("DettatoQueue");
    init_kind(&other, EngineKind::Dettato).unwrap();
    add(&other, ID, &f.wav, &hex(&sha256(&f.bytes))).unwrap();
    let other_queue = Queue::open(&other).unwrap();
    let other_job = other_queue.job(ID).unwrap();
    assert!(recognition_checkpoint::Store::open(&other_job, 1, false, identity()).is_err());
    assert!(!other_job.path.join("basic-pitch-checkpoints").exists());
}

#[test]
fn dettato_queue_has_separate_engine_and_durable_segment_receipts() {
    use pianino_recognition::dettato::{
        Track,
        checkpoint::{Identity, Segments, pcm_digest},
        chunks_at_rate,
        engine::SegmentInfo,
    };
    let f = Fixture::with_samples(16 * 22050 + 1);
    let path = f.root.join("DettatoQueue");
    init_kind(&path, EngineKind::Dettato).unwrap();
    add(&path, ID, &f.wav, &hex(&sha256(&f.bytes))).unwrap();
    assert!(run_with(&path, ID, 1, |_, _| panic!("wrong engine")).is_err());
    assert!(recognition_checkpoint::inspect(&path, ID, 1).is_err());
    let stop = AtomicBool::new(false);
    let q = Queue::open(&path).unwrap();
    let job = q.job(ID).unwrap();
    let mut source = audio::SourceBytes::open(&f.bytes, &stop).unwrap();
    let chunks = chunks_at_rate(source.frames(), source.rate() as usize).unwrap();
    let identity =
        || Identity::new(job.hash, job.spec.input, 16 * 22050 + 1, 22050, Some(22050)).unwrap();
    let receipt = |i: usize| SegmentInfo {
        core: chunks[i].core.clone(),
        context: chunks[i].context.clone(),
        tuning_cents: 0.,
        transcribed: 1,
        repaired: 0,
        inserted: 0,
        dropped: 0,
        merged_duplicates: 0,
        drum_hits: 0,
        drum_model: None,
        router: None,
    };
    let tracks = [Track {
        program: 0,
        drum: false,
        name: Some("Piano".into()),
        notes: vec![[0., 0.1, 60., 80.]],
    }];
    let digest = pcm_digest(
        &source.read_range(chunks[0].context.clone(), &stop).unwrap(),
        &stop,
    )
    .unwrap();
    let mut worker = f.child_at(
        &path,
        "plan::recognition_queue::tests::dettato_checkpoint_worker",
        1,
    );
    assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Running);
    assert!(recover(&path, ID, 1).is_err());
    worker.0.kill().unwrap();
    worker.0.wait().unwrap();
    assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Running);
    recover(&path, ID, 1).unwrap();
    retry(&path, ID, 1).unwrap();
    dettato_queue::inspect(&path, ID, 2).unwrap();
    let phase = run_context(&path, ID, 2, EngineKind::Dettato, |job, bytes, stop| {
        let mut source = audio::SourceBytes::open(bytes, stop).unwrap();
        let mut cache = dettato_queue::Store::open(job, 2, true, identity()).unwrap();
        cache.validate_all(&mut source, stop).unwrap();
        assert_eq!(cache.completed(), 1);
        let (restored, _) = cache.read(0, digest).unwrap().unwrap();
        assert_eq!(restored[0].notes, tracks[0].notes);
        assert!(cache.read(0, [0; 32]).is_err());
        let next = pcm_digest(
            &source.read_range(chunks[1].context.clone(), stop).unwrap(),
            stop,
        )
        .unwrap();
        assert!(cache.read(1, next).unwrap().is_none());
        let cancel = AtomicBool::new(true);
        let dir = job.path.join("dettato-checkpoints");
        let first = fs::read(dir.join("segment-000000.pchk")).unwrap();
        let pending = dir.join("segment-000001-attempt-00000002.pending");
        let final_block = dir.join("segment-000001.pchk");
        let bytes = cache.bytes();
        let info = SegmentInfo {
            transcribed: 0,
            ..receipt(1)
        };
        assert!(matches!(
            cache.read_cancellable(0, digest, &cancel),
            Err(error) if error == CANCELLED
        ));
        assert!(matches!(
            cache.read_cancellable(1, next, &cancel),
            Err(error) if error == CANCELLED
        ));
        assert!(matches!(
            cache.save_cancellable(1, next, &[], &info, &cancel),
            Err(error) if error == CANCELLED
        ));
        assert_eq!(cache.completed(), 1);
        assert_eq!(cache.bytes(), bytes);
        assert!(!pending.exists() && !final_block.exists());
        assert_eq!(fs::read(dir.join("segment-000000.pchk")).unwrap(), first);
        assert_eq!(
            fs::read(dir.join("segment-000001-attempt-00000001.pending")).unwrap(),
            b"partial"
        );
        cancel.store(false, Ordering::Release);
        assert_eq!(
            cache
                .read_cancellable(0, digest, &cancel)
                .unwrap()
                .unwrap()
                .0[0]
                .notes,
            tracks[0].notes
        );
        cache
            .save_cancellable(1, next, &[], &info, &cancel)
            .unwrap();
        assert_eq!(cache.completed(), 2);
        assert!(!pending.exists() && final_block.is_file());
        let note = writer::InstrumentNote {
            note: pianino_recognition::Note {
                start: 0.,
                end: 0.1,
                pitch: 60,
                velocity: 80,
            },
            program: 0,
            drum: false,
            name: Some("Piano"),
        };
        Analysis::Dettato {
            samples: source.frames(),
            notes: 1,
            output: writer::dettato(&[note], source.frames() as f64 / f64::from(source.rate()))
                .unwrap(),
        }
    })
    .unwrap();
    assert_eq!(phase, Phase::Ready);
    check_result(&path, ID, 2).unwrap();
    let dir = job.path.join("dettato-checkpoints");
    assert_eq!(
        fs::read(dir.join("segment-000001-attempt-00000001.pending")).unwrap(),
        b"partial"
    );
    let block = dir.join("segment-000000.pchk");
    let mut damaged = fs::read(&block).unwrap();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&block, &damaged).unwrap();
    assert!(dettato_queue::inspect(&path, ID, 2).is_err());
    assert_eq!(fs::read(block).unwrap(), damaged);
    check_result(&path, ID, 2).unwrap();
}

#[test]
#[ignore]
fn dettato_checkpoint_worker() {
    use pianino_recognition::dettato::{
        Track,
        checkpoint::{Identity, Segments, pcm_digest},
        chunks_at_rate,
        engine::SegmentInfo,
    };
    let root = PathBuf::from(std::env::var_os("PN_QUEUE_TEST_ROOT").unwrap());
    let signal = PathBuf::from(std::env::var_os("PN_QUEUE_TEST_READY").unwrap());
    let n = std::env::var("PN_QUEUE_TEST_ATTEMPT")
        .unwrap()
        .parse()
        .unwrap();
    run_context(&root, ID, n, EngineKind::Dettato, |job, bytes, stop| {
        let mut source = audio::SourceBytes::open(bytes, stop).unwrap();
        let samples = source.frames();
        let rate = source.rate();
        let identity = Identity::new(job.hash, job.spec.input, samples, rate, Some(rate)).unwrap();
        let chunks = chunks_at_rate(samples, rate as usize).unwrap();
        let chunk = &chunks[0];
        let digest = pcm_digest(
            &source.read_range(chunk.context.clone(), stop).unwrap(),
            stop,
        )
        .unwrap();
        let mut cache = dettato_queue::Store::open(job, n, false, identity).unwrap();
        let tracks = [Track {
            program: 0,
            drum: false,
            name: Some("Piano".into()),
            notes: vec![[0., 0.1, 60., 80.]],
        }];
        let receipt = SegmentInfo {
            core: chunk.core.clone(),
            context: chunk.context.clone(),
            tuning_cents: 0.,
            transcribed: 1,
            repaired: 0,
            inserted: 0,
            dropped: 0,
            merged_duplicates: 0,
            drum_hits: 0,
            drum_model: None,
            router: None,
        };
        assert!(cache.read(0, digest).unwrap().is_none());
        cache.save(0, digest, &tracks, &receipt).unwrap();
        fs::write(
            job.path
                .join("dettato-checkpoints")
                .join("segment-000001-attempt-00000001.pending"),
            b"partial",
        )
        .unwrap();
        fs::write(signal, b"segment-committed").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        Analysis::Cancelled
    })
    .unwrap();
}

#[test]
fn incomplete_preparation_can_retry_but_missing_queue_marker_cannot_hide_a_result() {
    let f = Fixture::new();
    let marker = f.attempt(1).join("queued.manifest");
    let pending = f.attempt(1).join("queued.manifest.pending");
    fs::rename(marker, &pending).unwrap();
    let original = fs::read(&pending).unwrap();
    assert_eq!(f.phase(1), Phase::Incomplete);
    retry(&f.queue, ID, 1).unwrap();
    assert_eq!(fs::read(&pending).unwrap(), original);
    assert_eq!(f.phase(2), Phase::Queued);
    list(&f.queue).unwrap();

    run_with(&f.queue, ID, 2, |_, _| recognized()).unwrap();
    let midi = f.attempt(2).join("transcription.mid");
    let bytes = fs::read(&midi).unwrap();
    fs::remove_file(f.attempt(2).join("queued.manifest")).unwrap();
    assert!(retry(&f.queue, ID, 2).is_err());
    assert!(list(&f.queue).is_err());
    assert!(check_result(&f.queue, ID, 2).is_err());
    assert!(!f.attempt(3).exists());
    assert_eq!(fs::read(&midi).unwrap(), bytes);
}

#[test]
fn unfinished_cancellation_prevents_ready_and_preserves_pending_bytes() {
    let f = Fixture::new();
    let pending = f.attempt(1).join("cancel.manifest.pending");
    let phase = run_with(&f.queue, ID, 1, |_, _| {
        fs::write(&pending, b"partial").unwrap();
        recognized()
    })
    .unwrap();
    assert_eq!(phase, Phase::Cancelled);
    assert!(!f.attempt(1).join("transcription.mid").exists());
    retry(&f.queue, ID, 1).unwrap();
    assert_eq!(fs::read(&pending).unwrap(), b"partial");

    run_with(&f.queue, ID, 2, |_, _| recognized()).unwrap();
    let late = f.attempt(2).join("cancel.manifest.pending");
    fs::write(&late, b"contradiction").unwrap();
    assert!(check_result(&f.queue, ID, 2).is_err());
    assert!(retry(&f.queue, ID, 2).is_err());
    assert_eq!(fs::read(&late).unwrap(), b"contradiction");
}

#[test]
fn post_inference_source_verification_can_be_cancelled_without_midi_publication() {
    let f = Fixture::new();
    let phase = run_context_with_finalization(
        &f.queue,
        ID,
        1,
        EngineKind::BasicPitch,
        |job, _| job.input(),
        |_, _, _, _| recognized(),
        |_, stop| {
            assert_eq!(f.phase(1), Phase::Running);
            cancel(&f.queue, ID, 1)?;
            let deadline = Instant::now() + Duration::from_secs(2);
            while !stop.load(Ordering::Acquire) {
                assert!(
                    Instant::now() < deadline,
                    "final verification did not observe cancellation"
                );
                thread::sleep(Duration::from_millis(1));
            }
            Err("cancelled final source verification".into())
        },
    )
    .unwrap();
    assert_eq!(phase, Phase::Cancelled);
    assert_eq!(f.phase(1), Phase::Cancelled);
    assert!(!f.attempt(1).join(TRANSCRIPTION).exists());
    assert!(!f.attempt(1).join(STUDIO_MIDI).exists());
    assert_eq!(fs::read(&f.wav).unwrap(), f.bytes);
    retry(&f.queue, ID, 1).unwrap();
    assert_eq!(f.phase(2), Phase::Queued);
}

#[test]
fn already_cancelled_result_does_not_repeat_the_large_source_scan() {
    let f = Fixture::new();
    let phase = run_context_with_finalization(
        &f.queue,
        ID,
        1,
        EngineKind::BasicPitch,
        |job, _| job.input(),
        |_, _, _, _| {
            cancel(&f.queue, ID, 1).unwrap();
            recognized()
        },
        |_, _| panic!("a cancelled result repeated the source scan"),
    )
    .unwrap();
    assert_eq!(phase, Phase::Cancelled);
    assert!(!f.attempt(1).join(TRANSCRIPTION).exists());
    assert_eq!(fs::read(&f.wav).unwrap(), f.bytes);
}

#[test]
fn disappearing_cancel_marker_never_authorizes_unverified_result() {
    let f = Fixture::new();
    let phase = run_context_with_finalization(
        &f.queue,
        ID,
        1,
        EngineKind::BasicPitch,
        |job, _| job.input(),
        |_, _, _, _| recognized(),
        |_, stop| {
            cancel(&f.queue, ID, 1)?;
            let deadline = Instant::now() + Duration::from_secs(2);
            while !stop.load(Ordering::Acquire) {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(1));
            }
            fs::remove_file(f.attempt(1).join("cancel.manifest")).unwrap();
            Err("cancel marker was removed externally".into())
        },
    );
    assert!(phase.is_err());
    assert_eq!(f.phase(1), Phase::Running);
    assert!(!f.attempt(1).join(TRANSCRIPTION).exists());
    assert!(!f.attempt(1).join(STUDIO_MIDI).exists());
    recover(&f.queue, ID, 1).unwrap();
    assert_eq!(f.phase(1), Phase::Interrupted);
}

#[test]
fn changed_input_during_inference_never_publishes_a_result() {
    let f = Fixture::new();
    let input = f.queue.join("jobs").join(ID).join("input.wav");
    let result = run_with(&f.queue, ID, 1, |_, _| {
        let mut changed = f.bytes.clone();
        changed[44] ^= 1;
        fs::write(&input, changed).unwrap();
        recognized()
    });
    assert!(result.is_err());
    assert!(!f.attempt(1).join("transcription.mid").exists());
    assert_eq!(f.phase(1), Phase::Running);
    recover(&f.queue, ID, 1).unwrap();
    assert_eq!(f.phase(1), Phase::Interrupted);
    assert!(retry(&f.queue, ID, 1).is_err());
    assert!(!f.attempt(2).exists());
    assert_eq!(fs::read(&f.wav).unwrap(), f.bytes);
}

fn compressed_case(f: &Fixture, name: &str) -> (PathBuf, PathBuf, Selection) {
    let root = f.root.join(name);
    init_format(&root, EngineKind::Dettato, true).unwrap();
    let source = f.root.join(format!("{name}.ogg"));
    fs::write(
        &source,
        include_bytes!("../../../../../fixtures/p09/stereo-22050.ogg"),
    )
    .unwrap();
    (
        root,
        source,
        Selection {
            start_us: 10001,
            end_us: Some(750001),
        },
    )
}

#[test]
fn compressed_jobs_preserve_original_and_reopen_without_decoder_or_external_source() {
    let f = Fixture::new();
    let (root, source, selected) = compressed_case(&f, "Compressed");
    let q = Queue::open(&root).unwrap();
    let plan = range_plan(&q, &source, selected).unwrap();
    assert!(plan.receipt.starts_with("PIANINO-RECOGNITION-ADD-PLAN-3\n"));
    let original = fs::read(&source).unwrap();
    assert_eq!(plan.spec.source.as_ref().unwrap().hash, sha256(&original));
    let input = plan.prepared.bytes.clone();
    add_range(&root, OTHER, &source, &hex(&plan.digest), selected).unwrap();
    fs::remove_file(&source).unwrap();
    let q = Queue::open(&root).unwrap();
    let job = q.job(OTHER).unwrap();
    assert_eq!(job.input().unwrap(), input);
    job.verify_input().unwrap();
    let mut verified = job.verified_input().unwrap();
    let mut readback = Vec::new();
    verified.read_to_end(&mut readback).unwrap();
    assert_eq!(readback, input);
    drop(verified);
    assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Queued);
    assert_eq!(fs::read(job.path.join("source.ogg")).unwrap(), original);
    assert!(
        job.spec
            .encode()
            .starts_with(b"PIANINO-RECOGNITION-JOB-3\n")
    );
    assert_eq!(job.spec.source.as_ref().unwrap().span.rate, 22050);
    assert_eq!(
        job.spec
            .source
            .as_ref()
            .unwrap()
            .compressed
            .unwrap()
            .channels,
        2
    );
    let mut wrong = original.clone();
    wrong[100] ^= 1;
    fs::write(job.path.join("source.ogg"), wrong).unwrap();
    assert!(job.input().is_err());
    assert!(job.verify_input().is_err());
    assert!(job.verified_input().is_err());
    fs::write(job.path.join("source.ogg"), original).unwrap();
    let mut wrong = input.clone();
    wrong[44] ^= 1;
    fs::write(job.path.join("input.wav"), wrong).unwrap();
    assert!(job.input().is_err());
    assert!(job.verify_input().is_err());
    assert!(job.verified_input().is_err());
    fs::write(job.path.join("input.wav"), input).unwrap();
    assert!(job.input().is_ok());
    job.verify_input().unwrap();
    assert!(!root.join(format!(".pending-audio-{OTHER}-0001")).exists());
    assert_eq!(fs::read(&f.wav).unwrap(), f.bytes);
}

#[test]
fn compressed_approval_binds_real_codec_frames_and_original_and_keeps_legacy_queue_exact() {
    let f = Fixture::new();
    let (root, source, selected) = compressed_case(&f, "Approval");
    let queue = Queue::open(&root).unwrap();
    let plan = range_plan(&queue, &source, selected).unwrap();
    assert!(range_plan(&Queue::open(&f.queue).unwrap(), &source, selected).is_err());
    assert_eq!(
        fs::read(f.queue.join("recognition-queue.manifest")).unwrap(),
        ROOT
    );
    let changed = Selection {
        start_us: selected.start_us + 1,
        end_us: selected.end_us,
    };
    assert!(add_range(&root, OTHER, &source, &hex(&plan.digest), changed).is_err());
    assert!(queue.ids().unwrap().is_empty());
    let canonical = plan.spec.encode();
    for (old, new) in [
        (
            "source.decoder=lewton-native-float-v1",
            "source.decoder=windows-mf-native-float-v1",
        ),
        ("source.channels=2", "source.channels=3"),
        ("source.codec=ogg-vorbis", "source.codec=mp3"),
        ("source.rate=22050", "source.rate=44100"),
        ("selection.first-frame=221", "selection.first-frame=220"),
    ] {
        let broken = std::str::from_utf8(&canonical).unwrap().replace(old, new);
        assert_ne!(broken.as_bytes(), canonical);
        assert!(Spec::decode(broken.as_bytes(), &plan.spec.id).is_err());
    }
    fs::write(
        &source,
        include_bytes!("../../../../../fixtures/p09/synthetic.ogg"),
    )
    .unwrap();
    assert!(add_range(&root, OTHER, &source, &hex(&plan.digest), selected).is_err());
    assert!(queue.ids().unwrap().is_empty());
}

#[test]
#[ignore = "launched by atomic publication boundary test"]
fn compressed_publish_worker() {
    let root = PathBuf::from(std::env::var_os("PN_AUDIO_TEST_ROOT").unwrap());
    let source = PathBuf::from(std::env::var_os("PN_AUDIO_TEST_SOURCE").unwrap());
    if std::env::var("PN_AUDIO_TEST_KIND").as_deref() == Ok("whole-wav") {
        add(
            &root,
            OTHER,
            &source,
            &hex(&sha256(&fs::read(&source).unwrap())),
        )
        .unwrap();
        return;
    }
    let selected = Selection {
        start_us: 10001,
        end_us: Some(750001),
    };
    let plan = range_plan(&Queue::open(&root).unwrap(), &source, selected).unwrap();
    add_range(&root, OTHER, &source, &hex(&plan.digest), selected).unwrap();
}

#[test]
fn killed_source_add_has_only_unpublished_stage_or_complete_live_job() {
    let f = Fixture::with_samples(22050);
    for kind in ["compressed", "whole-wav", "range-wav"] {
        for (side, boundary, visible) in [
            ("BeforeMove", "audio-stage-verified", false),
            ("AfterMove", "audio-job-published", true),
        ] {
            let name = format!("{kind}-{side}");
            let (root, source, selected) = if kind == "compressed" {
                compressed_case(&f, &name)
            } else {
                let root = f.root.join(&name);
                init_kind(&root, EngineKind::Dettato).unwrap();
                (
                    root,
                    f.wav.clone(),
                    Selection {
                        start_us: 10001,
                        end_us: Some(750001),
                    },
                )
            };
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "plan::recognition_queue::tests::compressed_publish_worker",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PN_AUDIO_TEST_ROOT", &root)
                .env("PN_AUDIO_TEST_SOURCE", &source)
                .env("PN_AUDIO_TEST_KIND", kind)
                .env(
                    "PN_PUBLICATION_TEST_STOP",
                    format!("job.manifest:{boundary}"),
                )
                .output()
                .unwrap();
            assert_eq!(
                output.status.code(),
                Some(86),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let queue = Queue::open(&root).unwrap();
            assert_eq!(!queue.ids().unwrap().is_empty(), visible);
            assert_eq!(
                root.join(format!(".pending-audio-{OTHER}-0001")).is_dir(),
                !visible
            );
            if visible {
                let job = queue.job(OTHER).unwrap();
                assert!(job.input().is_ok());
                assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Queued);
            } else {
                // A GUI retry uses the same deterministic ID. It may publish a
                // fresh preparation but must retain the old diagnostic stage.
                let stage = root.join(format!(".pending-audio-{OTHER}-0001"));
                let diagnostic = fs::read(stage.join("job.manifest")).unwrap();
                if kind == "whole-wav" {
                    add(&root, OTHER, &source, &hex(&sha256(&f.bytes))).unwrap();
                } else {
                    let plan = range_plan(&queue, &source, selected).unwrap();
                    add_range(&root, OTHER, &source, &hex(&plan.digest), selected).unwrap();
                }
                assert_eq!(fs::read(stage.join("job.manifest")).unwrap(), diagnostic);
                assert!(!root.join(format!(".pending-audio-{OTHER}-0002")).exists());
                let job = queue.job(OTHER).unwrap();
                assert!(job.input().is_ok());
                assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Queued);
            }
            list(&root).unwrap();
        }
    }
    assert_eq!(fs::read(&f.wav).unwrap(), f.bytes);
}

#[test]
fn expanded_basic_pitch_rate_keeps_original_range_and_checkpoint_identity_after_reopen() {
    let f = Fixture::with_samples(4800);
    let mut original = f.bytes.clone();
    original[24..28].copy_from_slice(&48_000u32.to_le_bytes());
    original[28..32].copy_from_slice(&96_000u32.to_le_bytes());
    for (i, frame) in original[44..].chunks_exact_mut(2).enumerate() {
        frame.copy_from_slice(&((i % 111) as i16 - 55).to_le_bytes());
    }
    fs::write(&f.wav, &original).unwrap();
    let request = Selection {
        start_us: 10_001,
        end_us: Some(90_001),
    };
    let options = Options::for_engine("basic-pitch").unwrap();
    let plan = range_plan_options(
        &Queue::open(&f.queue).unwrap(),
        &f.wav,
        request,
        Some(options),
    )
    .unwrap();
    let assessment = audio::assess(&plan.prepared.bytes, &AtomicBool::new(false)).unwrap();
    assert_eq!((assessment.rate, assessment.frames), (48000, 3840));
    assert_eq!(
        (plan.prepared.span.first, plan.prepared.span.end),
        (481, 4321)
    );
    assert!(assessment.signal > 0);
    let expected =
        audio::read_compatible_wav_bytes(&plan.prepared.bytes, &AtomicBool::new(false)).unwrap();
    assert_eq!(expected.len(), 1764);
    let hash = hex(&plan.digest);
    add_options(&f.queue, OTHER, &f.wav, &hash, request, Some(options)).unwrap();
    fs::remove_file(&f.wav).unwrap();
    let job = Queue::open(&f.queue).unwrap().job(OTHER).unwrap();
    let retained = job.input().unwrap();
    assert_eq!(retained, plan.prepared.bytes);
    assert_eq!(fs::read(job.path.join("source.wav")).unwrap(), original);
    let stop = AtomicBool::new(false);
    let replay = audio::read_compatible_wav_bytes(&retained, &stop).unwrap();
    assert!(
        replay
            .iter()
            .map(|x| x.to_bits())
            .eq(expected.iter().map(|x| x.to_bits()))
    );
    let identity = || {
        pianino_recognition::checkpoint::Identity::new(job.hash, job.spec.input, &replay, &stop)
            .unwrap()
    };
    drop(recognition_checkpoint::Store::open(&job, 1, false, identity()).unwrap());
    let restored = recognition_checkpoint::Store::open(&job, 2, true, identity()).unwrap();
    assert_eq!(restored.completed(), 0);
    assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Queued);
}

#[test]
fn streaming_original_copy_refuses_changed_approved_source_before_publication() {
    let f = Fixture::new();
    let request = Selection {
        start_us: 10001,
        end_us: Some(30001),
    };
    let queue = Queue::open(&f.queue).unwrap();
    let plan = range_plan(&queue, &f.wav, request).unwrap();
    let mut changed = f.bytes.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    fs::write(&f.wav, changed).unwrap();
    assert!(publish_source(&queue, OTHER, plan.spec, plan.prepared.bytes, Some(&f.wav)).is_err());
    assert!(!queue.path.join("jobs").join(OTHER).exists());
    assert_eq!(queue.ids().unwrap(), vec![ID.to_owned()]);
    fs::write(&f.wav, &f.bytes).unwrap();
    let plan = range_plan(&queue, &f.wav, request).unwrap();
    let expected = plan.prepared.bytes.clone();
    publish_source(&queue, OTHER, plan.spec, plan.prepared.bytes, Some(&f.wav)).unwrap();
    assert_eq!(queue.job(OTHER).unwrap().input().unwrap(), expected);
    assert_eq!(
        fs::read(queue.path.join("jobs").join(OTHER).join("source.wav")).unwrap(),
        f.bytes
    );
}

#[test]
fn streamed_read_only_plans_match_confirmed_materialized_receipts_on_both_engines() {
    let f = Fixture::with_samples(96000);
    let mut bytes = f.bytes.clone();
    bytes[24..28].copy_from_slice(&48000u32.to_le_bytes());
    bytes[28..32].copy_from_slice(&96000u32.to_le_bytes());
    for (i, frame) in bytes[44..].chunks_exact_mut(2).enumerate() {
        frame.copy_from_slice(&((i % 1009) as i16 - 504).to_le_bytes());
    }
    fs::write(&f.wav, &bytes).unwrap();
    let dettato = f.root.join("Dettato-Queue");
    init_kind(&dettato, EngineKind::Dettato).unwrap();
    for (root, engine) in [
        (&f.queue, EngineKind::BasicPitch),
        (&dettato, EngineKind::Dettato),
    ] {
        let q = Queue::open(root).unwrap();
        let original_ids = q.ids().unwrap();
        for request in [
            Selection {
                start_us: 0,
                end_us: None,
            },
            Selection {
                start_us: 10001,
                end_us: Some(1500001),
            },
        ] {
            for options in [None, Some(Options::for_engine(engine.name()).unwrap())] {
                let old = range_plan_options(&q, &f.wav, request, options).unwrap();
                let (receipt, digest, preview) =
                    read_only_range_plan(&q, &f.wav, request, options, true).unwrap();
                assert_eq!(receipt, old.receipt);
                assert_eq!(digest, old.digest);
                assert_eq!(preview.input, old.spec.input);
                assert_eq!(preview.bytes, old.spec.bytes);
                assert_eq!(preview.span, old.prepared.span);
                assert_eq!(
                    preview.assessment.unwrap(),
                    audio::assess(&old.prepared.bytes, &AtomicBool::new(false)).unwrap()
                );
                assert_eq!(q.ids().unwrap(), original_ids);
            }
        }
    }
    assert_eq!(fs::read(&f.wav).unwrap(), bytes);
}

#[test]
fn streaming_add_and_post_publication_verification_refuse_both_changed_images() {
    let f = Fixture::with_samples(22050);
    let request = Selection {
        start_us: 10001,
        end_us: Some(800001),
    };
    let q = Queue::open(&f.queue).unwrap();
    let reference = range_plan(&q, &f.wav, request).unwrap();
    let (_, digest, preview) = read_only_range_plan(&q, &f.wav, request, None, false).unwrap();
    assert_eq!(digest, reference.digest);
    let spec = range_spec(&q, request, None, &preview);
    let mut changed = f.bytes.clone();
    *changed.last_mut().unwrap() ^= 1;
    // Changing even an unselected sample after planning invalidates the
    // full original digest, without publishing a partially copied job.
    fs::write(&f.wav, &changed).unwrap();
    assert!(
        publish_source_images(&q, OTHER, spec, |stage, spec| {
            copy_approved_range(&f.wav, stage, spec)
        })
        .is_err()
    );
    assert!(!q.path.join("jobs").join(OTHER).exists());
    fs::write(&f.wav, &f.bytes).unwrap();
    add_options(&f.queue, OTHER, &f.wav, &hex(&digest), request, None).unwrap();
    let job = q.job(OTHER).unwrap();
    job.verify_input().unwrap();
    assert_eq!(job.input().unwrap(), reference.prepared.bytes);
    let stored = job.path.join("input.wav");
    let original = job.path.join("source.wav");
    let mut bad = reference.prepared.bytes.clone();
    *bad.last_mut().unwrap() ^= 1;
    fs::write(&stored, &bad).unwrap();
    assert!(job.verify_input().is_err());
    assert!(job.input().is_err());
    fs::write(&stored, &reference.prepared.bytes).unwrap();
    fs::write(&original, &changed).unwrap();
    assert!(job.verify_input().is_err());
    assert!(job.input().is_err());
    fs::write(&original, &f.bytes).unwrap();
    job.verify_input().unwrap();
}

#[test]
fn single_pass_stage_and_previous_two_pass_stage_are_byte_identical() {
    let f = Fixture::with_samples(100_003);
    let request = Selection {
        start_us: 11001,
        end_us: Some(3100001),
    };
    let q = Queue::open(&f.queue).unwrap();
    let plan = range_plan(&q, &f.wav, request).unwrap();
    let old = f.root.join("old-stage");
    let new = f.root.join("new-stage");
    fs::create_dir(&old).unwrap();
    fs::create_dir(&new).unwrap();
    copy_confirmed_source(
        &f.wav,
        &old.join("source.wav"),
        plan.spec.source.as_ref().unwrap(),
    )
    .unwrap();
    write_selected_source(&old, &plan.spec).unwrap();
    copy_approved_range(&f.wav, &new, &plan.spec).unwrap();
    for name in ["source.wav", "input.wav"] {
        assert_eq!(
            fs::read(old.join(name)).unwrap(),
            fs::read(new.join(name)).unwrap()
        );
    }
    assert_eq!(
        fs::read(new.join("input.wav")).unwrap(),
        plan.prepared.bytes
    );
}

#[test]
fn verified_worker_uses_same_pcm_and_rejects_unapproved_input_before_start() {
    let f = Fixture::with_samples(100_003);
    let q = Queue::open(&f.queue).unwrap();
    let job = q.job(ID).unwrap();
    let stop = AtomicBool::new(false);
    let original = job.input().unwrap();
    let expected = audio::read_compatible_wav_bytes(&original, &stop).unwrap();
    let phase = run_verified_context(
        &f.queue,
        ID,
        1,
        EngineKind::BasicPitch,
        |job, input, stop| {
            let got = audio::read_compatible_wav_reader(input, job.spec.bytes, stop).unwrap();
            assert_eq!(got.len(), expected.len());
            assert!(
                got.iter()
                    .zip(&expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
            Analysis::Empty { samples: got.len() }
        },
    )
    .unwrap();
    assert_eq!(phase, Phase::NoNotes);
    retry(&f.queue, ID, 1).unwrap();
    let path = job.path.join("input.wav");
    let mut changed = original.clone();
    *changed.last_mut().unwrap() ^= 1;
    fs::write(&path, &changed).unwrap();
    assert!(
        run_verified_context(&f.queue, ID, 2, EngineKind::BasicPitch, |_, _, _| {
            panic!("tampered image reached analysis")
        })
        .is_err()
    );
    assert_eq!(f.phase(2), Phase::Queued);
    fs::write(&path, &original).unwrap();
}

#[test]
fn compressed_spooled_preflight_and_publication_keep_exact_old_receipts() {
    let f = Fixture::new();
    let (root, source, selected) = compressed_case(&f, "Spooled");
    let queue = Queue::open(&root).unwrap();
    let before = range_plan(&queue, &source, selected).unwrap();
    let (receipt, digest, preview) =
        read_only_range_plan(&queue, &source, selected, None, true).unwrap();
    assert_eq!(receipt, before.receipt);
    assert_eq!(digest, before.digest);
    assert_eq!(preview.input, before.spec.input);
    assert_eq!(
        preview.assessment.unwrap(),
        audio::assess(&before.prepared.bytes, &AtomicBool::new(false)).unwrap()
    );
    assert!(queue.ids().unwrap().is_empty());
    add_range(&root, OTHER, &source, &hex(&digest), selected).unwrap();
    let job = queue.job(OTHER).unwrap();
    job.verify_input().unwrap();
    assert_eq!(job.input().unwrap(), before.prepared.bytes);
    assert_eq!(
        fs::read(job.path.join("source.ogg")).unwrap(),
        fs::read(&source).unwrap()
    );
}
