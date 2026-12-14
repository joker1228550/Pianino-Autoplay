//! Finite IEEE-754 binary16 storage, with round-to-nearest-even at
//! every explicit conversion. Stable Rust, no native half dependency.
use super::INVALID;

fn rounded(value: u32, shift: u32) -> u32 {
    let low = value & ((1 << shift) - 1);
    let high = value >> shift;
    let midpoint = 1 << (shift - 1);
    high + u32::from(low > midpoint || (low == midpoint && high & 1 != 0))
}

#[inline]
pub(super) fn pack(value: f32) -> Result<u16, String> {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    if exp == 255 {
        return Err(INVALID.into());
    }
    let e = exp - 127;
    let frac = bits & 0x007f_ffff;
    if e < -25 {
        return Ok(sign);
    }
    if e < -14 {
        let m = rounded(frac | 0x0080_0000, (-e - 1) as u32);
        return Ok(sign | m as u16);
    }
    if e > 15 {
        return Err(INVALID.into());
    }
    let payload = (((e + 15) as u32) << 10) + rounded(frac, 13);
    if payload >= 0x7c00 {
        return Err(INVALID.into());
    }
    Ok(sign | payload as u16)
}

#[inline]
pub(super) fn unpack(value: u16) -> f32 {
    let sign = (u32::from(value & 0x8000)) << 16;
    let exp = u32::from((value >> 10) & 31);
    let frac = u32::from(value & 1023);
    if exp == 0 {
        let v = frac as f32 * (1. / 16_777_216.);
        return f32::from_bits(v.to_bits() | sign);
    }
    if exp == 31 {
        return f32::from_bits(sign | 0x7f80_0000 | (frac << 13));
    }
    f32::from_bits(sign | ((exp + 112) << 23) | (frac << 13))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_finite_half_patterns_round_trip_and_ties_round_even() {
        for bits in 0..=u16::MAX {
            let value = unpack(bits);
            if value.is_finite() {
                assert_eq!(pack(value).unwrap(), bits);
            } else {
                assert!(pack(value).is_err());
            }
        }
        assert_eq!(pack(1. + 1. / 2048.).unwrap(), 0x3c00);
        assert_eq!(pack(1. + 3. / 2048.).unwrap(), 0x3c02);
        assert_eq!(pack(2f32.powi(-25)).unwrap(), 0);
        assert_eq!(pack(3. * 2f32.powi(-25)).unwrap(), 2);
        assert_eq!(pack(-2f32.powi(-25)).unwrap(), 0x8000);
        assert_eq!(pack(65504.).unwrap(), 0x7bff);
        assert!(pack(65520.).is_err());
    }
}
