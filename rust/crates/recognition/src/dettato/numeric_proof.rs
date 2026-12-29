//! Test-only independent numeric controls. Never alters the decoder or
//! its math policy. Use exact generated PCM and fixed inputs on both OS.
use super::super::{checkpoint, frontend, resample, spectral::Fft};
use super::{N, Plan, Tuning, estimate};
use crate::dettato::tuning_math::{Math, Native, Portable};
use pianino_midi::project_file::sha256;
use std::{collections::BTreeMap, f64::consts::TAU, hint::black_box, sync::atomic::AtomicBool};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|v| format!("{v:02x}")).collect()
}

fn f32_hash(values: &[f32], stop: &AtomicBool) -> String {
    hex(&checkpoint::pcm_digest(values, stop).unwrap())
}

fn f64_hash(values: impl IntoIterator<Item = f64>) -> String {
    let mut bytes = Vec::new();
    for value in values {
        assert!(value.is_finite());
        bytes.extend(value.to_bits().to_le_bytes());
    }
    hex(&sha256(&bytes))
}

// These two alternatives are controls only, not promoted algorithms.
// On the finite, bounded test domain squared magnitude cannot overflow.
fn ordered_power(mut base: f32, mut n: u32) -> f32 {
    let mut result = 1.;
    while n != 0 {
        if n & 1 != 0 {
            result *= base;
        }
        n >>= 1;
        if n != 0 {
            base *= base;
        }
    }
    result
}

// Replay the exact tuning operations on the bounded generated fixture.
// Check the result against the real estimator on this OS before emitting
// any intermediate hashes. This lab does not supply values to inference.
fn tuning_stages<M: Math>(
    pcm: &[f32],
    stop: &AtomicBool,
    rows: &mut BTreeMap<&str, String>,
    actual: Tuning,
) {
    let fft = Fft::new_with::<M>(N).unwrap();
    let mut work = fft.scratch();
    let first = 1200. * M::log2(65f64 / 440.);
    let last = 1200. * M::log2(1000f64 / 440.);
    let grid: Vec<_> = (0..((last - first) / 5.).ceil() as usize)
        .map(|i| first + 5. * i as f64)
        .collect();
    rows.insert("tuning_grid", f64_hash(grid.iter().copied()));
    let taps: Vec<_> = grid
        .iter()
        .map(|&c| {
            let f = 440. * M::pow2(c / 1200.);
            (1..=6)
                .filter_map(|h| {
                    let bin = f * h as f64 * N as f64 / super::RATE as f64;
                    (bin < (fft.bins() - 2) as f64).then(|| {
                        let i = bin.floor() as usize;
                        (i, (bin - i as f64) as f32, M::harmonic_weight(h - 1))
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    rows.insert(
        "tuning_tap_indices",
        f64_hash(
            taps.iter()
                .flat_map(|row| row.iter().map(|&(i, _, _)| i as f64)),
        ),
    );
    rows.insert(
        "tuning_tap_weights",
        f32_hash(
            &taps
                .iter()
                .flat_map(|row| row.iter().flat_map(|&(_, f, w)| [f, w]))
                .collect::<Vec<_>>(),
            stop,
        ),
    );
    let mut spectrum = vec![0f32; fft.bins()];
    let mut salience = vec![0f32; grid.len()];
    let mut spectra = Vec::new();
    let mut saliences = Vec::new();
    let mut peaks = Vec::new();
    let mut peak_values = Vec::new();
    let mut vectors = Vec::new();
    let (mut real, mut imag, mut weight) = (0., 0., 0.);
    for start in (0..=pcm.len() - N).step_by(super::HOP) {
        fft.transform(pcm, start as isize, true, &mut work, stop)
            .unwrap();
        for (dst, &(r, i)) in spectrum.iter_mut().zip(&work) {
            *dst = (M::hypot(r, i) as f32).sqrt();
        }
        spectra.extend_from_slice(&spectrum);
        for (dst, row) in salience.iter_mut().zip(&taps) {
            *dst = row
                .iter()
                .map(|&(i, frac, w)| w * ((1. - frac) * spectrum[i] + frac * spectrum[i + 1]))
                .sum();
        }
        saliences.extend_from_slice(&salience);
        let max = salience.iter().copied().fold(0., f32::max);
        if max <= 0. {
            continue;
        }
        for (i, w) in salience.windows(3).enumerate() {
            let (a, b, c) = (w[0], w[1], w[2]);
            if b > a && b >= c && b > 0.5 * max {
                let d = (0.5 * (a - c) / (a - 2. * b + c - 1e-12)).clamp(-1., 1.);
                let cents = (grid[i + 1] + 5. * f64::from(d) + 50.).rem_euclid(100.) - 50.;
                let (s, c) = M::sin_cos(TAU * cents / 100.);
                peaks.extend([start as f64, (i + 1) as f64]);
                peak_values.extend([f64::from(b), f64::from(d), cents]);
                vectors.extend([s, c]);
                real += f64::from(b) * c;
                imag += f64::from(b) * s;
                weight += f64::from(b);
            }
        }
    }
    assert!(weight > 0., "generated fixture must have tuning peaks");
    let cents = (M::atan2(imag, real) * 100. / TAU + 50.).rem_euclid(100.) - 50.;
    let replay = super::result_with::<M>(cents, (M::hypot(real, imag) / weight).min(1.));
    let bits = |t: super::Tuning| [t.cents, t.strength, t.shift, t.ratio].map(f64::to_bits);
    assert_eq!(
        bits(replay),
        bits(actual),
        "tuning lab must reproduce selected estimator"
    );
    rows.insert("tuning_spectra", f32_hash(&spectra, stop));
    rows.insert("tuning_salience", f32_hash(&saliences, stop));
    rows.insert("tuning_peak_indices", f64_hash(peaks));
    rows.insert("tuning_peak_values", f64_hash(peak_values));
    rows.insert("tuning_circular_vectors", f64_hash(vectors));
    rows.insert("tuning_accumulator", f64_hash([real, imag, weight]));
}

// Opt-in test-only bit witnesses. Existing V2 fingerprints and ordinary
// test output stay unchanged. Complete bounded arrays are independently
// rehashed by the cohort reader before their ULP differences are reported.
const CPU_WITNESS_LIMIT: usize = 16_384;

fn cpu_witness_enabled() -> bool {
    std::env::var("PIANINO_T18_CPU_NUMERIC_WITNESS").as_deref() == Ok("1")
}

fn cpu_witness_profile() {
    #[cfg(target_arch = "x86_64")]
    let runtime_avx2 = std::arch::is_x86_feature_detected!("avx2");
    #[cfg(not(target_arch = "x86_64"))]
    let runtime_avx2 = false;
    println!(
        "M1_T18_CPU_NUMERIC_PROFILE arch={} avx={} avx2={} fma={} runtime_avx2={}",
        std::env::consts::ARCH,
        cfg!(target_feature = "avx"),
        cfg!(target_feature = "avx2"),
        cfg!(target_feature = "fma"),
        runtime_avx2
    );
}

fn witness_f32(key: &str, values: &[f32]) {
    assert!(!values.is_empty() && values.len() <= CPU_WITNESS_LIMIT);
    for (index, chunk) in values.chunks(128).enumerate() {
        let encoded: String = chunk
            .iter()
            .map(|value| format!("{:08x}", value.to_bits()))
            .collect();
        println!(
            "M1_T18_CPU_NUMERIC_BITS {key} f32 {} {} {encoded}",
            values.len(),
            index * 128
        );
    }
}

fn witness_f64(key: &str, values: &[f64]) {
    assert!(!values.is_empty() && values.len() <= CPU_WITNESS_LIMIT);
    for (index, chunk) in values.chunks(128).enumerate() {
        let encoded: String = chunk
            .iter()
            .map(|value| format!("{:016x}", value.to_bits()))
            .collect();
        println!(
            "M1_T18_CPU_NUMERIC_BITS {key} f64 {} {} {encoded}",
            values.len(),
            index * 128
        );
    }
}

// Change only the identified pow2 expression while retaining every other
// native tuning operation. This is an intervention, never a runtime policy.
struct NumericPow2Only;
impl Math for NumericPow2Only {
    fn pow2(x: f64) -> f64 {
        Portable::pow2(x)
    }
}

#[test]
#[ignore = "cross-platform diagnostic; no original weights or inference"]
fn numeric_cross_platform_components() {
    match std::env::var("PIANINO_T18_CPU_NUMERIC_POLICY").as_deref() {
        Ok("portable-existing") => numeric_policy::<Portable>("portable-existing"),
        Ok("tuning-pow2-only") => numeric_policy::<NumericPow2Only>("tuning-pow2-only"),
        Ok("pcen-power-only") => numeric_policy::<Native>("pcen-power-only"),
        Ok("native") | Err(_) => numeric_policy::<Native>("native"),
        Ok(other) => panic!("Unknown test-only math policy: {other}"),
    }
}

fn numeric_policy<M: Math>(policy: &str) {
    let portable = policy == "portable-existing";
    let power_only = policy == "pcen-power-only";
    let tuning = portable || policy == "tuning-pow2-only";
    let stop = AtomicBool::new(false);
    let pcm: Vec<_> = (0..32000)
        .map(|i| (((i % 257) * 197) % 28000 - 14000) as f32 / 32768.)
        .collect();
    let mut rows = BTreeMap::new();
    rows.insert("pcm_input", f32_hash(&pcm, &stop));
    let tuned = if tuning {
        Plan::<M>::new(&stop)
            .unwrap()
            .estimate_validated(&pcm, &stop)
            .unwrap()
    } else {
        estimate(&pcm, &stop).unwrap()
    };
    let witness = cpu_witness_enabled();
    if witness {
        cpu_witness_profile();
        println!("M1_T18_CPU_NUMERIC_POLICY {policy}");
        witness_f64(
            "tuning_result",
            &[tuned.cents, tuned.strength, tuned.shift, tuned.ratio],
        );
    }
    rows.insert(
        "tuning_result",
        f64_hash([tuned.cents, tuned.strength, tuned.shift, tuned.ratio]),
    );

    tuning_stages::<M>(&pcm, &stop, &mut rows, tuned);
    let fft = Fft::new_with::<M>(N).unwrap();
    rows.insert(
        "fft_roots",
        f64_hash(fft.numeric_roots().iter().flat_map(|&(a, b)| [a, b])),
    );
    rows.insert(
        "fft_symmetric_window",
        f32_hash(fft.numeric_window(true), &stop),
    );
    rows.insert(
        "fft_periodic_window",
        f32_hash(fft.numeric_window(false), &stop),
    );
    let mut work = fft.scratch();
    fft.transform(&pcm, 0, true, &mut work, &stop).unwrap();
    rows.insert(
        "fft_first_frame",
        f64_hash(work.iter().flat_map(|&(a, b)| [a, b])),
    );
    let magnitude: Vec<_> = work[..fft.bins()]
        .iter()
        .map(|&(r, i)| (M::hypot(r, i) as f32).sqrt())
        .collect();
    rows.insert("fft_first_magnitude", f32_hash(&magnitude, &stop));
    if witness {
        witness_f32("fft_first_magnitude", &magnitude);
    }
    let fixed = resample::convert(&pcm, 16000., 15920., &stop).unwrap();
    rows.insert("fixed_ratio_pcm", f32_hash(&fixed, &stop));
    let controls = if portable {
        frontend::numeric_controls_portable(&pcm, &stop)
    } else if power_only {
        frontend::numeric_controls_power_only(&pcm, &stop)
    } else {
        frontend::numeric_controls(&pcm, &stop)
    };
    for (key, values) in controls.unwrap() {
        assert!(rows.insert(key, f32_hash(&values, &stop)).is_none());
        if witness && matches!(key, "fixed_log_input" | "fixed_pcen" | "fixed_standardise") {
            witness_f32(key, &values);
        }
    }

    // Standalone math operations receive identical rational operands,
    // unlike a downstream operation after an already divergent transform.
    let samples: Vec<_> = (1..=2048).map(|i| black_box(i as f64 / 256.)).collect();
    rows.insert(
        "math_sin_cos",
        f64_hash(samples.iter().flat_map(|&x| {
            let (s, c) = M::sin_cos(x * TAU / 8.);
            [s, c]
        })),
    );
    rows.insert("math_log2", f64_hash(samples.iter().map(|&x| M::log2(x))));
    rows.insert(
        "math_powf64",
        f64_hash(samples.iter().map(|&x| M::pow2(x - 4.))),
    );
    rows.insert(
        "math_atan2",
        f64_hash(samples.iter().map(|&x| M::atan2(x, 4. - x))),
    );
    rows.insert(
        "math_hypot",
        f64_hash(samples.iter().map(|&x| M::hypot(x, 4. - x))),
    );
    rows.insert(
        "math_hypot_ordered_candidate",
        f64_hash(samples.iter().map(|&x| {
            let y = 4. - x;
            (x * x + y * y).sqrt()
        })),
    );
    let values: Vec<_> = samples.iter().map(|&x| x as f32).collect();
    let log: Vec<_> = values
        .iter()
        .map(|&x| {
            if portable {
                frontend::numeric_portable_primitives(x)[0]
            } else {
                x.ln()
            }
        })
        .collect();
    let exp: Vec<_> = values
        .iter()
        .map(|&x| {
            if portable {
                frontend::numeric_portable_primitives(x)[1]
            } else {
                (x - 4.).exp()
            }
        })
        .collect();
    let power: Vec<_> = values
        .iter()
        .map(|&x| {
            if portable || power_only {
                frontend::numeric_portable_primitives(x)[2]
            } else {
                x.powf(0.98)
            }
        })
        .collect();
    rows.insert("math_ln32", f32_hash(&log, &stop));
    rows.insert("math_exp32", f32_hash(&exp, &stop));
    rows.insert("math_powf32", f32_hash(&power, &stop));

    let harmonic: Vec<_> = (0..6)
        .map(|n| {
            if portable {
                M::harmonic_weight(n)
            } else {
                black_box(0.85f32).powi(n)
            }
        })
        .collect();
    let harmonic_ordered: Vec<_> = (0..6).map(|n| ordered_power(black_box(0.85), n)).collect();
    rows.insert("math_harmonic_powi", f32_hash(&harmonic, &stop));
    rows.insert(
        "math_harmonic_ordered_candidate",
        f32_hash(&harmonic_ordered, &stop),
    );
    rows.insert(
        "math_pcen_tail",
        f64_hash([0.025 * black_box(0.975f64).powi(200)]),
    );

    if witness {
        for (key, values) in [
            ("math_ln32", log.as_slice()),
            ("math_exp32", exp.as_slice()),
            ("math_powf32", power.as_slice()),
            ("math_harmonic_powi", harmonic.as_slice()),
            (
                "math_harmonic_ordered_candidate",
                harmonic_ordered.as_slice(),
            ),
        ] {
            witness_f32(key, values);
        }
        witness_f64(
            "math_sin_cos",
            &samples
                .iter()
                .flat_map(|&x| {
                    let (s, c) = M::sin_cos(x * TAU / 8.);
                    [s, c]
                })
                .collect::<Vec<_>>(),
        );
        witness_f64(
            "math_log2",
            &samples.iter().map(|&x| M::log2(x)).collect::<Vec<_>>(),
        );
        witness_f64(
            "math_powf64",
            &samples.iter().map(|&x| M::pow2(x - 4.)).collect::<Vec<_>>(),
        );
        witness_f64(
            "math_atan2",
            &samples
                .iter()
                .map(|&x| M::atan2(x, 4. - x))
                .collect::<Vec<_>>(),
        );
        witness_f64(
            "math_hypot",
            &samples
                .iter()
                .map(|&x| M::hypot(x, 4. - x))
                .collect::<Vec<_>>(),
        );
        witness_f64(
            "math_hypot_ordered_candidate",
            &samples
                .iter()
                .map(|&x| {
                    let y = 4. - x;
                    (x * x + y * y).sqrt()
                })
                .collect::<Vec<_>>(),
        );
        witness_f64("math_pcen_tail", &[0.025 * black_box(0.975f64).powi(200)]);
    }

    // No tolerances masquerading as exactness: actual and alternative
    // fingerprints are both kept. The reviewer checks each independently.
    println!("M1_NUMERIC_PROOF_V2_BEGIN");
    for (key, digest) in rows {
        println!("M1_NUMERIC_PROOF_V2 {key} {digest}");
    }
    println!("M1_NUMERIC_PROOF_V2_END");
}
