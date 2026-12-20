use super::*;
use crate::majestic::Key;
use pianino_midi::parse;

fn layout(low: usize, high: usize) -> Layout {
    std::array::from_fn(|p| {
        (low..=high).contains(&p).then_some(Key {
            code: p as u8,
            shift: matches!(p % 12, 1 | 3 | 6 | 8 | 10),
        })
    })
}

fn clock(ppq: u16, tempo: u32, change: Option<(u8, u32)>) -> Song {
    let mut file = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
    file.extend(ppq.to_be_bytes());
    file.extend(b"MTrk");
    let mut data = vec![0, 0xff, 0x51, 3];
    data.extend(&tempo.to_be_bytes()[1..]);
    if let Some((tick, next)) = change {
        data.extend([tick, 0xff, 0x51, 3]);
        data.extend(&next.to_be_bytes()[1..]);
    }
    data.extend([0, 0xff, 0x2f, 0]);
    file.extend((data.len() as u32).to_be_bytes());
    file.extend(data);
    parse(&file).unwrap()
}

fn fill(mut song: Song, rows: &[(u64, u64, u8, u8)]) -> Song {
    for &(start, len, pitch, velocity) in rows {
        song.notes.push(Note {
            pitch,
            velocity,
            start_tick: start,
            end_tick: start + len,
            start_us: song.tempo_map.tick_to_us(start).unwrap(),
            end_us: song.tempo_map.tick_to_us(start + len).unwrap(),
            track: 0,
            port: 0,
            channel: 0,
            release_order: song.notes.len() as u32,
            release_velocity: 0,
            attack_order: song.notes.len() as u32,
            attack_event_order: 2 * song.notes.len() as u32,
            release_event_order: 2 * song.notes.len() as u32 + 1,
        });
        song.duration_ticks = song.duration_ticks.max(start + len);
    }
    song.duration_us = song.tempo_map.tick_to_us(song.duration_ticks).unwrap();
    song
}

fn ms(rows: &[(u64, u64, u8, u8)]) -> Song {
    fill(clock(500, 500_000, None), rows)
}

fn starts(projection: &Projection) -> Vec<u64> {
    projection.notes.iter().map(|n| n.start_tick).collect()
}

#[test]
fn legacy_3175_anchored_chords_keep_absolute_releases() {
    // Original seven-note fixture from KeyboardArrangement3175RegressionTests.
    let mut song = ms(&[
        (100, 20, 60, 55),
        (104, 16, 64, 60),
        (108, 50, 60, 100),
        (110, 15, 67, 80),
        (117, 12, 69, 85),
        (125, 7, 72, 70),
        (128, 11, 74, 90),
    ]);
    song.duration_ticks = 1000;
    song.duration_us = 1_000_000;
    let before = song.clone();
    let p = group_only(&song, &layout(36, 96), 100).unwrap();
    assert_eq!((p.merged, p.shifted, p.sustained), (1, 4, 0));
    assert_eq!(starts(&p), [100, 100, 100, 117, 117, 128]);
    assert_eq!(
        p.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        [60, 64, 67, 69, 72, 74]
    );
    assert_eq!(
        (
            p.notes[0].velocity,
            p.notes[0].end_tick,
            p.notes[1].end_tick,
            p.notes[4].end_tick
        ),
        (100, 158, 120, 132)
    );
    assert_eq!(p.sources[0], [0, 2]);
    assert_eq!((p.duration_ticks, p.duration_us), (1000, 1_000_000));
    for note in &p.notes {
        assert_eq!(
            note.start_us,
            song.tempo_map.tick_to_us(note.start_tick).unwrap()
        );
        assert_eq!(
            note.end_us,
            song.tempo_map.tick_to_us(note.end_tick).unwrap()
        );
    }
    assert_eq!(group_only(&song, &layout(36, 96), 100).unwrap(), p);
    assert_eq!(song, before);
}

#[test]
fn source_ticks_do_not_chain_and_ties_are_speed_dependent() {
    let keys = layout(36, 96);
    let s = ms(&[(0, 200, 60, 40), (9, 40, 60, 90), (18, 10, 60, 50)]);
    let p = project(&s, &keys, 100).unwrap();
    assert_eq!(starts(&p), [0, 18]);
    assert_eq!((p.notes[0].end_tick, p.notes[0].velocity), (200, 90));
    for speed in [50, 70, 100, 200] {
        // Two ticks per microsecond. A half microsecond past a threshold
        // still rounds down to the same public timestamp.
        let boundary = u64::from(speed) * 200;
        let s = fill(
            clock(1000, 500, None),
            &[
                (0, 80_000, 60, 40),
                (boundary, 80_000, 62, 40),
                (boundary + 1, 80_000, 64, 40),
            ],
        );
        assert_eq!(
            starts(&group_only(&s, &keys, speed).unwrap()),
            [0, 0, boundary + 1]
        );
    }
}

#[test]
fn detached_short_repeats_are_not_treated_as_doubled_layers() {
    let s = ms(&[
        (0, 2, 60, 44),
        (2, 3, 60, 90),
        (5, 2, 60, 99),
        (8, 10, 64, 70),
        (20, 3, 60, 80),
        (32, 25, 67, 100),
        (33, 5, 60, 64),
    ]);
    let p = project(&s, &layout(36, 96), 100).unwrap();
    assert_eq!(starts(&p), [0, 0, 2, 5, 20, 32, 32]);
    assert_eq!(p.merged, 0);
    // A release inside the next chord's window must not be crossed.
    let s = ms(&[(0, 24, 60, 44), (20, 4, 64, 90), (25, 5, 60, 80)]);
    assert_eq!(
        starts(&project(&s, &layout(36, 96), 100).unwrap()),
        [0, 20, 25]
    );
}

#[test]
fn long_unisons_require_all_three_thresholds_and_a_fixed_origin() {
    let keys = layout(36, 96);
    for (separation, length, merged) in [
        (59_999, 300_000, 1),
        (60_000, 300_000, 1),
        (60_001, 400_000, 0),
        (50_000, 250_000, 1),
        (50_001, 250_000, 0),
        (45_000, 249_999, 0),
        (45_000, 250_000, 1),
        (20_000, 28_000, 0),
    ] {
        let mut s = fill(
            clock(1000, 1000, None),
            &[(0, length, 60, 1), (separation, length, 60, 100)],
        );
        s.notes[1].port = 2;
        s.notes[1].track = 1;
        s.notes[1].channel = 3;
        s.notes[1].release_velocity = 100;
        let base = group_only(&s, &keys, 100).unwrap();
        let p = project(&s, &keys, 100).unwrap();
        assert_eq!(base.merged, 0);
        assert_eq!((p.merged, p.sustained), (merged, merged));
        if merged == 1 {
            assert_eq!(
                (p.notes[0].velocity, p.notes[0].release_velocity),
                (100, 100)
            );
            assert_eq!(p.notes[0].end_tick, separation + length);
            assert_eq!(p.sources[0], [0, 1]);
            assert_eq!(p.routes[1].destination, Some(0));
        }
    }
    let s = ms(&[(0, 400, 60, 60), (45, 400, 60, 65), (90, 400, 60, 70)]);
    assert_eq!(starts(&project(&s, &keys, 100).unwrap()), [0, 90]);
    assert_eq!(starts(&project(&s, &keys, 70).unwrap()), [0, 45, 90]);
}

#[test]
fn octave_offsets_holes_drums_and_physical_aliases_have_reversible_links() {
    let mut s = ms(&[
        (0, 400, 24, 70),
        (0, 480, 48, 80),
        (0, 400, 49, 90),
        (0, 100, 51, 70),
        (0, 320, 38, 50),
        (1200, 100, 100, 50),
    ]);
    s.notes[1].track = 1;
    s.notes[4].channel = 9;
    let mut keys = layout(48, 84);
    keys[49] = Some(Key {
        code: 48,
        shift: true,
    });
    keys[51] = None;
    let plain = project(&s, &keys, 100).unwrap();
    assert_eq!(
        (
            plain.folded,
            plain.register_changed,
            plain.merged,
            plain.drums,
            plain.unavailable
        ),
        (2, 2, 1, 1, 1)
    );
    assert_eq!(plain.sources, [vec![0, 1], vec![2], vec![5]]);
    assert_eq!(plain.routes[3].reason, Some(UNMAPPED));
    assert_eq!(plain.routes[4].reason, Some(DRUM));
    assert_eq!(s.notes[4].channel, 9);
    let adjusted = project_with_offsets(&s, &keys, 100, 1, &[-1, 1], false).unwrap();
    assert_eq!(adjusted.routes[1].requested, 72);
    assert_eq!(
        adjusted.notes[adjusted.routes[1].destination.unwrap()].pitch,
        72
    );
    assert_eq!(adjusted.merged, 0);
    let none = project(&s, &[None; 128], 100).unwrap();
    assert_eq!((none.unavailable, none.drums, none.notes.len()), (5, 1, 0));
}

#[test]
fn folding_uses_only_octaves_in_both_layouts() {
    for keys in [layout(36, 96), layout(48, 84)] {
        let s = ms(&(0..=127u8)
            .map(|p| (u64::from(p) * 100, 40, p, 64))
            .collect::<Vec<_>>());
        let p = project(&s, &keys, 100).unwrap();
        assert_eq!(p.notes.len(), 128);
        for (index, note) in p.notes.iter().enumerate() {
            let original = s.notes[index].pitch;
            assert_eq!(original % 12, note.pitch % 12);
            assert!(keys[usize::from(note.pitch)].is_some());
            if keys[index].is_some() {
                assert_eq!(note.pitch, original);
            }
            assert_eq!(p.routes[index].destination, Some(index));
            assert_eq!(p.sources[index], [index]);
        }
    }
}

#[test]
fn pulse_rounds_up_to_a_real_tick_through_tempo_change() {
    // Each tick is initially 500 µs, then 334 µs. A zero-duration final
    // event crosses the tempo boundary and requires two ticks beyond it.
    let s = fill(clock(1000, 500_000, Some((10, 334_000))), &[(9, 0, 64, 64)]);
    let p = project(&s, &layout(36, 96), 100).unwrap();
    assert!(p.routes[0].pulse);
    assert_eq!((p.pulses, p.duration_ticks, p.duration_us), (1, 12, 5668));
    assert_eq!((p.notes[0].start_us, p.notes[0].end_us), (4500, 5668));
    assert_eq!(s.notes[0].end_tick, 9);
    assert!(s.tempo_map.tick_to_us(11).unwrap() < 5500);
}

#[test]
fn malformed_sources_are_rejected_without_partial_projection() {
    let keys = layout(36, 96);
    let mut song = ms(&[(0, 20, 60, 50), (8, 20, 64, 50)]);
    assert!(project(&song, &keys, 0).is_err());
    song.notes[1].velocity = 0;
    assert!(project(&song, &keys, 100).is_err());
    song.notes[1].velocity = 80;
    song.notes.swap(0, 1);
    assert!(project(&song, &keys, 100).is_err());
    song.notes.remove(1);
    song.notes[0].end_tick = 7;
    assert!(project(&song, &keys, 100).is_err());
}
