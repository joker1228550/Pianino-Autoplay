//! Exercise the actual selective retry after .NET repacking, not a fresh import.
use super::*;
use std::{
    fs::OpenOptions,
    io::Write,
    time::{Instant, SystemTime},
};

type Tree = BTreeMap<PathBuf, (SystemTime, [u8; 32])>;

fn snapshot(lib: &Library) -> Tree {
    let mut observed = Tree::new();
    for song in lib.songs() {
        for file in [song.path.clone(), song.path.with_extension("info")] {
            if file.exists() {
                let time = fs::metadata(&file).unwrap().modified().unwrap();
                let digest = sha256(&fs::read(&file).unwrap());
                assert!(observed.insert(file, (time, digest)).is_none());
            }
        }
    }
    observed
}

pub(super) fn run() {
    let mut lib = open("repair");
    let source = path("all.pianino.zip");
    let baseline = fs::read(&source).unwrap();
    let index = path("repair/music.pnlib");
    let busy = path("repair/music.pnlib.writing");
    let mut todo = BTreeMap::new();
    let mut count = 0;
    let preview = bundle::import(&lib, source.clone(), &STOP).unwrap();
    let first = preview
        .apply_with(&mut lib, |file, data| {
            if file.extension().is_some_and(|s| s == "info") {
                count += 1;
                if count % 4 == 0 {
                    todo.insert(file.to_owned(), sha256(data));
                    return Err("Test: storage busy".to_owned());
                }
            }
            let mut out = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(file)
                .unwrap();
            out.write_all(data).unwrap();
            out.sync_all().unwrap();
            Ok(())
        })
        .unwrap();
    assert_eq!((first.added, first.new_sets, todo.len()), (128, 0, 32));
    assert!(first.incomplete() && lib.sets().is_empty());
    let before = snapshot(&lib);
    assert_eq!(before.len(), 224);
    let initial = fs::read(&index).unwrap();
    fs::write(&busy, b"locked").unwrap();
    let start = Instant::now();
    let held = first.retry(&mut lib, &STOP).unwrap();
    let repair_ms = start.elapsed().as_millis();
    assert!(held.incomplete() && lib.sets().is_empty());
    assert_eq!(fs::read(&index).unwrap(), initial);
    assert_eq!(fs::read(&busy).unwrap(), b"locked");
    fs::remove_file(&busy).unwrap();
    let restored = snapshot(&lib);
    assert_eq!(restored.len(), 256);
    assert!(before.iter().all(|(p, v)| restored.get(p) == Some(v)));
    assert!(todo.iter().all(|(p, hash)| &restored[p].1 == hash));

    // Simulate changed content of the same length, including the last
    // restored file. Do not accept matching timestamps or lengths alone.
    let selected = todo.keys().last().unwrap();
    let mut bytes = fs::read(selected).unwrap();
    bytes[0] ^= 1;
    fs::write(selected, &bytes).unwrap();
    let conflict = snapshot(&lib);
    let mut elapsed = Vec::new();
    let mut pending = held;
    for _ in 0..5 {
        let start = Instant::now();
        pending = pending.retry(&mut lib, &STOP).unwrap();
        elapsed.push(start.elapsed().as_millis());
        assert!(pending.incomplete() && lib.sets().is_empty());
        assert_eq!(fs::read(&index).unwrap(), initial);
    }
    assert_eq!(snapshot(&lib), conflict);
    let local = path("local.info");
    fs::rename(selected, &local).unwrap();
    let start = Instant::now();
    let finished = pending.retry(&mut lib, &STOP).unwrap();
    let finish_ms = start.elapsed().as_millis();
    assert!(!finished.incomplete() && finished.new_sets == 3);
    let final_tree = snapshot(&lib);
    assert!(
        restored
            .iter()
            .all(|(p, v)| p == selected || final_tree.get(p) == Some(v))
    );
    assert_eq!(final_tree[selected].1, todo[selected]);
    assert_eq!(fs::read(&local).unwrap(), bytes);
    assert_eq!(fs::read(&source).unwrap(), baseline);
    compare(&open("repair"), None);
    save(&mut lib, "repaired.zip", None, 128, 3);
    println!(
        "SELECTIVE_RETRY files=32 unchanged_initial=224 unchanged_final=255 repair_ms={repair_ms} conflict_ms={elapsed:?} finish_ms={finish_ms}"
    );
}
