use super::super::{Config, Features, FrontendMath, HOP, NativeMath, Plan, portable, validate_pcm};
use super::{TableSplit, table_log};
use crate::dettato::{checkpoint, resample, transcriber};
use std::{hint::black_box, sync::atomic::AtomicBool};

struct TableFused;
impl FrontendMath for TableFused {
    fn ln(x: f32) -> f32 {
        table_log::<true>(x)
    }
}

fn inputs() -> Vec<f32> {
    let mut state = 0x71a2_193fu32;
    (0..131072)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            black_box(f32::from_bits(1 + state % 0x7f7f_ffff))
        })
        .collect()
}

fn close(a: f32, b: f32) {
    if a == b {
        return;
    }
    assert!(a.is_finite() && b.is_finite());
    assert_eq!(a.is_sign_negative(), b.is_sign_negative());
    assert!(a.to_bits().abs_diff(b.to_bits()) <= 1, "{a:e} != {b:e}");
}

#[test]
fn table_log_accuracy_and_special_values() {
    for x in inputs().into_iter().chain(
        [
            1,
            0x007f_ffff,
            0x0080_0000,
            0x3f7f_ffff,
            0x3f80_0000,
            0x3f80_0001,
            0x7f7f_ffff,
        ]
        .map(f32::from_bits),
    ) {
        let reference = f64::from(x).ln() as f32;
        close(table_log::<false>(x), reference);
        close(table_log::<true>(x), reference);
    }
    for f in [table_log::<false>, table_log::<true>] {
        assert_eq!(f(1.).to_bits(), 0);
        assert_eq!(f(-0.), f32::NEG_INFINITY);
        assert_eq!(f(f32::INFINITY), f32::INFINITY);
        assert!(f(-1.).is_nan() && f(f32::NAN).is_nan());
    }
}

fn hash(pcm: &[f32], stop: &AtomicBool) -> String {
    checkpoint::pcm_digest(pcm, stop)
        .unwrap()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect()
}

fn result(native: &[f32], candidate: &[f32], stop: &AtomicBool) -> String {
    assert_eq!(native.len(), candidate.len());
    let changed = native
        .iter()
        .zip(candidate)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    let max_ulp = native
        .iter()
        .zip(candidate)
        .map(|(&a, &b)| {
            assert!(a.is_finite() && b.is_finite());
            assert_eq!(a.is_sign_negative(), b.is_sign_negative());
            a.to_bits().abs_diff(b.to_bits())
        })
        .max()
        .unwrap_or(0);
    format!(
        r#"{{"sha256":"{}","changed":{changed},"max_ulp":{max_ulp}}}"#,
        hash(candidate, stop)
    )
}

fn lane<M: FrontendMath>(plan: &Plan, pcm: &[f32], stop: &AtomicBool) -> Features {
    validate_pcm(pcm, HOP, stop).unwrap();
    plan.compute_validated_with::<M>(pcm, stop).unwrap()
}

#[test]
#[ignore = "compare log compatibility on actual padded LaneNet windows without weights"]
fn measured_historical_log_compatibility() {
    let stop = AtomicBool::new(false);
    let values = inputs();
    let native: Vec<_> = values.iter().map(|&x| x.ln()).collect();
    let split: Vec<_> = values.iter().map(|&x| table_log::<false>(x)).collect();
    let fused: Vec<_> = values.iter().map(|&x| table_log::<true>(x)).collect();
    let wide: Vec<_> = values.iter().map(|&x| portable::portable_ln(x)).collect();
    let primitive = format!(
        r#"{{"values":{},"input":"{}","native":"{}","split":{},"fused":{},"wide":{}}}"#,
        values.len(),
        hash(&values, &stop),
        hash(&native, &stop),
        result(&native, &split, &stop),
        result(&native, &fused, &stop),
        result(&native, &wide, &stop)
    );
    let plan = Plan::new(&Config::default()).unwrap();
    let mut cases = Vec::new();
    for (rate, frames) in [(16000u32, 32000usize), (44100, 44100)] {
        let source: Vec<_> = (0..frames)
            .map(|i| {
                let x = (((i % 257) as i32 * 197) % 28000 - 14000) as f32 / 32768.;
                if i / (rate as usize / 4) % 2 == 0 {
                    x
                } else {
                    x * 0.125
                }
            })
            .collect();
        let mono = resample::convert(&source, f64::from(rate), 16000., &stop).unwrap();
        let mut windows = Vec::new();
        transcriber::average(&mono, &stop, |start, padded, output| {
            let native = lane::<NativeMath>(&plan, padded, &stop);
            let split = lane::<TableSplit>(&plan, padded, &stop);
            let fused = lane::<TableFused>(&plan, padded, &stop);
            let wide = lane::<portable::AllPortable>(&plan, padded, &stop);
            let power = hash(native.extended_power(), &stop);
            for maps in [&split, &fused, &wide] {
                assert_eq!(hash(maps.extended_power(), &stop), power);
            }
            // The callback only exercises the exact production window
            // scheduler. Zero dummy probabilities are not a neural result.
            output.fill([[0.; 88]; 6]);
            let base = native.log_power();
            windows.push(format!(
                r#"{{"start":{start},"padded_pcm":"{}","power":"{power}","values":{},"native":"{}","split":{},"fused":{},"wide":{}}}"#,
                hash(padded, &stop),
                base.len(),
                hash(base, &stop),
                result(base, split.log_power(), &stop),
                result(base, fused.log_power(), &stop),
                result(base, wide.log_power(), &stop)
            ));
            Ok(())
        })
        .unwrap();
        cases.push(format!(
            r#"{{"rate":{rate},"frames":{frames},"mono_frames":{},"source":"{}","mono":"{}","windows":[{}]}}"#,
            mono.len(),
            hash(&source, &stop),
            hash(&mono, &stop),
            windows.join(",")
        ));
    }
    println!(
        r#"M1_LOG_COMPAT {{"schema":"pianino-dettato-log-compat-v1","primitive":{primitive},"cases":[{}],"inference":false,"promoted":false,"release_accepted":false}}"#,
        cases.join(",")
    );
}

#[cfg(feature = "frontend-research")]
#[test]
fn historical_log_selection_is_lane_local_and_matches_test_oracle() {
    let stop = AtomicBool::new(false);
    let pcm: Vec<_> = (0..3200)
        .map(|i| ((i * 31) % 257) as f32 / 256. - 0.5)
        .collect();
    let ordinary = Plan::new(&Config::default()).unwrap();
    let mut research = Plan::new(&Config::default()).unwrap();
    research.select_historical_log_research();
    let native = ordinary.compute(&pcm, &stop).unwrap();
    let selected = research.compute(&pcm, &stop).unwrap();
    let oracle = lane::<TableSplit>(&ordinary, &pcm, &stop);
    assert_eq!(selected.log_power(), oracle.log_power());
    assert_eq!(selected.extended_power(), native.extended_power());
    assert!(research.compute_grouper(&pcm, &stop).is_err());
    assert_eq!(
        ordinary.compute(&pcm, &stop).unwrap().log_power(),
        native.log_power()
    );
}
