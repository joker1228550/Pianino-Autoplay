//! Test-only independent numeric controls. Never alters the decoder or
//! its math policy. Use exact generated PCM and fixed inputs on both OS.
use super::super::{checkpoint, frontend, resample, spectral::Fft};
use super::{N, estimate};
use pianino_midi::project_file::sha256;
use std::{
    collections::BTreeMap, f64::consts::TAU, hint::black_box, sync::atomic::AtomicBool,
};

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

#[test]
#[ignore = "cross-platform diagnostic; no original weights or inference"]
fn numeric_cross_platform_components() {
    let stop = AtomicBool::new(false);
    let pcm: Vec<_> = (0..32000)
        .map(|i| (((i % 257) * 197) % 28000 - 14000) as f32 / 32768.)
        .collect();
    let mut rows = BTreeMap::new();
    rows.insert("pcm_input", f32_hash(&pcm, &stop));
    let tuned = estimate(&pcm, &stop).unwrap();
    rows.insert(
        "tuning_result",
        f64_hash([tuned.cents, tuned.strength, tuned.shift, tuned.ratio]),
    );

    let fft = Fft::new(N).unwrap();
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
        .map(|&(r, i)| (r.hypot(i) as f32).sqrt())
        .collect();
    rows.insert("fft_first_magnitude", f32_hash(&magnitude, &stop));
    let fixed = resample::convert(&pcm, 16000., 15920., &stop).unwrap();
    rows.insert("fixed_ratio_pcm", f32_hash(&fixed, &stop));
    for (key, values) in frontend::numeric_controls(&pcm, &stop).unwrap() {
        assert!(rows.insert(key, f32_hash(&values, &stop)).is_none());
    }

    // Standalone math operations receive identical rational operands,
    // unlike a downstream operation after an already divergent transform.
    let samples: Vec<_> = (1..=2048).map(|i| black_box(i as f64 / 256.)).collect();
    rows.insert(
        "math_sin_cos",
        f64_hash(samples.iter().flat_map(|&x| {
            let (s, c) = (x * TAU / 8.).sin_cos();
            [s, c]
        })),
    );
    rows.insert("math_log2", f64_hash(samples.iter().map(|&x| x.log2())));
    rows.insert(
        "math_powf64",
        f64_hash(samples.iter().map(|&x| 2f64.powf(x - 4.))),
    );
    rows.insert(
        "math_atan2",
        f64_hash(samples.iter().map(|&x| x.atan2(4. - x))),
    );
    rows.insert(
        "math_hypot",
        f64_hash(samples.iter().map(|&x| x.hypot(4. - x))),
    );
    rows.insert(
        "math_hypot_ordered_candidate",
        f64_hash(samples.iter().map(|&x| {
            let y = 4. - x;
            (x * x + y * y).sqrt()
        })),
    );
    let values: Vec<_> = samples.iter().map(|&x| x as f32).collect();
    let log: Vec<_> = values.iter().map(|&x| x.ln()).collect();
    let exp: Vec<_> = values.iter().map(|&x| (x - 4.).exp()).collect();
    let power: Vec<_> = values.iter().map(|&x| x.powf(0.98)).collect();
    rows.insert("math_ln32", f32_hash(&log, &stop));
    rows.insert("math_exp32", f32_hash(&exp, &stop));
    rows.insert("math_powf32", f32_hash(&power, &stop));

    let harmonic: Vec<_> = (0..6).map(|n| black_box(0.85f32).powi(n)).collect();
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

    // No tolerances masquerading as exactness: actual and alternative
    // fingerprints are both kept. The reviewer checks each independently.
    println!("M1_NUMERIC_PROOF_V1_BEGIN");
    for (key, digest) in rows {
        println!("M1_NUMERIC_PROOF_V1 {key} {digest}");
    }
    println!("M1_NUMERIC_PROOF_V1_END");
}
