//! Exercise the real queue publication/export/staging with the existing
//! small writer golden cases. No model, audio endpoint or new inference.
use super::super::payload::StudioMode;
use super::*;

#[path = "recognition_result_source_tests.rs"]
mod source_specs;

fn note(start: f64, end: f64, pitch: u8, velocity: u8) -> pianino_recognition::Note {
    pianino_recognition::Note {
        start: start / 9600.,
        end: end / 9600.,
        pitch,
        velocity,
    }
}
fn instrument(program: u8, note: pianino_recognition::Note) -> writer::InstrumentNote<'static> {
    writer::InstrumentNote {
        program,
        note,
        drum: false,
        name: None,
    }
}
fn rows(programs: u8) -> Vec<writer::InstrumentNote<'static>> {
    let mut rows: Vec<_> = (0..programs)
        .rev()
        .map(|p| {
            let start = f64::from(p) * 10.;
            instrument(p, note(start, start + 7., 60 + p, 80 + p))
        })
        .collect();
    if programs == 16 {
        rows.extend([
            instrument(0, note(3., 15., 60, 92)),
            instrument(15, note(14., 21., 60, 105)),
            instrument(8, note(21., 28., 60, 21)),
        ]);
    }
    rows.extend([
        writer::InstrumentNote {
            drum: true,
            name: Some("Ударные"),
            ..instrument(117, note(0., 15., 38, 81))
        },
        writer::InstrumentNote {
            drum: true,
            ..instrument(48, note(15., 20., 38, 90))
        },
    ]);
    rows
}

struct Ready {
    _fixture: Fixture,
    root: PathBuf,
    attempt: PathBuf,
    job: Digest,
    full: Vec<u8>,
    projection: Option<Vec<u8>>,
    outcome: Outcome,
    receipt: Vec<u8>,
}
impl Ready {
    fn new(programs: u8) -> Self {
        let fixture = Fixture::with_samples(44_100);
        let root = fixture.root.join("Dettato");
        init_kind(&root, EngineKind::Dettato).unwrap();
        add(&root, ID, &fixture.wav, &hex(&sha256(&fixture.bytes))).unwrap();
        let rows = rows(programs);
        let output = writer::dettato(&rows, 2.).unwrap();
        let full = output.transcription.clone();
        let projection = output.studio.clone();
        assert_eq!(
            run_context(&root, ID, 1, EngineKind::Dettato, |_, _, _| {
                Analysis::Dettato {
                    samples: 44_100,
                    notes: rows.len(),
                    output,
                }
            })
            .unwrap(),
            Phase::Ready
        );
        let queue = Queue::open(&root).unwrap();
        let job = queue.job(ID).unwrap();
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

    fn digest(&self) -> String {
        hex(&sha256(&self.full))
    }
    fn receipt_digest(&self) -> String {
        hex(&sha256(&self.receipt))
    }
    fn target(&self, name: &str) -> PathBuf {
        self._fixture.root.join(name)
    }
    fn working(&self, n: u32) -> PathBuf {
        self.root
            .join("studio-projects")
            .join(format!("{ID}-1-{}", self.digest()))
            .join(format!("open-{n:08}"))
    }
}

#[test]
fn full_and_piano_results_survive_publication_export_and_two_editable_opens() {
    let ready = Ready::new(16);
    assert_eq!(
        ready.digest(),
        "560e1d46ac5882c226b9c29101faf3c7a25e89be2f7f5c79284a5a24d1b5e4d9"
    );
    let piano = ready.projection.as_ref().unwrap();
    assert_eq!(
        hex(&sha256(piano)),
        "f0845cb5be53f80bfec1bbf178c7334a1a765f414378e0c78696bc4f1998c53c"
    );
    let studio = ready.outcome.studio.unwrap();
    assert_eq!(
        (studio.mode, studio.melodic, studio.notes, studio.merged),
        (StudioMode::Projection, 19, 17, 2)
    );
    assert!(
        ready
            .receipt
            .starts_with(b"PIANINO-RECOGNITION-OUTCOME-2\n")
    );
    let export = ready.target("Export");
    assert!(result_export::export(&ready.root, ID, 1, &ready.digest(), &export, None).is_err());
    assert!(result_export::stage(&ready.root, ID, 1, &ready.digest(), None).is_err());
    assert!(!export.exists() && !ready.root.join("studio-results").exists());
    let receipt = ready.receipt_digest();
    result_export::export(&ready.root, ID, 1, &ready.digest(), &export, Some(&receipt)).unwrap();
    assert_eq!(fs::read_dir(&export).unwrap().count(), 4);
    assert_eq!(fs::read(export.join(TRANSCRIPTION)).unwrap(), ready.full);
    assert_eq!(fs::read(export.join(STUDIO_MIDI)).unwrap(), *piano);
    assert_eq!(
        fs::read(export.join("recognition-result.manifest")).unwrap(),
        ready.receipt
    );
    result_export::check(&export, &receipt).unwrap();
    result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).unwrap();
    let working = ready.working(1);
    assert_eq!(fs::read_dir(&working).unwrap().count(), 4);
    result_export::check(&working, &receipt).unwrap();
    let selected =
        pianino_midi::Project::new(&fs::read(working.join(STUDIO_MIDI)).unwrap()).unwrap();
    assert_eq!(selected.song().notes.len(), 17);
    assert!(
        selected
            .song()
            .notes
            .iter()
            .all(|n| n.port == 0 && n.channel == 0)
    );
    let original = pianino_midi::parse(&fs::read(working.join(TRANSCRIPTION)).unwrap()).unwrap();
    assert_eq!((original.notes.len(), original.track_count), (21, 18));
    assert!(original.notes.iter().any(|n| n.port == 1));
    let saved = pianino_midi::project_file::encode_layers(&selected, [None, None], 0, "studio.mid")
        .unwrap();
    fs::write(working.join("studio.pianino"), &saved).unwrap();
    result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).unwrap();
    assert_eq!(fs::read(working.join("studio.pianino")).unwrap(), saved);
    assert!(!ready.working(2).join("studio.pianino").exists());
    assert_eq!(
        fs::read(ready.working(2).join(STUDIO_MIDI)).unwrap(),
        *piano
    );
    assert_eq!(
        fs::read(ready.attempt.join(TRANSCRIPTION)).unwrap(),
        ready.full
    );
    assert_eq!(
        fs::read(ready.attempt.join("outcome.manifest")).unwrap(),
        ready.receipt
    );
    // The detached export does not depend on the queue or original audio.
    let offline = ready.target("Offline");
    fs::rename(&ready.root, &offline).unwrap();
    result_export::check(&export, &receipt).unwrap();
}

#[test]
fn drums_remain_exportable_and_fifteen_programs_use_the_original() {
    for programs in [0, 15] {
        let ready = Ready::new(programs);
        assert!(ready.projection.is_none());
        let files = ResultFiles::read(&ready.outcome, &ready.attempt).unwrap();
        assert_eq!(files.studio.melodic, u64::from(programs));
        let receipt = ready.receipt_digest();
        let export = ready.target("Export");
        result_export::export(&ready.root, ID, 1, &ready.digest(), &export, Some(&receipt))
            .unwrap();
        result_export::check(&export, &receipt).unwrap();
        assert_eq!(fs::read_dir(export).unwrap().count(), 3);
        if programs == 0 {
            assert_eq!(files.studio.mode, StudioMode::Drums);
            assert!(files.selected().unwrap_err().contains("только ударные"));
            assert!(
                result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt))
                    .unwrap_err()
                    .contains("только ударные")
            );
            assert!(!ready.root.join("studio-results").exists());
            assert!(!ready.root.join("studio-projects").exists());
        } else {
            assert_eq!(files.studio.mode, StudioMode::Original);
            result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).unwrap();
            assert_eq!(
                fs::read(ready.working(1).join(TRANSCRIPTION)).unwrap(),
                ready.full
            );
            assert!(!ready.working(1).join(STUDIO_MIDI).exists());
        }
    }
}

#[test]
fn legacy_dettato_stays_v1_and_never_invents_a_missing_projection() {
    for programs in [0, 1, 16] {
        let ready = Ready::new(programs);
        let legacy = Outcome {
            studio: None,
            ..ready.outcome
        };
        let bytes = legacy.encode(ready.job, 1);
        fs::write(ready.attempt.join("outcome.manifest"), &bytes).unwrap();
        if ready.projection.is_some() {
            fs::remove_file(ready.attempt.join(STUDIO_MIDI)).unwrap();
        }
        let decoded = Outcome::decode(&bytes, ready.job, 1, EngineKind::Dettato).unwrap();
        assert_eq!(decoded, legacy);
        assert_eq!(decoded.encode(ready.job, 1), bytes);
        check_result(&ready.root, ID, 1).unwrap();
        let files = ResultFiles::read(&decoded, &ready.attempt).unwrap();
        let export = ready.target("LegacyExport");
        result_export::export(&ready.root, ID, 1, &ready.digest(), &export, None).unwrap();
        result_export::check(&export, &hex(&sha256(&bytes))).unwrap();
        assert_eq!(
            fs::read(export.join("recognition-result.manifest")).unwrap(),
            bytes
        );
        if programs == 1 {
            result_export::stage(&ready.root, ID, 1, &ready.digest(), None).unwrap();
            assert_eq!(fs::read_dir(ready.working(1)).unwrap().count(), 1);
        } else {
            assert!(files.selected().is_err());
            let reason =
                result_export::stage(&ready.root, ID, 1, &ready.digest(), None).unwrap_err();
            assert!(reason.contains(if programs == 0 {
                "только ударные"
            } else {
                "не содержит проекцию"
            }));
            assert!(!ready.root.join("studio-projects").exists());
        }
        assert_eq!(
            fs::read(ready.attempt.join("outcome.manifest")).unwrap(),
            bytes
        );
        assert_eq!(
            fs::read(ready.attempt.join(TRANSCRIPTION)).unwrap(),
            ready.full
        );
        assert!(!ready.attempt.join(STUDIO_MIDI).exists());
    }
}

#[test]
fn changed_or_missing_projection_and_recomputed_receipt_cannot_use_old_selection() {
    let ready = Ready::new(16);
    let receipt = ready.receipt_digest();
    let path = ready.attempt.join(STUDIO_MIDI);
    let projection = ready.projection.as_ref().unwrap();
    let export = ready.target("Rejected");
    fs::remove_file(&path).unwrap();
    assert!(check_result(&ready.root, ID, 1).is_err());
    assert!(result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).is_err());
    fs::write(&path, b"damaged").unwrap();
    assert!(
        result_export::export(&ready.root, ID, 1, &ready.digest(), &export, Some(&receipt))
            .is_err()
    );
    let mut changed = projection.clone();
    let at = changed
        .windows(3)
        .position(|bytes| bytes[0] == 0x90 && bytes[1] == 60)
        .unwrap();
    changed[at + 2] -= 1;
    assert_eq!(pianino_midi::parse(&changed).unwrap().notes.len(), 17);
    fs::write(&path, &changed).unwrap();
    assert!(check_result(&ready.root, ID, 1).is_err());
    let mut replaced = ready.outcome.clone();
    replaced.studio.as_mut().unwrap().result = sha256(&changed);
    let replaced_receipt = replaced.encode(ready.job, 1);
    fs::write(ready.attempt.join("outcome.manifest"), &replaced_receipt).unwrap();
    // An internally consistent replacement still cannot satisfy a previously
    // captured action, even while the full original MIDI remains identical.
    check_result(&ready.root, ID, 1).unwrap();
    assert_ne!(sha256(&replaced_receipt), sha256(&ready.receipt));
    assert!(result_export::stage(&ready.root, ID, 1, &ready.digest(), Some(&receipt)).is_err());
    assert!(
        result_export::export(&ready.root, ID, 1, &ready.digest(), &export, Some(&receipt))
            .is_err()
    );
    assert!(!export.exists() && !ready.root.join("studio-projects").exists());
    assert_eq!(
        fs::read(ready.attempt.join(TRANSCRIPTION)).unwrap(),
        ready.full
    );
    assert_eq!(fs::read(path).unwrap(), changed);
}

#[test]
fn v2_header_bounds_and_cross_representation_claims_are_strict_without_big_allocations() {
    let ready = Ready::new(16);
    let text = String::from_utf8(ready.receipt.clone()).unwrap();
    for altered in [
        text.replace("studio.notes=17", "studio.notes=200001"),
        text.replace("melodic.notes=19", "melodic.notes=22"),
        text.replace("studio.merged-unisons=2", "studio.merged-unisons=19"),
        text.replace("studio.mode=projection", "studio.mode=original"),
        text.replace("studio.mode=projection", "studio.mode=unavailable-drums"),
        text.replace(
            "studio.mode=projection",
            "studio.mode=unavailable-legacy-projection",
        ),
        text.replace("studio.bytes=", "studio.bytes=999999999999"),
        text.replace("attempt=1", "attempt=01"),
        text.replace('\n', "\r\n"),
        format!("{text}studio.file=../other.mid\n"),
    ] {
        assert!(Outcome::decode(altered.as_bytes(), ready.job, 1, EngineKind::Dettato).is_err());
    }
    assert!(Outcome::decode(&ready.receipt, ready.job, 1, EngineKind::BasicPitch).is_err());
    assert!(Outcome::decode(&ready.receipt, [9; 32], 1, EngineKind::Dettato).is_err());
    assert!(Outcome::decode(&ready.receipt, ready.job, 2, EngineKind::Dettato).is_err());
}

/// Long, deterministic writer-only fixture for cancellation after a real
/// partial PCM file appears. No additional model inference or endpoint.
#[test]
#[ignore = "requires a new explicit PIANINO_WAV_CANCEL_FIXTURE_DIR"]
fn publish_wav_cancel_fixture() {
    let root = PathBuf::from(
        std::env::var_os("PIANINO_WAV_CANCEL_FIXTURE_DIR").expect("explicit cancellation fixture"),
    );
    first_start::isolated(&root).unwrap();
    assert_eq!(state(&root), State::Missing);
    let fixture = Fixture::with_samples(120 * 22_050);
    let frames = 120 * 22_050;
    init_kind(&root, EngineKind::Dettato).unwrap();
    add(&root, ID, &fixture.wav, &hex(&sha256(&fixture.bytes))).unwrap();
    let rows: Vec<_> = (24..88)
        .map(|pitch| instrument(0, note(0., 119. * 9600., pitch, 32)))
        .collect();
    let output = writer::dettato(&rows, 120.).unwrap();
    assert_eq!(
        run_context(&root, ID, 1, EngineKind::Dettato, |_, _, _| {
            Analysis::Dettato {
                samples: frames,
                notes: rows.len(),
                output,
            }
        })
        .unwrap(),
        Phase::Ready
    );
    check_result(&root, ID, 1).unwrap();
}

/// Explicit native-proof preparation only. The ordinary profile worker and
/// Studio consume these queues unchanged; no model or app UI hook is used.
#[test]
#[ignore = "requires a new explicit PIANINO_DUAL_RESULT_FIXTURE_DIR"]
fn publish_native_fixture() {
    let output = PathBuf::from(
        std::env::var_os("PIANINO_DUAL_RESULT_FIXTURE_DIR").expect("explicit fixture output"),
    );
    assert!(output.is_absolute());
    first_start::isolated(&output).unwrap();
    assert_eq!(state(&output), State::Missing);
    fs::create_dir(&output).unwrap();
    let fixture = Fixture::with_samples(88_200);
    let mut wav = fixture.bytes.clone();
    // Two seconds of explicit synthetic silence, PCM16 mono at 44,100 Hz.
    // This source is bound by the real queue; recognized notes below are the
    // small writer fixture and never claimed to be model inference output.
    wav[24..28].copy_from_slice(&44_100u32.to_le_bytes());
    wav[28..32].copy_from_slice(&88_200u32.to_le_bytes());
    let source = output.join("synthetic-silence.wav");
    bundle::create(&source, &wav).unwrap();
    let source_hash = hex(&sha256(&wav));
    bundle::create(&output.join("native-fixture.manifest"), format!("PIANINO-DUAL-RESULT-FIXTURE-1\ninference=none\nproducer=cfg-test-writer-queue\nsource.bytes={}\nsource.sha256={source_hash}\n", wav.len()).as_bytes()).unwrap();
    for (name, programs) in [("Multiport", 16), ("Drums", 0)] {
        let root = output.join(name);
        init_kind(&root, EngineKind::Dettato).unwrap();
        add(&root, ID, &source, &source_hash).unwrap();
        let rows = rows(programs);
        let notes = rows.len();
        let output = writer::dettato(&rows, 2.).unwrap();
        assert_eq!(
            run_context(&root, ID, 1, EngineKind::Dettato, |_, _, _| {
                Analysis::Dettato {
                    samples: 88_200,
                    notes,
                    output,
                }
            })
            .unwrap(),
            Phase::Ready
        );
        println!("fixture={name}");
        check_result(&root, ID, 1).unwrap();
    }
}

fn recognition_wav_test_bank() -> pianino_preview::bank::Bank {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (lo, hi, polarity) in [(1, 80, 1_i16), (81, 127, -1_i16)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for n in [first, last, first, lo, hi, 1, 5, 6] {
                bytes.extend(n.to_le_bytes());
            }
            bytes.extend(0.0_f64.to_le_bytes());
            bytes.extend(1.0_f64.to_le_bytes());
            for sample in [4096_i16, 8192, 16384, -8192, -16384, 24576] {
                bytes.extend((sample * polarity).to_le_bytes());
            }
        }
    }
    pianino_preview::bank::Bank::decode(&bytes).unwrap()
}

#[test]
fn recognition_wav_exports_full_multiport_and_drums_without_changing_ready() {
    let bank = recognition_wav_test_bank();
    let stop = AtomicBool::new(false);
    for programs in [16, 0] {
        let ready = Ready::new(programs);
        let digest = ready.digest();
        let outcome = ready.receipt_digest();
        let output = ready.target("Full.wav");
        let request = result_export::ArchiveWavRequest {
            root: &ready.root,
            id: ID,
            attempt: 1,
            expected: &digest,
            outcome: &outcome,
            output: &output,
            tone: pianino_preview::Tone::Classic,
        };
        let report = result_export::render_wav(&request, &bank, &stop).unwrap();
        assert_eq!(report.notes, ready.outcome.notes as usize);
        assert_eq!(report.routes, usize::from(programs) + 1);
        assert_eq!(report.ports, if programs == 16 { 2 } else { 1 });
        let raw = fs::read(&output).unwrap();
        assert_eq!(raw.len(), 44 + report.frames as usize * 4);
        assert_eq!(&raw[..4], b"RIFF");
        assert_eq!(&raw[22..24], &2_u16.to_le_bytes());
        assert_eq!(&raw[24..28], &44_100_u32.to_le_bytes());
        assert_eq!(&raw[34..36], &16_u16.to_le_bytes());
        assert!(report.peak <= 29_491 && report.nonzero_samples > 0);
        assert!(result_export::render_wav(&request, &bank, &stop).is_err());
        assert_eq!(fs::read(&output).unwrap(), raw);
        assert_eq!(
            fs::read(ready.attempt.join(TRANSCRIPTION)).unwrap(),
            ready.full
        );
        assert_eq!(
            fs::read(ready.attempt.join("outcome.manifest")).unwrap(),
            ready.receipt
        );
        assert!(!output.with_extension("wav.partial").exists());
        if let Some(projection) = &ready.projection {
            assert!(report.notes > pianino_midi::parse(projection).unwrap().notes.len());
            assert_eq!(
                fs::read(ready.attempt.join(STUDIO_MIDI)).unwrap(),
                *projection
            );
        }
    }
}

#[test]
fn recognition_wav_refuses_stale_result_protected_path_and_cancel() {
    let ready = Ready::new(16);
    let bank = recognition_wav_test_bank();
    let stop = AtomicBool::new(false);
    let digest = ready.digest();
    let outcome = ready.receipt_digest();
    let invalid = "0".repeat(64);
    let output = ready.target("Denied.wav");
    let protected = ready.root.join("Denied.wav");
    let mut request = result_export::ArchiveWavRequest {
        root: &ready.root,
        id: ID,
        attempt: 1,
        expected: &digest,
        outcome: &invalid,
        output: &output,
        tone: pianino_preview::Tone::Expressive,
    };
    assert!(result_export::render_wav(&request, &bank, &stop).is_err());
    request.outcome = &outcome;
    request.expected = &invalid;
    assert!(result_export::render_wav(&request, &bank, &stop).is_err());
    request.expected = &digest;
    request.attempt = 2;
    assert!(result_export::render_wav(&request, &bank, &stop).is_err());
    request.attempt = 1;
    request.output = &protected;
    assert!(result_export::render_wav(&request, &bank, &stop).is_err());
    request.output = &output;
    stop.store(true, Ordering::Release);
    assert_eq!(
        result_export::render_wav(&request, &bank, &stop).unwrap_err(),
        pianino_preview::wav::CANCELLED
    );
    assert!(
        !output.exists() && !protected.exists() && !output.with_extension("wav.partial").exists()
    );
    assert_eq!(
        fs::read(ready.attempt.join(TRANSCRIPTION)).unwrap(),
        ready.full
    );
    assert_eq!(
        fs::read(ready.attempt.join("outcome.manifest")).unwrap(),
        ready.receipt
    );
}
