//! Exact, safe-Rust binary16 arithmetic candidate. Each independent lane
//! retains the scalar reference's intermediate rounding and error order.
use super::{pack, unpack};
use std::sync::OnceLock;

pub(super) fn selected() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_TAP_TABLE").as_deref() == Ok("1"))
}

// Exactly 256 KiB, immutable and shared by all worker partitions. Build it
// only for the explicitly opted-in route. No raw pointers or native dependency.
fn decode_table() -> &'static [f32] {
    static TABLE: OnceLock<Box<[f32]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=u16::MAX)
            .map(unpack)
            .collect::<Vec<_>>()
            .into_boxed_slice()
    })
}

#[inline]
fn pack_fast(value: f32) -> Result<u16, String> {
    let bits = value.to_bits();
    let magnitude = bits & 0x7fff_ffff;
    // Positive binary32 bit interval [2^-14, 65520). In this range the
    // result is a normal, finite binary16. Add 4095 plus the retained
    // low bit to round to nearest-even, including an exponent carry.
    if (0x3880_0000..0x477f_f000).contains(&magnitude) {
        let rounded = magnitude + 0xfff + ((magnitude >> 13) & 1);
        let payload = ((rounded - 0x3800_0000) >> 13) as u16;
        return Ok(((bits >> 16) & 0x8000) as u16 | payload);
    }
    // Keep the original subnormal, signed zero, overflow and NaN logic.
    pack(value)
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

fn row_mode(dst: &mut [u16], values: &[f32], weight: f32, table: bool) -> Result<(), String> {
    if !table {
        return scalar_row(dst, values, weight);
    }
    let decode = decode_table();
    for (v, &source) in dst.iter_mut().zip(values) {
        let weighted = decode[usize::from(pack_fast(source * weight)?)];
        *v = pack_fast(decode[usize::from(*v)] + weighted)?;
    }
    Ok(())
}

fn pair_mode(
    all: &mut [u16],
    alt: &mut [u16],
    values: &[f32],
    weight: f32,
    table: bool,
) -> Result<(), String> {
    if !table {
        return scalar_pair(all, alt, values, weight);
    }
    let decode = decode_table();
    for ((a, b), &v) in all.iter_mut().zip(alt).zip(values) {
        let weighted = decode[usize::from(pack_fast(v * weight)?)];
        *a = pack_fast(decode[usize::from(*a)] + weighted)?;
        *b = pack_fast(decode[usize::from(*b)] + weighted)?;
    }
    Ok(())
}

fn divide_mode(dst: &mut [u16], divisor: f32, table: bool) -> Result<(), String> {
    if !table {
        return scalar_divide(dst, divisor);
    }
    let decode = decode_table();
    for v in dst {
        *v = pack_fast(decode[usize::from(*v)] / divisor)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{hint::black_box, time::Instant};

    #[test]
    fn table_all_finite_half_and_midpoint_rounding_match_reference() {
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
        for bits in 0..=u16::MAX {
            assert_eq!(
                decode_table()[usize::from(bits)].to_bits(),
                unpack(bits).to_bits()
            );
        }
        for value in
            values
                .into_iter()
                .chain([f32::NAN, f32::INFINITY, -f32::INFINITY, 65520., -65520.])
        {
            assert_eq!(pack_fast(value), pack(value));
        }
    }

    #[test]
    fn table_pair_divide_tails_and_refused_blocks_match_reference() {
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
        black_box(decode_table());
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
            for table in order {
                let mut a = vec![0; values.len()];
                let mut b = a.clone();
                let now = Instant::now();
                for weight in [0.13, 0.57, 0.93, 0.38] {
                    pair_mode(&mut a, &mut b, &values, weight, table).unwrap();
                }
                divide_mode(&mut a, 2.125, table).unwrap();
                divide_mode(&mut b, 2.125, table).unwrap();
                black_box((&a, &b));
                let elapsed = now.elapsed().as_nanos();
                if table {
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
            "PN_TAP_HALF_TIMING reference_ns={reference:?} table_ns={accelerated:?} values={}",
            values.len()
        );
    }
}
