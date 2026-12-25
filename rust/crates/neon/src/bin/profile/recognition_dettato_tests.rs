//! Actual durable Dettato store and queue boundaries. All audio is
//! synthetic silence; no model, historical corpus or inference is used.
use super::*;
use pianino_recognition::dettato::{
    checkpoint::{Identity, Segments, pcm_digest},
    chunks_at_rate,
    engine::SegmentInfo,
};
use std::{cell::Cell, collections::BTreeMap, io::Cursor, rc::Rc};

const RATE: usize = 22050;
const DIR: &str = "dettato-checkpoints";
const MANIFEST: &str = "dettato-checkpoints.manifest";

fn queue(f: &Fixture) -> PathBuf {
    let path = f.root.join("DettatoRecovery");
    init_kind(&path, EngineKind::Dettato).unwrap();
    add(&path, ID, &f.wav, &hex(&sha256(&f.bytes))).unwrap();
    path
}

fn identity(job: &Job, samples: usize) -> Identity {
    Identity::new(
        job.hash,
        job.spec.input,
        samples,
        RATE as u32,
        Some(RATE as u32),
    )
    .unwrap()
}

fn receipt(samples: usize, index: usize) -> SegmentInfo {
    let chunk = chunks_at_rate(samples, RATE).unwrap().remove(index);
    SegmentInfo {
        core: chunk.core,
        context: chunk.context,
        tuning_cents: 0.,
        transcribed: 0,
        repaired: 0,
        inserted: 0,
        dropped: 0,
        merged_duplicates: 0,
        drum_hits: 0,
        drum_model: None,
        router: None,
    }
}

fn snapshot(job: &Job) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(job.path.join(DIR))
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}

struct CountingReader {
    input: Cursor<Vec<u8>>,
    reads: Rc<Cell<usize>>,
}

impl Read for CountingReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        self.reads.set(self.reads.get() + 1);
        self.input.read(out)
    }
}

impl Seek for CountingReader {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        self.input.seek(from)
    }
}

fn counted_source(bytes: Vec<u8>) -> (audio::SourceReader<CountingReader>, Rc<Cell<usize>>) {
    let reads = Rc::new(Cell::new(0));
    let size = bytes.len() as u64;
    let input = CountingReader {
        input: Cursor::new(bytes),
        reads: reads.clone(),
    };
    let source = audio::SourceReader::open_reader(input, size, &AtomicBool::new(false)).unwrap();
    reads.set(0);
    (source, reads)
}

#[test]
fn reserved_inspection_attempt_cannot_create_a_checkpoint() {
    let f = Fixture::new();
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    for attempt in [0, MAX_ATTEMPTS + 1, MAX_ATTEMPTS + 2, u32::MAX] {
        assert!(
            dettato_queue::Store::open(&job, attempt, false, identity(&job, 2205)).is_err(),
            "read-only inspection attempt created a new checkpoint"
        );
        assert!(!job.path.join(DIR).exists());
    }
}

#[test]
fn reserved_inspection_attempt_cannot_append_to_a_preserved_prefix() {
    let samples = 16 * RATE + 1;
    let f = Fixture::with_samples(samples);
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    let mut store = dettato_queue::Store::open(&job, 1, false, identity(&job, samples)).unwrap();
    store.save(0, [1; 32], &[], &receipt(samples, 0)).unwrap();
    drop(store);
    fs::write(
        job.path
            .join(DIR)
            .join(format!("segment-000001-attempt-{MAX_ATTEMPTS:08}.pending")),
        b"last attempt's partial write",
    )
    .unwrap();
    let before = snapshot(&job);
    let mut inspector =
        dettato_queue::Store::open(&job, MAX_ATTEMPTS + 1, true, identity(&job, samples)).unwrap();
    let bytes = inspector.bytes();
    assert!(
        inspector
            .save(1, [2; 32], &[], &receipt(samples, 1))
            .is_err(),
        "read-only inspection attempt appended a durable segment"
    );
    assert_eq!(inspector.completed(), 1);
    assert_eq!(inspector.bytes(), bytes);
    assert_eq!(snapshot(&job), before);
}

#[test]
fn empty_prefix_validation_observes_stop_without_reading_pcm() {
    let f = Fixture::new();
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    let mut store = dettato_queue::Store::open(&job, 1, false, identity(&job, 2205)).unwrap();
    let before = snapshot(&job);
    let (mut source, reads) = counted_source(f.bytes.clone());
    let stopped = AtomicBool::new(true);
    assert!(
        matches!(store.validate_all(&mut source, &stopped), Err(error) if error == CANCELLED),
        "cancelled empty prefix was reported as verified"
    );
    assert_eq!(reads.get(), 0);
    assert_eq!(snapshot(&job), before);
}

#[test]
fn empty_prefix_validation_rechecks_the_manifest() {
    let f = Fixture::new();
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    let mut store = dettato_queue::Store::open(&job, 1, false, identity(&job, 2205)).unwrap();
    fs::write(
        job.path.join(DIR).join(MANIFEST),
        b"incompatible empty cache",
    )
    .unwrap();
    let before = snapshot(&job);
    let (mut source, reads) = counted_source(f.bytes.clone());
    assert!(
        store
            .validate_all(&mut source, &AtomicBool::new(false))
            .is_err(),
        "changed empty checkpoint manifest was reported as verified"
    );
    assert_eq!(reads.get(), 0);
    assert_eq!(snapshot(&job), before);
}

#[test]
fn prefix_validation_refuses_changed_source_geometry_before_pcm_reads() {
    let samples = 32 * RATE + 1;
    let f = Fixture::with_samples(samples);
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    let stop = AtomicBool::new(false);
    let mut store = dettato_queue::Store::open(&job, 1, false, identity(&job, samples)).unwrap();
    let mut exact = audio::SourceBytes::open(&f.bytes, &stop).unwrap();
    let info = receipt(samples, 0);
    let pcm = pcm_digest(
        &exact.read_range(info.context.clone(), &stop).unwrap(),
        &stop,
    )
    .unwrap();
    store.save(0, pcm, &[], &info).unwrap();
    store.validate_all(&mut exact, &stop).unwrap();
    let before = snapshot(&job);
    // The first 20-second context is byte-identical, but the tail and
    // segment count changed. A valid prefix cannot validate another source.
    let mut shorter = f.bytes[..f.bytes.len() - 2].to_vec();
    let size = shorter.len() as u32;
    shorter[4..8].copy_from_slice(&(size - 8).to_le_bytes());
    shorter[40..44].copy_from_slice(&(size - 44).to_le_bytes());
    let (mut changed, reads) = counted_source(shorter);
    assert!(
        store.validate_all(&mut changed, &stop).is_err(),
        "unchanged saved context accepted a source with a changed tail"
    );
    assert_eq!(reads.get(), 0, "geometry refusal performed PCM work");
    assert_eq!(snapshot(&job), before);
    // An empty cache must bind the sample clock too, even when both
    // sources have the same one-segment sample ranges.
    let short = Fixture::new();
    let root = queue(&short);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    let mut store = dettato_queue::Store::open(&job, 1, false, identity(&job, 2205)).unwrap();
    let mut other_rate = short.bytes.clone();
    other_rate[24..28].copy_from_slice(&44100u32.to_le_bytes());
    other_rate[28..32].copy_from_slice(&88200u32.to_le_bytes());
    let (mut changed, reads) = counted_source(other_rate);
    assert!(store.validate_all(&mut changed, &stop).is_err());
    assert_eq!(reads.get(), 0);
}

fn admission_child(root: &Path, attempt: u32, mode: &str) -> String {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "plan::recognition_queue::tests::dettato_recovery::admission_worker",
            "--ignored",
            "--nocapture",
        ])
        .env("PN_QUEUE_TEST_ROOT", root)
        .env("PN_QUEUE_TEST_ATTEMPT", attempt.to_string())
        .env("PN_QUEUE_TEST_CACHE_MODE", mode)
        .output()
        .unwrap();
    assert!(output.status.success(), "admission child failed");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn resume_admission_precedes_loading_models() {
    let f = Fixture::new();
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    dettato_queue::Store::open(&job, 1, false, identity(&job, 2205)).unwrap();
    fs::write(
        job.path.join(DIR).join(MANIFEST),
        b"old incompatible manifest",
    )
    .unwrap();
    cancel(&root, ID, 1).unwrap();
    retry(&root, ID, 1).unwrap();
    let before = snapshot(&job);
    for (attempt, mode) in [(2, "resume"), (3, "new")] {
        let output = admission_child(&root, attempt, mode);
        assert!(
            output.contains("checkpoint-error=refused;next=explicit-fresh-run")
                && !output.contains("model-error=unavailable"),
            "incompatible checkpoint reached the model loader before refusal"
        );
        assert_eq!(
            job.current(attempt).unwrap().status().unwrap(),
            Phase::Failed
        );
        assert_eq!(snapshot(&job), before);
        if attempt == 2 {
            retry(&root, ID, attempt).unwrap();
        }
    }
    assert_eq!(fs::read(job.path.join("input.wav")).unwrap(), f.bytes);
}

#[test]
fn missing_resume_is_refused_before_models() {
    let f = Fixture::new();
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    cancel(&root, ID, 1).unwrap();
    retry(&root, ID, 1).unwrap();
    let output = admission_child(&root, 2, "resume");
    assert!(
        output.contains("checkpoint-error=refused;next=explicit-fresh-run")
            && !output.contains("model-error=unavailable"),
        "missing resume checkpoint reached the model loader"
    );
    assert!(!job.path.join(DIR).exists());
    assert_eq!(job.current(2).unwrap().status().unwrap(), Phase::Failed);
}

#[test]
fn fresh_model_failure_creates_no_checkpoint() {
    let f = Fixture::new();
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    let output = admission_child(&root, 1, "new");
    assert!(output.contains("model-error=unavailable"));
    assert!(!job.path.join(DIR).exists());
    assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Failed);
}

#[test]
fn cancelled_worker_resumes_only_the_verified_prefix_and_refuses_changed_input() {
    let samples = 16 * RATE + 1;
    let f = Fixture::with_samples(samples);
    let root = queue(&f);
    let job = Queue::open(&root).unwrap().job(ID).unwrap();
    let mut worker = f.child_at(
        &root,
        "plan::recognition_queue::tests::dettato_checkpoint_worker",
        1,
    );
    let before = snapshot(&job);
    cancel(&root, ID, 1).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = worker.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Dettato worker ignored cancellation"
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Cancelled);
    assert_eq!(snapshot(&job), before);
    let first_attempt = job.path.join("attempts").join(attempt_name(1));
    assert!(!first_attempt.join(TRANSCRIPTION).exists());
    let first_outcome = fs::read(first_attempt.join("outcome.manifest")).unwrap();
    retry(&root, ID, 1).unwrap();

    let input = job.path.join("input.wav");
    let mut changed = f.bytes.clone();
    *changed.last_mut().unwrap() = 1;
    fs::write(&input, &changed).unwrap();
    assert!(
        run_verified_context(&root, ID, 2, EngineKind::Dettato, |_, _, _| {
            panic!("changed input reached resume work")
        })
        .is_err()
    );
    assert_eq!(job.current(2).unwrap().status().unwrap(), Phase::Queued);
    assert_eq!(fs::read(&input).unwrap(), changed);
    assert_eq!(snapshot(&job), before);
    fs::write(&input, &f.bytes).unwrap();

    let phase = run_verified_context(&root, ID, 2, EngineKind::Dettato, |job, input, stop| {
        let mut source = audio::SourceReader::open_reader(input, job.spec.bytes, stop).unwrap();
        let mut store = dettato_queue::Store::open(job, 2, true, identity(job, samples)).unwrap();
        store.validate_all(&mut source, stop).unwrap();
        assert_eq!(store.completed(), 1);
        let mut restored = 0;
        let mut created = 0;
        let song = pianino_recognition::dettato::stitch_at_rate(samples, RATE, stop, |chunk| {
            let index = chunk.core.start / (16 * RATE);
            let pcm = pcm_digest(&source.read_range(chunk.context.clone(), stop)?, stop)?;
            match store.read_cancellable(index, pcm, stop)? {
                Some((tracks, _)) => {
                    restored += 1;
                    Ok(tracks)
                }
                None => {
                    created += 1;
                    store.save_cancellable(index, pcm, &[], &receipt(samples, index), stop)?;
                    Ok(Vec::new())
                }
            }
        })
        .unwrap();
        assert_eq!((restored, created), (1, 1));
        assert_eq!(store.completed(), 2);
        Analysis::Dettato {
            samples,
            notes: song.notes.len(),
            output: song.midi_cancellable(stop).unwrap().unwrap(),
        }
    })
    .unwrap();
    assert_eq!(phase, Phase::Ready);
    check_result(&root, ID, 2).unwrap();
    let after = snapshot(&job);
    assert_eq!(after.len(), before.len() + 1);
    for (name, bytes) in before {
        assert_eq!(after.get(&name), Some(&bytes));
    }
    assert_eq!(
        fs::read(first_attempt.join("outcome.manifest")).unwrap(),
        first_outcome
    );
    assert_eq!(fs::read(input).unwrap(), f.bytes);
}

#[test]
#[ignore]
fn admission_worker() {
    let root = PathBuf::from(std::env::var_os("PN_QUEUE_TEST_ROOT").unwrap());
    let attempt = std::env::var("PN_QUEUE_TEST_ATTEMPT")
        .unwrap()
        .parse()
        .unwrap();
    let mode = std::env::var("PN_QUEUE_TEST_CACHE_MODE").unwrap();
    let resume = match mode.as_str() {
        "resume" => true,
        "new" => false,
        _ => panic!("invalid admission control"),
    };
    dettato_queue::run(
        &root,
        ID,
        attempt,
        &root.join("absent-models"),
        Some(resume),
    )
    .unwrap();
}
