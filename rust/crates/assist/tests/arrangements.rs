//! Reopen the actual Majestic MIDI and change its arrangement. Keep source
//! clock provenance separate from permission to join generated segments.
use pianino_assist::majestic::{Key, Layout, Review, Tempo, prepare};
use pianino_midi::{
    ControlMessage, Edit, Project, Song,
    legacy_stream::{Stream, encode_tracks},
};

// A seven-second C4 with one short E4 at 1 s. No authored attack supplies
// a safe repeat point. The absolute storage clock would invent 2 s and 4 s.
const ABSOLUTE: &str = include_str!("../../../fixtures/t08-tail.autoplay");

fn layout() -> Layout {
    std::array::from_fn(|i| {
        (36..=96).contains(&i).then_some(Key {
            code: i as u8,
            shift: false,
        })
    })
}

fn review(p: &Project) -> Review {
    let result = prepare(p, &layout(), Tempo::Keep).unwrap();
    assert!(result.report.playable());
    assert_eq!(result.report.original, p.song().notes.len());
    result
}

fn attacks(song: &Song) -> Vec<(u64, u64, u8, u8)> {
    song.notes
        .iter()
        .map(|n| (n.start_us, n.end_us, n.pitch, n.velocity))
        .collect()
}

fn check_absolute(p: &Project) {
    let result = review(p);
    assert_eq!((result.report.restored, result.report.added), (0, 0));
    assert_eq!(attacks(&result.song), attacks(p.song()));
    let midi = result.midi().unwrap();
    assert!(midi.windows(7).any(|s| s == b"\x7dPNMS02"));
    let again = review(&Project::new(midi).unwrap());
    assert_eq!(again.midi().unwrap(), midi);
}

#[test]
fn absolute_time_survives_an_ineffective_light_filter_octaves_and_manual_edits() {
    let source = Project::open(ABSOLUTE.as_bytes()).unwrap();
    let original = review(&source);
    let bytes = original.midi().unwrap();
    let mut p = Project::new(bytes).unwrap();
    assert_eq!(review(&p).midi().unwrap(), bytes);
    let mut mix = p.mix().clone();
    mix.current.light = true;
    p.set_mix(mix.clone()).unwrap();
    assert_eq!(p.song(), p.original());
    check_absolute(&p);
    mix.current.light = false;
    mix.current.set_octave(0, 1).unwrap();
    p.set_mix(mix).unwrap();
    check_absolute(&p);
    p.undo().unwrap();
    p.undo().unwrap();
    assert_eq!(review(&p).midi().unwrap(), bytes);
    p.set(&[(
        p.ids()[1],
        Edit {
            velocity: Some(71),
            ..Edit::default()
        },
    )])
    .unwrap();
    check_absolute(&p);
}

#[test]
fn archived_track_map_is_not_a_beat_grid() {
    let source = Project::open(ABSOLUTE.as_bytes()).unwrap();
    let raw = encode_tracks(&source, Stream::MidiEvents).unwrap();
    assert!(!raw.windows(7).any(|s| s == b"\x7dPNMS02"));
    let mut p = Project::new(&raw).unwrap();
    assert_eq!(p.catalog().unwrap().ids, [0, 1]);
    check_absolute(&p);
    let mut mix = p.mix().clone();
    mix.current.set_octave(1, 1).unwrap();
    p.set_mix(mix).unwrap();
    check_absolute(&p);
}

#[test]
fn transposing_a_whole_track_preserves_only_verified_repeats() {
    let source = Project::open(include_bytes!("../../../fixtures/t08-owned.autoplay")).unwrap();
    let original = review(&source);
    let bytes = original.midi().unwrap();
    let mut p = Project::new(bytes).unwrap();
    let mut mix = p.mix().clone();
    mix.current.set_octave(0, 1).unwrap();
    p.set_mix(mix).unwrap();
    let moved = review(&p);
    assert_eq!((moved.report.restored, moved.report.added), (2, 2));
    assert_eq!(attacks(&moved.song), attacks(p.song()));
    assert_eq!(moved.generated, [false, false, true, false, true, false]);
    for i in [0, 2, 4] {
        assert_eq!(moved.song.notes[i].pitch, 72);
        assert_eq!(moved.sources[i].as_ref(), [0, 2, 4]);
        assert_eq!(moved.sources[i + 1].as_ref(), [i + 1]);
    }
    // A note override still blocks the entire map, even on another key.
    p.set(&[(
        p.ids()[1],
        Edit {
            velocity: Some(95),
            ..Edit::default()
        },
    )])
    .unwrap();
    let manual = review(&p);
    assert_eq!((manual.report.restored, manual.report.added), (0, 0));
    assert_eq!(attacks(&manual.song), attacks(p.song()));
    p.undo().unwrap();
    assert_eq!(review(&p).midi(), moved.midi());
    p.undo().unwrap();
    assert_eq!(review(&p).midi().unwrap(), bytes);
}

fn smf(ppq: u16, body: &[u8]) -> Project {
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
    bytes.extend(ppq.to_be_bytes());
    bytes.extend(b"MTrk");
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(body);
    Project::new(&bytes).unwrap()
}

#[test]
fn light_drops_any_split_member_without_claiming_its_neighbors() {
    // 8 PPQ, 16 ticks per second. Two long notes get two repeats each.
    // E4 wins over the first, middle or final C4 segment in turn.
    for at in [0, 32, 64] {
        let source = smf(
            8,
            &[
                0,
                0x90,
                60,
                84,
                at,
                0x90,
                64,
                81,
                4,
                0x80,
                64,
                0,
                108 - at,
                0x80,
                60,
                0, // C4 ends at 7 seconds
                16,
                0x90,
                67,
                88,
                112,
                0x80,
                67,
                0, // G4 from 8 to 15 seconds
                0,
                0xff,
                47,
                0,
            ],
        );
        let full = review(&source);
        assert_eq!(full.report.added, 4);
        let mut p = Project::new(full.midi().unwrap()).unwrap();
        let mut mix = p.mix().clone();
        mix.current.light = true;
        mix.current.set_octave(0, 1).unwrap();
        p.set_mix(mix).unwrap();
        let result = review(&p);
        assert_eq!((result.report.restored, result.report.added), (2, 2));
        assert_eq!(attacks(&result.song), attacks(p.song()));
        assert_eq!(result.generated, [false, false, false, false, true, true]);
        for i in 0..3 {
            assert_eq!(result.sources[i].as_ref(), [i]);
        }
        // The intact group moved from archived slots 4..7 to live slots 3..6.
        for i in 3..6 {
            assert_eq!(result.sources[i].as_ref(), [3, 4, 5]);
            assert_eq!(result.song.notes[i].pitch, 79);
        }
        let again = review(&Project::new(result.midi().unwrap()).unwrap());
        assert_eq!(again.midi(), result.midi());
        p.undo().unwrap();
        assert_eq!(review(&p).midi(), full.midi());
    }
}

#[test]
fn a_and_b_share_ticks_through_pedal_tempo_change_and_consent_to_slow_down() {
    // 500 PPQ, program zero and the sustain pedal on channel one.
    // Eighteen short F-sharps overload the second channel at full tempo.
    let mut body = vec![
        0, 255, 81, 3, 7, 161, 32, 0, 192, 0, 0, 176, 64, 127, 0, 144, 48, 90, 0, 146, 82, 75,
    ];
    for pulse in 0..18 {
        body.extend([if pulse == 0 { 0 } else { 4 }, 145, 66, 70, 8, 129, 66, 0]);
    }
    // Mute the third channel. Release the pedal at 900 ticks and slow
    // the second half of the first bar from 120 BPM to 80 BPM.
    body.extend([
        0x82, 32, 130, 82, 12, 0x83, 16, 176, 64, 0, 100, 255, 81, 3, 11, 113, 176, 0xae, 112, 128,
        48, 3, 0x81, 72, 255, 47, 0,
    ]);
    let mut p = smf(500, &body);
    let source = p.clone();
    let mut mix = p.mix().clone();
    mix.current.muted.insert(10002);
    mix.current.set_octave(10000, 1).unwrap();
    p.set_mix(mix).unwrap();
    let a = p.song().clone();
    assert_eq!(
        (a.notes.len(), a.notes[0].pitch, a.controls().len()),
        (19, 60, 3)
    );
    assert_eq!(
        a.controls()
            .iter()
            .map(|c| (c.tick, c.port, c.channel, c.message))
            .collect::<Vec<_>>(),
        [
            (0, 0, 0, ControlMessage::Program(0)),
            (0, 0, 0, ControlMessage::Change(64, 127)),
            (900, 0, 0, ControlMessage::Change(64, 0)),
        ]
    );
    assert!(
        a.controls()
            .windows(2)
            .all(|c| c[0].event_order < c[1].event_order)
    );
    assert_eq!(a.tempo_map, source.original().tempo_map);
    assert!(prepare(&p, &layout(), Tempo::Keep).unwrap().midi().is_err());
    let b = prepare(&p, &layout(), Tempo::AllowSlower).unwrap();
    assert_eq!(b.report.speed, 44);
    let tick = u64::from(a.ppq) * 4;
    let frames = |s: &Song| s.tempo_map.tick_to_frame(tick, 44_100).unwrap();
    assert_eq!((frames(&a), frames(&b.song)), (110_250, 250_568));
    assert!((frames(&a) * 100).abs_diff(frames(&b.song) * u64::from(b.report.speed)) < 100);
    assert_eq!(p.song(), &a);
    assert!(p.undo().unwrap());
    assert_eq!(p.song(), source.song());
    assert!(p.redo().unwrap());
    assert_eq!(p.song(), &a);
    assert_eq!(p.bytes(), source.bytes());
    let copy = Project::new(b.midi().unwrap()).unwrap();
    assert_eq!(review(&copy).midi(), b.midi());
}

#[test]
fn separate_taps_can_cover_a_long_isolated_tail_without_inventing_a_meter() {
    use pianino_assist::majestic::{Clock, Profile, prepare_with_tails};
    let source = Project::open(ABSOLUTE.as_bytes()).unwrap();
    let first = review(&source);
    let original = first.midi().unwrap();
    let arrange = |p: &Project, fill| {
        prepare_with_tails(p, &layout(), Tempo::Keep, Profile::Preparation, Some(fill)).unwrap()
    };
    assert_eq!(first.report.clock, Clock::Onsets);
    assert_eq!(first.report.added, 0);
    let extended = arrange(&source, true);
    assert_eq!(extended.report.clock, Clock::Tails);
    assert_eq!(extended.report.added, 2);
    assert_eq!(extended.generated, [false, false, true, true]);
    assert_eq!(
        attacks(&extended.song),
        [
            (0, 2_000_000, 60, 81),
            (1_000_000, 1_250_000, 64, 72),
            (2_000_000, 4_000_000, 60, 81),
            (4_000_000, 7_000_000, 60, 81)
        ]
    );
    let bytes = extended.midi().unwrap();
    let mut p = Project::new(bytes).unwrap();
    for _ in 0..5 {
        let mut plan = p.mix().clone();
        plan.current.light = true;
        p.set_mix(plan).unwrap();
        let again = review(&p);
        assert_eq!((again.report.restored, again.report.added), (2, 2));
        assert_eq!(again.midi(), Ok(bytes));
        p = Project::new(again.midi().unwrap()).unwrap();
    }
    assert_eq!(arrange(&p, false).midi(), Ok(original));
    let archive = encode_tracks(&source, Stream::MidiEvents).unwrap();
    assert_eq!(
        arrange(&Project::new(&archive).unwrap(), true).generated,
        extended.generated
    );
    assert_eq!(source.bytes(), ABSOLUTE.as_bytes());
}
