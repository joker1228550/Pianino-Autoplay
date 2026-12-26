//! Bounded native windowed-sinc sample-rate conversion for Dettato.
//! No network, native DLL or dependency. Uses a Kaiser low-pass kernel,
//! interpolated polyphase coefficients and explicit zero padding. This
//! is an independent implementation, not libsoxr HQ byte parity.
use super::{INVALID, check, parallel, spectral::validate_pcm_limit, tuning};
use crate::operation::OperationError;
use std::{f64::consts::PI, sync::atomic::AtomicBool};

const PHASES: usize = 1024;
const MAX_RATE: f64 = 192_000.;
const MAX_SAMPLES: usize = 25 * 192_000;
const MAX_TAPS: usize = 4096;
const BETA: f64 = 10.5;

#[path = "resample/phase_cache.rs"]
mod phase_cache;

fn i0(x: f64) -> f64 {
    let a = x * x / 4.;
    let (mut term, mut sum) = (1., 1.);
    for i in 1..=40 {
        term *= a / f64::from(i * i);
        sum += term;
        if term < sum * 1e-16 {
            break;
        }
    }
    sum
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.
    } else {
        let a = PI * x;
        a.sin() / a
    }
}

struct Kernel {
    radius: usize,
    rows: Vec<f32>,
}

impl Kernel {
    fn new(step: f64, stop: &AtomicBool) -> Result<Self, String> {
        Self::new_typed(step, stop).map_err(Into::into)
    }

    fn new_typed(step: f64, stop: &AtomicBool) -> Result<Self, OperationError> {
        // Keep a 5% transition band before the lower Nyquist limit.
        let cutoff = 0.95 / step.max(1.);
        let radius = (48. / cutoff).ceil() as usize;
        let taps = radius * 2;
        if taps > MAX_TAPS {
            return Err(INVALID.into());
        }
        let mut rows = Vec::new();
        rows.try_reserve_exact((PHASES + 1) * taps)
            .map_err(|_| "Недостаточно памяти для преобразования звука")?;
        let base = i0(BETA);
        for p in 0..=PHASES {
            OperationError::check_stop(stop)?;
            let f = p as f64 / PHASES as f64;
            let start = rows.len();
            let mut sum = 0.;
            for j in 0..taps {
                let t = j as f64 - (radius - 1) as f64 - f;
                let z = t / radius as f64;
                let w = if z.abs() >= 1. {
                    0.
                } else {
                    i0(BETA * (1. - z * z).sqrt()) / base
                };
                let c = cutoff * sinc(cutoff * t) * w;
                rows.push(c as f32);
                sum += c;
            }
            if !sum.is_finite() || sum <= 0. {
                return Err(INVALID.into());
            }
            for x in &mut rows[start..] {
                *x = (f64::from(*x) / sum) as f32;
            }
        }
        Ok(Self { radius, rows })
    }

    fn sample(&self, pcm: &[f32], pos: f64) -> f32 {
        let base = pos.floor() as usize;
        self.sample_at(pcm, base, pos - base as f64)
    }

    fn sample_at(&self, pcm: &[f32], base: usize, fraction: f64) -> f32 {
        let phase = fraction * PHASES as f64;
        let p = (phase.floor() as usize).min(PHASES - 1);
        let frac = phase - p as f64;
        let taps = 2 * self.radius;
        let left = base as isize - (self.radius - 1) as isize;
        let first = (-left).max(0) as usize;
        let end = (pcm.len() as isize - left).clamp(0, taps as isize) as usize;
        if first >= end {
            return 0.;
        }
        let a = &self.rows[p * taps..(p + 1) * taps];
        let b = &self.rows[(p + 1) * taps..(p + 2) * taps];
        let mut sum = 0.;
        let start = (left + first as isize) as usize;
        for ((&x, &c), &d) in pcm[start..start + end - first]
            .iter()
            .zip(&a[first..end])
            .zip(&b[first..end])
        {
            let c = f64::from(c);
            let w = c + frac * (f64::from(d) - c);
            sum += f64::from(x) * w;
        }
        sum as f32
    }
}

/// Reuse the measured Dettato low-pass kernel for bounded, seekable PCM.
/// P09 uses integer-rate pairs and an exact absolute rational clock. The
/// legacy floating-point recognition clock above is intentionally unchanged.
pub struct RangeRate {
    input: u32,
    output: u32,
    source_frames: usize,
    frames: usize,
    kernel: Kernel,
    phases: Option<phase_cache::PhaseCache>,
}

impl RangeRate {
    pub const BLOCK: usize = 4096;

    pub fn new(
        input: u32,
        output: u32,
        source_frames: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::new_typed(input, output, source_frames, stop).map_err(Into::into)
    }

    pub fn new_typed(
        input: u32,
        output: u32,
        source_frames: usize,
        stop: &AtomicBool,
    ) -> Result<Self, OperationError> {
        OperationError::check_stop(stop)?;
        if !(8000..=192_000).contains(&input)
            || !(8000..=192_000).contains(&output)
            || input == output
            || source_frames == 0
            || source_frames as u128 > 24 * 3600 * u128::from(input)
        {
            return Err(INVALID.into());
        }
        let n = source_frames as u128 * u128::from(output);
        let d = u128::from(input);
        let q = n / d;
        let remainder = n % d;
        let rounded = q + u128::from(remainder * 2 > d || (remainder * 2 == d && q % 2 == 1));
        let frames = usize::try_from(rounded.max(1)).map_err(|_| INVALID)?;
        let kernel = Kernel::new_typed(f64::from(input) / f64::from(output), stop)?;
        let phases = phase_cache::PhaseCache::new(&kernel, input, output, frames, stop)?;
        OperationError::check_stop(stop)?;
        Ok(Self {
            input,
            output,
            source_frames,
            frames,
            kernel,
            phases,
        })
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Admission may skip rendering only after checking the actual stored
    /// coefficient table. Each interpolated coefficient is between its
    /// adjacent phase coefficients; the render never uses over MAX_TAPS.
    pub(crate) fn taps_bounded(&self, limit: f32) -> bool {
        limit.is_finite()
            && limit > 0.
            && self.kernel.radius * 2 <= MAX_TAPS
            && self
                .kernel
                .rows
                .iter()
                .all(|v| v.is_finite() && v.abs() <= limit)
    }

    pub fn window_capacity(&self) -> usize {
        ((Self::BLOCK * self.input as usize).div_ceil(self.output as usize)
            + 2 * self.kernel.radius)
            .min(self.source_frames)
    }

    fn position(&self, index: usize) -> (usize, f64) {
        let n = index as u128 * u128::from(self.input);
        let d = u128::from(self.output);
        ((n / d) as usize, (n % d) as f64 / f64::from(self.output))
    }

    /// Exact source halo for a bounded output range; padding outside the
    /// original PCM is implicit zero, exactly like the shared kernel.
    pub fn source_window(
        &self,
        start: usize,
        count: usize,
    ) -> Result<std::ops::Range<usize>, String> {
        let end = start
            .checked_add(count)
            .filter(|&end| end <= self.frames)
            .ok_or(INVALID)?;
        if count == 0 || count > Self::BLOCK {
            return Err(INVALID.into());
        }
        let first = self.position(start).0;
        let last = self.position(end - 1).0;
        let lo = first.saturating_sub(self.kernel.radius - 1);
        let hi = last
            .saturating_add(self.kernel.radius + 1)
            .min(self.source_frames);
        Ok(lo..hi)
    }

    /// Caller supplies exactly the required source window and reuses
    /// both buffers. No allocation, new table, or per-block clock reset.
    pub fn render(
        &self,
        start: usize,
        pcm: &[f32],
        dst: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.render_mode(start, pcm, dst, self.phases.as_ref(), stop)
    }

    pub fn render_typed(
        &self,
        start: usize,
        pcm: &[f32],
        dst: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), OperationError> {
        self.render_mode_typed(start, pcm, dst, self.phases.as_ref(), stop)
    }

    fn render_mode(
        &self,
        start: usize,
        pcm: &[f32],
        dst: &mut [f32],
        phases: Option<&phase_cache::PhaseCache>,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.render_mode_typed(start, pcm, dst, phases, stop)
            .map_err(Into::into)
    }

    fn render_mode_typed(
        &self,
        start: usize,
        pcm: &[f32],
        dst: &mut [f32],
        phases: Option<&phase_cache::PhaseCache>,
        stop: &AtomicBool,
    ) -> Result<(), OperationError> {
        dst.fill(0.);
        let result = (|| {
            OperationError::check_stop(stop)?;
            let window = self.source_window(start, dst.len())?;
            if pcm.len() != window.len() || pcm.iter().any(|s| !s.is_finite()) {
                return Err(INVALID.into());
            }
            for (i, value) in dst.iter_mut().enumerate() {
                if i % 128 == 0 {
                    OperationError::check_stop(stop)?;
                }
                let index = start + i;
                *value = if let Some(phases) = phases {
                    // The cached period is indexed by the absolute output
                    // clock, never by the beginning of this read/seek.
                    phases.sample(pcm, window.start, index)
                } else {
                    let (base, fraction) = self.position(index);
                    self.kernel.sample_at(pcm, base - window.start, fraction)
                };
                if !value.is_finite() {
                    return Err(INVALID.into());
                }
            }
            OperationError::check_stop(stop)
        })();
        if result.is_err() {
            dst.fill(0.);
        }
        result
    }
}

/// At most one coefficient table for an exact rate pair. The cache is
/// owned by one composition, never shared globally or persisted. Retuning
/// uses a separate one-shot converter because the ratio can change.
#[derive(Default)]
pub(super) struct RateCache {
    plan: Option<RatePlan>,
}

struct RatePlan {
    input_rate: f64,
    output_rate: f64,
    step: f64,
    kernel: Kernel,
}

impl RateCache {
    fn plan(
        &mut self,
        input_rate: f64,
        output_rate: f64,
        stop: &AtomicBool,
    ) -> Result<&RatePlan, String> {
        check(stop)?;
        let same = self.plan.as_ref().is_some_and(|p| {
            p.input_rate.to_bits() == input_rate.to_bits()
                && p.output_rate.to_bits() == output_rate.to_bits()
        });
        if !same {
            // Release the previous allocation before building another.
            // Never install a partially generated or cancelled table.
            self.plan = None;
            let step = input_rate / output_rate;
            let kernel = Kernel::new(step, stop)?;
            check(stop)?;
            self.plan = Some(RatePlan {
                input_rate,
                output_rate,
                step,
                kernel,
            });
        }
        self.plan.as_ref().ok_or_else(|| INVALID.into())
    }

    pub(super) fn convert(
        &mut self,
        pcm: &[f32],
        input_rate: f64,
        output_rate: f64,
        stop: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        check(stop)?;
        if !(8000.0..=MAX_RATE).contains(&input_rate)
            || !(8000.0..=MAX_RATE).contains(&output_rate)
            || pcm.len() as f64 > 25. * input_rate
        {
            return Err(INVALID.into());
        }
        validate_pcm_limit(pcm, 1, MAX_SAMPLES, stop)?;
        if input_rate == output_rate {
            check(stop)?;
            return Ok(pcm.to_vec());
        }
        let count = (pcm.len() as f64 * output_rate / input_rate)
            .round_ties_even()
            .max(1.) as usize;
        if count > MAX_SAMPLES {
            return Err(INVALID.into());
        }
        let plan = self.plan(input_rate, output_rate, stop)?;
        let cost = count.saturating_mul(plan.kernel.radius * 2);
        let workers = parallel::workers(count, cost);
        plan.render(pcm, count, workers, stop)
    }
}

impl RatePlan {
    fn render(
        &self,
        pcm: &[f32],
        count: usize,
        workers: usize,
        stop: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        check(stop)?;
        let mut out = Vec::new();
        out.try_reserve_exact(count)
            .map_err(|_| "Недостаточно памяти для преобразования звука")?;
        out.resize(count, 0.);
        // Each output sample is independent. Use the original absolute
        // index, exact phase expression and ordered f64 tap accumulation.
        // No reduction across workers and no per-partition clock reset.
        parallel::blocks(&mut out, 1, workers, |first, values| {
            for (i, value) in values.iter_mut().enumerate() {
                if i % 128 == 0 {
                    check(stop)?;
                }
                *value = self.kernel.sample(pcm, (first + i) as f64 * self.step);
                if !value.is_finite() {
                    return Err(INVALID.into());
                }
            }
            Ok(())
        })?;
        check(stop)?;
        Ok(out)
    }
}

/// Source fragment at its actual rate, up to 25 seconds. Equal rates
/// preserve the input bits. A nonempty source shorter than one output
/// sample is represented by one sample instead of dropping the fragment.
pub fn convert(
    pcm: &[f32],
    input_rate: f64,
    output_rate: f64,
    stop: &AtomicBool,
) -> Result<Vec<f32>, String> {
    RateCache::default().convert(pcm, input_rate, output_rate, stop)
}

pub struct Retuned {
    pub pcm: Vec<f32>,
    pub tuning: tuning::Tuning,
}

pub fn pitched(pcm: &[f32], source_rate: u32, stop: &AtomicBool) -> Result<Retuned, String> {
    pitched_cached(pcm, source_rate, &mut RateCache::default(), stop)
}

pub(super) fn pitched_cached(
    pcm: &[f32],
    source_rate: u32,
    cache: &mut RateCache,
    stop: &AtomicBool,
) -> Result<Retuned, String> {
    let mono = cache.convert(pcm, f64::from(source_rate), 16000., stop)?;
    let tuning = tuning::estimate(&mono, stop)?;
    let pcm = if tuning.ratio == 1. {
        mono
    } else {
        convert(&mono, 16000., 16000. / tuning.ratio, stop)?
    };
    super::spectral::validate_pcm(&pcm, 1, stop)?;
    Ok(Retuned { pcm, tuning })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn rate_conversion_preserves_passband_and_rejects_aliases() {
        // Independently evaluated with soxr 1.0.0 HQ on the same
        // f32 inputs: RMS 0.35355335, 0.35347539 and 2.4e-8.
        let stop = AtomicBool::new(false);
        for (freq, expected) in [(1000., 0.35355335), (6000., 0.35347539), (12000., 0.)] {
            let pcm: Vec<_> = (0..44100)
                .map(|i| (0.5 * (2. * PI * freq * f64::from(i) / 44100.).sin()) as f32)
                .collect();
            let y = convert(&pcm, 44100., 16000., &stop).unwrap();
            assert_eq!(y.len(), 16000);
            let mid = &y[1000..15000];
            let rms =
                (mid.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / mid.len() as f64).sqrt();
            assert!((rms - expected).abs() < 0.0005, "f={freq}, rms={rms}");
            if freq == 1000. {
                for (a, b) in y[1600..1604]
                    .iter()
                    .zip([0., 0.19134168, 0.35355341, 0.46193963])
                {
                    assert!((f64::from(*a) - b).abs() < 0.0002);
                }
            }
        }
    }

    #[test]
    fn cached_parallel_resampling_matches_serial_clock_and_bits() {
        let stop = AtomicBool::new(false);
        let mut cache = RateCache::default();
        for (input, output) in [
            (44100., 16000.),
            (48000., 16000.),
            (44100., 48000.),
            (16000., 16000. / 1.0023),
            (192000., 8000.),
            (8000., 192000.),
        ] {
            let pcm: Vec<_> = (0..2049)
                .map(|i| {
                    if i % 23 == 0 {
                        -0.
                    } else {
                        (i % 101) as f32 / 97. - 0.5
                    }
                })
                .collect();
            let count = (pcm.len() as f64 * output / input)
                .round_ties_even()
                .max(1.) as usize;
            let oracle = Kernel::new(input / output, &stop).unwrap();
            let expected: Vec<_> = (0..count)
                .map(|i| oracle.sample(&pcm, i as f64 * (input / output)).to_bits())
                .collect();
            for workers in [1, 2, 4] {
                let plan = cache.plan(input, output, &stop).unwrap();
                let actual = plan.render(&pcm, count, workers, &stop).unwrap();
                assert!(
                    actual
                        .iter()
                        .map(|v| v.to_bits())
                        .eq(expected.iter().copied())
                );
            }
            let first = cache
                .plan(input, output, &stop)
                .unwrap()
                .kernel
                .rows
                .as_ptr();
            let second = cache
                .plan(input, output, &stop)
                .unwrap()
                .kernel
                .rows
                .as_ptr();
            assert_eq!(first, second);
            let actual = cache.convert(&pcm, input, output, &stop).unwrap();
            assert!(
                actual
                    .iter()
                    .map(|v| v.to_bits())
                    .eq(expected.iter().copied())
            );
        }
        stop.store(true, Ordering::Release);
        assert_eq!(
            cache.convert(&[0.], 44100., 16000., &stop).unwrap_err(),
            crate::CANCELLED
        );
    }

    #[test]
    fn impulse_peak_uses_the_absolute_source_clock() {
        let stop = AtomicBool::new(false);
        let mut cache = RateCache::default();
        // Impulses on both sides of arbitrary worker boundaries. The
        // centered sinc kernel adds no causal group delay. Peak position
        // may differ by one destination sample due to discrete sampling.
        for (input, output) in [(44100., 16000.), (48000., 16000.), (16000., 15920.)] {
            let mut pcm = vec![0.; input as usize / 2];
            let impulses = [
                input as usize / 8,
                input as usize / 4,
                input as usize * 3 / 8,
            ];
            for at in impulses {
                pcm[at] = 1.;
            }
            let result = cache.convert(&pcm, input, output, &stop).unwrap();
            for at in impulses {
                let expected = (at as f64 * output / input).round_ties_even() as usize;
                let left = expected.saturating_sub(4);
                let right = (expected + 5).min(result.len());
                let peak = result[left..right]
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                    .unwrap()
                    .0
                    + left;
                assert!(peak.abs_diff(expected) <= 1);
                assert!(result[peak].abs() > 0.1);
            }
        }
    }

    #[test]
    #[ignore = "component benchmark; no whole-inference acceleration claim"]
    fn measured_resampling_cache_and_workers() {
        use std::{hint::black_box, time::Instant};

        let stop = AtomicBool::new(false);
        for (input, output) in [(44100., 16000.), (48000., 16000.)] {
            let pcm: Vec<_> = (0..input as usize * 4)
                .map(|i| (i % 97) as f32 / 97. - 0.5)
                .collect();
            let count = (pcm.len() as f64 * output / input).round_ties_even() as usize;
            let mut cache = RateCache::default();
            let plan = cache.plan(input, output, &stop).unwrap();
            let expected = plan.render(&pcm, count, 1, &stop).unwrap();
            let mut build_ns = Vec::new();
            let mut serial_ns = Vec::new();
            let mut parallel_ns = Vec::new();
            let workers = parallel::worker_cap();
            for trial in 0..5 {
                let start = Instant::now();
                black_box(Kernel::new(input / output, &stop).unwrap());
                build_ns.push(start.elapsed().as_nanos());
                for n in if trial % 2 == 0 {
                    [1, workers]
                } else {
                    [workers, 1]
                } {
                    let start = Instant::now();
                    let actual = plan.render(black_box(&pcm), count, n, &stop).unwrap();
                    let elapsed = start.elapsed().as_nanos();
                    assert!(
                        actual
                            .iter()
                            .zip(&expected)
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                    );
                    black_box(actual);
                    if n == 1 && workers > 1 {
                        serial_ns.push(elapsed);
                    } else if workers > 1 {
                        parallel_ns.push(elapsed);
                    } else {
                        serial_ns.push(elapsed);
                    }
                }
            }
            build_ns.sort_unstable();
            serial_ns.sort_unstable();
            parallel_ns.sort_unstable();
            let serial = serial_ns[serial_ns.len() / 2];
            let parallel = parallel_ns.get(2).copied().unwrap_or(serial);
            println!(
                "M1_RATE_PLAN input={input} output={output} workers={workers} build_ns={} serial_ns={serial} parallel_ns={parallel} table_bytes={} exact=true",
                build_ns[2],
                plan.kernel.rows.len() * 4
            );
        }
    }

    #[test]
    fn bounded_range_rate_matches_absolute_kernel_across_partitions_and_seeks() {
        let stop = AtomicBool::new(false);
        for (input, output) in [(22050, 44100), (48000, 44100), (192000, 44100)] {
            let pcm: Vec<_> = (0..8231).map(|i| (i % 101) as f32 / 97. - 0.5).collect();
            let plan = RangeRate::new(input, output, pcm.len(), &stop).unwrap();
            let expected: Vec<_> = (0..plan.frames())
                .map(|i| {
                    let (base, fraction) = plan.position(i);
                    plan.kernel.sample_at(&pcm, base, fraction)
                })
                .collect();
            let mut result = vec![0.; plan.frames()];
            for at in (0..result.len()).step_by(137) {
                let count = 137.min(result.len() - at);
                let window = plan.source_window(at, count).unwrap();
                assert!(window.len() <= plan.window_capacity());
                plan.render(at, &pcm[window], &mut result[at..at + count], &stop)
                    .unwrap();
            }
            assert!(
                result
                    .iter()
                    .map(|v| v.to_bits())
                    .eq(expected.iter().map(|v| v.to_bits()))
            );
            for at in [plan.frames() - 1, 7, 0] {
                let mut out = [0.; 1];
                let window = plan.source_window(at, 1).unwrap();
                plan.render(at, &pcm[window], &mut out, &stop).unwrap();
                assert_eq!(out[0].to_bits(), expected[at].to_bits());
            }
            let mut out = [1.; 3];
            assert!(plan.render(0, &[], &mut out, &stop).is_err());
            assert_eq!(out, [0.; 3]);
            let window = plan.source_window(0, 3).unwrap();
            stop.store(true, Ordering::Release);
            assert!(plan.render(0, &pcm[window], &mut out, &stop).is_err());
            assert_eq!(out, [0.; 3]);
            stop.store(false, Ordering::Release);
        }
    }

    #[test]
    fn bounded_range_rate_rejects_aliases_and_uses_exact_rounded_duration() {
        let stop = AtomicBool::new(false);
        let plan = RangeRate::new(96000, 44100, 9601, &stop).unwrap();
        assert_eq!(plan.frames(), 4410);
        for freq in [1000., 30000.] {
            let pcm: Vec<_> = (0..9601)
                .map(|i| (0.5 * (2. * PI * freq * f64::from(i) / 96000.).sin()) as f32)
                .collect();
            let mut out = [0.; 2048];
            let window = plan.source_window(500, out.len()).unwrap();
            plan.render(500, &pcm[window], &mut out, &stop).unwrap();
            let rms =
                (out.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / out.len() as f64).sqrt();
            if freq < 22050. {
                assert!((rms - 0.35355).abs() < 0.002, "{rms}");
            } else {
                assert!(rms < 0.0005, "{rms}");
            }
        }
    }

    #[test]
    fn identity_invalid_short_and_cancel() {
        let stop = AtomicBool::new(false);
        let pcm = [-0., 0.5, -0.3];
        let same = convert(&pcm, 44100., 44100., &stop).unwrap();
        assert_eq!(
            same.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pcm.map(f32::to_bits)
        );
        assert_eq!(convert(&[0.], 192000., 8000., &stop).unwrap(), [0.]);
        assert!(convert(&[f32::NAN], 44100., 16000., &stop).is_err());
        assert!(convert(&pcm, 0., 16000., &stop).is_err());
        assert!(convert(&[], 44100., 16000., &stop).is_err());
        stop.store(true, Ordering::Release);
        assert_eq!(
            convert(&pcm, 44100., 44100., &stop).unwrap_err(),
            crate::CANCELLED
        );
    }
}
