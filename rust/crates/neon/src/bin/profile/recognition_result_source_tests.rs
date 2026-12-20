//! Real source selection/decoding and queue/result publication, with the
//! existing deterministic writer fixture standing in for expensive inference.
//! A detached result preserves the canonical source specification, not audio.
use super::*;

#[derive(Clone, Copy)]
enum Source {
    WavRange,
    VorbisRange,
    #[cfg(windows)]
    Mp3,
    #[cfg(windows)]
    Flac,
}

impl Source {
    fn compressed(self) -> Option<(&'static str, &'static [u8])> {
        match self {
            Self::WavRange => None,
            Self::VorbisRange => Some((
                "ogg",
                include_bytes!("../../../../../fixtures/p09/stereo-22050.ogg"),
            )),
            #[cfg(windows)]
            Self::Mp3 => Some((
                "mp3",
                include_bytes!("../../../../../fixtures/p09/synthetic.mp3"),
            )),
            #[cfg(windows)]
            Self::Flac => Some((
                "flac",
                include_bytes!("../../../../../fixtures/p09/synthetic.flac"),
            )),
        }
    }

    fn selection(self) -> Selection {
        match self {
            Self::WavRange => Selection {
                start_us: 1_000_000,
                end_us: Some(2_000_000),
            },
            Self::VorbisRange => Selection {
                start_us: 10_001,
                end_us: Some(750_001),
            },
            #[cfg(windows)]
            Self::Mp3 | Self::Flac => Selection {
                start_us: 0,
                end_us: None,
            },
        }
    }
}

impl Ready {
    fn selected(source: Source, engine: EngineKind) -> Self {
        let fixture = Fixture::with_samples(3 * 22_050);
        let root = fixture.root.join("Selected");
        init_format(&root, engine, source.compressed().is_some()).unwrap();
        let path = if let Some((extension, bytes)) = source.compressed() {
            let path = fixture.root.join(format!("selected-source.{extension}"));
            fs::write(&path, bytes).unwrap();
            path
        } else {
            fixture.wav.clone()
        };
        let selection = source.selection();
        let plan = range_plan(&Queue::open(&root).unwrap(), &path, selection).unwrap();
        let span = &plan.spec.source.as_ref().unwrap().span;
        let duration = (span.end - span.first) as f64 / f64::from(span.rate);
        let samples = engine.validate(&plan.prepared.bytes).unwrap();
        let expected_input = plan.prepared.bytes.clone();
        add_range(&root, ID, &path, &hex(&plan.digest), selection).unwrap();
        let (full, projection, analysis) = match engine {
            EngineKind::BasicPitch => {
                let notes = [note(0., 240., 60, 70)];
                let midi = writer::basic(&notes, duration).unwrap();
                (
                    midi.clone(),
                    None,
                    Analysis::Notes {
                        samples,
                        notes: notes.len(),
                        midi,
                    },
                )
            }
            EngineKind::Dettato => {
                let rows = rows(16);
                let output = writer::dettato(&rows, duration).unwrap();
                (
                    output.transcription.clone(),
                    output.studio.clone(),
                    Analysis::Dettato {
                        samples,
                        notes: rows.len(),
                        output,
                    },
                )
            }
        };
        assert_eq!(
            run_context(&root, ID, 1, engine, |_, input, _| {
                assert_eq!(input, expected_input);
                analysis
            })
            .unwrap(),
            Phase::Ready
        );
        let job = Queue::open(&root).unwrap().job(ID).unwrap();
        let attempt = job.current(1).unwrap();
        let outcome = attempt.ready().unwrap();
        let receipt = fs::read(attempt.path.join("outcome.manifest")).unwrap();
        Self {
            _fixture: fixture,
            root,
            attempt: attempt.path,
            job: job.hash,
            full,
            projection,
            outcome,
            receipt,
        }
    }
}

fn roundtrip(source: Source, engine: EngineKind) {
    let ready = Ready::selected(source, engine);
    let job = Queue::open(&ready.root).unwrap().job(ID).unwrap();
    let spec = job.spec.encode();
    let version = if source.compressed().is_some() { 3 } else { 2 };
    assert!(spec.starts_with(format!("PIANINO-RECOGNITION-JOB-{version}\n").as_bytes()));
    let input = job.input().unwrap();
    let source_name = job
        .spec
        .source
        .as_ref()
        .unwrap()
        .compressed
        .map_or("source.wav", |format| format.codec.filename());
    let original = fs::read(job.path.join(source_name)).unwrap();
    let export = ready.target("Detached");
    let receipt = ready.receipt_digest();
    result_export::export(&ready.root, ID, 1, &ready.digest(), &export, Some(&receipt)).unwrap();
    result_export::check(&export, &receipt).unwrap();
    assert_eq!(fs::read(export.join("job.manifest")).unwrap(), spec);
    assert_eq!(fs::read(export.join(TRANSCRIPTION)).unwrap(), ready.full);
    let mut expected = vec!["job.manifest", "recognition-result.manifest", TRANSCRIPTION];
    if let Some(projection) = &ready.projection {
        expected.push(STUDIO_MIDI);
        assert_eq!(fs::read(export.join(STUDIO_MIDI)).unwrap(), *projection);
    }
    expected.sort_unstable();
    let mut actual: Vec<_> = fs::read_dir(&export)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    actual.sort_unstable();
    assert_eq!(actual, expected);
    result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).unwrap();
    let first = ready.working(1);
    let selected_name = ready
        .projection
        .as_ref()
        .map_or(TRANSCRIPTION, |_| STUDIO_MIDI);
    assert_eq!(
        fs::read(first.join(selected_name)).unwrap(),
        *ready.projection.as_ref().unwrap_or(&ready.full)
    );
    if ready.outcome.studio.is_some() {
        result_export::check(&first, &receipt).unwrap();
        assert_eq!(fs::read(first.join("job.manifest")).unwrap(), spec);
    }
    let edited = b"existing user's working document";
    fs::write(first.join("studio.pianino"), edited).unwrap();
    result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).unwrap();
    assert_eq!(fs::read(first.join("studio.pianino")).unwrap(), edited);
    assert!(!ready.working(2).join("studio.pianino").exists());
    assert_eq!(
        fs::read(ready.working(2).join(selected_name)).unwrap(),
        fs::read(first.join(selected_name)).unwrap()
    );
    assert_eq!(job.input().unwrap(), input);
    assert_eq!(fs::read(job.path.join(source_name)).unwrap(), original);
    assert_eq!(fs::read(job.path.join("job.manifest")).unwrap(), spec);
    assert_eq!(
        fs::read(ready.attempt.join("outcome.manifest")).unwrap(),
        ready.receipt
    );
    drop(job); // Release Windows directory handles before moving the queue.
    fs::rename(&ready.root, ready.target("QueueOffline")).unwrap();
    result_export::check(&export, &receipt).unwrap();
}

#[test]
fn selected_wav_results_export_and_stage_for_both_engines() {
    for engine in [EngineKind::BasicPitch, EngineKind::Dettato] {
        roundtrip(Source::WavRange, engine);
    }
}

#[test]
fn compressed_results_export_and_stage_for_both_engines() {
    for engine in [EngineKind::BasicPitch, EngineKind::Dettato] {
        roundtrip(Source::VorbisRange, engine);
    }
}

#[cfg(windows)]
#[test]
fn native_mp3_and_flac_results_export_and_stage_for_both_engines() {
    for source in [Source::Mp3, Source::Flac] {
        for engine in [EngineKind::BasicPitch, EngineKind::Dettato] {
            roundtrip(source, engine);
        }
    }
}

#[test]
fn detached_unknown_or_malformed_source_spec_is_refused_with_rebound_receipt() {
    for source in [Source::WavRange, Source::VorbisRange] {
        let ready = Ready::selected(source, EngineKind::Dettato);
        let export = ready.target("Malformed");
        result_export::export(
            &ready.root,
            ID,
            1,
            &ready.digest(),
            &export,
            Some(&ready.receipt_digest()),
        )
        .unwrap();
        let spec = fs::read_to_string(export.join("job.manifest")).unwrap();
        let header = spec.lines().next().unwrap();
        let mut changed = vec![
            spec.replacen(header, "PIANINO-RECOGNITION-JOB-4", 1),
            spec.replacen(header, "PIANINO-RECOGNITION-JOB-1", 1),
            spec.replace("source.rate=22050", "source.rate=0"),
            spec.replace("selection.first-frame=", "selection.first-frame=-"),
            format!("{spec}source.path=../private-source.wav\n"),
            spec.replace('\n', "\r\n"),
        ];
        if source.compressed().is_some() {
            changed.extend([
                spec.replace("source.channels=2", "source.channels=3"),
                spec.replace("source.codec=ogg-vorbis", "source.codec=mp3"),
                spec.replace("source.decoder=lewton-native-float-v1\n", ""),
            ]);
        }
        for malformed in changed {
            assert_ne!(malformed, spec);
            // Rebind all outer hashes, so refusal must come from the actual
            // source contract rather than an incidental receipt mismatch.
            let receipt = ready.outcome.encode(sha256(malformed.as_bytes()), 1);
            fs::write(export.join("job.manifest"), &malformed).unwrap();
            fs::write(export.join("recognition-result.manifest"), &receipt).unwrap();
            assert!(result_export::check(&export, &hex(&sha256(&receipt))).is_err());
            assert_eq!(
                fs::read(export.join("job.manifest")).unwrap(),
                malformed.as_bytes()
            );
            assert_eq!(fs::read(export.join(TRANSCRIPTION)).unwrap(), ready.full);
        }
    }
}

#[test]
fn changed_selected_source_cannot_publish_or_stage_a_new_result() {
    for source in [Source::WavRange, Source::VorbisRange] {
        let ready = Ready::selected(source, EngineKind::Dettato);
        let export = ready.target("BeforeChange");
        let receipt = ready.receipt_digest();
        result_export::export(&ready.root, ID, 1, &ready.digest(), &export, Some(&receipt))
            .unwrap();
        result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).unwrap();
        let job = Queue::open(&ready.root).unwrap().job(ID).unwrap();
        let name = if source.compressed().is_some() {
            "source.ogg"
        } else {
            "source.wav"
        };
        let path = job.path.join(name);
        let mut bytes = fs::read(&path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&path, &bytes).unwrap();
        let rejected = ready.target("AfterChange");
        assert!(
            result_export::export(
                &ready.root,
                ID,
                1,
                &ready.digest(),
                &rejected,
                Some(&receipt)
            )
            .is_err()
        );
        assert!(result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).is_err());
        assert!(!rejected.exists() && !ready.working(2).exists());
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(
            fs::read(ready.working(1).join(TRANSCRIPTION)).unwrap(),
            ready.full
        );
        result_export::check(&export, &receipt).unwrap();
    }
}
