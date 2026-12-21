//! Integration: use the real Dettato writer and the real local preview
//! renderer, never a piano projection or a model-free replacement writer.
use pianino_midi::{Song, parse};
use pianino_preview::{
    Preview, Tone,
    archive::{audit, audit_headroom, export_headroom},
    bank::Bank,
};
use pianino_recognition::{
    Note,
    writer::{InstrumentNote, dettato, dettato_lossless},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

fn bank() -> Bank {
    // Small synthetic PNPIANO1, with both complete velocity layers.
    // This tests routing/clock/mixing, not the shipped piano timbre.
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
            for value in [4096_i16, 8192, 16384, -8192, -16384, 24576] {
                bytes.extend((value * polarity).to_le_bytes());
            }
        }
    }
    Bank::decode(&bytes).unwrap()
}

fn note(program: u8, pitch: u8, start: u32, end: u32, velocity: u8) -> InstrumentNote<'static> {
    InstrumentNote {
        program,
        drum: false,
        name: None,
        note: Note {
            pitch,
            velocity,
            start: f64::from(start) / 9600.,
            end: f64::from(end) / 9600.,
        },
    }
}

fn pcm(song: &Song, bank: &Bank, tone: Tone) -> Vec<i16> {
    let mut preview = Preview::prepare_tone(song, bank, 100, None, None, tone).unwrap();
    let mut out = vec![0; preview.status().duration as usize * 2];
    preview.play();
    for block in out.chunks_mut(514) {
        assert_eq!(preview.render_stereo(block).unwrap() * 2, block.len());
    }
    out
}

#[test]
fn nested_same_program_archive_is_audibly_distinct_from_ordinary_fifo_pairing() {
    let stop = AtomicBool::new(false);
    let bank = bank();
    for (program, pitch, a, b) in [
        (40, 58, (0, 6730, 101), (3389, 6617, 56)),
        (0, 62, (0, 2849, 66), (973, 2344, 73)),
    ] {
        // Actual historical conflicts shifted to origin, no model invocation.
        let rows = [
            note(program, pitch, a.0, a.1, a.2),
            note(program, pitch, b.0, b.1, b.2),
        ];
        let ordinary = dettato(&rows, 1.).unwrap();
        let archive = dettato_lossless(&rows, 1., &stop).unwrap();
        let old = parse(&ordinary.transcription).unwrap();
        let new = parse(&archive.transcription).unwrap();
        assert_eq!(new.notes.len(), 2);
        assert_ne!(
            (new.notes[0].port, new.notes[0].channel),
            (new.notes[1].port, new.notes[1].channel)
        );
        assert_eq!(new.notes[0].end_tick, u64::from(a.1));
        assert_eq!(new.notes[1].end_tick, u64::from(b.1));
        assert_ne!(old.notes[0].end_tick, new.notes[0].end_tick);
        for tone in [Tone::Classic, Tone::Expressive] {
            let report = audit(&new, &bank, tone).unwrap();
            assert_eq!(
                (report.notes, report.routes, report.split_programs),
                (2, 2, 1)
            );
            assert_eq!(report.shortened_held_layers, 0);
            assert_eq!(report.shortened_tails, 0);
            assert!(report.probes >= 8 && report.nonzero_samples > 0);
            assert_ne!(pcm(&old, &bank, tone), pcm(&new, &bank, tone));
        }
    }
}

#[test]
fn split_program_crosses_midi_port_without_switching_to_piano_projection() {
    let stop = AtomicBool::new(false);
    let bank = bank();
    let mut rows: Vec<_> = (0..14)
        .map(|program| note(program, 48 + program, 8000, 8500, 8))
        .collect();
    rows.extend([note(40, 58, 100, 7000, 50), note(40, 58, 1000, 5000, 30)]);
    let result = dettato_lossless(&rows, 1., &stop).unwrap();
    assert!(result.studio.is_some());
    let song = parse(&result.transcription).unwrap();
    assert_eq!(song.notes.len(), rows.len());
    let pair: Vec<_> = song
        .notes
        .iter()
        .filter(|n| n.pitch == 58 && n.start_tick < 8000)
        .collect();
    assert_eq!(pair.len(), 2);
    assert_ne!(pair[0].port, pair[1].port);
    for tone in [Tone::Classic, Tone::Expressive] {
        let report = audit(&song, &bank, tone).unwrap();
        assert_eq!(
            (report.routes, report.ports, report.split_programs),
            (16, 2, 1)
        );
        assert_eq!(report.notes, rows.len());
        assert_eq!(
            (report.shortened_tails, report.shortened_held_layers),
            (0, 0)
        );
    }
    // The distinct piano projection is not a valid substitute for the archive.
    let projection = parse(result.studio.as_ref().unwrap()).unwrap();
    assert!(projection.notes.len() < song.notes.len());
}

#[test]
fn archive_route_audit_refuses_collapsed_routes_and_wrong_format() {
    let stop = AtomicBool::new(false);
    let bank = bank();
    let rows = [note(40, 58, 0, 6000, 40), note(40, 58, 1000, 4000, 30)];
    let result = dettato_lossless(&rows, 1., &stop).unwrap();
    let original = parse(&result.transcription).unwrap();
    let mut wrong = original.clone();
    wrong.notes[1].channel = wrong.notes[0].channel;
    wrong.notes[1].port = wrong.notes[0].port;
    assert!(audit(&wrong, &bank, Tone::Classic).is_err());
    wrong = original.clone();
    wrong.notes[1].track = wrong.notes[0].track;
    assert!(audit(&wrong, &bank, Tone::Classic).is_err());
    wrong = original.clone();
    wrong.format = 0;
    assert!(audit(&wrong, &bank, Tone::Classic).is_err());
    assert_eq!(original, parse(&result.transcription).unwrap());
}

#[test]
fn compatible_archive_keeps_ordinary_bytes_and_rendered_samples() {
    let stop = AtomicBool::new(false);
    let bank = bank();
    let rows = [note(40, 58, 0, 3000, 40), note(40, 58, 1000, 5000, 30)];
    let ordinary = dettato(&rows, 1.).unwrap();
    let archive = dettato_lossless(&rows, 1., &stop).unwrap();
    assert_eq!(ordinary.transcription, archive.transcription);
    let old = parse(&ordinary.transcription).unwrap();
    let new = parse(&archive.transcription).unwrap();
    for tone in [Tone::Classic, Tone::Expressive] {
        assert_eq!(pcm(&old, &bank, tone), pcm(&new, &bank, tone));
        assert_eq!(audit(&old, &bank, tone), audit(&new, &bank, tone));
    }
}

#[test]
fn explicit_static_headroom_preserves_source_and_removes_real_pcm_clipping() {
    let stop = AtomicBool::new(false);
    let bank = bank();
    let rows = vec![note(0, 60, 0, 5000, 80); 20];
    let bytes = dettato_lossless(&rows, 1., &stop).unwrap().transcription;
    let song = parse(&bytes).unwrap();
    for tone in [Tone::Classic, Tone::Expressive] {
        let raw = audit(&song, &bank, tone).unwrap();
        assert!(raw.clipped_samples > 0);
        let measured = audit_headroom(&song, &bank, tone, &stop).unwrap();
        assert_eq!(measured.unity, raw);
        assert!(measured.gain > 0.0 && measured.gain < 1.0);
        assert_eq!(measured.attenuated.clipped_samples, 0);
        assert!(measured.attenuated.peak <= 29_491);
        assert_eq!(measured.attenuated.notes, raw.notes);
        assert_eq!(measured.attenuated.frames, raw.frames);
        assert_eq!(measured.attenuated.shortened_held_layers, 0);
        assert_eq!(audit(&song, &bank, tone).unwrap(), raw);
    }
    assert_eq!(parse(&bytes).unwrap(), song);
}

#[test]
fn explicit_headroom_leaves_quiet_archive_at_exact_unity() {
    let stop = AtomicBool::new(false);
    let bank = bank();
    let rows = [note(0, 60, 0, 5000, 20)];
    let bytes = dettato_lossless(&rows, 1., &stop).unwrap().transcription;
    let song = parse(&bytes).unwrap();
    for tone in [Tone::Classic, Tone::Expressive] {
        let measured = audit_headroom(&song, &bank, tone, &stop).unwrap();
        assert_eq!(measured.gain, 1.0);
        assert_eq!(measured.unity, measured.attenuated);
    }
}

struct ExportDir(PathBuf);

impl ExportDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Self::claim(&std::env::temp_dir(), nonce, &NEXT)
    }

    fn claim(base: &Path, nonce: u128, sequence: &AtomicU64) -> Self {
        // SystemTime may return identical values to concurrent test threads.
        // Claim each name exclusively; never reuse or remove a foreign entry.
        for _ in 0..128 {
            let ticket = sequence.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!(
                "pianino-archive-export-{}-{nonce}-{ticket}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot claim isolated archive test directory: {e}"),
            }
        }
        panic!("cannot claim isolated archive test directory after 128 names");
    }
}

impl Drop for ExportDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn archive_export_temp_directories_are_unique_at_the_same_clock_tick() {
    use std::{collections::BTreeSet, sync::Barrier, thread};

    let parent = ExportDir::new();
    let foreign = parent
        .0
        .join(format!("pianino-archive-export-{}-7-0", std::process::id()));
    fs::create_dir(&foreign).unwrap();
    fs::write(foreign.join("sentinel"), b"foreign").unwrap();
    let sequence = AtomicU64::new(0);
    let barrier = Barrier::new(16);
    let dirs = thread::scope(|scope| {
        let jobs: Vec<_> = (0..16)
            .map(|_| {
                let base = &parent.0;
                let sequence = &sequence;
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    ExportDir::claim(base, 7, sequence)
                })
            })
            .collect();
        jobs.into_iter()
            .map(|job| job.join().unwrap())
            .collect::<Vec<_>>()
    });
    let names: BTreeSet<_> = dirs.iter().map(|dir| dir.0.clone()).collect();
    assert_eq!(names.len(), 16);
    assert!(!names.contains(&foreign));
    assert_eq!(fs::read(foreign.join("sentinel")).unwrap(), b"foreign");
    drop(dirs);
    assert!(names.iter().all(|path| !path.exists()));
    assert_eq!(fs::read(foreign.join("sentinel")).unwrap(), b"foreign");
}

#[test]
fn archive_wav_matches_measured_pcm_and_refuses_overwrite_or_cancel() {
    let root = ExportDir::new();
    let stop = AtomicBool::new(false);
    let bank = bank();
    for (count, velocity) in [(1, 20), (20, 80)] {
        let rows = vec![note(0, 60, 0, 5000, velocity); count];
        let bytes = dettato_lossless(&rows, 1., &stop).unwrap().transcription;
        let song = parse(&bytes).unwrap();
        for (label, tone) in [("classic", Tone::Classic), ("expressive", Tone::Expressive)] {
            let path = root.0.join(format!("{count}-{label}.wav"));
            let audit = audit_headroom(&song, &bank, tone, &stop).unwrap();
            let report = export_headroom(&song, &bank, tone, &path, &stop).unwrap();
            assert_eq!(report.gain, audit.gain);
            assert_eq!(report.peak, audit.attenuated.peak);
            assert_eq!(report.nonzero_samples, audit.attenuated.nonzero_samples);
            assert_eq!(report.frames, audit.attenuated.frames);
            assert_eq!(report.notes, count);
            let raw = fs::read(&path).unwrap();
            let mut expected = Vec::new();
            pianino_preview::wav::header_stereo(&mut expected, report.frames).unwrap();
            let mut preview = Preview::prepare_tone(&song, &bank, 100, None, None, tone).unwrap();
            preview.set_gain(report.gain);
            preview.play();
            let mut block = [0i16; 514];
            while preview.status().position < report.frames {
                let n = preview.render_stereo(&mut block).unwrap();
                assert!(n > 0);
                expected.extend(block[..n * 2].iter().flat_map(|s| s.to_le_bytes()));
            }
            assert_eq!(raw, expected);
            assert!(export_headroom(&song, &bank, tone, &path, &stop).is_err());
            assert_eq!(fs::read(&path).unwrap(), raw);
            assert!(!path.with_extension("wav.partial").exists());
        }
        assert_eq!(parse(&bytes).unwrap(), song);
    }
    let rows = [note(0, 60, 0, 5000, 20)];
    let bytes = dettato_lossless(&rows, 1., &stop).unwrap().transcription;
    let song = parse(&bytes).unwrap();
    let path = root.0.join("cancel.wav");
    stop.store(true, Ordering::Release);
    assert_eq!(
        export_headroom(&song, &bank, Tone::Classic, &path, &stop).unwrap_err(),
        pianino_preview::wav::CANCELLED
    );
    assert!(!path.exists() && !path.with_extension("wav.partial").exists());
    stop.store(false, Ordering::Release);
    let partial = path.with_extension("wav.partial");
    fs::write(&partial, b"foreign").unwrap();
    assert!(export_headroom(&song, &bank, Tone::Classic, &path, &stop).is_err());
    assert!(!path.exists());
    assert_eq!(fs::read(&partial).unwrap(), b"foreign");
    let invalid = root.0.join("not-wav.mid");
    assert!(export_headroom(&song, &bank, Tone::Classic, &invalid, &stop).is_err());
    assert!(!invalid.exists());
}

#[test]
fn archive_export_refuses_unrenderable_voice_budget_without_publication() {
    let root = ExportDir::new();
    let stop = AtomicBool::new(false);
    let bank = bank();
    let rows = vec![note(0, 60, 0, 5000, 80); 97];
    let bytes = dettato_lossless(&rows, 1., &stop).unwrap().transcription;
    let song = parse(&bytes).unwrap();
    let path = root.0.join("overfull.wav");
    assert!(export_headroom(&song, &bank, Tone::Classic, &path, &stop).is_err());
    assert!(!path.exists() && !path.with_extension("wav.partial").exists());
}
