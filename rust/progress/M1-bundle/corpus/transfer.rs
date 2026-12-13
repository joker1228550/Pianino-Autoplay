//! Use verify.py. No window, audio device or old executable is involved.
#![allow(dead_code)]
mod bundle;
mod collection;
mod library;
#[allow(unused_imports)]
mod notes;
mod repair;
mod shortcuts;

use collection::View;
use library::{Id, Library, TagEdit};
use pianino_midi::project_file::sha256;
use std::{collections::BTreeMap, fs, path::PathBuf, sync::atomic::AtomicBool};

static STOP: AtomicBool = AtomicBool::new(false);

fn path(name: &str) -> PathBuf {
    std::env::current_dir().unwrap().join(name)
}

fn open(name: &str) -> Library {
    Library::open(path(name)).unwrap()
}

fn save(lib: &mut Library, file: &str, ids: Option<&[Id]>, count: usize, groups: usize) {
    let plan = bundle::export(lib, ids, path(file), &STOP).unwrap();
    assert!(!path(file).exists() && !plan.summary.native);
    assert_eq!((plan.summary.count, plan.summary.sets), (count, groups));
    let summary = plan.apply(lib).unwrap();
    assert_eq!(summary.bytes as u64, fs::metadata(file).unwrap().len());
}

fn export() {
    let mut source: Vec<_> = fs::read_dir(path("raw"))
        .unwrap()
        .map(|f| {
            let p = f.unwrap().path();
            let data = fs::read(&p).unwrap();
            (p, sha256(&data))
        })
        .collect();
    source.sort_unstable();
    let mut lib = open("source");
    assert_eq!(lib.add(source).unwrap(), 128);
    let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
    let stars: Vec<_> = lib
        .songs()
        .iter()
        .filter(|s| s.digest[0] % 2 == 1)
        .map(|s| s.id)
        .collect();
    lib.favorite(&stars, true).unwrap();
    lib.edit_tags(&ids, "Концерт, Полночь", TagEdit::Add)
        .unwrap();
    lib.verify(&ids.iter().copied().step_by(3).collect::<Vec<_>>(), true)
        .unwrap();
    lib.create_set("Репетиция", &ids).unwrap();
    lib.create_set("Сцена", &stars).unwrap();
    lib.create_set("Пауза", &[]).unwrap();
    let mut lib = open("source");
    let mut view = View::default();
    view.query = "3.2 эТюД".into();
    view.favorites = true;
    view.rebuild(&lib, None);
    let shown: Vec<_> = view.rows.iter().map(|&i| lib.songs()[i].id).collect();
    assert_eq!((stars.len(), view.ids().len(), shown.len()), (65, 1, 51));
    let before = fs::read("source/music.pnlib").unwrap();
    save(
        &mut lib,
        "selection_while_filtered.zip",
        Some(&view.ids()),
        1,
        2,
    );
    save(&mut lib, "shown.zip", Some(&shown), 51, 2);
    save(&mut lib, "all.pianino.zip", None, 128, 3);
    assert!(bundle::export(&lib, Some(&[]), path("empty.zip"), &STOP).is_err());
    assert!(!path("empty.zip").exists());
    assert_eq!(fs::read("source/music.pnlib").unwrap(), before);
}

fn load(folder: &str, file: &str, expected: [usize; 4]) -> Library {
    let mut lib = open(folder);
    let index = || fs::read(path(folder).join("music.pnlib")).ok();
    let before = index();
    let plan = bundle::import(&lib, path(file), &STOP).unwrap();
    assert_eq!(index(), before);
    let s = plan.apply(&mut lib).unwrap();
    assert_eq!([s.added, s.existing, s.conflicts, s.new_sets], expected);
    assert_eq!(s.rows.len(), s.count + s.sets);
    let reopened = open(folder);
    assert_eq!(reopened.songs(), lib.songs());
    assert_eq!(reopened.sets(), lib.sets());
    println!(
        "{folder} added={} existing={} local_conflicts={} new_sets={}",
        s.added, s.existing, s.conflicts, s.new_sets
    );
    reopened
}

fn compare(lib: &Library, local: Option<Id>) {
    // Match by digest. Importing a subset first changes the assigned IDs.
    let original = open("source");
    let lookup: BTreeMap<_, _> = original.songs().iter().map(|s| (s.digest, s)).collect();
    assert_eq!((lib.songs().len(), lib.sets().len()), (128, 3));
    for song in lib.songs() {
        let expected = lookup[&song.digest];
        assert!(song.path.starts_with(lib.directory()));
        assert_eq!(sha256(&fs::read(&song.path).unwrap()), song.digest);
        if Some(song.id) == local {
            assert_eq!(song.title, "Моя редакция");
            assert!(!song.favorite && !lib.checked(song.id));
            assert_eq!(lib.tags(song.id), ["Личное"]);
        } else {
            assert_eq!(song.title, expected.title);
            assert_eq!(song.favorite, expected.favorite);
            assert_eq!(lib.checked(song.id), original.checked(expected.id));
            assert_eq!(lib.tags(song.id), original.tags(expected.id));
        }
        for (set, old) in lib.sets().iter().zip(original.sets()) {
            assert_eq!(set.title, old.title);
            assert_eq!(
                set.members.contains(&song.id),
                old.members.contains(&expected.id)
            );
        }
    }
}

fn restore() {
    assert!(!path("raw").exists());
    let mut lib = load("fresh", "all.pianino.zip", [128, 0, 0, 3]);
    compare(&lib, None);
    save(&mut lib, "again.zip", None, 128, 3);
    let mut lib = load("occupied", "shown.zip", [51, 0, 0, 2]);
    let id = lib.songs()[0].id;
    assert!(lib.songs()[0].favorite && lib.checked(id));
    lib.favorite(&[id], false).unwrap();
    lib.verify(&[id], false).unwrap();
    lib.edit_tags(&[id], "Личное", TagEdit::Replace).unwrap();
    lib.rename(id, "Моя редакция").unwrap();
    let lib = load("occupied", "stream.zip", [77, 51, 1, 1]);
    compare(&lib, Some(id));
    let snapshot = || {
        (
            fs::read("occupied/music.pnlib").unwrap(),
            fs::read_dir("occupied").unwrap().count(),
        )
    };
    let before = snapshot();
    let lib = load("occupied", "stream.zip", [0, 128, 1, 0]);
    assert_eq!(snapshot(), before);
    assert!(bundle::import(&lib, path("damaged.zip"), &STOP).is_err());
    assert_eq!(snapshot(), before);
    compare(&open("occupied"), Some(id));
    println!(
        "damaged_last_member=rejected repeated_import_unchanged=true original_paths_unavailable=true"
    );
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("export") => export(),
        Some("restore") => restore(),
        Some("repair") => repair::run(),
        _ => panic!("use verify.py"),
    }
}
