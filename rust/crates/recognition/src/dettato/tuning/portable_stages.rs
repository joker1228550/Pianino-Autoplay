//! Localize remaining active-tuning differences using the actual immutable
//! plan, not an independently reconstructed set of coefficients.
use super::*;
use crate::dettato::{checkpoint, resample, tuning_math::Portable};
use pianino_midi::project_file::sha256;
use std::collections::BTreeMap;

fn h64(values: impl IntoIterator<Item = f64>) -> String {
    let mut data = Vec::new();
    for value in values {
        assert!(value.is_finite());
        data.extend(value.to_bits().to_le_bytes());
    }
    sha256(&data).iter().map(|n| format!("{n:02x}")).collect()
}

fn h32(values: &[f32], stop: &AtomicBool) -> String {
    checkpoint::pcm_digest(values, stop)
        .unwrap()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect()
}

fn rows_json(rows: BTreeMap<&str, String>) -> String {
    rows.iter()
        .map(|(k, v)| format!(r#""{k}":"{v}""#))
        .collect::<Vec<_>>()
        .join(",")
}

fn plan_rows<M: Math>(plan: &Plan<M>, stop: &AtomicBool) -> String {
    let mut r = BTreeMap::new();
    r.insert("grid", h64(plan.grid.iter().copied()));
    r.insert(
        "tap_indices",
        h64(plan.taps.iter().flat_map(|row| {
            std::iter::once(row.len() as f64).chain(row.iter().map(|x| x.0 as f64))
        })),
    );
    r.insert(
        "tap_fractions",
        h32(
            &plan
                .taps
                .iter()
                .flatten()
                .map(|x| x.1)
                .collect::<Vec<_>>(),
            stop,
        ),
    );
    r.insert(
        "tap_weights",
        h32(
            &plan
                .taps
                .iter()
                .flatten()
                .map(|x| x.2)
                .collect::<Vec<_>>(),
            stop,
        ),
    );
    r.insert(
        "fft_roots",
        h64(plan.fft.numeric_roots().iter().flat_map(|&(a, b)| [a, b])),
    );
    r.insert("window", h32(plan.fft.numeric_window(true), stop));
    rows_json(r)
}

fn replay<M: Math>(plan: &Plan<M>, pcm: &[f32], stop: &AtomicBool) -> String {
    let mut work = plan.fft.scratch();
    let mut spectrum = vec![0.; plan.fft.bins()];
    let mut salience = vec![0.; plan.grid.len()];
    let mut complex = Vec::new();
    let mut spectra = Vec::new();
    let mut saliences = Vec::new();
    let mut peak_indices = Vec::new();
    let mut peak_values = Vec::new();
    let mut vectors = Vec::new();
    let (mut real, mut imag, mut weight) = (0., 0., 0.);
    for start in (0..=pcm.len() - N).step_by(HOP) {
        plan.fft
            .transform(pcm, start as isize, true, &mut work, stop)
            .unwrap();
        if start == 0 {
            complex.extend(work.iter().flat_map(|&(r, i)| [r, i]));
        }
        for (dst, &(r, i)) in spectrum.iter_mut().zip(&work) {
            *dst = (M::hypot(r, i) as f32).sqrt();
        }
        spectra.extend_from_slice(&spectrum);
        for (dst, row) in salience.iter_mut().zip(&plan.taps) {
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
                let cents = (plan.grid[i + 1] + 5. * f64::from(d) + 50.).rem_euclid(100.) - 50.;
                let (s, c) = M::sin_cos(TAU * cents / 100.);
                peak_indices.extend([start as f64, (i + 1) as f64]);
                peak_values.extend([f64::from(b), f64::from(d), cents]);
                vectors.extend([s, c]);
                real += f64::from(b) * c;
                imag += f64::from(b) * s;
                weight += f64::from(b);
            }
        }
    }
    assert!(weight > 0.);
    let cents = (M::atan2(imag, real) * 100. / TAU + 50.).rem_euclid(100.) - 50.;
    let replay = result_with::<M>(cents, (M::hypot(real, imag) / weight).min(1.));
    let actual = plan.estimate_validated(pcm, stop).unwrap();
    let bits = |t: Tuning| [t.cents, t.strength, t.shift, t.ratio].map(f64::to_bits);
    assert_eq!(bits(replay), bits(actual), "stage replay differs from estimator");
    let r = BTreeMap::from([
        ("first_complex", h64(complex)),
        ("spectra", h32(&spectra, stop)),
        ("salience", h32(&saliences, stop)),
        ("peak_indices", h64(peak_indices)),
        ("peak_values", h64(peak_values)),
        ("vectors", h64(vectors)),
        ("accumulator", h64([real, imag, weight])),
        (
            "result",
            h64([actual.cents, actual.strength, actual.shift, actual.ratio]),
        ),
    ]);
    rows_json(r)
}

#[test]
#[ignore = "cross-OS active tuning boundaries, no model or user recording"]
fn measured_portable_tuning_boundaries() {
    let stop = AtomicBool::new(false);
    let native = native_plan(&stop).unwrap();
    let portable = Plan::<Portable>::new(&stop).unwrap();
    let plans = format!(
        r#"{{"native":{{{}}},"portable":{{{}}}}}"#,
        plan_rows(native, &stop),
        plan_rows(&portable, &stop)
    );
    let mut cases = Vec::new();
    for (rate, frames, hz) in [(16000u32, 32000usize, 433), (44100, 88200, 448)] {
        let source = portable_study::tone(rate, frames, hz);
        let mono = resample::convert(&source, f64::from(rate), 16000., &stop).unwrap();
        let a = replay(native, &mono, &stop);
        let b = replay(&portable, &mono, &stop);
        assert_eq!(b, replay(&portable, &mono, &stop));
        let fixed = resample::convert(&mono, 16000., 15920., &stop).unwrap();
        cases.push(format!(
            r#"{{"rate":{rate},"frames":{frames},"frequency":{hz},"source":"{}","mono":"{}","fixed_ratio_pcm":"{}","native":{{{a}}},"portable":{{{b}}}}}"#,
            h32(&source, &stop),
            h32(&mono, &stop),
            h32(&fixed, &stop)
        ));
    }
    println!(
        r#"M1_TUNING_BOUNDARIES {{"schema":"pianino-dettato-tuning-boundaries-v1","plans":{plans},"cases":[{}],"replay_exact":true,"repeatable":true,"inference":false,"promoted":false,"release_accepted":false}}"#,
        cases.join(",")
    );
}
