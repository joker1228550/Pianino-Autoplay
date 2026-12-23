//! Exact binary16 arithmetic candidate. Each independent lane preserves
//! the reference's intermediate rounding and scalar error order.
use super::{pack, unpack};
use std::sync::OnceLock;

pub(super) fn available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        #[cfg(target_arch = "x86_64")]
        {
            std::is_x86_feature_detected!("avx") && std::is_x86_feature_detected!("f16c")
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            false
        }
    })
}

pub(super) fn selected() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("PIANINO_DETTATO_TAP_F16C").as_deref() == Ok("1") && available()
    })
}

fn scalar_row(dst: &mut [u16], values: &[f32], weight: f32) -> Result<(), String> {
    for (v, &source) in dst.iter_mut().zip(values) {
        *v = pack(unpack(*v) + unpack(pack(source * weight)?))?;
    }
    Ok(())
}

fn scalar_pair(
    all: &mut [u16],
    alt: &mut [u16],
    values: &[f32],
    weight: f32,
) -> Result<(), String> {
    for ((a, b), &v) in all.iter_mut().zip(alt).zip(values) {
        let weighted = unpack(pack(v * weight)?);
        *a = pack(unpack(*a) + weighted)?;
        *b = pack(unpack(*b) + weighted)?;
    }
    Ok(())
}

fn scalar_divide(dst: &mut [u16], divisor: f32) -> Result<(), String> {
    for v in dst {
        *v = pack(unpack(*v) / divisor)?;
    }
    Ok(())
}

pub(super) fn add_row(dst: &mut [u16], values: &[f32], weight: f32) -> Result<(), String> {
    row_mode(dst, values, weight, selected())
}

pub(super) fn add_pair(
    all: &mut [u16],
    alt: &mut [u16],
    values: &[f32],
    weight: f32,
) -> Result<(), String> {
    pair_mode(all, alt, values, weight, selected())
}

pub(super) fn divide_row(dst: &mut [u16], divisor: f32) -> Result<(), String> {
    divide_mode(dst, divisor, selected())
}

fn row_mode(dst: &mut [u16], values: &[f32], weight: f32, hardware: bool) -> Result<(), String> {
    #[cfg(target_arch = "x86_64")]
    if hardware && available() {
        let limit = dst.len().min(values.len()) / 8 * 8;
        let mut done = 0;
        while done < limit {
            // SAFETY: AVX/F16C checked; both slices have eight elements.
            if !unsafe {
                x86::add8(
                    &mut dst[done..done + 8],
                    None,
                    &values[done..done + 8],
                    weight,
                )
            } {
                break;
            }
            done += 8;
        }
        // A refused block is unchanged. Replay it in the reference order,
        // including the original partial-prefix semantics on error.
        return scalar_row(&mut dst[done..], &values[done..], weight);
    }
    let _ = hardware;
    scalar_row(dst, values, weight)
}

fn pair_mode(
    all: &mut [u16],
    alt: &mut [u16],
    values: &[f32],
    weight: f32,
    hardware: bool,
) -> Result<(), String> {
    #[cfg(target_arch = "x86_64")]
    if hardware && available() {
        let limit = all.len().min(alt.len()).min(values.len()) / 8 * 8;
        let mut done = 0;
        while done < limit {
            // SAFETY: AVX/F16C checked; independent exclusive output slices.
            if !unsafe {
                x86::add8(
                    &mut all[done..done + 8],
                    Some(&mut alt[done..done + 8]),
                    &values[done..done + 8],
                    weight,
                )
            } {
                break;
            }
            done += 8;
        }
        return scalar_pair(&mut all[done..], &mut alt[done..], &values[done..], weight);
    }
    let _ = hardware;
    scalar_pair(all, alt, values, weight)
}

fn divide_mode(dst: &mut [u16], divisor: f32, hardware: bool) -> Result<(), String> {
    #[cfg(target_arch = "x86_64")]
    if hardware && available() {
        let limit = dst.len() / 8 * 8;
        let mut done = 0;
        while done < limit {
            // SAFETY: AVX/F16C checked; exact eight-element exclusive slice.
            if !unsafe { x86::divide8(&mut dst[done..done + 8], divisor) } {
                break;
            }
            done += 8;
        }
        return scalar_divide(&mut dst[done..], divisor);
    }
    let _ = hardware;
    scalar_divide(dst, divisor)
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx,f16c")]
    fn pack_checked(value: __m256) -> Option<__m128i> {
        // Immediate zero is nearest-even, independent of MXCSR rounding mode.
        let bits = _mm256_cvtps_ph::<0>(value);
        let exp = _mm_set1_epi16(0x7c00);
        let invalid = _mm_cmpeq_epi16(_mm_and_si128(bits, exp), exp);
        (_mm_movemask_epi8(invalid) == 0).then_some(bits)
    }

    #[target_feature(enable = "avx,f16c")]
    pub(super) fn add8(
        all: &mut [u16],
        alt: Option<&mut [u16]>,
        values: &[f32],
        weight: f32,
    ) -> bool {
        debug_assert_eq!(all.len(), 8);
        debug_assert_eq!(values.len(), 8);
        let v = unsafe { _mm256_loadu_ps(values.as_ptr()) };
        let Some(weighted) = pack_checked(_mm256_mul_ps(v, _mm256_set1_ps(weight))) else {
            return false;
        };
        // Round weighted values to half BEFORE either accumulator addition.
        let weighted = _mm256_cvtph_ps(weighted);
        let current = unsafe { _mm_loadu_si128(all.as_ptr().cast()) };
        let Some(a) = pack_checked(_mm256_add_ps(_mm256_cvtph_ps(current), weighted)) else {
            return false;
        };
        if let Some(alt) = alt {
            debug_assert_eq!(alt.len(), 8);
            let current = unsafe { _mm_loadu_si128(alt.as_ptr().cast()) };
            let Some(b) = pack_checked(_mm256_add_ps(_mm256_cvtph_ps(current), weighted)) else {
                return false;
            };
            unsafe { _mm_storeu_si128(alt.as_mut_ptr().cast(), b) };
        }
        unsafe { _mm_storeu_si128(all.as_mut_ptr().cast(), a) };
        true
    }

    #[target_feature(enable = "avx,f16c")]
    pub(super) fn divide8(dst: &mut [u16], divisor: f32) -> bool {
        debug_assert_eq!(dst.len(), 8);
        let current = unsafe { _mm_loadu_si128(dst.as_ptr().cast()) };
        let Some(bits) =
            pack_checked(_mm256_div_ps(_mm256_cvtph_ps(current), _mm256_set1_ps(divisor)))
        else {
            return false;
        };
        unsafe { _mm_storeu_si128(dst.as_mut_ptr().cast(), bits) };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{hint::black_box, time::Instant};

    #[test]
    fn f16c_all_finite_half_and_midpoint_rounding_match_reference() {
        let mut values = Vec::new();
        for bits in 0..0x7bffu16 {
            let a = unpack(bits);
            let b = unpack(bits + 1);
            let midpoint = (a + b) * 0.5;
            let below = f32::from_bits(midpoint.to_bits() - 1);
            let above = f32::from_bits(midpoint.to_bits() + 1);
            values.extend([a, -a, below, -below, midpoint, -midpoint, above, -above]);
        }
        values.extend([65504., -65504., 0., -0.]);
        let mut scalar = vec![0; values.len()];
        let mut candidate = scalar.clone();
        row_mode(&mut scalar, &values, 1., false).unwrap();
        row_mode(&mut candidate, &values, 1., true).unwrap();
        assert!(candidate == scalar);
        eprintln!("PN_TAP_F16C_AVAILABLE {}", available());
    }

    #[test]
    fn f16c_pair_divide_tails_and_refused_blocks_match_reference() {
        for len in [1, 7, 8, 9, 15, 16, 17, 368, 512] {
            let values: Vec<f32> = (0..len)
                .map(|i| ((i * 79 % 127) as f32 - 63.) / 17.)
                .collect();
            let start: Vec<u16> = (0..len)
                .map(|i| pack(((i * 19 % 53) as f32 - 26.) / 11.).unwrap())
                .collect();
            let mut a = start.clone();
            let mut b = start.iter().map(|v| v ^ 0x8000).collect::<Vec<_>>();
            let mut x = a.clone();
            let mut y = b.clone();
            for weight in [0.001, 0.37, 0.5, 0.99] {
                pair_mode(&mut a, &mut b, &values, weight, false).unwrap();
                pair_mode(&mut x, &mut y, &values, weight, true).unwrap();
                assert_eq!((&a, &b), (&x, &y));
            }
            for divisor in [0.75, 1., 2.125] {
                divide_mode(&mut a, divisor, false).unwrap();
                divide_mode(&mut x, divisor, true).unwrap();
                assert_eq!(a, x);
            }
        }
        for bad in [f32::NAN, f32::INFINITY, -f32::INFINITY, 65520.] {
            let mut values = vec![0.5; 24];
            values[11] = bad;
            let mut a = vec![0; 24];
            let mut b = a.clone();
            let mut x = a.clone();
            let mut y = b.clone();
            assert!(pair_mode(&mut a, &mut b, &values, 1., false).is_err());
            assert!(pair_mode(&mut x, &mut y, &values, 1., true).is_err());
            assert_eq!((&a, &b), (&x, &y));
        }
        let mut a = vec![0; 24];
        let mut b = vec![0; 24];
        b[11] = 0x7bff;
        let mut x = a.clone();
        let mut y = b.clone();
        assert!(pair_mode(&mut a, &mut b, &[32.; 24], 1., false).is_err());
        assert!(pair_mode(&mut x, &mut y, &[32.; 24], 1., true).is_err());
        assert_eq!((&a, &b), (&x, &y));
    }

    #[test]
    #[ignore = "explicit component timing; no wall-time gate"]
    fn measure_half_tap_kernel_exact_rows() {
        assert!(available(), "Runner does not expose native AVX/F16C");
        let values: Vec<f32> = (0..368 * 88 * 48)
            .map(|i| ((i * 47 % 257) as f32 - 128.) / 37.)
            .collect();
        let mut reference = Vec::new();
        let mut accelerated = Vec::new();
        for trial in 0..6 {
            let order = if trial % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            };
            let mut previous = None;
            for hardware in order {
                let mut a = vec![0; values.len()];
                let mut b = a.clone();
                let now = Instant::now();
                for weight in [0.13, 0.57, 0.93, 0.38] {
                    pair_mode(&mut a, &mut b, &values, weight, hardware).unwrap();
                }
                divide_mode(&mut a, 2.125, hardware).unwrap();
                divide_mode(&mut b, 2.125, hardware).unwrap();
                black_box((&a, &b));
                let elapsed = now.elapsed().as_nanos();
                if hardware {
                    accelerated.push(elapsed);
                } else {
                    reference.push(elapsed);
                }
                if let Some((x, y)) = previous.take() {
                    assert!((a, b) == (x, y));
                } else {
                    previous = Some((a, b));
                }
            }
        }
        println!(
            "PN_TAP_HALF_TIMING reference_ns={reference:?} f16c_ns={accelerated:?} values={}",
            values.len()
        );
    }
}
