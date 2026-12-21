//! Output-blocked dense weights. Each output retains its original scalar
//! sum order (bias, taps in order, input channel in order). No quantization,
//! fused multiply-add, new dependency, padding weights or approximate math.
use super::{CpuKernelReceipt, INVALID, check};
use std::{
    hint::black_box,
    sync::{Mutex, OnceLock, atomic::AtomicBool},
    time::Instant,
};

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

// Two 16-wide rows keep fewer independent accumulators live than the
// four-row wide path, without reading each weight block twice as split
// does. The portable candidate uses no unsafe code, FMA or new weights.
#[inline]
fn tile2(input: &[f32], cin: usize, weights: &[f32], bias: [f32; WIDTH]) -> [[f32; WIDTH]; 2] {
    let mut sum_a = bias;
    let mut sum_b = bias;
    let (rows, rest) = weights.as_chunks::<WIDTH>();
    debug_assert!(rest.is_empty() && rows.len() == cin && input.len() == 2 * cin);
    let (a, b) = input.split_at(cin);
    for ((&a, &b), row) in a.iter().zip(b).zip(rows) {
        for (v, &w) in sum_a.iter_mut().zip(row) {
            *v += w * a;
        }
        for (v, &w) in sum_b.iter_mut().zip(row) {
            *v += w * b;
        }
    }
    [sum_a, sum_b]
}

// Eight output accumulators per row reduce register pressure on a
// portable SSE2-sized target. Keep all four input rows and the original
// packed 16-wide weight block; visit input channels in the same order.
#[inline]
fn tile4_half<const HIGH: bool>(
    input: &[f32],
    cin: usize,
    weights: &[f32],
    bias: [f32; 8],
) -> [[f32; 8]; 4] {
    let mut a = bias;
    let mut b = bias;
    let mut c = bias;
    let mut d = bias;
    let (weights, _) = weights.as_chunks::<16>();
    let (first, last) = input.split_at(2 * cin);
    let (x0, x1) = first.split_at(cin);
    let (x2, x3) = last.split_at(cin);
    for ((((&x0, &x1), &x2), &x3), w) in x0.iter().zip(x1).zip(x2).zip(x3).zip(weights) {
        let w: &[f32; 8] = if HIGH {
            w[8..].try_into().unwrap()
        } else {
            w[..8].try_into().unwrap()
        };
        for (v, &w) in a.iter_mut().zip(w) {
            *v += w * x0;
        }
        for (v, &w) in b.iter_mut().zip(w) {
            *v += w * x1;
        }
        for (v, &w) in c.iter_mut().zip(w) {
            *v += w * x2;
        }
        for (v, &w) in d.iter_mut().zip(w) {
            *v += w * x3;
        }
    }
    [a, b, c, d]
}

// Experimental, test-only four-row kernel. Explicit independent accumulators
// let the compiler schedule the same input-order operations without the
// nested row loop. No FMA, unsafe code or new persistent weight layout.
#[cfg(test)]
#[inline]
fn tile4_explicit(
    input: &[f32],
    cin: usize,
    weights: &[f32],
    bias: [f32; WIDTH],
) -> [[f32; WIDTH]; 4] {
    let mut a = bias;
    let mut b = bias;
    let mut c = bias;
    let mut d = bias;
    let (weights, _) = weights.as_chunks::<WIDTH>();
    let (first, last) = input.split_at(2 * cin);
    let (x0, x1) = first.split_at(cin);
    let (x2, x3) = last.split_at(cin);
    for ((((&x0, &x1), &x2), &x3), w) in x0.iter().zip(x1).zip(x2).zip(x3).zip(weights) {
        for (v, &w) in a.iter_mut().zip(w) {
            *v += w * x0;
        }
        for (v, &w) in b.iter_mut().zip(w) {
            *v += w * x1;
        }
        for (v, &w) in c.iter_mut().zip(w) {
            *v += w * x2;
        }
        for (v, &w) in d.iter_mut().zip(w) {
            *v += w * x3;
        }
    }
    [a, b, c, d]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DenseKernel {
    Wide,
    Split,
    Pair,
    PairPanel,
    #[cfg(test)]
    ExplicitFour,
}

impl DenseKernel {
    fn name(self) -> &'static str {
        match self {
            Self::Wide => "wide",
            Self::Split => "split",
            Self::Pair => "pair",
            Self::PairPanel => "pair-panel",
            #[cfg(test)]
            Self::ExplicitFour => "explicit-four",
        }
    }
}

#[derive(Clone, Copy)]
struct Selection {
    kernel: DenseKernel,
    mode: &'static str,
    wide_ns: Option<u128>,
    split_ns: Option<u128>,
}

static SELECTED: OnceLock<Selection> = OnceLock::new();
static PREPARING: Mutex<()> = Mutex::new(());

fn selected_kernel() -> DenseKernel {
    SELECTED.get().map_or(DenseKernel::Wide, |s| s.kernel)
}

pub(super) fn receipt() -> CpuKernelReceipt {
    let selected = SELECTED.get().copied().unwrap_or(Selection {
        kernel: DenseKernel::Wide,
        mode: "unprepared",
        wide_ns: None,
        split_ns: None,
    });
    CpuKernelReceipt {
        name: selected.kernel.name(),
        mode: selected.mode,
        wide_median_ns: selected.wide_ns,
        split_median_ns: selected.split_ns,
    }
}

/// Use a conservative noise margin. Wide is the existing portable
/// fallback; only a meaningful measured improvement selects split.
fn choose(wide_ns: u128, split_ns: u128) -> DenseKernel {
    if wide_ns > 0 && split_ns > 0 && split_ns.saturating_mul(100) <= wide_ns.saturating_mul(97) {
        DenseKernel::Split
    } else {
        DenseKernel::Wide
    }
}

fn explicit(value: &str) -> Result<Option<DenseKernel>, String> {
    match value {
        "auto" => Ok(None),
        "wide" => Ok(Some(DenseKernel::Wide)),
        "split" => Ok(Some(DenseKernel::Split)),
        "pair" => Ok(Some(DenseKernel::Pair)),
        "pair-panel" => Ok(Some(DenseKernel::PairPanel)),
        _ => Err("Неизвестный режим CPU Dettato".into()),
    }
}

/// Run once, outside model hot loops. Representative production shapes,
/// deterministic synthetic values and alternating paired trials. No model
/// weights, audio, files or additional worker threads are used here.
fn calibrate(stop: &AtomicBool) -> Result<Selection, String> {
    check(stop)?;
    let mut totals = [0u128; 2];
    for (cin, cout) in [(368, 736), (736, 368)] {
        check(stop)?;
        let count = 64;
        let raw = (0..cin * cout)
            .map(|i| (i % 97) as f32 / 97. - 0.5)
            .collect::<Vec<_>>();
        let input = (0..cin * count)
            .map(|i| (i % 101) as f32 / 101. - 0.5)
            .collect::<Vec<_>>();
        let bias = vec![0.1; cout];
        let weights = pack(raw, cout, cin, 1, 1, stop)?;
        let mut a = vec![0.; count * cout];
        let mut b = vec![0.; count * cout];
        let run = |kernel, dst: &mut [f32]| -> Result<(), String> {
            dense_rows_with(
                black_box(&input),
                cin,
                black_box(&weights),
                &bias,
                dst,
                kernel,
                stop,
            )?;
            black_box(dst);
            Ok(())
        };
        run(DenseKernel::Wide, &mut a)?;
        run(DenseKernel::Split, &mut b)?;
        // This check is part of dispatch, not a bypass of the independent
        // scalar, Torch and trained-weight parity gates.
        if a.iter().zip(&b).any(|(a, b)| a.to_bits() != b.to_bits()) {
            return Err("CPU-ядра Dettato дали разные результаты".into());
        }
        let mut timings = [[0u128; 5]; 2];
        for trial in 0..5 {
            for index in if trial % 2 == 0 { [0, 1] } else { [1, 0] } {
                check(stop)?;
                let start = Instant::now();
                let kernel = if index == 0 {
                    DenseKernel::Wide
                } else {
                    DenseKernel::Split
                };
                for _ in 0..3 {
                    run(kernel, &mut b)?;
                }
                timings[index][trial] = start.elapsed().as_nanos();
            }
        }
        for (total, values) in totals.iter_mut().zip(&mut timings) {
            values.sort_unstable();
            *total = total.saturating_add(values[2]);
        }
    }
    check(stop)?;
    Ok(Selection {
        kernel: choose(totals[0], totals[1]),
        mode: "calibrated",
        wide_ns: Some(totals[0]),
        split_ns: Some(totals[1]),
    })
}

/// Explicit overrides are diagnostic only. Never cache an interrupted
/// calibration. Small/debug operator tests need not benchmark at all.
pub(super) fn prepare(stop: &AtomicBool) -> Result<(), String> {
    check(stop)?;
    if SELECTED.get().is_some() {
        return Ok(());
    }
    let _guard = PREPARING.lock().map_err(|_| INVALID)?;
    check(stop)?;
    if SELECTED.get().is_some() {
        return Ok(());
    }
    let requested = match std::env::var("PIANINO_DETTATO_DENSE_KERNEL") {
        Ok(value) => explicit(&value)?,
        Err(std::env::VarError::NotPresent) => None,
        Err(_) => return Err(INVALID.into()),
    };
    let selected = if let Some(kernel) = requested {
        Selection {
            kernel,
            mode: "forced",
            wide_ns: None,
            split_ns: None,
        }
    } else if cfg!(debug_assertions) {
        Selection {
            kernel: DenseKernel::Wide,
            mode: "debug",
            wide_ns: None,
            split_ns: None,
        }
    } else {
        calibrate(stop)?
    };
    check(stop)?;
    SELECTED.set(selected).map_err(|_| INVALID)?;
    Ok(())
}

/// Matrix-vector projections over contiguous rows, using the existing
/// packed weight representation. No change in arithmetic or weight size.
/// Dispatch is prepared once before real inference. Both exact kernels
/// remain available for controlled same-binary A/B diagnostics.
pub(super) fn dense_rows(
    input: &[f32],
    cin: usize,
    weights: &[f32],
    bias: &[f32],
    output: &mut [f32],
    stop: &AtomicBool,
) -> Result<(), String> {
    dense_rows_with(input, cin, weights, bias, output, selected_kernel(), stop)
}

fn dense_rows_with(
    input: &[f32],
    cin: usize,
    weights: &[f32],
    bias: &[f32],
    output: &mut [f32],
    kernel: DenseKernel,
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
    // Diagnostic-only cache tiling. Keep the same two-row arithmetic and
    // packed weights, but finish 16 input rows before moving to the next
    // panel. Bounds, cancellation and finite checks remain in the Pair path.
    if kernel == DenseKernel::PairPanel {
        if input.is_empty() {
            return check(stop);
        }
        let rows = (input.len() / cin).min(16);
        for (x, y) in input.chunks(rows * cin).zip(output.chunks_mut(rows * cout)) {
            dense_rows_with(x, cin, weights, bias, y, DenseKernel::Pair, stop)?;
        }
        return check(stop);
    }
    for first in (0..cout).step_by(WIDTH) {
        check(stop)?;
        let end = (first + WIDTH).min(cout);
        let len = end - first;
        let w = &weights[first * cin..end * cin];
        let block_bias = &bias[first..end];
        let tile = if kernel == DenseKernel::Pair { 2 } else { 4 };
        for (x, y) in input.chunks(tile * cin).zip(output.chunks_mut(tile * cout)) {
            check(stop)?;
            if x.len() == tile * cin && len == WIDTH {
                match kernel {
                    DenseKernel::PairPanel => unreachable!("panel dispatch already handled"),
                    DenseKernel::Pair => {
                        let sums = tile2(x, cin, w, block_bias.try_into().unwrap());
                        for (row, sum) in y.chunks_exact_mut(cout).zip(sums) {
                            row[first..end].copy_from_slice(&sum);
                        }
                    }
                    DenseKernel::Wide => {
                        let sums = tile4::<WIDTH>(x, cin, w, block_bias.try_into().unwrap());
                        for (row, sum) in y.chunks_exact_mut(cout).zip(sums) {
                            row[first..end].copy_from_slice(&sum);
                        }
                    }
                    #[cfg(test)]
                    DenseKernel::ExplicitFour => {
                        let sums = tile4_explicit(x, cin, w, block_bias.try_into().unwrap());
                        for (row, sum) in y.chunks_exact_mut(cout).zip(sums) {
                            row[first..end].copy_from_slice(&sum);
                        }
                    }
                    DenseKernel::Split => {
                        let low =
                            tile4_half::<false>(x, cin, w, block_bias[..8].try_into().unwrap());
                        let high =
                            tile4_half::<true>(x, cin, w, block_bias[8..].try_into().unwrap());
                        for ((row, low), high) in y.chunks_exact_mut(cout).zip(low).zip(high) {
                            row[first..first + 8].copy_from_slice(&low);
                            row[first + 8..end].copy_from_slice(&high);
                        }
                    }
                }
            } else {
                // Reuse an exact two-row tile for a full-width block with
                // two or three remaining input rows, not scalar rows.
                // The single remaining row and partial output widths
                // still follow the original accumulation path.
                let paired = if len == WIDTH && x.len() >= 2 * cin {
                    let sums = tile2(&x[..2 * cin], cin, w, block_bias.try_into().unwrap());
                    for (row, sum) in y.chunks_exact_mut(cout).zip(sums) {
                        row[first..end].copy_from_slice(&sum);
                    }
                    2
                } else {
                    0
                };
                for (row, dst) in x[paired * cin..]
                    .chunks_exact(cin)
                    .zip(y[paired * cout..].chunks_exact_mut(cout))
                {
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
        for (cin, cout, count) in [
            (1, 16, 4),
            (9, 33, 2),
            (9, 33, 3),
            (9, 33, 6),
            (9, 33, 7),
            (31, 37, 13),
            (8, 8, 3),
            (17, 4, 5),
        ] {
            let raw = (0..cin * cout)
                .map(|i| (i % 31) as f32 / 17. - 0.8)
                .collect::<Vec<_>>();
            let input = (0..cin * count)
                .map(|i| (i % 37) as f32 / 19. - 0.4)
                .collect::<Vec<_>>();
            let bias = (0..cout).map(|i| i as f32 / 23.).collect::<Vec<_>>();
            let weights = pack(raw.clone(), cout, cin, 1, 1, &stop).unwrap();
            let mut result = vec![0.; count * cout];
            dense_rows_with(
                &input,
                cin,
                &weights,
                &bias,
                &mut result,
                DenseKernel::Split,
                &stop,
            )
            .unwrap();
            let mut wide = vec![0.; result.len()];
            dense_rows_with(
                &input,
                cin,
                &weights,
                &bias,
                &mut wide,
                DenseKernel::Wide,
                &stop,
            )
            .unwrap();
            assert!(
                result
                    .iter()
                    .zip(&wide)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
            let mut paired = vec![0.; result.len()];
            dense_rows_with(
                &input,
                cin,
                &weights,
                &bias,
                &mut paired,
                DenseKernel::Pair,
                &stop,
            )
            .unwrap();
            assert!(
                result
                    .iter()
                    .zip(&paired)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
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
    fn pair_panel_preserves_scalar_order_at_every_panel_boundary() {
        let stop = AtomicBool::new(false);
        for (cin, cout, count) in [
            (7, 19, 0),
            (1, 16, 1),
            (9, 33, 15),
            (9, 33, 16),
            (9, 33, 17),
            (31, 37, 31),
            (31, 37, 32),
            (31, 37, 33),
            (368, 736, 65),
            (736, 368, 65),
        ] {
            let raw: Vec<_> = (0..cin * cout)
                .map(|i| (i % 31) as f32 / 17. - 0.8)
                .collect();
            let weights = pack(raw.clone(), cout, cin, 1, 1, &stop).unwrap();
            let input: Vec<_> = (0..cin * count)
                .map(|i| (i % 37) as f32 / 19. - 0.4)
                .collect();
            let bias = vec![-0.; cout];
            let mut result = vec![0.; count * cout];
            dense_rows_with(
                &input,
                cin,
                &weights,
                &bias,
                &mut result,
                DenseKernel::PairPanel,
                &stop,
            )
            .unwrap();
            for (row, dst) in input.chunks_exact(cin).zip(result.chunks_exact(cout)) {
                for (weights, &actual) in raw.chunks_exact(cin).zip(dst) {
                    let expected = weights
                        .iter()
                        .zip(row)
                        .fold(-0.0_f32, |a, (&w, &x)| a + w * x);
                    assert_eq!(actual.to_bits(), expected.to_bits());
                }
            }
        }
        let mut out = [0.; 17 * 16];
        let zero = [-0.; 16];
        dense_rows_with(
            &[0.; 17],
            1,
            &zero,
            &zero,
            &mut out,
            DenseKernel::PairPanel,
            &stop,
        )
        .unwrap();
        assert!(out.iter().all(|v| v.to_bits() == (-0.0_f32).to_bits()));
        assert!(
            dense_rows_with(
                &[2.; 17],
                1,
                &[f32::MAX; 16],
                &zero,
                &mut out,
                DenseKernel::PairPanel,
                &stop,
            )
            .is_err()
        );
        stop.store(true, Ordering::Release);
        assert_eq!(
            dense_rows_with(
                &[0.; 17],
                1,
                &zero,
                &zero,
                &mut out,
                DenseKernel::PairPanel,
                &stop,
            )
            .unwrap_err(),
            crate::CANCELLED
        );
    }

    #[test]
    fn paired_kernel_preserves_signed_zero_and_rejects_nonfinite_output() {
        let stop = AtomicBool::new(false);
        let weights = vec![-0.; 3 * 17];
        let bias = vec![-0.; 17];
        let input = vec![0.; 3 * 5];
        let mut out = vec![0.; 5 * 17];
        dense_rows_with(
            &input,
            3,
            &weights,
            &bias,
            &mut out,
            DenseKernel::Pair,
            &stop,
        )
        .unwrap();
        assert!(out.iter().all(|v| v.to_bits() == (-0.0_f32).to_bits()));
        let huge = vec![f32::MAX; 3 * 17];
        assert!(
            dense_rows_with(
                &[2.; 3 * 5],
                3,
                &huge,
                &bias,
                &mut out,
                DenseKernel::Pair,
                &stop,
            )
            .is_err()
        );
        stop.store(true, Ordering::Release);
        assert_eq!(
            dense_rows_with(
                &input,
                3,
                &weights,
                &bias,
                &mut out,
                DenseKernel::Pair,
                &stop,
            )
            .unwrap_err(),
            crate::CANCELLED
        );
    }

    // Explicit release-only, bounded microbenchmark. All three kernels
    // run in balanced order on the same runner; no speed assertion.
    #[test]
    #[ignore = "explicit CPU kernel benchmark"]
    fn measured_dense_kernel_comparison() {
        use std::{hint::black_box, time::Instant};
        let stop = AtomicBool::new(false);
        for (cin, cout) in [(368, 736), (736, 368), (368, 1104), (192, 576)] {
            let count = 64;
            let raw = (0..cin * cout)
                .map(|i| (i % 97) as f32 / 97. - 0.5)
                .collect::<Vec<_>>();
            let input = (0..cin * count)
                .map(|i| (i % 101) as f32 / 101. - 0.5)
                .collect::<Vec<_>>();
            let bias = vec![0.1; cout];
            let weights = pack(raw, cout, cin, 1, 1, &stop).unwrap();
            let mut a = vec![0.; count * cout];
            let mut b = vec![0.; count * cout];
            let run = |kernel, dst: &mut [f32]| {
                dense_rows_with(
                    black_box(&input),
                    cin,
                    black_box(&weights),
                    &bias,
                    dst,
                    kernel,
                    &stop,
                )
                .unwrap();
                black_box(dst);
            };
            use DenseKernel::{Pair, Split, Wide};
            run(Wide, &mut a);
            for kernel in [Split, Pair] {
                run(kernel, &mut b);
                assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()));
            }
            let mut wide = Vec::new();
            let mut split = Vec::new();
            let mut pair = Vec::new();
            for order in [
                [Wide, Split, Pair],
                [Wide, Pair, Split],
                [Split, Wide, Pair],
                [Split, Pair, Wide],
                [Pair, Wide, Split],
                [Pair, Split, Wide],
            ] {
                for kernel in order {
                    let start = Instant::now();
                    for _ in 0..8 {
                        run(kernel, &mut b);
                    }
                    let elapsed = start.elapsed().as_micros();
                    match kernel {
                        Wide => wide.push(elapsed),
                        Split => split.push(elapsed),
                        Pair => pair.push(elapsed),
                        DenseKernel::ExplicitFour | DenseKernel::PairPanel => {
                            unreachable!("not in the legacy matrix")
                        }
                    }
                }
            }
            wide.sort_unstable();
            split.sort_unstable();
            pair.sort_unstable();
            println!(
                "M1_DETTATO_DENSE_KERNEL cin={cin} cout={cout} rows={count} repeats=8 wide_us={} split_us={} pair_us={} exact=true",
                (wide[2] + wide[3]) / 2,
                (split[2] + split[3]) / 2,
                (pair[2] + pair[3]) / 2
            );
        }
    }

    #[test]
    fn explicit_four_matches_wide_and_scalar_including_tail_and_signed_zero() {
        let stop = AtomicBool::new(false);
        for (cin, cout, rows) in [
            (1, 16, 4),
            (7, 19, 7),
            (31, 33, 13),
            (368, 736, 5),
            (736, 368, 4),
        ] {
            let raw: Vec<_> = (0..cin * cout)
                .map(|i| {
                    if i % 13 == 0 {
                        -0.
                    } else {
                        (i % 31) as f32 / 17. - 0.8
                    }
                })
                .collect();
            let input: Vec<_> = (0..cin * rows)
                .map(|i| {
                    if i % 11 == 0 {
                        -0.
                    } else {
                        (i % 37) as f32 / 19. - 0.4
                    }
                })
                .collect();
            let weights = pack(raw.clone(), cout, cin, 1, 1, &stop).unwrap();
            let bias = vec![-0.; cout];
            let mut a = vec![0.; rows * cout];
            let mut b = vec![0.; rows * cout];
            dense_rows_with(
                &input,
                cin,
                &weights,
                &bias,
                &mut a,
                DenseKernel::Wide,
                &stop,
            )
            .unwrap();
            dense_rows_with(
                &input,
                cin,
                &weights,
                &bias,
                &mut b,
                DenseKernel::ExplicitFour,
                &stop,
            )
            .unwrap();
            assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
            for (row, dst) in input.chunks_exact(cin).zip(b.chunks_exact(cout)) {
                for (w, &value) in raw.chunks_exact(cin).zip(dst) {
                    let expected = w
                        .iter()
                        .zip(row)
                        .fold(-0.0_f32, |acc, (&w, &x)| acc + w * x);
                    assert_eq!(value.to_bits(), expected.to_bits());
                }
            }
        }
        let input = vec![0.; 3 * 4];
        let weights = vec![-0.; 3 * 16];
        let bias = vec![-0.; 16];
        let mut out = vec![0.; 4 * 16];
        dense_rows_with(
            &input,
            3,
            &weights,
            &bias,
            &mut out,
            DenseKernel::ExplicitFour,
            &stop,
        )
        .unwrap();
        assert!(out.iter().all(|v| v.to_bits() == (-0.0_f32).to_bits()));
        assert!(
            dense_rows_with(
                &[2.; 12],
                3,
                &[f32::MAX; 48],
                &bias,
                &mut out,
                DenseKernel::ExplicitFour,
                &stop
            )
            .is_err()
        );
        stop.store(true, Ordering::Release);
        assert_eq!(
            dense_rows_with(
                &input,
                3,
                &weights,
                &bias,
                &mut out,
                DenseKernel::ExplicitFour,
                &stop
            )
            .unwrap_err(),
            crate::CANCELLED
        );
    }

    #[test]
    #[ignore = "explicit lane projection component benchmark"]
    fn measured_explicit_four_projection() {
        let stop = AtomicBool::new(false);
        for (cin, cout) in [(368, 736), (736, 368), (368, 1104), (192, 576)] {
            let rows = 64;
            let raw = (0..cin * cout)
                .map(|i| (i % 97) as f32 / 97. - 0.5)
                .collect();
            let input: Vec<_> = (0..cin * rows)
                .map(|i| (i % 101) as f32 / 101. - 0.5)
                .collect();
            let weights = pack(raw, cout, cin, 1, 1, &stop).unwrap();
            let bias = vec![0.1; cout];
            let mut baseline = vec![0.; rows * cout];
            let mut candidate = vec![0.; rows * cout];
            let run = |kernel, dst: &mut [f32]| {
                dense_rows_with(
                    black_box(&input),
                    cin,
                    black_box(&weights),
                    &bias,
                    dst,
                    kernel,
                    &stop,
                )
                .unwrap();
                black_box(dst);
            };
            run(DenseKernel::Wide, &mut baseline);
            run(DenseKernel::ExplicitFour, &mut candidate);
            assert!(
                baseline
                    .iter()
                    .zip(&candidate)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
            let mut times = [[0u128; 5]; 2];
            for trial in 0..5 {
                for index in if trial % 2 == 0 { [0, 1] } else { [1, 0] } {
                    let kernel = if index == 0 {
                        DenseKernel::Wide
                    } else {
                        DenseKernel::ExplicitFour
                    };
                    let start = Instant::now();
                    for _ in 0..8 {
                        run(kernel, &mut candidate);
                    }
                    times[index][trial] = start.elapsed().as_nanos();
                }
            }
            for v in &mut times {
                v.sort_unstable();
            }
            println!(
                "M1_LANE_EXPLICIT_FOUR cin={cin} cout={cout} rows={rows} repeats=8 wide_ns={} explicit_ns={} exact=true",
                times[0][2], times[1][2]
            );
        }
    }

    #[test]
    fn adaptive_selection_respects_noise_margin_and_cancellation() {
        assert_eq!(choose(100, 90), DenseKernel::Split);
        assert_eq!(choose(100, 97), DenseKernel::Split);
        assert_eq!(choose(100, 98), DenseKernel::Wide);
        assert_eq!(choose(100, 110), DenseKernel::Wide);
        assert_eq!(choose(0, 0), DenseKernel::Wide);
        assert_eq!(explicit("auto").unwrap(), None);
        assert_eq!(explicit("wide").unwrap(), Some(DenseKernel::Wide));
        assert_eq!(explicit("split").unwrap(), Some(DenseKernel::Split));
        assert_eq!(explicit("pair").unwrap(), Some(DenseKernel::Pair));
        assert_eq!(
            explicit("pair-panel").unwrap(),
            Some(DenseKernel::PairPanel)
        );
        assert!(explicit("unknown").is_err());
        let stop = AtomicBool::new(true);
        assert_eq!(calibrate(&stop).err().as_deref(), Some(crate::CANCELLED));
    }

    #[test]
    #[ignore = "explicit release CPU calibration"]
    fn measured_adaptive_dense_calibration() {
        let stop = AtomicBool::new(false);
        let selected = calibrate(&stop).unwrap();
        let wide = selected.wide_ns.unwrap();
        let split = selected.split_ns.unwrap();
        assert!(wide > 0 && split > 0);
        assert_eq!(selected.kernel, choose(wide, split));
        println!(
            "M1_DETTATO_CPU_SELECTION kernel={} mode={} wide_ns={wide} split_ns={split}",
            selected.kernel.name(),
            selected.mode
        );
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
