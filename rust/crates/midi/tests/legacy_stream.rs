//! Byte expectations cover messages a piano-roll importer legitimately
//! ignores, e.g. program change, polyphonic and channel aftertouch.
use pianino_midi::{
    Edit, Project,
    legacy_stream::{
        Stream::{MidiEvents, SourceData},
        count, encode, save,
    },
};
use std::fs;

const SONG: &str = r#"Version: 3.2
{"Format":"3.2","Notes":"q",
 "NormalDelayMs":400,"TimingReferenceNormalMs":200,"FastDelayMs":120,
 "SingleKeyHoldMs":25,"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,
 "Delays":[],"Mappings":[{"From":"q","To":"w"}],
 "TimedNotes":[{"StartMs":0,"DurationMs":1,"MidiNoteNumber":53,"Velocity":127,"Character":"q"}],
 "Other":{"DurationMs":900},"DurationMs":10.24,
 "MidiEvents":[
    {"TimeMs":5.12,"Status":143,"Data1":64,"Data2":17},
    {"TimeMs":0,"Status":207,"Data1":126,"Data2":0},
    {"TimeMs":0,"Status":191,"Data1":7,"Data2":108},
    {"TimeMs":0,"Status":159,"Data1":64,"Data2":62},
    {"TimeMs":0,"Status":175,"Data1":64,"Data2":9},
    {"TimeMs":0,"Status":223,"Data1":27,"Data2":0},
    {"TimeMs":0,"Status":239,"Data1":101,"Data2":72},
    {"TimeMs":5.12,"Status":153,"Data1":38,"Data2":32},
    {"TimeMs":5.122,"Status":153,"Data1":38,"Data2":0}
 ]}"#;

// gzip of independently packed MSW1 program, key, pedal, zero-velocity
// key release and pedal release. Source track IDs: 0, 0, 5, 5, unspecified.
const PACKED: &str =
    "H4sIAAAAAAACA/MNDjdkZUCAw1xInB/2ky1skLmbHepBirP2lEyWYAHJMsD1CmQ6bHZg+A8EAOeM4z9TAAAA";

fn workspace(data: &str, end: u32) -> Project {
    let source = SONG.replacen(
        '{',
        &format!(
            r#"{{"MusicWorkspace":{{"Version":1,
      "SourceData":"{data}","SourceDurationMs":{end},"PositionMs":0,
      "RangeStartMs":0,"RangeEndMs":{end},"RepeatRange":false,
      "OriginalMidiFileName":"never-read.mid",
      "Tracks":[{{"Id":0,"Name":"Test","Program":1,"Enabled":false,"OctaveOffset":2}}],"Bookmarks":[]}},"#
        ),
        1,
    );
    Project::open(source.as_bytes()).unwrap()
}

fn track(smf: &[u8]) -> &[u8] {
    assert_eq!(&smf[..18], b"MThd\0\0\0\x06\0\0\0\x01\x61\xa8MTrk");
    assert_eq!(
        u32::from_be_bytes(smf[18..22].try_into().unwrap()) as usize,
        smf.len() - 22
    );
    assert_eq!(&smf[22..29], b"\0\xff\x51\x03\x07\xa1\x20");
    &smf[29..]
}

#[test]
fn all_channel_messages_survive_equal_times_and_keyboard_edits() {
    let mut p = Project::open(SONG.as_bytes()).unwrap();
    assert_eq!(p.sheet().unwrap().duration_ms, 20.48);
    assert_eq!(count(&p, MidiEvents), 9);
    let bytes = encode(&p, MidiEvents).unwrap();
    assert_eq!(
        track(&bytes),
        &[
            0, 0xcf, 126, 0, 0xbf, 7, 108, 0, 0x9f, 64, 62, 0, 0xaf, 64, 9, 0, 0xdf, 27, 0, 0xef,
            101, 72, 0x82, 0, 0x8f, 64, 17, 0, 0x99, 38, 32, 0, 0x99, 38, 0, 0x82, 0, 0xff, 0x2f,
            0,
        ]
    );
    let check = Project::new(&bytes).unwrap();
    let score = check.original();
    assert_eq!(
        (score.ppq, score.duration_us, score.notes.len()),
        (25_000, 10_240, 2)
    );
    assert_eq!(score.notes[0].release_velocity, 17);
    assert_eq!(score.notes[1].channel, 9);
    assert_eq!(score.notes[1].start_us, score.notes[1].end_us);
    p.set(&[(
        p.ids()[0],
        Edit {
            excluded: true,
            transpose: 12,
            offset: 50_000,
            ..Default::default()
        },
    )])
    .unwrap();
    assert!(p.song().notes.is_empty());
    assert_eq!(encode(&p, MidiEvents).unwrap(), bytes);
    assert_eq!(p.bytes(), SONG.as_bytes());
}

#[test]
fn source_data_has_an_independent_clock_track_ids_and_channels() {
    let p = workspace(PACKED, 210);
    assert_eq!(count(&p, SourceData), 5);
    assert_eq!(count(&p, MidiEvents), 9);
    let bytes = encode(&p, SourceData).unwrap();
    assert_ne!(encode(&p, MidiEvents).unwrap(), bytes);
    let payload = track(&bytes);
    assert_eq!(&payload[..11], b"\0\xff\x7f\x11\x7dPNTR01");
    assert_eq!(&payload[11..21], &[0, 1, 0, 1, 0, 6, 0, 6, 0, 0]);
    assert_eq!(
        &payload[21..],
        &[
            0, 0xc3, 10, 75, 0x93, 56, 60, 0, 0xb3, 64, 127, 0, 0x93, 56, 0, 0xcd, 0x5e, 0xb3, 64,
            0, 0x83, 0x5b, 0xff, 0x2f, 0,
        ]
    );
    let check = Project::new(&bytes).unwrap();
    assert_eq!(check.original().duration_us, 210_000);
    assert_eq!(check.original().notes[0].pitch, 56);
    assert_eq!(check.original().notes[0].channel, 3);
}

#[test]
fn zero_duration_with_note_off_at_zero_and_largest_source_track() {
    let p = workspace(
        "H4sIAAAAAAACA/MNDjdkYkCAmTb1/4EAxu20iedXZ2AAAM0ST3UmAAAA",
        0,
    );
    let bytes = encode(&p, SourceData).unwrap();
    assert_eq!(
        &track(&bytes)[11..],
        &[
            0, 0, 78, 16, 0, 0x99, 60, 127, 0, 0x89, 60, 95, 0, 0xff, 0x2f, 0
        ]
    );
    let p = Project::new(&bytes).unwrap();
    assert_eq!(p.original().duration_us, 0);
    assert_eq!(p.original().notes[0].release_velocity, 95);
}

#[test]
fn long_silence_and_day_boundary_use_legal_four_byte_deltas() {
    let text = SONG
        .replace("400", "200")
        .replace("10.24", "86400000")
        .replace("5.122", "82000000");
    let bytes = encode(&Project::open(text.as_bytes()).unwrap(), MidiEvents).unwrap();
    assert!(
        bytes
            .windows(7)
            .any(|w| w == [0xff, 0xff, 0xff, 0x7f, 0xff, 1, 0])
    );
    let p = Project::new(&bytes).unwrap();
    assert_eq!(p.original().notes[1].end_us, 82_000_000_000);
    assert_eq!(p.original().duration_ticks, 4_320_000_000);
    assert_eq!(p.original().duration_us, 86_400_000_000);
}

#[test]
fn raw_document_duration_survives_unicode_and_trailing_silence() {
    let raw = SONG
        .replace("\n", "\r\n")
        .replace("10.24", "24.9999")
        .replace("DurationMs", "Dur\\u0061tionMs");
    let mut bytes = vec![254, 255];
    bytes.extend(raw.encode_utf16().flat_map(u16::to_be_bytes));
    let p = Project::open(&bytes).unwrap();
    let midi = encode(&p, MidiEvents).unwrap();
    assert_eq!(Project::new(&midi).unwrap().original().duration_us, 25_000);
}

#[test]
fn no_fallback_to_the_other_source_or_to_a_keyboard_score() {
    let early = Project::open(include_bytes!("../../../fixtures/t05-early.txt")).unwrap();
    let mid = Project::new(include_bytes!("../../../fixtures/basic-pitch.mid")).unwrap();
    for project in [early, mid] {
        for stream in [MidiEvents, SourceData] {
            assert_eq!(count(&project, stream), 0);
            assert!(encode(&project, stream).is_err());
        }
    }
    let no_workspace = Project::open(SONG.as_bytes()).unwrap();
    assert!(encode(&no_workspace, SourceData).is_err());
    let incomplete = workspace("H4sIAAAAAAAAA/MNDjdkZICBH/YTLGz+AwEAbc4o5BcAAAA=", 3);
    assert!(
        encode(&incomplete, SourceData)
            .unwrap_err()
            .contains("отпускания")
    );
    assert!(encode(&incomplete, MidiEvents).is_ok());
}

#[test]
fn publish_once_and_never_leave_partial_or_unpaired_files() {
    let dir = std::env::temp_dir().join(format!("pianino-stream-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("Исходная партия.mid");
    let unpaired = SONG.replace("\"Status\":143", "\"Status\":142");
    let bad = Project::open(unpaired.as_bytes()).unwrap();
    assert!(
        save(&path, &bad, MidiEvents)
            .unwrap_err()
            .contains("без нажатия")
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    let p = workspace(PACKED, 210);
    save(&path, &p, SourceData).unwrap();
    assert!(save(&path, &p, MidiEvents).is_err());
    assert_eq!(fs::read(&path).unwrap(), encode(&p, SourceData).unwrap());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
