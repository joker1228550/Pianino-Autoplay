// Mirrored musical cases from MajesticSustain3179RegressionTests.cs and
// integer-microsecond checks around the profile boundaries.
use super::*;
use crate::majestic::Key;

fn layout() -> Layout {
    std::array::from_fn(|i| {
        Some(Key {
            code: i as u8,
            shift: false,
        })
    })
}

fn note(start_ms: u64, duration_ms: u64, pitch: u8) -> Note {
    Note {
        pitch,
        velocity: 90,
        release_velocity: 0,
        attack_order: 0,
        attack_event_order: 0,
        release_event_order: 1,
        release_order: 0,
        channel: 0,
        track: 0,
        port: 0,
        start_tick: start_ms,
        end_tick: start_ms + duration_ms,
        start_us: start_ms * 1000,
        end_us: (start_ms + duration_ms) * 1000,
    }
}

fn tempo(quarter: u32, next: Option<u32>) -> Song {
    // Like the archived 80 BPM case, a valid tempo map without notes can
    // establish the grid for a separate edited keyboard projection.
    let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\0\x18MTrk".to_vec();
    let mut bytes = vec![0, 255, 81, 3];
    bytes.extend(&quarter.to_be_bytes()[1..]);
    if let Some(change) = next {
        bytes.extend([96, 255, 81, 3]);
        bytes.extend(&change.to_be_bytes()[1..]);
    }
    bytes.extend([0, 255, 47, 0]);
    midi.extend((bytes.len() as u32).to_be_bytes());
    midi.extend(bytes);
    pianino_midi::parse(&midi).unwrap()
}

fn review(notes: &[Note]) -> Plan {
    plan(notes, &layout(), None, 100, None).unwrap()
}
fn times(p: &Plan) -> Vec<u64> {
    p.repeats.iter().map(|r| r.at_us).collect()
}

#[test]
fn per_note_reasons_observe_the_exact_gap_tail_and_density_limits() {
    let map = tempo(500_000, None);
    let classify = |n: &[Note]| evaluate(n, &layout(), Some(&map), 100, None).unwrap().1;
    let mut n = note(0, 4250, 60);
    assert_eq!(classify(&[n.clone()]), [Reason::Added]);
    n.end_us -= 1;
    assert_eq!(classify(&[n]), [Reason::Short]);
    let mut pair = [note(0, 6200, 60), note(4250, 100, 60)];
    assert_eq!(classify(&pair), [Reason::Added, Reason::Short]);
    pair[1].start_us -= 1;
    assert_eq!(classify(&pair), [Reason::NextKey, Reason::Short]);
    let mut crowded = vec![note(0, 5000, 60)];
    crowded.extend((0..6).map(|i| note(2120, 50, 64 + i)));
    assert_eq!(classify(&crowded)[0], Reason::Dense);
    crowded.last_mut().unwrap().start_us += 1;
    assert_eq!(classify(&crowded)[0], Reason::Added);
    crowded.last_mut().unwrap().start_us -= 1;
    crowded[0].end_us = 7_000_000;
    assert_eq!(classify(&crowded)[0], Reason::PartDense);
    for n in &mut crowded[1..] {
        n.start_us += 2_000_000;
        n.end_us += 2_000_000;
    }
    assert_eq!(classify(&crowded)[0], Reason::PartDense);
}

#[test]
fn a_chord_and_its_neighbors_have_independent_reasons() {
    let classify = |notes: &[Note]| evaluate(notes, &layout(), None, 100, None).unwrap().1;
    let wide = (60..67).map(|p| note(0, 7000, p)).collect::<Vec<_>>();
    assert_eq!(classify(&wide), [Reason::Wide; 7]);
    assert_eq!(classify(&wide[..6]), [Reason::Added; 6]);
    let blocked = [note(0, 3000, 60), note(0, 5200, 64)];
    assert_eq!(classify(&blocked), [Reason::Short, Reason::Chord]);
    let partial = [note(0, 4500, 60), note(0, 7000, 64)];
    assert_eq!(classify(&partial), [Reason::Added, Reason::PartConflict]);
    let isolated = [note(1000, 4300, 60), note(1500, 100, 64)];
    assert_eq!(classify(&isolated), [Reason::NoOnset, Reason::Short]);
    let beat = tempo(500_000, None);
    let (_, why) = evaluate(&isolated, &layout(), Some(&beat), 100, None).unwrap();
    assert_eq!(why, [Reason::NoBeat, Reason::Short]);
    let tiny = tempo(500_000, Some(1));
    let (_, why) = evaluate(&isolated, &layout(), Some(&tiny), 100, None).unwrap();
    assert_eq!(why, [Reason::GridEnd, Reason::Short]);
}

#[test]
fn isolated_chord_uses_real_time_and_leaves_the_complete_tail() {
    for ms in [500, 1500, 2000, 3000, 4000, 4249] {
        assert!(review(&[note(0, ms, 60)]).repeats.is_empty());
    }
    let mut short = note(0, 4250, 60);
    short.end_us -= 1;
    assert!(review(&[short]).repeats.is_empty());
    for ms in [4250, 5000] {
        assert_eq!(times(&review(&[note(0, ms, 60)])), [2_000_000]);
    }
    let notes = [note(0, 7000, 60), note(0, 7000, 64), note(0, 7000, 67)];
    let source = notes.clone();
    let result = review(&notes);
    assert_eq!(
        times(&result),
        [
            2_000_000, 2_000_000, 2_000_000, 4_000_000, 4_000_000, 4_000_000
        ]
    );
    assert_eq!(result, review(&notes));
    assert_eq!(notes, source);
    for speed in [25, 50, 70, 85, 100, 125, 200, 400] {
        for ms in [1500, 3999, 4250, 6000, 7000, 12000, 30000] {
            let n = note(17, ms, 64);
            let result = plan(std::slice::from_ref(&n), &layout(), None, speed, None).unwrap();
            let pct = u64::from(speed);
            let expected = (ms * 1000u64).saturating_sub(22_500 * pct) / (20_000 * pct);
            assert_eq!(result.repeats.len() as u64, expected);
            let mut from = n.start_us;
            for repeat in result.repeats {
                assert_eq!((repeat.at_us - from) * 100, 2_000_000 * pct);
                assert!((n.end_us - repeat.at_us) * 100 >= 2_250_000 * pct);
                from = repeat.at_us;
            }
        }
    }
}

#[test]
fn one_unsafe_chord_member_prevents_partial_retrigger() {
    let notes = [note(0, 4500, 60), note(0, 7000, 64)];
    let result = review(&notes);
    assert_eq!(times(&result), [2_000_000, 2_000_000]);
    assert_eq!(result.skipped_conflict, 1);
    let mut keys = layout();
    keys[64] = None;
    let unavailable = plan(&notes, &keys, None, 100, None).unwrap();
    assert_eq!(unavailable.skipped_unmapped, 1);
    assert!(unavailable.repeats.is_empty());
    let wide = (60..67).map(|p| note(0, 7000, p)).collect::<Vec<_>>();
    assert_eq!(review(&wide).skipped_dense, 2);
    assert!(review(&wide).repeats.is_empty());
    assert_eq!(review(&wide[..6]).repeats.len(), 12);
}

#[test]
fn borrowed_onsets_preserve_fast_authored_repeats_and_skip_crowded_windows() {
    let authored = (0..14).map(|i| note(i * 500, 300, 60)).collect::<Vec<_>>();
    assert!(review(&authored).repeats.is_empty());
    let mut crowded = vec![note(0, 7000, 60)];
    crowded.extend((0..6).map(|i| note(1960 + i * 10, 100, 64 + i as u8)));
    crowded.push(note(4000, 100, 72));
    let result = review(&crowded);
    assert!(result.skipped_dense > 0);
    assert_eq!(times(&result), [4_000_000]);
    let beat = tempo(500_000, None);
    let mut adjacent = vec![note(0, 5000, 60)];
    adjacent.extend((0..6).map(|i| note(2120, 50, 64 + i)));
    let build = |notes: &[Note]| plan(notes, &layout(), Some(&beat), 100, None).unwrap();
    assert_eq!(build(&adjacent).skipped_dense, 1);
    adjacent.last_mut().unwrap().start_us += 1;
    assert_eq!(times(&build(&adjacent)), [2_000_000]);
}

#[test]
fn beat_grid_uses_the_retained_map_and_nearest_original_attack() {
    let map = tempo(750_000, None);
    let build = |notes: &[Note]| plan(notes, &layout(), Some(&map), 100, None).unwrap();
    assert_eq!(times(&build(&[note(0, 9000, 60)])), [3_000_000, 6_000_000]);
    let reattack = [note(0, 6500, 60), note(5500, 400, 60)];
    assert_eq!(times(&build(&reattack)), [3_000_000]);
    let mut tied = [note(0, 5500, 60), note(2990, 10, 61), note(3010, 10, 62)];
    assert_eq!(times(&build(&tied)), [2_990_000]);
    tied[1].start_us -= 1;
    assert_eq!(times(&build(&tied)), [3_010_000]);
    tied[2].start_us += 1;
    assert_eq!(times(&build(&tied)), [3_000_000]);
    let fast = tempo(500_000, Some(250_000));
    let slow = tempo(500_000, Some(750_000));
    let notes = [note(0, 9000, 60)];
    let at = |source: &Song| times(&plan(&notes, &layout(), Some(source), 100, None).unwrap());
    // The quarter multiple remains four even after the tempo change.
    assert_eq!(at(&fast), [2_000_000, 4_000_000, 6_000_000]);
    assert_eq!(at(&slow), [2_000_000, 5_000_000]);
}

#[test]
fn remapping_rechecks_the_next_resolved_key_including_shift() {
    let map = tempo(750_000, None);
    let mut keys = layout();
    let notes = [note(0, 9000, 60), note(5000, 300, 64)];
    let saved = plan(&notes, &keys, Some(&map), 100, None).unwrap();
    assert_eq!(times(&saved), [3_000_000, 6_000_000]);
    keys[60] = keys[64];
    for retained in [None, Some(saved.repeats.as_slice())] {
        let changed = plan(&notes, &keys, Some(&map), 100, retained).unwrap();
        assert!(changed.repeats.is_empty());
        assert_eq!(changed.skipped_conflict, 1);
    }
    keys[60].as_mut().unwrap().shift = true;
    assert_eq!(plan(&notes, &keys, Some(&map), 100, None).unwrap(), saved);
    let mut boundary = [note(0, 9000, 60), note(5250, 200, 60)];
    let mapped = |n: &[Note]| times(&plan(n, &keys, Some(&map), 100, None).unwrap());
    assert_eq!(mapped(&boundary), [3_000_000]);
    boundary[1].start_us -= 1;
    assert!(mapped(&boundary).is_empty());
}

#[test]
fn changed_speed_can_only_remove_previously_reviewed_pairs() {
    let notes = [note(0, 7000, 60)];
    let saved = review(&notes);
    let changed = |speed| plan(&notes, &layout(), None, speed, Some(&saved.repeats)).unwrap();
    assert!(changed(200).repeats.is_empty());
    assert_eq!(changed(50), saved);
    let voices = [note(0, 9000, 60), note(1000, 3500, 64), note(3000, 100, 67)];
    let saved = review(&voices);
    assert_eq!(
        saved.repeats,
        [Repeat {
            index: 0,
            at_us: 3_000_000
        }]
    );
    let slow = |keep| plan(&voices, &layout(), None, 50, keep).unwrap();
    assert_eq!(slow(Some(&saved.repeats)), saved);
    assert_eq!(
        slow(None).repeats,
        [
            Repeat {
                index: 0,
                at_us: 1_000_000
            },
            Repeat {
                index: 0,
                at_us: 3_000_000
            },
            Repeat {
                index: 1,
                at_us: 3_000_000
            }
        ]
    );
    assert!(slow(Some(&[])).repeats.is_empty());
}

#[test]
fn malformed_projections_are_rejected_and_pathological_maps_are_bounded() {
    assert!(plan(&[], &layout(), None, 0, None).is_err());
    assert_eq!(review(&[]), Plan::default());
    for n in [note(0, 0, 50), note(0, 10, 128), note(0, 86_400_001, 50)] {
        assert!(plan(&[n], &layout(), None, 100, None).is_err());
    }
    assert!(
        plan(
            &[note(1, 1, 60), note(0, 1, 61)],
            &layout(),
            None,
            100,
            None
        )
        .is_err()
    );
    let tiny = tempo(500_000, Some(1));
    assert!(
        plan(&[note(0, 7000, 60)], &layout(), Some(&tiny), 100, None)
            .unwrap()
            .grid_limited
    );
}

#[test]
fn optional_gap_support_respects_real_onsets_voices_and_subsequent_manual_taps() {
    let extended = |n: &[Note]| {
        times(
            &evaluate_mode(n, &layout(), None, 100, None, true)
                .unwrap()
                .0,
        )
    };
    let long = note(0, 7000, 60);
    for (at, expect) in [
        (1000, vec![2000, 4000]),
        (2000, vec![2000, 4000]),
        (3000, vec![3000]),
        (4000, vec![4000]),
        (9000, vec![2000, 4000]),
    ] {
        assert_eq!(
            extended(&[long.clone(), note(at, 250, 64)]),
            expect
                .into_iter()
                .map(|ms| ms * 1000u64)
                .collect::<Vec<_>>()
        );
    }
    assert_eq!(extended(&[long.clone(), note(1000, 2000, 64)]), [4_000_000]);
    assert!(extended(&[long.clone(), note(1000, 200, 64), note(4249, 100, 60)]).is_empty());
    assert_eq!(
        extended(&[long.clone(), note(1000, 200, 64), note(4250, 100, 60)]),
        [2_000_000]
    );
    let chord = [long, note(0, 7000, 67), note(1000, 250, 64)];
    assert_eq!(
        extended(&chord),
        [2_000_000, 2_000_000, 4_000_000, 4_000_000]
    );
    let map = tempo(750000, None);
    assert_eq!(
        times(
            &evaluate_mode(&chord, &layout(), Some(&map), 100, None, true)
                .unwrap()
                .0
        ),
        [3_000_000, 3_000_000]
    );
    assert!(
        evaluate_mode(&chord, &layout(), None, 100, Some(&[]), true)
            .unwrap()
            .0
            .repeats
            .is_empty()
    );
}
