//! Instrument/pedal ordering is part of the immutable MIDI projection, not
//! inferred from a note's pitch or its current position in an edited vector.
use pianino_midi::{ControlMessage as C, Edit, Project, parse};

fn smf(tracks: &[&[u8]]) -> Vec<u8> {
    let mut out = b"MThd\0\0\0\x06".to_vec();
    out.extend(u16::from(tracks.len() > 1).to_be_bytes());
    out.extend((tracks.len() as u16).to_be_bytes());
    out.extend(480u16.to_be_bytes());
    for track in tracks {
        out.extend(b"MTrk");
        out.extend((track.len() as u32).to_be_bytes());
        out.extend_from_slice(track);
    }
    out
}

#[test]
fn programs_banks_pan_and_pedals_keep_both_sides_of_same_tick_attacks_and_releases() {
    let track = [
        0, 0xb0, 0, 3, 0, 32, 4, 0, 0xc0, 5, 0, 0x90, 60, 80, 0, 0xb0, 10, 17, 0, 0xc0, 40, 0,
        0x90, 64, 81, 0, 0xb0, 66, 127, 0, 67, 100, 10, 0x80, 60, 41, 0, 0xb0, 66, 0, 0, 0x80, 64,
        42, 0, 0xb0, 67, 0, 0, 255, 47, 0,
    ];
    let bytes = smf(&[&track]);
    let project = Project::new(&bytes).unwrap();
    assert_eq!(project.bytes(), bytes);
    let song = project.original();
    assert_eq!(
        song.notes
            .iter()
            .map(|n| (n.attack_order, n.release_order))
            .collect::<Vec<_>>(),
        [(0, 0), (1, 1)]
    );
    assert_eq!(
        song.controls()
            .iter()
            .map(|c| (c.tick, c.prior_attacks, c.prior_releases, c.message))
            .collect::<Vec<_>>(),
        [
            (0, 0, 0, C::Change(0, 3)),
            (0, 0, 0, C::Change(32, 4)),
            (0, 0, 0, C::Program(5)),
            (0, 1, 0, C::Change(10, 17)),
            (0, 1, 0, C::Program(40)),
            (0, 2, 0, C::Change(66, 127)),
            (0, 2, 0, C::Change(67, 100)),
            (10, 2, 1, C::Change(66, 0)),
            (10, 2, 2, C::Change(67, 0)),
        ]
    );
    assert!(
        song.controls()
            .iter()
            .all(|c| c.port == 0 && c.channel == 0)
    );
    let capture = &song.controls()[5];
    assert!(
        song.notes
            .iter()
            .all(|n| n.attack_order < capture.prior_attacks)
    );
    let lift = &song.controls()[7];
    assert!(song.notes[0].release_order < lift.prior_releases);
    assert!(song.notes[1].release_order >= lift.prior_releases);
}

#[test]
fn cross_track_routes_running_programs_and_edited_order_preserve_original_identity() {
    let a = [0, 0xc0, 7, 0, 0x90, 60, 80, 20, 0x80, 60, 0, 0, 255, 47, 0];
    let b = [
        0, 255, 33, 1, 3, 0, 0xc0, 72, 0, 73, 0, 0x90, 64, 81, 20, 0x80, 64, 0, 0, 255, 47, 0,
    ];
    let c = [0, 0xc0, 40, 0, 0x90, 67, 82, 20, 0x80, 67, 0, 0, 255, 47, 0];
    let bytes = smf(&[&a, &b, &c]);
    let mut project = Project::new(&bytes).unwrap();
    let original = project.original().clone();
    assert_eq!(
        original
            .controls()
            .iter()
            .map(|c| (c.port, c.channel, c.prior_attacks, c.message))
            .collect::<Vec<_>>(),
        [
            (0, 0, 0, C::Program(7)),
            (3, 0, 1, C::Program(72)),
            (3, 0, 1, C::Program(73)),
            (0, 0, 2, C::Program(40))
        ]
    );
    assert_eq!(
        original
            .notes
            .iter()
            .map(|n| (n.track, n.port, n.attack_order))
            .collect::<Vec<_>>(),
        [(0, 0, 0), (1, 3, 1), (2, 0, 2)]
    );
    let ids = project.ids().to_vec();
    project
        .set(&[
            (
                ids[0],
                Edit {
                    offset: 10,
                    ..Edit::default()
                },
            ),
            (
                ids[1],
                Edit {
                    excluded: true,
                    ..Edit::default()
                },
            ),
        ])
        .unwrap();
    assert_eq!(
        project
            .song()
            .notes
            .iter()
            .map(|n| n.attack_order)
            .collect::<Vec<_>>(),
        [2, 0]
    );
    assert_eq!(project.song().controls(), original.controls());
    for note in &project.song().notes {
        let source = &original.notes[note.attack_order as usize];
        assert_eq!(note.attack_event_order, source.attack_event_order);
        assert_eq!(note.release_event_order, source.release_event_order);
    }
    assert_eq!(project.original(), &original);
    assert_eq!(project.bytes(), bytes);
    project.undo().unwrap();
    assert_eq!(project.song(), &original);
}

#[test]
fn programs_and_new_controllers_still_require_seven_bit_data() {
    for event in [
        &[0, 0xc0, 128][..],
        &[0, 0xb0, 10, 128],
        &[0, 0xb0, 66, 128],
        &[0, 0xb0, 67, 128],
        &[0, 0xd0, 128],
        &[0, 0xa0, 60, 128],
    ] {
        let mut track = event.to_vec();
        track.extend([0, 255, 47, 0]);
        assert!(parse(&smf(&[&track])).is_err());
    }
}

#[test]
fn merged_endpoint_ordinals_keep_zero_notes_repeated_pitches_and_pressure_in_exact_order() {
    let track = [
        0, 255, 81, 3, 7, 161, 32, // Tempo is retained ordinal zero.
        0, 0x90, 60, 80, 0, 0xb0, 1, 19, 0, 0xa0, 60, 41, 0, 0x90, 60, 81, 0, 0x80, 60, 11, 0,
        0xc0, 40, 0, 0x90, 64, 82, 0, 64, 0, // Zero-length note, running status release.
        0, 0xd0, 45, 0, 46, // Running status channel pressure.
        0, 0x80, 60, 12, 0, 0xb0, 2, 7, 0, 255, 47, 0,
    ];
    let song = parse(&smf(&[&track])).unwrap();
    assert_eq!(song.notes[0].release_velocity, 11);
    assert_eq!(song.notes[1].release_velocity, 12);
    assert_eq!(song.notes[2].start_tick, song.notes[2].end_tick);
    let mut events = Vec::new();
    for note in &song.notes {
        events.push((note.attack_event_order, format!("on {}", note.pitch)));
        events.push((note.release_event_order, format!("off {}", note.pitch)));
    }
    for c in song.controls() {
        events.push((c.event_order, format!("{:?}", c.message)));
    }
    events.sort();
    let expected = [
        "on 60",
        "Change(1, 19)",
        "PolyPressure(60, 41)",
        "on 60",
        "off 60",
        "Program(40)",
        "on 64",
        "off 64",
        "ChannelPressure(45)",
        "ChannelPressure(46)",
        "off 60",
        "Change(2, 7)",
    ];
    assert_eq!(
        events,
        expected
            .iter()
            .enumerate()
            .map(|(i, name)| ((i + 1) as u32, name.to_string()))
            .collect::<Vec<_>>()
    );
    // Exact ordinals do not relax the existing strict pairing contract.
    assert!(parse(&smf(&[&[0, 0x90, 60, 80, 0, 255, 47, 0]])).is_err());
}
