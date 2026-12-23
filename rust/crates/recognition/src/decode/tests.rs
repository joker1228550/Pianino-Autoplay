use super::*;

type Span = (usize, usize, usize, f32, f32);

// Reference tuples collected from the 3.18.7 basic_pitch_core.py decoder.
// A span is [start, end), zero-based piano key, frame value and onset value.
fn fixture(n: usize, spans: &[Span]) -> (Vec<Row>, Vec<Row>) {
    let mut f = vec![[0.; 88]; n];
    let mut o = f.clone();
    for &(a, b, p, energy, peak) in spans {
        for row in &mut f[a..b] {
            row[p] = energy;
        }
        o[a][p] = peak;
    }
    (f, o)
}

fn compare(n: usize, spans: &[Span], reference: &[(usize, usize, u8, u8)]) {
    let (f, o) = fixture(n, spans);
    let pcm = vec![0.1; frame_sample(n)];
    let out = decode(f, o, &pcm, &AtomicBool::new(false)).unwrap();
    // Deliberately independent of production frame_sample.
    let time = |i: usize| ((i / 142) * 36_164 + (i % 142) * 256) as f64 / 22_050.;
    let expected = reference
        .iter()
        .map(|&(a, b, pitch, velocity)| Note {
            start: time(a),
            end: time(b),
            pitch,
            velocity,
        })
        .collect::<Vec<_>>();
    assert_eq!(out, expected);
}

#[test]
fn chord_crosses_seam_retriggers_and_preserves_both_edge_keys() {
    compare(
        200,
        &[
            (141, 177, 0, 0.55, 0.5),
            (141, 159, 44, 0.73, 0.8),
            (141, 177, 87, 0.5, 0.5),
            (160, 177, 44, 0.9, 0.62),
        ],
        &[
            (141, 177, 21, 70),
            (141, 159, 65, 93),
            (141, 177, 108, 64),
            (160, 177, 65, 114),
        ],
    );
}

#[test]
fn melodia_ties_neighbor_erasure_and_float32_threshold_across_blocks() {
    compare(
        300,
        &[
            (240, 270, 21, 0.75, 0.),
            (240, 270, 22, 0.75, 0.),
            (241, 270, 30, 0.3, 0.),
            (259, 283, 83, 0.99, 0.),
        ],
        &[(240, 269, 42, 95), (241, 269, 51, 38), (259, 282, 104, 126)],
    );
    compare(
        70,
        &[
            (0, 23, 0, 0.81, 0.),
            (20, 45, 87, 0.7, 0.),
            (49, 70, 0, 0.66, 0.),
        ],
        &[(0, 22, 21, 103), (20, 44, 108, 89), (49, 68, 21, 84)],
    );
}

#[test]
fn inferred_attacks_and_strict_minimum_eight_frames() {
    compare(
        90,
        &[
            (3, 18, 12, 0.8, 0.5),
            (28, 40, 12, 0.8, 0.),
            (51, 61, 12, 0.8, 0.),
        ],
        &[(3, 18, 33, 102), (28, 40, 33, 102), (51, 61, 33, 102)],
    );
    compare(
        180,
        &[
            (2, 10, 12, 0.8, 0.5),
            (10, 18, 12, 0.8, 0.6),
            (36, 43, 6, 0.8, 0.75),
        ],
        &[(2, 10, 33, 102), (10, 18, 33, 102)],
    );
    compare(200, &[], &[]);
}

#[test]
fn quiet_tail_uses_original_samples_and_preserves_real_new_attacks() {
    let flag = AtomicBool::new(false);
    let note = |frame: usize| Note {
        start: frame as f64 / 22_050.,
        end: 1.5,
        pitch: 60,
        velocity: 60,
    };
    let notes = vec![note(100), note(12000), note(19_000), note(26_000)];
    let mut pcm = vec![0.; 33_075];
    pcm[..1764].fill(0.25);
    pcm[14_112..15_876].fill(0.25);
    pcm[25_118..26_882].fill(0.0001);
    let filtered = suppress_quiet_tail_onsets(notes.clone(), &pcm, &flag).unwrap();
    // 17,199 quiet samples fall just short of 0.8 s.
    assert_eq!(filtered, notes);
    pcm.resize(15_876 + 17_640, 0.);
    let filtered = suppress_quiet_tail_onsets(notes.clone(), &pcm, &flag).unwrap();
    assert_eq!(filtered, [notes[0], notes[1], notes[3]]);
    // At P90 zero, use the strongest block. Uniform scaling must not
    // suppress every attack in a quiet recording.
    pcm[14_112..15_876].fill(0.);
    pcm.resize(88_200, 0.);
    for level in [1., 0.000001] {
        let x = pcm.iter().map(|s| s * level).collect::<Vec<_>>();
        assert_eq!(
            suppress_quiet_tail_onsets(notes.clone(), &x, &flag).unwrap(),
            [notes[0], notes[3]]
        );
    }
    pcm.fill(0.);
    assert!(
        suppress_quiet_tail_onsets(notes, &pcm, &flag)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn invalid_shapes_cancellation_padding_and_note_cap() {
    let flag = AtomicBool::new(true);
    let (f, o) = fixture(50, &[(20, 36, 40, 0.7, 0.8)]);
    let x = vec![1.; frame_sample(20)];
    assert_eq!(
        decode(f.clone(), o.clone(), &x, &flag).unwrap_err(),
        CANCELLED
    );
    flag.store(false, Ordering::Release);
    assert!(decode(f.clone(), o.clone(), &x, &flag).unwrap().is_empty());
    assert!(decode(f.clone(), o.clone(), &[f32::NAN], &flag).is_err());
    assert!(decode(f.clone(), vec![], &x, &flag).is_err());
    let mut bad = o;
    bad[2][2] = f32::INFINITY;
    assert!(decode(f, bad, &x, &flag).is_err());
    let mut events = vec![(0, 30, 12); MAX_NOTES - 1];
    add(&mut events, 1, 12, 20).unwrap();
    assert_eq!(add(&mut events, 2, 22, 34).unwrap_err(), TOO_MANY);
    assert_eq!(events.len(), MAX_NOTES);
}

// Old production path: reuse the onset allocation as a full mutable
// copy, then seed the heap one column at a time. Only tests instantiate it.
fn dense_extract(
    frames: &[Row],
    mut onsets: Vec<Row>,
    peaks: &[u128],
    cancel: &AtomicBool,
    options: BasicPitch,
) -> Result<Vec<Event>, String> {
    onsets.copy_from_slice(frames);
    extract_events(&mut energy::DenseEnergy(onsets), peaks, cancel, options)
}

fn compare_dense(f: Vec<Row>, o: Vec<Row>, pcm: &[f32], options: BasicPitch) {
    let cancel = AtomicBool::new(false);
    let old = with_options_inner(f.clone(), o.clone(), pcm, &cancel, options, dense_extract);
    let new = with_options(f, o, pcm, &cancel, options);
    assert_eq!(new, old);
}

#[test]
fn masked_decoder_matches_dense_across_options_and_block_boundaries() {
    use crate::options::{Milliseconds, Probability};
    for seed in 0..16 {
        let n = 500 + seed * 31;
        let mut f = vec![[0.; 88]; n];
        let mut o = f.clone();
        // Include ties, the f32/f64 0.3 edge, silence, signed zero,
        // clipped final windows, sparse attacks and neighboring voices.
        let values = [0., 0.3, 0.5, 0.75, 0.9, 0.3f32.next_down(), -0., -0.1];
        for attack in 0..120 {
            let a = (seed * 37 + attack * 113) % (n - 50);
            let b = a + 4 + (attack * 23 % 46);
            let p = (seed * 11 + attack * 7) % 88;
            for row in &mut f[a..b] {
                row[p] = values[(attack + seed) % values.len()];
            }
            o[a][p] = values[(attack + 3) % values.len()];
            if attack % 5 == 0 && p < 87 {
                f[a..b].iter_mut().for_each(|row| row[p + 1] = 0.75);
                o[a][p + 1] = 0.75;
            }
        }
        let mut pcm = vec![0.25; frame_sample(n - seed % 7)];
        if seed % 2 == 0 {
            let tail = pcm.len() * 3 / 4;
            pcm[tail..].fill(0.);
        }
        for flags in 0..8 {
            let options = BasicPitch {
                infer_onsets: flags & 1 != 0,
                melodia: flags & 2 != 0,
                suppress_quiet_tail: flags & 4 != 0,
                onset: Probability::new(if seed % 2 == 0 { 0.5 } else { 0.3 }).unwrap(),
                frame: Probability::new(0.3).unwrap(),
                minimum_ms: Milliseconds::new(if seed % 2 == 0 { 80. } else { 20. }).unwrap(),
                midi_min: if seed % 3 == 0 { 30 } else { 21 },
                midi_max: if seed % 3 == 0 { 96 } else { 108 },
                ..BasicPitch::default()
            };
            compare_dense(f.clone(), o.clone(), &pcm, options);
        }
    }
}

#[test]
#[ignore = "paired release measurement on a maximum-duration activation timeline"]
fn measured_masked_energy_decoder() {
    use std::{hint::black_box, time::Instant};
    let n = crate::frames_for(MAX_SAMPLES);
    assert_eq!(n, 155845);
    let mut frames = vec![[0.; 88]; n];
    let mut peaks = vec![0u128; n];
    for (i, start) in (20..n - 120).step_by(79).enumerate() {
        for p in [i % 88, (i + 27) % 88, (i + 54) % 88] {
            let end = start + 12 + (i * 13 % 94);
            for row in &mut frames[start..end] {
                row[p] = if i % 11 == 0 { 0.3 } else { 0.75 };
            }
            if i % 3 == 0 {
                peaks[start] |= 1u128 << p;
            }
        }
    }
    let cancel = AtomicBool::new(false);
    let options = BasicPitch::default();
    let mut baseline_ms = Vec::new();
    let mut masked_ms = Vec::new();
    let mut expected = None;
    for pair in 0..5 {
        // Before the timer the old path already owns its onset buffer,
        // just as it did in the production decoder. Both paths consume
        // the same immutable activations and exact peak masks.
        let dense = || {
            let onsets = vec![[0.; 88]; n];
            let t = Instant::now();
            let events = dense_extract(&frames, onsets, &peaks, &cancel, options).unwrap();
            (black_box(events), t.elapsed().as_secs_f64() * 1000.)
        };
        let masked = || {
            let onsets = vec![[0.; 88]; n];
            let t = Instant::now();
            let events = masked_extract(&frames, onsets, &peaks, &cancel, options).unwrap();
            (black_box(events), t.elapsed().as_secs_f64() * 1000.)
        };
        let ((old, old_ms), (new, new_ms)) = if pair % 2 == 0 {
            let old = dense();
            let new = masked();
            (old, new)
        } else {
            let new = masked();
            let old = dense();
            (old, new)
        };
        assert_eq!(old, new);
        assert!(!new.is_empty());
        if let Some(count) = expected {
            assert_eq!(count, new.len());
        } else {
            expected = Some(new.len());
        }
        baseline_ms.push(old_ms);
        masked_ms.push(new_ms);
        println!("PN_MASKED_PAIR pair={pair} dense_ms={old_ms:.6} masked_ms={new_ms:.6}");
    }
    baseline_ms.sort_by(f64::total_cmp);
    masked_ms.sort_by(f64::total_cmp);
    println!(
        "PN_MASKED_ENERGY_RESULT pairs=5 rows={n} events={} dense_bytes={} masked_bytes={} dense_median_ms={:.6} masked_median_ms={:.6}",
        expected.unwrap(),
        n * size_of::<Row>(),
        n * size_of::<u128>(),
        baseline_ms[2],
        masked_ms[2],
    );
}
