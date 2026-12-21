//! Same actual restoration contract on both the prior and candidate source.
//! No private user library; exact project envelopes and real file publication.
use super::*;
use std::{
    hint::black_box,
    sync::atomic::AtomicBool,
    time::Instant,
};

fn entry(n: usize) -> restore::Entry {
    restore::Entry {
        bytes: snapshot(&format!("[qw]{}", "q".repeat(n))),
        title: format!("Архив {n:03}"),
        favorite: n % 2 == 0,
        checked: n % 3 == 0,
        tags: vec!["Архив".into()],
        identity: None,
    }
}

fn restore_90(lib: &mut Library) -> Vec<restore::Entry> {
    let mut entries: Vec<_> = (1..=90).map(entry).collect();
    let out = lib
        .restore_snapshots(&entries, &AtomicBool::new(false))
        .unwrap();
    assert_eq!((out.added, out.existing), (90, 0));
    for (item, id) in entries.iter_mut().zip(out.ids) {
        item.identity = Some((id, sha256(&item.bytes)));
    }
    entries
}

#[test]
fn full_reverse_batch_preserves_expired_removed_and_live_ids_and_protected_files() {
    let dir = temp("restore-batch-155");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=65).map(|n| track(&dir, n)).collect())
        .unwrap();
    let mut entries = restore_90(&mut lib);
    let original: Vec<_> = lib.songs()[65..].to_vec();
    let set = lib.create_set("Сцена", &[65, 101, 130, 155]).unwrap();
    lib.shift_song(Some(set), 155, false).unwrap();
    lib.rename(110, "Местное название").unwrap();
    lib.edit_tags(&[110], "Местный тег", TagEdit::Replace)
        .unwrap();
    lib.favorite(&[110], true).unwrap();
    lib.remove(&(66..=100).collect::<Vec<_>>()).unwrap();
    lib.remove(&(101..=130).collect::<Vec<_>>()).unwrap();
    assert_eq!(lib.songs().len(), 90);
    assert!(lib.retained_song(66).is_none());
    assert_eq!(lib.retained_song(110).unwrap().title, "Местное название");
    // A missing ordinary removed source may be recreated, but its ID and
    // the current metadata must survive. The other old files stay intact.
    let missing = lib.retained_song(110).unwrap().path.clone();
    fs::remove_file(&missing).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    entries.reverse();
    let expected: Vec<_> = (66..=155).rev().collect();
    let before = files(&dir);
    let old_index = fs::read(dir.join("music.pnlib")).unwrap();
    assert!(
        lib.restore_snapshots(&entries, &AtomicBool::new(true))
            .is_err()
    );
    let duplicate = restore::Entry {
        bytes: entries[0].bytes.clone(),
        title: "Дубликат".into(),
        favorite: false,
        checked: false,
        tags: Vec::new(),
        identity: entries[0].identity,
    };
    entries.push(duplicate);
    assert!(
        lib.restore_snapshots(&entries, &AtomicBool::new(false))
            .is_err()
    );
    entries.pop();
    assert_eq!(files(&dir), before);
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), old_index);
    // A foreign publication stage refuses the complete batch after files
    // were prepared. Only files owned by the rejected attempt may vanish.
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"foreign stage").unwrap();
    let staged = files(&dir);
    assert!(
        lib.restore_snapshots(&entries, &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(files(&dir), staged);
    assert_eq!(fs::read(&stage).unwrap(), b"foreign stage");
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), old_index);
    fs::remove_file(stage).unwrap();

    let out = lib
        .restore_snapshots(&entries, &AtomicBool::new(false))
        .unwrap();
    assert_eq!((out.added, out.existing), (65, 25));
    assert_eq!(out.ids, expected);
    assert_eq!(lib.songs().len(), 155);
    assert_eq!(lib.ordered_ids(Some(set)), [65, 101, 155, 130]);
    let song = lib.retained_song(110).unwrap();
    assert_eq!(song.title, "Местное название");
    assert_eq!(lib.tags(110), ["Местный тег"]);
    assert!(song.favorite);
    assert_ne!(song.path, missing);
    for (old, item) in original.iter().zip(entries.iter().rev()) {
        let now = lib.retained_song(old.id).unwrap();
        assert_eq!(now.digest, old.digest);
        assert_eq!(fs::read(&now.path).unwrap(), item.bytes);
        if old.path != missing {
            assert_eq!(fs::read(&old.path).unwrap(), item.bytes);
        }
    }
    let final_files = files(&dir);
    let final_index = fs::read(dir.join("music.pnlib")).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    let retry = lib
        .restore_snapshots(&entries, &AtomicBool::new(false))
        .unwrap();
    assert_eq!((retry.added, retry.existing), (0, 90));
    assert_eq!(retry.ids, expected);
    assert_eq!(files(&dir), final_files);
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), final_index);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "actual 90-file restoration with 9910 existing index entries"]
fn measured_restore_90_large_library() {
    let dir = temp("restore-90-large");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=9910).map(|n| track(&dir, n)).collect())
        .unwrap();
    let entries: Vec<_> = (1..=90).rev().map(entry).collect();
    let stop = AtomicBool::new(false);
    let start = Instant::now();
    let result = lib.restore_snapshots(black_box(&entries), &stop).unwrap();
    let create_ns = start.elapsed().as_nanos();
    assert_eq!((result.added, result.existing), (90, 0));
    assert_eq!(result.ids, (9911..=10_000).collect::<Vec<_>>());
    assert_eq!(lib.songs().len(), 10_000);
    let inventory = files(&dir);
    let index = fs::read(dir.join("music.pnlib")).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    for (&id, item) in result.ids.iter().zip(&entries) {
        let song = lib.retained_song(id).unwrap();
        assert_eq!(song.digest, sha256(&item.bytes));
        assert_eq!(fs::read(&song.path).unwrap(), item.bytes);
    }
    let start = Instant::now();
    let retry = lib.restore_snapshots(black_box(&entries), &stop).unwrap();
    let retry_ns = start.elapsed().as_nanos();
    assert_eq!((retry.added, retry.existing), (0, 90));
    assert_eq!(retry.ids, result.ids);
    assert_eq!(files(&dir), inventory);
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), index);
    println!(
        "RESTORE_BATCH_RESULT create_ns={create_ns} retry_ns={retry_ns} live=10000 added=90 repeated=90 exact=true"
    );
    fs::remove_dir_all(dir).unwrap();
}
