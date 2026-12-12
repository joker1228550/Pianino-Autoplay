use pianino_midi::{
    Edit, Project,
    legacy_stream::{Stream, encode_tracks},
    notation::{self, compile},
    project_file::{
        self, decode_layers, encode_layers, sha256,
        writing::{self, Draft},
    },
};
use std::{collections::BTreeSet, fs, path::PathBuf};

const MIDI: &[u8] = include_bytes!("../../../fixtures/neon-etude.mid");
const OLD: &[u8] = include_bytes!("../../../fixtures/p06-dusk.pianino");
const SHEET: &[u8] = include_bytes!("../../../fixtures/t05-streams.autoplay");
const NAME: &str = "Музыка.mid";

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pianino-text-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> PathBuf {
        self.0.join("draft.pianino")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn single(p: &Project) -> Vec<u8> {
    encode_layers(p, [None, None], 0, NAME).unwrap()
}
fn draft() -> Draft {
    let text = "; Привет 🎶 и е\u{301}\rq\n[we\r\n".to_owned();
    Draft {
        anchor: text.len(),
        caret: 2,
        top: 2,
        text,
        resume: true,
    }
}
fn rehash(bytes: &mut [u8]) {
    let (payload, digest) = bytes.split_last_chunk_mut::<32>().unwrap();
    *digest = sha256(payload);
}

#[test]
fn invalid_draft_retains_last_valid_notes_and_reversed_selection() {
    let dir = Temp::new("return");
    let path = dir.path();
    let mut p = Project::new(MIDI).unwrap();
    p.set_bookmark(15, Some(&BTreeSet::from([0, 3]))).unwrap();
    let legacy = project_file::save(&path, &p, NAME, None).unwrap();
    let source = single(&p);
    assert_eq!(source, fs::read(&path).unwrap());
    assert!(writing::open(&source).unwrap().is_none());
    let mut playable = compile("[qq]<200,400,11;100,127> q<100,80>").unwrap();
    playable
        .set(&[(
            playable.ids()[0],
            Edit {
                velocity: Some(71),
                ..Edit::default()
            },
        )])
        .unwrap();
    let active = single(&playable);
    let d = draft();
    assert!(compile(&d.text).is_err());
    let token = writing::save(&path, &source, Some(&active), &d, Some(legacy)).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PNPROJ05TEXT"));
    assert!(decode_layers(&bytes).is_err());
    let opened = writing::open(&bytes).unwrap().unwrap();
    assert_eq!(opened.revision, token);
    assert_eq!(opened.draft, d);
    assert_eq!(opened.source, source);
    assert_eq!(opened.active, Some(active.as_slice()));
    let q = project_file::decode(opened.source).unwrap().project;
    assert_eq!(q.bytes(), MIDI);
    assert_eq!(q.bookmarks(), p.bookmarks());
    let last = project_file::decode(opened.active.unwrap())
        .unwrap()
        .project;
    assert_eq!(last.song(), playable.song());
    assert_eq!(last.edits(), playable.edits());
    assert!(writing::save(&path, &source, None, &d, Some(legacy)).is_err());
    assert_eq!(
        writing::save(
            &path,
            opened.source,
            opened.active,
            &opened.draft,
            Some(token)
        )
        .unwrap(),
        token
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(
        project_file::save(&path, &q, NAME, Some(token)).unwrap(),
        legacy
    );
    assert_eq!(fs::read(path).unwrap(), source);
}

#[test]
fn layered_source_and_an_empty_draft_can_be_reopened_without_an_active_copy() {
    let dir = Temp::new("sheet");
    let path = dir.path();
    let root = Project::open(SHEET).unwrap();
    let layer = |s| Project::new(&encode_tracks(&root, s).unwrap()).unwrap();
    let a = layer(Stream::MidiEvents);
    let b = layer(Stream::SourceData);
    let source = encode_layers(&root, [Some(&a), Some(&b)], 2, NAME).unwrap();
    let d = Draft {
        text: String::new(),
        anchor: 0,
        caret: 0,
        top: 0,
        resume: false,
    };
    writing::save(&path, &source, None, &d, None).unwrap();
    let bytes = fs::read(path).unwrap();
    let opened = writing::open(&bytes).unwrap().unwrap();
    assert_eq!(opened.source, source);
    assert!(opened.active.is_none());
    assert_eq!(opened.draft, d);
    let (loaded, [x, y], i) = decode_layers(opened.source).unwrap();
    assert_eq!(i, 2);
    assert_eq!(loaded.project.bytes(), SHEET);
    assert_eq!(x.unwrap().bytes(), a.bytes());
    assert_eq!(y.unwrap().bytes(), b.bytes());
}

#[test]
fn refuse_invalid_children_cursors_and_overwrite_of_another_original() {
    let dir = Temp::new("wrong");
    let path = dir.path();
    let source = single(&Project::new(MIDI).unwrap());
    let d = draft();
    let token = writing::save(&path, &source, None, &d, None).unwrap();
    let bytes = fs::read(&path).unwrap();
    let other = encode_layers(&compile("q").unwrap(), [None, None], 0, "Wrong name").unwrap();
    let legacy = Project::open(SHEET).unwrap();
    let mapped =
        single(&Project::new(&encode_tracks(&legacy, Stream::MidiEvents).unwrap()).unwrap());
    for bad in [
        &[][..],
        MIDI,
        &bytes[..],
        &other[..],
        &source[..],
        &mapped[..],
    ] {
        assert!(writing::save(&path, &source, Some(bad), &d, Some(token)).is_err());
    }
    for bad in [&[][..], MIDI, OLD, &bytes[..]] {
        assert!(writing::save(&path, bad, None, &d, Some(token)).is_err());
    }
    for bad in [
        Draft {
            anchor: 3,
            ..d.clone()
        }, // Inside Cyrillic П.
        Draft {
            caret: usize::MAX,
            ..d.clone()
        },
        Draft {
            top: usize::MAX,
            ..d.clone()
        },
        Draft {
            text: "q".repeat(notation::MAX_BYTES + 1),
            ..d.clone()
        },
    ] {
        assert!(writing::save(&path, &source, None, &bad, Some(token)).is_err());
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn corrupted_fields_or_nested_drafts_fail_even_with_new_digests() {
    let dir = Temp::new("bad");
    let path = dir.path();
    let source = single(&Project::new(MIDI).unwrap());
    let active = single(&compile("[qer]").unwrap());
    writing::save(&path, &source, Some(&active), &draft(), None).unwrap();
    let data = fs::read(path).unwrap();
    let draft_start = 72 + source.len() + active.len();
    for (offset, value) in [
        (8, 0),
        (12, 2),
        (19, 255),
        (23, 255),
        (27, 255),
        (28, data[28] ^ 1),
        (60, 3),
        (64, 3),
        (71, 255),
        (draft_start, 255),
        (draft_start - 1, data[draft_start - 1] ^ 1),
    ] {
        let mut bad = data.clone();
        bad[offset] = value;
        rehash(&mut bad);
        assert!(writing::open(&bad).is_err(), "offset {offset}");
    }
    for (i, n) in [(72, source.len()), (72 + source.len(), active.len())] {
        let mut nested = data.clone();
        nested[i + 7] = b'5';
        rehash(&mut nested[i..i + n]);
        rehash(&mut nested);
        assert!(writing::open(&nested).is_err());
    }
    for cut in [8, 72, 72 + source.len(), draft_start, data.len() - 1] {
        assert!(writing::open(&data[..cut]).is_err());
    }
    let mut bad = data.clone();
    bad[draft_start] ^= 1;
    assert!(writing::open(&bad).is_err());
}
