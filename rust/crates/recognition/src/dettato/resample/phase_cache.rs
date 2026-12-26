//! Exact periodic interpolation for integer-rate, seekable PCM only.
//! The floating Dettato retuning clock and its kernel remain unchanged.
//! Preserve f64 interpolation, multiply/add order, implicit zero padding
//! and every final f32 bit. Large coprime periods use the original path.
use super::{INVALID, Kernel, PHASES};
use crate::operation::OperationError;
use std::sync::atomic::AtomicBool;

const MAX_PHASES: usize = 512;
const MAX_BYTES: usize = 1024 * 1024;

pub(super) struct PhaseCache {
    period: usize,
    advance: usize,
    bases: Vec<usize>,
    weights: Vec<f64>,
    radius: usize,
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl PhaseCache {
    pub(super) fn new(
        kernel: &Kernel,
        input: u32,
        output: u32,
        frames: usize,
        stop: &AtomicBool,
    ) -> Result<Option<Self>, OperationError> {
        OperationError::check_stop(stop)?;
        let common = gcd(input, output);
        let period = (output / common) as usize;
        let advance = (input / common) as usize;
        let taps = 2 * kernel.radius;
        let bytes = period
            .checked_mul(taps * std::mem::size_of::<f64>() + std::mem::size_of::<usize>())
            .ok_or(INVALID)?;
        // A short recording would not amortize the extra table. Refuse
        // only the optimization, not the audio. No global cache or disk.
        if period > MAX_PHASES || bytes > MAX_BYTES || frames < 4 * period {
            return Ok(None);
        }
        let mut bases = Vec::new();
        let mut weights = Vec::new();
        // The original kernel is already ready. Memory pressure simply
        // leaves the old exact path available.
        if bases.try_reserve_exact(period).is_err()
            || weights.try_reserve_exact(period * taps).is_err()
        {
            return Ok(None);
        }
        for i in 0..period {
            OperationError::check_stop(stop)?;
            let n = i as u64 * u64::from(input);
            let base = n / u64::from(output);
            let fraction = (n % u64::from(output)) as f64 / f64::from(output);
            // Same expressions and f64 conversion boundary as sample_at.
            let phase = fraction * PHASES as f64;
            let p = (phase.floor() as usize).min(PHASES - 1);
            let frac = phase - p as f64;
            bases.push(base as usize);
            let a = &kernel.rows[p * taps..(p + 1) * taps];
            let b = &kernel.rows[(p + 1) * taps..(p + 2) * taps];
            for (&c, &d) in a.iter().zip(b) {
                let c = f64::from(c);
                weights.push(c + frac * (f64::from(d) - c));
            }
        }
        OperationError::check_stop(stop)?;
        Ok(Some(Self {
            period,
            advance,
            bases,
            weights,
            radius: kernel.radius,
        }))
    }

    pub(super) fn sample(&self, pcm: &[f32], origin: usize, index: usize) -> f32 {
        let phase = index % self.period;
        let base = (index / self.period) * self.advance + self.bases[phase] - origin;
        let taps = 2 * self.radius;
        let left = base as isize - (self.radius - 1) as isize;
        let first = (-left).max(0) as usize;
        let end = (pcm.len() as isize - left).clamp(0, taps as isize) as usize;
        if first >= end {
            return 0.;
        }
        let start = (left + first as isize) as usize;
        let row = &self.weights[phase * taps + first..phase * taps + end];
        let mut sum = 0.;
        for (&x, &w) in pcm[start..start + end - first].iter().zip(row) {
            sum += f64::from(x) * w;
        }
        sum as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dettato::resample::RangeRate;
    use std::sync::atomic::Ordering;

    #[test]
    fn periodic_interpolation_matches_all_reference_bits_and_fallbacks() {
        let stop = AtomicBool::new(false);
        for (input, output, expected_cache) in [
            (8000, 44100, true),
            (11025, 44100, true),
            (22050, 44100, true),
            (48000, 44100, true),
            (96000, 44100, true),
            (192000, 44100, true),
            (44100, 48000, true),
            (44100, 16000, true),
            (44101, 44100, false),
            (192000, 8000, true),
        ] {
            let pcm: Vec<_> = (0..16391)
                .map(|i| match i % 43 {
                    0 => -0.,
                    1 => 1.,
                    2 => -1.,
                    _ => (i % 313) as f32 / 157. - 1.,
                })
                .collect();
            let plan = RangeRate::new(input, output, pcm.len(), &stop).unwrap();
            assert_eq!(plan.phases.is_some(), expected_cache, "{input}/{output}");
            for at in (0..plan.frames()).step_by(137) {
                let n = 137.min(plan.frames() - at);
                let window = plan.source_window(at, n).unwrap();
                let mut old = vec![0.; n];
                let mut new = old.clone();
                plan.render_mode(at, &pcm[window.clone()], &mut old, None, &stop)
                    .unwrap();
                plan.render(at, &pcm[window], &mut new, &stop).unwrap();
                assert!(
                    new.iter().zip(old).all(|(a, b)| a.to_bits() == b.to_bits()),
                    "{input}/{output} at {at}"
                );
            }
            for at in [plan.frames() - 1, plan.frames() / 2, 0] {
                let window = plan.source_window(at, 1).unwrap();
                let mut a = [0.];
                let mut b = [0.];
                plan.render_mode(at, &pcm[window.clone()], &mut a, None, &stop)
                    .unwrap();
                plan.render(at, &pcm[window], &mut b, &stop).unwrap();
                assert_eq!(a[0].to_bits(), b[0].to_bits());
            }
            let window = plan.source_window(0, 1).unwrap();
            stop.store(true, Ordering::Release);
            let mut cancelled = [1.];
            assert!(plan.render(0, &pcm[window], &mut cancelled, &stop).is_err());
            assert_eq!(cancelled, [0.]);
            stop.store(false, Ordering::Release);
        }
        let short = RangeRate::new(48000, 44100, 1, &stop).unwrap();
        assert!(short.phases.is_none());
    }

    #[test]
    #[ignore = "paired exact integer-rate component measurement"]
    fn measured_periodic_range_conversion() {
        use std::{hint::black_box, time::Instant};
        let stop = AtomicBool::new(false);
        for input in [48000, 96000, 192000] {
            let pcm: Vec<_> = (0..input as usize * 3)
                .map(|i| (i % 313) as f32 / 157. - 1.)
                .collect();
            let plan = RangeRate::new(input, 44100, pcm.len(), &stop).unwrap();
            let phases = plan.phases.as_ref().unwrap();
            let render = |cache: Option<&PhaseCache>| {
                let mut out = vec![0.; plan.frames()];
                let start = Instant::now();
                for (index, block) in out.chunks_mut(RangeRate::BLOCK).enumerate() {
                    let at = index * RangeRate::BLOCK;
                    let window = plan.source_window(at, block.len()).unwrap();
                    plan.render_mode(at, black_box(&pcm[window]), block, cache, &stop)
                        .unwrap();
                }
                (out, start.elapsed().as_secs_f64() * 1000.)
            };
            let expected = render(None).0;
            let mut old_times = Vec::new();
            let mut new_times = Vec::new();
            for pair in 0..5 {
                let (old, new) = if pair % 2 == 0 {
                    let a = render(None);
                    let b = render(Some(phases));
                    (a, b)
                } else {
                    let b = render(Some(phases));
                    let a = render(None);
                    (a, b)
                };
                assert!(
                    old.0
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
                assert!(
                    new.0
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
                old_times.push(old.1);
                new_times.push(new.1);
                println!(
                    "PN_PHASE_CACHE_PAIR input={input} pair={pair} old_ms={:.6} new_ms={:.6}",
                    old.1, new.1
                );
            }
            old_times.sort_by(f64::total_cmp);
            new_times.sort_by(f64::total_cmp);
            println!(
                "PN_PHASE_CACHE_RESULT input={input} output=44100 pairs=5 frames={} old_median_ms={:.6} new_median_ms={:.6} extra_bytes={}",
                plan.frames(),
                old_times[2],
                new_times[2],
                phases.weights.len() * 8 + phases.bases.len() * std::mem::size_of::<usize>()
            );
        }
    }
}
