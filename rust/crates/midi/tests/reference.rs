use pianino_midi::parse;

#[test]
fn dettato_reference() {
    let song = parse(include_bytes!("../../../fixtures/dettato.mid")).unwrap();
    let frame = |tick| song.tempo_map.tick_to_frame(tick, 44_100).unwrap();
    assert_eq!((song.ppq, song.track_count, song.format), (4800, 2, 1));
    assert_eq!(song.notes.len(), 12);
    assert_eq!(song.duration_us, 8_000_000);
    assert_eq!(frame(song.duration_ticks), 352_800);
    assert_eq!(frame(song.notes[0].start_tick), 22_215);
    assert_eq!(frame(song.notes[11].end_tick), 295_148);
}

#[test]
fn basic_pitch_reference() {
    let song = parse(include_bytes!("../../../fixtures/basic-pitch.mid")).unwrap();
    let frame = |tick| song.tempo_map.tick_to_frame(tick, 44_100).unwrap();
    assert_eq!((song.ppq, song.track_count, song.format), (4800, 1, 0));
    assert_eq!(song.notes.len(), 15);
    assert_eq!(song.duration_us, 10_000_000);
    assert_eq!(frame(song.duration_ticks), 441_000);
    assert_eq!(frame(song.notes[0].start_tick), 24_576);
    assert_eq!(frame(song.notes[14].end_tick), 438_574);
}

#[test]
fn neon_etude_three_tracks_with_changing_tempo() {
    let song = parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
    assert_eq!((song.track_count, song.notes.len()), (3, 83));
    assert_eq!(song.duration_us, 19_130_000);
    let frame = |tick| song.tempo_map.tick_to_frame(tick, 44_100).unwrap();
    assert_eq!(frame(song.duration_ticks), 843_633);
    let last = song.notes.iter().map(|n| n.end_tick).max().unwrap();
    assert_eq!(frame(last), 787_446);
}
