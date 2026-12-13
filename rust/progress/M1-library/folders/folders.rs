//! Feed selected paths to the real scanner. Signal cancellation at a known EOF.
#![allow(dead_code, unused_imports)]
mod library;
mod notes;
mod shortcuts;

mod scanner {
    use super::*;
    use notes::writing::Input;
    use pianino_midi::project_file::{sha256, writing::MAX_BYTES};
    use std::{
        io::{self, Read},
        sync::atomic::{AtomicUsize, Ordering},
    };

    // One synchronous scanner per process. No changes to the production functions.
    static OPENED: AtomicUsize = AtomicUsize::new(0);
    static COMPLETE: AtomicUsize = AtomicUsize::new(0);
    static CANCEL_AT: AtomicUsize = AtomicUsize::new(usize::MAX);
    static CANCELLED: AtomicBool = AtomicBool::new(false);

    struct File(fs::File);
    impl File {
        fn open(path: &Path) -> io::Result<Self> {
            let file = fs::File::open(path)?;
            OPENED.fetch_add(1, Ordering::Relaxed);
            Ok(Self(file))
        }
        fn metadata(&self) -> io::Result<fs::Metadata> {
            self.0.metadata()
        }
    }
    impl Read for File {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.0.read(buf)?;
            if n == 0 && !buf.is_empty() {
                let finished = COMPLETE.fetch_add(1, Ordering::Relaxed) + 1;
                if finished == CANCEL_AT.load(Ordering::Relaxed) {
                    CANCELLED.store(true, Ordering::Relaxed);
                }
            }
            Ok(n)
        }
    }

    pub fn check_reads(count: usize) {
        assert_eq!(OPENED.load(Ordering::Relaxed), count);
        assert_eq!(COMPLETE.load(Ordering::Relaxed), count);
    }
    include!("scanner.rs");

    pub fn scan(paths: Vec<PathBuf>, cancel_at: Option<usize>) -> Result<Files, String> {
        OPENED.store(0, Ordering::Relaxed);
        COMPLETE.store(0, Ordering::Relaxed);
        CANCEL_AT.store(cancel_at.unwrap_or(usize::MAX), Ordering::Relaxed);
        CANCELLED.store(cancel_at == Some(0), Ordering::Relaxed);
        let mut events = Vec::new();
        let result = prepare(paths, &CANCELLED, |n, total| events.push((n, total)));
        if let Some(&(last, total)) = events.last() {
            assert!(total > 0 && last <= total);
            assert!(events.iter().copied().eq((0..=last).map(|n| (n, total))));
            if let Ok(batch) = &result {
                assert_eq!((last, total), (batch.len(), batch.len()));
            }
            if let Some(when) = cancel_at {
                assert_eq!(last + 1, when);
            }
        } else {
            assert!(result.is_err());
        }
        result
    }
}

use library::Library;
use pianino_midi::project_file::writing::{Draft, encode_loose};
use scanner::{check_reads, scan};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

fn main() {
    let root = std::env::current_dir().unwrap();
    let folder = root.join("raw");
    let midi = root.join("Начало.MiDi");
    let project = root.join("Конец.pianino");
    let extra = root.join("Копия.MID");
    fs::copy(&midi, &extra).unwrap();
    fs::write(
        &project,
        encode_loose(&Draft {
            text: "q [we".into(),
            anchor: 0,
            caret: 0,
            top: 0,
            resume: true,
        })
        .unwrap(),
    )
    .unwrap();
    let nested = folder.join("Подпапка");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("вложенный.mid"), b"MThd").unwrap();
    let unsupported = folder.join("примечания.pdf");
    fs::write(&unsupported, b"ignored").unwrap();
    let selection = vec![midi.clone(), folder.clone(), project.clone(), extra];
    let rows = scan(selection.clone(), None).unwrap();
    assert_eq!(rows.len(), 131);
    check_reads(131);
    assert_eq!(rows[0].0, midi);
    assert_eq!(rows[129].0, project);
    assert_eq!(rows[130].1, rows[0].1);
    let expected = fs::read_to_string("expected.txt").unwrap();
    assert_eq!(expected.lines().count(), 128);
    for ((path, hash), line) in rows[1..129].iter().zip(expected.lines()) {
        let (digest, name) = line.split_once(' ').unwrap();
        assert_eq!(path, &folder.join(name));
        assert_eq!(
            hash.iter().map(|b| format!("{b:02x}")).collect::<String>(),
            digest
        );
    }
    let dir = root.join("Моя музыка");
    let mut lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.add(rows.clone()).unwrap(), 130);
    lib.rename(1, "Моё название").unwrap();
    let index = dir.join("music.pnlib");
    let bytes = fs::read(&index).unwrap();
    let stamp = fs::metadata(&index).unwrap().modified().unwrap();
    let verify = |lib: &Library| {
        let reopened = Library::open(dir.clone()).unwrap();
        assert_eq!(reopened.songs(), lib.songs());
        assert_eq!(reopened.songs().len(), 130);
        assert_eq!(reopened.songs()[0].title, "Моё название");
        for (song, (path, digest)) in reopened.songs().iter().zip(&rows) {
            assert_eq!((&song.path, song.digest), (path, *digest));
        }
        assert_eq!(fs::read(&index).unwrap(), bytes);
        assert_eq!(fs::metadata(&index).unwrap().modified().unwrap(), stamp);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    };
    let add =
        |lib: &mut Library, paths, cancel| scan(paths, cancel).and_then(|files| lib.add(files));
    assert_eq!(add(&mut lib, selection.clone(), None).unwrap(), 0);
    verify(&lib);
    println!(
        "PASS mixed=131 sorted=128 unique=130 added_again=0 ignored_nested=1 ignored_extension=1"
    );

    let bad = root.join("Последний.mid");
    fs::write(&bad, b"MThd").unwrap();
    let new = root.join("Новая.txt");
    fs::write(&new, b"q e t").unwrap();
    let reason = add(
        &mut lib,
        vec![new.clone(), folder.clone(), bad.clone()],
        None,
    )
    .unwrap_err();
    assert!(reason.starts_with("Последний.mid"), "{reason}");
    check_reads(130);
    verify(&lib);
    assert!(add(&mut lib, vec![unsupported], None).is_err());
    check_reads(0);
    verify(&lib);
    assert_eq!(
        add(&mut lib, selection, Some(0)).unwrap_err(),
        "Импорт отменён"
    );
    check_reads(0);
    verify(&lib);
    // A new song leads the batch. Neither the partial batch nor its first
    // song can be committed. The damaged final file must remain unopened.
    assert_eq!(
        add(&mut lib, vec![new, folder, bad], Some(64)).unwrap_err(),
        "Импорт отменён"
    );
    check_reads(64);
    verify(&lib);
    println!(
        "PASS rejected_last=130 unsupported_explicit=1 cancelled_before_opens=0 cancelled_at_eof=64/130"
    );

    // Bound the number of paths before deduplication with a tiny, known draft.
    let at_limit = scan(vec![project.clone(); 10_000], None).unwrap();
    assert_eq!(at_limit.len(), 10_000);
    check_reads(10_000);
    assert_eq!(lib.add(at_limit).unwrap(), 0);
    verify(&lib);
    let reason = add(&mut lib, vec![project; 10_001], None).unwrap_err();
    assert!(reason.contains("10 000"), "{reason}");
    check_reads(0);
    verify(&lib);
    println!("PASS at_limit=10000 over_limit=10001 over_limit_opens=0 unchanged_index=7");
}
