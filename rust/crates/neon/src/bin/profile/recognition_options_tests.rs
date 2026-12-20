//! Actual durable queue/receipt tests. Synthetic note publication deliberately
//! tests lifecycle and concurrent ownership; it is not an inference oracle.
use super::*;
use pianino_recognition::options::{Milliseconds, Probability};

fn whole() -> Selection {
    Selection {
        start_us: 0,
        end_us: None,
    }
}
fn defaults() -> Options {
    Options::BasicPitch(BasicPitch::default())
}
fn planned(f: &Fixture, options: Options) -> RangePlan {
    range_plan_options(
        &Queue::open(&f.queue).unwrap(),
        &f.wav,
        whole(),
        Some(options),
    )
    .unwrap()
}
fn create(f: &Fixture, id: &str, options: Options) -> Job {
    let plan = planned(f, options);
    add_options(
        &f.queue,
        id,
        &f.wav,
        &hex(&plan.digest),
        whole(),
        Some(options),
    )
    .unwrap();
    Queue::open(&f.queue).unwrap().job(id).unwrap()
}

#[test]
fn options_are_canonical_immutable_and_part_of_approval_not_just_midi_digest() {
    let f = Fixture::new();
    let plan = planned(&f, defaults());
    let changed = Options::BasicPitch(BasicPitch {
        onset: Probability::new(0.75).unwrap(),
        minimum_ms: Milliseconds::new(80.5).unwrap(),
        ..BasicPitch::default()
    });
    let other = planned(&f, changed);
    assert_eq!(plan.prepared.bytes, other.prepared.bytes);
    assert_ne!(plan.digest, other.digest);
    assert!(
        add_options(
            &f.queue,
            OTHER,
            &f.wav,
            &hex(&plan.digest),
            whole(),
            Some(changed)
        )
        .is_err()
    );
    assert!(!f.queue.join("jobs").join(OTHER).exists());
    let job = create(&f, OTHER, defaults());
    let encoded = job.spec.encode();
    assert!(encoded.starts_with(b"PIANINO-RECOGNITION-JOB-4\n"));
    assert_eq!(Spec::decode(&encoded, OTHER).unwrap(), job.spec);
    let old = Queue::open(&f.queue).unwrap().job(ID).unwrap();
    assert!(old.spec.options.is_none());
    assert!(
        old.spec
            .encode()
            .starts_with(b"PIANINO-RECOGNITION-JOB-1\n")
    );
    let alternative = "00000000000000000000000000000090";
    let second = create(&f, alternative, changed);
    assert_eq!(job.spec.input, second.spec.input);
    assert_ne!(job.hash, second.hash);
    let text = String::from_utf8(encoded.clone()).unwrap();
    for bad in [
        text.replace("JOB-4", "JOB-5"),
        text.replace("JOB-4", "JOB-1"),
        text.replace(&defaults().encode(), &Options::default().encode()),
        text.replace("PNRO1:", "PNRO2:"),
        text.clone() + "options=unexpected\n",
    ] {
        assert!(Spec::decode(bad.as_bytes(), OTHER).is_err());
    }
    let mut changed_spec = job.spec.clone();
    changed_spec.options = Some(changed);
    fs::write(job.path.join("job.manifest"), changed_spec.encode()).unwrap();
    // Existing attempt markers remain bound to the original job hash.
    assert!(
        Queue::open(&f.queue)
            .unwrap()
            .job(OTHER)
            .unwrap()
            .current(1)
            .unwrap()
            .status()
            .is_err()
    );
    fs::write(job.path.join("job.manifest"), encoded).unwrap();
    assert_eq!(job.current(1).unwrap().status().unwrap(), Phase::Queued);
}

#[test]
fn checkpoint_identity_cannot_reuse_same_audio_with_altered_options() {
    use pianino_recognition::checkpoint::Identity;
    let f = Fixture::new();
    let job = create(&f, OTHER, defaults());
    let stop = AtomicBool::new(false);
    let pcm = audio::read_wav_bytes(&job.input().unwrap(), &stop).unwrap();
    let identity = Identity::new(job.hash, job.spec.input, &pcm, &stop).unwrap();
    let expected = identity.manifest().to_vec();
    drop(recognition_checkpoint::Store::open(&job, 1, false, identity).unwrap());
    let mut changed = job.spec.clone();
    changed.options = Some(Options::BasicPitch(BasicPitch {
        suppress_quiet_tail: false,
        ..BasicPitch::default()
    }));
    let mismatch = Identity::new(sha256(&changed.encode()), job.spec.input, &pcm, &stop).unwrap();
    assert_ne!(mismatch.manifest(), expected);
    assert!(recognition_checkpoint::Store::open(&job, 2, true, mismatch).is_err());
    let original = Identity::new(job.hash, job.spec.input, &pcm, &stop).unwrap();
    let restored = recognition_checkpoint::Store::open(&job, 2, true, original).unwrap();
    assert_eq!(restored.completed(), 0);
}

#[test]
fn job_four_preserves_wav_and_decoded_selection_provenance_for_each_engine() {
    for engine in [EngineKind::BasicPitch, EngineKind::Dettato] {
        let f = Fixture::with_samples(3 * 22050);
        let root = f.root.join("VersionedAudio");
        init_format(&root, engine, true).unwrap();
        let ogg = f.root.join("synthetic.ogg");
        fs::write(
            &ogg,
            include_bytes!("../../../../../fixtures/p09/stereo-22050.ogg"),
        )
        .unwrap();
        let queue = Queue::open(&root).unwrap();
        let options = Options::for_engine(engine.name()).unwrap();
        for (index, path) in [&f.wav, &ogg].into_iter().enumerate() {
            let request = Selection {
                start_us: 10_001,
                end_us: Some(75_001),
            };
            let plan = range_plan_options(&queue, path, request, Some(options)).unwrap();
            let id = format!("{:032x}", 100 + index);
            add_options(&root, &id, path, &hex(&plan.digest), request, Some(options)).unwrap();
            let job = queue.job(&id).unwrap();
            assert!(
                job.spec
                    .encode()
                    .starts_with(b"PIANINO-RECOGNITION-JOB-4\n")
            );
            assert_eq!(Spec::decode(&job.spec.encode(), &id).unwrap(), job.spec);
            assert_eq!(job.spec.options, Some(options));
            assert_eq!(job.input().unwrap(), plan.prepared.bytes);
            let source = job.spec.source.as_ref().unwrap();
            assert_eq!(source.request, request);
            assert_eq!(source.compressed.is_some(), index == 1);
            assert_eq!(source.hash, sha256(&fs::read(path).unwrap()));
        }
        let mut old = Queue::open(&f.queue).unwrap().job(ID).unwrap().spec;
        old.engine = engine;
        old.options = Some(options);
        assert!(old.source.is_none());
        assert_eq!(Spec::decode(&old.encode(), ID).unwrap(), old);
    }
}

#[test]
fn ready_actions_are_independent_of_another_real_owned_queue_worker() {
    let f = Fixture::new();
    let job = create(&f, OTHER, defaults());
    assert_eq!(
        run_context(
            &f.queue,
            OTHER,
            1,
            EngineKind::BasicPitch,
            |captured, _, _| {
                assert_eq!(captured.spec.options, Some(defaults()));
                recognized()
            }
        )
        .unwrap(),
        Phase::Ready
    );
    let attempt = job.current(1).unwrap();
    let result = attempt.ready().unwrap();
    let receipt = result.encode(job.hash, 1);
    let digest = hex(&result.result);
    let receipt_hash = hex(&sha256(&receipt));
    let destination = f.root.join("IndependentExport");
    assert!(result_export::export(&f.queue, OTHER, 1, &digest, &destination, None).is_err());
    assert!(!destination.exists());
    let (started, seen) = std::sync::mpsc::channel();
    let (release, finished) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let queue = &f.queue;
        let worker = scope.spawn(move || {
            run_with(queue, ID, 1, |_, _| {
                started.send(()).unwrap();
                finished.recv_timeout(Duration::from_secs(15)).unwrap();
                Analysis::Empty { samples: 2205 }
            })
            .unwrap()
        });
        seen.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(f.phase(1), Phase::Running);
        assert!(Queue::open(&f.queue).unwrap().lock().is_err());
        check_result(&f.queue, OTHER, 1).unwrap();
        result_export::export(
            &f.queue,
            OTHER,
            1,
            &digest,
            &destination,
            Some(&receipt_hash),
        )
        .unwrap();
        result_export::stage_audition(&f.queue, OTHER, 1, &digest, Some(&receipt_hash)).unwrap();
        assert!(!f.queue.join("studio-projects").exists());
        let immutable = f
            .queue
            .join("recognition-auditions")
            .join(format!("{OTHER}-1-{digest}"));
        result_export::check(&immutable, &receipt_hash).unwrap();
        // A second explicit listen reuses the same exact immutable image.
        result_export::stage_audition(&f.queue, OTHER, 1, &digest, Some(&receipt_hash)).unwrap();
        result_export::stage(&f.queue, OTHER, 1, &digest, Some(&receipt_hash)).unwrap();
        assert_eq!(f.phase(1), Phase::Running);
        assert_eq!(
            fs::read(attempt.path.join("outcome.manifest")).unwrap(),
            receipt
        );
        assert_eq!(
            fs::read(job.path.join("job.manifest")).unwrap(),
            job.spec.encode()
        );
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), Phase::NoNotes);
    });
    let binding = diagnostic_result_binding(&destination, &receipt_hash).unwrap();
    assert_eq!(
        (binding.job_id.as_str(), binding.attempt, binding.engine),
        (OTHER, 1, "basic-pitch")
    );
    assert_eq!(
        (binding.source_bytes, binding.source_sha256),
        (f.bytes.len() as u64, sha256(&f.bytes))
    );
    assert_eq!(
        (binding.input_bytes, binding.input_sha256),
        (job.spec.bytes, job.spec.input)
    );
    assert_eq!(binding.receipt, receipt);
    assert_eq!(sha256(&binding.midi), binding.midi_sha256);
    let offline = f.root.join("OfflineQueue");
    // The diagnostic binding owns bytes only. The fixture's Job and Attempt
    // still own Directory guards, which deliberately deny Windows rename.
    // Retire those live queue views before testing a detached offline export.
    #[cfg(windows)]
    assert_eq!(
        fs::rename(&f.queue, &offline).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    drop(attempt);
    drop(job);
    fs::rename(&f.queue, &offline).unwrap();
    assert!(!f.queue.exists());
    diagnostic_result_binding(&destination, &receipt_hash).unwrap();
    fs::write(destination.join("extra.txt"), b"foreign").unwrap();
    assert!(diagnostic_result_binding(&destination, &receipt_hash).is_err());
}

#[test]
fn audition_rejects_mutated_or_foreign_copy_without_overwriting_it() {
    let f = Fixture::new();
    let job = create(&f, OTHER, defaults());
    run_context(&f.queue, OTHER, 1, EngineKind::BasicPitch, |_, _, _| {
        recognized()
    })
    .unwrap();
    let result = job.current(1).unwrap().ready().unwrap();
    let digest = hex(&result.result);
    let receipt = hex(&sha256(&result.encode(job.hash, 1)));
    result_export::stage_audition(&f.queue, OTHER, 1, &digest, Some(&receipt)).unwrap();
    let copy = f
        .queue
        .join("recognition-auditions")
        .join(format!("{OTHER}-1-{digest}"));
    let original = fs::read(copy.join(TRANSCRIPTION)).unwrap();
    fs::write(copy.join(TRANSCRIPTION), b"changed").unwrap();
    assert!(result_export::stage_audition(&f.queue, OTHER, 1, &digest, Some(&receipt)).is_err());
    assert_eq!(fs::read(copy.join(TRANSCRIPTION)).unwrap(), b"changed");
    assert_eq!(
        fs::read(job.current(1).unwrap().path.join(TRANSCRIPTION)).unwrap(),
        original
    );
}
