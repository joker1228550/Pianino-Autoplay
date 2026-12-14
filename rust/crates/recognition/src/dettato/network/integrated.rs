//! Full synthetic graph (all operator types), including actual ModuleList
//! names, odd frame count, 96-to-88 lane crop and output head layout.
use super::*;
use std::fmt::Write;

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
    json: String,
    data: Vec<u8>,
}

impl Fixture {
    fn add(&mut self, name: &str, shape: &[usize], seed: usize, variance: bool) {
        if !self.json.is_empty() {
            self.json.push(',');
        }
        let start = self.data.len();
        for v in vals(shape.iter().product(), seed, variance) {
            self.data.extend(v.to_le_bytes());
        }
        write!(
            self.json,
            r#""{name}":{{"dtype":"F32","shape":{shape:?},"data_offsets":[{start},{}]}}"#,
            self.data.len()
        )
        .unwrap();
    }

    fn conv(&mut self, name: &str, shape: [usize; 4], seed: usize) {
        self.add(&format!("{name}.weight"), &shape, seed, false);
        self.add(&format!("{name}.bias"), &[shape[0]], seed + 1, false);
    }

    fn batch_norm(&mut self, name: &str, c: usize, seed: usize) {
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
        self.batch_norm(&format!("{name}.norm"), 4, seed + 3);
        self.conv(&format!("{name}.pw1"), [8, 4, 1, 1], seed + 7);
        self.conv(&format!("{name}.pw2"), [4, 8, 1, 1], seed + 9);
        self.add(&format!("{name}.gamma"), &[4], seed + 11, false);
    }

    fn linear(&mut self, name: &str, input: usize, output: usize, seed: usize) {
        self.add(&format!("{name}.weight"), &[output, input], seed, false);
        self.add(&format!("{name}.bias"), &[output], seed + 1, false);
    }

    fn layer_norm(&mut self, name: &str, seed: usize) {
        self.add(&format!("{name}.weight"), &[4], seed, false);
        self.add(&format!("{name}.bias"), &[4], seed + 1, false);
    }

    fn attention(&mut self, name: &str, pitch: bool, seed: usize) {
        self.layer_norm(&format!("{name}.ln"), seed);
        self.linear(&format!("{name}.qkv"), 4, 12, seed + 2);
        self.linear(&format!("{name}.out"), 4, 4, seed + 4);
        self.add(&format!("{name}.gamma"), &[4], seed + 6, false);
        if pitch {
            self.add(&format!("{name}.rel_bias"), &[2, 255], seed + 7, false);
        }
    }

    fn gru(&mut self, name: &str, seed: usize) {
        self.layer_norm(&format!("{name}.ln"), seed);
        for (j, suffix) in ["", "_reverse"].into_iter().enumerate() {
            for (i, (key, shape)) in [
                ("weight_ih_l0", vec![9, 4]),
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
                    false,
                );
            }
        }
        self.linear(&format!("{name}.out"), 6, 4, seed + 10);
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
    f.batch_norm("stem.inorm", 2, 2);
    f.conv("stem.c1", [3, 2, 3, 3], 6);
    f.batch_norm("stem.n1", 3, 8);
    f.conv("stem.c2", [3, 3, 3, 3], 12);
    f.batch_norm("stem.n2", 3, 14);
    f.conv("stem.down", [4, 3, 3, 3], 18);
    f.batch_norm("stem.n3", 4, 20);
    f.conv("down", [4, 1, 3, 1], 24);
    f.lane("layers.0", 30);
    f.attention("layers.1", true, 60);
    f.attention("layers.2", false, 70);
    f.gru("layers.3", 80);
    f.batch_norm("up_norm", 4, 42);
    f.lane("refine.0", 46);
    f.conv("head", [6, 4, 1, 1], 58);
    f.bytes()
}

fn close(actual: &[f32], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (&a, &b) in actual.iter().zip(expected) {
        assert!((f64::from(a) - b).abs() < 2e-5, "{a} != {b}");
    }
}

#[test]
fn full_lanenet_with_all_operator_types_matches_torch_cpu_at_selected_lanes() {
    // Independent local PyTorch CPU evaluation of the exact synthetic
    // weights and architecture, not an original trained-model claim.
    let stop = AtomicBool::new(false);
    let config = Config::from_json(br#"{"model":{"c":4,"mid":3,"depth":1,"exp":2,"kt":3,"dilations":[2],"attn_at":[1],"attn_axes":["pitch","time"],"attn_heads":2,"gru_at":[1],"gru_hidden":3,"refine":1,"pmix":[-1,1,2],"harmonics":[1,2],"extra_nffts":[]}}"#).unwrap();
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let net = Network::load(&config, &index, &stop).unwrap();
    let x = Grid::from_ctp(2, 5, 288, &vals(2880, 1, false), &stop).unwrap();
    let w = net.evaluate_features(x, &stop).unwrap();
    let x = Grid::from_ctp(2, 5, 288, &vals(2880, 1, false), &stop).unwrap();
    let (stem, frames) = net.stem_features(x, &stop).unwrap();
    assert!(
        stem.values()
            .iter()
            .zip(w.stem.values())
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    let skip = stem.into_crop_pitch(net.lanes, &stop).unwrap();
    let (hidden, probabilities) = net.finish_window(skip, frames, true, &stop).unwrap();
    assert_eq!(hidden.shape(), w.hidden.shape());
    assert!(
        hidden
            .values()
            .iter()
            .zip(w.hidden.values())
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    assert!(
        probabilities
            .iter()
            .flatten()
            .flatten()
            .zip(w.probabilities.iter().flatten().flatten())
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    assert_eq!(w.stem.shape(), [4, 3, 96]);
    assert_eq!(w.hidden.shape(), [4, 3, 88]);
    assert_eq!(w.probabilities.len(), 3);
    for (t, p, expected) in [
        (0, 0, [-0.4713304, 0.0397755, 0.4228721, -0.1077587]),
        (1, 47, [-0.4663139, 0.0375509, 0.3814994, -0.1170184]),
        (2, 95, [-0.4810215, 0.0123263, 0.4126498, -0.1018572]),
    ] {
        close(w.stem.row(t, p), &expected);
    }
    for (t, p, expected) in [
        (0, 0, [0.1193776, -0.1254150, 0.5263808, -0.2635376]),
        (1, 47, [0.1045952, -0.1255348, 0.5134484, -0.2633016]),
        (2, 87, [0.0323228, -0.1381473, 0.5011500, -0.2962727]),
    ] {
        close(w.hidden.row(t, p), &expected);
    }
    for (t, p, expected) in [
        (
            0,
            0,
            [
                0.4143160, 0.6639986, 0.3885528, 0.4719789, 0.4632202, 0.4453567,
            ],
        ),
        (
            1,
            47,
            [
                0.4165820, 0.6618162, 0.3887207, 0.4747351, 0.4612213, 0.4459573,
            ],
        ),
        (
            2,
            87,
            [
                0.4217152, 0.6573334, 0.3840761, 0.4820260, 0.4582829, 0.4431289,
            ],
        ),
    ] {
        let actual: [f32; 6] = std::array::from_fn(|head| w.probabilities[t][head][p]);
        close(&actual, &expected);
    }
    assert!(net.window(&[0.; 16], &stop).is_err());
}

#[test]
fn consuming_pitch_crop_matches_copy_without_new_allocation() {
    let stop = AtomicBool::new(false);
    for (t, p, wanted) in [(1, 1, 1), (3, 96, 88), (5, 19, 7), (7, 4, 1)] {
        let mut grid = Grid::from_ctp(4, t, p, &vals(4 * t * p, 9, false), &stop).unwrap();
        for v in grid.data.iter_mut().step_by(13) {
            *v = -0.;
        }
        let expected = grid.crop_pitch(wanted, &stop).unwrap();
        let allocation = grid.data.as_ptr();
        let compact = grid.into_crop_pitch(wanted, &stop).unwrap();
        assert_eq!(allocation, compact.data.as_ptr());
        assert_eq!(compact.shape(), expected.shape());
        assert!(
            compact
                .values()
                .iter()
                .zip(expected.values())
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
}
