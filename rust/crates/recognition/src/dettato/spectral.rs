//! Shared, bounded radix-2 real spectrum for the pitched Dettato stages.
//! The source HCQT uses a periodic Hann window; tuning uses symmetric Hann.
//! Drum spectra additionally use Bluestein convolution for exact odd/mixed lengths.
use super::{
    INVALID, check,
    transcriber::RATE,
    tuning_math::{Math, Native},
};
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
        Self::new_with::<Native>(n)
    }

    pub(super) fn new_with<M: Math>(n: usize) -> Result<Self, String> {
        if n > 8192 {
            return Err("Неподдерживаемый размер FFT Dettato".into());
        }
        Self::radix_with::<M>(n)
    }

    fn radix(n: usize) -> Result<Self, String> {
        Self::radix_with::<Native>(n)
    }

    fn radix_with<M: Math>(n: usize) -> Result<Self, String> {
        if !(128..=16384).contains(&n) || !n.is_power_of_two() {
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
                    let (s, c) = M::sin_cos(-TAU * i as f64 / n as f64);
                    (c, s)
                })
                .collect(),
            periodic: (0..n)
                .map(|i| (0.5 - 0.5 * M::cos(TAU * i as f64 / n as f64)) as f32)
                .collect(),
            symmetric: (0..n)
                .map(|i| (0.5 - 0.5 * M::cos(TAU * i as f64 / (n - 1) as f64)) as f32)
                .collect(),
        })
    }

    pub(super) fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    pub(super) fn scratch(&self) -> Vec<(f64, f64)> {
        vec![(0., 0.); self.n]
    }

    #[cfg(test)]
    pub(super) fn numeric_roots(&self) -> &[(f64, f64)] {
        &self.roots
    }

    #[cfg(test)]
    pub(super) fn numeric_window(&self, symmetric: bool) -> &[f32] {
        if symmetric {
            &self.symmetric
        } else {
            &self.periodic
        }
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
        self.butterflies(work, cancel)
    }

    fn butterflies(&self, work: &mut [(f64, f64)], cancel: &AtomicBool) -> Result<(), String> {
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

    fn complex(
        &self,
        work: &mut [(f64, f64)],
        inverse: bool,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if work.len() != self.n {
            return Err(INVALID.into());
        }
        for (i, &j) in self.rev.iter().enumerate() {
            if i < j {
                work.swap(i, j);
            }
        }
        if inverse {
            for v in &mut *work {
                v.1 = -v.1;
            }
        }
        self.butterflies(work, stop)?;
        if inverse {
            let n = self.n as f64;
            for v in &mut *work {
                *v = (v.0 / n, -v.1 / n);
            }
        }
        check(stop)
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

fn mul(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

/// Exact DFT length via convolution, not a different FFT length with
/// interpolated frequencies. The convolution itself reuses radix-2.
pub(super) struct DrumFft {
    n: usize,
    fft: Fft,
    chirp: Vec<(f64, f64)>,
    kernel: Vec<(f64, f64)>,
    window: Vec<f32>,
}

impl DrumFft {
    pub(super) fn new(n: usize, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        if !matches!(n, 512 | 1411 | 6144) {
            return Err(INVALID.into());
        }
        let m = if n.is_power_of_two() {
            n
        } else {
            (2 * n - 1).next_power_of_two()
        };
        let fft = Fft::radix(m)?;
        let mut chirp = Vec::new();
        let mut kernel = Vec::new();
        let mut window = Vec::new();
        if m != n {
            chirp = (0..n)
                .map(|i| {
                    let a = -std::f64::consts::PI * ((i * i) % (2 * n)) as f64 / n as f64;
                    let (s, c) = a.sin_cos();
                    (c, s)
                })
                .collect();
            kernel = fft.scratch();
            kernel[0] = (1., 0.);
            for (i, &(c, s)) in chirp.iter().enumerate().skip(1) {
                kernel[i] = (c, -s);
                kernel[m - i] = (c, -s);
            }
            fft.complex(&mut kernel, false, stop)?;
            window = (0..n)
                .map(|i| (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) as f32)
                .collect();
        }
        Ok(Self {
            n,
            fft,
            chirp,
            kernel,
            window,
        })
    }

    pub(super) fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    pub(super) fn scratch(&self) -> Vec<(f64, f64)> {
        self.fft.scratch()
    }

    pub(super) fn power(
        &self,
        pcm: &[f32],
        center: usize,
        work: &mut [(f64, f64)],
        out: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if work.len() != self.fft.n || out.len() != self.bins() {
            return Err(INVALID.into());
        }
        let start = center as isize - (self.n / 2) as isize;
        if self.chirp.is_empty() {
            self.fft.transform(pcm, start, false, work, stop)?;
        } else {
            work.fill((0., 0.));
            for (i, (&w, &c)) in self.window.iter().zip(&self.chirp).enumerate() {
                let x = usize::try_from(start + i as isize)
                    .ok()
                    .and_then(|j| pcm.get(j))
                    .copied()
                    .unwrap_or(0.);
                work[i] = mul((f64::from(x * w), 0.), c);
            }
            self.fft.complex(work, false, stop)?;
            for (v, &k) in work.iter_mut().zip(&self.kernel) {
                *v = mul(*v, k);
            }
            self.fft.complex(work, true, stop)?;
            for (v, &c) in work.iter_mut().zip(&self.chirp) {
                *v = mul(*v, c);
            }
        }
        // Drum reference uses complex abs() ** 2 (F32), not the
        // pitched frontend's separate real-square + imag-square.
        for (dst, &(r, i)) in out.iter_mut().zip(work.iter()) {
            let magnitude = (r as f32).hypot(i as f32);
            *dst = magnitude * magnitude;
            if !dst.is_finite() {
                return Err(INVALID.into());
            }
        }
        check(stop)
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

    #[test]
    fn drum_exact_dft_lengths_match_direct_reference() {
        let stop = AtomicBool::new(false);
        let pcm: Vec<_> = (0..1733)
            .map(|i| ((i * 37 % 251) as f32 - 125.) / 512.)
            .collect();
        for n in [512, 1411, 6144] {
            let fft = DrumFft::new(n, &stop).unwrap();
            let mut work = fft.scratch();
            let mut power = vec![0.; fft.bins()];
            for center in [0, 736, 1732] {
                fft.power(&pcm, center, &mut work, &mut power, &stop)
                    .unwrap();
                for k in [0, 1, 7, n / 8, n / 2] {
                    let (mut r, mut im) = (0., 0.);
                    for i in 0..n {
                        let v = usize::try_from(center as isize + i as isize - (n / 2) as isize)
                            .ok()
                            .and_then(|j| pcm.get(j))
                            .copied()
                            .unwrap_or(0.);
                        let w = (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) as f32;
                        let x = f64::from(v * w);
                        let a = -TAU * (i * k) as f64 / n as f64;
                        r += x * a.cos();
                        im += x * a.sin();
                    }
                    let expected = (r.hypot(im) as f32).powi(2);
                    assert!((power[k] - expected).abs() < 2e-5 * expected.max(1.));
                }
            }
        }
    }
}
