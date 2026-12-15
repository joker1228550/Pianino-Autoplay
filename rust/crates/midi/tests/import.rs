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

#[test]
fn four_bars_use_the_audio_clock_and_an_exclusive_right_edge() {
    let track = [
        0, 0xff, 0x58, 4, 4, 2, 24, 8, // 4/4
        3, 0xff, 0x58, 4, 4, 2, 12, 8, // click change within the first bar
        61, 0xff, 0x2f, 0,
    ];
    let song = parse(&smf(0, 4, &[&track])).unwrap();
    let grid = song.bar_boundaries(44_100).unwrap();
    assert_eq!(grid, [0, 88_200, 176_400, 264_600, 352_800]);
    for speed in [50u8, 70, 85, 100] {
        let scale = |f: u64| (f * 100 + u64::from(speed) / 2) / u64::from(speed);
        for (i, pair) in grid.windows(2).enumerate() {
            let bar = pianino_midi::Bar {
                number: i as u64 + 1,
                start_frame: scale(pair[0]),
                end_frame: scale(pair[1]),
            };
            for frame in [bar.start_frame, bar.end_frame - 1] {
                assert_eq!(song.bar_at_frame(frame, 44_100, speed), Some(bar));
            }
        }
        assert!(song.bar_at_frame(scale(grid[4]), 44_100, speed).is_none());
    }
    assert!(song.bar_at_frame(0, 44_100, 0).is_none());
    assert!(song.bar_at_frame(0, 0, 100).is_none());
    assert!(song.bar_boundaries(0).is_none());
}

#[test]
fn meter_changes_split_bars_tempo_changes_do_not() {
    let conductor = [
        0, 0xff, 0x58, 4, 2, 2, 24, 8, // overridden on track 2
        4, 0xff, 0x51, 3, 0x0f, 0x42, 0x40, // 60 BPM after one quarter
        10, 0xff, 0x58, 4, 3, 3, 12, 8, // 3/8 at 3 s
        0, 0xff, 0x2f, 0,
    ];
    let other = [0, 0xff, 0x58, 4, 4, 2, 24, 8, 28, 0xff, 0x2f, 0];
    let song = parse(&smf(1, 4, &[&conductor, &other])).unwrap();
    let frames = song.bar_boundaries(48_000).unwrap();
    assert_eq!(frames, [0, 144_000, 216_000, 288_000, 312_000]);
    assert_eq!(song.bar_at_frame(144_000, 48_000, 100).unwrap().number, 2);
    let last = song.bar_at_frame(311_999, 48_000, 100).unwrap();
    assert_eq!(
        (last.number, last.start_frame, last.end_frame),
        (4, 288_000, 312_000)
    );
}

#[test]
fn fractional_ticks_use_the_correct_tempo_and_notation_unit() {
    // With bb=16, a notated quarter occupies 1.5 ticks at PPQ=3.
    // After tick 1, one tick lasts exactly a third of a second.
    let track = [
        0, 0xff, 0x58, 4, 1, 2, 24, 16, 1, 0xff, 0x51, 3, 0x0f, 0x42, 0x40, 5, 0xff, 0x2f, 0,
    ];
    let song = parse(&smf(0, 3, &[&track])).unwrap();
    assert_eq!(
        song.bar_boundaries(44_100).unwrap(),
        [0, 14_700, 36_750, 58_800, 80_850]
    );
    assert_eq!(song.bar_at_frame(14_700, 44_100, 100).unwrap().number, 2);
    assert_eq!(song.bar_at_frame(17_294, 44_100, 85).unwrap().number, 2);
}

#[test]
fn unavailable_grid_preserves_playback_and_never_implies_four_four() {
    let headers: &[&[u8]] = &[
        &[],
        &[1, 0xff, 0x58, 4, 3, 2, 24, 8], // missing at zero
        &[0, 0xff, 0x58, 3, 3, 2, 24],
        &[0, 0xff, 0x58, 4, 0, 2, 24, 8],
        &[0, 0xff, 0x58, 4, 3, 2, 24, 0],
        &[0, 0xff, 0x58, 4, 3, 255, 24, 8],
        &[0, 0xff, 0x58, 4, 3, 2, 24, 8, 1, 0xff, 0x58, 0], // broken later
    ];
    for header in headers {
        let mut track = header.to_vec();
        track.extend([0, 0x90, 60, 55, 32, 0x80, 60, 0]);
        track.extend(END);
        let song = parse(&smf(0, 4, &[&track])).unwrap();
        assert_eq!(song.notes.len(), 1);
        assert!(song.bar_boundaries(44_100).is_none());
        assert!(song.bar_at_frame(0, 44_100, 100).is_none());
    }
}

#[test]
fn excessive_maps_and_unrepresentable_grids_are_bounded() {
    let signature = [0, 0xff, 0x58, 4, 1, 2, 24, 8];
    for track in [
        [
            signature.to_vec(),
            vec![0xff, 0xff, 0xff, 0x7f, 0xff, 0x2f, 0],
        ]
        .concat(),
        [
            signature.repeat(pianino_midi::MAX_METER_EVENTS + 1),
            vec![8, 0xff, 0x2f, 0],
        ]
        .concat(),
        [signature.as_slice(), &END].concat(),
    ] {
        let song = parse(&smf(0, 1, &[&track])).unwrap();
        assert!(song.bar_boundaries(44_100).is_none());
        assert!(song.bar_at_frame(0, 44_100, 100).is_none());
    }
    let track = [signature.as_slice(), &[4, 0xff, 0x2f, 0]].concat();
    let song = parse(&smf(0, 1, &[&track])).unwrap();
    assert!(song.bar_boundaries(1).is_none());
    assert!(song.bar_at_frame(0, 1, 100).is_none());
}

#[test]
fn max_notes_fifo_then_repeated_keys_keep_exact_release_order() {
    // A long unison forces queue growth. The rest have no overlap.
    let unison = MAX_NOTES / 2;
    let mut track = [0, 0x90, 60, 91].repeat(unison);
    for i in 0..unison {
        track.extend([1, 0x80, 60, (i % 128) as u8]);
    }
    for _ in unison..MAX_NOTES {
        track.extend([0, 0x90, 60, 92, 1, 60, 0]);
    }
    track.extend(END);
    let song = parse(&single(&track)).unwrap();
    assert_eq!(song.notes.len(), MAX_NOTES);
    for (i, note) in song.notes.iter().enumerate() {
        assert_eq!(note.release_order as usize, i);
        assert_eq!(note.end_tick, i as u64 + 1);
        if i < unison {
            assert_eq!(note.start_tick, 0);
            assert_eq!(note.release_velocity, (i % 128) as u8);
        } else {
            assert_eq!(note.start_tick, i as u64);
            assert_eq!(note.release_velocity, 0);
        }
    }
}

#[test]
fn missing_releases_report_the_earliest_remaining_source_offset() {
    let track = [
        0, 0x90, 70, 90, // first attack
        1, 70, 91, // still open after the FIFO release
        1, 40, 92, // lower pitch sorts first but appears later
        1, 70, 0, 0, 0xff, 0x2f, 0,
    ];
    let err = parse(&single(&track)).unwrap_err();
    assert_eq!(err.reason, "unterminated note");
    assert_eq!(err.offset, 22 + 4);
}

#[test]
fn cross_track_fifo_provenance_survives_running_status_and_equal_ticks() {
    let attacks = [0, 0x90, 60, 77, 0, 60, 88, 0, 0xff, 0x2f, 0];
    let releases = [1, 0x80, 60, 55, 0, 60, 66, 0, 0xff, 0x2f, 0];
    let bytes = smf(1, 480, &[&attacks, &releases]);
    let project = pianino_midi::Project::new(&bytes).unwrap();
    assert_eq!(project.bytes(), bytes);
    for (i, &id) in project.ids().iter().enumerate() {
        let info = project.info(id).unwrap();
        assert_eq!(info.release.track, 1);
        assert_eq!(info.release.ordinal as usize, i);
        let (on, off) = project.event_bytes(id).unwrap();
        let span = if i == 0 { 0..4 } else { 4..7 };
        assert_eq!(on, &attacks[span.clone()]);
        assert_eq!(off, &releases[span]);
    }
}
