use super::*;
use crate::dettato::evidence::CHANNELS;
use std::sync::atomic::Ordering;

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

fn cfg() -> grouper::Config {
    grouper::Config::from_json(br#"{"window_s":24,"window_hop":0.5,"max_notes":4096}"#).unwrap()
}

fn prediction(second: bool) -> Prediction {
    let mut probabilities = [0.; COUNT];
    probabilities[usize::from(second)] = 1.;
    Prediction {
        probabilities,
        embedding: if second { vec![0., 1.] } else { vec![1., 0.] },
        keep_logit: 0.,
        hidden: vec![if second { 4. } else { 2. }; 3],
    }
}

#[test]
fn window_weighting_and_first_best_state_match_analytic_reference() {
    let stop = AtomicBool::new(false);
    let audio = Audio::new(&[0.; 16], &stop).unwrap();
    let rows: Vec<_> = [0.1, 12., 18., 24.1].into_iter().map(row).collect();
    let mut calls = 0;
    let got = collect(&audio, &rows, cfg(), (3, 2), &stop, |window| {
        let second = calls == 1;
        calls += 1;
        Ok((0..window.real_count).map(|_| prediction(second)).collect())
    })
    .unwrap();
    assert_eq!(calls, 2);
    assert_eq!(got.windows.len(), 2);
    assert_eq!(got.windows[0].rows, 0..3);
    assert_eq!(got.windows[1].rows, 1..4);
    assert_eq!(got.windows[0].probabilities[0], pack(1.).unwrap());
    let expected = [1., 1. / 1.05, 0.5, 0.];
    for (p, v) in got.probabilities.iter().zip(expected) {
        assert!((p[0] - v).abs() < 1e-6);
        assert!((p[1] - (1. - v)).abs() < 1e-6);
    }
    let root = 2f32.sqrt();
    for &v in got.embedding(2).unwrap() {
        assert!((v - 1. / root).abs() < 1e-6);
    }
    // Both windows have weight 0.5 for the 18 s note.
    assert_eq!(got.hidden(2).unwrap(), &[pack(2.).unwrap(); 3]);
    assert_eq!(got.hidden(3).unwrap(), &[pack(4.).unwrap(); 3]);
    let features = track_features(&rows, &got, &[1, 2], &stop).unwrap();
    assert_eq!(&features[..3], &[2.; 3]);
    assert_eq!(&features[3..7], &[-0.0625, 0., -0.0625, -0.0625]);
    assert_eq!(features[8], 0.);
    assert!(track_features(&rows, &got, &[1, 1], &stop).is_err());
}

#[test]
fn family_credit_and_invalid_observations_are_not_silently_replaced() {
    let mut log = [-30.; COUNT];
    log[0] = 0.25f64.ln();
    log[1] = 0.20f64.ln();
    log[2] = 0.15f64.ln();
    log[72] = 0.40f64.ln();
    assert_eq!(select(&log, false).unwrap().index, 72);
    assert_eq!(select(&log, true).unwrap().name, "piano");
    let stop = AtomicBool::new(false);
    let audio = Audio::new(&[0.; 16], &stop).unwrap();
    let rows = [row(0.2)];
    assert!(collect(&audio, &rows, cfg(), (3, 2), &stop, |_| Ok(Vec::new())).is_err());
    assert!(
        collect(&audio, &rows, cfg(), (3, 2), &stop, |_| {
            let mut p = prediction(false);
            p.probabilities[0] = f32::NAN;
            Ok(vec![p])
        })
        .is_err()
    );
    let empty = collect(&audio, &[], cfg(), (3, 2), &stop, |_| unreachable!()).unwrap();
    assert!(empty.probabilities.is_empty());
    assert!(reserve_bytes(200_000, 400_000, 384, 128).is_err());
    stop.store(true, Ordering::Release);
    assert!(collect(&audio, &rows, cfg(), (3, 2), &stop, |_| unreachable!()).is_err());
}
