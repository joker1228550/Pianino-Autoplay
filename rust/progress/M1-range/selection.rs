//! M1.21 preflight. This drives the same Project::set used by the note editor,
//! without exposing new UI or persisting any sample from the playlist.
use pianino_midi::{
    Edit, NoteId, Project,
    project_file::{export_original, load, save, sha256},
};
use std::{collections::BTreeSet, fs, path::Path};

fn check(path: &Path, n: usize, original: &[u8], mode: &str) {
    let mut p = Project::open(original).unwrap();
    let song = p.song().clone();
    let len = song.notes.len();
    assert!(len >= 4);
    let start = song.notes[len / 4].start_tick;
    let end = song.notes[(3 * len) / 4].start_tick;
    let chosen: Vec<_> = (0..len)
        .filter(|&i| {
            let tick = song.notes[i].start_tick;
            match mode {
                "time" => (start..end).contains(&tick),
                "sparse" => i % 3 == 1,
                "full" => true,
                _ => unreachable!(),
            }
        })
        .map(|i| p.id_at(i).unwrap())
        .collect();
    assert!(chosen.len() > 1);
    let ids: BTreeSet<_> = chosen.iter().copied().collect();
    assert_eq!(ids.len(), chosen.len());
    let id = chosen[0];
    let old = p.info(id).unwrap().edited.velocity;
    let initial = if old > 1 { old - 1 } else { 2 };
    let existing = Edit {
        velocity: Some(initial),
        ..Default::default()
    };
    assert!(p.set(&[(id, existing)]).unwrap());
    let before = p.clone();
    let distance = i64::try_from(song.duration_ticks / 10 + 1).unwrap();
    let mut delta: Vec<(NoteId, Edit)> = chosen
        .iter()
        .map(|&id| {
            let mut edit = p.edit(id);
            edit.offset = distance;
            (id, edit)
        })
        .collect();
    let revision = p.revision();
    for kind in 0..3 {
        let mut bad = delta.clone();
        let last = bad.last_mut().unwrap();
        match kind {
            0 => last.1.velocity = Some(0),
            1 => last.0 = id,
            _ => {
                last.0 = NoteId {
                    track: u16::MAX,
                    ordinal: u32::MAX,
                }
            }
        }
        assert!(p.set(&bad).is_err());
        assert_eq!(p.revision(), revision);
        assert_eq!(p.song(), before.song());
        assert_eq!(p.edits(), before.edits());
        assert!(!p.can_redo());
    }
    assert!(p.set(&delta).unwrap());
    assert_eq!(p.revision(), revision + 1);
    let mut reordered = 0;
    for i in 0..len {
        let id = before.id_at(i).unwrap();
        let mut expected = before.info(id).unwrap().edited.clone();
        let now = p.info(id).unwrap();
        let j = now.index.unwrap();
        assert_eq!(p.id_at(j), Some(id));
        reordered += usize::from(i != j);
        if ids.contains(&id) {
            expected.start_tick += distance as u64;
            expected.end_tick += distance as u64;
            expected.start_us = song.tempo_map.tick_to_us(expected.start_tick).unwrap();
            expected.end_us = song.tempo_map.tick_to_us(expected.end_tick).unwrap();
        }
        assert_eq!(expected, now.edited);
    }
    let after = p.clone();
    assert!(p.undo().unwrap());
    assert_eq!(p.song(), before.song());
    assert_eq!(p.edits(), before.edits());
    assert!(p.redo().unwrap());
    assert_eq!(p.song(), after.song());
    assert_eq!(p.edits(), after.edits());
    // Reverse selection order and ensure deterministic serialization.
    assert!(p.undo().unwrap());
    delta.reverse();
    assert!(p.set(&delta).unwrap());
    assert!(!p.can_redo());
    let a = path.join("one.pianino");
    let b = path.join("two.pianino");
    let copied = path.join("recovered.txt");
    let rev = save(&a, &after, "Этюд 🎵.txt", None).unwrap();
    assert_eq!(save(&b, &p, "Этюд 🎵.txt", None).unwrap(), rev);
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
    let mut restored = load(&a).unwrap().project;
    assert_eq!(restored.song(), after.song());
    assert_eq!(restored.edits(), after.edits());
    assert_eq!(restored.bytes(), original);
    assert!(restored.reset().unwrap());
    assert_eq!(restored.song(), &song);
    export_original(&copied, &restored).unwrap();
    assert_eq!(fs::read(&copied).unwrap(), original);
    for f in [a, b, copied] {
        fs::remove_file(f).unwrap();
    }
    println!("{n:03},{mode},{len},{},{reordered},3,true,true", ids.len());
}
fn main() {
    let root = std::env::args().nth(1).unwrap();
    let path = Path::new(&root).join("checks");
    fs::create_dir(&path).unwrap();
    let mut files: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 128);
    let catalog = include_str!("../M1-sheets/catalog.csv");
    println!("document,selection,notes,selected,reordered,atomic_failures,undo_redo,exact_restore");
    for (i, p) in files.iter().enumerate() {
        let bytes = fs::read(p).unwrap();
        let digest = sha256(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert_eq!(
            digest,
            catalog
                .lines()
                .nth(i + 1)
                .unwrap()
                .split(',')
                .nth(1)
                .unwrap()
        );
        for mode in ["time", "sparse", "full"] {
            check(&path, i + 1, &bytes, mode);
        }
    }
    fs::remove_dir(path).unwrap();
}
