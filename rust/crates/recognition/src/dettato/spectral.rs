//! Shared, bounded radix-2 real spectrum for the pitched Dettato stages.
//! The source HCQT uses a periodic Hann window; tuning uses symmetric Hann.
//! Non-power-of-two drum FFTs will need a separate, verified extension.
use super::{INVALID, check, transcriber::RATE};
use std::{f64::consts::TAU, sync::atomic::AtomicBool};

pub(super) const MAX_PCM: usize = 25 * RATE;

pub(super) fn validate_pcm(pcm: &[f32], min: usize, cancel: &AtomicBool) -> Result<(), String> {
    validate_pcm_limit(pcm, min, MAX_PCM, cancel)
}

pub(super) fn validate_pcm_limit(
    pcm: &[f32],
    min: usize,
    max: usize,
    cancel: &AtomicBool,
) -> Result<(), String> {
    check(cancel)?;
    if !(min..=max).contains(&pcm.len()) {
        return Err(INVALID.into());
    }
    for chunk in pcm.chunks(16384) {
        check(cancel)?;
        if !chunk.iter().all(|v| v.is_finite()) {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

pub(super) struct Fft {
    n: usize,
    rev: Vec<usize>,
    roots: Vec<(f64, f64)>,
    periodic: Vec<f32>,
    symmetric: Vec<f32>,
}

impl Fft {
    pub(super) fn new(n: usize) -> Result<Self, String> {
        if !(128..=8192).contains(&n) || !n.is_power_of_two() {
            return Err("Неподдерживаемый размер FFT Dettato".into());
        }
        let bits = n.trailing_zeros();
        Ok(Self {
            n,
            rev: (0..n)
                .map(|i| i.reverse_bits() >> (usize::BITS - bits))
                .collect(),
            roots: (0..n / 2)
                .map(|i| {
                    let (s, c) = (-TAU * i as f64 / n as f64).sin_cos();
                    (c, s)
                })
                .collect(),
            periodic: (0..n)
                .map(|i| (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) as f32)
                .collect(),
            symmetric: (0..n)
                .map(|i| (0.5 - 0.5 * (TAU * i as f64 / (n - 1) as f64).cos()) as f32)
                .collect(),
        })
    }

    pub(super) fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    pub(super) fn scratch(&self) -> Vec<(f64, f64)> {
        vec![(0., 0.); self.n]
    }

    // start is the first source sample, possibly negative at a padded edge.
    // The input product is rounded to f32 before the FFT, as in torch/numpy.
    pub(super) fn transform(
        &self,
        pcm: &[f32],
        start: isize,
        symmetric: bool,
        work: &mut [(f64, f64)],
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        check(cancel)?;
        let window = if symmetric {
            &self.symmetric
        } else {
            &self.periodic
        };
        for (i, &w) in window.iter().enumerate() {
            let x = usize::try_from(start + i as isize)
                .ok()
                .and_then(|j| pcm.get(j))
                .copied()
                .unwrap_or(0.);
            work[self.rev[i]] = (f64::from(x * w), 0.);
        }
        let mut len = 2;
        while len <= self.n {
            check(cancel)?;
            let half = len / 2;
            let step = self.n / len;
            for block in work.chunks_exact_mut(len) {
                let (left, right) = block.split_at_mut(half);
                for (i, (a, b)) in left.iter_mut().zip(right).enumerate() {
                    let (c, s) = self.roots[i * step];
                    let (r, im) = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                    *b = (a.0 - r, a.1 - im);
                    *a = (a.0 + r, a.1 + im);
                }
            }
            len *= 2;
        }
        Ok(())
    }

    pub(super) fn centered_power(
        &self,
        pcm: &[f32],
        center: usize,
        work: &mut [(f64, f64)],
        out: &mut [f32],
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        self.transform(
            pcm,
            center as isize - (self.n / 2) as isize,
            false,
            work,
            cancel,
        )?;
        for (value, &(r, i)) in out.iter_mut().zip(&work[..self.bins()]) {
            let (r, i) = (r as f32, i as f32);
            *value = r * r + i * i;
            if !value.is_finite() {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_agrees_with_direct_dft_and_center_padding() {
        let fft = Fft::new(128).unwrap();
        let pcm: Vec<_> = (0..83).map(|i| (i % 13) as f32 / 13.).collect();
        let mut work = fft.scratch();
        let mut power = vec![0.; fft.bins()];
        let c = AtomicBool::new(false);
        for center in [0, 40, 82] {
            fft.centered_power(&pcm, center, &mut work, &mut power, &c)
                .unwrap();
            for (k, &actual) in power.iter().enumerate() {
                let (mut r, mut im) = (0., 0.);
                for i in 0..128 {
                    let s = usize::try_from(center as isize + i as isize - 64)
                        .ok()
                        .and_then(|j| pcm.get(j))
                        .copied()
                        .unwrap_or(0.);
                    let x = f64::from(s * fft.periodic[i]);
                    let a = -TAU * (i * k) as f64 / 128.;
                    r += x * a.cos();
                    im += x * a.sin();
                }
                let expected = (r * r + im * im) as f32;
                assert!((actual - expected).abs() <= 1e-4 * expected.max(1.));
            }
        }
        assert!(Fft::new(1411).is_err());
    }
}
