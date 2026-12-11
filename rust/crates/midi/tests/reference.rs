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
