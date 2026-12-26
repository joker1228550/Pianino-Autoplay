use super::*;
use pianino_output::loopback::{Take, trace::Note};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);
struct Fixture {
    parent: PathBuf,
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let parent = std::env::temp_dir().join(format!(
            "pianino-audio-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&parent).unwrap();
        let root = parent.join("1234567890abcdef1234567890abcdef");
        Self { parent, root }
    }
    fn session(&self) -> Session {
        Session::begin(CapturePlan::new(self.root.clone(), "fixture endpoint".into(), 1).unwrap())
            .unwrap()
    }
    fn record(&self, silent: bool) -> Inspection {
        let mut take = Take::new(1).unwrap();
        let bytes = if silent {
            vec![0; 400]
        } else {
            [1, 0, 1, 0].repeat(100)
        };
        take.push(0, 12_000, 100, 0, &bytes).unwrap();
        let recording = take
            .finish(
                "1234567890abcdef1234567890abcdef",
                "fixture endpoint",
                true,
                false,
            )
            .unwrap();
        self.session()
            .finish(
                Some(recording),
                "stopped",
                10_000,
                1_000_000,
                Snapshot {
                    notes: vec![Note {
                        session: 1,
                        pitch: 60,
                        down: true,
                        qpc: 13_000,
                    }],
                    lost: 0,
                },
            )
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.parent).unwrap();
    }
}
fn binding(take: &Inspection) -> AnalysisBinding {
    let midi = include_bytes!("../../../../fixtures/neon-etude.mid").to_vec();
    let wav = take.wav.as_ref().unwrap();
    AnalysisBinding {
        engine: "dettato-native",
        input_sha256: sha256(wav),
        input_bytes: wav.len() as u64,
        source_sha256: sha256(wav),
        source_bytes: wav.len() as u64,
        midi_sha256: sha256(&midi),
        midi,
        receipt: b"domain fixture; not a native recognition receipt".to_vec(),
    }
}

#[test]
fn published_capture_binds_packet_wave_and_sender_without_running_analysis() {
    let f = Fixture::new();
    let take = f.record(false);
    assert_eq!(take.report.state, State::Recorded);
    assert_eq!(
        (
            take.report.frames,
            take.report.packets,
            take.report.sender_notes
        ),
        (100, 1, 1)
    );
    assert!(!take.report.partial && !take.report.silent);
    assert_eq!(take.report.analysis, "absent");
    assert_eq!(take.report.termination, "stopped");
    assert_eq!(Report::decode(&take.report.encode()).unwrap(), take.report);
    assert!(!f.root.join("heard.mid").exists());
    let json = fs::read_to_string(f.root.join("take.json")).unwrap();
    assert!(json.contains("\"Qpc100ns\":13000") && json.contains("\"AnalysisRun\":false"));
    let mut reader = pianino_midi::legacy::JsonReader::new(&json);
    reader.skip(0).unwrap();
    reader.finish().unwrap();
    assert!(CapturePlan::new(f.root.clone(), "fixture endpoint".into(), 1).is_err());
    let g = Fixture::new();
    assert!(g.record(true).report.silent);
}

#[test]
fn active_interrupted_no_packets_and_cancelled_are_distinct() {
    let f = Fixture::new();
    let session = f.session();
    assert!(Inspection::open(&f.root).is_err()); // actual retained lease
    drop(session);
    let before = Inspection::open(&f.root).unwrap();
    assert_eq!(before.report.state, State::Interrupted);
    assert!(recover(&f.root, &before.report.fingerprint).is_err());
    let g = Fixture::new();
    let report = g
        .session()
        .finish(None, "no-packets", 10, 20, Snapshot::default())
        .unwrap();
    assert_eq!(report.report.state, State::NoPackets);
    assert!(!g.root.join("capture.wav").exists());
    let h = Fixture::new();
    let report = h
        .session()
        .finish(None, "cancelled", 0, 0, Snapshot::default())
        .unwrap();
    assert_eq!(report.report.state, State::Cancelled);
    assert!(!h.root.join("capture.receipt").exists());
}

#[test]
fn cancelled_and_device_failed_partial_waves_retain_the_actual_terminal_reason() {
    for (termination, stopped) in [
        ("cancelled", true),
        ("device-error", false),
        ("incomplete", false),
    ] {
        let f = Fixture::new();
        let mut packets = Take::new(1).unwrap();
        packets
            .push(0, 12000, 100, 0, &[1, 0, 1, 0].repeat(100))
            .unwrap();
        let wave = packets
            .finish(
                "1234567890abcdef1234567890abcdef",
                "fixture endpoint",
                stopped,
                true,
            )
            .unwrap();
        let saved = f
            .session()
            .finish(Some(wave), termination, 10000, 1000000, Snapshot::default())
            .unwrap();
        assert_eq!(saved.report.state, State::Recorded);
        assert_eq!(saved.report.termination, termination);
        assert!(saved.report.partial);
        assert_eq!(
            Report::decode(&saved.report.encode()).unwrap(),
            saved.report
        );
        assert!(!f.root.join("heard.mid").exists());
        let before = fs::read(f.root.join("capture.wav")).unwrap();
        assert_eq!(Inspection::open(&f.root).unwrap().report, saved.report);
        assert_eq!(fs::read(f.root.join("capture.wav")).unwrap(), before);
    }
}

#[test]
fn automatic_short_capture_cannot_be_published_as_finished() {
    let f = Fixture::new();
    let mut take = Take::new(1).unwrap();
    take.push(0, 1000, 100, 0, &[1, 0, 1, 0].repeat(100))
        .unwrap();
    let recording = take
        .finish(
            "1234567890abcdef1234567890abcdef",
            "fixture endpoint",
            false,
            false,
        )
        .unwrap();
    assert!(
        f.session()
            .finish(Some(recording), "finished", 10, 2000, Snapshot::default())
            .is_err()
    );
    assert!(!f.root.join("capture.receipt").exists());
    assert!(!f.root.join("capture.wav").exists());

    let g = Fixture::new();
    let original = g.record(false);
    let mut legacy = original.receipt.unwrap();
    legacy.termination = "finished".into();
    legacy.facts.user_stopped = false;
    let decoded = Receipt::decode(&legacy.encode()).unwrap();
    assert!(decoded.partial());
    legacy.facts.limit_reached = true;
    assert!(Receipt::decode(&legacy.encode()).is_err());
    legacy.facts.limit_reached = false;
    legacy.termination = "incomplete".into();
    assert!(Receipt::decode(&legacy.encode()).is_err());
}

#[test]
fn recovery_requires_exact_complete_publication_not_a_wave_filename() {
    let f = Fixture::new();
    let original = f.record(false);
    fs::remove_file(f.root.join("capture.receipt")).unwrap();
    let pending = Inspection::open(&f.root).unwrap();
    assert_eq!(pending.report.state, State::Unpublished);
    assert!(recover(&f.root, &original.report.fingerprint).is_err());
    let recovered = recover(&f.root, &pending.report.fingerprint).unwrap();
    assert_eq!(recovered.report, original.report);
    assert!(recover(&f.root, &recovered.report.fingerprint).is_err());
    fs::remove_file(f.root.join("capture.receipt")).unwrap();
    fs::remove_file(f.root.join("sender.manifest")).unwrap();
    assert!(Inspection::open(&f.root).is_err());
    assert!(recover(&f.root, &pending.report.fingerprint).is_err());
}

#[test]
fn analysis_binds_whole_capture_and_reports_stale_midi_truthfully() {
    let f = Fixture::new();
    let take = f.record(false);
    let mut wrong = binding(&take);
    wrong.source_sha256 = [1; 32];
    assert!(attach(&f.root, &take.report.fingerprint, wrong).is_err());
    assert!(!f.root.join("analysis.staged").exists());
    let mut wrong = binding(&take);
    wrong.input_bytes -= 4;
    assert!(attach(&f.root, &take.report.fingerprint, wrong).is_err());
    let lease = AnalysisSession::begin(&f.root, &take.report.fingerprint).unwrap();
    assert!(AnalysisSession::begin(&f.root, &take.report.fingerprint).is_err());
    assert!(Inspection::open(&f.root).is_err());
    drop(lease);
    let result = attach(&f.root, &take.report.fingerprint, binding(&take)).unwrap();
    assert_eq!(result.report.analysis, "completed");
    assert!(result.report.comparison.starts_with("Задержка не оценена:"));
    assert!(attach(&f.root, &result.report.fingerprint, binding(&take)).is_err());
    fs::remove_file(f.root.join("analysis.receipt")).unwrap();
    let unpublished = Inspection::open(&f.root).unwrap();
    assert_eq!(unpublished.report.analysis, "unpublished");
    let recovered = recover(&f.root, &unpublished.report.fingerprint).unwrap();
    assert_eq!(recovered.report.analysis, "completed");
    fs::write(f.root.join("heard.mid"), b"stale result").unwrap();
    let changed = Inspection::open(&f.root).unwrap();
    assert_eq!(changed.report.analysis, "stale-or-unbound");
    assert_eq!(changed.report.state, State::Recorded);
    assert!(recover(&f.root, &changed.report.fingerprint).is_err());
}

#[test]
fn canonical_whole_preparation_is_accepted_but_ranges_are_refused() {
    let f = Fixture::new();
    let take = f.record(false);
    let mut result = binding(&take);
    let prepared = crate::recognition_selection::prepare(
        take.wav.as_ref().unwrap(),
        crate::recognition_selection::Selection {
            start_us: 0,
            end_us: None,
        },
    )
    .unwrap();
    result.input_sha256 = sha256(&prepared.bytes);
    result.input_bytes = prepared.bytes.len() as u64;
    assert_eq!(
        attach(&f.root, &take.report.fingerprint, result)
            .unwrap()
            .report
            .analysis,
        "completed"
    );
    let g = Fixture::new();
    let take = g.record(false);
    let mut result = binding(&take);
    let range = crate::recognition_selection::prepare(
        take.wav.as_ref().unwrap(),
        crate::recognition_selection::Selection {
            start_us: 0,
            end_us: Some(1000),
        },
    )
    .unwrap();
    result.input_sha256 = sha256(&range.bytes);
    result.input_bytes = range.bytes.len() as u64;
    assert!(attach(&g.root, &take.report.fingerprint, result).is_err());
}

#[test]
fn source_corruption_unknown_fields_and_redirected_files_are_refused() {
    let f = Fixture::new();
    let take = f.record(false);
    let mut receipt = fs::read_to_string(f.root.join("capture.receipt")).unwrap();
    receipt.push_str("extra=1\n");
    assert!(Receipt::decode(&receipt).is_err());
    fs::write(f.root.join("capture.wav"), [0u8; 48]).unwrap();
    assert!(Inspection::open(&f.root).is_err());
    assert!(attach(&f.root, &take.report.fingerprint, binding(&take)).is_err());
    #[cfg(unix)]
    {
        let g = Fixture::new();
        let original = g.record(false);
        let wav = fs::read(g.root.join("capture.wav")).unwrap();
        let outside = g.parent.join("outside.wav");
        fs::write(&outside, &wav).unwrap();
        fs::remove_file(g.root.join("capture.wav")).unwrap();
        std::os::unix::fs::symlink(&outside, g.root.join("capture.wav")).unwrap();
        assert!(Inspection::open(&g.root).is_err());
        assert!(attach(&g.root, &original.report.fingerprint, binding(&original)).is_err());
        assert_eq!(fs::read(outside).unwrap(), wav);
    }
}

#[cfg(unix)]
#[test]
fn lease_releases_with_an_inherited_open_description_but_not_on_failed_contender() {
    let f = Fixture::new();
    let session = f.session();
    // dup shares the same open file description just like a child between
    // fork and exec. Keep it alive deterministically, without racing fork.
    let inherited = session._lease.file.try_clone().unwrap();
    for _ in 0..8 {
        assert!(Inspection::open(&f.root).is_err());
    }
    drop(session);
    let before = Inspection::open(&f.root).unwrap();
    assert_eq!(before.report.state, State::Interrupted);
    // The old description is still alive, but the next real lease is
    // exclusive and cannot be released by closing that old descriptor.
    let lease = Lease::open(&f.root, false).unwrap();
    drop(inherited);
    assert!(Lease::open(&f.root, false).is_err());
    drop(lease);
    assert!(Inspection::open(&f.root).is_ok());
}

#[cfg(unix)]
#[test]
fn publication_readback_does_not_reacquire_a_released_capture_lease() {
    let f = Fixture::new();
    let session = f.session();
    let inherited = session._lease.file.try_clone().unwrap();
    let inspection = session
        .finish(None, "cancelled", 0, 0, Snapshot::default())
        .unwrap();
    assert_eq!(inspection.report.state, State::Cancelled);
    assert_eq!(Inspection::open(&f.root).unwrap().report, inspection.report);
    drop(inherited);

    let g = Fixture::new();
    let before = g.record(false);
    let analysis = AnalysisSession::begin(&g.root, &before.report.fingerprint).unwrap();
    let inherited = analysis._lease.file.try_clone().unwrap();
    let result = analysis.finish(binding(&before)).unwrap();
    assert_eq!(result.report.analysis, "completed");
    assert_eq!(Inspection::open(&g.root).unwrap().report, result.report);
    drop(inherited);
}
