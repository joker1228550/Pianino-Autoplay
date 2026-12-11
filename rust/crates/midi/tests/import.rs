use pianino_midi::{MAX_NOTES, MAX_TEMPO_EVENTS, MAX_TRACKS, parse};

const END: [u8; 4] = [0, 0xff, 0x2f, 0];

fn smf(format: u16, ppq: u16, tracks: &[&[u8]]) -> Vec<u8> {
    let mut bytes = b"MThd\x00\x00\x00\x06".to_vec();
    bytes.extend(format.to_be_bytes());
    bytes.extend((tracks.len() as u16).to_be_bytes());
    bytes.extend(ppq.to_be_bytes());
    for track in tracks {
        bytes.extend(b"MTrk");
        bytes.extend((track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(track);
    }
    bytes
}

fn single(track: &[u8]) -> Vec<u8> {
    smf(0, 480, &[track])
}

#[test]
fn tempo_changes_across_tracks_and_trailing_silence() {
    let conductor = [
        0x83, 0x60, 0xff, 0x51, 3, 0x0f, 0x42, 0x40, // 480 ticks, then 60 BPM
        0x87, 0x40, 0xff, 0x2f, 0, // 960 more ticks
    ];
    let melody = [
        0, 0x92, 60, 100, 0x83, 0x60, 64, 90, // running Note On
        0x83, 0x60, 60, 0, 0, 0x82, 64, 67, 0, 0xff, 0x2f, 0,
    ];
    let song = parse(&smf(1, 480, &[&conductor, &melody])).unwrap();
    assert_eq!((song.format, song.track_count, song.ppq), (1, 2, 480));
    assert_eq!(song.notes.len(), 2);
    let a = &song.notes[0];
    let b = &song.notes[1];
    assert_eq!((a.pitch, a.velocity, a.channel, a.track), (60, 100, 2, 1));
    assert_eq!((a.start_us, b.start_us), (0, 500_000));
    assert_eq!((a.end_us, b.end_us), (1_500_000, 1_500_000));
    assert_eq!((a.release_velocity, b.release_velocity), (0, 67));
    assert_eq!(song.tempo_map.us_per_quarter_at(479), 500_000);
    assert_eq!(song.tempo_map.us_per_quarter_at(480), 1_000_000);
    assert_eq!(song.tempo_map.tick_to_frame(960, 48_000), Some(72_000));
    assert_eq!((song.duration_ticks, song.duration_us), (1440, 2_500_000));
}

#[test]
fn fractional_segments_do_not_drift_even_at_an_exact_frame_boundary() {
    let mut track = Vec::new();
    for i in 0..3000 {
        // Alternate 500001 and 499999 us per quarter, one tick per segment.
        let tempo: u32 = if i % 2 == 0 { 500_001 } else { 499_999 };
        track.extend([if i == 0 { 0 } else { 1 }, 0xff, 0x51, 3]);
        track.extend_from_slice(&tempo.to_be_bytes()[1..]);
    }
    track.extend([1, 0xff, 0x2f, 0]);
    let song = parse(&smf(0, 3, &[&track])).unwrap();
    assert_eq!(song.duration_us, 500_000_000);
    assert_eq!(song.tempo_map.tick_to_us(2), Some(333_333));
    assert_eq!(song.tempo_map.tick_to_frame(2, 48_000), Some(16_000));
    assert_eq!(song.tempo_map.tick_to_frame(2, 0), None);
    assert_eq!(song.tempo_map.tick_to_us(u64::MAX), None);
}

#[test]
fn same_tick_tempos_follow_file_order() {
    let a = [0, 0xff, 0x51, 3, 0, 0, 1, 0, 0xff, 0x2f, 0];
    let b = [0, 0xff, 0x51, 3, 0, 0, 9, 3, 0xff, 0x2f, 0];
    assert_eq!(parse(&smf(1, 3, &[&a, &b])).unwrap().duration_us, 9);
}

#[test]
fn overlapping_unisons_are_fifo_and_port_aware() {
    let a = [0, 0x90, 60, 1, 1, 60, 2, 0, 0xff, 0x2f, 0];
    let b = [2, 0x80, 60, 6, 1, 60, 7, 0, 0xff, 0x2f, 0];
    let c = [
        0, 0xff, 0x21, 1, 3, 0, 0x90, 60, 42, 0, 60, 0, 0, 0xff, 0x2f, 0,
    ];
    let song = parse(&smf(1, 480, &[&a, &b, &c])).unwrap();
    let actual: Vec<_> = song
        .notes
        .iter()
        .map(|n| {
            (
                n.velocity,
                n.track,
                n.port,
                n.start_tick,
                n.end_tick,
                n.release_velocity,
            )
        })
        .collect();
    assert_eq!(
        actual,
        [(1, 0, 0, 0, 2, 6), (42, 2, 3, 0, 0, 0), (2, 0, 0, 1, 3, 7)]
    );
}

#[test]
fn control_messages_and_length_delimited_data_keep_alignment() {
    let track = [
        0, 0xc1, 9, 0, 11, 0, 0xd1, 12, 0, 13, // one-byte and running statuses
        0, 0xa1, 60, 15, 0, 0xb1, 64, 127, 0, 0xe1, 0, 64, 0, 0xf0, 3, 1, 2, 0xf7, 0, 0xf7, 1,
        0xf8, 0, 0xff, 3, 2, b'H', b'i', 1, 0x99, 36, 40, 1, 36, 0, 0, 0xff, 0x2f, 0,
    ];
    let song = parse(&single(&track)).unwrap();
    assert_eq!(song.notes.len(), 1);
    assert_eq!((song.notes[0].channel, song.notes[0].pitch), (9, 36));
    assert_eq!(song.notes[0].start_tick, 1);
}

#[test]
fn malformed_events_fail_inside_their_track() {
    let broken: &[&[u8]] = &[
        &[],
        &[0, 0xff, 0x2f, 0, 1],
        &[0, 0xff, 0x2f, 1, 1],
        &[0, 0xff, 0x51, 3, 0, 0, 0],
        &[0, 0xff, 0x51, 2, 0, 1],
        &[0, 60, 1],
        &[0, 0x90, 60, 128],
        &[0, 0x80, 60, 0],
        &[0, 0x90, 48, 1, 0, 0xff, 0x2f, 0],
        &[0x80, 0x80, 0x80, 0x80, 0, 0xff, 0x2f, 0],
        &[0, 0xff, 1, 0xff, 0xff, 0xff, 0x7f],
        &[0, 0xc1, 1, 0, 0xff, 1, 0, 0, 2, 0, 0xff, 0x2f, 0],
        &[0, 0xc1, 1, 0, 0xf0, 0, 0, 2, 0, 0xff, 0x2f, 0],
        &[0, 0x90, 66],
    ];
    for track in broken {
        let error = parse(&smf(1, 480, &[track, &END])).unwrap_err();
        assert!((22..=22 + track.len()).contains(&error.offset), "{error}");
    }
    let first = [0, 0xc1, 1, 0, 0xff, 0x2f, 0];
    let second = [0, 11, 0, 0xff, 0x2f, 0];
    assert!(parse(&smf(1, 480, &[&first, &second])).is_err());
}

#[test]
fn invalid_headers_sizes_and_every_truncated_prefix_are_rejected() {
    let full = single(&[0, 0x90, 60, 1, 0x81, 1, 60, 0, 0, 0xff, 0x2f, 0]);
    assert!(parse(&full).is_ok());
    for n in 0..full.len() {
        assert!(parse(&full[..n]).is_err());
    }
    for (format, ppq) in [(2, 480), (0, 0), (1, 0xe728)] {
        assert!(parse(&smf(format, ppq, &[&END])).is_err());
    }
    assert!(parse(&smf(0, 480, &[&END, &END])).is_err());
    let mut big = single(&END);
    big[18..22].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(parse(&big).is_err());
    big[10..12].copy_from_slice(&(MAX_TRACKS + 1).to_be_bytes());
    assert_eq!(parse(&big).unwrap_err().offset, 10);
}

#[test]
fn excessive_note_and_tempo_counts_fail_before_pairing() {
    let mut notes = [0, 0x90, 60, 1].repeat(MAX_NOTES + 1);
    notes.extend(END);
    assert_eq!(
        parse(&single(&notes)).unwrap_err().reason,
        "note count limit"
    );
    let mut tempi = [0, 0xff, 0x51, 3, 0, 0, 1].repeat(MAX_TEMPO_EVENTS + 1);
    tempi.extend(END);
    assert_eq!(
        parse(&single(&tempi)).unwrap_err().reason,
        "tempo event limit"
    );
}
