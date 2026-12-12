//! Atomic, reversible old-format imports. The original may no longer exist.
use pianino_midi::{
    Edit, Project, legacy,
    project_file::{self, sha256},
};
use std::fs;
const DUSK: &[u8] = include_bytes!("../../../fixtures/t05-dusk.autoplay");
const CHORDS: &str = include_str!("../../../fixtures/t05-chords.txt");

#[test]
fn archives_are_self_contained_and_keep_raw_bytes_after_restarts() {
    let root = std::env::temp_dir().join(format!("pianino-notes-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for (i, source) in [
        DUSK,
        CHORDS.as_bytes(),
        include_bytes!("../../../fixtures/t05-early.txt").as_slice(),
    ]
    .into_iter()
    .enumerate()
    {
        let input = root.join(format!("Партия {i}.autoplay"));
        let output = input.with_extension("pianino");
        fs::write(&input, source).unwrap();
        let mut p = Project::open(&fs::read(&input).unwrap()).unwrap();
        let id = p.ids()[0];
        assert!(p.event_bytes(id).is_none());
        let prior = p.sheet().unwrap().notes[0].clone();
        assert_eq!(prior.pitch, p.original().notes[0].pitch);
        p.set(&[(
            id,
            Edit {
                velocity: Some(88),
                ..Edit::default()
            },
        )])
        .unwrap();
        let rev = project_file::save(&output, &p, "песня.autoplay", None).unwrap();
        assert_eq!(fs::read(&input).unwrap(), source);
        fs::remove_file(&input).unwrap();
        let mut q = project_file::load(&output).unwrap().project;
        assert_eq!(q.sheet(), p.sheet());
        assert_eq!(q.song(), p.song());
        assert_eq!(q.info(id).unwrap().edited.velocity, 88);
        assert!(q.reset().unwrap());
        assert_eq!(q.song(), p.original());
        project_file::save(&output, &q, "песня.autoplay", Some(rev)).unwrap();
        let q = project_file::load(&output).unwrap().project;
        assert_eq!(q.song(), p.original());
        project_file::export_original(&input, &q).unwrap();
        assert!(project_file::export_original(&input, &q).is_err());
        assert_eq!(fs::read(input).unwrap(), source);
        let mut bytes = fs::read(&output).unwrap();
        assert_eq!(&bytes[8..12], b"NOTE");
        bytes[8..12].copy_from_slice(b"MIDI");
        let n = bytes.len() - 32;
        let digest = sha256(&bytes[..n]);
        bytes[n..].copy_from_slice(&digest);
        assert!(project_file::decode(&bytes).is_err());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bom_line_endings_and_data_are_distinct_from_projection() {
    let p = Project::open(DUSK).unwrap();
    let a = p.sheet().unwrap();
    assert_eq!(a.notes[0].character, '(');
    assert_eq!(a.notes[0].pitch, 49);
    assert_eq!(a.events.len(), 48);
    assert_eq!(a.notes[4].start_ms, 500.125);
    assert_eq!(p.song().notes[4].start_us, 500120);
    assert_eq!(a.notes[4].start_ms, 500.125);
    assert_eq!(a.events[0].track_index, 1);
    for end in ["\r\n", "\r", "\n"] {
        let s = CHORDS.replace('\n', end);
        let u16s = s.encode_utf16();
        let cases = [
            [vec![239, 187, 191], s.as_bytes().to_vec()].concat(),
            [
                vec![255, 254],
                u16s.clone().flat_map(u16::to_le_bytes).collect(),
            ]
            .concat(),
            [vec![254, 255], u16s.flat_map(u16::to_be_bytes).collect()].concat(),
            [
                vec![255, 254, 0, 0],
                s.chars().flat_map(|c| (c as u32).to_le_bytes()).collect(),
            ]
            .concat(),
            [
                vec![0, 0, 254, 255],
                s.chars().flat_map(|c| (c as u32).to_be_bytes()).collect(),
            ]
            .concat(),
        ];
        for bytes in cases {
            let b = Project::open(&bytes).unwrap();
            assert_eq!(b.bytes(), bytes);
            assert_eq!(b.sheet().unwrap().notes[0].character, 'u');
            for (raw, n) in b.sheet().unwrap().notes.iter().zip(&b.original().notes) {
                assert_eq!(n.start_us as f64, raw.start_ms * 1000.);
            }
        }
    }
}
#[test]
fn malformed_inputs_are_not_partial_songs() {
    for bytes in [
        &[255, 254, 3][..],
        &[254, 255, 216, 0],
        &[255, 254, 0, 0, 0, 0, 32, 0],
        b"Version: 4.0\n{}",
        b"Version: 3.2\n{}",
        b"Version: 2.2c\nDELAYS\n0\n",
        b"\xef\xbb\xbfMThd",
        b"\xf0\x90",
    ] {
        assert!(Project::open(bytes).is_err());
    }
    assert!(
        legacy::parse(
            CHORDS
                .replace("245", "3600000")
                .replace("[yop]", &"u".repeat(30))
                .as_bytes()
        )
        .is_err()
    );
    assert!(Project::new(CHORDS.as_bytes()).is_err());
}
