//! Compatibility export writes a playable copy. The source and project are
//! still available even if a transfer cannot represent one of the edits.
use pianino_midi::{
    Edit, Project,
    legacy_export::{encode, save},
};
use std::{fs, path::PathBuf};

const SHEET: &str = r#"Version: 3.2
{
  "Format":"3.2","Notes":"1swe",
  "NormalDelayMs":300,"FastDelayMs":150,"SingleKeyHoldMs":25,
  "ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,
  "Delays":[],"Mappings":[{"From":"1","To":"q"}],
  "TimedNotes":[
    {"StartMs":250.125,"DurationMs":17.5,"MidiNoteNumber":72,"Velocity":99,"Character":"s"},
    {"StartMs":0,"DurationMs":10,"MidiNoteNumber":36,"Velocity":40,"Character":"1","VoiceTag":{"Velocity":0,"X":[true,12.500]}},
    {"StartMs":500,"DurationMs":20,"MidiNoteNumber":55,"Velocity":80,"Character":"w"},
    {"StartMs":600,"DurationMs":40,"MidiNoteNumber":57,"Velocity":65,"Character":"e"}
  ],
  "MidiEvents":[{"TimeMs":0,"Status":144,"Data1":60,"Data2":20,"TrackIndex":7},
                {"TimeMs":400.25,"Status":128,"Data1":60,"Data2":0,"TrackIndex":7}],
  "Meta":{"Notes":"untouched","nested":[null,{"a":"\u263a"}]},
  "TimingReferenceNormalMs":200,"DurationMs":650
}"#;

fn sample(version: &str) -> String {
    if version == "3.1" {
        let mut text = SHEET.replace("3.2", "3.1");
        let first = text.find("\"MidiEvents\"").unwrap();
        let last = text.find("\"Meta\"").unwrap();
        text.replace_range(first..last, "");
        text
    } else {
        SHEET.into()
    }
}

fn change(p: &mut Project, index: usize, edit: Edit) {
    p.set(&[(p.ids()[index], edit)]).unwrap();
}

fn edit(bytes: &[u8]) -> Project {
    let mut p = Project::open(bytes).unwrap();
    assert_eq!(encode(&p).unwrap(), bytes);
    change(
        &mut p,
        0,
        Edit {
            transpose: -14,
            offset: 250,
            length: Some(1500),
            velocity: Some(94),
            ..Edit::default()
        },
    );
    change(
        &mut p,
        2,
        Edit {
            offset: 15_000,
            ..Edit::default()
        },
    );
    change(
        &mut p,
        3,
        Edit {
            excluded: true,
            ..Edit::default()
        },
    );
    p
}

// Optional synthetic pairs for an offline, non-GUI SongDocumentCodec.Load
// check under .NET Framework. Never requires a private archive to run CI.
#[test]
fn legacy_codec_pair() {
    for version in ["3.1", "3.2"] {
        let raw = sample(version);
        let p = edit(raw.as_bytes());
        let bytes = encode(&p).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        let reread = Project::open(&bytes).unwrap();
        let result = reread.sheet().unwrap();
        assert_eq!(result.version, version);
        assert_eq!(result.notes.len(), 3);
        assert_eq!(result.notes[0].character, '"');
        assert_eq!(result.notes[0].velocity, 94);
        assert_eq!(result.notes[0].start_ms, 5.);
        assert_eq!(result.notes[0].duration_ms, 30.);
        assert_eq!(result.notes[1], p.sheet().unwrap().notes[1]);
        assert_eq!(result.notes[2].start_ms, 1050.);
        assert_eq!(result.duration_ms, 1080.);
        assert_eq!(result.events, p.sheet().unwrap().events);
        assert_eq!(p.bytes(), raw.as_bytes());
        assert_eq!(encode(&p).unwrap(), bytes);
        assert!(text.contains(r#""VoiceTag":{"Velocity":0,"X":[true,12.500]}"#));
        assert!(text.contains(
            &raw[raw.find("\"Meta\"").unwrap()..raw.find("\"TimingReferenceNormalMs\"").unwrap()]
        ));
        if version == "3.2" {
            assert!(text.contains(
                &raw[raw.find("\"MidiEvents\"").unwrap()..raw.find("\"Meta\"").unwrap()]
            ));
        } else {
            assert!(!text.contains("MidiEvents"));
        }
        if let Some(dir) = std::env::var_os("PIANINO_LEGACY_PROBE_DIR") {
            let dir = PathBuf::from(dir);
            fs::create_dir_all(&dir).unwrap();
            let before = dir.join(format!("before-{version}.autoplay"));
            let after = dir.join(format!("after-{version}.autoplay"));
            save(&before, &Project::open(raw.as_bytes()).unwrap()).unwrap();
            save(&after, &p).unwrap();
        }
    }
}

#[test]
fn preserve_encoding_newlines_and_escaped_property_names() {
    let text = SHEET
        .replace('\n', "\r\n")
        .replace("\"Notes\"", "\"N\\u006ftes\"")
        .replace("\"Velocity\"", "\"V\\u0065locity\"");
    for (prefix, body) in [
        (vec![239, 187, 191], text.as_bytes().to_vec()),
        (
            vec![255, 254],
            text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ),
        (
            vec![254, 255],
            text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ),
        (
            vec![255, 254, 0, 0],
            text.chars()
                .flat_map(|c| (c as u32).to_le_bytes())
                .collect(),
        ),
        (
            vec![0, 0, 254, 255],
            text.chars()
                .flat_map(|c| (c as u32).to_be_bytes())
                .collect(),
        ),
    ] {
        let bytes = [prefix.as_slice(), &body].concat();
        let p = edit(&bytes);
        let copy = encode(&p).unwrap();
        assert!(copy.starts_with(&prefix));
        let header_len = prefix.len() + body.len() / text.len() * 15;
        assert_eq!(&copy[..header_len], &bytes[..header_len]);
        assert_eq!(
            Project::open(&copy).unwrap().sheet().unwrap().notes[0].velocity,
            94
        );
    }
}

#[test]
fn preserve_chords_mapped_pitch_and_fractional_time() {
    let original = include_bytes!("../../../fixtures/t05-dusk.autoplay");
    let mut p = Project::open(original).unwrap();
    change(
        &mut p,
        0,
        Edit {
            velocity: Some(91),
            ..Edit::default()
        },
    );
    let changed = Project::open(&encode(&p).unwrap()).unwrap();
    let (a, b) = (p.sheet().unwrap(), changed.sheet().unwrap());
    assert_eq!(a.notes[1..], b.notes[1..]);
    assert_eq!(b.notes[4].start_ms, 500.125);
    assert_eq!(a.events, b.events);
    assert_eq!(p.song(), changed.song());
    let mut mapped = Project::open(SHEET.as_bytes()).unwrap();
    change(
        &mut mapped,
        0,
        Edit {
            velocity: Some(121),
            ..Edit::default()
        },
    );
    let bytes = encode(&mapped).unwrap();
    assert!(
        std::str::from_utf8(&bytes)
            .unwrap()
            .contains(r#""Character":"1""#)
    );
    let m = Project::open(&bytes).unwrap();
    assert_eq!(m.sheet().unwrap().notes[0].character, 'q');
}

#[test]
fn refuse_unrepresentable_edits_without_silent_loss() {
    let mut p = Project::open(include_bytes!("../../../fixtures/t05-chords.txt")).unwrap();
    assert_eq!(encode(&p).unwrap(), p.bytes());
    change(
        &mut p,
        0,
        Edit {
            velocity: Some(1),
            ..Edit::default()
        },
    );
    assert!(encode(&p).unwrap_err().contains("TimedNotes"));
    let mut p = Project::open(SHEET.as_bytes()).unwrap();
    for transpose in [-18, -17] {
        // 35 is below the old keyboard. 36 is mapped to 53.
        change(
            &mut p,
            0,
            Edit {
                transpose,
                ..Edit::default()
            },
        );
        assert!(encode(&p).unwrap_err().contains("нет клавиши"));
    }
    change(
        &mut p,
        0,
        Edit {
            excluded: true,
            ..Edit::default()
        },
    );
    assert!(encode(&p).unwrap_err().contains("дополнительные поля"));
    assert!(
        encode(&Project::new(include_bytes!("../../../fixtures/basic-pitch.mid")).unwrap())
            .is_err()
    );
}

#[test]
fn never_publish_over_an_existing_file_or_stage() {
    let dir = std::env::temp_dir().join(format!("pianino-compat-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let stage = dir.join("Ноты.autoplay.writing");
    let path = dir.join("Ноты.autoplay");
    let mut p = edit(SHEET.as_bytes());
    fs::write(&stage, b"recover").unwrap();
    assert!(save(&path, &p).is_err());
    assert!(!path.exists());
    assert_eq!(fs::read(&stage).unwrap(), b"recover");
    fs::remove_file(&stage).unwrap();
    save(&path, &p).unwrap();
    let expected = encode(&p).unwrap();
    p.reset().unwrap();
    assert!(save(&path, &p).is_err());
    assert_eq!(fs::read(&path).unwrap(), expected);
    assert!(!stage.exists());
    fs::remove_file(&path).unwrap();
    change(
        &mut p,
        0,
        Edit {
            transpose: -18,
            ..Edit::default()
        },
    );
    assert!(save(&path, &p).is_err());
    assert!(!path.exists() && !stage.exists());
    fs::remove_dir(dir).unwrap();
}

#[test]
fn moving_a_voice_preserves_its_extension_and_project_tick_length() {
    // At 150% the original 9+9 us spans two distinct rounded endpoints.
    // Placing the same duration on a tick would produce a zero-length note.
    let raw = SHEET.replace(
        "\"StartMs\":0,\"DurationMs\":10",
        "\"StartMs\":0.006,\"DurationMs\":0.006",
    );
    let mut p = Project::open(raw.as_bytes()).unwrap();
    change(
        &mut p,
        0,
        Edit {
            offset: 25_000,
            ..Edit::default()
        },
    );
    let bytes = encode(&p).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    let result = Project::open(&bytes).unwrap();
    assert_eq!(result.song().notes[1].start_us, 500_000);
    assert_eq!(result.song().notes[1].end_us, 500_020);
    assert!(text.find("\"Character\":\"s\"").unwrap() < text.find("\"VoiceTag\"").unwrap());
    assert!(text.contains(r#""Character":"1","VoiceTag":{"Velocity":0,"X":[true,12.500]}"#));
}

#[test]
fn reject_legacy_reordering_and_notation_only_json() {
    let mut chord = Project::open(include_bytes!("../../../fixtures/t05-dusk.autoplay")).unwrap();
    // This would move the first key past W in a chord. A re-read of the old
    // format would reorder the simultaneous attacks by MIDI pitch.
    change(
        &mut chord,
        0,
        Edit {
            transpose: 12,
            ..Edit::default()
        },
    );
    assert!(encode(&chord).unwrap_err().contains("порядок"));
    let mut data = sample("3.1");
    let a = data.find("\"TimedNotes\"").unwrap();
    let b = data.find("\"Meta\"").unwrap();
    data.replace_range(a..b, "\"TimedNotes\":[],");
    let mut score = Project::open(data.as_bytes()).unwrap();
    assert_eq!(encode(&score).unwrap(), data.as_bytes());
    change(
        &mut score,
        0,
        Edit {
            velocity: Some(77),
            ..Edit::default()
        },
    );
    assert!(encode(&score).unwrap_err().contains("TimedNotes"));
}

#[test]
fn reject_excluding_every_voice_and_out_of_range_end_times() {
    let mut p = Project::open(SHEET.as_bytes()).unwrap();
    for i in 0..4 {
        change(
            &mut p,
            i,
            Edit {
                excluded: true,
                ..Edit::default()
            },
        );
    }
    assert!(encode(&p).unwrap_err().contains("Пустая"));
    p.reset().unwrap();
    change(
        &mut p,
        3,
        Edit {
            offset: 7_000_000_000,
            ..Edit::default()
        },
    );
    assert!(encode(&p).unwrap_err().contains("суток"));
}
