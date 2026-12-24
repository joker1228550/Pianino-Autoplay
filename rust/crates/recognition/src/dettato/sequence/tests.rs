use super::*;
use std::{fmt::Write, sync::atomic::Ordering};

fn vals(n: usize, seed: usize) -> Vec<f32> {
    (0..n)
        .map(|i| ((i * 7 + seed * 3) % 17) as f32 / 16. - 0.5)
        .collect()
}

#[derive(Default)]
struct Fixture {
    json: String,
    data: Vec<u8>,
}

impl Fixture {
    fn add(&mut self, name: &str, shape: &[usize], seed: usize) {
        if !self.json.is_empty() {
            self.json.push(',');
        }
        let start = self.data.len();
        for v in vals(shape.iter().product(), seed) {
            self.data.extend(v.to_le_bytes());
        }
        write!(
            self.json,
            r#""{name}":{{"dtype":"F32","shape":{shape:?},"data_offsets":[{start},{}]}}"#,
            self.data.len()
        )
        .unwrap();
    }

    fn norm(&mut self, name: &str, c: usize, seed: usize) {
        self.add(&format!("{name}.weight"), &[c], seed);
        self.add(&format!("{name}.bias"), &[c], seed + 1);
    }

    fn linear(&mut self, name: &str, input: usize, output: usize, seed: usize) {
        self.add(&format!("{name}.weight"), &[output, input], seed);
        self.add(&format!("{name}.bias"), &[output], seed + 1);
    }

    fn attention(&mut self, name: &str, pitch: bool, seed: usize) {
        self.norm(&format!("{name}.ln"), 6, seed);
        self.linear(&format!("{name}.qkv"), 6, 18, seed + 2);
        self.linear(&format!("{name}.out"), 6, 6, seed + 4);
        self.add(&format!("{name}.gamma"), &[6], seed + 6);
        if pitch {
            self.add(&format!("{name}.rel_bias"), &[2, 255], seed + 7);
        }
    }

    fn gru(&mut self, name: &str, seed: usize) {
        self.norm(&format!("{name}.ln"), 6, seed);
        for (j, suffix) in ["", "_reverse"].into_iter().enumerate() {
            for (i, (key, shape)) in [
                ("weight_ih_l0", vec![9, 6]),
                ("weight_hh_l0", vec![9, 3]),
                ("bias_ih_l0", vec![9]),
                ("bias_hh_l0", vec![9]),
            ]
            .into_iter()
            .enumerate()
            {
                self.add(
                    &format!("{name}.gru.{key}{suffix}"),
                    &shape,
                    seed + 2 + 4 * j + i,
                );
            }
        }
        self.linear(&format!("{name}.out"), 6, 6, seed + 10);
    }

    fn bytes(self) -> Vec<u8> {
        let header = format!("{{{}}}", self.json);
        let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
        bytes.extend(header.as_bytes());
        bytes.extend(self.data);
        bytes
    }
}

fn fixture() -> Vec<u8> {
    let mut f = Fixture::default();
    f.attention("pitch", true, 10);
    f.attention("time", false, 20);
    f.gru("gru", 30);
    f.bytes()
}

fn input(stop: &AtomicBool) -> Grid {
    Grid::from_ctp(6, 3, 2, &vals(36, 1), stop).unwrap()
}

fn compare(x: &Grid, reference: &[f64]) {
    assert_eq!(x.shape(), [6, 3, 2]);
    assert_eq!(x.values().len(), reference.len());
    for (i, (&a, &b)) in x.values().iter().zip(reference).enumerate() {
        assert!((f64::from(a) - b).abs() < 2e-6, "index {i}: {a} != {b}");
    }
}

#[test]
fn both_attention_axes_and_bidirectional_gru_match_independent_torch_cpu() {
    // Independently executed torch.nn.functional.layer_norm/linear/
    // scaled_dot_product_attention and torch.nn.GRU, using deterministic
    // F32 weights. Odd head width 3 exercises the unrotated tail.
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let pitch = Attention::load(&index, "pitch", 6, 2, Axis::Pitch, &stop).unwrap();
    let time = Attention::load(&index, "time", 6, 2, Axis::Time, &stop).unwrap();
    let gru = LaneGru::load(&index, "gru", 6, 3, &stop).unwrap();
    compare(
        &pitch.apply(input(&stop), &stop).unwrap(),
        &[
            -0.3061610, 0.2765023, -0.4037327, -0.0415049, -0.4375000, 0.1545663, 0.1592973,
            -0.3408289, 0.0468460, -0.6760126, 0.0000000, 0.5994732, -0.4074426, 0.1547778,
            0.5137355, -0.2239995, 0.4375000, -0.0394347, 0.0354831, 0.6262391, -0.1072123,
            0.2353535, -0.1875000, 0.3793375, 0.4400090, -0.0514224, 0.3135510, -0.4069481,
            0.2500000, -0.2289433, -0.1978880, 0.4007783, -0.3160852, 0.0520494, -0.3750000,
            0.1912878,
        ],
    );
    compare(
        &time.apply(input(&stop), &stop).unwrap(),
        &[
            -0.3202963, 0.1254536, -0.3629876, 0.1228495, -0.4705583, 0.0370821, 0.1123716,
            -0.5076878, 0.0764335, -0.4930748, -0.0121595, 0.4806048, -0.5082736, -0.0653801,
            0.5123115, -0.0625130, 0.4052978, -0.1495305, -0.0766096, 0.3683188, -0.1101397,
            0.3800527, -0.2029331, 0.2916097, 0.3653311, -0.2559016, 0.3256055, -0.2483250,
            0.2180558, -0.3364756, -0.2614766, 0.1866106, -0.2991906, 0.1896152, -0.3905103,
            0.1033442,
        ],
    );
    compare(
        &gru.apply(input(&stop), &stop).unwrap(),
        &[
            -0.2733366, 0.1014842, -0.5303425, -0.1555217, 0.7272756, -0.4125276, 0.1712337,
            -0.5561764, -0.0488203, -0.7762304, 1.0015802, 0.0662157, -0.6036799, 0.0654990,
            0.1999355, -0.1933856, 1.3384066, -0.4522702, -0.0511121, 0.3252296, -0.3127191,
            0.0636226, 1.0043584, -0.1979843, 0.1774213, -0.0994075, -0.0838150, -0.3606438,
            1.0247054, -0.6218801, -0.3460661, 0.2398338, -0.6362740, -0.0503741, 0.7337915,
            -0.3405819,
        ],
    );
    let x = pitch.apply(input(&stop), &stop).unwrap();
    let x = time.apply(x, &stop).unwrap();
    let x = gru.apply(x, &stop).unwrap();
    compare(
        &x,
        &[
            -0.2811006, 0.1247568, -0.5475312, -0.3040461, 0.6951460, -0.3298283, 0.1864863,
            -0.5336993, -0.0527792, -0.9325540, 0.9991865, 0.1552326, -0.5197605, 0.1454200,
            0.2276718, -0.3472062, 1.3303192, -0.3899071, 0.0299164, 0.4355958, -0.2788976,
            -0.0603210, 1.0101526, -0.1466670, 0.2386931, -0.0449473, -0.0642872, -0.5171934,
            1.0276612, -0.5708592, -0.3082437, 0.3131267, -0.6246936, -0.1762751, 0.7353666,
            -0.2945520,
        ],
    );
}

#[test]
fn bad_heads_missing_weights_shape_and_cancel_are_refused() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    assert!(Attention::load(&index, "pitch", 6, 0, Axis::Pitch, &stop).is_err());
    assert!(Attention::load(&index, "pitch", 6, 4, Axis::Pitch, &stop).is_err());
    assert!(Attention::load(&index, "time", 6, 2, Axis::Pitch, &stop).is_err());
    assert!(LaneGru::load(&index, "gru", 6, 4, &stop).is_err());
    let pitch = Attention::load(&index, "pitch", 6, 2, Axis::Pitch, &stop).unwrap();
    let gru = LaneGru::load(&index, "gru", 6, 3, &stop).unwrap();
    assert!(
        pitch
            .apply(Grid::from_ctp(6, 1, 129, &[0.; 774], &stop).unwrap(), &stop)
            .is_err()
    );
    let x = input(&stop);
    stop.store(true, Ordering::Release);
    assert_eq!(gru.apply(x, &stop).unwrap_err(), crate::CANCELLED);
}

#[test]
fn independent_attention_axes_and_gru_are_bit_exact_across_worker_counts() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let pitch = Attention::load(&index, "pitch", 6, 2, Axis::Pitch, &stop).unwrap();
    let time = Attention::load(&index, "time", 6, 2, Axis::Time, &stop).unwrap();
    let gru = LaneGru::load(&index, "gru", 6, 3, &stop).unwrap();
    let input = || Grid::from_ctp(6, 7, 5, &vals(6 * 7 * 5, 4), &stop).unwrap();
    let run = |workers| {
        let x = pitch.apply_workers(input(), workers, &stop).unwrap();
        let x = time.apply_workers(x, workers, &stop).unwrap();
        gru.apply_workers(x, workers, &stop).unwrap()
    };
    let one = run(1);
    for workers in [2, 3, 4] {
        let many = run(workers);
        assert_eq!(one.shape(), many.shape());
        assert!(
            one.values()
                .iter()
                .zip(many.values())
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
    let x = input();
    stop.store(true, Ordering::Release);
    assert_eq!(
        gru.apply_workers(x, 3, &stop).unwrap_err(),
        crate::CANCELLED
    );
}

#[test]
fn bounded_attention_panels_match_full_scratch_for_both_axes_and_tails() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let pitch = Attention::load(&index, "pitch", 6, 2, Axis::Pitch, &stop).unwrap();
    let time = Attention::load(&index, "time", 6, 2, Axis::Time, &stop).unwrap();
    for (frames, lanes) in [(1, 1), (3, 2), (7, 19), (33, 35), (65, 7)] {
        let input = || {
            let mut data = vals(6 * frames * lanes, 14);
            for v in data.iter_mut().step_by(11) {
                *v = -0.;
            }
            Grid::from_ctp(6, frames, lanes, &data, &stop).unwrap()
        };
        for model in [&pitch, &time] {
            let full = model.apply_workers_panel(input(), 1, false, &stop).unwrap();
            for workers in [1, 2, 4] {
                let panel = model
                    .apply_workers_panel(input(), workers, true, &stop)
                    .unwrap();
                assert_eq!(full.shape(), panel.shape());
                assert!(
                    full.values()
                        .iter()
                        .zip(panel.values())
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
            }
        }
    }
    let x = input(&stop);
    stop.store(true, Ordering::Release);
    assert_eq!(
        time.apply_workers_panel(x, 2, true, &stop).unwrap_err(),
        crate::CANCELLED
    );
}

#[test]
fn packed_attention_keys_and_cached_rotations_match_scalar_bits() {
    let stop = AtomicBool::new(false);
    for (n, c, heads) in [(1, 2, 2), (7, 6, 2), (19, 24, 3), (33, 46, 2)] {
        let d = c / heads;
        let qkv = vals(n * 3 * c, 17);
        let mut keys = vec![0.; n * c];
        pack_keys(&qkv, &mut keys, n, c, heads, &stop).unwrap();
        let rope = RopeTable::new(n, d, &stop).unwrap();
        let mut scores = vec![0.; n];
        for i in 0..n {
            for h in 0..heads {
                let q = &qkv[i * 3 * c + h * d..i * 3 * c + (h + 1) * d];
                key_scores(q, &keys[h * n * d..(h + 1) * n * d], &mut scores, &stop).unwrap();
                for (j, &score) in scores.iter().enumerate() {
                    let start = j * 3 * c + c + h * d;
                    let expected = q
                        .iter()
                        .zip(&qkv[start..start + d])
                        .map(|(&a, &b)| a * b)
                        .sum::<f32>();
                    assert_eq!(expected.to_bits(), score.to_bits());
                }
                let mut a = q.to_vec();
                let mut b = a.clone();
                rope_position(&mut a, i as f32);
                rope.apply(&mut b, i);
                assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()));
            }
        }
    }
    stop.store(true, Ordering::Release);
    assert_eq!(
        key_scores(&[1.], &[1.], &mut [0.], &stop).unwrap_err(),
        crate::CANCELLED
    );
}

#[test]
fn recurrent_panels_are_bit_exact_for_partial_tiles_and_reverse_direction() {
    let stop = AtomicBool::new(false);
    let c = 17;
    let h = 16;
    let linear = |input, output, seed| Linear {
        input,
        output,
        weights: packed::pack(vals(input * output, seed), output, input, 1, 1, &stop).unwrap(),
        bias: vals(output, seed + 1),
    };
    let direction = Direction {
        input: linear(c, 3 * h, 21),
        hidden: linear(h, 3 * h, 43),
    };
    for len in [1, 31, 32, 35, 65] {
        for lanes in 1..=GRU_BATCH {
            let input = vals(len * lanes * c, len + lanes);
            let mut got = vec![-1.; len * lanes * 2 * h];
            let mut expected = got.clone();
            for reverse in [false, true] {
                for lane in 0..lanes {
                    let x = (0..len)
                        .flat_map(|t| {
                            let at = (t * lanes + lane) * c;
                            input[at..at + c].iter().copied()
                        })
                        .collect::<Vec<_>>();
                    let mut joined = vec![-1.; len * 2 * h];
                    direction.run(&x, &mut joined, reverse, &stop).unwrap();
                    let half = if reverse { h } else { 0 };
                    for t in 0..len {
                        let src = t * 2 * h + half;
                        let at = (t * lanes + lane) * 2 * h + half;
                        expected[at..at + h].copy_from_slice(&joined[src..src + h]);
                    }
                }
                direction
                    .run_group(&input, &mut got, lanes, reverse, &stop)
                    .unwrap();
                assert!(
                    got.iter()
                        .zip(&expected)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
            }
        }
    }
    assert!(
        direction
            .run_group(&[0.; 17], &mut [0.; 32], 0, false, &stop)
            .is_err()
    );
    assert!(
        direction
            .run_group(&[0.; 17], &mut [0.; 32], 4, false, &stop)
            .is_err()
    );
    stop.store(true, Ordering::Release);
    assert_eq!(
        direction
            .run_group(&[], &mut [], 4, false, &stop)
            .unwrap_err(),
        crate::CANCELLED
    );
}

#[test]
fn full_lane_residual_matches_single_lane_with_worker_and_group_tails() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let gru = LaneGru::load(&index, "gru", 6, 3, &stop).unwrap();
    let input = || Grid::from_ctp(6, 35, 19, &vals(6 * 35 * 19, 5), &stop).unwrap();
    let expected = gru.apply_workers_batched(input(), 1, 1, &stop).unwrap();
    for workers in [1, 2, 3, 4] {
        let result = gru
            .apply_workers_batched(input(), workers, 4, &stop)
            .unwrap();
        assert!(
            result
                .values()
                .iter()
                .zip(expected.values())
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
}

#[test]
fn note_token_panels_match_scalar_for_fractional_repeated_positions_and_tails() {
    let stop = AtomicBool::new(false);
    let (c, ff) = (24, 37);
    let mut f = Fixture::default();
    f.norm("notes.ln1", c, 7);
    f.linear("notes.qkv", c, 3 * c, 9);
    f.linear("notes.o", c, c, 11);
    f.norm("notes.ln2", c, 13);
    f.linear("notes.ff.0", c, ff, 15);
    f.linear("notes.ff.2", ff, c, 17);
    let bytes = f.bytes();
    let index = Index::parse(&bytes, &stop).unwrap();
    let block = NoteBlock::load(&index, "notes", c, 3, ff, &stop).unwrap();
    for n in [1, 3, 4, 7, 16, 17, 33, 65] {
        let mut scalar = vals(n * c, 19);
        for v in scalar.iter_mut().step_by(11) {
            *v = -0.;
        }
        let pos = (0..n)
            .map(|i| (i / 2) as f32 * 0.375 - 0.25)
            .collect::<Vec<_>>();
        let mut panel = scalar.clone();
        block.apply_mode(&mut scalar, &pos, false, &stop).unwrap();
        block.apply_mode(&mut panel, &pos, true, &stop).unwrap();
        assert!(
            scalar
                .iter()
                .zip(&panel)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "token count {n}"
        );
    }
    assert!(
        block
            .apply_mode(&mut [0.; 24], &[f32::NAN], true, &stop)
            .is_err()
    );
    stop.store(true, Ordering::Release);
    assert_eq!(
        block
            .apply_mode(&mut [0.; 24], &[0.], true, &stop)
            .unwrap_err(),
        crate::CANCELLED
    );
}

fn content_reference(
    model: &ContentAttention,
    x: &[f32],
    stop: &AtomicBool,
) -> Result<Vec<f32>, String> {
    check(stop)?;
    if x.len() % model.width != 0 {
        return Err(INVALID.into());
    }
    let n = x.len() / model.width;
    if !(1..=1250).contains(&n) {
        return Err(INVALID.into());
    }
    let c = model.inner;
    let d = c / model.heads;
    let scale = (d as f32).sqrt().recip();
    let mut qkv = vec![0.; n * 3 * c];
    for (row, dst) in x.chunks_exact(model.width).zip(qkv.chunks_exact_mut(3 * c)) {
        model.qkv.apply(row, dst, stop)?;
    }
    let mut output = vec![0.; x.len()];
    let mut joined = vec![0.; c];
    let mut scores = vec![0.; n];
    for (i, dst) in output.chunks_exact_mut(model.width).enumerate() {
        check(stop)?;
        for h in 0..model.heads {
            let k = h * d;
            let query = &qkv[i * 3 * c + k..i * 3 * c + k + d];
            let mut max = f32::NEG_INFINITY;
            for (j, score) in scores.iter_mut().enumerate() {
                if j % 128 == 0 {
                    check(stop)?;
                }
                let start = j * 3 * c + c + k;
                *score = query
                    .iter()
                    .zip(&qkv[start..start + d])
                    .map(|(&a, &b)| a * b)
                    .sum::<f32>()
                    * scale;
                if !score.is_finite() {
                    return Err(INVALID.into());
                }
                max = max.max(*score);
            }
            let mut total = 0.;
            for s in &mut scores {
                *s = (*s - max).exp();
                total += *s;
            }
            let out = &mut joined[k..k + d];
            out.fill(0.);
            for (j, &s) in scores.iter().enumerate() {
                if j % 128 == 0 {
                    check(stop)?;
                }
                let start = j * 3 * c + 2 * c + k;
                for (a, &b) in out.iter_mut().zip(&qkv[start..start + d]) {
                    *a += (s / total) * b;
                }
            }
        }
        model.output.apply(&joined, dst, stop)?;
    }
    Ok(output)
}

fn content_fixture(
    width: usize,
    inner: usize,
    heads: usize,
    stop: &AtomicBool,
) -> ContentAttention {
    let mut f = Fixture::default();
    f.linear("content.qkv", width, 3 * inner, 61);
    f.linear("content.o", inner, width, 77);
    let bytes = f.bytes();
    let index = Index::parse(&bytes, stop).unwrap();
    ContentAttention::load(&index, "content", (width, inner, heads), "o", stop).unwrap()
}

#[test]
fn content_attention_complete_rows_match_original_bits_and_cancel() {
    let stop = AtomicBool::new(false);
    for (width, inner, heads, rows) in [
        (6, 6, 2, 1),
        (17, 18, 3, 7),
        (24, 24, 4, 33),
        (33, 46, 2, 129),
    ] {
        let model = content_fixture(width, inner, heads, &stop);
        let mut input = vals(rows * width, 19);
        for value in input.iter_mut().step_by(11) {
            *value = -0.;
        }
        let reference = content_reference(&model, &input, &stop).unwrap();
        for workers in 1..=4 {
            let other = model.apply_workers(&input, workers, &stop).unwrap();
            assert_eq!(reference.len(), other.len());
            assert!(
                reference
                    .iter()
                    .zip(&other)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
        assert!(model.apply_workers(&[], 4, &stop).is_err());
        assert!(model.apply_workers(&[f32::NAN; 1], 4, &stop).is_err());
    }
    let model = content_fixture(6, 6, 2, &stop);
    assert!(model.apply_workers(&[f32::NAN; 6], 2, &stop).is_err());
    stop.store(true, Ordering::Release);
    assert_eq!(
        model.apply_workers(&[0.; 6], 4, &stop).unwrap_err(),
        crate::CANCELLED
    );
}

#[test]
#[ignore = "explicit paired content attention component measurement"]
fn measured_exact_content_attention_rows() {
    use std::{hint::black_box, time::Instant};

    let stop = AtomicBool::new(false);
    let model = content_fixture(96, 96, 4, &stop);
    for rows in [128, 512, 1250] {
        let input = vals(rows * 96, rows);
        let expected = content_reference(&model, &input, &stop).unwrap();
        let workers = parallel::worker_cap();
        for trial in 0..3 {
            let measure = |count| {
                let start = Instant::now();
                let actual = model
                    .apply_workers(black_box(&input), count, &stop)
                    .unwrap();
                let ns = start.elapsed().as_nanos();
                assert!(
                    actual
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
                ns
            };
            let (serial, many) = if trial % 2 == 0 {
                (measure(1), measure(workers))
            } else {
                let many = measure(workers);
                (measure(1), many)
            };
            println!(
                "PN_CONTENT_ATTENTION rows={rows} trial={trial} workers={workers} serial_ns={serial} parallel_ns={many} exact=true"
            );
        }
    }
}
