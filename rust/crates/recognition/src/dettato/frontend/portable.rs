//! Bounded deterministic f32 math candidate. The ordinary frontend uses
//! NativeMath. This module is compiled only for tests and explicit research.
use super::FrontendMath;
use std::f64::consts::{LN_2, SQRT_2};

fn ln_wide(x: f32) -> f64 {
    if x == 0. {
        return f64::NEG_INFINITY;
    }
    if x < 0. || x.is_nan() {
        return f64::NAN;
    }
    if x.is_infinite() {
        return f64::INFINITY;
    }
    // Even a positive subnormal f32 is normal when widened to f64.
    let bits = f64::from(x).to_bits();
    let mut exponent = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let mut m = f64::from_bits((bits & ((1u64 << 52) - 1)) | (1023u64 << 52));
    if m > SQRT_2 {
        m *= 0.5;
        exponent += 1;
    }
    // |z| <= 0.172. Twelve odd terms bound the series tail well
    // below f32 resolution; no claim of correctly rounded f64 libm.
    let z = (m - 1.) / (m + 1.);
    let zz = z * z;
    let mut term = z;
    let mut sum = z;
    for i in 1..12 {
        term *= zz;
        sum += term / f64::from(2 * i + 1);
    }
    2. * sum + f64::from(exponent) * LN_2
}

fn exp_wide(x: f64) -> f32 {
    if x.is_nan() {
        return f32::NAN;
    }
    if x <= -110. {
        return 0.;
    }
    if x >= 100. {
        return f32::INFINITY;
    }
    // This envelope covers every finite f32 result, including underflow.
    let k = (x / LN_2).round_ties_even() as i32;
    let r = x - f64::from(k) * LN_2;
    let mut term = 1.;
    let mut sum = 1.;
    for i in 1..=16 {
        term = term * r / f64::from(i);
        sum += term;
    }
    let scale = f64::from_bits(((1023 + k) as u64) << 52);
    (sum * scale) as f32
}

pub(super) fn portable_ln(x: f32) -> f32 {
    ln_wide(x) as f32
}

pub(super) fn portable_exp(x: f32) -> f32 {
    exp_wide(f64::from(x))
}

pub(super) fn portable_denominator(x: f32) -> f32 {
    // The upstream exponent is the f32 value 0.98, not decimal f64 0.98.
    exp_wide(ln_wide(x) * f64::from(0.98f32))
}

pub(super) struct AllPortable;
impl FrontendMath for AllPortable {
    fn ln(x: f32) -> f32 {
        portable_ln(x)
    }

    fn exp(x: f32) -> f32 {
        portable_exp(x)
    }

    fn denominator(x: f32) -> f32 {
        portable_denominator(x)
    }
}

