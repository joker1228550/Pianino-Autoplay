//! Track settings, note edits and archived streams have independent lifetimes.
use pianino_midi::{
    Edit, Project,
    legacy_stream::{Stream, encode_tracks},
    mix::{Mix, Mixer},
    project_file::{decode, decode_layers, save, save_layers, sha256},
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const OLD: &[u8] = include_bytes!("../../../fixtures/p06-dusk.pianino");
const SHEET: &[u8] = include_bytes!("../../../fixtures/t05-streams.autoplay");
// Three melodic channels in SMF 0, including the largest channel-fallback ID.
const MIDI: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x1c\0\x90\x3c\x44\x78\x80\x3c\0\0\x91\x41\x44\x78\x81\x41\0\0\x9f\x3c\x44\x78\x8f\x3c\0\0\xff\x2f\0";
const NAME: &str = "Партия.autoplay";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pianino-mix-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> PathBuf {
        self.0.join("test.pianino")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn edit(p: &mut Project, velocity: u8) {
    p.set(&[(
        p.ids()[0],
        Edit {
            velocity: Some(velocity),
            ..Edit::default()
        },
    )])
    .unwrap();
}

fn rehash(bytes: &mut [u8]) {
    let (payload, digest) = bytes.split_last_chunk_mut::<32>().unwrap();
    *digest = sha256(payload);
}

#[test]
fn unchanged_project_is_byte_identical_even_after_a_temporary_preset() {
    let dir = Temp::new();
    let path = dir.path();
    let (loaded, extra, active) = decode_layers(OLD).unwrap();
    assert_eq!(active, 0);
    assert!(extra.iter().all(Option::is_none));
    let mut p = loaded.project;
    let old = save_layers(&path, &p, [None, None], 0, &loaded.name, None).unwrap();
    assert_eq!(old, loaded.revision);
    assert_eq!(fs::read(&path).unwrap(), OLD);

    // A stored "all tracks" choice is meaningful even with no current mix.
    let mut mixer = Mixer::default();
    mixer.slots[15] = Some(Mix::default());
    p.set_mix(mixer.clone()).unwrap();
    let changed = save(&path, &p, &loaded.name, Some(old)).unwrap();
    assert_ne!(old, changed);
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PNPROJ02MIDI"));
    let mut reopened = decode(&bytes).unwrap().project;
    assert_eq!(reopened.mix(), &mixer);
    assert!(!reopened.can_undo() && !reopened.can_redo());
    reopened.set_mix(Mixer::default()).unwrap();
    assert!(save(&path, &reopened, &loaded.name, Some(old)).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(
        save(&path, &reopened, &loaded.name, Some(changed)).unwrap(),
        old
    );
    assert_eq!(fs::read(&path).unwrap(), OLD);
}

#[test]
fn all_presets_and_hidden_manual_edits_survive_independently() {
    let dir = Temp::new();
    let mut p = Project::new(MIDI).unwrap();
    edit(&mut p, 77);
    let mut mixer = Mixer::default();
    mixer.current.muted.extend([10_000, 10_001]);
    mixer.current.octaves.extend([(10_000, -3), (10_015, 3)]);
    for (i, slot) in mixer.slots.iter_mut().enumerate() {
        let mut mix = Mix {
            light: i % 2 != 0,
            ..Mix::default()
        };
        mix.set_octave(10_001, (i % 7) as i8 - 3).unwrap();
        if i >= 8 {
            mix.muted.insert(10_015);
        }
        *slot = Some(mix);
    }
    p.set_mix(mixer.clone()).unwrap();
    let path = dir.path();
    save(&path, &p, "mix.mid", None).unwrap();
    let bytes = fs::read(path).unwrap();
    let mut q = decode_layers(&bytes).unwrap().0.project;
    assert_eq!(q.bytes(), MIDI);
    assert_eq!(q.mix(), &mixer);
    assert_eq!(q.edits(), p.edits());
    assert_eq!(q.song(), p.song());
    assert_eq!(q.song().notes.len(), 1);
    assert_eq!(q.song().notes[0].pitch, 96);
    q.set_mix(Mixer::default()).unwrap();
    assert_eq!(q.song().notes[0].velocity, 77);
    assert_eq!(q.song().notes.len(), 3);
    q.undo().unwrap();
    assert_eq!(q.mix(), &mixer);
}

#[test]
fn invalid_tables_are_rejected_even_with_correct_hashes() {
    let dir = Temp::new();
    save(&dir.path(), &Project::new(MIDI).unwrap(), "mix.mid", None).unwrap();
    let mut base = fs::read(dir.path()).unwrap();
    base.truncate(base.len() - 32);
    base[..8].copy_from_slice(b"PNPROJ02");
    let with_suffix = |suffix: &[u8]| {
        let mut bytes = [&base[..], suffix, &[0; 32]].concat();
        rehash(&mut bytes);
        bytes
    };
    // One muted track and one shifted track, then a preset with light mode.
    let valid = [1, 0, 0, 1, 0, 1, 0, 16, 39, 17, 39, 3, 1, 0, 0, 0, 0];
    let bytes = with_suffix(&valid);
    assert!(decode(&bytes).is_ok());
    for i in 0..valid.len() {
        assert!(decode(&with_suffix(&valid[..i])).is_err());
        let mut bad = bytes.clone();
        bad[base.len() + i] ^= 1;
        assert!(decode(&bad).is_err());
    }
    for (index, value) in [
        (0, 0),
        (1, 1),
        (2, 2),
        (4, 255),
        (6, 255),
        (7, 18), // Valid ID range, but no such voice in this SMF.
        (9, 32), // Track 10_016 is outside the channel fallback range.
        (11, 0),
        (11, 4),
        (11, 252),
        (12, 2),
    ] {
        let mut bad = valid;
        bad[index] = value;
        assert!(decode(&with_suffix(&bad)).is_err(), "offset {index}");
    }
    for invalid in [
        &[0, 0, 0, 0, 0, 0, 0][..],             // No mix must use the old schema.
        &[0, 0, 0, 2, 0, 0, 0, 16, 39, 16, 39], // Duplicate muted ID.
        &[0, 0, 0, 0, 0, 2, 0, 17, 39, 1, 16, 39, 2], // Unsorted octave IDs.
        &[1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 18, 39], // Bad saved slot.
    ] {
        assert!(decode(&with_suffix(invalid)).is_err());
    }
}

fn layer(root: &Project, stream: Stream, shift: i8) -> Project {
    let mut p = Project::new(&encode_tracks(root, stream).unwrap()).unwrap();
    let voice = p
        .catalog()
        .unwrap()
        .voices
        .iter()
        .find(|v| !v.drums)
        .unwrap()
        .id;
    let mut m = Mixer::default();
    m.current.set_octave(voice, shift).unwrap();
    m.slots[15] = Some(m.current.clone());
    p.set_mix(m).unwrap();
    edit(&mut p, if shift > 0 { 81 } else { 91 });
    p
}

#[test]
fn independent_archived_layers_round_trip_and_share_one_revision() {
    let dir = Temp::new();
    let path = dir.path();
    let mut root = Project::open(SHEET).unwrap();
    edit(&mut root, 71);
    let events = layer(&root, Stream::MidiEvents, 1);
    let source = layer(&root, Stream::SourceData, -1);
    let untouched = Project::new(source.bytes()).unwrap();
    let initial = save(&path, &root, NAME, None).unwrap();
    let first = fs::read(&path).unwrap();
    assert!(first.starts_with(b"PNPROJ01NOTE"));
    let mut invalid = first[..first.len() - 32].to_vec();
    invalid[..8].copy_from_slice(b"PNPROJ02");
    invalid.extend([0, 0, 1, 0, 0, 0, 0]); // Keyboard documents cannot have a track mix.
    invalid.extend(sha256(&invalid));
    assert!(decode(&invalid).is_err());
    let mut revision = initial;
    for (extra, active) in [
        ([Some(&events), None], 1),
        ([None, Some(&source)], 2),
        ([Some(&events), Some(&untouched)], 2),
        ([Some(&events), Some(&source)], 0),
        ([Some(&events), Some(&source)], 2),
    ] {
        revision = save_layers(&path, &root, extra, active, NAME, Some(revision)).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"PNPROJ03BOOK"));
        assert!(decode(&bytes).is_err());
        let (base, rest, index) = decode_layers(&bytes).unwrap();
        assert_eq!(base.revision, revision);
        assert_eq!(base.name, NAME);
        assert_eq!(index, active);
        for (actual, want) in [Some(&base.project), rest[0].as_ref(), rest[1].as_ref()]
            .into_iter()
            .zip([Some(&root), extra[0], extra[1]])
        {
            assert_eq!(actual.is_some(), want.is_some());
            if let (Some(actual), Some(want)) = (actual, want) {
                assert_eq!(actual.bytes(), want.bytes());
                assert_eq!(actual.edits(), want.edits());
                assert_eq!(actual.mix(), want.mix());
                assert_eq!(actual.song(), want.song());
                assert!(!actual.can_undo() && !actual.can_redo());
            }
        }
    }
    let intact = fs::read(&path).unwrap();
    for (extra, active) in [
        ([None, None], 1),
        ([None, Some(&source)], 1),
        ([Some(&source), None], 1),
        ([Some(&root), None], 1),
        ([Some(&events), None], 3),
    ] {
        assert!(save_layers(&path, &root, extra, active, NAME, Some(revision)).is_err());
    }
    assert!(save(&path, &root, NAME, Some(initial)).is_err());
    assert_eq!(fs::read(&path).unwrap(), intact);
    assert_eq!(
        save_layers(&path, &root, [None, None], 0, NAME, Some(revision)).unwrap(),
        initial
    );
    assert_eq!(fs::read(&path).unwrap(), first);
}

#[test]
fn refuse_forged_layer_links_lengths_and_recursive_envelopes() {
    let dir = Temp::new();
    let path = dir.path();
    let root = Project::open(SHEET).unwrap();
    let events = layer(&root, Stream::MidiEvents, 1);
    save_layers(&path, &root, [Some(&events), None], 1, NAME, None).unwrap();
    let bytes = fs::read(path).unwrap();
    let end = bytes.len() - 32;
    let first = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
    for (index, value) in [
        (8, 0),
        (12, 2),
        (15, 255),
        (19, 255),
        (23, 255),
        (24, 1),
        (28, bytes[28] ^ 1),
        (60 + first + 7, b'3'),
    ] {
        let mut bad = bytes.clone();
        bad[index] = value;
        rehash(&mut bad);
        assert!(decode_layers(&bad).is_err(), "offset {index}");
    }
    // A valid child, re-labelled as the wrong stream with a valid outer hash.
    let mut swapped = bytes.clone();
    swapped.copy_within(20..24, 24);
    swapped[20..24].fill(0);
    swapped[12] = 2;
    rehash(&mut swapped);
    assert!(decode_layers(&swapped).is_err());
    // Reject a child with its own bad digest even if the outer digest matches.
    let mut bad = bytes.clone();
    bad[end - 1] ^= 1;
    rehash(&mut bad);
    assert!(decode_layers(&bad).is_err());
    let mut nested = bytes.clone();
    nested[60 + first + 7] = b'3';
    rehash(&mut nested[60 + first..end]);
    rehash(&mut nested);
    assert!(decode_layers(&nested).is_err());
    assert!(decode_layers(&bytes[..end]).is_err());
}
