use pianino_midi::{
    Edit, Project,
    project_file::{MAX_PROJECT_BYTES, decode, export_original, is_project, load, save, sha256},
};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

// 480 PPQ. An unprojected text event precedes the 510-tick attack.
// The three notes also have distinct release velocities.
const ORIGINAL: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x26\x00\xff\x01\x05Neon!\x83\x7e\x90\x3c\x44\x78\x80\x3c\x11\x5a\x90\x40\x40\x78\x80\x40\x12\x3c\x90\x43\x43\x78\x80\x43\x06\x00\xff\x2f\x00";
const NAME: &str = "Ночная соната 🎹.mid";

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pianino-project-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn edited() -> Project {
    let mut p = Project::new(ORIGINAL).unwrap();
    let (first, second) = (p.ids()[0], p.ids()[1]);
    assert_eq!(first.ordinal, 1);
    let ticks = [0, 50, 100].map(|strength| {
        Edit {
            grid: 120,
            strength,
            ..Edit::default()
        }
        .position(p.original().notes[0].start_tick)
        .unwrap()
    });
    assert_eq!(ticks, [510, 495, 480]);
    let note = Edit {
        grid: 120,
        strength: 100,
        offset: -5,
        velocity: Some(103),
        length: Some(99),
        transpose: -2,
        ..Edit::default()
    };
    let skip = Edit {
        excluded: true,
        free: true,
        ..Edit::default()
    };
    assert!(p.set(&[(first, note), (second, skip)]).unwrap());
    assert!(p.undo().unwrap());
    assert!(p.edits().is_empty());
    assert!(p.redo().unwrap());
    p
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for byte in sha256(bytes) {
        write!(s, "{byte:02x}").unwrap();
    }
    s
}

#[test]
fn sha256_standard_vectors_and_real_smf_padding() {
    assert_eq!(
        hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(ORIGINAL),
        "dae79cec07339d8f3ce5eb607171b1b9baa31db5b67d86a5a6a9c3ebb5d92797"
    );
    assert_eq!(
        hex(&vec![b'a'; 1_000_000]),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

#[test]
fn t32_restart_and_original_restore() {
    // Re-enter this test in a new process with no live document, source
    // file, editor history or global cache. The child only reads the file.
    if let Some(path) = std::env::var_os("PIANINO_T32_REOPEN") {
        let mut loaded = load(&PathBuf::from(path)).unwrap();
        assert_eq!(loaded.name, NAME);
        let expected = edited();
        assert_eq!(loaded.project.edits(), expected.edits());
        assert_eq!(loaded.project.song(), expected.song());
        assert_eq!(loaded.project.song().notes[0].start_tick, 475);
        assert_eq!(loaded.project.song().notes.len(), 2);
        assert!(loaded.project.export_warning().is_some());
        assert!(!loaded.project.can_undo() && !loaded.project.can_redo());
        assert_eq!(loaded.project.bytes(), ORIGINAL);
        assert!(loaded.project.reset().unwrap());
        assert!(loaded.project.edits().is_empty());
        assert_eq!(loaded.project.song(), loaded.project.original());
        assert!(loaded.project.export_warning().is_none());
        assert_eq!(sha256(loaded.project.bytes()), sha256(ORIGINAL));
        return;
    }
    let dir = Dir::new();
    let path = dir.0.join("Мой проект.pianino");
    let rev = save(&path, &edited(), NAME, None).unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "t32_restart_and_original_restore"])
        .env("PIANINO_T32_REOPEN", &path)
        .output()
        .unwrap();
    assert!(status.status.success(), "{status:?}");
    assert!(String::from_utf8_lossy(&status.stdout).contains("1 passed"));
    if let Some(output) = std::env::var_os("PIANINO_PROJECT_BENCH") {
        measure_files(&dir.0.join("measure.pianino"), &PathBuf::from(output));
    }
    let mut reopened = load(&path).unwrap();
    assert_eq!(reopened.revision, rev);
    let midi = dir.0.join(NAME);
    export_original(&midi, &reopened.project).unwrap();
    assert_eq!(fs::read(&midi).unwrap(), ORIGINAL);
    assert!(reopened.project.reset().unwrap());
    let reset = save(&path, &reopened.project, NAME, Some(rev)).unwrap();
    assert_ne!(reset, rev);
    assert!(load(&path).unwrap().project.edits().is_empty());
    assert_eq!(save(&path, &edited(), NAME, Some(reset)).unwrap(), rev);
    if let Some(report) = std::env::var_os("PIANINO_PROJECT_REPORT") {
        let data = fs::read(&path).unwrap();
        let after = load(&path).unwrap().project;
        let exported = fs::read(&midi).unwrap();
        fs::write(report, format!(
            "test,source_bytes,source_sha256,project_bytes,project_sha256,reopened_tick,reopened_edits,restored_notes,restored_sha256,export_sha256,child_ok\nT32,{},{},{},{},{},{},{},{},{},{}\n",
            ORIGINAL.len(), hex(ORIGINAL), data.len(), hex(&data),
            after.song().notes[0].start_tick, after.edits().len(),
            reopened.project.song().notes.len(), hex(reopened.project.bytes()),
            hex(&exported), status.status.success()
        )).unwrap();
    }
}

#[test]
fn refuse_truncation_untrusted_lengths_unknown_edits_and_missing_links() {
    let dir = Dir::new();
    let path = dir.0.join("sample");
    save(&path, &edited(), NAME, None).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(is_project(&bytes) && !is_project(ORIGINAL));
    for i in 0..bytes.len() {
        assert!(decode(&bytes[..i]).is_err());
        let mut corrupt = bytes.clone();
        corrupt[i] ^= 1;
        assert!(decode(&corrupt).is_err());
    }
    // Even when the outer digest is correct, reject malformed metadata,
    // unknown schema or flags, duplicate IDs and impossible edits.
    let end = bytes.len() - 32;
    let record = end - 60;
    for index in [
        7,
        12,
        19,
        23,
        27,
        28,
        60,
        record + 2,
        record + 10,
        record + 11,
        record + 28,
        record + 29,
    ] {
        let mut corrupt = bytes.clone();
        corrupt[index] = if index == record + 28 { 127 } else { 255 };
        let digest = sha256(&corrupt[..end]);
        corrupt[end..].copy_from_slice(&digest);
        assert!(decode(&corrupt).is_err(), "offset {index}");
    }
    let mut duplicate = bytes;
    duplicate.copy_within(record..record + 6, record + 30);
    let digest = sha256(&duplicate[..end]);
    duplicate[end..].copy_from_slice(&digest);
    assert!(decode(&duplicate).is_err());
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_PROJECT_BYTES as u64 + 1)
        .unwrap();
    assert!(load(&path).is_err());
}

#[test]
fn existing_files_conflicts_and_unfinished_saves_are_preserved() {
    let dir = Dir::new();
    let path = dir.0.join("project");
    let p = edited();
    fs::write(&path, ORIGINAL).unwrap();
    assert!(save(&path, &p, NAME, None).is_err());
    assert!(export_original(&path, &p).is_err());
    assert!(save(&path, &p, NAME, Some(sha256(ORIGINAL))).is_err());
    assert_eq!(fs::read(&path).unwrap(), ORIGINAL);
    fs::remove_file(&path).unwrap();
    assert!(save(&path, &p, "../original.mid", None).is_err());
    let token = save(&path, &p, NAME, None).unwrap();
    let prior = fs::read(&path).unwrap();
    let other = Project::new(include_bytes!("../../../fixtures/dettato.mid")).unwrap();
    assert!(save(&path, &other, NAME, Some(token)).is_err());
    assert!(save(&path, &p, NAME, Some([0; 32])).is_err());
    let stage = dir.0.join("project.writing");
    fs::write(&stage, b"interrupted").unwrap();
    assert!(save(&path, &p, "next.mid", Some(token)).is_err());
    assert_eq!(fs::read(stage).unwrap(), b"interrupted");
    assert_eq!(fs::read(path).unwrap(), prior);
}

#[test]
fn concurrent_revisions_have_exactly_one_winner() {
    let dir = Dir::new();
    let path = dir.0.join("p");
    let token = save(&path, &edited(), NAME, None).unwrap();
    let barrier = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let writer = |name| {
            let p = edited();
            barrier.wait();
            save(&path, &p, name, Some(token))
        };
        let first = scope.spawn(move || writer("one.mid"));
        let second = scope.spawn(move || writer("two.mid"));
        [first.join().unwrap(), second.join().unwrap()]
    });
    let winners: Vec<_> = results.into_iter().flatten().collect();
    assert_eq!(winners, [load(&path).unwrap().revision]);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

// Opt in on a release build. Each row includes sync_all, publication and
// complete independent reopen. Input generation and assertions are untimed.
fn measure_files(path: &std::path::Path, report: &std::path::Path) {
    use std::{fmt::Write, time::Instant};
    let mut rows = String::from(
        "notes,edits,original_bytes,project_bytes,sample,create_us,load_us,replace_us,reopen_us\n",
    );
    for (notes, iterations) in [(1000usize, 10), (10_000, 10), (250_000, 3)] {
        let mut data = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
        data.extend(((notes * 8 + 4) as u32).to_be_bytes());
        data.extend([0, 144, 60, 64, 120, 128, 60, 0].repeat(notes));
        data.extend([0, 255, 47, 0]);
        let mut p = Project::new(&data).unwrap();
        let edit = Edit {
            velocity: Some(80),
            ..Edit::default()
        };
        let changes: Vec<_> = p.ids().iter().step_by(10).map(|&id| (id, edit)).collect();
        p.set(&changes).unwrap();
        let mut next = p.clone();
        next.set(&[(p.ids()[1], edit)]).unwrap();
        for sample in 1..=iterations {
            let start = Instant::now();
            let revision = save(path, &p, NAME, None).unwrap();
            let create = start.elapsed().as_micros();
            let size = fs::metadata(path).unwrap().len();
            let start = Instant::now();
            let loaded = load(path).unwrap();
            let load_us = start.elapsed().as_micros();
            assert_eq!(loaded.revision, revision);
            assert_eq!(loaded.project.song(), p.song());
            drop(loaded);
            let start = Instant::now();
            let changed = save(path, &next, NAME, Some(revision)).unwrap();
            let replace = start.elapsed().as_micros();
            let start = Instant::now();
            let loaded = load(path).unwrap();
            let reopen = start.elapsed().as_micros();
            assert_eq!(loaded.revision, changed);
            assert_eq!(loaded.project.song(), next.song());
            assert_eq!(loaded.project.bytes(), data);
            writeln!(
                rows,
                "{notes},{},{},{size},{sample},{create},{load_us},{replace},{reopen}",
                changes.len(),
                data.len()
            )
            .unwrap();
            fs::remove_file(path).unwrap();
        }
    }
    fs::write(report, rows).unwrap();
}
