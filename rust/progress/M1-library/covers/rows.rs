use crate::cache::{CAPACITY, Change, Image, Thumbnails, Ticket};
use crate::library::{Id, Library};
use pianino_midi::project_file::sha256;
use std::{fs, os::unix::fs::MetadataExt, path::Path};

type Key = (Id, [u8; 32]);

// Only cursor and hit-testing semantics are exercised here. No window is opened.
fn positions(l: &Layout, p: &Panel, lib: &Library) -> Vec<(Id, usize, i32)> {
    let n = l.music_count();
    let first = p.view.current / n * n;
    let mut result = Vec::new();
    for offset in 0..n {
        let i = first + offset;
        let y = TOP + offset as i32 * HEIGHT;
        let hit = |x| l.music_hit(p, l.px(x), l.px(y + 19));
        let song = p.view.song(lib, i);
        assert_eq!(hit(95), song.map(|_| Cover(i)));
        assert_eq!(hit(136), song.map(|_| Row(i)));
        assert_eq!(hit(55), song.map(|_| Mark(i)));
        if let Some(song) = song {
            assert!(y + HEIGHT <= l.h - 118);
            result.push((song.id, i, l.px(y)));
        }
    }
    result
}

fn color(key: [u8; 32]) -> u32 {
    u32::from_le_bytes(key[..4].try_into().unwrap()) | 0xff00_0000
}

fn pixels(c: &Thumbnails, keys: &[Key]) {
    assert!(c.len() <= CAPACITY);
    for &(id, key) in keys {
        let (width, height, data) = c.get(id).unwrap().data();
        assert_eq!((width, height), (16, 16));
        assert_eq!(data, &[color(key); 256]);
    }
}

fn reply(c: &mut Thumbnails, t: Ticket) -> Change {
    c.complete(
        t,
        Some(Image::new(16, 16, vec![color(t.key); 256]).unwrap()),
    )
}

fn unchanged(c: &mut Thumbnails, keys: &[Key]) {
    assert!(c.page(keys).is_empty());
    assert!(c.take_changes().is_empty());
}

fn exercise(
    l: &Layout,
    p: &Panel,
    lib: &Library,
    c: &mut Thumbnails,
    late: Option<Ticket>,
    label: &str,
) -> Vec<Key> {
    let old = positions(l, p, lib);
    let selected = p.view.selected(lib).unwrap();
    let marks = p.view.ids();
    let rows = p.view.rows.clone();
    let focus = Row(p.view.current);
    let index = lib.directory().join("music.pnlib");
    let stamp = |path: &Path| {
        let m = fs::metadata(path).unwrap();
        (m.ino(), m.modified().unwrap(), m.len())
    };
    let reference = stamp(&index);
    assert_eq!(marks.len(), 2);
    let mut keys: Vec<Key> = old
        .iter()
        .map(|&(id, i, _)| (id, p.view.song(lib, i).unwrap().digest))
        .collect();
    let requests = c.page(&keys);
    let hits = c.take_changes();
    assert!(hits.iter().all(|&id| keys.iter().any(|k| k.0 == id)));
    if let Some(t) = late {
        assert!(!keys.iter().any(|row| row.0 == t.id));
        assert_eq!(reply(c, t), Change::None);
    }
    unchanged(c, &keys);
    let initial = requests.len();
    assert_eq!(initial + hits.len(), keys.len());
    for t in requests.into_iter().rev() {
        assert!(keys.contains(&(t.id, t.key)));
        assert_eq!(reply(c, t), Change::Row(t.id));
    }
    pixels(c, &keys);

    for step in 0..50usize {
        let i = step % keys.len();
        let id = keys[i].0;
        let previous = keys[i].1;
        keys[i].1 = sha256(&[id.to_le_bytes(), (step as u64).to_le_bytes()].concat());
        let requests = c.page(&keys);
        assert_eq!(requests.len(), 1);
        let t = requests[0];
        assert_eq!((t.id, t.key), keys[i]);
        assert!(c.take_changes().is_empty());
        unchanged(c, &keys); // A repeated request while the first is still in flight.
        assert_eq!(c.get(id).unwrap().data().2, &[color(previous); 256]);
        assert_eq!(reply(c, t), Change::Row(id));
        assert_eq!(reply(c, t), Change::None);
        unchanged(c, &keys); // No requests or row updates on an identical ready page.
        pixels(c, &keys);
        assert_eq!(positions(l, p, lib), old);
        assert_eq!(p.view.rows, rows);
        assert_eq!(Row(p.view.current), focus);
        assert_eq!(p.view.selected(lib), Some(selected));
        assert_eq!(p.view.ids(), marks);
        assert_eq!(stamp(&index), reference);
    }
    lib.verify_current().unwrap();
    println!(
        "{}x{} {label} total={} shown={} initial={initial} updates=50 inert=50",
        l.width,
        l.height,
        rows.len(),
        old.len()
    );
    keys
}

pub fn run() {
    let lib = Library::open(std::env::current_dir().unwrap().join("index")).unwrap();
    assert_eq!(lib.songs().len(), 10_000);
    for (w, h, n) in [(880, 520, 6), (1280, 720, 11), (3840, 2160, 47)] {
        let l = Layout::new(w, h, 96);
        assert_eq!(l.music_count(), n);
        let mut c = Thumbnails::default();
        let mut p = Panel {
            arranging: false,
            name: None,
            view: View::default(),
        };
        p.view.rebuild(&lib, None);
        p.view.select(&lib, 1, true, false);
        let mut first = exercise(&l, &p, &lib, &mut c, None, "start");
        assert_eq!(first.len(), n);
        // The user moves the keyboard cursor while the previous row is loading.
        first[1].1 = [0x77; 32];
        let requests = c.page(&first);
        assert_eq!(requests.len(), 1);
        let delayed = requests[0];
        assert_eq!(Some(delayed.id), p.view.selected(&lib));
        p.view.select(&lib, 2, false, false);
        unchanged(&mut c, &first);
        let current = first[2].0;
        assert_eq!(reply(&mut c, delayed), Change::Row(first[1].0));
        assert_eq!(p.view.selected(&lib), Some(current));
        assert_eq!(p.view.ids(), [current]);
        pixels(&c, &first);
        p.view.select(&lib, 0, false, false);
        p.view.select(&lib, 9999, true, false);
        let mut tail = exercise(&l, &p, &lib, &mut c, None, "last");
        assert_eq!(tail.len(), 10_000 % n);
        tail.last_mut().unwrap().1 = [0x7f; 32];
        let delayed = c.page(&tail);
        assert_eq!(delayed.len(), 1);
        assert_eq!(delayed[0].id, 10_000);
        assert!(c.take_changes().is_empty());
        p.view.query = "нОЧЬ".to_owned();
        p.view.alphabetical = true;
        p.view.filter(&lib, Some(10_000));
        let mut expected: Vec<usize> = (0..10_000).filter(|i| i * 7919 % 4 == 2).collect();
        expected.sort_by_key(|i| i * 7919 % 2500);
        assert_eq!(p.view.rows, expected);
        p.view.select(&lib, 3, true, false);
        let filtered = exercise(&l, &p, &lib, &mut c, Some(delayed[0]), "filtered");
        assert_eq!(filtered.len(), n);
        p.view.query = "нет совпадений".into();
        p.view.filter(&lib, None);
        assert!(positions(&l, &p, &lib).is_empty());
        assert!(c.page(&[]).is_empty());
        unchanged(&mut c, &[]);
        assert!(filtered.iter().all(|&(id, _)| c.get(id).is_none()));
        assert_eq!(c.len(), CAPACITY);
    }
}
