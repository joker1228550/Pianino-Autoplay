//! Fixed-input tuning and immutable plan reuse study. No weights, source
//! recordings, queue, inference or historical tolerance changes.
use super::*;
use crate::dettato::{checkpoint, resample, tuning_math::Portable};
use std::{hint::black_box, time::Instant};

fn bits(t: Tuning) -> [u64; 4] {
    [t.cents, t.strength, t.shift, t.ratio].map(f64::to_bits)
}

fn hash(pcm: &[f32], stop: &AtomicBool) -> String {
    checkpoint::pcm_digest(pcm, stop)
        .unwrap()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect()
}

// A rational integer oscillator, not a platform-native sin fixture.
// Sample values have exact binary denominators on every OS.
pub(super) fn tone(rate: u32, frames: usize, frequency: u32) -> Vec<f32> {
    if frequency == 0 {
        return vec![0.; frames];
    }
    let rate = i64::from(rate);
    (0..frames)
        .map(|i| {
            let phase = (i as i64 * i64::from(frequency)) % rate;
            let value = if 2 * phase < rate {
                4 * phase - rate
            } else {
                3 * rate - 4 * phase
            };
            (value * 10000 / rate) as f32 / 32768.
        })
        .collect()
}

fn retuned(pcm: &[f32], t: Tuning, stop: &AtomicBool) -> Vec<f32> {
    if t.ratio == 1. {
        pcm.to_vec()
    } else {
        resample::convert(pcm, 16000., 16000. / t.ratio, stop).unwrap()
    }
}

fn receipt(t: Tuning, pcm: &[f32], stop: &AtomicBool) -> String {
    let b = bits(t);
    format!(
        r#"{{"tuning_bits":["{:016x}","{:016x}","{:016x}","{:016x}"],"retuned_frames":{},"retuned_pcm":"{}"}}"#,
        b[0],
        b[1],
        b[2],
        b[3],
        pcm.len(),
        hash(pcm, stop)
    )
}

#[test]
fn immutable_native_plan_is_reused_without_recording_state() {
    use std::sync::atomic::Ordering;

    let stop = AtomicBool::new(false);
    let first = native_plan(&stop).unwrap();
    let fresh = Plan::<Native>::new(&stop).unwrap();
    for hz in [433, 448, 440, 0, 433] {
        let pcm = tone(16000, 16000, hz);
        let cached = estimate(&pcm, &stop).unwrap();
        assert_eq!(
            bits(cached),
            bits(fresh.estimate_validated(&pcm, &stop).unwrap())
        );
    }
    assert!(std::ptr::eq(first, native_plan(&stop).unwrap()));
    stop.store(true, Ordering::Release);
    assert!(native_plan(&stop).is_err());
    assert_eq!(estimate(&[0.; N], &stop).unwrap_err(), crate::CANCELLED);
}

#[test]
#[ignore = "bounded cross-OS tuning and plan reuse measurement"]
fn measured_portable_tuning_and_plan_reuse() {
    let stop = AtomicBool::new(false);
    let candidate = Plan::<Portable>::new(&stop).unwrap();
    let mut rows = Vec::new();
    for (id, rate, frames, hz, active) in [
        ("flat-16k", 16000, 32000, 433, true),
        ("sharp-44100", 44100, 88200, 448, true),
        ("reference-48000", 48000, 96000, 440, false),
        ("silence-16k", 16000, 32000, 0, false),
        ("short-16k", 16000, 2048, 440, false),
    ] {
        let source = tone(rate, frames, hz);
        let mono = resample::convert(&source, f64::from(rate), 16000., &stop).unwrap();
        let native = estimate(&mono, &stop).unwrap();
        let portable = candidate.estimate_validated(&mono, &stop).unwrap();
        assert_eq!(
            bits(portable),
            bits(candidate.estimate_validated(&mono, &stop).unwrap())
        );
        assert_eq!(native.ratio != 1., active, "{id}: {native:?}");
        assert_eq!(portable.ratio != 1., active, "{id}: {portable:?}");
        let cents_delta = (native.cents - portable.cents).abs();
        let strength_delta = (native.strength - portable.strength).abs();
        assert!(cents_delta < 0.001 && strength_delta < 0.00001);
        if active {
            let reference = 1200. * (f64::from(hz) / 440.).log2();
            assert!((portable.cents - reference).abs() < 2., "{id}");
        }
        let a = retuned(&mono, native, &stop);
        let b = retuned(&mono, portable, &stop);
        assert_eq!(a.len(), b.len(), "{id}");
        assert_eq!(
            hash(&b, &stop),
            hash(&retuned(&mono, portable, &stop), &stop)
        );
        let max_delta = a
            .iter()
            .zip(&b)
            .map(|(&x, &y)| (f64::from(x) - f64::from(y)).abs())
            .fold(0., f64::max);
        assert!(max_delta < 0.0001, "{id}: {max_delta}");
        rows.push(format!(
            r#"{{"id":"{id}","rate":{rate},"frames":{frames},"frequency":{hz},"active":{active},"source_pcm":"{}","mono_pcm":"{}","mono_frames":{},"native":{},"portable":{},"cents_delta":{cents_delta},"strength_delta":{strength_delta},"pcm_max_abs":{max_delta}}}"#,
            hash(&source, &stop),
            hash(&mono, &stop),
            mono.len(),
            receipt(native, &a, &stop),
            receipt(portable, &b, &stop)
        ));
    }

    let pcm = tone(16000, 16000, 448);
    let cached = native_plan(&stop).unwrap();
    let expected = bits(estimate(&pcm, &stop).unwrap());
    let mut build_ns = Vec::new();
    let mut fresh_ns = Vec::new();
    let mut cached_ns = Vec::new();
    for trial in 0..7 {
        for reuse in if trial % 2 == 0 {
            [false, true]
        } else {
            [true, false]
        } {
            let start = Instant::now();
            let actual = if reuse {
                cached.estimate_validated(black_box(&pcm), &stop).unwrap()
            } else {
                let plan = Plan::<Native>::new(&stop).unwrap();
                build_ns.push(start.elapsed().as_nanos());
                plan.estimate_validated(black_box(&pcm), &stop).unwrap()
            };
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(bits(actual), expected);
            if reuse {
                cached_ns.push(elapsed);
            } else {
                fresh_ns.push(elapsed);
            }
        }
    }
    build_ns.sort_unstable();
    fresh_ns.sort_unstable();
    cached_ns.sort_unstable();
    println!(
        r#"M1_TUNING_STUDY {{"schema":"pianino-dettato-tuning-study-v1","cases":[{}],"plan":{{"trials":7,"build_median_ns":{},"fresh_median_ns":{},"cached_median_ns":{},"exact":true}},"repeatable":true,"native_resampler":true,"inference":false,"promoted":false,"release_accepted":false}}"#,
        rows.join(","),
        build_ns[3],
        fresh_ns[3],
        cached_ns[3]
    );
}

#[cfg(test)]
#[path = "real_recordings.rs"]
mod real_recordings;
