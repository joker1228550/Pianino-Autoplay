//! Output-blocked dense weights. Each output retains its original scalar
//! sum order (bias, taps in order, input channel in order). No quantization,
//! fused multiply-add, new dependency, padding weights or approximate math.
use super::{INVALID, check};
use std::sync::atomic::AtomicBool;

pub(super) const WIDTH: usize = 16;

/// Convert O-I-taps checkpoint layout into group/output-block/tap/input/lane.
/// Partial final blocks are stored without padding. The owned original is
/// dropped on return; persistent weight storage has the same byte count.
pub(super) fn pack(
    raw: Vec<f32>,
    outputs: usize,
    inputs: usize,
    taps: usize,
    groups: usize,
    stop: &AtomicBool,
) -> Result<Vec<f32>, String> {
    check(stop)?;
    if groups == 0
        || inputs == 0
        || taps == 0
        || outputs == 0
        || outputs % groups != 0
        || outputs
            .checked_mul(inputs)
            .and_then(|n| n.checked_mul(taps))
            != Some(raw.len())
    {
        return Err(INVALID.into());
    }
    let mut packed = Vec::new();
    packed
        .try_reserve_exact(raw.len())
        .map_err(|_| "Недостаточно памяти для Dettato")?;
    let co = outputs / groups;
    for group in 0..groups {
        for first in (0..co).step_by(WIDTH) {
            check(stop)?;
            let len = WIDTH.min(co - first);
            for tap in 0..taps {
                for input in 0..inputs {
                    for out in group * co + first..group * co + first + len {
                        packed.push(raw[(out * inputs + input) * taps + tap]);
                    }
                }
            }
        }
    }
    check(stop)?;
    Ok(packed)
}

/// Add products for one tap. Independent output lanes can vectorize;
/// every lane still sees the same input sequence and rounding as before.
#[inline]
pub(super) fn add(dst: &mut [f32], input: &[f32], weights: &[f32]) {
    debug_assert!(!dst.is_empty() && dst.len() <= WIDTH);
    debug_assert_eq!(weights.len(), dst.len() * input.len());
    for (&x, row) in input.iter().zip(weights.chunks_exact(dst.len())) {
        for (v, &w) in dst.iter_mut().zip(row) {
            *v += w * x;
        }
    }
}

#[inline]
pub(super) fn add_f64(dst: &mut [f64], input: &[f64], weights: &[f32]) {
    debug_assert!(!dst.is_empty() && dst.len() <= WIDTH);
    debug_assert_eq!(weights.len(), dst.len() * input.len());
    for (&x, row) in input.iter().zip(weights.chunks_exact(dst.len())) {
        for (v, &w) in dst.iter_mut().zip(row) {
            *v += f64::from(w) * x;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn packed_linear_f32_f64_match_scalar_order_and_partial_blocks() {
        let stop = AtomicBool::new(false);
        for (inputs, outputs) in [(1, 1), (7, 16), (31, 19), (33, 35)] {
            let raw = (0..inputs * outputs)
                .map(|i| (i % 29) as f32 / 17. - 0.7)
                .collect::<Vec<_>>();
            let input = (0..inputs)
                .map(|i| (i % 11) as f32 / 13. - 0.3)
                .collect::<Vec<_>>();
            let bias = (0..outputs).map(|i| i as f32 / 37.).collect::<Vec<_>>();
            let weights = pack(raw.clone(), outputs, inputs, 1, 1, &stop).unwrap();
            assert_eq!(weights.len(), raw.len());
            let mut f32_out = bias.clone();
            let mut f64_out = bias.iter().map(|&x| f64::from(x)).collect::<Vec<_>>();
            let input64 = input.iter().map(|&x| f64::from(x)).collect::<Vec<_>>();
            for (block, dst) in f32_out.chunks_mut(WIDTH).enumerate() {
                let start = block * WIDTH * inputs;
                add(dst, &input, &weights[start..start + inputs * dst.len()]);
            }
            for (block, dst) in f64_out.chunks_mut(WIDTH).enumerate() {
                let start = block * WIDTH * inputs;
                add_f64(dst, &input64, &weights[start..start + inputs * dst.len()]);
            }
            for i in 0..outputs {
                let w = &raw[i * inputs..(i + 1) * inputs];
                let expected = w.iter().zip(&input).fold(bias[i], |a, (&w, &x)| a + w * x);
                let expected64 = w
                    .iter()
                    .zip(&input64)
                    .fold(f64::from(bias[i]), |a, (&w, &x)| a + f64::from(w) * x);
                assert_eq!(expected.to_bits(), f32_out[i].to_bits());
                assert_eq!(expected64.to_bits(), f64_out[i].to_bits());
            }
        }
        assert!(pack(vec![0.; 4], 2, 2, 1, 3, &stop).is_err());
        stop.store(true, Ordering::Release);
        assert_eq!(
            pack(vec![0.; 4], 2, 2, 1, 1, &stop).unwrap_err(),
            crate::CANCELLED
        );
    }
}
