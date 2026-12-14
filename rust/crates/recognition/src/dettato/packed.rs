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

/// Channel-major (channel, tap) to tap-major (tap, channel), used for
/// one-to-one depthwise filters and pitch-mix coefficients.
pub(super) fn channel_taps(
    raw: Vec<f32>,
    channels: usize,
    taps: usize,
    stop: &AtomicBool,
) -> Result<Vec<f32>, String> {
    check(stop)?;
    if channels == 0 || channels.checked_mul(taps) != Some(raw.len()) {
        return Err(INVALID.into());
    }
    let mut out = Vec::new();
    out.try_reserve_exact(raw.len())
        .map_err(|_| "Недостаточно памяти для Dettato")?;
    for tap in 0..taps {
        check(stop)?;
        for channel in 0..channels {
            out.push(raw[channel * taps + tap]);
        }
    }
    Ok(out)
}

#[inline]
fn add_fixed<const N: usize>(dst: &mut [f32; N], input: &[f32], weights: &[f32]) {
    let mut sum = *dst;
    let (rows, rest) = weights.as_chunks::<N>();
    debug_assert!(rest.is_empty() && rows.len() == input.len());
    for (&x, row) in input.iter().zip(rows) {
        for (v, &w) in sum.iter_mut().zip(row) {
            *v += w * x;
        }
    }
    *dst = sum;
}

/// Add products for one tap. Independent output lanes can vectorize;
/// every lane still sees the same input sequence and rounding as before.
#[inline]
pub(super) fn add(dst: &mut [f32], input: &[f32], weights: &[f32]) {
    debug_assert!(!dst.is_empty() && dst.len() <= WIDTH);
    debug_assert_eq!(weights.len(), dst.len() * input.len());
    // Constant-size, register-local accumulators. No reduction across
    // channels; every scalar output still receives the same terms in order.
    match dst.len() {
        16 => return add_fixed::<16>(dst.try_into().unwrap(), input, weights),
        8 => return add_fixed::<8>(dst.try_into().unwrap(), input, weights),
        4 => return add_fixed::<4>(dst.try_into().unwrap(), input, weights),
        _ => {}
    }
    for (&x, row) in input.iter().zip(weights.chunks_exact(dst.len())) {
        for (v, &w) in dst.iter_mut().zip(row) {
            *v += w * x;
        }
    }
}

/// Four independent matrix rows reuse the same loaded weights. Each
/// accumulator is initialized from bias and advances in input order.
#[inline]
fn tile4<const N: usize>(
    input: &[f32],
    cin: usize,
    weights: &[f32],
    bias: [f32; N],
) -> [[f32; N]; 4] {
    let mut sums = [bias; 4];
    let (rows, rest) = weights.as_chunks::<N>();
    debug_assert!(rest.is_empty() && rows.len() == cin && input.len() == 4 * cin);
    let (inputs, tail) = input.split_at(2 * cin);
    let (a, b) = inputs.split_at(cin);
    let (c, d) = tail.split_at(cin);
    for (i, row) in rows.iter().enumerate() {
        let values = [a[i], b[i], c[i], d[i]];
        for (sum, &value) in sums.iter_mut().zip(&values) {
            for (v, &w) in sum.iter_mut().zip(row) {
                *v += w * value;
            }
        }
    }
    sums
}

/// Matrix-vector projections over contiguous rows, using the existing
/// packed weight representation. Only a 4 x 16 local tile is needed.
/// No new rounding, persistent storage, or dependency.
pub(super) fn dense_rows(
    input: &[f32],
    cin: usize,
    weights: &[f32],
    bias: &[f32],
    output: &mut [f32],
    stop: &AtomicBool,
) -> Result<(), String> {
    check(stop)?;
    let cout = bias.len();
    if cin == 0
        || cout == 0
        || input.len() % cin != 0
        || cin.checked_mul(cout) != Some(weights.len())
        || (input.len() / cin).checked_mul(cout) != Some(output.len())
    {
        return Err(INVALID.into());
    }
    for first in (0..cout).step_by(WIDTH) {
        check(stop)?;
        let end = (first + WIDTH).min(cout);
        let len = end - first;
        let w = &weights[first * cin..end * cin];
        let block_bias = &bias[first..end];
        for (x, y) in input.chunks(4 * cin).zip(output.chunks_mut(4 * cout)) {
            check(stop)?;
            if x.len() == 4 * cin && len == WIDTH {
                let sums = tile4::<WIDTH>(x, cin, w, block_bias.try_into().unwrap());
                for (row, sum) in y.chunks_exact_mut(cout).zip(sums) {
                    row[first..end].copy_from_slice(&sum);
                }
            } else {
                for (row, dst) in x.chunks_exact(cin).zip(y.chunks_exact_mut(cout)) {
                    let dst = &mut dst[first..end];
                    dst.copy_from_slice(block_bias);
                    add(dst, row, w);
                }
            }
        }
    }
    for chunk in output.chunks(16384) {
        check(stop)?;
        if chunk.iter().any(|v| !v.is_finite()) {
            return Err(INVALID.into());
        }
    }
    check(stop)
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
    fn row_tiles_and_channel_taps_match_original_scalar_order() {
        let stop = AtomicBool::new(false);
        for (cin, cout, count) in [(1, 16, 4), (9, 33, 7), (31, 37, 13), (8, 8, 3), (17, 4, 5)] {
            let raw = (0..cin * cout)
                .map(|i| (i % 31) as f32 / 17. - 0.8)
                .collect::<Vec<_>>();
            let input = (0..cin * count)
                .map(|i| (i % 37) as f32 / 19. - 0.4)
                .collect::<Vec<_>>();
            let bias = (0..cout).map(|i| i as f32 / 23.).collect::<Vec<_>>();
            let weights = pack(raw.clone(), cout, cin, 1, 1, &stop).unwrap();
            let mut result = vec![0.; count * cout];
            dense_rows(&input, cin, &weights, &bias, &mut result, &stop).unwrap();
            for (row, dst) in input.chunks_exact(cin).zip(result.chunks_exact(cout)) {
                for ((w, &b), &v) in raw.chunks_exact(cin).zip(&bias).zip(dst) {
                    assert_eq!(
                        w.iter().zip(row).fold(b, |a, (&w, &x)| a + w * x).to_bits(),
                        v.to_bits()
                    );
                }
            }
            assert!(dense_rows(&input, cin, &weights, &bias, &mut result[..1], &stop).is_err());
            stop.store(true, Ordering::Release);
            assert_eq!(
                dense_rows(&input, cin, &weights, &bias, &mut result, &stop).unwrap_err(),
                crate::CANCELLED
            );
            stop.store(false, Ordering::Release);
        }
        assert_eq!(
            channel_taps(vec![1., 2., 3., 4., 5., 6.], 2, 3, &stop).unwrap(),
            [1., 4., 2., 5., 3., 6.]
        );
        assert!(channel_taps(vec![1.], 2, 3, &stop).is_err());
    }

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
