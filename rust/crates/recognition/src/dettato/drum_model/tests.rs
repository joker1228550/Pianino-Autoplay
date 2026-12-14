use super::*;
use std::{fmt::Write, sync::atomic::Ordering};
#[derive(Default)]
struct Fixture {
    header: String,
    bytes: Vec<u8>,
}
impl Fixture {
    fn raw(&mut self, name: &str, shape: &[usize], dtype: &str, bytes: Vec<u8>) {
        let start = self.bytes.len();
        self.bytes.extend(bytes);
        if !self.header.is_empty() {
            self.header.push(',');
        }
        write!(
            self.header,
            r#""{name}":{{"dtype":"{dtype}","shape":{shape:?},"data_offsets":[{start},{}]}}"#,
            self.bytes.len()
        )
        .unwrap();
    }
    fn add(&mut self, name: &str, shape: &[usize], value: impl Fn(usize) -> f32) {
        self.raw(
            name,
            shape,
            "F32",
            (0..shape.iter().product())
                .flat_map(|i| value(i).to_le_bytes())
                .collect(),
        );
    }
    fn lin(&mut self, name: &str, input: usize, output: usize, bias: impl Fn(usize) -> f32) {
        self.add(&format!("{name}.weight"), &[output, input], |_| 0.);
        self.add(&format!("{name}.bias"), &[output], bias);
    }
    fn conv(&mut self, name: &str, shape: &[usize]) {
        self.add(&format!("{name}.weight"), shape, |_| 0.);
        self.add(&format!("{name}.bias"), &[shape[0]], |_| 0.);
    }
    fn norm(&mut self, name: &str, c: usize, batch: bool) {
        self.add(&format!("{name}.weight"), &[c], |_| 1.);
        self.add(&format!("{name}.bias"), &[c], |_| 0.);
        if batch {
            self.add(&format!("{name}.running_mean"), &[c], |_| 0.);
            self.add(&format!("{name}.running_var"), &[c], |_| 1.);
        }
    }
    fn gru(&mut self, name: &str, input: usize, h: usize, layers: usize) {
        for l in 0..layers {
            let c = if l == 0 { input } else { 2 * h };
            for suffix in ["", "_reverse"] {
                for (key, shape) in [
                    ("weight_ih", vec![3 * h, c]),
                    ("weight_hh", vec![3 * h, h]),
                    ("bias_ih", vec![3 * h]),
                    ("bias_hh", vec![3 * h]),
                ] {
                    self.add(&format!("{name}.{key}_l{l}{suffix}"), &shape, |_| 0.);
                }
            }
        }
    }
    fn kit(&mut self, p: &str) {
        self.conv(&format!("{p}.stem.net.0"), &[2, 1, 3, 3]);
        self.norm(&format!("{p}.stem.net.1"), 2, true);
        self.conv(&format!("{p}.stem.net.3.dw"), &[2, 1, 3, 3]);
        self.norm(&format!("{p}.stem.net.3.bn1"), 2, true);
        self.conv(&format!("{p}.stem.net.3.pw1"), &[2, 2, 1, 1]);
        self.norm(&format!("{p}.stem.net.3.bn2"), 2, true);
        self.gru(&format!("{p}.collapse.rnn"), 2, 1, 1);
        self.lin(&format!("{p}.collapse.proj"), 4, 2, |_| 0.);
        self.conv(&format!("{p}.temporal.0.dw"), &[2, 1, 3]);
        self.norm(&format!("{p}.temporal.0.bn"), 2, true);
        self.conv(&format!("{p}.temporal.0.pw"), &[2, 2, 1]);
        self.norm(&format!("{p}.temporal.1.norm"), 2, false);
        self.gru(&format!("{p}.temporal.1.rnn"), 2, 1, 1);
        self.lin(&format!("{p}.temporal.1.out"), 2, 2, |_| 0.);
        self.norm(&format!("{p}.temporal.2.n"), 2, false);
        self.lin(&format!("{p}.temporal.2.qkv"), 2, 6, |_| 0.);
        self.lin(&format!("{p}.temporal.2.o"), 2, 2, |_| 0.);
        self.raw(
            &format!("{p}.on.idx"),
            &[2],
            "I64",
            [0i64, 14].into_iter().flat_map(i64::to_le_bytes).collect(),
        );
        self.gru(&format!("{p}.on.towers.0"), 2, 1, 1);
        self.lin(&format!("{p}.on.heads.0"), 4, 2, |i| {
            if i == 0 { 2. } else { -8. }
        });
        self.lin(&format!("{p}.on.rest"), 2, KEYS, |_| -8.);
        self.lin(&format!("{p}.vel.0"), 2, 16, |_| 0.);
        self.lin(&format!("{p}.vel.1"), 16, KEYS, |_| 0.);
    }
    fn expert(&mut self, p: &str, router: f32) {
        self.kit(&format!("{p}.base"));
        self.conv(&format!("{p}.cq.c1"), &[24, 3, 5, 7]);
        self.conv(&format!("{p}.cq.c2"), &[32, 24, 3, 5]);
        self.conv(&format!("{p}.cq.c3"), &[32, 32, 3, 5]);
        for (i, c) in [(1, 24), (2, 32), (3, 32)] {
            self.norm(&format!("{p}.cq.n{i}"), c, false);
        }
        self.lin(&format!("{p}.cq.proj"), 32 * CQ, 2, |_| 0.);
        self.lin(&format!("{p}.inp"), 2 + 2 + KEYS, 2, |_| 0.);
        self.gru(&format!("{p}.rnn"), 2, 1, 2);
        self.lin(&format!("{p}.qkv"), 2, 6, |_| 0.);
        self.lin(&format!("{p}.ao"), 2, 2, |_| 0.);
        self.norm(&format!("{p}.ln"), 2, false);
        self.lin(&format!("{p}.delta"), 2, KEYS, |i| {
            if i == 14 { 12. } else { 0. }
        });
        self.lin(&format!("{p}.timp"), 2, TIMPANI, |i| {
            if i == 0 || i == 12 { 4. } else { -8. }
        });
        self.lin(&format!("{p}.gate.0"), 2, 64, |_| 0.);
        self.lin(&format!("{p}.gate.2"), 64, 1, |_| router);
    }
    fn finish(self) -> Vec<u8> {
        let header = format!("{{{}}}", self.header);
        let mut b = (header.len() as u64).to_le_bytes().to_vec();
        b.extend(header.bytes());
        b.extend(self.bytes);
        b
    }
}
fn cfg() -> Config {
    let keys: Vec<_> = (27..88).collect();
    let timpani: Vec<_> = (41..54).collect();
    Config::from_json(format!(r#"{{"model_type":"dettato-drums","keys":{keys:?},"timpani_keys":{timpani:?},"sample_rate":44100,"thresholds":{{"drum_kit":0.5,"orchestral_drum":0.5,"timpani":0.5,"router":0.5}},"drum_kit":{{"stem":"c2,r,p28","act":"silu","w":2,"collapse_m":1,"temporal":[{{"t":"tb","k":3}},{{"t":"gru","h":1}},{{"t":"attn","da":2,"heads":1}}],"towers":[[27,41]],"tower_h":1}},"orchestral":{{"n_models":1,"adapter":{{"d":2,"h":1,"layers":2,"heads":1,"cq_d":2}}}}}}"#).as_bytes()).unwrap()
}
#[test]
fn all_graph_branches_and_router_have_analytic_bias_reference() {
    let stop = AtomicBool::new(false);
    let config = cfg();
    let mut fixture = Fixture::default();
    fixture.kit("drum_kit");
    fixture.expert("orchestral.0", 2.);
    let bytes = fixture.finish();
    let index = Index::parse(&bytes, &stop).unwrap();
    let model = Model::load(&config, &index, &stop).unwrap();
    // Nonzero input, all weights zero, deliberate output biases.
    // Eight 100 Hz frames -> four 50 Hz frames; plateau peaks at 0,3.
    let features = vec![[0.25; BANDS]; 8];
    let (_, kit) = model.kit.apply(&features, &stop).unwrap();
    assert_eq!(kit.onset.len(), 4);
    assert_eq!(kit.onset[0][0], 2.);
    assert_eq!(kit.onset[0][14], -8.);
    let e = model.experts[0].apply(&features, &stop).unwrap();
    assert_eq!(e.drum[0][14], 4.);
    assert_eq!(e.timpani[0][12], 4.);
    assert_eq!(e.router, 2.);
    let result = model.predict_rows(&features, &stop).unwrap();
    assert_eq!(result.which, drums::ModelKind::Orchestral);
    assert!((result.router - f64::from(sigmoid(2.))).abs() < 1e-7);
    let track = result.track.unwrap();
    assert_eq!(track.notes.len(), 6);
    assert_eq!(track.notes[0], [0., 0.1, 27., 64.]);
    assert_eq!(track.notes[1], [0., 0.1, 41., 64.]);
    assert_eq!(track.notes[2], [0., 0.1, 53., 125.]);
    stop.store(true, Ordering::Release);
    assert!(model.predict_rows(&features, &stop).is_err());
}
#[test]
fn config_rejects_invalid_pool_keys_and_missing_weights() {
    assert!(stem_spec("c2,p11").is_err());
    assert!(stem_spec("c2,p28,p28").is_err());
    assert!(stem_spec("c2,p28,?").is_err());
    assert!(Config::from_json(br#"{}"#).is_err());
    let stop = AtomicBool::new(false);
    let mut f = Fixture::default();
    f.add("placeholder", &[1], |_| 0.);
    let bytes = f.finish();
    let index = Index::parse(&bytes, &stop).unwrap();
    assert!(Model::load(&cfg(), &index, &stop).is_err());
}
