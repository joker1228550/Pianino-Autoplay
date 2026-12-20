use super::*;

fn song(events: &[u8]) -> Song {
    let mut source = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    source.extend_from_slice(&((events.len() + 4) as u32).to_be_bytes());
    source.extend_from_slice(events);
    source.extend_from_slice(&[0, 0xff, 0x2f, 0]);
    pianino_midi::parse(&source).unwrap()
}

fn plan(song: &Song) -> Plan {
    Plan::prepare(song, 0, Channels::new(1).unwrap(), 100).unwrap()
}

#[test]
fn same_tick_repeated_notes_zero_note_and_all_channel_messages_keep_actual_file_order() {
    let source = song(&[
        0, 0xb0, 0, 2, 0, 0xb0, 32, 3, 0, 0xc0, 68, 0, 0x90, 60, 90, 0, 60, 70, 0, 0xa0, 60, 20, 0,
        0xd0, 31, 0, 0xb0, 1, 27, 0, 0x80, 60, 10, 0, 0xe0, 4, 65, 0, 0x80, 60, 11,
    ]);
    let plan = plan(&source);
    assert_eq!(plan.note_count(), 2);
    assert_eq!(
        plan.events
            .iter()
            .map(|e| e.message.bytes())
            .collect::<Vec<_>>(),
        vec![
            [0xb0, 0, 2],
            [0xb0, 32, 3],
            [0xc0, 68, 0],
            [0x90, 60, 90],
            [0x90, 60, 70],
            [0xa0, 60, 20],
            [0xd0, 31, 0],
            [0xb0, 1, 27],
            [0x80, 60, 10],
            [0xe0, 4, 65],
            [0x80, 60, 11],
        ]
    );
    assert!(plan.events.iter().all(|event| event.at_us == 0));
    assert!(plan.seed(0).unwrap().is_empty());
    let prefix: Vec<_> = plan
        .seed_before(4)
        .unwrap()
        .iter()
        .map(|m| m.bytes())
        .collect();
    assert_eq!(
        prefix,
        vec![[0xb0, 0, 2], [0xb0, 32, 3], [0xc0, 68, 0], [0x90, 60, 90]]
    );
    assert!(plan.seed_before(plan.events().len() + 1).is_err());
}

#[test]
fn channel_and_port_reservation_is_an_explicit_filter_without_remapping() {
    let source = song(&[
        0, 0xff, 0x21, 1, 0, 0, 0x90, 60, 90, 1, 0x80, 60, 0, 0, 0xff, 0x21, 1, 1, 0, 0x92, 64, 70,
        1, 0x82, 64, 0, 0, 0x93, 67, 80, 1, 0x83, 67, 0,
    ]);
    let output = Plan::prepare(&source, 1, Channels::new(1 << 2).unwrap(), 100).unwrap();
    assert_eq!(output.note_count(), 1);
    assert_eq!(
        output
            .events
            .iter()
            .map(|e| e.message.bytes())
            .collect::<Vec<_>>(),
        vec![[0x92, 64, 70], [0x82, 64, 0]]
    );
    assert!(Plan::prepare(&source, 2, Channels::new(1).unwrap(), 100).is_err());
}

#[test]
fn resume_replays_parameter_sequence_and_only_keys_or_pedal_held_voices() {
    let source = song(&[
        0, 0xb0, 101, 0, 0, 0xb0, 100, 0, 0, 0xb0, 6, 12, 0, 0xb0, 96, 0, 0, 0x90, 60, 90, 1, 0xb0,
        66, 127, 1, 0x80, 60, 0, 0, 0x90, 64, 80, 1, 0x80, 64, 0, 2, 0xb0, 66, 0,
    ]);
    let plan = plan(&source);
    let before_release = source.tempo_map.tick_to_us(4).unwrap();
    let seed: Vec<_> = plan
        .seed(before_release)
        .unwrap()
        .iter()
        .map(|m| m.bytes())
        .collect();
    assert_eq!(
        &seed[..4],
        &[[0xb0, 101, 0], [0xb0, 100, 0], [0xb0, 6, 12], [0xb0, 96, 0]]
    );
    assert!(seed.contains(&[0x90, 60, 90]) && seed.contains(&[0x80, 60, 0]));
    assert!(
        !seed
            .iter()
            .any(|m| matches!(m[0] & 0xf0, 0x80 | 0x90) && m[1] == 64)
    );
    let after = Plan::prepare(&source, 0, Channels::new(1).unwrap(), 50).unwrap();
    assert_eq!(after.duration_us(), plan.duration_us() * 2);
    assert!(plan.seed(plan.duration_us() + 1).is_err());
}

#[test]
fn all_notes_off_preserves_sustain_until_pedal_release_and_modes_are_refused_before_output() {
    let source = song(&[
        0, 0x90, 60, 90, 0, 0xb0, 64, 127, 1, 0xb0, 123, 0, 1, 0x80, 60, 0, 2, 0xb0, 64, 0,
    ]);
    let plan = plan(&source);
    let seed = plan.seed(source.tempo_map.tick_to_us(3).unwrap()).unwrap();
    assert!(seed.iter().any(|m| m.bytes() == [0x90, 60, 90]));
    let reset = song(&[0, 0xb0, 127, 0, 0, 0x90, 60, 90, 1, 0x80, 60, 0]);
    let unchanged = reset.clone();
    assert!(Plan::prepare(&reset, 0, Channels::new(1).unwrap(), 100).is_err());
    assert_eq!(reset, unchanged);
}
