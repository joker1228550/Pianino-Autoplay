//! Read only numbered copies in a private directory created by verify_core.py.
use pianino_midi::{
    Edit, MAX_NOTES, Project,
    legacy_stream::{self, Stream},
    project_file::{decode_layers, save_layers},
};
use std::{collections::BTreeSet, fs, time::Instant};
fn refs(p: &[Option<Project>; 2]) -> [Option<&Project>; 2] {
    [p[0].as_ref(), p[1].as_ref()]
}
fn large() -> Project {
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    bytes.extend((MAX_NOTES as u32 * 8 + 4).to_be_bytes());
    for i in 0..MAX_NOTES {
        let key = 48 + (i % 32) as u8;
        bytes.extend([0, 0x90, key, 77, 12, 0x80, key, 0]);
    }
    bytes.extend([0, 255, 47, 0]);
    Project::new(&bytes).unwrap()
}
fn fill(p: &mut Project, dense: bool) {
    let original = p.clone();
    let n = p.ids().len();
    let full: BTreeSet<usize> = (0..n).collect();
    for slot in 0..16 {
        let rows: BTreeSet<_> = if dense || slot == 0 {
            BTreeSet::new()
        } else {
            (slot..n).step_by(29).chain([n - 1]).collect()
        };
        let choice = if dense || slot == 0 { &full } else { &rows };
        assert!(p.set_bookmark(slot, Some(choice)).unwrap());
        assert_eq!(p.bookmarks().count(slot), choice.len());
        assert!(p.bookmarks().rows(slot).eq(choice.iter().copied()));
        assert!(std::ptr::eq(original.song(), p.song()));
        assert_eq!(p.bookmarks().len(), slot + 1);
    }
    let ready = p.clone();
    assert!(std::ptr::eq(ready.bookmarks(), p.bookmarks()));
    for _ in 0..16 {
        assert!(p.undo().unwrap());
    }
    assert!(p.bookmarks().is_empty());
    for _ in 0..16 {
        assert!(p.redo().unwrap());
    }
    assert_eq!(ready.bookmarks(), p.bookmarks());
    assert!(std::ptr::eq(original.song(), p.song()));
}
fn test(id: usize, path: &std::path::Path) {
    let mut root = if id == 0 {
        large()
    } else {
        Project::open(&fs::read(path.parent().unwrap().join(id.to_string())).unwrap()).unwrap()
    };
    let mut extra = [Stream::MidiEvents, Stream::SourceData].map(|stream| {
        if legacy_stream::count(&root, stream) == 0 {
            return None;
        }
        let mut p = Project::new(&legacy_stream::encode_tracks(&root, stream).unwrap()).unwrap();
        let mut mixer = p.mix().clone();
        mixer.current.light = true;
        p.set_mix(mixer).unwrap();
        let first = p.ids()[0];
        p.set(&[(
            first,
            Edit {
                velocity: Some(82),
                ..Default::default()
            },
        )])
        .unwrap();
        Some(p)
    });
    let plain = save_layers(path, &root, refs(&extra), 0, "song", None).unwrap();
    let before = fs::read(path).unwrap();
    let t = Instant::now();
    fill(&mut root, id == 0);
    for p in extra.iter_mut().flatten() {
        fill(p, false);
    }
    let fill_ms = t.elapsed().as_secs_f64() * 1000.;
    let active = if extra[1].is_some() {
        2
    } else if extra[0].is_some() {
        1
    } else {
        0
    };
    let t = Instant::now();
    let token = save_layers(path, &root, refs(&extra), active, "song", Some(plain)).unwrap();
    let bytes = fs::read(path).unwrap();
    let (mut loaded, mut others, view) = decode_layers(&bytes).unwrap();
    let read_write_ms = t.elapsed().as_secs_f64() * 1000.;
    assert_eq!(view, active);
    assert_eq!(loaded.revision, token);
    assert_eq!(
        token,
        save_layers(
            path,
            &loaded.project,
            refs(&others),
            active,
            "song",
            Some(token)
        )
        .unwrap()
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
    let mut totals = 0;
    let mut rows = 0;
    let mut project_count = 0;
    for (a, b) in std::iter::once(&root)
        .chain(extra.iter().flatten())
        .zip(std::iter::once(&mut loaded.project).chain(others.iter_mut().flatten()))
    {
        assert_eq!(a.bookmarks(), b.bookmarks());
        assert_eq!(a.mix(), b.mix());
        assert_eq!(a.edits(), b.edits());
        assert_eq!(a.song(), b.song());
        assert_eq!(a.bytes(), b.bytes());
        assert!(!b.can_undo());
        for slot in 0..16 {
            totals += b.bookmarks().count(slot);
            b.set_bookmark(slot, None).unwrap();
        }
        rows += b.ids().len();
        project_count += 1;
    }
    let reset = save_layers(path, &loaded.project, refs(&others), 0, "song", Some(token)).unwrap();
    assert_eq!(reset, plain);
    assert_eq!(fs::read(path).unwrap(), before);
    let extra_bytes = bytes.len() - before.len();
    if id == 0 {
        assert_eq!(extra_bytes, 500010);
        let snap = root.clone();
        let small = BTreeSet::from([0, 1, MAX_NOTES - 1]);
        for i in 0..300 {
            root.set_bookmark(0, if i % 2 == 0 { Some(&small) } else { None })
                .unwrap();
        }
        let mut depth = 0;
        while root.undo().unwrap() {
            depth += 1;
        }
        assert_eq!(depth, 256);
        assert!(std::ptr::eq(root.song(), snap.song()));
        assert_eq!(snap.bookmarks().count(0), MAX_NOTES);
    }
    println!("{id},{project_count},{rows},{totals},{extra_bytes},{fill_ms:.2},{read_write_ms:.2}");
    fs::remove_file(path).unwrap();
}
fn main() {
    let dir = std::path::PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("Use verify_core.py --bookmarks"),
    );
    println!("id,projects,source_rows,selected_rows,extra_bytes,fill_verify_ms,save_read_ms");
    for n in 0..=128 {
        test(n, &dir.join("part.pianino"));
    }
}
