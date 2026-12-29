//! The historical native f64 operations remain the default. This small
//! static interface also permits a bounded test-only tuning candidate.
//! It is not a general purpose libm or a production policy switch.

pub(super) trait Math {
    #[inline]
    fn sin_cos(x: f64) -> (f64, f64) {
        x.sin_cos()
    }

    #[inline]
    fn cos(x: f64) -> f64 {
        x.cos()
    }

    #[inline]
    fn log2(x: f64) -> f64 {
        x.log2()
    }

    #[inline]
    fn pow2(x: f64) -> f64 {
        2f64.powf(x)
    }

    #[inline]
    fn atan2(y: f64, x: f64) -> f64 {
        y.atan2(x)
    }

    #[inline]
    fn hypot(x: f64, y: f64) -> f64 {
        x.hypot(y)
    }

    #[inline]
    fn harmonic_weight(exponent: i32) -> f32 {
        0.85f32.powi(exponent)
    }
}

pub(super) struct Native;
impl Math for Native {}

#[cfg(any(test, feature = "frontend-research"))]
pub(super) use candidate::Portable;

#[cfg(any(test, feature = "frontend-research"))]
mod candidate {
    use super::Math;
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, LN_2, PI, SQRT_2, TAU};

    // The estimator needs only bounded angles, positive normal log inputs
    // and small exponents. Keep each ordered polynomial below that domain.
    // No native transcendental calls and no FMA in this candidate.
    pub(in crate::dettato) struct Portable;

    fn small_atan(x: f64) -> f64 {
        let square = -x * x;
        let mut term = x;
        let mut sum = x;
        for i in 1..25 {
            term *= square;
            sum += term / f64::from(2 * i + 1);
        }
        sum
    }

    fn atan_unit(x: f64) -> f64 {
        if x > SQRT_2 - 1. {
            FRAC_PI_4 + small_atan((x - 1.) / (x + 1.))
        } else {
            small_atan(x)
        }
    }

    impl Math for Portable {
        fn harmonic_weight(exponent: i32) -> f32 {
            // Fixed six-harmonic estimator, exact binary32 input 0.85.
            // Each table value is the independently rounded mathematical
            // power; no target-specific powi lowering or intermediate
            // binary32 rounding is involved in the research policy.
            const WEIGHTS: [u32; 6] = [
                0x3f80_0000,
                0x3f59_999a,
                0x3f38_f5c3,
                0x3f1d_374d,
                0x3f05_a235,
                0x3ee3_2d5a,
            ];
            f32::from_bits(WEIGHTS[exponent as usize])
        }

        fn sin_cos(x: f64) -> (f64, f64) {
            assert!(x.is_finite() && x.abs() <= TAU + 1e-12);
            if x == 0. {
                return (x, 1.);
            }
            let q = (x / FRAC_PI_2).round_ties_even() as i32;
            // Correct the low part of the rounded pi/2 constant.
            let r = (x - f64::from(q) * FRAC_PI_2) - f64::from(q) * 6.123233995736766e-17;
            let square = -r * r;
            let (mut sin, mut cos) = (r, 1.);
            let (mut a, mut b) = (r, 1.);
            for n in 1..=12 {
                a *= square / f64::from((2 * n) * (2 * n + 1));
                b *= square / f64::from((2 * n - 1) * (2 * n));
                sin += a;
                cos += b;
            }
            match q.rem_euclid(4) {
                0 => (sin, cos),
                1 => (cos, -sin),
                2 => (-sin, -cos),
                _ => (-cos, sin),
            }
        }

        fn cos(x: f64) -> f64 {
            Self::sin_cos(x).1
        }

        fn log2(x: f64) -> f64 {
            assert!(x.is_normal() && x > 0.);
            let bits = x.to_bits();
            let mut exponent = ((bits >> 52) & 0x7ff) as i32 - 1023;
            let mut m = f64::from_bits((bits & ((1u64 << 52) - 1)) | (1023u64 << 52));
            if m > SQRT_2 {
                m *= 0.5;
                exponent += 1;
            }
            let z = (m - 1.) / (m + 1.);
            let zz = z * z;
            let mut term = z;
            let mut sum = z;
            for i in 1..16 {
                term *= zz;
                sum += term / f64::from(2 * i + 1);
            }
            f64::from(exponent) + (2. * sum / LN_2)
        }

        fn pow2(x: f64) -> f64 {
            assert!((-16.0..=16.).contains(&x));
            let k = x.round_ties_even() as i32;
            let r = (x - f64::from(k)) * LN_2;
            let mut term = 1.;
            let mut sum = 1.;
            for i in 1..=18 {
                term = term * r / f64::from(i);
                sum += term;
            }
            sum * f64::from_bits(((1023 + k) as u64) << 52)
        }

        fn atan2(y: f64, x: f64) -> f64 {
            assert!(x.is_finite() && y.is_finite());
            let (a, b) = (x.abs(), y.abs());
            let angle = if b <= a {
                if a == 0. { 0. } else { atan_unit(b / a) }
            } else {
                FRAC_PI_2 - atan_unit(a / b)
            };
            let angle = if x.is_sign_negative() {
                PI - angle
            } else {
                angle
            };
            angle.copysign(y)
        }

        fn hypot(x: f64, y: f64) -> f64 {
            // FFT input is f32 and its length is bounded to 8192. Scale
            // the operands anyway so both very small and large finite
            // values remain valid in the independent arithmetic oracle.
            let scale = x.abs().max(y.abs());
            if scale == 0. {
                return 0.;
            }
            let a = x / scale;
            let b = y / scale;
            (a * a + b * b).sqrt() * scale
        }
    }

    #[test]
    fn six_harmonic_weights_match_independent_wide_reference() {
        let base = f64::from(0.85f32);
        let mut reference = 1.;
        for exponent in 0..6 {
            assert_eq!(
                Portable::harmonic_weight(exponent).to_bits(),
                (reference as f32).to_bits()
            );
            reference *= base;
        }
    }

    #[test]
    fn bounded_operations_match_native_accuracy() {
        use std::hint::black_box;

        for i in -2048..=2048 {
            let x = black_box(f64::from(i) / 2048.);
            let (s, c) = Portable::sin_cos(x * TAU);
            let (a, b) = (x * TAU).sin_cos();
            assert!((s - a).abs() < 4e-15 && (c - b).abs() < 4e-15);
            assert!((Portable::log2(1.5 + x) - (1.5 + x).log2()).abs() < 4e-15);
            let p = Portable::pow2(x * 4.);
            assert!((p / 2f64.powf(x * 4.) - 1.).abs() < 4e-15);
            assert!((Portable::atan2(x, 0.3 - x) - x.atan2(0.3 - x)).abs() < 4e-15);
            assert!((Portable::hypot(x, 0.3 - x) - x.hypot(0.3 - x)).abs() < 4e-15);
        }
        for x in [0., -0., 1., -1.] {
            for y in [0., -0., 1., -1.] {
                assert!((Portable::atan2(y, x) - y.atan2(x)).abs() < 4e-15);
            }
        }
    }
}
