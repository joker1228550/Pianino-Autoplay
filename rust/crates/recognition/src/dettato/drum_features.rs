//! Native Dettato 2.0.1 drum features, KobiMusic 097b0bd,
//! drums/features.py (Apache-2.0). Exact 512 / 1411 / 6144 DFT
//! lengths, shared RMS gain, log-power mel and fine low-frequency bands.
use super::{
    INVALID, RATE, check, drum_warning,
    half::{pack, unpack},
    parallel, resample,
    spectral::{DrumFft, validate_pcm, validate_pcm_limit},
};
use std::sync::atomic::AtomicBool;

pub const BANDS: usize = 280;
pub const MEL: usize = 160;
pub const CQ: usize = 120;
const MAX_FRAMES: usize = 2500;
const FLOOR: f32 = 1e-5;

#[derive(Debug)]
pub struct Features {
    data: Vec<u16>,
}

impl Features {
    pub fn frames(&self) -> usize {
        self.data.len() / BANDS
    }

    pub fn half(&self) -> &[u16] {
        &self.data
    }

    pub fn row(&self, i: usize) -> Option<[f32; BANDS]> {
        let a = i.checked_mul(BANDS)?;
        let src = self.data.get(a..a.checked_add(BANDS)?)?;
        Some(std::array::from_fn(|j| unpack(src[j])))
    }
}

#[derive(Debug)]
pub enum Preparation {
    Skipped(&'static str),
    Short,
    Ready(Features),
}

struct Bank {
    filters: Vec<Vec<(usize, f32)>>,
}

impl Bank {
    fn mel(sr: usize, n: usize, count: usize, low: f64, high: f64) -> Self {
        let mel = |x: f64| 2595. * (1. + x / 700.).log10();
        let a = mel(low);
        let b = mel(high);
        let points: Vec<_> = (0..count + 2)
            .map(|i| {
                700. * (10f64.powf((a + (b - a) * i as f64 / (count + 1) as f64) / 2595.) - 1.)
            })
            .collect();
        // Upstream explicitly uses linspace to Nyquist, even for odd
        // n=1411. Do not silently use the even-length bin formula.
        let df = sr as f64 / 2. / (n / 2) as f64;
        let mut filters = Vec::with_capacity(count);
        for w in points.windows(3) {
            let mut row = Vec::new();
            let norm = (2. / (w[2] - w[0])) as f32;
            for i in 0..=n / 2 {
                let f = i as f64 * df;
                let v = ((f - w[0]) / (w[1] - w[0]))
                    .min((w[2] - f) / (w[2] - w[1]))
                    .max(0.) as f32;
                if v > 0. {
                    row.push((i, v * norm));
                }
            }
            filters.push(row);
        }
        Self { filters }
    }

    fn cq() -> Self {
        let n = 6144;
        let df = 16000. / n as f64;
        let center = |i: isize| 36.708 * 2f64.powf(i as f64 / 24.);
        let mut filters = Vec::with_capacity(CQ);
        for k in 0..CQ {
            let (lo, ce, hi) = (
                center(k as isize - 1),
                center(k as isize),
                center(k as isize + 1),
            );
            let mut row = Vec::new();
            let mut sum = 0.;
            for i in (lo / df).ceil() as usize..=(hi / df).floor() as usize {
                let f = i as f64 * df;
                let v = ((f - lo) / (ce - lo)).min((hi - f) / (hi - ce)).max(0.);
                if v > 0. {
                    sum += v;
                    row.push((i, v));
                }
            }
            if sum < 1. {
                let j = ce / df;
                let i = j.floor() as usize;
                let f = j - i as f64;
                row = vec![(i, 1. - f), (i + 1, f)];
                sum = 1.;
            }
            filters.push(
                row.into_iter()
                    .map(|(i, v)| (i, (v / sum) as f32))
                    .collect(),
            );
        }
        Self { filters }
    }
}

struct Reader {
    fft: DrumFft,
    bank: Bank,
    hop: usize,
    offset: usize,
}

impl Reader {
    fn apply(
        &self,
        pcm: &[f32],
        features: &mut Features,
        stop: &AtomicBool,
        workers: usize,
    ) -> Result<(), String> {
        // Preserve each bank's FFT, absolute frame centre, filter
        // reduction order and f16 quantisation. No shared mutable scratch.
        parallel::blocks(&mut features.data, BANDS, workers, |first, rows| {
            let mut work = self.fft.scratch();
            let mut power = vec![0.; self.fft.bins()];
            for (i, frame) in rows.chunks_exact_mut(BANDS).enumerate() {
                check(stop)?;
                self.fft
                    .power(pcm, (first + i) * self.hop, &mut work, &mut power, stop)?;
                let output = &mut frame[self.offset..self.offset + self.bank.filters.len()];
                for (dst, row) in output.iter_mut().zip(&self.bank.filters) {
                    let v = row.iter().map(|&(i, w)| power[i] * w).sum::<f32>();
                    *dst = pack((v + FLOOR).ln())?;
                }
            }
            check(stop)
        })
    }
}

pub struct Plan {
    lo: Reader,
    hi: Reader,
    cq: Reader,
}

impl Plan {
    pub fn new(stop: &AtomicBool) -> Result<Self, String> {
        Ok(Self {
            lo: Reader {
                fft: DrumFft::new(512, stop)?,
                bank: Bank::mel(16000, 512, 128, 20., 7800.),
                hop: 160,
                offset: 0,
            },
            hi: Reader {
                fft: DrumFft::new(1411, stop)?,
                bank: Bank::mel(RATE, 1411, 32, 7800., 20000.),
                hop: 441,
                offset: 128,
            },
            cq: Reader {
                fft: DrumFft::new(6144, stop)?,
                bank: Bank::cq(),
                hop: 160,
                offset: MEL,
            },
        })
    }

    fn pair(&self, high: &[f32], low: &[f32], stop: &AtomicBool) -> Result<Features, String> {
        let frames = low.len() / 160;
        let workers = parallel::spectral_workers(
            "drums",
            frames,
            frames.saturating_mul(BANDS).saturating_mul(256),
        );
        self.pair_workers(high, low, stop, workers)
    }

    fn pair_workers(
        &self,
        high: &[f32],
        low: &[f32],
        stop: &AtomicBool,
        workers: usize,
    ) -> Result<Features, String> {
        validate_pcm_limit(high, 1, 25 * RATE, stop)?;
        validate_pcm(low, 1, stop)?;
        // Odd high-band STFT has floor((L-1)/hop)+1 frames. Even
        // transforms include one extra centered frame, discarded.
        let frames = (low.len() / 160).min((high.len() - 1) / 441 + 1);
        if !(1..=MAX_FRAMES).contains(&frames) {
            return Err(INVALID.into());
        }
        let mut features = Features {
            data: vec![0; frames * BANDS],
        };
        // Banks stay sequential; each bank uses only bounded frame workers.
        self.lo.apply(low, &mut features, stop, workers)?;
        self.hi.apply(high, &mut features, stop, workers)?;
        self.cq.apply(low, &mut features, stop, workers)?;
        Ok(features)
    }

    /// Input is the original mono PCM with its original sampling rate.
    /// A missing or insufficient source rate is reported before any
    /// conversion, so upsampling cannot enable the drum model.
    pub fn prepare_source(
        &self,
        pcm: &[f32],
        source_rate: Option<u32>,
        stop: &AtomicBool,
    ) -> Result<Preparation, String> {
        check(stop)?;
        if let Some(reason) = drum_warning(source_rate) {
            return Ok(Preparation::Skipped(reason));
        }
        let rate = source_rate.ok_or(INVALID)?;
        if rate as usize == RATE {
            return self.prepare(pcm, source_rate, stop);
        }
        let high = resample::convert(pcm, f64::from(rate), RATE as f64, stop)?;
        self.prepare(&high, source_rate, stop)
    }

    /// pcm44 must be on the original (not pitch-retuned) 44.1 kHz
    /// timeline. Source rate is separately preserved: upsampling a
    /// 22 kHz recording must never enable the high-band model.
    pub fn prepare(
        &self,
        pcm44: &[f32],
        source_rate: Option<u32>,
        stop: &AtomicBool,
    ) -> Result<Preparation, String> {
        check(stop)?;
        if let Some(reason) = drum_warning(source_rate) {
            return Ok(Preparation::Skipped(reason));
        }
        validate_pcm_limit(pcm44, 1, 25 * RATE, stop)?;
        if pcm44.len() < RATE / 10 {
            return Ok(Preparation::Short);
        }
        let gain = level_gain(pcm44, stop)? as f32;
        let mut high = Vec::with_capacity(pcm44.len());
        for block in pcm44.chunks(16384) {
            check(stop)?;
            for &v in block {
                let x = v * gain;
                if !x.is_finite() {
                    return Err(INVALID.into());
                }
                high.push(x);
            }
        }
        let low = resample::convert(&high, RATE as f64, 16000., stop)?;
        Ok(Preparation::Ready(self.pair(&high, &low, stop)?))
    }
}

fn level_gain(pcm: &[f32], stop: &AtomicBool) -> Result<f64, String> {
    let mut sum = 0.;
    for block in pcm.chunks(16384) {
        check(stop)?;
        sum += block.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
    }
    let gain = 10f64.powf(-18. / 20.) / ((sum / pcm.len() as f64).sqrt() + 1e-9);
    if !gain.is_finite() {
        return Err(INVALID.into());
    }
    Ok(gain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_banks_match_independent_torch_cpu_half_values() {
        // Same deterministic, already level-normalized input pair
        // as independent Torch 2.10 STFT + NumPy 2.3.5 filters.
        let stop = AtomicBool::new(false);
        let high: Vec<_> = (0..6000)
            .map(|i| ((i * 37 % 251) as f32 - 125.) / 512.)
            .collect();
        let low: Vec<_> = (0..2177)
            .map(|i| ((i * 19 % 193) as f32 - 96.) / 256.)
            .collect();
        let plan = Plan::new(&stop).unwrap();
        let got = plan.pair(&high, &low, &stop).unwrap();
        assert_eq!(got.frames(), 13);
        assert_eq!(got.half().len(), 13 * BANDS);
        let bins = [0, 31, 63, 127, 128, 144, 159, 160, 161, 180, 219, 279];
        for (t, expected) in [
            (
                0,
                [
                    -4.1015625,
                    -3.79296875,
                    -2.078125,
                    -3.984375,
                    -2.60546875,
                    -0.77001953125,
                    -0.9091796875,
                    -1.2412109375,
                    -1.39453125,
                    -0.6123046875,
                    -3.66015625,
                    0.912109375,
                ],
            ),
            (
                3,
                [
                    -8.390625,
                    -7.21875,
                    -4.44140625,
                    -3.23828125,
                    -1.9052734375,
                    -0.1356201171875,
                    -0.1964111328125,
                    -1.1328125,
                    -1.4404296875,
                    -0.468505859375,
                    -2.13671875,
                    1.0380859375,
                ],
            ),
            (
                12,
                [
                    -8.5703125,
                    -5.63671875,
                    -4.328125,
                    -3.236328125,
                    -1.9052734375,
                    -0.1356201171875,
                    -0.1964111328125,
                    -1.6533203125,
                    -2.0625,
                    -0.78564453125,
                    -0.396484375,
                    0.869140625,
                ],
            ),
        ] {
            let row = got.row(t).unwrap();
            for (i, b) in bins.into_iter().zip(expected) {
                assert!(
                    (f64::from(row[i]) - b).abs() < 0.009,
                    "{t}:{i} {} != {b}",
                    row[i]
                );
            }
        }
        assert!(got.row(13).is_none());
    }

    #[test]
    fn source_rate_short_silence_and_cancellation() {
        let stop = AtomicBool::new(false);
        let plan = Plan::new(&stop).unwrap();
        assert!(matches!(
            plan.prepare(&[], None, &stop).unwrap(),
            Preparation::Skipped(_)
        ));
        assert!(matches!(
            plan.prepare(&[], Some(39999), &stop).unwrap(),
            Preparation::Skipped(_)
        ));
        assert!(matches!(
            plan.prepare(&[0.; 4409], Some(44100), &stop).unwrap(),
            Preparation::Short
        ));
        let Preparation::Ready(features) = plan.prepare(&[0.; 4410], Some(44100), &stop).unwrap()
        else {
            panic!("Expected valid drum features");
        };
        assert_eq!(features.frames(), 10);
        let Preparation::Ready(converted) = plan
            .prepare_source(&[0.; 4800], Some(48000), &stop)
            .unwrap()
        else {
            panic!("Expected converted 48 kHz drum features");
        };
        assert_eq!(converted.half(), features.half());
        assert!(matches!(
            plan.prepare_source(&[0.; 2205], Some(22050), &stop)
                .unwrap(),
            Preparation::Skipped(_)
        ));
        assert!(
            features
                .half()
                .iter()
                .all(|&v| v == pack(FLOOR.ln()).unwrap())
        );
        assert!((level_gain(&[1.; 16], &stop).unwrap() - 10f64.powf(-0.9)).abs() < 1e-8);
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(plan.prepare(&[], None, &stop).is_err());
    }

    #[test]
    fn all_three_drum_banks_match_every_half_bit_across_frame_partitions() {
        let stop = AtomicBool::new(false);
        let plan = Plan::new(&stop).unwrap();
        for frames in [1, 13, 207] {
            let high: Vec<_> = (0..441 * frames + 19)
                .map(|i| ((i * 37 % 251) as f32 - 125.) / 512.)
                .collect();
            let low: Vec<_> = (0..160 * frames + 17)
                .map(|i| ((i * 19 % 193) as f32 - 96.) / 256.)
                .collect();
            let a = plan.pair_workers(&high, &low, &stop, 1).unwrap();
            let b = plan.pair_workers(&high, &low, &stop, 4).unwrap();
            assert_eq!(a.frames(), frames);
            assert_eq!(a.half(), b.half());
        }
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(plan.pair_workers(&[0.; 441], &[0.; 160], &stop, 4).is_err());
    }

    #[test]
    #[ignore = "explicit release timing probe, not a speed assertion"]
    fn measured_drum_spectra_parallel() {
        use std::time::Instant;
        let stop = AtomicBool::new(false);
        let plan = Plan::new(&stop).unwrap();
        let high: Vec<_> = (0..8 * RATE + 19)
            .map(|i| ((i * 37 % 251) as f32 - 125.) / 512.)
            .collect();
        let low: Vec<_> = (0..8 * 16000 + 17)
            .map(|i| ((i * 19 % 193) as f32 - 96.) / 256.)
            .collect();
        let count = parallel::worker_cap();
        let mut times = [Vec::new(), Vec::new()];
        let mut reference = None;
        for trial in 0..3 {
            for arm in [trial % 2, 1 - trial % 2] {
                let t = Instant::now();
                let result = plan
                    .pair_workers(&high, &low, &stop, if arm == 0 { 1 } else { count })
                    .unwrap();
                times[arm].push(t.elapsed().as_nanos());
                if let Some(expected) = &reference {
                    assert_eq!(result.half(), expected);
                } else {
                    reference = Some(result.half().to_vec());
                }
            }
        }
        println!(
            "PN_SPECTRAL_DRUMS workers={count} frames={} serial_ns={:?} parallel_ns={:?}",
            low.len() / 160,
            times[0],
            times[1],
        );
    }
}
