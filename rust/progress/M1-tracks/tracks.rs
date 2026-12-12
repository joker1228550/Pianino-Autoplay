//! M1.24 compatibility probe. No mutation of any legacy document.
//! Test the actual MIDI archive, never infer tracks from keyboard voices.
use pianino_midi::{
    Edit, Project,
    legacy::Event,
    legacy_stream::{self, Stream},
    project_file,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
mod choice;
use choice::track;
fn pairs(events: &[Event]) -> Vec<(usize, usize)> {
    let mut held = BTreeMap::<_, VecDeque<usize>>::new();
    let mut result = Vec::new();
    for (i, e) in events.iter().enumerate() {
        let route = (e.status & 15, e.data1);
        match e.status >> 4 {
            9 if e.data2 > 0 => held.entry(route).or_default().push_back(i),
            8 | 9 => {
                if let Some(on) = held.get_mut(&route).and_then(|q| q.pop_front()) {
                    result.push((on, i))
                }
            }
            _ => {}
        }
    }
    result.sort_unstable();
    result
}
fn audit(path: &Path, number: usize) {
    let bytes = std::fs::read(path.join(number.to_string())).unwrap();
    let source = Project::open(&bytes).unwrap();
    let sheet = source.sheet().unwrap();
    let events = &sheet.events;
    let attacks = events
        .iter()
        .filter(|e| e.status >> 4 == 9 && e.data2 > 0)
        .count();
    let linked = pairs(events);
    let mut rows = BTreeMap::<i32, Vec<usize>>::new();
    for (i, &(on, _)) in linked.iter().enumerate() {
        rows.entry(track(&events[on])).or_default().push(i);
    }
    print!(
        "{number},{},{},{},{attacks},{},{}",
        sheet.version,
        sheet.notes.len(),
        events.len(),
        linked.len(),
        rows.len()
    );
    if events.is_empty() {
        println!(",keyboard,0,0,0,0");
        return;
    }
    let Ok(smf) = legacy_stream::encode(&source, Stream::MidiEvents) else {
        println!(",invalid,0,0,0,0");
        return;
    };
    let group_info = choice::describe(events);
    let recommended = choice::recommend(&group_info);
    let reference = include_str!("reference.csv");
    let expected = reference
        .lines()
        .skip(1)
        .filter(|l| l.starts_with(&format!("\"{number}\",")))
        .map(|l| l.replace('"', ""))
        .collect::<Vec<_>>();
    let description = group_info
        .iter()
        .map(|v| {
            let order = recommended
                .iter()
                .position(|&id| id == v.id)
                .map_or(0, |i| i + 1);
            let drums = if v.drums { "True" } else { "False" };
            format!(
                "{number},{},{},{},{},{},{drums},{order}",
                v.id, v.count, v.min, v.max, v.program
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(description, expected);
    let raw = Project::new(&smf).unwrap();
    assert_eq!(raw.ids().len(), linked.len());
    assert_eq!(attacks, linked.len());
    let mut releases = BTreeSet::new();
    for (&id, &(on, off)) in raw.ids().iter().zip(&linked) {
        let (a, z) = (&events[on], &events[off]);
        let info = raw.info(id).unwrap();
        let note = &info.edited;
        let tick = |e: &Event| (e.time_ms * 1000. / 20.).round() as u64;
        assert_eq!(
            (note.channel, note.pitch, note.velocity),
            (a.status & 15, a.data1, a.data2)
        );
        assert_eq!((note.start_tick, note.end_tick), (tick(a), tick(z)));
        assert_eq!(
            note.release_velocity,
            if z.status >> 4 == 9 { 0 } else { z.data2 }
        );
        assert!(releases.insert(info.release));
    }
    let mut valid = 0;
    let mut rejected = 0;
    let mut selected = 0;
    let mut persisted = 0;
    for (&key, group) in &rows {
        let mut solo = raw.clone();
        let mute: Vec<_> = solo
            .ids()
            .iter()
            .enumerate()
            .filter(|(i, _)| track(&events[linked[*i].0]) != key)
            .map(|(_, &id)| {
                (
                    id,
                    Edit {
                        excluded: true,
                        ..Edit::default()
                    },
                )
            })
            .collect();
        if !mute.is_empty() {
            assert!(solo.set(&mute).unwrap());
        }
        assert_eq!(solo.song().notes.len(), group.len());
        for (j, &i) in group.iter().enumerate() {
            assert_eq!(solo.id_at(j), Some(raw.ids()[i]));
            assert_eq!(solo.song().notes[j], raw.original().notes[i]);
        }
        for octave in -3..=3 {
            let changes = group
                .iter()
                .map(|&i| {
                    (
                        raw.ids()[i],
                        Edit {
                            transpose: octave * 12,
                            ..Edit::default()
                        },
                    )
                })
                .collect::<Vec<_>>();
            let fits = group.iter().all(|&i| {
                (0..=127)
                    .contains(&(i16::from(raw.original().notes[i].pitch) + i16::from(octave) * 12))
            });
            let mut p = solo.clone();
            let revision = p.revision();
            let result = p.set(&changes);
            assert_eq!(result.is_ok(), fits);
            if !fits {
                assert_eq!(p.revision(), revision);
                assert_eq!(p.edits(), solo.edits());
                assert_eq!(p.song(), solo.song());
                rejected += 1;
                continue;
            }
            valid += 1;
            selected += group.len();
            for (j, &i) in group.iter().enumerate() {
                let id = raw.ids()[i];
                let mut want = raw.original().notes[i].clone();
                want.pitch = want.pitch.checked_add_signed(octave * 12).unwrap();
                assert_eq!(p.song().notes[j], want);
                assert_eq!(p.info(id).unwrap().release, raw.info(id).unwrap().release);
            }
            if octave != 0 {
                p.undo().unwrap();
                assert_eq!(p.song(), solo.song());
                p.redo().unwrap();
            } else {
                let file = path.join("copy.pianino");
                project_file::save(&file, &p, "events.mid", None).unwrap();
                let q = project_file::load(&file).unwrap().project;
                assert_eq!(q.song(), p.song());
                assert_eq!(q.bytes(), smf);
                std::fs::remove_file(file).unwrap();
                persisted += 1;
            }
        }
    }
    assert_eq!(source.bytes(), bytes);
    assert!(source.edits().is_empty());
    println!(",ok,{valid},{rejected},{selected},{persisted}");
}
fn main() {
    let path = std::env::args().nth(1).unwrap();
    println!(
        "sample,version,keys,events,onsets,paired,tracks,stream,octave_ok,octave_blocked,checked_notes,reopened"
    );
    for i in 1..=128 {
        audit(Path::new(&path), i)
    }
}
