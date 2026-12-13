//! Run via verify.py in a temporary directory with 128 anonymous source files.
#![allow(dead_code)]
mod collection;
mod library;
#[allow(unused_imports)]
mod notes;
mod queue;
mod sets;
mod shortcuts;

use collection::View;
use library::Library;
use notes::writing::Input;
use pianino_midi::project_file::sha256;
use std::{fs, path::PathBuf};

fn scan(dir: &str) -> Vec<(PathBuf, [u8; 32])> {
    let mut notes = 0;
    let mut files: Vec<_> = fs::read_dir(std::env::current_dir().unwrap().join(dir))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let data = fs::read(&path).unwrap();
            let Input::Score(book) = Input::read(&path, &data).unwrap() else {
                panic!("Unexpected draft")
            };
            assert!(book.project.bytes() == data);
            notes += book.project.original().notes.len();
            (path, sha256(&data))
        })
        .collect();
    assert_eq!((files.len(), notes), (128, 217_065));
    files.sort_unstable();
    files
}

fn main() {
    let open = || Library::open("index".into()).unwrap();
    let index = || fs::read("index/music.pnlib").unwrap();
    let mut lib = open();
    let mut files = scan("raw");
    files.reverse();
    let copies = std::env::current_dir().unwrap().join("copies");
    fs::create_dir(&copies).unwrap();
    for (path, _) in &files {
        fs::copy(path, copies.join(path.file_name().unwrap())).unwrap();
    }
    let duplicates = scan("copies");
    let batch = files.iter().chain(&duplicates).cloned().collect();
    assert_eq!(lib.add(batch).unwrap(), 128);
    for (song, (path, digest)) in lib.songs().iter().zip(&files) {
        assert_eq!((&song.path, song.digest), (path, *digest));
    }
    let first = index();
    assert_eq!(lib.add(duplicates).unwrap(), 0);
    assert_eq!(first, index());
    fs::remove_dir_all(copies).unwrap();

    let stars: Vec<_> = lib
        .songs()
        .iter()
        .filter(|s| s.digest[0] % 2 == 1)
        .map(|s| s.id)
        .collect();
    assert_eq!(stars.len(), 65);
    lib.favorite(&stars, true).unwrap();
    let mut view = View::default();
    view.query = "  3.2   эТюД ".into();
    view.rebuild(&lib, None);
    assert_eq!(view.rows.len(), 98);
    view.favorites = true;
    view.filter(&lib, None);
    assert_eq!(view.rows.len(), 51);
    let cursor = view.song(&lib, 17).unwrap().id;
    // Two equal titles should keep separate identities and remain searchable
    // through their original filenames.
    for i in [0, 1] {
        lib.rename(view.song(&lib, i).unwrap().id, "Общее имя 🎹")
            .unwrap();
    }
    let original = lib.songs().to_vec();
    for s in &original {
        let hash = s.digest.map(|b| format!("{b:02x}")).concat();
        println!("{hash} {}", u8::from(s.favorite));
    }
    let before = index();
    view.rebuild(&lib, Some(cursor));
    assert_eq!(view.unique(&lib).unwrap().id, cursor);
    view.toggle_all(&lib);
    let ids = view.ids();
    assert_eq!(ids.len(), 51);
    let order = view.rows.clone();
    view.resort(&lib);
    assert_ne!(view.rows, order);
    assert!(view.all_marked());
    assert_eq!(view.ids(), ids);
    assert_eq!(view.selected(&lib), Some(cursor));
    for &i in &view.rows {
        let digest = lib.songs()[i].digest;
        println!("{}", digest.map(|b| format!("{b:02x}")).concat());
    }
    view.toggle_all(&lib);
    assert!(view.ids().is_empty());
    view.toggle_all(&lib);
    assert_eq!(view.ids(), ids);
    assert_eq!(before, index());
    lib.remove(&view.ids()).unwrap();
    drop(lib);

    let mut lib = open();
    assert!(lib.can_undo());
    let visible: Vec<_> = original
        .iter()
        .filter(|s| !ids.contains(&s.id))
        .cloned()
        .collect();
    assert_eq!(visible.len(), 77);
    assert_eq!(lib.songs(), visible);
    view.rebuild(&lib, None);
    assert!(view.rows.is_empty() && view.ids().is_empty());
    assert_eq!(scan("raw"), files.into_iter().rev().collect::<Vec<_>>());
    lib.undo().unwrap();
    assert_eq!(index(), before);
    assert_eq!(lib.songs(), original);
    view.rebuild(&lib, Some(cursor));
    assert_eq!(view.rows.len(), 51);
    view.reset_filters(&lib);
    assert!(view.alphabetical && view.query.is_empty() && !view.favorites);
    assert_eq!(view.rows.len(), 128);
    assert_eq!(view.ids(), [cursor]);
    drop(lib);

    fs::rename("raw", "Перенос").unwrap();
    let mut lib = open();
    assert_eq!(lib.songs(), original);
    assert!(
        lib.songs()
            .iter()
            .all(|s| matches!(fs::read(&s.path),Err(e) if e.kind()==std::io::ErrorKind::NotFound))
    );
    let moved = scan("Перенос");
    assert_eq!(lib.add(moved.clone()).unwrap(), 128);
    let mut expected = original;
    for (song, (path, digest)) in expected.iter_mut().zip(moved.iter().rev()) {
        assert_eq!(song.digest, *digest);
        song.path = path.clone();
    }
    assert_eq!(open().songs(), expected);
    let last = index();
    assert_eq!(lib.add(moved).unwrap(), 0);
    assert_eq!(index(), last);
    sets::verify(lib);
}
