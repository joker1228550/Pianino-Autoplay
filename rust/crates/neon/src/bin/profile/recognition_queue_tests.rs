//! The actual queue store, separate child workers and a deterministic
//! stand-in for slow inference. The full Windows reference test separately
//! runs the pinned model and compares the musical result byte for byte.
use super::*;
use std::{
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering as AtomicOrdering},
    thread,
};

const ID: &str = "00000000000000000000000000000088";
const OTHER: &str = "00000000000000000000000000000089";
const WORKER: &str = "plan::recognition_queue::tests::worker";

struct Fixture {
    root: PathBuf,
    queue: PathBuf,
    wav: PathBuf,
    bytes: Vec<u8>,
}
impl Fixture {
    fn new() -> Self {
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
        let ready = self.root.join(format!("worker-ready-{n}"));
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", WORKER, "--ignored", "--nocapture"])
            .env("PN_QUEUE_TEST_ROOT", &self.queue)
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
    assert!(result_export::export(&f.queue, ID, 1, &"0".repeat(64), &out).is_err());
    assert!(!out.exists());
    let digest = hex(&sha256(&expected));
    result_export::export(&f.queue, ID, 1, &digest, &out).unwrap();
    let receipt = hex(&sha256(
        &fs::read(out.join("recognition-result.manifest")).unwrap(),
    ));
    assert_eq!(fs::read(out.join("transcription.mid")).unwrap(), expected);
    assert!(!out.join("input.wav").exists());
    assert!(result_export::export(&f.queue, ID, 1, &digest, &out).is_err());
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
    cache.save(1, &map(1)).unwrap();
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
