//! Three different processes write manual history, restore to new paths,
//! then reopen the published copies with no access to the history or inputs.
#![allow(dead_code)]
#[allow(unused_imports)]
mod notes;
mod recovery;
mod shortcuts;

use notes::{Book, FIELD, selection, writing::Input};
use pianino_midi::project_file::{sha256, writing::publish_recovery};
use pianino_preview::{Preview, bank::Bank};
use recovery::{Reason, Store};
use std::{fs, path::Path};

const NUM: usize = 128;
const SUFFIX: &str = "\r\n; Проверка 🎹\n[tu";

fn hash(data: &[u8]) -> String {
    sha256(data).map(|v| format!("{v:02x}")).concat()
}

fn load(path: &Path, bytes: &[u8]) -> Box<Book> {
    let Input::Score(book) = Input::read(path, bytes).unwrap() else {
        panic!("Expected a playable score at {}", path.display());
    };
    book
}

fn edit(b: &mut Book) {
    b.begin();
    let up = b.original().velocity < 127;
    b.adjust(FIELD + 4 + usize::from(up));
    let next = b.prepare_update(13).unwrap().unwrap();
    b.publish(next);
    b.finish_draft();
    b.pick();
    b.select(selection::MARKS).unwrap();
    b.select(selection::STORE).unwrap();
    b.finish_draft();
}

fn break_chord(b: &mut Book) {
    b.open_text().unwrap();
    let editor = b.text.as_mut().unwrap();
    editor.pad.layout(59, 9);
    let end = editor.pad.text().len();
    editor.pad.select(end, end);
    editor.pad.replace(SUFFIX).unwrap();
    editor.edited();
    assert!(editor.check().is_none());
    let end = editor.pad.text().len();
    editor.pad.select(end, end - 3);
}

fn report(id: usize, kind: &str, b: &Book, bytes: &[u8]) {
    let p = &b.project;
    let sheet = p.sheet().unwrap();
    assert_eq!(p.original().notes.len(), sheet.notes.len());
    assert_eq!(p.song().notes.len(), sheet.notes.len());
    assert_eq!(p.edits().len(), 1);
    let v = b.original().velocity;
    let edited = if v == 127 { 126 } else { v + 1 };
    assert_eq!(b.edit().velocity, Some(edited));
    assert_eq!(b.info().edited.velocity, edited);
    assert_eq!(p.bookmarks().rows(0).collect::<Vec<_>>(), [0]);
    let (text, top) = if kind == "draft" {
        assert!(bytes.starts_with(b"PNPROJ05"));
        let editor = b.text.as_ref().unwrap();
        let snapshot = editor.snapshot(true);
        assert!(snapshot.text.ends_with(SUFFIX));
        assert!(snapshot.top > 0);
        assert_eq!(snapshot.anchor, snapshot.text.len());
        assert_eq!(snapshot.caret + 3, snapshot.anchor);
        assert_eq!(editor.pad.selected(), "[tu");
        assert_eq!(editor.error.as_ref().unwrap().start, snapshot.caret);
        (snapshot.text.len(), snapshot.top)
    } else {
        assert!(bytes.starts_with(b"PNPROJ04"));
        assert!(b.text.is_none());
        (0, 0)
    };
    println!(
        "{id:03},{kind},{},{},{},{},{},{},{v},{edited},{text},{top},{},{}",
        hash(p.bytes()),
        p.bytes().len(),
        sheet.version,
        sheet.notes.len(),
        sheet.events.len(),
        p.song().notes.len(),
        bytes.len(),
        hash(bytes)
    );
}

fn save() {
    let store = Store::new("history".into());
    for id in 1..=NUM {
        let path = Path::new("raw").join(format!("{id:03}.txt"));
        let source = fs::read(&path).unwrap();
        let mut book = load(&path, &source);
        edit(&mut book);
        for kind in ["score", "draft"] {
            if kind == "draft" {
                break_chord(&mut book);
            }
            let bytes = book.recovery_bytes().unwrap();
            let title = format!("Партия {id:03} · {kind}");
            store.put(&bytes, Reason::Manual, &title).unwrap();
            assert!(book.dirty() && book.can_undo());
            assert!(!path.with_extension("pianino").exists());
            report(id, kind, &book, &bytes);
        }
        assert!(fs::read(path).unwrap() == source);
    }
}

fn restore() {
    assert!(!Path::new("raw").exists() && !Path::new("history").exists());
    let bank = Bank::decode(&fs::read("bank.bin").unwrap()).unwrap();
    let store = Store::new("Перенесённая история".into());
    let entries = store.list().unwrap();
    assert_eq!(entries.len(), NUM * 2);
    fs::create_dir("copies").unwrap();
    for (pos, entry) in entries.iter().rev().enumerate() {
        let id = pos / 2 + 1;
        let kind = ["score", "draft"][pos % 2];
        assert_eq!(entry.title, format!("Партия {id:03} · {kind}"));
        assert_eq!(entry.reason, Reason::Manual);
        let path = Path::new("copies").join(format!("{id:03}-{kind}.pianino"));
        let bytes = store.load(entry).unwrap();
        let Input::Score(mut candidate) = Book::recover_copy(&path, &bytes).unwrap() else {
            panic!("Unexpected loose draft");
        };
        assert!(!candidate.dirty() && !path.exists());
        Preview::prepare(candidate.project.song(), &bank).unwrap();
        publish_recovery(&path, &bytes).unwrap();
        assert!(publish_recovery(&path, &bytes).is_err());
        assert!(fs::read(&path).unwrap() == bytes);
        candidate.save().unwrap();
        assert!(fs::read(&path).unwrap() == bytes);
        assert!(store.load(entry).unwrap() == bytes);
        report(id, kind, &candidate, &bytes);
    }
    assert_eq!(store.list().unwrap(), entries);
}

fn reopen() {
    assert!(!Path::new("raw").exists() && !Path::new("Перенесённая история").exists());
    for id in 1..=NUM {
        for kind in ["score", "draft"] {
            let path = Path::new("copies").join(format!("{id:03}-{kind}.pianino"));
            let bytes = fs::read(&path).unwrap();
            let mut book = load(&path, &bytes);
            assert!(!book.dirty());
            assert!(book.recovery_bytes().unwrap() == bytes);
            book.export().unwrap();
            assert!(fs::read(path.with_extension("original.txt")).unwrap() == book.project.bytes());
            report(id, kind, &book, &bytes);
        }
    }
}

fn main() {
    println!(
        "id,kind,source_sha256,source_bytes,version,attacks,events,edited_notes,velocity_before,velocity_after,draft_utf8_bytes,top_zero_based,project_bytes,project_sha256"
    );
    match std::env::args().nth(1).as_deref() {
        Some("save") => save(),
        Some("restore") => restore(),
        Some("reopen") => reopen(),
        _ => panic!("Run through verify.py in a new temporary directory"),
    }
}
