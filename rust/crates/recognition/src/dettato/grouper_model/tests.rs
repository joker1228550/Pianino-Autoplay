use super::*;
use std::{fmt::Write, sync::atomic::Ordering};

// Small, deliberately constructed weights. Exact zero/bias and
// normalization invariants are analytically specified, not a claim
// of numerical parity with the original trained model.
#[derive(Default)]
struct Fixture {
    json: String,
    bytes: Vec<u8>,
}

impl Fixture {
    fn add(&mut self, name: &str, shape: &[usize], value: impl Fn(usize) -> f32) {
        if !self.json.is_empty() {
            self.json.push(',');
        }
        let start = self.bytes.len();
        for i in 0..shape.iter().product() {
            self.bytes.extend(value(i).to_le_bytes());
        }
        write!(
            self.json,
            r#""{name}":{{"dtype":"F32","shape":{shape:?},"data_offsets":[{start},{}]}}"#,
            self.bytes.len()
        )
        .unwrap();
    }

    fn linear(&mut self, name: &str, input: usize, output: usize) {
        self.add(&format!("{name}.weight"), &[output, input], |_| 0.);
        self.add(&format!("{name}.bias"), &[output], |_| 0.);
    }

    fn conv(&mut self, name: &str, shape: [usize; 4]) {
        self.add(&format!("{name}.weight"), &shape, |_| 0.);
        self.add(&format!("{name}.bias"), &[shape[0]], |_| 0.);
    }

    fn norm(&mut self, name: &str, d: usize, lane: bool) {
        let (w, b) = if lane { ("w", "b") } else { ("weight", "bias") };
        self.add(&format!("{name}.{w}"), &[d], |_| 1.);
        self.add(&format!("{name}.{b}"), &[d], |_| 0.);
    }

    fn mlp(&mut self, name: &str, input: usize, hidden: usize, output: usize) {
        self.linear(&format!("{name}.0"), input, hidden);
        self.linear(&format!("{name}.2"), hidden, output);
    }

    fn finish(self) -> Vec<u8> {
        let header = format!("{{{}}}", self.json);
        let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
        bytes.extend(header.bytes());
        bytes.extend(self.bytes);
        bytes
    }
}

fn config() -> Config {
    let names = instruments::TABLE.map(|t| format!("\"{}\"", t.0)).join(",");
    Config::from_json(
        format!(
            r#"{{"model":{{"d":4,"depth":1,"heads":2,"ff":8,"emb":2,"hd":3,"hd_sus":4,"lanes":4,"lane_depth":1,"lane_ts":8,"lane_attn":1,"lane_exp":2,"s15_hid":4}},"instruments":[{names}]}}"#
        )
        .as_bytes(),
    )
    .unwrap()
}

fn fixture() -> Vec<u8> {
    let mut f = Fixture::default();
    f.add("hd.prior", &[3], |_| 0.);
    f.mlp("hd.enc", 45, 160, 4);
    f.mlp("prof.net", 36, 64, 4);
    f.conv("lanes.stem", [4, 9, 8, 3]);
    f.conv("lanes.occ", [4, 4, 1, 1]);
    f.conv("lanes.blocks.0.dw_t", [4, 1, 7, 1]);
    f.add("lanes.blocks.0.pm.taps", &[4, 14], |_| 0.);
    f.norm("lanes.blocks.0.norm", 4, true);
    f.conv("lanes.blocks.0.pw1", [8, 4, 1, 1]);
    f.conv("lanes.blocks.0.pw2", [4, 8, 1, 1]);
    f.add("lanes.blocks.0.gamma", &[4], |_| 1.);
    f.norm("lanes.attn.0.ln", 4, false);
    f.linear("lanes.attn.0.qkv", 4, 12);
    f.linear("lanes.attn.0.out", 4, 4);
    f.add("lanes.attn.0.gamma", &[4], |_| 1.);
    f.add("lanes.attn.0.rel_bias", &[4, 191], |_| 0.);
    f.linear("lanes.read", 8, 4);
    f.norm("s15_ln", CHANNELS, false);
    f.mlp("s15_net", 3 * CHANNELS, 4, 4);
    f.add("pitch_emb.weight", &[128, 4], |i| {
        if i % 4 == 0 { 1. } else { 0. }
    });
    f.mlp("feat", 11, 64, 4);
    f.norm("ln_in", 4, false);
    f.norm("blocks.0.ln1", 4, false);
    f.linear("blocks.0.qkv", 4, 12);
    f.linear("blocks.0.o", 4, 4);
    f.norm("blocks.0.ln2", 4, false);
    f.mlp("blocks.0.ff", 4, 8, 4);
    f.norm("ln_out", 4, false);
    f.add("heads.inst.weight", &[COUNT, 4], |_| 0.);
    f.add(
        "heads.inst.bias",
        &[COUNT],
        |i| if i == 5 { 2. } else { 0. },
    );
    f.add("heads.emb.weight", &[2, 4], |_| 0.);
    f.add("heads.emb.bias", &[2], |i| if i == 0 { 3. } else { 4. });
    f.add("heads.keep.weight", &[1, 4], |_| 0.);
    f.add("heads.keep.bias", &[1], |_| -0.5);
    f.linear("heads.th.0", 10, 4);
    f.linear("heads.th.2", 4, 4);
    f.linear("heads.th.4", 4, COUNT);
    f.finish()
}

fn window() -> Window {
    let mut note = [0.; 12];
    note[0] = -0.48;
    note[1] = -0.39;
    note[2] = 60.;
    note[4] = 0.8;
    Window {
        audio: vec![0.; 16 * 160],
        notes: vec![note; 4],
        taps: vec![[[0; CHANNELS]; 3]; 4],
        real_count: 1,
    }
}

#[test]
fn complete_tiny_notenet_loads_and_runs_all_branches() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let model = Model::load(&config(), &index, &stop).unwrap();
    let w = window();
    let result = model.predict(&w, &stop).unwrap();
    assert_eq!(result.len(), 1);
    let p = &result[0];
    assert!((p.probabilities.iter().sum::<f32>() - 1.).abs() < 1e-5);
    let expected = 2f32.exp() / (2f32.exp() + 72.);
    assert!((p.probabilities[5] - expected).abs() < 1e-6);
    assert_eq!(p.embedding, [0.6, 0.8]);
    assert_eq!(p.keep_logit, -0.5);
    assert!(p.hidden[0] > 1.7);
    assert!(p.hidden[1..].iter().all(|v| *v < -0.5));
    let track = model.track_head(&[0.; 10], &stop).unwrap();
    assert!(track.iter().all(|v| (*v - 1. / 73.).abs() < 1e-6));
    assert!(model.track_head(&[0.; 9], &stop).is_err());
    let mut bad = window();
    bad.taps.pop();
    assert!(model.predict(&bad, &stop).is_err());
    stop.store(true, Ordering::Release);
    assert!(model.predict(&w, &stop).is_err());
}

#[test]
fn graph_config_and_vocabulary_fail_closed() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let mut cfg = config();
    cfg.lane.stride = 16;
    assert!(Model::load(&cfg, &index, &stop).is_err());
    cfg = config();
    cfg.d = 8;
    assert!(Model::load(&cfg, &index, &stop).is_err());
    assert!(Config::from_json(br#"{"model":{},"instruments":["piano"]}"#).is_err());
    assert!(Config::from_json(br#"{"model":{}}"#).is_err());
}
