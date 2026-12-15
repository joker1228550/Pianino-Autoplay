//! Research-only fixed-input accuracy and frontend A/B tests.
use super::portable::{AllPortable, portable_denominator, portable_exp, portable_ln};
use super::*;
use crate::dettato::{checkpoint, resample};

struct LogOnly;
impl FrontendMath for LogOnly {
    fn ln(x: f32) -> f32 {
        portable_ln(x)
    }
}

struct PowerOnly;
impl FrontendMath for PowerOnly {
    fn denominator(x: f32) -> f32 {
        portable_denominator(x)
    }
}

fn close(actual: f32, reference: f32) {
    if actual == reference {
        return;
    }
    assert!(actual.is_finite() && reference.is_finite());
    assert_eq!(actual.is_sign_negative(), reference.is_sign_negative());
    assert!(
        actual.to_bits().abs_diff(reference.to_bits()) <= 1,
        "{actual:e} != {reference:e}"
    );
}

#[test]
fn bounded_math_candidate_agrees_with_independent_wide_reference() {
    let mut state = 0x71a2_193fu32;
    for bits in [
        1,
        0x007f_ffff,
        0x0080_0000,
        0x3f7f_ffff,
        0x3f80_0000,
        0x3f80_0001,
        0x7f7f_ffff,
    ] {
        let x = f32::from_bits(bits);
        close(portable_ln(x), f64::from(x).ln() as f32);
        close(
            portable_denominator(x),
            f64::from(x).powf(f64::from(0.98f32)) as f32,
        );
    }
    for _ in 0..32768 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let x = f32::from_bits(state & 0x7fff_ffff);
        if x > 0. && x.is_finite() {
            close(portable_ln(x), f64::from(x).ln() as f32);
            close(
                portable_denominator(x),
                f64::from(x).powf(f64::from(0.98f32)) as f32,
            );
        }
        let y = (f64::from(state >> 8) / 16777216. * 210. - 110.) as f32;
        close(portable_exp(y), f64::from(y).exp() as f32);
    }
    assert_eq!(portable_ln(1.).to_bits(), 0);
    assert_eq!(portable_ln(0.), f32::NEG_INFINITY);
    assert!(portable_ln(-1.).is_nan());
    assert!(portable_ln(f32::NAN).is_nan());
    assert_eq!(portable_exp(f32::NEG_INFINITY), 0.);
    assert_eq!(portable_exp(f32::INFINITY), f32::INFINITY);
    assert_eq!(portable_denominator(0.), 0.);
    assert!(portable_denominator(-1.).is_nan());
}

fn hash(values: &[f32], stop: &AtomicBool) -> String {
    checkpoint::pcm_digest(values, stop)
        .unwrap()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect()
}

fn difference(a: &[f32], b: &[f32]) -> (usize, f64) {
    assert_eq!(a.len(), b.len());
    let mut count = 0;
    let mut max = 0f64;
    for (&x, &y) in a.iter().zip(b) {
        assert!(x.is_finite() && y.is_finite());
        count += usize::from(x.to_bits() != y.to_bits());
        max = max.max((f64::from(x) - f64::from(y)).abs());
    }
    (count, max)
}

struct Baseline {
    power: String,
    log: Vec<f32>,
    group: Vec<f32>,
}

fn candidate<M: FrontendMath>(
    plan: &Plan,
    pcm: &[f32],
    base: &Baseline,
    stop: &AtomicBool,
) -> String {
    let raw = plan.compute_validated_with::<M>(pcm, stop).unwrap();
    assert_eq!(hash(raw.extended_power(), stop), base.power);
    let log = hash(raw.log_power(), stop);
    let (log_changed, log_max) = difference(raw.log_power(), &base.log);
    let group = raw.into_grouper_with::<M>(stop).unwrap();
    let group_hash = hash(group.log_power(), stop);
    let (group_changed, group_max) = difference(group.log_power(), &base.group);
    format!(
        r#"{{"power":"{}","log":"{log}","group":"{group_hash}","log_changed":{log_changed},"group_changed":{group_changed},"log_max_abs":{log_max},"group_max_abs":{group_max}}}"#,
        base.power
    )
}

#[test]
#[ignore = "same-input cross-platform candidate study, no weights or inference"]
fn measured_frontend_math_candidates() {
    let stop = AtomicBool::new(false);
    let plan = Plan::new(&Config::default()).unwrap();
    let mut rows = Vec::new();
    for (rate, frames) in [(16000u32, 32000usize), (44100, 132300)] {
        let source: Vec<_> = (0..frames)
            .map(|i| (((i % 257) as i32 * 197) % 28000 - 14000) as f32 / 32768.)
            .collect();
        let mono = resample::convert(&source, f64::from(rate), 16000., &stop).unwrap();
        let raw = plan.compute(&mono, &stop).unwrap();
        let power = hash(raw.extended_power(), &stop);
        let log = raw.log_power().to_vec();
        let group = raw.into_grouper(&stop).unwrap().log_power().to_vec();
        let base = Baseline { power, log, group };
        let native = candidate::<NativeMath>(&plan, &mono, &base, &stop);
        let log = candidate::<LogOnly>(&plan, &mono, &base, &stop);
        let denom = candidate::<PowerOnly>(&plan, &mono, &base, &stop);
        let both = candidate::<AllPortable>(&plan, &mono, &base, &stop);
        assert_eq!(both, candidate::<AllPortable>(&plan, &mono, &base, &stop));
        rows.push(format!(
            r#"{{"rate":{rate},"frames":{frames},"mono_frames":{},"source_pcm":"{}","mono_pcm":"{}","values":{},"policies":{{"native":{native},"log_only":{log},"power_only":{denom},"all_portable":{both}}}}}"#,
            mono.len(),
            hash(&source, &stop),
            hash(&mono, &stop),
            base.log.len()
        ));
    }
    println!(
        r#"M1_FRONTEND_MATH_STUDY {{"schema":"pianino-dettato-frontend-math-study-v1","scope":"fixed-clock-unpadded-no-retune","cases":[{}],"repeatable":true,"inference":false,"promoted":false,"release_accepted":false}}"#,
        rows.join(",")
    );
}

#[cfg(feature = "frontend-research")]
#[test]
fn research_selection_is_local_to_the_explicit_plan() {
    let stop = AtomicBool::new(false);
    let pcm: Vec<_> = (0..3200)
        .map(|i| ((i * 31) % 257) as f32 / 256. - 0.5)
        .collect();
    let ordinary = Plan::new(&Config::default()).unwrap();
    let mut selected = Plan::new(&Config::default()).unwrap();
    selected.select_portable_research();
    let native = ordinary.compute(&pcm, &stop).unwrap();
    let native_oracle = ordinary
        .compute_validated_with::<NativeMath>(&pcm, &stop)
        .unwrap();
    assert_eq!(native.log_power(), native_oracle.log_power());
    let changed = selected.compute(&pcm, &stop).unwrap();
    let oracle = ordinary
        .compute_validated_with::<AllPortable>(&pcm, &stop)
        .unwrap();
    assert_eq!(changed.log_power(), oracle.log_power());
    assert_eq!(changed.extended_power(), native.extended_power());
    let group = selected.compute_grouper(&pcm, &stop).unwrap();
    let group_oracle = oracle.into_grouper_with::<AllPortable>(&stop).unwrap();
    assert_eq!(group.log_power(), group_oracle.log_power());
    assert_eq!(
        ordinary.compute(&pcm, &stop).unwrap().log_power(),
        native.log_power()
    );
}
