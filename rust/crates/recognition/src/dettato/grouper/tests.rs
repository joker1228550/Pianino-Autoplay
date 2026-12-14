use super::*;
use std::sync::atomic::Ordering;

fn repaired(on: f64, off: f64, pitch: u8) -> Repaired {
    Repaired {
        on,
        off,
        pitch,
        score: 1.,
        source: None,
    }
}

fn candidate(on: f64, pitch: u8, slot: u8) -> Candidate {
    Candidate {
        start: on,
        end: on + 0.2,
        pitch,
        confidence: 0.8,
        slot,
    }
}

#[test]
fn alternate_taps_and_meta_match_independent_torch_cpu() {
    let stop = AtomicBool::new(false);
    let maps: Vec<Frame> = (0..80)
        .map(|t| {
            std::array::from_fn(|h| {
                std::array::from_fn(|p| ((t * 3 + h * 7 + p * 5) % 17) as f32 / 16.)
            })
        })
        .collect();
    let hidden = Tap::from_values(80, CHANNELS, |t, p, c| {
        (((t * 13 + p * 5 + c * 7) % 67) as f32 - 33.) / 16.
    })
    .unwrap();
    let stem = Tap::from_values(80, CHANNELS, |t, p, c| {
        (((t * 11 + p * 3 + c * 5) % 53) as f32 - 26.) / 8.
    })
    .unwrap();
    let notes = [
        repaired(1.37, 1.7, 127),
        repaired(-0.01, 0.03, 21),
        repaired(0.075, 1.3, 45),
    ];
    let own = [
        candidate(0.075, 45, 2),
        candidate(0.075, 45, 1),
        candidate(0.5, 21, 2),
    ];
    let mut rows = Vec::new();
    gather(&maps, &hidden, &stem, &notes, &own, &stop, |r| {
        rows.push(r);
        Ok(())
    })
    .unwrap();
    assert_eq!(rows.iter().map(|r| r.source).collect::<Vec<_>>(), [1, 2, 0]);
    let expected = [
        [
            -0.01, 0.03, 21., 0., 0.1875, 0.4375, 0.4375, 0.6875, 0.53125, 0.78125, 0.875, 0.4375,
        ],
        [
            0.075, 1.3, 45., 1., 1., 0.875, 0.1875, 0.4375, 0.5, 0.50614756, 0.375, 0.625,
        ],
        [
            1.37, 1.7, 127., 0., 0.8125, 0.875, 0., 0.25, 0.5, 0.484375, 0.375, 0.625,
        ],
    ];
    for (row, expected) in rows.iter().zip(expected) {
        for (&a, b) in row.meta.iter().zip(expected) {
            assert!((f64::from(a) - b).abs() < 1e-6);
        }
    }
    assert_eq!(
        rows.iter().map(|r| r.scales).collect::<Vec<_>>(),
        [[9256, 8877, 9514], [9256, 5095, 7331], [9256, 7120, 7331]]
    );
    let bytes: Vec<u8> = rows
        .iter()
        .flat_map(|r| r.quantized.iter().flatten().map(|&x| x as u8))
        .collect();
    let hash: String = pianino_midi::project_file::sha256(&bytes)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    assert_eq!(
        hash,
        "f405dfc7c7bab2006a7d4c7d3032cd2e3965062def7a7b5e4af45ef5f80c0436"
    );
    assert_eq!(quantize(&[0.; CHANNELS]).unwrap(), ([0; CHANNELS], 0));
    let invalid = [repaired(0.1, 0.2, 128)];
    assert!(
        gather(
            &maps,
            &hidden,
            &stem,
            &invalid,
            &own,
            &stop,
            |_| unreachable!()
        )
        .is_err()
    );
}

fn row(on: f32) -> Row {
    let mut meta = [0.; 12];
    meta[0] = on;
    meta[1] = on + 0.1;
    meta[2] = 60.;
    Row {
        source: 0,
        meta,
        quantized: [[0; CHANNELS]; 3],
        scales: [0; 3],
    }
}

fn config(n: usize) -> Config {
    Config::from_json(format!(r#"{{"window_s":24,"window_hop":0.5,"max_notes":{n}}}"#).as_bytes())
        .unwrap()
}

#[test]
fn windows_cover_dense_and_negative_notes_and_preserve_pcm_edges() {
    let stop = AtomicBool::new(false);
    let rows: Vec<_> = [-0.01, 0.1, 12., 24.1].into_iter().map(row).collect();
    let cfg = config(4096);
    let jobs = schedule(&rows, cfg, &stop).unwrap();
    assert_eq!(
        jobs,
        [
            Job {
                origin: 0.,
                rows: 0..3
            },
            Job {
                origin: 12.,
                rows: 2..4
            }
        ]
    );
    let audio = Audio::new(&[-1., 0.5, 2., 0.5 / 32768., 1.5 / 32768.], &stop).unwrap();
    let w = window(&audio, &rows, &jobs[0], cfg, &stop).unwrap();
    assert_eq!(w.audio.len(), 408000);
    assert_eq!(
        &w.audio[7999..8006],
        &[0., -1., 0.5, 32767. / 32768., 0., 2. / 32768., 0.]
    );
    assert_eq!((w.real_count, w.notes.len()), (3, 4));
    assert_eq!(w.notes[3], w.notes[0]);
    let dense: Vec<_> = (0..25).map(|_| row(0.1)).collect();
    let jobs = schedule(&dense, config(4), &stop).unwrap();
    let mut seen = vec![false; dense.len()];
    for j in jobs {
        assert!(j.rows.len() <= 4);
        seen[j.rows].fill(true);
    }
    assert!(seen.into_iter().all(|v| v));
    assert!(Config::from_json(br#"{"window_s":25,"window_hop":0.5,"max_notes":4096}"#).is_err());
    stop.store(true, Ordering::Release);
    assert!(schedule(&rows, cfg, &stop).is_err());
}
