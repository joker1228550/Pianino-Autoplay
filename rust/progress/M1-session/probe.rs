//! Compiled by verify.py as a standalone crate rooted at crates/neon/src.
#![allow(dead_code, unused_imports)]
mod library;
mod notes;
mod queue;
mod recovery;
mod session;
mod shortcuts;

use library::Library;
use notes::Book;
use pianino_midi::project_file::{sha256, writing};
use pianino_preview::RATE;
use recovery::{Reason, Store};
use session::{Choice, Pin, Request};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const RAW: &str = "; Этюд 🎹\r\n[";
const APPLIED: &str = "qwe";
const POSITION: u64 = RATE as u64 * 3210 / 1000;
const QUEUE_POSITION: u64 = RATE as u64 / 5;

fn paths() -> (PathBuf, Store) {
    let home = std::env::current_dir().unwrap();
    (home.join("Музыка"), Store::new(home.join("Версии")))
}

fn edit(book: &mut Book, text: &str) {
    book.open_text().unwrap();
    let e = book.text.as_mut().unwrap();
    e.pad.select_all();
    e.pad.replace(text).unwrap();
    e.edited();
}

fn prepare(fixtures: &Path) {
    let (dir, history) = paths();
    let mut lib = Library::open(dir.clone()).unwrap();
    let mut batch = vec![];
    for name in ["t10-chords.mid", "p06-dusk.mid", "t08-tail.autoplay"] {
        let raw = fs::read(fixtures.join(name)).unwrap();
        let path = std::env::current_dir().unwrap().join(name);
        fs::write(&path, &raw).unwrap();
        batch.push((path, sha256(&raw)));
    }
    assert_eq!(lib.add(batch).unwrap(), 3);
    // ID 2 is the first displayed row and has the same title as ID 3.
    lib.rename(2, "Этюд").unwrap();
    lib.rename(3, "Этюд").unwrap();
    lib.shift_song(None, 2, false).unwrap();
    let [a, b, c] = lib.songs() else {
        panic!("fixture count")
    };
    let mut book = Book::read(&a.path, &fs::read(&a.path).unwrap()).unwrap();
    edit(&mut book, APPLIED);
    let part = book.text.as_mut().unwrap().check().unwrap();
    book.apply_text(&part).unwrap();
    edit(&mut book, RAW);
    book.text
        .as_mut()
        .unwrap()
        .pad
        .select(RAW.len(), RAW.len() - 1);
    let draft = book.recovery_bytes().unwrap();
    let entry = history.put(&draft, Reason::Switch, &a.title).unwrap();
    assert_eq!(entry.digest, sha256(&draft));
    let mut session = session::Store::open(dir.clone()).unwrap();
    assert!(session.opened().is_none() && session.draft().is_none());
    let pin = Pin {
        digest: entry.digest,
        link: Some((a.id, a.digest)),
    };
    session.save(None, Some(pin)).unwrap();

    let (mut store, mut q) = queue::Store::open(dir).unwrap();
    q.add(&[b, c], false).unwrap();
    q.current = Some(b.id);
    q.position = 4410;
    store.save(&q).unwrap();
    q.current = Some(c.id);
    q.position = QUEUE_POSITION;
    store.save(&q).unwrap();
    assert_eq!(history.list().unwrap().len(), 1);

    let studio = Book::read(&b.path, &fs::read(&b.path).unwrap()).unwrap();
    let closed = studio.recovery_bytes().unwrap();
    history.put(&closed, Reason::Close, &b.title).unwrap();
    session
        .save(
            Some(Choice {
                id: b.id,
                digest: b.digest,
                frame: POSITION,
            }),
            None,
        )
        .unwrap();
    assert_eq!(session.draft(), Some(pin));
}

fn by_hash(store: &Store, digest: [u8; 32]) -> Option<Vec<u8>> {
    let entry = store
        .list()
        .unwrap()
        .into_iter()
        .find(|e| e.digest == digest && matches!(e.reason, Reason::Switch | Reason::Close))?;
    store.load(&entry).ok()
}

fn read_score(path: &Path) -> Result<(Book, [u8; 32]), String> {
    let mut bytes = Vec::new();
    let max = writing::MAX_BYTES as u64;
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err("too large".into());
    }
    Ok((Book::read(path, &bytes)?, sha256(&bytes)))
}

fn reopen() {
    let (dir, history) = paths();
    let loaded = session::Store::open(dir.clone()).unwrap();
    let pin = loaded.draft().unwrap();
    let wanted = pin.digest;
    let last = loaded.opened().unwrap();
    let Choice {
        id,
        digest,
        frame: position,
    } = last;
    let index = || fs::read(dir.join("music.pnlib")).unwrap();
    let queue = || fs::read(dir.join("queue.pnq")).unwrap();
    let before = (index(), queue());
    let mut lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.ordered_ids(None), [2, 1, 3]);
    assert_eq!(lib.songs()[1].title, lib.songs()[2].title);
    let a = &lib.songs()[0];
    assert_eq!(pin.link, Some((a.id, a.digest)));
    assert!(library::source_matches(a));
    let b = lib.songs().iter().find(|s| s.id == id).unwrap().clone();
    assert_eq!((id, b.digest, position), (2, digest, 141_561));
    let q = queue::Store::open(dir.clone()).unwrap().1;
    assert_eq!((q.current, q.position), (Some(3), 8820));
    let first = history.list().unwrap().remove(0);
    assert_eq!(first.reason, Reason::Close);
    let current = history.load(&first).unwrap();
    assert_ne!(sha256(&current), wanted);

    // StudioConvenience3130: the Continue row was rendered before another
    // session replaced the global choice. Same title, different song and cue.
    let old = &lib.songs()[2];
    let captured = Choice {
        id: old.id,
        digest: old.digest,
        frame: RATE as u64,
    };
    let displayed = choice::capture_row(&dir, captured, last, pin);
    let latest = session::Store::open(dir.clone()).unwrap().opened();
    assert_eq!(old.title, b.title);
    assert!(Request::Latest.resolve(None).is_none());
    assert_eq!(displayed.resolve(None), Some(captured));
    let explicit = displayed
        .resolve(latest)
        .unwrap()
        .prepare(&lib, read_score)
        .unwrap();
    let recent = Request::Latest
        .resolve(latest)
        .unwrap()
        .prepare(&lib, read_score)
        .unwrap();
    assert_eq!((explicit.song.id, explicit.frame), (3, 44_100));
    assert_eq!((recent.song.id, recent.frame), (2, 141_561));
    assert_ne!(explicit.frame, q.position);
    assert_ne!(explicit.book.project.bytes(), recent.book.project.bytes());
    let last_whole_frame = explicit.book.project.song().duration_us * u64::from(RATE) / 1_000_000;
    for frame in [0, last_whole_frame] {
        let chosen = Choice { frame, ..captured }
            .prepare(&lib, read_score)
            .unwrap();
        assert_eq!((chosen.song.id, chosen.frame), (captured.id, frame));
    }
    for bad in [
        Choice {
            frame: last_whole_frame + 1,
            ..captured
        },
        Choice { id: 0, ..last },
        Choice {
            digest: captured.digest,
            ..last
        },
        Choice {
            frame: u64::MAX,
            ..last
        },
    ] {
        assert!(bad.prepare(&lib, read_score).is_err());
    }
    println!("ID18: displayed C at 1000 ms vs latest B at 3210 ms vs queue C at 200 ms");

    let good = fs::read(&b.path).unwrap();
    assert_eq!(sha256(&good), digest);
    lib.relink(id, b.path.clone()).unwrap();
    let studio = Book::read(&b.path, &good).unwrap();
    assert_eq!(studio.recovery_bytes().unwrap(), current);
    assert!(position * 1_000_000 < studio.project.song().duration_us * u64::from(RATE));
    // A well-formed different MIDI must be rejected despite the same ID,
    // the same path, an unchanged library and a successful format check.
    let other = fs::read(&lib.songs()[0].path).unwrap();
    assert_ne!(sha256(&other), digest);
    fs::write(&b.path, &other).unwrap();
    assert!(Book::read(&b.path, &fs::read(&b.path).unwrap()).is_ok());
    assert!(lib.relink(id, b.path.clone()).is_err());
    assert!(last.prepare(&lib, read_score).is_err());
    assert_eq!(
        displayed
            .resolve(latest)
            .unwrap()
            .prepare(&lib, read_score)
            .unwrap()
            .frame,
        44_100
    );
    assert_eq!(lib.songs().iter().find(|s| s.id == id), Some(&b));
    assert_eq!((index(), queue()), before);
    assert_eq!(studio.recovery_bytes().unwrap(), current);
    fs::write(&b.path, &good).unwrap();
    lib.relink(id, b.path.clone()).unwrap();
    println!("ID18: B=2 @ 141561 frames, queue C=3 @ 8820; substituted valid MIDI rejected");

    // A legitimately moved source retains its ID, content and position.
    let moved = dir.join("Перенесённая.midi");
    fs::rename(&b.path, &moved).unwrap();
    assert!(last.prepare(&lib, read_score).is_err());
    lib.relink(id, moved.clone()).unwrap();
    let from_new_path = last.prepare(&lib, read_score).unwrap();
    assert_eq!(from_new_path.song.path, moved);
    assert_eq!(from_new_path.frame, position);
    assert_eq!(from_new_path.book.project.bytes(), good);
    assert_eq!(from_new_path.song.title, b.title);
    assert_eq!(from_new_path.song.digest, digest);
    fs::rename(&moved, &b.path).unwrap();
    lib.relink(id, b.path.clone()).unwrap();
    assert_eq!((index(), queue()), before);

    // If the row was removed, do not silently substitute the new global choice.
    lib.remove(&[captured.id]).unwrap();
    assert!(
        displayed
            .resolve(latest)
            .unwrap()
            .prepare(&lib, read_score)
            .is_err()
    );
    assert_eq!(last.prepare(&lib, read_score).unwrap().frame, position);
    lib.undo().unwrap();
    assert_eq!(captured.prepare(&lib, read_score).unwrap().frame, 44_100);
    assert_eq!((index(), queue()), before);

    choice::reject_damage(&dir);
    let restored = by_hash(&history, wanted).unwrap();
    assert_eq!(sha256(&restored), wanted);
    let out = dir.join("Рабочая.pianino");
    fs::write(&out, &current).unwrap();
    assert!(writing::publish_recovery(&out, &restored).is_err());
    assert_eq!(fs::read(&out).unwrap(), current);
    let copy = dir.join("Возврат.pianino");
    Book::recover_copy(&copy, &restored).unwrap();
    history.put(&current, Reason::Restore, &b.title).unwrap();
    writing::publish_recovery(&copy, &restored).unwrap();
    let mut book = Book::read(&copy, &fs::read(&copy).unwrap()).unwrap();
    let editor = book.text.as_ref().unwrap();
    let issue = editor.error.as_ref().unwrap();
    assert_eq!(&RAW[issue.start..issue.end], "[");
    assert_eq!(
        editor.snapshot(true),
        writing::Draft {
            text: RAW.into(),
            anchor: RAW.len(),
            caret: RAW.len() - 1,
            top: 1,
            resume: true,
        }
    );
    assert_eq!(book.project.song().notes.len(), 3);
    assert_eq!(
        book.project.bytes(),
        pianino_midi::notation::compile(APPLIED).unwrap().bytes()
    );
    assert_eq!(book.recovery_bytes().unwrap(), restored);
    book.close_text();
    book.return_source();
    assert_eq!(book.project.bytes(), other);
    assert_eq!(history.load(&first).unwrap(), current);
    let saved = history.list().unwrap().remove(0);
    assert_eq!(saved.reason, Reason::Restore);
    assert_eq!(history.load(&saved).unwrap(), current);
    println!(
        "ID7: found A behind Close(B); raw draft, reverse selection, scroll, valid part and MIDI restored"
    );

    let protected = history
        .list()
        .unwrap()
        .into_iter()
        .find(|e| sha256(&history.load(e).unwrap()) == wanted)
        .unwrap();
    assert_eq!(protected.reason, Reason::Switch);
    let file = fs::read_dir(std::env::current_dir().unwrap().join("Версии"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| fs::read(p).unwrap().ends_with(&restored))
        .unwrap();
    let mut damaged = fs::read(&file).unwrap();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(file, damaged).unwrap();
    assert!(history.load(&protected).is_err());
    assert!(by_hash(&history, wanted).is_none());
    assert_eq!(history.load(&saved).unwrap(), current);
    assert_eq!(fs::read(copy).unwrap(), restored);
    assert_eq!(queue::Store::open(dir.clone()).unwrap().1, q);
    assert_eq!((index(), queue()), before);
    for s in lib.songs() {
        assert_eq!(sha256(&fs::read(&s.path).unwrap()), s.digest);
    }
    assert_eq!(
        session::Store::open(dir.clone()).unwrap().draft(),
        Some(pin)
    );
    assert_eq!(session::Store::open(dir).unwrap().opened(), Some(last));
    println!(
        "PASS: corrupt draft and three damaged session files refused, newer B and originals intact, library and queue byte-identical"
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    match args.next().unwrap().to_str().unwrap() {
        "prepare" => prepare(Path::new(&args.next().unwrap())),
        "reopen" => reopen(),
        _ => panic!("expected prepare or reopen"),
    }
}
