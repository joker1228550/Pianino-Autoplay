//! Standalone test driver compiled from stdin by retry.py, with the production
//! Neon source directory as its module root. No Studio window is opened.
#![allow(dead_code, unused_imports)]
mod bundle;
mod collection;
mod keys;
mod library;
mod notes;
mod shortcuts;
use library::{Library, TagEdit};
use pianino_midi::project_file::sha256;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::SystemTime,
};

static GO: AtomicBool = AtomicBool::new(false);
const SONGS: [(&str, &[u8]); 2] = [
    (
        "t05-dusk.autoplay",
        include_bytes!(concat!(env!("RETRY_FIXTURES"), "/t05-dusk.autoplay")),
    ),
    (
        "t08-tail.autoplay",
        include_bytes!(concat!(env!("RETRY_FIXTURES"), "/t08-tail.autoplay")),
    ),
];

// Include directory names, bytes and last-write times of every file. A failed
// commit may not leave a staging folder or rewrite any existing file.
type Inventory = BTreeMap<PathBuf, Option<(SystemTime, [u8; 32])>>;
fn inventory(root: &Path) -> Inventory {
    let mut result = Inventory::new();
    for item in fs::read_dir(root).unwrap() {
        let path = item.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            result.extend(inventory(&path));
            result.insert(path, None);
        } else {
            assert!(meta.is_file());
            let digest = sha256(&fs::read(&path).unwrap());
            result.insert(path, Some((meta.modified().unwrap(), digest)));
        }
    }
    result
}

fn apply(dir: &Path, archive: &Path) -> bundle::Summary {
    let mut lib = Library::open(dir.to_owned()).unwrap();
    bundle::import(&lib, archive.to_owned(), &GO)
        .unwrap()
        .apply(&mut lib)
        .unwrap()
}

#[test]
fn full_import_retry() {
    let root = std::env::current_dir().unwrap().join("Повтор");
    fs::create_dir(&root).unwrap();
    let zip = root.join("original.zip");
    let other = root.join("different.zip");
    let sender = root.join("Отправка");
    let mut src = Library::open(sender.clone()).unwrap();
    src.add(
        SONGS
            .iter()
            .map(|(name, data)| {
                let path = root.join(name);
                fs::write(&path, data).unwrap();
                (path, sha256(data))
            })
            .collect(),
    )
    .unwrap();
    let set = src.create_set("Вечер", &[1, 2]).unwrap();
    src.shift_song(Some(set), 2, false).unwrap();
    src.edit_tags(&[1], "Концерт", TagEdit::Add).unwrap();
    bundle::export(&src, None, zip.clone(), &GO)
        .unwrap()
        .apply(&mut src)
        .unwrap();
    src.rename(1, "Другое название").unwrap();
    bundle::export(&src, None, other.clone(), &GO)
        .unwrap()
        .apply(&mut src)
        .unwrap();
    let source_index = inventory(&sender);
    let original = fs::read(&zip).unwrap();
    let changed = fs::read(&other).unwrap();
    assert_ne!(original, changed);
    let dir = root.join("Приём");
    fs::create_dir(&dir).unwrap();
    let mut dst = Library::open(dir.clone()).unwrap();
    assert!(bundle::import(&dst, zip.clone(), &AtomicBool::new(true)).is_err());
    let plan = bundle::import(&dst, zip.clone(), &GO).unwrap();
    fs::write(&zip, &changed).unwrap();
    assert!(bundle::import(&dst, zip.clone(), &GO).is_ok());
    assert!(plan.apply(&mut dst).is_err());
    assert!(inventory(&dir).is_empty());
    fs::write(&zip, &original).unwrap();
    println!("PASS cancellation and valid replacement ZIP rejected before publication");

    let busy = dir.join("music.pnlib.writing");
    fs::write(&busy, b"other writer").unwrap();
    let before = inventory(&dir);
    for _ in 0..2 {
        let retry = bundle::import(&dst, zip.clone(), &GO).unwrap();
        assert!(retry.apply(&mut dst).is_err());
        assert_eq!(inventory(&dir), before);
        assert!(dst.songs().is_empty() && dst.sets().is_empty());
        assert!(Library::open(dir.clone()).unwrap().songs().is_empty());
    }
    fs::remove_file(&busy).unwrap();
    let first = apply(&dir, &zip);
    assert_eq!((first.added, first.existing, first.new_sets), (2, 0, 1));
    let report = root.join("Первый отчёт.txt");
    first.save_report(&report).unwrap();
    let saved = fs::read(&report).unwrap();
    let mut dst = Library::open(dir.clone()).unwrap();
    assert_eq!(dst.ordered_ids(Some(1)), [2, 1]);
    for (song, (_, bytes)) in dst.songs().iter().zip(SONGS) {
        assert_eq!(fs::read(&song.path).unwrap(), bytes);
        assert_eq!(song.digest, sha256(bytes));
        assert!(song.path.with_extension("info").is_file());
    }
    println!(
        "PASS two blocked commits rolled back, new import added two songs and one ordered set"
    );

    dst.rename(1, "Моё название").unwrap();
    dst.edit_tags(&[1], "Мой тег", TagEdit::Replace).unwrap();
    dst.favorite(&[1], true).unwrap();
    dst.verify(&[1], true).unwrap();
    dst.shift_song(Some(1), 1, false).unwrap();
    let local = inventory(&dir);
    let repeat = apply(&dir, &zip);
    assert_eq!(
        (
            repeat.added,
            repeat.existing,
            repeat.conflicts,
            repeat.new_sets
        ),
        (0, 2, 1, 0)
    );
    assert_eq!(inventory(&dir), local);
    let current = Library::open(dir.clone()).unwrap();
    assert_eq!(current.songs(), dst.songs());
    assert_eq!(current.songs()[0].title, "Моё название");
    assert!(current.songs()[0].favorite && current.checked(1));
    assert_eq!(current.tags(1), ["Мой тег"]);
    assert_eq!(current.ordered_ids(Some(1)), [1, 2]);
    assert!(repeat.save_report(&report).is_err());
    repeat.save_report(&root.join("Повтор.txt")).unwrap();
    assert_eq!(fs::read(&report).unwrap(), saved);
    println!(
        "PASS full reimport: added=0 existing=2 conflicts=1 files/IDs/order/local edits unchanged"
    );

    // Lost music is recoverable from a verified full archive. Hold the file
    // aside so even the failure path cannot destroy the only copy.
    let old = current.songs()[0].path.clone();
    let held = root.join("Отложено.autoplay");
    fs::rename(&old, &held).unwrap();
    fs::write(&busy, b"other writer").unwrap();
    let incomplete = inventory(&dir);
    let plan = bundle::import(&dst, zip.clone(), &GO).unwrap();
    assert!(plan.apply(&mut dst).is_err());
    assert_eq!(inventory(&dir), incomplete);
    assert_eq!(fs::read(&held).unwrap(), SONGS[0].1);
    fs::remove_file(&busy).unwrap();
    let repair = apply(&dir, &zip);
    assert_eq!((repair.added, repair.existing), (0, 2));
    let restored = Library::open(dir.clone()).unwrap();
    let song = &restored.songs()[0];
    assert_eq!(song.id, 1);
    assert_eq!(song.title, "Моё название");
    assert!(song.favorite && restored.checked(1));
    assert_eq!(restored.tags(1), ["Мой тег"]);
    assert_ne!(song.path, old);
    assert_eq!(fs::read(&song.path).unwrap(), SONGS[0].1);
    assert_eq!(restored.songs()[1], current.songs()[1]);
    println!("PASS unavailable song recovered byte-for-byte under ID 1 after rollback");

    // Characterization only. Full import is not the old selective retry.
    let sample = root.join("Сравнение");
    apply(&sample, &zip);
    let mut lib = Library::open(sample.clone()).unwrap();
    let info = lib.songs()[0].path.with_extension("info");
    fs::rename(&info, root.join("Отложено.info")).unwrap();
    let report = apply(&sample, &zip);
    assert_eq!(report.added, 0);
    assert!(!info.exists());
    lib.remove(&[2]).unwrap();
    let before = lib.songs().len();
    let report = apply(&sample, &zip);
    assert_eq!((before, report.added), (1, 1));
    let lib = Library::open(sample.clone()).unwrap();
    assert_eq!(lib.songs().len(), 2);
    println!("LIMIT full reimport skips missing .info and restores a deliberately removed row");

    let edited_path = lib.songs()[0].path.clone();
    let edited = include_bytes!(concat!(env!("RETRY_FIXTURES"), "/t05-profile.autoplay"));
    assert_ne!(sha256(edited), lib.songs()[0].digest);
    fs::write(&edited_path, edited).unwrap();
    let report = apply(&sample, &zip);
    assert_eq!((report.added, report.existing), (0, 2));
    let after = Library::open(sample).unwrap();
    let replacement = &after.songs()[0];
    assert_eq!(replacement.id, lib.songs()[0].id);
    assert_ne!(replacement.path, edited_path);
    assert_eq!(fs::read(&edited_path).unwrap(), edited);
    assert!(!info.exists());
    assert_eq!(fs::read(&replacement.path).unwrap(), SONGS[0].1);
    println!("LIMIT edited music preserved on disk, but ID now points to a fresh archive copy");

    assert_eq!(inventory(&sender), source_index);
    assert_eq!(fs::read(&zip).unwrap(), original);
    assert_eq!(fs::read(&other).unwrap(), changed);
    assert_eq!(fs::read(&held).unwrap(), SONGS[0].1);
}
