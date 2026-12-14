//! Bounded native windowed-sinc sample-rate conversion for Dettato.
//! No network, native DLL or dependency. Uses a Kaiser low-pass kernel,
//! interpolated polyphase coefficients and explicit zero padding. This
//! is an independent implementation, not libsoxr HQ byte parity.
use super::{INVALID, check, spectral::validate_pcm_limit, tuning};
use std::{f64::consts::PI, sync::atomic::AtomicBool};

const PHASES: usize = 1024;
const MAX_RATE: f64 = 192_000.;
const MAX_SAMPLES: usize = 25 * 192_000;
const MAX_TAPS: usize = 4096;
const BETA: f64 = 10.5;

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
            check(stop)?;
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
        let phase = (pos - base as f64) * PHASES as f64;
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

/// Source fragment at its actual rate, up to 25 seconds. Equal rates
/// preserve the input bits. A nonempty source shorter than one output
/// sample is represented by one sample instead of dropping the fragment.
pub fn convert(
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
        return Ok(pcm.to_vec());
    }
    let count = (pcm.len() as f64 * output_rate / input_rate)
        .round_ties_even()
        .max(1.) as usize;
    if count > MAX_SAMPLES {
        return Err(INVALID.into());
    }
    let step = input_rate / output_rate;
    let kernel = Kernel::new(step, stop)?;
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| "Недостаточно памяти для преобразования звука")?;
    for i in 0..count {
        if i % 128 == 0 {
            check(stop)?;
        }
        let value = kernel.sample(pcm, i as f64 * step);
        if !value.is_finite() {
            return Err(INVALID.into());
        }
        out.push(value);
    }
    check(stop)?;
    Ok(out)
}

pub struct Retuned {
    pub pcm: Vec<f32>,
    pub tuning: tuning::Tuning,
}

pub fn pitched(pcm: &[f32], source_rate: u32, stop: &AtomicBool) -> Result<Retuned, String> {
    let mono = convert(pcm, f64::from(source_rate), 16000., stop)?;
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
