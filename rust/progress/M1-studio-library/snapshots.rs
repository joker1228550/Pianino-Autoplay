//! Independent library for the production save_snapshot and relink operations.
use super::{Id, Library, N, Path, TagEdit, View, digest, edit, fs, load, path, sha256};
use crate::notes::writing::Input;

fn open() -> Library {
    Library::open(std::env::current_dir().unwrap().join("studio")).unwrap()
}

fn check(lib: &Library, revised: bool) {
    let ids: Vec<Id> = (1..=N as Id).collect();
    let mut main = ids.clone();
    main.swap(0, 1);
    let mut rehearsal = ids.clone();
    rehearsal.swap(N - 2, N - 1);
    assert_eq!(lib.ordered_ids(None), main);
    assert_eq!(lib.ordered_ids(Some(1)), rehearsal);
    assert_eq!(lib.ordered_ids(Some(2)), if revised { ids } else { vec![] });
    let mut view = View::default();
    view.rebuild(lib, Some(2));
    assert_eq!(view.current, 0);
    view.set = Some(1);
    view.filter(lib, Some(2));
    assert_eq!(view.current, 1);
    for (i, s) in lib.songs().iter().enumerate() {
        let title = if i == 1 {
            "Своё название".to_owned()
        } else {
            format!("Партия {:03}", i + 1)
        };
        assert_eq!(s.id, (i + 1) as Id);
        assert_eq!(s.title, title);
        assert!(s.favorite);
        assert_ne!(lib.checked(s.id), revised);
        assert_eq!(lib.tags(s.id), ["Сцена"]);
    }
}

// Match the writer's score preflight and validate the reference bytes independently.
fn image(i: usize, revised: bool) -> Vec<u8> {
    let mut b = load(&path("raw", i, "txt"));
    if revised {
        edit(&mut b);
    }
    let bytes = b.recovery_bytes().unwrap();
    assert_eq!(b.dirty(), revised);
    assert_eq!(b.can_undo(), revised);
    let reference = path(if revised { "managed" } else { "same" }, i, "pianino");
    assert!(fs::read(reference).unwrap() == bytes);
    let Input::Score(copy) = Input::read(Path::new("check.pianino"), &bytes).unwrap() else {
        panic!()
    };
    assert!(copy.project.bytes() == b.project.bytes());
    assert!(copy.project.song() == b.project.song());
    bytes
}

pub fn create() {
    let mut lib = open();
    let set = lib.create_set("Репетиция", &[]).unwrap();
    assert_eq!(set, 1);
    assert_eq!(lib.create_set("Редакции", &[]).unwrap(), 2);
    for i in 1..=N {
        let bytes = image(i, false);
        let id = lib
            .save_snapshot(&bytes, &format!("Партия {i:03}"), None, Some(set))
            .unwrap();
        assert_eq!(id, i as Id);
        let s = &lib.songs()[i - 1];
        assert_eq!(s.path.parent(), Some(lib.directory()));
        assert_eq!(s.digest, sha256(&bytes));
        assert!(fs::read(&s.path).unwrap() == bytes);
    }
    let ids = lib.ordered_ids(None);
    lib.favorite(&ids, true).unwrap();
    lib.verify(&ids, true).unwrap();
    lib.edit_tags(&ids, "Сцена", TagEdit::Add).unwrap();
    lib.rename(2, "Своё название").unwrap();
    lib.shift_song(None, 2, false).unwrap();
    lib.shift_song(Some(set), N as Id, false).unwrap();
    check(&lib, false);
}

pub fn repeat() {
    let mut lib = open();
    let before = lib.songs().to_vec();
    for i in 1..=N {
        let bytes = image(i, false);
        let row = &before[i - 1];
        let bound = Some((row.id, row.digest));
        for link in [None, bound] {
            let id = lib
                .save_snapshot(&bytes, "Другое имя", link, Some(1))
                .unwrap();
            assert_eq!(id, row.id);
            println!("{id}");
        }
    }
    assert_eq!(lib.songs(), before);
    check(&lib, false);
}

pub fn revise() {
    let mut lib = open();
    check(&lib, false);
    for i in 1..=N {
        let old = lib.songs()[i - 1].clone();
        let link = Some((old.id, old.digest));
        let bytes = image(i, true);
        let id = lib
            .save_snapshot(&bytes, "Не заменять название", link, Some(2))
            .unwrap();
        assert_eq!(id, old.id);
        let s = &lib.songs()[i - 1];
        assert_ne!(s.digest, old.digest);
        assert_ne!(s.path, old.path);
        assert_eq!(s.digest, sha256(&bytes));
        assert!(fs::read(&s.path).unwrap() == bytes);
        let previous = fs::read(&old.path).unwrap();
        assert_eq!(sha256(&previous), old.digest);
        // A stale association must not revert the newer revision.
        let index = fs::read("studio/music.pnlib").unwrap();
        assert!(
            lib.save_snapshot(&previous, "Старая версия", link, None)
                .is_err()
        );
        assert_eq!(index, fs::read("studio/music.pnlib").unwrap());
        println!("{id}");
    }
    check(&lib, true);
}

pub fn relocate() {
    assert!(!Path::new("raw").exists());
    let mut lib = open();
    check(&lib, true);
    fs::create_dir("moved").unwrap();
    for i in 1..=N {
        let mut row = lib.songs()[i - 1].clone();
        let moved = path("moved", i, "pianino");
        fs::rename(&row.path, &moved).unwrap();
        let index = fs::read("studio/music.pnlib").unwrap();
        // A missing file under an existing association needs explicit relinking.
        let bound = Some((row.id, row.digest));
        let data = fs::read(&moved).unwrap();
        assert!(lib.save_snapshot(&data, "Без файла", bound, None).is_err());
        assert!(!row.path.exists());
        // Same format and original material, but a different revision.
        assert!(lib.relink(row.id, path("same", i, "pianino")).is_err());
        assert_eq!(index, fs::read("studio/music.pnlib").unwrap());
        lib.relink(row.id, moved.clone()).unwrap();
        row.path = moved;
        assert_eq!(lib.songs()[i - 1], row);
        println!("{}", row.id);
    }
    check(&lib, true);
    // Exercise moves of legacy .txt files on a disposable clone of the first
    // experiment's index. The original index remains untouched.
    fs::create_dir("links").unwrap();
    fs::copy("music/music.pnlib", "links/music.pnlib").unwrap();
    let mut sources = Library::open(std::env::current_dir().unwrap().join("links")).unwrap();
    for i in 1..=N {
        let mut row = sources.songs()[i - 1].clone();
        assert!(!row.path.exists());
        let moved = path("offline", i, "txt");
        assert_eq!(digest(&moved), row.digest);
        sources.relink(row.id, moved.clone()).unwrap();
        row.path = moved;
        assert_eq!(sources.songs()[i - 1], row);
        println!("{}", row.id);
    }
    super::positions(&sources, 1);
}

pub fn readback() {
    let lib = open();
    let sources = Library::open(std::env::current_dir().unwrap().join("links")).unwrap();
    check(&lib, true);
    super::positions(&sources, 1);
    for i in 1..=N {
        let row = &lib.songs()[i - 1];
        let original = &sources.songs()[i - 1];
        assert_eq!(row.path, path("moved", i, "pianino"));
        assert_eq!(original.path, path("offline", i, "txt"));
        let copy = load(&row.path);
        assert_eq!(sha256(&copy.recovery_bytes().unwrap()), row.digest);
        assert_eq!(copy.project.edits().len(), 1);
        assert_eq!(copy.project.bookmarks().rows(0).collect::<Vec<_>>(), [0]);
        let source = load(&original.path);
        assert!(copy.project.bytes() == source.project.bytes());
        assert!(copy.project.original() == source.project.song());
        assert_eq!(sha256(copy.project.bytes()), original.digest);
    }
}
