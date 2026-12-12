//! Synthetic metadata only. The real index lives inside the temporary workdir.
#![allow(dead_code)]
mod collection;
mod library;
use collection::View;
use library::{Id, Library};
use pianino_midi::project_file::sha256;
use std::{collections::BTreeMap, fs, os::unix::fs::MetadataExt, path::PathBuf, time::Instant};

type Samples = BTreeMap<&'static str, Vec<u128>>;

fn measure<T>(samples: &mut Samples, name: &'static str, task: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = task();
    let elapsed = start.elapsed().as_nanos();
    samples.entry(name).or_default().push(elapsed);
    result
}

fn main() {
    let mut samples = Samples::new();
    let root = std::env::current_dir().unwrap().join("index");
    assert!(!root.exists());
    let path = root.join("music.pnlib");
    let mut lib = Library::open(root.clone()).unwrap();

    // Coprime multiplier scrambles insertion order. Each displayed title
    // belongs to four different digests, in four different folders.
    let files: Vec<_> = (0u32..10_000)
        .map(|i| {
            let n = i * 7919 % 10_000;
            let word = ["Свет", "Été", "Ночь", "Jazz"][n as usize % 4];
            let path = format!(
                "/synthetic/{}/Партия {:04} {word} 🎹.mid",
                n / 2500,
                n % 2500
            );
            (PathBuf::from(path), sha256(&n.to_le_bytes()))
        })
        .collect();
    let first = files.clone();
    assert_eq!(
        measure(&mut samples, "insert", || lib.add(first)).unwrap(),
        10_000
    );
    assert_eq!(lib.songs().len(), 10_000);
    let ids: Vec<Id> = lib.songs().iter().map(|s| s.id).collect();
    let stars: Vec<_> = ids.iter().copied().step_by(5).collect();
    lib.favorite(&stars, true).unwrap();
    assert_eq!(lib.songs().iter().filter(|s| s.favorite).count(), 2000);
    for (i, (song, (path, digest))) in lib.songs().iter().zip(&files).enumerate() {
        assert_eq!((&song.path, song.digest), (path, *digest));
        assert_eq!(song.title, path.file_stem().unwrap().to_str().unwrap());
        assert_eq!(song.favorite, i % 5 == 0);
    }
    let original = lib.songs().to_vec();
    let reference = fs::read(&path).unwrap();
    let mut view = View::default();
    let keep = ids[5555];
    let all: Vec<_> = (0..ids.len()).collect();
    let mut sorted = all.clone();
    sorted.sort_unstable_by_key(|&i| (&original[i].title, i));
    assert_ne!(sorted, all);

    for _ in 0..32 {
        measure(&mut samples, "rebuild", || view.rebuild(&lib, Some(keep)));
        assert_eq!(view.rows, all);
        assert_eq!(view.unique(&lib).unwrap().id, keep);
    }
    // Independently derive expected matches from the numeric title and
    // insertion position. Do not query the view to construct the oracle.
    let cases = [
        "",
        "пАРТИя",
        "сВЕТ 🎹",
        "эТюд",
        "ÉTÉ",
        "jazz .MID",
        "НОЧЬ",
        "  0000    ",
        "🎹",
        "2499",
    ];
    let mut expected = Vec::new();
    for only_stars in [false, true] {
        for j in 0..cases.len() {
            expected.push(
                all.iter()
                    .copied()
                    .filter(|&i| {
                        let n = i * 7919 % 10_000;
                        (!only_stars || i % 5 == 0)
                            && match j {
                                0 | 1 | 8 => true,
                                2 => n % 4 == 0,
                                3 => false,
                                4 => n % 4 == 1,
                                5 => n % 4 == 3,
                                6 => n % 4 == 2,
                                7 => n % 2500 == 0,
                                9 => n % 2500 == 2499,
                                _ => unreachable!(),
                            }
                    })
                    .collect::<Vec<_>>(),
            );
        }
    }
    for i in 0..1000 {
        let n = i % expected.len();
        view.favorites = n >= cases.len();
        view.query = cases[n % cases.len()].into();
        measure(&mut samples, "search", || view.filter(&lib, Some(keep)));
        let rows = &expected[n];
        assert_eq!(&view.rows, rows);
        let current = if rows.contains(&5555) {
            Some(keep)
        } else {
            rows.first().map(|&k| ids[k])
        };
        assert_eq!(view.selected(&lib), current);
        assert_eq!(view.ids(), current.into_iter().collect::<Vec<_>>());
    }
    view.query.clear();
    view.favorites = false;
    for i in 0..1000 {
        view.alphabetical = i % 2 == 0;
        measure(&mut samples, "toggle_order", || {
            view.filter(&lib, Some(keep))
        });
        assert_eq!(&view.rows, if view.alphabetical { &sorted } else { &all });
        assert_eq!(view.selected(&lib), Some(keep));
    }
    // M1.40. Reuse the independent row oracle from M1.39. None of these
    // transient selections should alter the order of the persisted index.
    let before = fs::metadata(&path).unwrap().ino();
    for i in 0..1000 {
        let k = i % expected.len();
        view.favorites = k >= cases.len();
        view.query = cases[k % cases.len()].into();
        view.filter(&lib, Some(keep));
        let rows = &expected[k];
        assert_eq!(&view.rows, rows);
        let pos = view.selected(&lib);
        let group: Vec<_> = rows.iter().map(|&i| ids[i]).collect();
        let label = if group.len() == 10_000 {
            "all_10000"
        } else {
            "all_filtered"
        };
        measure(&mut samples, label, || view.toggle_all(&lib));
        assert_eq!(view.all_marked(), !rows.is_empty());
        assert_eq!(view.ids(), group);
        measure(&mut samples, "resort_group", || view.resort(&lib));
        assert_eq!(view.selected(&lib), pos);
        assert!(view.alphabetical);
        assert_eq!(view.ids(), group);
        let visible: Vec<_> = sorted
            .iter()
            .copied()
            .filter(|i| rows.binary_search(i).is_ok())
            .collect();
        assert_eq!(view.rows, visible);
        view.toggle_all(&lib);
        assert!(view.ids().is_empty() && !view.all_marked());
        view.resort(&lib);
        assert_eq!(view.selected(&lib), pos);
        assert!(view.ids().is_empty());
        assert_eq!(&view.rows, rows);
        measure(&mut samples, "reset_filters", || view.reset_filters(&lib));
        assert!(!view.favorites && view.query.is_empty());
        assert!(!view.alphabetical);
        assert_eq!(view.rows, all);
        assert_eq!(view.ids(), [pos.unwrap_or(ids[0])]);
    }
    assert_eq!(fs::metadata(&path).unwrap().ino(), before);
    assert_eq!(fs::read(&path).unwrap(), reference);
    assert_eq!(lib.songs(), original);
    let group: Vec<_> = ids.iter().copied().step_by(4).collect();
    let survivors: Vec<_> = original
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 4 != 0)
        .map(|(_, s)| s.clone())
        .collect();
    for _ in 0..12 {
        let before = fs::metadata(&path).unwrap().ino();
        let batch = files.clone();
        assert_eq!(
            measure(&mut samples, "duplicate_import", || lib.add(batch)).unwrap(),
            0
        );
        measure(&mut samples, "same_favorites", || {
            lib.favorite(&stars, true)
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), reference);
        assert_eq!(fs::metadata(&path).unwrap().ino(), before);
        measure(&mut samples, "remove", || lib.remove(&group)).unwrap();
        assert_eq!(lib.songs(), survivors);
        drop(lib);
        lib = measure(&mut samples, "reopen_removed", || {
            Library::open(root.clone())
        })
        .unwrap();
        assert!(lib.can_undo());
        assert_eq!(lib.songs(), survivors);
        measure(&mut samples, "undo", || lib.undo()).unwrap();
        drop(lib);
        lib = measure(&mut samples, "reopen", || Library::open(root.clone())).unwrap();
        assert!(!lib.can_undo());
        assert_eq!(lib.songs(), original);
        assert_eq!(fs::read(&path).unwrap(), reference);
    }
    let over = (PathBuf::from("/synthetic/extra.mid"), sha256(b"extra"));
    assert!(lib.add(vec![over]).is_err());
    assert_eq!(lib.songs(), original);
    assert_eq!(fs::read(&path).unwrap(), reference);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    for (name, samples) in samples {
        println!("{name} {samples:?}");
    }
}
