use pianino_midi::{
    Edit, Project,
    legacy::Event,
    legacy_stream::{Stream, encode_tracks},
    tracks::{catalog, describe, recommend},
};

fn smf(tracks: &[&[u8]]) -> Project {
    let mut bytes = b"MThd\0\0\0\x06".to_vec();
    bytes.extend(u16::from(tracks.len() > 1).to_be_bytes());
    bytes.extend((tracks.len() as u16).to_be_bytes());
    bytes.extend(96u16.to_be_bytes());
    for track in tracks {
        bytes.extend(b"MTrk");
        bytes.extend((track.len() as u32 + 4).to_be_bytes());
        bytes.extend(*track);
        bytes.extend([0, 0xff, 0x2f, 0]);
    }
    Project::new(&bytes).unwrap()
}

fn event(track_index: i32, status: u8, data1: u8, data2: u8) -> Event {
    Event {
        time_ms: 0.,
        track_index,
        status,
        data1,
        data2,
    }
}

#[test]
fn program_at_first_attack_and_mixed_percussion_match_the_workspace() {
    let rows = describe(&[
        event(8, 0xc2, 6, 0),
        event(8, 0xc2, 7, 0),
        event(9, 0x92, 45, 80),
        event(8, 0xc2, 18, 0),
        event(9, 0x92, 60, 90),
        event(4, 0x99, 48, 90),
        event(4, 0x91, 69, 90),
        event(-1, 0x99, 36, 72),
        event(44, 0x91, 69, 0),
    ]);
    assert_eq!(rows.len(), 3);
    assert_eq!((rows[0].count, rows[0].min, rows[0].max), (2, 48, 69));
    assert!(!rows[0].drums);
    assert_eq!((rows[0].program, rows[1].program), (-1, 7));
    assert!(rows[2].drums);
    assert_eq!(rows[2].id, 10009);
    assert_eq!(recommend(&rows), [4, 9]);
}

#[test]
fn lead_prefers_piano_then_register_and_bass_requires_a_lower_minimum() {
    let mut events = vec![
        event(2, 0x90, 36, 80),
        event(1, 0x90, 72, 80),
        event(0, 0x90, 84, 80),
    ];
    assert_eq!(recommend(&describe(&events)), [0, 1]);
    events.push(event(2, 0x90, 48, 80));
    assert_eq!(recommend(&describe(&events)), [0, 2]);
    events.push(event(5, 0xc4, 7, 0));
    events.push(event(-1, 0x94, 30, 91));
    assert_eq!(recommend(&describe(&events)), [10004]);
    let tied = [
        event(6, 0x90, 60, 80),
        event(5, 0x90, 60, 80),
        event(4, 0x90, 60, 80),
    ];
    assert_eq!(recommend(&describe(&tied)), [4]);
    assert!(recommend(&describe(&[event(-1, 0x99, 42, 75)])).is_empty());
}

#[test]
fn chronological_programs_respect_ports_and_cross_track_releases() {
    let mut p = smf(&[
        &[0, 0xc0, 1, 10, 0x90, 60, 80, 10, 0xc0, 50],
        &[
            0, 0xff, 0x21, 1, 3, 0, 0xc0, 7, 10, 0x90, 60, 70, 20, 0x80, 60, 15,
        ],
        &[5, 0xc0, 2, 15, 0x90, 60, 60, 5, 0x80, 60, 11, 10, 60, 12],
    ]);
    let c = catalog(&p).unwrap();
    assert_eq!(c.ids, [0, 1, 2]);
    assert_eq!(
        c.voices.iter().map(|v| v.program).collect::<Vec<_>>(),
        [2, 7, 50]
    );
    let a = p.ids()[0];
    let release = p.info(a).unwrap().release;
    assert_eq!(release.track, 2);
    assert_eq!(
        p.original()
            .notes
            .iter()
            .map(|n| n.release_velocity)
            .collect::<Vec<_>>(),
        [11, 15, 12]
    );
    p.set(&[(
        a,
        Edit {
            offset: 30,
            ..Edit::default()
        },
    )])
    .unwrap();
    assert_eq!(p.id_at(2), Some(a));
    assert_eq!(p.info(a).unwrap().release, release);
    assert_eq!(catalog(&p).unwrap(), c);
}

#[test]
fn plain_smf_zero_splits_multiple_attack_channels_only() {
    let first = [0, 0xc1, 1, 0, 0x94, 36, 75, 1, 36, 0];
    let second = [0, 0x99, 36, 75, 1, 36, 0];
    assert_eq!(catalog(&smf(&[&first])).unwrap().ids, [0]);
    let track = [first.as_slice(), &second].concat();
    let c = catalog(&smf(&[&track])).unwrap();
    assert_eq!(c.ids, [10004, 10009]);
    assert_eq!(recommend(&c.voices), [10004]);
    assert_eq!(catalog(&smf(&[&track, &[]])).unwrap().ids, [0, 0]);
}

fn marker(codes: &[u8]) -> Vec<u8> {
    let mut data = vec![0, 0xff, 0x7f, 7 + codes.len() as u8];
    data.extend(b"\x7dPNTR01");
    data.extend(codes);
    data
}

#[test]
fn pntr01_consumes_every_channel_slot_and_ignores_sysex_and_meta() {
    let mut data = marker(&[0, 7, 0, 7, 0, 5, 78, 16, 0, 4, 0, 0, 0, 1, 0, 2]);
    data.extend([
        0, 0xc4, 7, 0, 4, // two program changes, second uses running status
        0, 0xd4, 9, 0, 0x94, 60, 80, 0, 0xb4, 64, 127, 0, 0xff, 1, 0, 0, 0xf0, 1, 0xf7, 0, 0x94,
        60, 85, 1, 60, 0, 1, 0x84, 60, 13,
    ]);
    let p = smf(&[&data]);
    let c = catalog(&p).unwrap();
    assert_eq!(c.ids, [9999, 10004]);
    assert_eq!((c.voices[0].program, c.voices[1].program), (4, 4));
    assert_eq!(p.original().notes[0].end_tick, 1);
    assert_eq!(p.original().notes[1].end_tick, 2);
}

#[test]
fn invalid_provenance_blocks_track_selection_without_breaking_playback() {
    let notes = [0, 0x91, 64, 70, 1, 64, 0];
    let valid = marker(&[0, 1, 0, 2]);
    for codes in [
        &[][..],
        &[0, 1],
        &[0, 1, 0],
        &[0, 1, 0, 2, 0, 3],
        &[0, 128, 0, 1],
        &[128, 0, 0, 0],
        &[0, 1, 78, 17],
    ] {
        let mut data = marker(codes);
        data.extend(notes);
        let p = smf(&[&data]);
        assert_eq!(p.song().notes.len(), 1);
        assert!(catalog(&p).is_err());
    }
    let duplicate = [valid.as_slice(), &valid, &notes].concat();
    let late = [notes.as_slice(), &valid].concat();
    let annotated = [valid.as_slice(), &notes].concat();
    assert!(catalog(&smf(&[&duplicate])).is_err());
    assert!(catalog(&smf(&[&late])).is_err());
    assert!(catalog(&smf(&[&annotated, &[]])).is_err());
}

#[test]
fn the_archived_stream_is_distinct_from_the_keyboard_document() {
    let file = include_str!("../../../fixtures/t08-unmarked.autoplay")
        .replace(r#""TrackIndex": 0"#, r#""TrackIndex": -1"#);
    let p = Project::open(file.as_bytes()).unwrap();
    assert!(catalog(&p).is_err());
    let midi = encode_tracks(&p, Stream::MidiEvents).unwrap();
    let c = catalog(&Project::new(&midi).unwrap()).unwrap();
    assert_eq!(c.ids, [10000]);
    assert_eq!(c.voices, describe(&p.sheet().unwrap().events));
    assert_eq!(p.original().notes.len(), 6);
}
