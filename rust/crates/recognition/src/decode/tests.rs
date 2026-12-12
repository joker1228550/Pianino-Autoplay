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
