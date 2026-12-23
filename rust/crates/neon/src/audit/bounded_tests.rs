//! Independent old byte-domain reference, actual library files and worker faults.
use super::*;
use pianino_midi::project_file::{
    sha256,
    writing::{Dialect, Draft, encode_loose},
};
use std::{fs, path::PathBuf, sync::atomic::AtomicUsize, time::Instant};

struct Owned(PathBuf);

impl Owned {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-audit-bounded-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn library(&self, entries: usize) -> Library {
        let mut files = Vec::with_capacity(entries);
        for i in 0..entries {
            let folder = self.0.join(format!("group-{:03}", i / 100));
            fs::create_dir_all(&folder).unwrap();
            let name = folder.join(format!("Романс {i:05}.txt"));
            let bytes = format!(
                "{} ; variant-{i}",
                ["qw", "q w", "q-w", "[qw]", "[q"][i % 5]
            );
            fs::write(&name, bytes.as_bytes()).unwrap();
            files.push((name, sha256(bytes.as_bytes())));
        }
        let mut lib = Library::open(self.0.join("index")).unwrap();
        lib.add(files).unwrap();
        assert_eq!(lib.songs().len(), entries);
        lib
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn original_native(project: &Project, cancel: &AtomicBool) -> Result<Hash, String> {
    let song = project.song();
    if song.notes.is_empty() {
        return Err("Нет нот для сравнения.".into());
    }
    let mut notes = Vec::with_capacity(song.notes.len());
    for n in &song.notes {
        check(cancel)?;
        notes.push((n.start_us, n.pitch, n.end_us, n.velocity));
    }
    notes.sort_unstable();
    let mut data = Vec::with_capacity(16 + notes.len() * 18);
    data.extend(b"PNKEYS01");
    data.extend(song.duration_us.to_le_bytes());
    for (start, pitch, end, velocity) in notes {
        data.extend(start.to_le_bytes());
        data.push(pitch);
        data.extend(end.to_le_bytes());
        data.push(velocity);
    }
    Ok(sha256(&data))
}

fn original(song: &Song, cancel: &AtomicBool) -> Fingerprint {
    let bytes = bundle::read(&song.path, MAX_BYTES)?;
    check(cancel)?;
    if sha256(&bytes) != song.digest {
        return Err("Файл изменён. Сначала обновите запись.".into());
    }
    decode_fingerprint(song, &bytes, cancel, original_native)
}

#[test]
fn streaming_note_domain_matches_original_at_block_and_sort_boundaries() {
    let stop = AtomicBool::new(false);
    for count in [1, 255, 256, 257, 1025] {
        let score = notation::compile(&"q w ".repeat(count)).unwrap();
        assert_eq!(native(&score, &stop), original_native(&score, &stop));
        let draft = Draft {
            dialect: Dialect::StudioV1,
            text: "qw | w".into(),
            anchor: 0,
            caret: 0,
            top: 0,
            resume: false,
        };
        let raw = encode_loose(&draft).unwrap();
        assert!(!raw.is_empty());
        let score = draft.compile().unwrap();
        assert_eq!(native(&score, &stop), original_native(&score, &stop));
    }
    let score = notation::compile("q w").unwrap();
    stop.store(true, Ordering::Release);
    assert_eq!(native(&score, &stop).unwrap_err(), CANCELLED);
}

#[test]
fn actual_ordered_parallel_report_matches_reference_with_missing_changed_and_invalid_sources() {
    let root = Owned::new();
    let lib = root.library(137);
    let index = lib.directory().join("music.pnlib");
    let before = fs::read(&index).unwrap();
    fs::remove_file(&lib.songs()[0].path).unwrap();
    fs::write(&lib.songs()[68].path, b"changed").unwrap();
    let stop = AtomicBool::new(false);
    let reference = compare_with(&lib, &stop, 1, original).unwrap();
    assert!(reference.skipped > 2);
    assert!(reference.groups > 0);
    for workers in [1, 2] {
        assert_eq!(
            compare_with(&lib, &stop, workers, fingerprint).unwrap(),
            reference
        );
    }
    assert_eq!(fs::read(index).unwrap(), before);
    assert_eq!(fs::read(&lib.songs()[68].path).unwrap(), b"changed");
}

#[test]
fn cancellation_and_worker_failure_never_publish_a_partial_audit() {
    let root = Owned::new();
    let lib = root.library(70);
    let stop = AtomicBool::new(false);
    let calls = AtomicUsize::new(0);
    let result = compare_with(&lib, &stop, 2, |_, flag| {
        calls.fetch_add(1, Ordering::AcqRel);
        flag.store(true, Ordering::Release);
        Ok((false, [0; 32]))
    });
    assert_eq!(result.unwrap_err(), CANCELLED);
    assert!((1..=2).contains(&calls.load(Ordering::Acquire)));
    stop.store(false, Ordering::Release);
    let first = lib.songs()[0].id;
    let failed = compare_with(&lib, &stop, 2, |song, _| {
        assert_ne!(song.id, first, "intentional worker fault");
        Ok((false, [0; 32]))
    });
    assert!(failed.is_err());
    assert!(compare_with(&lib, &stop, 3, fingerprint).is_err());
    assert!(compare_with(&lib, &stop, 2, fingerprint).is_ok());
}

#[test]
#[ignore = "paired 10000-source actual audit component measurement"]
fn measured_readonly_audit_10000() {
    let root = Owned::new();
    let lib = root.library(10_000);
    let stop = AtomicBool::new(false);
    let before = fs::read(lib.directory().join("music.pnlib")).unwrap();
    let measure = |workers, old| {
        let start = Instant::now();
        let result = if old {
            compare_with(&lib, &stop, workers, original)
        } else {
            compare_with(&lib, &stop, workers, fingerprint)
        }
        .unwrap();
        (result, start.elapsed().as_secs_f64() * 1000.)
    };
    let reference = measure(1, true).0;
    assert_eq!(reference.checked + reference.skipped, 10_000);
    assert!(reference.groups > 0 && reference.skipped > 0);
    let mut timings = [Vec::new(), Vec::new(), Vec::new()];
    for pair in 0..5 {
        let order = if pair % 2 == 0 { [0, 1, 2] } else { [2, 1, 0] };
        for arm in order {
            let (result, ms) = measure(if arm == 2 { 2 } else { 1 }, arm == 0);
            assert_eq!(result, reference);
            timings[arm].push(ms);
        }
    }
    for times in &mut timings {
        times.sort_by(f64::total_cmp);
    }
    assert_eq!(
        fs::read(lib.directory().join("music.pnlib")).unwrap(),
        before
    );
    println!(
        "PN_AUDIT_10000_RESULT files=10000 pairs=5 reference_ms={:.6} streaming_ms={:.6} two_workers_ms={:.6} checked={} skipped={} groups={} exact=true",
        timings[0][2],
        timings[1][2],
        timings[2][2],
        reference.checked,
        reference.skipped,
        reference.groups
    );
}
