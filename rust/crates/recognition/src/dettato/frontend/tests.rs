use super::*;
use std::sync::atomic::Ordering;

#[test]
fn config_is_bounded_and_uses_upstream_defaults() {
    let cfg = Config::from_json(br#"{"model":{},"thresholds":{}}"#).unwrap();
    assert_eq!(cfg.n_fft, 2048);
    assert_eq!(cfg.harmonics, HARMONICS);
    assert_eq!(cfg.extra_nffts, [512]);
    let cfg = Config::from_json(br#"{"model":{"n_fft":4096,"harmonics":[1,2],"extra_nffts":[]}}"#)
        .unwrap();
    assert_eq!(cfg.n_fft, 4096);
    assert_eq!(cfg.harmonics, [1., 2.]);
    for bad in [
        br#"{}"#.as_slice(),
        br#"{"model":{"n_fft":1411}}"#,
        br#"{"model":{"harmonics":[]}}"#,
        br#"{"model":{"harmonics":[0]}}"#,
        br#"{"model":{"extra_nffts":[128,128,128,128,128]}}"#,
        br#"{"model":{"n_fft":512,"n_fft":1024}}"#,
    ] {
        assert!(Config::from_json(bad).is_err());
    }
}

#[test]
fn torch_cpu_hcqt_and_grouper_reference_at_both_padded_edges() {
    // Independently calculated with the pinned upstream formulas, PyTorch
    // CPU STFT, NumPy filterbank, and the original PCEN FFT convolution.
    // Integer-derived input makes the fixture independent of platform libm.
    let pcm: Vec<_> = (0..HOP * 9 + 17)
        .map(|i| ((i * 37 % 251) as f32 - 125.) / 512.)
        .collect();
    let cancel = AtomicBool::new(false);
    let plan = Plan::new(&Config::default()).unwrap();
    let maps = plan.compute(&pcm, &cancel).unwrap();
    assert_eq!(
        (maps.channels, maps.frames, maps.extended_bins, maps.lo),
        (9, 9, 425, -36)
    );
    let refs = [
        [-1.8756046, -5.9938707, -1.3475465],
        [-1.8231211, -2.934_909, -0.62964165],
        [-0.5948905, -3.4148371, -11.512925],
        [-2.3295262, -1.9920276, -11.512925],
        [-2.5294206, -0.33171415, -11.512925],
        [-0.25701013, 0.5238075, -11.512925],
        [-0.9077995, -0.6744258, -11.512925],
        [0.50813586, -0.6253879, -11.512925],
        [-1.5754584, -2.6570275, -1.558555],
    ];
    let check_values = |values: &[f32], reference: [[f32; 3]; 9], tolerance: f32| {
        for (c, row) in reference.iter().enumerate() {
            for ((t, b), &expected) in [(0, 0), (4, 143), (8, 287)].into_iter().zip(row) {
                let actual = values[(c * 9 + t) * BINS + b];
                assert!(
                    (actual - expected).abs() < tolerance,
                    "c={c},t={t},b={b}: {actual} != {expected}"
                );
            }
        }
    };
    check_values(maps.log_power(), refs, 0.003);
    for (t, b, expected) in [
        (0, 0, 0.15325227),
        (4, 143, 0.002483992),
        (8, 200, 1.0106714),
        (8, 388, 0.),
    ] {
        assert!((maps.extended_power()[t * 425 + b] - expected).abs() < 0.0001);
    }
    let power = maps.extended_power().to_vec();
    let g = maps.into_grouper(&cancel).unwrap();
    assert_eq!(g.extended_power(), power);
    check_values(
        g.log_power(),
        [
            [1.2008494, -0.5419391, -0.04118491],
            [1.2204375, -0.9903062, -0.48950773],
            [1.5648564, -2.131_08, -1.1371738],
            [1.6059623, 0.31368488, -1.0831683],
            [1.6780169, 0.3368209, -1.1239026],
            [1.7640932, -0.24544801, -1.0916666],
            [1.8121144, -0.03954579, -1.1138912],
            [1.8743665, 0.6045433, -1.1005917],
            [1.8272581, -1.2382582, -0.7785645],
        ],
        0.018,
    );
}

#[test]
fn finite_pcen_kernel_has_no_old_tail() {
    let frames = 205;
    let mut m = vec![EPS.ln(); frames * BINS];
    m[0] = 10f32.ln();
    let cancel = AtomicBool::new(false);
    pcen(&mut m, frames, &cancel).unwrap();
    // At frame 200, frame zero is no longer part of the convolution.
    assert!((m[200 * BINS] - m[200 * BINS + 1]).abs() < 1e-5);
    assert!((m[199 * BINS] - m[199 * BINS + 1]).abs() > 0.1);
}

#[test]
fn silence_exact_shape_refused_input_and_cancellation() {
    let cancel = AtomicBool::new(false);
    let plan = Plan::new(&Config::default()).unwrap();
    let out = plan.compute(&vec![0.; HOP * 2 + 19], &cancel).unwrap();
    assert_eq!(out.log_power().len(), 9 * 2 * BINS);
    assert!(out.log_power().iter().all(|&x| x == EPS.ln()));
    assert!(out.extended_power().iter().all(|&x| x == 0.));
    assert!(plan.compute(&[0.; HOP - 1], &cancel).is_err());
    assert!(plan.compute(&[f32::NAN; HOP], &cancel).is_err());
    cancel.store(true, Ordering::Release);
    assert_eq!(
        plan.compute(&[0.; HOP], &cancel).unwrap_err(),
        crate::CANCELLED
    );
    assert_eq!(out.into_grouper(&cancel).unwrap_err(), crate::CANCELLED);
}

fn identical(a: &Features, b: &Features) {
    assert_eq!(
        (a.channels, a.frames, a.extended_bins, a.lo),
        (b.channels, b.frames, b.extended_bins, b.lo)
    );
    for (left, right) in [
        (a.log_power(), b.log_power()),
        (a.extended_power(), b.extended_power()),
    ] {
        assert_eq!(left.len(), right.len());
        assert!(
            left.iter()
                .zip(right)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
}

#[test]
fn spectral_partitions_preserve_all_native_and_pcen_bits() {
    let stop = AtomicBool::new(false);
    let default = Config::default();
    let custom = Config {
        n_fft: 1024,
        harmonics: vec![0.5, 1., 3.],
        extra_nffts: vec![256, 512],
    };
    for cfg in [&default, &custom] {
        let plan = Plan::new(cfg).unwrap();
        for frames in [1, 13, 207] {
            let pcm: Vec<_> = (0..HOP * frames + 17)
                .map(|i| {
                    if i % 13 == 0 {
                        -0.
                    } else {
                        ((i * 37 % 251) as f32 - 125.) / 512.
                    }
                })
                .collect();
            let serial = plan.compute_serial_with::<NativeMath>(&pcm, &stop).unwrap();
            let parallel = plan
                .compute_parallel_with::<NativeMath>(&pcm, &stop, 4)
                .unwrap();
            identical(&serial, &parallel);
            let a = serial.into_grouper_workers::<NativeMath>(&stop, 1).unwrap();
            let b = parallel
                .into_grouper_workers::<NativeMath>(&stop, 4)
                .unwrap();
            identical(&a, &b);
        }
    }
    let plan = Plan::new(&default).unwrap();
    stop.store(true, Ordering::Release);
    assert_eq!(
        plan.compute_parallel_with::<NativeMath>(&[0.; HOP * 5], &stop, 4)
            .unwrap_err(),
        crate::CANCELLED,
    );
}

#[test]
fn spectral_partitions_preserve_research_math_and_exact_silence() {
    let stop = AtomicBool::new(false);
    let plan = Plan::new(&Config::default()).unwrap();
    let pcm = vec![0.; HOP * 15 + 11];
    let a = plan
        .compute_serial_with::<portable::AllPortable>(&pcm, &stop)
        .unwrap();
    let b = plan
        .compute_parallel_with::<portable::AllPortable>(&pcm, &stop, 4)
        .unwrap();
    identical(&a, &b);
    identical(
        &a.into_grouper_workers::<portable::AllPortable>(&stop, 1)
            .unwrap(),
        &b.into_grouper_workers::<portable::AllPortable>(&stop, 4)
            .unwrap(),
    );
    identical(
        &plan
            .compute_serial_with::<log_compat::TableSplit>(&pcm, &stop)
            .unwrap(),
        &plan
            .compute_parallel_with::<log_compat::TableSplit>(&pcm, &stop, 4)
            .unwrap(),
    );
}

#[test]
#[ignore = "explicit release timing probe, not a speed assertion"]
fn measured_hcqt_and_pcen_parallel() {
    use std::time::Instant;
    let stop = AtomicBool::new(false);
    let plan = Plan::new(&Config::default()).unwrap();
    let pcm: Vec<_> = (0..8 * RATE + 17)
        .map(|i| ((i * 37 % 251) as f32 - 125.) / 512.)
        .collect();
    let count = parallel::worker_cap();
    let mut times = [Vec::new(), Vec::new()];
    let mut serial_reference = None;
    for trial in 0..3 {
        for arm in [trial % 2, 1 - trial % 2] {
            let t = Instant::now();
            let raw = if arm == 0 {
                plan.compute_serial_with::<NativeMath>(&pcm, &stop)
            } else {
                plan.compute_parallel_with::<NativeMath>(&pcm, &stop, count)
            }
            .unwrap();
            let hcqt = t.elapsed().as_nanos();
            let t = Instant::now();
            let result = raw
                .into_grouper_workers::<NativeMath>(&stop, if arm == 0 { 1 } else { count })
                .unwrap();
            let pcen = t.elapsed().as_nanos();
            if let Some(reference) = &serial_reference {
                identical(reference, &result);
            } else {
                serial_reference = Some(result);
            }
            times[arm].push((hcqt, pcen));
        }
    }
    println!(
        "PN_SPECTRAL_FRONTEND workers={count} frames={} serial_ns={:?} parallel_ns={:?}",
        pcm.len() / HOP,
        times[0],
        times[1],
    );
}
