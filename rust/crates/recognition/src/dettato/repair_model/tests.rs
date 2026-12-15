use super::*;
use std::{fmt::Write, sync::atomic::Ordering};

fn vals(n: usize, seed: usize, rms: bool) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let v = ((i * 7 + seed * 3) % 23) as f32 / 128. - 11. / 128.;
            if rms { v + 1. } else { v }
        })
        .collect()
}
#[derive(Default)]
struct Fixture {
    json: String,
    data: Vec<u8>,
}
impl Fixture {
    fn add(&mut self, name: &str, shape: &[usize], seed: usize, rms: bool) {
        if !self.json.is_empty() {
            self.json.push(',');
        }
        let start = self.data.len();
        for v in vals(shape.iter().product(), seed, rms) {
            self.data.extend(v.to_le_bytes());
        }
        write!(
            self.json,
            r#""{name}":{{"dtype":"F32","shape":{shape:?},"data_offsets":[{start},{}]}}"#,
            self.data.len()
        )
        .unwrap();
    }
    fn lin(&mut self, name: &str, input: usize, output: usize, seed: usize, bias: bool) {
        self.add(&format!("{name}.weight"), &[output, input], seed, false);
        if bias {
            self.add(&format!("{name}.bias"), &[output], seed + 1, false);
        }
    }
    fn rms(&mut self, name: &str, seed: usize) {
        self.add(&format!("{name}.w"), &[32], seed, true);
    }
    fn finish(self) -> Vec<u8> {
        let header = format!("{{{}}}", self.json);
        let mut b = (header.len() as u64).to_le_bytes().to_vec();
        b.extend(header.bytes());
        b.extend(self.data);
        b
    }
}

fn fixture() -> Vec<u8> {
    let mut f = Fixture::default();
    f.add("emb.inst.weight", &[130, 32], 1, false);
    f.add("emb.pitch.weight", &[256, 32], 2, false);
    f.add("emb.vel.weight", &[16, 32], 3, false);
    f.lin("emb.cont.0", CONT, 32, 4, true);
    f.lin("emb.cont.2", 32, 32, 6, true);
    f.lin("emb.evm.0", FEATURES, 32, 8, true);
    f.lin("emb.evm.2", 32, 32, 10, true);
    f.rms("emb.norm", 12);
    f.rms("bb.blocks.0.n1", 20);
    f.lin("bb.blocks.0.att.q", 32, 32, 21, false);
    f.lin("bb.blocks.0.att.kv", 32, 64, 22, false);
    f.lin("bb.blocks.0.att.o", 32, 32, 23, false);
    f.rms("bb.blocks.0.n2", 24);
    f.lin("bb.blocks.0.ff.w1", 32, 64, 25, false);
    f.lin("bb.blocks.0.ff.w2", 32, 32, 26, false);
    f.rms("bb.norm", 27);
    f.lin("keep", 32, 1, 30, true);
    f.lin("don", 32, N_DON, 32, true);
    f.lin("dur", 32, N_DR, 34, true);
    f.lin("ins.0", 32, N_INS, 36, true);
    f.lin("ins.1", 32, N_INS, 38, true);
    f.finish()
}

fn input() -> [Input; 4] {
    [
        Input {
            source: 0,
            pitch: 60,
            velocity: 80,
            on: 0.1,
            off: 0.28,
        },
        Input {
            source: 1,
            pitch: 60,
            velocity: 96,
            on: 0.1,
            off: 0.4,
        },
        Input {
            source: 2,
            pitch: 60,
            velocity: 30,
            on: 0.3,
            off: 0.62,
        },
        Input {
            source: 3,
            pitch: 64,
            velocity: 127,
            on: 0.55,
            off: 0.9,
        },
    ]
}
fn config() -> Config {
    Config::from_json(br#"{"model":{"d":32,"layers":1,"heads":1,"ff_mult":1,"n_ev":769}}"#).unwrap()
}
fn close(a: f32, b: f64) {
    assert!((f64::from(a) - b).abs() < 3e-4, "{a} != {b}");
}

#[test]
fn synthetic_repairer_embedding_transformer_and_all_heads_match_torch_cpu() {
    // Independently executed torch CPU reference: full note embedding,
    // RMSNorm, two-axis RoPE, SDPA, SwiGLU and five output projections.
    // Deterministic weights, not trained-model recognition parity.
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let cfg = config();
    let model = Model::load(&cfg, &index, &stop).unwrap();
    let input = input();
    let notes = repair_features::local(0., &input, &stop).unwrap();
    let raw = vals(4 * FEATURES, 41, false);
    let ev: Vec<[f32; FEATURES]> = raw
        .chunks_exact(FEATURES)
        .map(|v| v.try_into().unwrap())
        .collect();
    let emb = model.embed.encode(&notes, &ev, 32, &stop).unwrap();
    let encoded = model.encode(&notes, &ev, &stop).unwrap();
    let emb_ref = [
        [
            0.4834895, 0.1409528, -0.1785365, 0.2023026, 0.1409528, -0.1785365,
        ],
        [
            0.2552726, 0.3527049, 1.1603872, 0.8415843, 0.3527049, 1.1603872,
        ],
        [
            0.6633714, 1.2171894, 0.7567036, -0.8998179, 1.2171894, 0.7567036,
        ],
        [
            0.3834322, 0.4109399, 1.4473240, -1.4113230, 0.4109399, 1.4473240,
        ],
    ];
    let hidden_ref = [
        [
            0.3372596, 0.2376727, -0.0871440, 0.1763227, 0.2376727, -0.0871440,
        ],
        [
            0.1078954, 0.4414926, 1.3364712, 0.7707149, 0.4414926, 1.3364712,
        ],
        [
            0.5208223, 1.4372915, 0.9993540, -0.8673983, 1.4372915, 0.9993540,
        ],
        [
            0.2727284, 0.6670536, 1.8393943, -1.3635957, 0.6670536, 1.8393943,
        ],
    ];
    let keep_ref = [0.5406053, -0.0522721, -0.1715464, -0.2102121];
    let don_ref = [
        [-0.5168371, 0.3073437, 0.2947523],
        [-0.1495303, 0.0048102, 0.0730180],
        [-0.9332285, -0.7925050, -0.4970575],
        [-0.7235422, -0.6952310, -0.3462479],
    ];
    let dur_ref = [
        [-0.0921968, 0.1379291, -0.6415815],
        [0.2700450, 0.0387075, -0.8396745],
        [0.7145585, 0.7235694, -0.2189430],
        [1.0473512, 0.5474411, -0.4145870],
    ];
    let ins_ref = [
        [
            [
                -0.5400190, 0.6656053, -0.6145503, -0.1603765, 0.4988133, 0.6656053,
            ],
            [
                -0.7381120, 0.0727279, -0.7539290, 0.4725939, 0.3353906, 0.0727279,
            ],
            [
                -0.1173805, -0.0465465, 0.2184616, 0.0797095, -0.4818656, -0.0465465,
            ],
            [
                -0.3130245, -0.0852121, -0.2432162, 0.2081420, -0.4380155, -0.0852121,
            ],
        ],
        [
            [
                0.3810101, -0.5715246, 0.5874803, -0.0183209, -0.2385015, -0.5715246,
            ],
            [
                0.0623147, -0.2042178, -0.0053971, -0.1175425, 0.3944689, -0.2042178,
            ],
            [
                -0.3655715, -0.9879160, -0.1246715, 0.5673194, 0.0015845, -0.9879160,
            ],
            [
                -0.2931502, -0.7782297, -0.1633371, 0.3911911, 0.1300170, -0.7782297,
            ],
        ],
    ];
    for (i, h) in encoded.chunks_exact(32).enumerate() {
        for (j, k) in [0, 1, 8, 15, 24, 31].into_iter().enumerate() {
            close(emb[i * 32 + k], emb_ref[i][j]);
            close(h[k], hidden_ref[i][j]);
        }
        let l = model.logits(h, &stop).unwrap();
        close(l.keep, keep_ref[i]);
        for (j, k) in [0, 100, 200].into_iter().enumerate() {
            close(l.don[k], don_ref[i][j]);
        }
        for (j, k) in [0, 80, 160].into_iter().enumerate() {
            close(l.dur[k], dur_ref[i][j]);
        }
        for (ins, reference) in l.insert.iter().zip(&ins_ref) {
            for (j, k) in [0, 49, 50, 450, 451, 578].into_iter().enumerate() {
                close(ins[k], reference[i][j]);
            }
        }
    }
    let out = model.predict(0., &input, &ev, &stop).unwrap();
    assert_eq!((out.changes.len(), out.insertions.len()), (4, 8));
    assert!(model.predict(0., &input, &ev[..3], &stop).is_err());
    stop.store(true, Ordering::Release);
    assert!(model.predict(0., &input, &ev, &stop).is_err());
}

#[test]
fn config_and_missing_weights_fail_closed() {
    let c = Config::from_json(br#"{"model":{}}"#).unwrap();
    assert_eq!((c.d, c.layers, c.heads, c.hidden), (192, 9, 6, 576));
    for json in [
        br#"{}"#.as_slice(),
        br#"{"model":{"d":192,"heads":8}}"#,
        br#"{"model":{"layers":0}}"#,
        br#"{"model":{"n_ev":768}}"#,
        br#"{"model":{"unknown":1}}"#,
        br#"{"model":{"ff_mult":0}}"#,
    ] {
        assert!(Config::from_json(json).is_err());
    }
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    assert!(Model::load(&c, &index, &stop).is_err());
}

#[test]
fn repair_connects_source_aligned_evidence_and_window_predictions() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let model = Model::load(&config(), &index, &stop).unwrap();
    let notes = [
        Candidate {
            start: 0.5,
            end: 0.8,
            pitch: 64,
            confidence: 0.8,
            slot: 1,
        },
        Candidate {
            start: 0.1,
            end: 0.35,
            pitch: 60,
            confidence: 0.9,
            slot: 2,
        },
        Candidate {
            start: -0.01,
            end: 0.2,
            pitch: 21,
            confidence: 0.7,
            slot: 1,
        },
    ];
    let maps = vec![[[0.5; 88]; 6]; 50];
    let hidden = Tap::from_values(50, evidence::CHANNELS, |t, p, c| {
        ((t * 13 + p * 5 + c * 7) % 67) as f32 / 32. - 1.
    })
    .unwrap();
    let mut ev = [[0.; FEATURES]; 3];
    evidence::extract(&maps, &hidden, &notes, &stop, |i, row| {
        ev[i].copy_from_slice(row);
        Ok(())
    })
    .unwrap();
    let thresholds = Thresholds {
        keep: 0.2,
        insert: 0.2,
    };
    let expected = repair::apply(&notes, thresholds, &stop, |origin, rows| {
        let aligned: Vec<_> = rows.iter().map(|r| ev[r.source]).collect();
        model.predict(origin, rows, &aligned, &stop)
    })
    .unwrap();
    let actual = model
        .repair(&maps, &hidden, &notes, thresholds, &stop)
        .unwrap();
    assert_eq!(actual, expected);
    assert!(actual.iter().any(|n| n.source == Some(2)));
    assert!(
        model
            .repair(&maps[..49], &hidden, &notes, thresholds, &stop)
            .is_err()
    );
    let norm = Rms { w: vec![1.; 32] };
    assert!(norm.apply(&[f32::MAX; 32], &mut [0.; 32]).is_err());
    stop.store(true, Ordering::Release);
    assert!(
        model
            .repair(&maps, &hidden, &notes, thresholds, &stop)
            .is_err()
    );
}

#[test]
fn independent_repair_rows_preserve_attention_and_feedforward_bits() {
    let stop = AtomicBool::new(false);
    let bytes = fixture();
    let index = Index::parse(&bytes, &stop).unwrap();
    let cfg = config();
    let model = Model::load(&cfg, &index, &stop).unwrap();
    let block = &model.blocks[0];
    for n in [1, 4, 17, 129] {
        let notes: Vec<_> = (0..n)
            .map(|i| Local {
                on: i as f32 / 32.,
                dur: 0.3,
                pitch: 48 + (i % 36) as u8,
                velocity: 80,
            })
            .collect();
        let angle = angles(&notes);
        let mut input = vals(n * cfg.d, 31, false);
        for v in input.iter_mut().step_by(11) {
            *v = -0.;
        }
        let mut reference = input.clone();
        block
            .apply_mode(&mut reference, &cfg, &angle, (1, 1), &stop)
            .unwrap();
        for workers in [(1, 4), (4, 1), (2, 3), (4, 4)] {
            let mut candidate = input.clone();
            block
                .apply_mode(&mut candidate, &cfg, &angle, workers, &stop)
                .unwrap();
            assert!(
                candidate
                    .iter()
                    .zip(&reference)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
    }
    let angle = angles(&[Local {
        on: 0.,
        dur: 0.2,
        pitch: 60,
        velocity: 80,
    }]);
    assert!(
        block
            .apply_mode(&mut [0.; 31], &cfg, &angle, (2, 2), &stop)
            .is_err()
    );
    stop.store(true, Ordering::Release);
    assert!(
        block
            .apply_mode(&mut [0.; 32], &cfg, &angle, (2, 2), &stop)
            .is_err()
    );
}

#[test]
#[ignore = "explicit release-mode same-runner CPU measurement"]
fn measured_repair_row_parallel() {
    use std::{hint::black_box, time::Instant};
    let stop = AtomicBool::new(false);
    let cfg = Config::from_json(br#"{"model":{}}"#).unwrap();
    let mut f = Fixture::default();
    f.add("block.n1.w", &[cfg.d], 20, true);
    f.lin("block.att.q", cfg.d, cfg.d, 21, false);
    f.lin("block.att.kv", cfg.d, 2 * cfg.d, 22, false);
    f.lin("block.att.o", cfg.d, cfg.d, 23, false);
    f.add("block.n2.w", &[cfg.d], 24, true);
    f.lin("block.ff.w1", cfg.d, 2 * cfg.hidden, 25, false);
    f.lin("block.ff.w2", cfg.hidden, cfg.d, 26, false);
    let bytes = f.finish();
    let index = Index::parse(&bytes, &stop).unwrap();
    let block = Block::load(&index, "block", &cfg, &stop).unwrap();
    let workers = parallel::worker_cap();
    for n in [128, 256, 512] {
        let notes: Vec<_> = (0..n)
            .map(|i| Local {
                on: i as f32 / 128.,
                dur: 0.2,
                pitch: 48 + (i % 48) as u8,
                velocity: 80,
            })
            .collect();
        let angle = angles(&notes);
        let input = vals(n * cfg.d, 31, false);
        let mut reference = input.clone();
        block
            .apply_mode(&mut reference, &cfg, &angle, (1, 1), &stop)
            .unwrap();
        let mut serial = Vec::new();
        let mut parallel_times = Vec::new();
        for trial in 0..3 {
            let order = if trial % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            };
            for concurrent in order {
                let mut candidate = input.clone();
                let count = if concurrent { workers } else { 1 };
                let start = Instant::now();
                block
                    .apply_mode(&mut candidate, &cfg, &angle, (count, count), &stop)
                    .unwrap();
                let elapsed = start.elapsed().as_micros();
                assert!(
                    candidate
                        .iter()
                        .zip(&reference)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
                black_box(&candidate);
                if concurrent {
                    parallel_times.push(elapsed);
                } else {
                    serial.push(elapsed);
                }
            }
        }
        serial.sort_unstable();
        parallel_times.sort_unstable();
        println!(
            "M1_REPAIR_ROWS n={n} width={} workers={workers} serial_us={} parallel_us={} exact=true",
            cfg.d, serial[1], parallel_times[1]
        );
    }
}

#[test]
fn repair_dispatch_respects_replicated_size_and_worker_cap() {
    for n in [0, 1, 17, 127] {
        assert_eq!(repair_workers(n, true, 4), (1, 1));
    }
    for n in [128, 256, 512, 4096] {
        for cap in 1..=4 {
            assert_eq!(repair_workers(n, true, cap), (cap, cap));
            assert_eq!(repair_workers(n, false, cap), (1, 1));
        }
    }
    assert_eq!(repair_workers(128, true, 99), (4, 4));
}
