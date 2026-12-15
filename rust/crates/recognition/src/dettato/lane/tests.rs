use super::*;
use std::{fmt::Write, sync::atomic::Ordering};

fn vals(n: usize, seed: usize, variance: bool) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let v = ((i * 7 + seed * 3) % 17) as f32 / 16. - 0.5;
            if variance { 1. + v.abs() } else { v }
        })
        .collect()
}

#[derive(Default)]
struct Fixture {
    header: String,
    bytes: Vec<u8>,
}

impl Fixture {
    fn add(&mut self, name: &str, shape: &[usize], seed: usize, variance: bool) {
        let start = self.bytes.len();
        for v in vals(shape.iter().product(), seed, variance) {
            self.bytes.extend(v.to_le_bytes());
        }
        if !self.header.is_empty() {
            self.header.push(',');
        }
        write!(
            self.header,
            r#""{name}":{{"dtype":"F32","shape":{shape:?},"data_offsets":[{start},{}]}}"#,
            self.bytes.len()
        )
        .unwrap();
    }

    fn conv(&mut self, name: &str, shape: [usize; 4], seed: usize) {
        self.add(&format!("{name}.weight"), &shape, seed, false);
        self.add(&format!("{name}.bias"), &[shape[0]], seed + 1, false);
    }

    fn norm(&mut self, name: &str, c: usize, seed: usize) {
        for (i, key) in ["running_mean", "running_var", "weight", "bias"]
            .iter()
            .enumerate()
        {
            self.add(&format!("{name}.{key}"), &[c], seed + i, i == 1);
        }
    }

    fn lane(&mut self, name: &str, seed: usize) {
        self.conv(&format!("{name}.dw_t"), [4, 1, 3, 1], seed);
        self.add(&format!("{name}.pmix.taps"), &[4, 3], seed + 2, false);
        self.norm(&format!("{name}.norm"), 4, seed + 3);
        self.conv(&format!("{name}.pw1"), [8, 4, 1, 1], seed + 7);
        self.conv(&format!("{name}.pw2"), [4, 8, 1, 1], seed + 9);
        self.add(&format!("{name}.gamma"), &[4], seed + 11, false);
    }

    fn grouper_lane(&mut self, name: &str, seed: usize) {
        self.conv(&format!("{name}.dw_t"), [4, 1, 3, 1], seed);
        self.add(&format!("{name}.pm.taps"), &[4, 3], seed + 2, false);
        self.add(&format!("{name}.norm.w"), &[4], seed + 3, false);
        self.add(&format!("{name}.norm.b"), &[4], seed + 4, false);
        self.conv(&format!("{name}.pw1"), [8, 4, 1, 1], seed + 7);
        self.conv(&format!("{name}.pw2"), [4, 8, 1, 1], seed + 9);
        self.add(&format!("{name}.gamma"), &[4], seed + 11, false);
    }

    fn finish(self) -> Vec<u8> {
        let json = format!("{{{}}}", self.header);
        let mut bytes = (json.len() as u64).to_le_bytes().to_vec();
        bytes.extend(json.bytes());
        bytes.extend(self.bytes);
        bytes
    }
}

fn fixture() -> Vec<u8> {
    let mut f = Fixture::default();
    f.norm("stem.inorm", 2, 2);
    f.conv("stem.c1", [3, 2, 3, 3], 6);
    f.norm("stem.n1", 3, 8);
    f.conv("stem.c2", [3, 3, 3, 3], 12);
    f.norm("stem.n2", 3, 14);
    f.conv("stem.down", [4, 3, 3, 3], 18);
    f.norm("stem.n3", 4, 20);
    f.conv("down", [4, 1, 3, 1], 24);
    f.lane("layers.0", 30);
    f.norm("up_norm", 4, 42);
    f.lane("refine.0", 46);
    f.grouper_lane("grouper.0", 70);
    f.conv("head", [6, 4, 1, 1], 58);
    f.finish()
}

fn cfg() -> BlockConfig {
    BlockConfig {
        channels: 4,
        kernel: 3,
        dilation: 2,
        expansion: 2,
        offsets: vec![-1, 1, 2],
    }
}

fn compare(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len());
    for (i, (&a, &b)) in actual.iter().zip(expected).enumerate() {
        assert!((a - b).abs() < 2e-5, "index {i}: {a} != {b}");
    }
}

#[test]
fn synthetic_safetensors_stem_lane_temporal_refine_head_match_torch_cpu() {
    // Reference independently executed on PyTorch CPU with synthetic
    // deterministic tensors: conv2d, batch_norm, GELU, sparse pitch
    // mixing, repeat_interleave and sigmoid. Not trained-model parity.
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let x = Grid::from_ctp(2, 5, 9, &vals(90, 1, false), &stop).unwrap();
    let stem = Stem::load(&index, 2, 3, 4, 2, &stop).unwrap();
    let x = stem.apply(x, &stop).unwrap();
    assert_eq!(x.shape(), [4, 3, 3]);
    compare(
        x.values(),
        &[
            -0.470984, 0.039756, 0.422724, -0.106770, -0.478361, 0.042899, 0.369756, -0.094680,
            -0.477488, 0.042101, 0.369992, -0.094914, -0.479544, 0.045868, 0.413161, -0.102941,
            -0.465428, 0.036854, 0.381576, -0.117503, -0.466112, 0.037052, 0.380180, -0.113277,
            -0.538178, 0.039313, 0.419889, -0.110190, -0.483537, 0.012974, 0.412411, -0.100832,
            -0.479882, 0.012846, 0.412806, -0.102216,
        ],
    );
    let bridge = Temporal::load(&index, 4, &stop).unwrap();
    let low = bridge.down(&x, &stop).unwrap();
    let block = LaneBlock::load(&index, "layers.0", &cfg(), &stop).unwrap();
    let low = block.apply(low, &stop).unwrap();
    assert_eq!(low.shape(), [4, 2, 3]);
    compare(
        low.values(),
        &[
            0.173797, 0.348036, -0.628356, 0.168677, 0.167761, 0.351380, -0.614544, 0.162615,
            0.169017, 0.351067, -0.616641, 0.163965, 0.070451, 0.356124, -0.548117, 0.149803,
            0.079211, 0.345049, -0.558507, 0.141353, 0.080765, 0.345017, -0.560806, 0.143639,
        ],
    );
    let restored = bridge.restore(&low, x, &stop).unwrap();
    let refine = LaneBlock::load(&index, "refine.0", &cfg(), &stop).unwrap();
    let hidden = refine.apply(restored, &stop).unwrap();
    assert_eq!(hidden.shape(), [4, 3, 3]);
    let head = Head::load(&index, 4, &stop).unwrap();
    let probabilities = head.probabilities(&hidden, &stop).unwrap();
    assert_eq!(probabilities.shape(), [6, 3, 3]);
    compare(
        probabilities.values(),
        &[
            0.423595, 0.656441, 0.394245, 0.482197, 0.455559, 0.451971, 0.424482, 0.655801,
            0.393785, 0.483383, 0.455131, 0.451770, 0.424804, 0.655592, 0.393692, 0.483796,
            0.454987, 0.451757, 0.424732, 0.655867, 0.393925, 0.483659, 0.455226, 0.451936,
            0.425284, 0.654812, 0.394699, 0.484175, 0.454019, 0.452690, 0.425260, 0.654932,
            0.394452, 0.484197, 0.454197, 0.452480, 0.427402, 0.650327, 0.393688, 0.486982,
            0.449758, 0.452281, 0.427462, 0.651251, 0.394991, 0.486783, 0.450506, 0.453374,
            0.427013, 0.651544, 0.394929, 0.486246, 0.450748, 0.453232,
        ],
    );
    let cropped = hidden.crop_pitch(2, &stop).unwrap();
    assert_eq!(cropped.shape(), [4, 3, 2]);
    assert_eq!(&cropped.values()[8..16], &hidden.values()[12..20]);
}

#[test]
fn rejects_wrong_weights_geometry_nonfinite_and_cancel() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    assert!(Stem::load(&index, 3, 3, 4, 2, &stop).is_err());
    assert!(Stem::load(&index, 2, 3, 4, 3, &stop).is_err());
    let mut bad = cfg();
    bad.dilation = 0;
    assert!(LaneBlock::load(&index, "layers.0", &bad, &stop).is_err());
    assert!(LaneBlock::load(&index, "layers.1", &cfg(), &stop).is_err());
    assert!(Grid::from_ctp(2, 5, 9, &[0.], &stop).is_err());
    assert!(Grid::from_ctp(1, 1, 1, &[f32::NAN], &stop).is_err());
    let x = Grid::from_ctp(4, 1, 3, &[0.; 12], &stop).unwrap();
    assert!(x.crop_pitch(4, &stop).is_err());
    let bridge = Temporal::load(&index, 4, &stop).unwrap();
    let bad_skip = Grid::from_ctp(4, 3, 3, &[0.; 36], &stop).unwrap();
    assert!(bridge.restore(&x, bad_skip, &stop).is_err());
    let head = Head::load(&index, 4, &stop).unwrap();
    stop.store(true, Ordering::Release);
    assert_eq!(head.probabilities(&x, &stop).unwrap_err(), crate::CANCELLED);
}

#[test]
fn streamed_lane_projection_preserves_full_grid_bits_and_worker_independence() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let block = LaneBlock::load(&index, "layers.0", &cfg(), &stop).unwrap();
    for (t, p) in [(1, 1), (5, 13), (9, 19), (17, 19)] {
        let input = || Grid::from_ctp(4, t, p, &vals(4 * t * p, 19, false), &stop).unwrap();
        let residual = Grid::from_ctp(4, t, p, &vals(4 * t * p, 3, false), &stop).unwrap();
        let mut full = block.pw1.apply(&input(), &stop).unwrap();
        full.activate(gelu, &stop).unwrap();
        let mut full = block.pw2.apply(&full, &stop).unwrap();
        for ((row, src), gamma) in full
            .data
            .chunks_exact_mut(4)
            .zip(residual.data.chunks_exact(4))
            .zip(std::iter::repeat(&block.gamma))
        {
            for ((v, &s), &g) in row.iter_mut().zip(src).zip(gamma) {
                *v = s + *v * g;
            }
        }
        for workers in [1, 2, 4] {
            let streamed = block
                .project(&residual, input(), 8, workers, &stop)
                .unwrap();
            assert_eq!(streamed.shape(), full.shape());
            assert!(
                streamed
                    .values()
                    .iter()
                    .zip(full.values())
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
        assert!(block.project(&residual, input(), 7, 1, &stop).is_err());
        let x = input();
        stop.store(true, Ordering::Release);
        assert_eq!(
            block.project(&residual, x, 8, 4, &stop).unwrap_err(),
            crate::CANCELLED
        );
        stop.store(false, Ordering::Release);
    }
}

#[test]
fn fused_lane_reuses_residual_with_bit_exact_batch_and_layer_norm() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let batch = LaneBlock::load(&index, "layers.0", &cfg(), &stop).unwrap();
    let layer = LaneBlock::load_grouper(&index, "grouper.0", &cfg(), &stop).unwrap();
    for block in [&batch, &layer] {
        for (frames, lanes) in [(1, 1), (2, 7), (5, 13), (9, 19), (17, 19)] {
            let input = || {
                let mut data = vals(4 * frames * lanes, 13, false);
                for v in data.iter_mut().step_by(11) {
                    *v = -0.;
                }
                Grid::from_ctp(4, frames, lanes, &data, &stop).unwrap()
            };
            let y = block.dw.apply(&input(), &stop).unwrap();
            let full = block
                .apply_full(input(), block.dw.apply(&input(), &stop).unwrap(), &stop)
                .unwrap();
            for workers in [1, 2, 4] {
                let fused = block.apply_fused(input(), &y, 8, workers, &stop).unwrap();
                for width in [32, 64, 128] {
                    for planned in [false, true] {
                        let variant = block
                            .apply_fused_mode(input(), &y, 8, workers, (planned, width), &stop)
                            .unwrap();
                        assert_eq!(variant.shape(), full.shape());
                        assert!(
                            fused
                                .values()
                                .iter()
                                .zip(variant.values())
                                .all(|(a, b)| a.to_bits() == b.to_bits())
                        );
                    }
                }
                assert_eq!(fused.shape(), full.shape());
                assert!(
                    fused
                        .values()
                        .iter()
                        .zip(full.values())
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
            }
            assert!(block.apply_fused(input(), &y, 7, 1, &stop).is_err());
            let x = input();
            stop.store(true, Ordering::Release);
            assert_eq!(
                block.apply_fused(x, &y, 8, 2, &stop).unwrap_err(),
                crate::CANCELLED
            );
            stop.store(false, Ordering::Release);
        }
    }
}

#[test]
fn planned_pitch_routes_keep_boundaries_duplicates_and_signed_zero() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let mut block = LaneBlock::load(&index, "layers.0", &cfg(), &stop).unwrap();
    block.offsets = vec![-287, -1, 0, 1, 1, 287];
    block.taps = vals(block.offsets.len() * 4, 9, false);
    for pitch in [1, 7, 88, 288] {
        let mut data = vals(4 * 3 * pitch, 7, false);
        for value in data.iter_mut().step_by(13) {
            *value = -0.;
        }
        let y = Grid::from_ctp(4, 3, pitch, &data, &stop).unwrap();
        let plan = block.pitch_mix_plan(pitch);
        for t in 0..3 {
            for (p, routes) in plan.iter().enumerate() {
                let mut original = [0.; 4];
                let mut planned = [0.; 4];
                block.mix_row(&y, t, p, &mut original);
                block.mix_row_planned(&y, t, p, &mut planned, routes);
                assert_eq!(original.map(f32::to_bits), planned.map(f32::to_bits));
            }
        }
    }
}

#[test]
fn stem_grid_lifetimes_preserve_exact_bits() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let stem = Stem::load(&index, 2, 3, 4, 2, &stop).unwrap();
    for (frames, bins) in [(1, 1), (2, 3), (5, 9), (17, 97), (33, 288)] {
        let mut input = vals(2 * frames * bins, 11, false);
        for v in input.iter_mut().step_by(7) {
            *v = -0.;
        }
        let grid = || Grid::from_ctp(2, frames, bins, &input, &stop).unwrap();
        let early = stem.apply_releasing(grid(), &stop).unwrap();
        let retained = stem.apply_retained(grid(), &stop).unwrap();
        assert_eq!(early.shape(), retained.shape());
        assert!(
            early
                .values()
                .iter()
                .zip(retained.values())
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
    let grid = Grid::from_ctp(2, 1, 1, &[0.; 2], &stop).unwrap();
    stop.store(true, Ordering::Release);
    assert!(stem.apply_releasing(grid, &stop).is_err());
}

#[test]
fn fused_breakdown_preserves_bits_and_worker_totals() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let block = LaneBlock::load(&index, "layers.0", &cfg(), &stop).unwrap();
    let input = || Grid::from_ctp(4, 17, 19, &vals(4 * 17 * 19, 13, false), &stop).unwrap();
    let y = block.dw.apply(&input(), &stop).unwrap();
    let baseline = block
        .apply_fused_profiled(input(), &y, 8, 1, (false, 64), None, &stop)
        .unwrap();
    let breakdown = LaneBreakdown::default();
    let profiled = block
        .apply_fused_profiled(input(), &y, 8, 4, (false, 64), Some(&breakdown), &stop)
        .unwrap();
    assert_eq!(profiled.shape(), baseline.shape());
    assert!(
        profiled
            .values()
            .iter()
            .zip(baseline.values())
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    let mut sum = [0; BREAKDOWN_NAMES.len()];
    assert_eq!(measure_part(false, &mut sum[0], || Ok(7)).unwrap(), 7);
    assert_eq!(sum, [0; BREAKDOWN_NAMES.len()]);
    breakdown.accumulate([10, 20, 30, 40, 50]).unwrap();
    assert!(
        breakdown
            .nanos
            .lock()
            .unwrap()
            .iter()
            .zip([10, 20, 30, 40, 50])
            .all(|(a, b)| *a >= b)
    );
    stop.store(true, Ordering::Release);
    assert_eq!(
        block
            .apply_fused_profiled(profiled, &y, 8, 4, (false, 64), Some(&breakdown), &stop)
            .unwrap_err(),
        crate::CANCELLED
    );
}
