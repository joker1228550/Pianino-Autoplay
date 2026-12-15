//! Research-only comparison with Arm's MIT-licensed scalar logf.
//! Pinned source and modifications: see recognition/NOTICE.md.
//! Neither candidate can be selected in the ordinary inference engine.
//
// Copyright (c) 2017-2018, Arm Limited.
// SPDX-License-Identifier: MIT
//
// Permission is hereby granted, free of charge, to any person obtaining
// a copy of this software and associated documentation files (the
// "Software"), to deal in the Software without restriction, including
// without limitation the rights to use, copy, modify, merge, publish,
// distribute, sublicense, and/or sell copies of the Software, and to
// permit persons to whom the Software is furnished to do so, subject to
// the following conditions:
//
// The above copyright notice and this permission notice shall be included
// in all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
// OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
// MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
// IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
// CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
// TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
// SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
use super::*;
use crate::dettato::{checkpoint, resample, transcriber};
use std::hint::black_box;

const TABLE: [(u64, u64); 16] = [
    (0x3ff6_61ec_79f8_f3be, 0xbfd5_7bf7_808c_aade),
    (0x3ff5_71ed_4aaf_883d, 0xbfd2_bef0_a7c0_6ddb),
    (0x3ff4_9539_f0f0_10b0, 0xbfd0_1eae_7f51_3a67),
    (0x3ff3_c995_b0b8_0385, 0xbfcb_31d8_a682_24e9),
    (0x3ff3_0d19_0c88_64a5, 0xbfc6_574f_0ac0_7758),
    (0x3ff2_5e22_7b0b_8ea0, 0xbfc1_aa2b_c79c_8100),
    (0x3ff1_bb4a_4a1a_343f, 0xbfba_4e76_ce8c_0e5e),
    (0x3ff1_2358_f08a_e5ba, 0xbfb1_973c_5a61_1ccc),
    (0x3ff0_953f_4199_00a7, 0xbfa2_52f4_38e1_0c1e),
    (0x3ff0_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x3fee_608c_fd9a_47ac, 0x3faa_a5aa_5df2_5984),
    (0x3fec_a4b3_1f02_6aa0, 0x3fbc_5e53_aa36_2eb4),
    (0x3feb_2036_576a_fce6, 0x3fc5_26e5_7720_db08),
    (0x3fe9_c2d1_63a1_aa2d, 0x3fcb_c286_0d22_4770),
    (0x3fe8_86e6_0378_41ed, 0x3fd1_058b_c8a0_7ee1),
    (0x3fe7_67dc_f553_4862, 0x3fd4_0430_57b6_ee09),
];

#[inline]
fn madd<const FUSED: bool>(a: f64, b: f64, c: f64) -> f64 {
    if FUSED { a.mul_add(b, c) } else { a * b + c }
}

fn table_log<const FUSED: bool>(x: f32) -> f32 {
    if x == 1. {
        return 0.;
    }
    if x == 0. {
        return f32::NEG_INFINITY;
    }
    if x < 0. || x.is_nan() {
        return f32::NAN;
    }
    if x.is_infinite() {
        return x;
    }
    let mut bits = x.to_bits();
    if bits < 0x0080_0000 {
        bits = (x * 8388608.).to_bits().wrapping_sub(23 << 23);
    }
    // Exact reduction to one of sixteen mantissa intervals. Constants are
    // preserved as binary64 bits, not rounded decimal approximations.
    let delta = bits.wrapping_sub(0x3f33_0000);
    let index = ((delta >> 19) & 15) as usize;
    let exponent = (delta as i32) >> 23;
    let mantissa = f32::from_bits(bits.wrapping_sub(delta & 0xff80_0000));
    let (inv, log) = TABLE[index];
    let residual = madd::<FUSED>(f64::from(mantissa), f64::from_bits(inv), -1.);
    let square = residual * residual;
    let base = madd::<FUSED>(
        f64::from(exponent),
        std::f64::consts::LN_2,
        f64::from_bits(log),
    );
    let p = madd::<FUSED>(
        f64::from_bits(0x3fd5_575b_0be0_0b6a),
        residual,
        f64::from_bits(0xbfdf_fffe_f20a_4123),
    );
    let p = madd::<FUSED>(f64::from_bits(0xbfd0_0ea3_48b8_8334), square, p);
    madd::<FUSED>(p, square, base + residual) as f32
}

struct TableSplit;
impl FrontendMath for TableSplit {
    fn ln(x: f32) -> f32 {
        table_log::<false>(x)
    }
}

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
