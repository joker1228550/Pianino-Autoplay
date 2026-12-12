//! End-to-end M1.24 probe. Run via verify_core.py with the pinned Full ZIP.
//! This corpus has MidiEvents in 98 documents and no MusicWorkspace.SourceData.
//! Keep the original keyboard sequence separate from each editable MIDI copy.
use pianino_midi::{
    Edit, Project,
    legacy::Event,
    legacy_stream::{self, Stream},
    mix::Mix,
    project_file::{decode_layers, export_original, save_layers, sha256},
    tracks::{describe, recommend},
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::Path,
};

const NAME: &str = "Song.autoplay";

#[derive(Default)]
struct Totals {
    events: usize,
    attacks: usize,
    voices: usize,
    streams: usize,
    muted: usize,
    cases: usize,
    initial: usize,
    variant: usize,
    largest: usize,
}

fn check_tracks(
    sample: usize,
    events: &[Event],
    project: &Project,
    reference: &mut std::str::Lines<'_>,
    totals: &mut Totals,
) -> Result<(), &'static str> {
    let catalog = project.catalog()?;
    assert_eq!(catalog.voices, describe(events));
    let chosen = recommend(&catalog.voices);
    for v in &catalog.voices {
        let rank = chosen
            .iter()
            .position(|&id| id == v.id)
            .map_or(0, |i| i + 1);
        let drums = if v.drums { "True" } else { "False" };
        let row = format!(
            r#""{sample}","{}","{}","{}","{}","{}","{drums}","{rank}""#,
            v.id, v.count, v.min, v.max, v.program
        );
        assert_eq!(reference.next(), Some(row.as_str()), "sample {sample}");
    }

    // Pair the legacy stream independently. A release can have a different
    // track ID. Its channel and pitch release the oldest matching attack.
    let mut held = BTreeMap::<_, VecDeque<usize>>::new();
    let mut released = BTreeSet::new();
    let mut index = 0;
    for e in events {
        let route = (e.status & 15, e.data1);
        let tick = (e.time_ms * 1000. / 20.).round() as u64;
        match e.status >> 4 {
            9 if e.data2 != 0 => {
                let id = if e.track_index < 0 {
                    10_000 + u16::from(route.0)
                } else {
                    e.track_index as u16
                };
                assert_eq!(catalog.ids[index], id);
                let n = &project.original().notes[index];
                assert_eq!(
                    (n.channel, n.pitch, n.velocity),
                    (route.0, route.1, e.data2)
                );
                assert_eq!(n.start_tick, tick);
                held.entry(route).or_default().push_back(index);
                index += 1;
            }
            8 | 9 => {
                let i = held
                    .get_mut(&route)
                    .and_then(VecDeque::pop_front)
                    .ok_or("orphan release")?;
                let n = &project.original().notes[i];
                assert_eq!(n.end_tick, tick);
                assert_eq!(
                    n.release_velocity,
                    if e.status >> 4 == 9 { 0 } else { e.data2 }
                );
                assert!(released.insert(project.info(project.ids()[i]).unwrap().release));
            }
            _ => (),
        }
    }
    assert_eq!(index, project.original().notes.len());
    assert_eq!(index, catalog.ids.len());
    assert_eq!(index, released.len());
    totals.events += events.len();
    totals.attacks += index;
    totals.voices += catalog.voices.len();
    totals.streams += 1;
    Ok(())
}

fn change(layer: &mut Project, totals: &mut Totals) -> Result<(), &'static str> {
    let mut voices = layer.catalog()?.voices.iter().filter(|v| !v.drums);
    let first = voices.next().ok_or("no melodic track")?;
    let mut mixer = layer.mix().clone();
    let shift = if first.max <= 115 { 1 } else { -1 };
    mixer.current.set_octave(first.id, shift)?;
    mixer.current.light = true;
    if let Some(second) = voices.next() {
        mixer.current.muted.insert(second.id);
        totals.muted += 1;
    }
    mixer.slots[0] = Some(Mix::default());
    mixer.slots[15] = Some(mixer.current.clone());
    assert!(layer.set_mix(mixer)?);
    let id = layer.id_at(0).ok_or("empty projection")?;
    let velocity = if layer.song().notes[0].velocity == 81 {
        82
    } else {
        81
    };
    let edit = Edit {
        velocity: Some(velocity),
        ..Edit::default()
    };
    assert!(layer.set(&[(id, edit)])?);
    Ok(())
}

fn verify(before: &Project, after: &Project) {
    // Keep original document content out of diagnostic output.
    assert!(before.bytes() == after.bytes());
    assert!(before.ids() == after.ids());
    assert!(before.mix() == after.mix());
    assert!(before.edits() == after.edits());
    assert!(before.song() == after.song());
    assert!(before.original() == after.original());
    assert!(before.sheet() == after.sheet());
    assert!(!after.can_undo() && !after.can_redo());
}

fn round_trip(
    path: &Path,
    root: &Project,
    layer: Option<&Project>,
    active: usize,
    revision: &mut Option<[u8; 32]>,
    totals: &mut Totals,
) -> Result<Vec<u8>, &'static str> {
    let token = save_layers(path, root, [layer, None], active, NAME, *revision)?;
    let bytes = fs::read(path).unwrap();
    assert_eq!(token, sha256(&bytes[..bytes.len() - 32]));
    let (loaded, [midi, source], index) = decode_layers(&bytes)?;
    assert_eq!(index, active);
    assert_eq!(loaded.name, NAME);
    assert_eq!(loaded.revision, token);
    verify(root, &loaded.project);
    assert!(source.is_none());
    assert_eq!(midi.is_some(), layer.is_some());
    if let (Some(before), Some(after)) = (layer, &midi) {
        verify(before, after);
        assert!(before.catalog()? == after.catalog()?);
    }
    let again = save_layers(
        path,
        &loaded.project,
        [midi.as_ref(), None],
        index,
        &loaded.name,
        Some(loaded.revision),
    )?;
    assert_eq!(token, again);
    assert!(fs::read(path).unwrap() == bytes);
    *revision = Some(token);
    totals.cases += 1;
    totals.largest = totals.largest.max(bytes.len());
    Ok(bytes)
}

fn check(
    dir: &Path,
    sample: usize,
    reference: &mut std::str::Lines<'_>,
    totals: &mut Totals,
) -> Result<(), String> {
    let input = fs::read(dir.join(sample.to_string())).unwrap();
    let root = Project::open(&input)?;
    let events = &root.sheet().unwrap().events;
    assert_eq!(legacy_stream::count(&root, Stream::SourceData), 0);
    let layer = if events.is_empty() {
        assert!(legacy_stream::encode_tracks(&root, Stream::MidiEvents).is_err());
        None
    } else {
        let smf = legacy_stream::encode_tracks(&root, Stream::MidiEvents)?;
        let project = Project::new(&smf)?;
        check_tracks(sample, events, &project, reference, totals)?;
        Some(project)
    };
    let path = dir.join("probe.pianino");
    let copy = dir.join("copy.autoplay");
    let mut revision = None;
    let initial = round_trip(&path, &root, layer.as_ref(), 0, &mut revision, totals)?;
    totals.initial += initial.len();
    let variant = if let Some(midi) = &layer {
        // Initial, changed with MIDI active, changed with keyboard active,
        // then restored. Each case includes a second byte-identical save.
        let mut changed = midi.clone();
        change(&mut changed, totals)?;
        let active = round_trip(&path, &root, Some(&changed), 1, &mut revision, totals)?;
        let keyboard = round_trip(&path, &root, Some(&changed), 0, &mut revision, totals)?;
        assert!(active != keyboard && keyboard != initial);
        let restored = round_trip(&path, &root, Some(midi), 0, &mut revision, totals)?;
        assert!(restored == initial);
        keyboard
    } else {
        initial
    };
    totals.variant += variant.len();
    let (reopened, _, _) = decode_layers(&variant)?;
    export_original(&copy, &reopened.project)?;
    assert!(fs::read(&copy).unwrap() == input);
    fs::remove_file(copy).unwrap();
    fs::remove_file(path).unwrap();
    Ok(())
}

fn main() {
    let work = std::env::args_os().nth(1).expect("run verify_core.py");
    let mut reference = include_str!("reference.csv").lines();
    reference.next().unwrap();
    let mut totals = Totals::default();
    for sample in 1..=128 {
        check(Path::new(&work), sample, &mut reference, &mut totals)
            .unwrap_or_else(|err| panic!("sample {sample}: {err}"));
    }
    assert!(reference.next().is_none());
    let t = totals;
    assert_eq!(
        (t.streams, t.voices, t.events, t.attacks),
        (98, 470, 441_717, 218_554)
    );
    assert_eq!((t.cases, t.muted), (422, 68));
    println!(
        "128 originals verified, {} keyboard-only, {} MIDI layers",
        128 - t.streams,
        t.streams
    );
    println!(
        "{} reference tracks, {} events, {} paired attacks",
        t.voices, t.events, t.attacks
    );
    println!(
        "{} round trips, {} byte-identical resaves, {} layers with muted tracks",
        t.cases, t.cases, t.muted
    );
    println!(
        "Bytes across 128 projects: initial={}, variant={}, max_single={}",
        t.initial, t.variant, t.largest
    );
}
