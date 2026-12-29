//! Dettato 2.0.1 grouper/retune.py tuning estimator (KobiMusic 097b0bd,
//! Apache-2.0). Mono 16 kHz. This returns the intended source-time ratio;
//! it does not resample the signal or claim equivalence to soxr HQ.
use super::{
    check,
    spectral::{Fft, validate_pcm},
    transcriber::RATE,
    tuning_math::{Math, Native},
};
use std::{
    f64::consts::TAU,
    marker::PhantomData,
    sync::{OnceLock, atomic::AtomicBool},
};

const N: usize = 8192;
const HOP: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub cents: f64,
    pub strength: f64,
    pub shift: f64,
    /// t_source = t_retuned * ratio.
    pub ratio: f64,
}

#[cfg(test)]
fn result(cents: f64, strength: f64) -> Tuning {
    result_with::<Native>(cents, strength)
}

fn result_with<M: Math>(cents: f64, strength: f64) -> Tuning {
    let shift = if cents.abs() >= 10. && strength >= 0.12 {
        -cents
    } else {
        0.
    };
    Tuning {
        cents,
        strength,
        shift,
        ratio: M::pow2(shift / 1200.),
    }
}

type Tap = (usize, f32, f32);

// Fixed, immutable coefficients only. Scratch, salience and reduction
// state belong to each estimate and never enter the process-wide cache.
struct Plan<M: Math> {
    fft: Fft,
    grid: Vec<f64>,
    taps: Vec<Vec<Tap>>,
    math: PhantomData<M>,
}

impl<M: Math> Plan<M> {
    fn new(cancel: &AtomicBool) -> Result<Self, String> {
        check(cancel)?;
        let fft = Fft::new_with::<M>(N)?;
        let first = 1200. * M::log2(65f64 / 440.);
        let last = 1200. * M::log2(1000f64 / 440.);
        let grid: Vec<_> = (0..((last - first) / 5.).ceil() as usize)
            .map(|i| first + 5. * i as f64)
            .collect();
        // Precompute the fixed interpolation coefficients for each harmonic.
        let taps: Vec<_> = grid
            .iter()
            .map(|&c| {
                let f = 440. * M::pow2(c / 1200.);
                (1..=6)
                    .filter_map(|h| {
                        let bin = f * h as f64 * N as f64 / RATE as f64;
                        (bin < (fft.bins() - 2) as f64).then(|| {
                            let i = bin.floor() as usize;
                            (i, (bin - i as f64) as f32, M::harmonic_weight(h - 1))
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        check(cancel)?;
        Ok(Self {
            fft,
            grid,
            taps,
            math: PhantomData,
        })
    }

    fn estimate_validated(&self, pcm: &[f32], cancel: &AtomicBool) -> Result<Tuning, String> {
        check(cancel)?;
        if pcm.len() < N {
            return Ok(result_with::<M>(0., 0.));
        }
        let mut work = self.fft.scratch();
        let mut spectrum = vec![0f32; self.fft.bins()];
        let mut salience = vec![0f32; self.grid.len()];
        let (mut real, mut imag, mut weight) = (0., 0., 0.);
        for start in (0..=pcm.len() - N).step_by(HOP) {
            self.fft
                .transform(pcm, start as isize, true, &mut work, cancel)?;
            for (dst, &(r, i)) in spectrum.iter_mut().zip(&work) {
                *dst = (M::hypot(r, i) as f32).sqrt();
                if !dst.is_finite() {
                    return Err(super::INVALID.into());
                }
            }
            for (dst, row) in salience.iter_mut().zip(&self.taps) {
                *dst = row
                    .iter()
                    .map(|&(i, frac, w)| w * ((1. - frac) * spectrum[i] + frac * spectrum[i + 1]))
                    .sum();
            }
            let max = salience.iter().copied().fold(0., f32::max);
            if max <= 0. {
                continue;
            }
            for (i, w) in salience.windows(3).enumerate() {
                let (a, b, c) = (w[0], w[1], w[2]);
                if b > a && b >= c && b > 0.5 * max {
                    let d = (0.5 * (a - c) / (a - 2. * b + c - 1e-12)).clamp(-1., 1.);
                    let cents = (self.grid[i + 1] + 5. * f64::from(d) + 50.).rem_euclid(100.) - 50.;
                    let (s, c) = M::sin_cos(TAU * cents / 100.);
                    real += f64::from(b) * c;
                    imag += f64::from(b) * s;
                    weight += f64::from(b);
                }
            }
            check(cancel)?;
        }
        if weight == 0. {
            return Ok(result_with::<M>(0., 0.));
        }
        let cents = (M::atan2(imag, real) * 100. / TAU + 50.).rem_euclid(100.) - 50.;
        Ok(result_with::<M>(
            cents,
            (M::hypot(real, imag) / weight).min(1.),
        ))
    }
}

// A failed or cancelled construction is never published. Concurrent first
// callers may compute the same fixed coefficients independently; only
// one immutable plan is retained. No audio or per-recording data is kept.
fn native_plan(cancel: &AtomicBool) -> Result<&'static Plan<Native>, String> {
    static PLAN: OnceLock<Plan<Native>> = OnceLock::new();
    check(cancel)?;
    if PLAN.get().is_none() {
        let built = Plan::<Native>::new(cancel)?;
        check(cancel)?;
        let _ = PLAN.set(built);
    }
    check(cancel)?;
    PLAN.get().ok_or_else(|| super::INVALID.into())
}

/// Six-harmonic salience on the 5-cent grid, local peak interpolation
/// and weighted circular mean modulo a semitone.
pub fn estimate(pcm: &[f32], cancel: &AtomicBool) -> Result<Tuning, String> {
    validate_pcm(pcm, 1, cancel)?;
    if pcm.len() < N {
        return Ok(result_with::<Native>(0., 0.));
    }
    native_plan(cancel)?.estimate_validated(pcm, cancel)
}

/// Consumed-engine research only. No production estimator or cache changes.
#[cfg(feature = "frontend-research")]
pub(super) fn estimate_portable_research(
    pcm: &[f32],
    cancel: &AtomicBool,
) -> Result<Tuning, String> {
    use super::tuning_math::Portable;
    validate_pcm(pcm, 1, cancel)?;
    if pcm.len() < N {
        return Ok(result_with::<Portable>(0., 0.));
    }
    Plan::<Portable>::new(cancel)?.estimate_validated(pcm, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn numpy_reference_on_tuned_and_detuned_harmonic_tones() {
        let stop = AtomicBool::new(false);
        for (cents, expected, strength) in [
            (0., -0.5273303, 0.99904088),
            (30., 29.411385, 0.99920560),
            (-27., -27.099628, 0.99802900),
        ] {
            let freq = 440. * 2f64.powf(cents / 1200.);
            let pcm: Vec<_> = (0..RATE)
                .map(|i| {
                    let a = TAU * freq * i as f64 / RATE as f64;
                    (0.3 * a.sin() + 0.15 * (2. * a).sin() + 0.075 * (3. * a).sin()) as f32
                })
                .collect();
            let got = estimate(&pcm, &stop).unwrap();
            assert!((got.cents - expected).abs() < 0.08, "{got:?}");
            assert!((got.strength - strength).abs() < 0.001);
            if cents == 0. {
                assert_eq!(got.ratio, 1.);
            } else {
                assert_eq!(got.shift, -got.cents);
                assert_eq!(got.ratio, 2f64.powf(-got.cents / 1200.));
            }
        }
    }

    #[test]
    fn silence_short_input_bad_input_and_cancel() {
        let stop = AtomicBool::new(false);
        assert_eq!(estimate(&[0.; 10], &stop).unwrap(), result(0., 0.));
        assert_eq!(estimate(&vec![0.; N], &stop).unwrap(), result(0., 0.));
        assert!(estimate(&[f32::INFINITY], &stop).is_err());
        stop.store(true, Ordering::Release);
        assert_eq!(estimate(&[0.; 10], &stop).unwrap_err(), crate::CANCELLED);
    }
}

#[cfg(test)]
#[path = "numeric_proof.rs"]
mod numeric_proof;

#[cfg(test)]
mod portable_stages;

#[cfg(test)]
mod portable_study;
