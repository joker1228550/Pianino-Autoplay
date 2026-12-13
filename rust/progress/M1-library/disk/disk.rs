// Compiled after the M1.51 scanner harness. Python supplies independent hashes.
use std::os::unix::fs::MetadataExt;
use std::time::Instant;

fn timed<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    let ns = start.elapsed().as_nanos();
    println!("{name} {ns}");
    result
}

fn main() {
    const COUNT: usize = 10_000;
    let root = std::env::current_dir().unwrap();
    let folder = root.join("Ноты 🎹");
    let dir = root.join("Индекс");
    let index = dir.join("music.pnlib");
    let hashes = fs::read("expected.bin").unwrap();
    assert_eq!(hashes.len(), 32 * (COUNT + 1));
    let paths = || vec![folder.clone()];
    let last = folder.join("Партия 10000.mid");
    let extra = folder.join("Партия 10001.mid");

    let mut lib = Library::open(dir.clone()).unwrap();
    let original = fs::read(&last).unwrap();
    let reject_last = |lib: &mut Library, key: &str| {
        fs::write(&last, b"MThd").unwrap();
        let why = timed(key, || scan(paths(), None))
            .and_then(|batch| lib.add(batch))
            .unwrap_err();
        assert!(why.starts_with("Партия 10000.mid"), "{why}");
        check_reads(COUNT);
        fs::write(&last, &original).unwrap();
    };
    reject_last(&mut lib, "bad_last");
    assert!(lib.songs().is_empty() && !index.exists());

    let rows = timed("scan", || scan(paths(), None).unwrap());
    check_reads(COUNT);
    assert_eq!(rows.len(), COUNT);
    for (i, (path, digest)) in rows.iter().enumerate() {
        assert_eq!(path, &folder.join(format!("Партия {:05}.mid", i + 1)));
        assert_eq!(digest, &hashes[32 * i..32 * (i + 1)]);
    }
    let batch = rows.clone();
    let n = timed("commit", || lib.add(batch).unwrap());
    assert_eq!(n, COUNT);
    let mut order: Vec<u64> = (1..=COUNT as u64).collect();
    assert_eq!(lib.ordered_ids(None), order);
    lib.rename(1, "Городской вальс").unwrap();
    lib.favorite(&[5000], true).unwrap();
    lib.edit_tags(&[10000], "репетиция", library::TagEdit::Add)
        .unwrap();
    lib.shift_song(None, 5000, true).unwrap();
    order.swap(4999, 5000);
    let set = lib.create_set("На вечер", &[1, 5000, 10000]).unwrap();
    lib.shift_song(Some(set), 10000, false).unwrap();

    let bytes = fs::read(&index).unwrap();
    let stamp = fs::metadata(&index).unwrap();
    let check = |library: &Library| {
        assert_eq!(library.ordered_ids(None), order);
        assert_eq!(library.ordered_ids(Some(set)), [1, 10000, 5000]);
        assert_eq!(library.tags(10000), ["репетиция"]);
        assert_eq!(library.songs().len(), COUNT);
        for (i, (song, (path, digest))) in library.songs().iter().zip(&rows).enumerate() {
            assert_eq!(song.id, (i + 1) as u64);
            assert_eq!((&song.path, &song.digest), (path, digest));
            assert_eq!(song.favorite, i == 4999);
            let name = if i == 0 {
                "Городской вальс"
            } else {
                path.file_stem().unwrap().to_str().unwrap()
            };
            assert_eq!(song.title, name);
        }
        let meta = fs::metadata(&index).unwrap();
        assert_eq!(meta.ino(), stamp.ino());
        assert_eq!(meta.modified().unwrap(), stamp.modified().unwrap());
        assert_eq!(fs::read(&index).unwrap(), bytes);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    };
    drop(lib);
    let mut lib = timed("reopen", || Library::open(dir.clone()).unwrap());
    check(&lib);
    let again = timed("rescan", || scan(paths(), None).unwrap());
    check_reads(COUNT);
    assert_eq!(again, rows);
    assert_eq!(timed("repeat", || lib.add(again).unwrap()), 0);
    check(&lib);
    check(&Library::open(dir.clone()).unwrap());
    reject_last(&mut lib, "bad_last_repeat");
    check(&lib);
    check(&Library::open(dir.clone()).unwrap());

    // The folder limit and the index limit are independent failures.
    fs::rename(root.join("extra.mid"), &extra).unwrap();
    let err = timed("overflow_folder", || scan(paths(), None)).unwrap_err();
    assert!(err.contains("10 000 файлов"), "{err}");
    check_reads(0);
    check(&lib);
    check(&Library::open(dir.clone()).unwrap());

    let one = scan(vec![extra.clone()], None).unwrap();
    check_reads(1);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].0, extra);
    assert_eq!(one[0].1, &hashes[32 * COUNT..]);
    let pair = vec![rows[COUNT - 1].clone(), one[0].clone()];
    let err = timed("overflow_index", || lib.add(one)).unwrap_err();
    assert!(err.contains("10 000 композиций"), "{err}");
    check(&lib);
    drop(lib);
    check(&Library::open(dir.clone()).unwrap());

    // With a single slot free, the first of two new songs must not leak.
    let other = root.join("Неполная");
    let mut partial = Library::open(other.clone()).unwrap();
    assert_eq!(partial.add(rows[..COUNT - 1].to_vec()).unwrap(), COUNT - 1);
    let prior = fs::read(other.join("music.pnlib")).unwrap();
    let err = timed("overflow_pair", || partial.add(pair)).unwrap_err();
    assert!(err.contains("10 000 композиций"), "{err}");
    assert_eq!(partial.songs().len(), COUNT - 1);
    assert_eq!(
        Library::open(other.clone()).unwrap().songs(),
        partial.songs()
    );
    assert_eq!(fs::read(other.join("music.pnlib")).unwrap(), prior);
}
