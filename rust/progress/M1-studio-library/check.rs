//! Offline measurements of existing primitives. No desktop commands or user files.
#![allow(dead_code)]
mod collection;
mod library;
#[allow(unused_imports)]
mod notes;
mod queue;
mod shortcuts;
mod snapshots;

use collection::View;
use library::{Id, Library, TagEdit};
use notes::{Book, FIELD, selection, writing::Input};
use pianino_midi::project_file::{sha256, writing::publish_recovery};
use std::{
    fs,
    path::{Path, PathBuf},
};

const N: usize = 128;
fn path(dir: &str, i: usize, ext: &str) -> PathBuf {
    std::env::current_dir()
        .unwrap()
        .join(dir)
        .join(format!("{i:03}.{ext}"))
}
fn open() -> Library {
    Library::open(std::env::current_dir().unwrap().join("music")).unwrap()
}
fn load(p: &Path) -> Box<Book> {
    let Input::Score(book) = Input::read(p, &fs::read(p).unwrap()).unwrap() else {
        panic!("unexpected draft")
    };
    book
}
fn digest(p: &Path) -> [u8; 32] {
    sha256(&fs::read(p).unwrap())
}
fn entries(dir: &str, ext: &str) -> Vec<(PathBuf, [u8; 32])> {
    (1..=N)
        .map(|i| {
            let p = path(dir, i, ext);
            let h = digest(&p);
            (p, h)
        })
        .collect()
}

// Use exactly the velocity change and bookmark from the M1.38 score reference.
fn edit(book: &mut Book) {
    book.begin();
    let up = book.original().velocity < 127;
    book.adjust(FIELD + 4 + usize::from(up));
    let update = book.prepare_update(13).unwrap().unwrap();
    book.publish(update);
    book.finish_draft();
    book.pick();
    book.select(selection::MARKS).unwrap();
    book.select(selection::STORE).unwrap();
    book.finish_draft();
}

fn positions(lib: &Library, set: Id) {
    let mut main: Vec<Id> = (1..=256).collect();
    main.swap(0, 1);
    main.swap(128, 129);
    let mut group: Vec<Id> = (129..=256).collect();
    group.swap(126, 127);
    assert_eq!(lib.ordered_ids(None), main);
    assert_eq!(lib.ordered_ids(Some(set)), group);
    let mut view = View::default();
    view.rebuild(lib, Some(130));
    assert_eq!(view.current, 128);
    view.set = Some(set);
    view.filter(lib, Some(130));
    assert_eq!(view.current, 1);
    assert_eq!(view.unique(lib).unwrap().id, 130);
}

fn make() {
    let mut lib = open();
    assert_eq!(lib.add(entries("raw", "txt")).unwrap(), N);
    lib.shift_song(None, 2, false).unwrap();
    for dir in ["managed", "same"] {
        fs::create_dir(dir).unwrap();
    }
    for i in 1..=N {
        let src = path("raw", i, "txt");
        let mut book = load(&src);
        let original = fs::read(&src).unwrap();
        assert!(book.project.bytes() == original);
        let bytes = book.recovery_bytes().unwrap();
        assert_ne!(sha256(&bytes), sha256(&original));
        // The snapshot embeds the source basename, not just musical events.
        let other = Book::read(Path::new("alias.txt"), &original).unwrap();
        assert_ne!(sha256(&other.recovery_bytes().unwrap()), sha256(&bytes));
        book.cursor = book.project.song().notes.len() - 1;
        assert!(book.recovery_bytes().unwrap() == bytes);
        assert_eq!(book.cursor + 1, book.project.song().notes.len());
        assert!(!book.dirty() && !book.can_undo());
        let dst = path("managed", i, "pianino");
        let Input::Score(copy) = Book::recover_copy(&dst, &bytes).unwrap() else {
            panic!()
        };
        assert_eq!(copy.cursor, 0);
        assert!(copy.project.bytes() == original && copy.recovery_bytes().unwrap() == bytes);
        publish_recovery(&dst, &bytes).unwrap();
        assert!(publish_recovery(&dst, &bytes).is_err());
        assert!(fs::read(&dst).unwrap() == bytes);
        fs::copy(&dst, path("same", i, "pianino")).unwrap();
        assert!(fs::read(src).unwrap() == original);
    }
    assert_eq!(lib.add(entries("managed", "pianino")).unwrap(), N);
    let copies: Vec<Id> = (129..=256).collect();
    let set = lib.create_set("Репетиция", &copies).unwrap();
    assert_eq!(set, 1);
    lib.shift_song(None, 130, false).unwrap();
    lib.shift_song(Some(set), 256, false).unwrap();
    lib.rename(130, "Моя редакция").unwrap();
    lib.favorite(&copies, true).unwrap();
    lib.verify(&copies, true).unwrap();
    lib.edit_tags(&copies, "Разбор", TagEdit::Add).unwrap();
    positions(&lib, set);
    let index = fs::read("music/music.pnlib").unwrap();
    assert_eq!(lib.add(entries("same", "pianino")).unwrap(), 0);
    assert_eq!(index, fs::read("music/music.pnlib").unwrap());
    let (mut store, mut q) = queue::Store::open(lib.directory().into()).unwrap();
    q.add(&[&lib.songs()[1], &lib.songs()[129]], false).unwrap();
    q.current = Some(2);
    q.position = 12345;
    q.set_speed(2, 85).unwrap();
    store.save(&q).unwrap();
}

fn update() {
    let mut lib = open();
    positions(&lib, 1);
    let queue = fs::read("music/queue.pnq").unwrap();
    for i in 1..=N {
        let p = path("managed", i, "pianino");
        let row = &lib.songs()[N + i - 1];
        let id = row.id;
        assert_eq!(id, (N + i) as Id);
        assert_eq!(row.path, p);
        assert_eq!(row.digest, digest(&p));
        assert!(lib.checked(id));
        let mut b = load(&p);
        edit(&mut b);
        let changed = b.recovery_bytes().unwrap();
        assert_ne!(row.digest, sha256(&changed));
        assert!(b.dirty() && b.can_undo());
        assert_eq!(row.digest, digest(&p));
        // These are two explicit, separate calls, not a transactional save.
        b.save().unwrap();
        assert!(fs::read(&p).unwrap() == changed);
        lib.refresh(id, sha256(&changed)).unwrap();
        assert!(!b.dirty() && b.can_undo());
    }
    positions(&lib, 1);
    assert_eq!(lib.add(entries("managed", "pianino")).unwrap(), 0);
    assert_eq!(queue, fs::read("music/queue.pnq").unwrap());
}

fn reopen() {
    assert!(!Path::new("raw").exists());
    let lib = open();
    positions(&lib, 1);
    assert_eq!(lib.songs()[129].title, "Моя редакция");
    let (_, mut q) = queue::Store::open(lib.directory().into()).unwrap();
    assert_eq!(
        (q.current, q.position, q.items[0].speed),
        (Some(2), 12345, 85)
    );
    assert_ne!(q.items[1].digest, lib.songs()[129].digest);
    assert!(q.add(&[&lib.songs()[129]], false).is_err());
    for i in 1..=N {
        let row = &lib.songs()[N + i - 1];
        assert!(row.favorite && !lib.checked(row.id));
        assert_eq!(lib.tags(row.id), ["Разбор"]);
        assert_eq!(row.digest, digest(&row.path));
        let mut b = load(&row.path);
        assert_eq!(b.project.edits().len(), 1);
        assert_eq!(b.project.bookmarks().rows(0).collect::<Vec<_>>(), [0]);
        assert!(!b.dirty() && !b.can_undo());
        assert_eq!(sha256(b.project.bytes()), lib.songs()[i - 1].digest);
        assert_eq!(sha256(&b.recovery_bytes().unwrap()), row.digest);
        b.export().unwrap();
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("make") => make(),
        Some("update") => update(),
        Some("reopen") => reopen(),
        Some("create") => snapshots::create(),
        Some("repeat") => snapshots::repeat(),
        Some("revise") => snapshots::revise(),
        Some("relocate") => snapshots::relocate(),
        Some("readback") => snapshots::readback(),
        _ => panic!("run verify.py"),
    }
}
