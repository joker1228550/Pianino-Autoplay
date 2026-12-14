//! Dettato 2.0.1 transcriber/core.py overlap-averaged internal states.
//! KobiMusic 097b0bd, Apache-2.0. CPU path uses the same explicit
//! binary16 multiply, addition and division boundaries as PyTorch.
//! Only three needed buffers: all hidden; alternate hidden and stem.
use super::{
    INVALID, check,
    half::{pack, unpack},
    lane::Grid,
    transcriber::{self, FRAMES},
};
use std::sync::atomic::AtomicBool;

const LANES: usize = 88;
const MAX_CHANNELS: usize = 512;
const MAX_BYTES: usize = 384 * 1024 * 1024;

#[derive(Debug)]
pub struct Tap {
    frames: usize,
    channels: usize,
    data: Vec<u16>,
}

impl Tap {
    fn zeros(frames: usize, channels: usize) -> Result<Self, String> {
        if !(1..=1250).contains(&frames) || !(1..=MAX_CHANNELS).contains(&channels) {
            return Err(INVALID.into());
        }
        let n = frames * LANES * channels;
        let mut data = Vec::new();
        data.try_reserve_exact(n)
            .map_err(|_| "Недостаточно памяти для Dettato")?;
        data.resize(n, 0);
        Ok(Self {
            frames,
            channels,
            data,
        })
    }

    pub fn shape(&self) -> [usize; 3] {
        [self.frames, LANES, self.channels]
    }

    pub fn row_bits(&self, frame: usize, lane: usize) -> Option<&[u16]> {
        if frame >= self.frames || lane >= LANES {
            return None;
        }
        let offset = (frame * LANES + lane) * self.channels;
        Some(&self.data[offset..offset + self.channels])
    }

    #[cfg(test)]
    pub(super) fn from_values(
        frames: usize,
        channels: usize,
        mut value: impl FnMut(usize, usize, usize) -> f32,
    ) -> Result<Self, String> {
        let mut tap = Self::zeros(frames, channels)?;
        for t in 0..frames {
            for p in 0..LANES {
                for c in 0..channels {
                    tap.data[(t * LANES + p) * channels + c] = pack(value(t, p, c))?;
                }
            }
        }
        Ok(tap)
    }

    fn add(
        &mut self,
        frame: usize,
        local: usize,
        src: &Grid,
        weight: f32,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        let c = self.channels;
        let base = frame * LANES * c;
        for (p, row) in self.data[base..base + LANES * c]
            .chunks_exact_mut(c)
            .enumerate()
        {
            for (dst, &v) in row.iter_mut().zip(src.row(local, p)) {
                let weighted = pack(v * weight)?;
                *dst = pack(unpack(*dst) + unpack(weighted))?;
            }
        }
        Ok(())
    }

    fn finish(&mut self, weights: &[f32], stop: &AtomicBool) -> Result<(), String> {
        for (row, &w) in self
            .data
            .chunks_exact_mut(LANES * self.channels)
            .zip(weights)
        {
            check(stop)?;
            let divisor = unpack(pack(w.max(1e-6))?);
            for v in row {
                *v = pack(unpack(*v) / divisor)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Averaged {
    pub hidden: Tap,
    pub alternate_hidden: Tap,
    pub alternate_stem: Tap,
}

pub(super) struct Collector {
    result: Averaged,
    weights: [f32; FRAMES],
    all_sum: Vec<f32>,
    alternate_sum: Vec<f32>,
    samples: usize,
    next_start: usize,
}

impl Collector {
    pub(super) fn new(samples: usize, channels: usize, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        let frames = transcriber::frame_count(samples)?;
        if !(1..=MAX_CHANNELS).contains(&channels) || 3 * frames * LANES * channels * 2 > MAX_BYTES
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            result: Averaged {
                hidden: Tap::zeros(frames, channels)?,
                alternate_hidden: Tap::zeros(frames, channels)?,
                alternate_stem: Tap::zeros(frames, channels)?,
            },
            weights: transcriber::weights(),
            all_sum: vec![0.; frames],
            alternate_sum: vec![0.; frames],
            samples,
            next_start: 0,
        })
    }

    pub(super) fn observe(
        &mut self,
        start: usize,
        stem: &Grid,
        hidden: &Grid,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        let channels = self.result.hidden.channels;
        if start != self.next_start
            || start >= self.samples + transcriber::WINDOW / 2
            || hidden.shape() != [channels, FRAMES, LANES]
            || stem.shape()[0] != channels
            || stem.shape()[1] != FRAMES
            || !(LANES..=96).contains(&stem.shape()[2])
        {
            return Err(INVALID.into());
        }
        let alternate = transcriber::alternate_window(start);
        for (local, &weight) in self.weights.iter().enumerate() {
            let Some(frame) = transcriber::frame_index(start, local, self.all_sum.len()) else {
                continue;
            };
            self.result.hidden.add(frame, local, hidden, weight, stop)?;
            self.all_sum[frame] += weight;
            if alternate {
                self.result
                    .alternate_hidden
                    .add(frame, local, hidden, weight, stop)?;
                self.result
                    .alternate_stem
                    .add(frame, local, stem, weight, stop)?;
                self.alternate_sum[frame] += weight;
            }
        }
        self.next_start += transcriber::STEP;
        Ok(())
    }

    pub(super) fn finish(mut self, stop: &AtomicBool) -> Result<Averaged, String> {
        check(stop)?;
        if self.next_start < self.samples + transcriber::WINDOW / 2
            || self.all_sum.iter().any(|&w| w <= 0.)
            || self.alternate_sum.iter().any(|&w| w <= 0.)
        {
            return Err(INVALID.into());
        }
        self.result.hidden.finish(&self.all_sum, stop)?;
        self.result
            .alternate_hidden
            .finish(&self.alternate_sum, stop)?;
        self.result
            .alternate_stem
            .finish(&self.alternate_sum, stop)?;
        check(stop)?;
        Ok(self.result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(j: usize, stem: bool, stop: &AtomicBool) -> Grid {
        let pitches = if stem { 96 } else { 88 };
        let values: Vec<f32> = (0..3)
            .flat_map(|c| {
                (0..FRAMES).flat_map(move |t| {
                    (0..pitches).map(move |p| {
                        if stem {
                            (((t * 2 + p * 7 + c * 11 + j * 3) % 31) as f32 - 15.) / 9.
                        } else {
                            (((t * 3 + p * 5 + c * 7 + j * 11) % 41) as f32 - 20.) / 13.
                        }
                    })
                })
            })
            .collect();
        Grid::from_ctp(3, FRAMES, pitches, &values, stop).unwrap()
    }

    fn hash(tap: &Tap) -> String {
        let bytes: Vec<u8> = tap.data.iter().flat_map(|v| v.to_le_bytes()).collect();
        pianino_midi::project_file::sha256(&bytes)
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect()
    }

    #[test]
    fn three_taps_match_independent_torch_cpu_half_storage() {
        let stop = AtomicBool::new(false);
        let samples = 101000;
        let mut c = Collector::new(samples, 3, &stop).unwrap();
        for (j, start) in transcriber::starts(samples).enumerate() {
            c.observe(start, &grid(j, true, &stop), &grid(j, false, &stop), &stop)
                .unwrap();
        }
        let got = c.finish(&stop).unwrap();
        assert_eq!(got.hidden.shape(), [316, 88, 3]);
        assert_eq!(
            hash(&got.hidden),
            "ef4def481468b7d90b11a01ae031b77a693a2e1950a1072042d7742c9f736522"
        );
        assert_eq!(
            hash(&got.alternate_hidden),
            "416605cb07b886408355f1493f296fe4892d02c843a89b67085d7467ab23d5b3"
        );
        assert_eq!(
            hash(&got.alternate_stem),
            "0f23288fae0ef87f9e87a11fa60cca5d639642bd8e47c94757d42820e8ffda9f"
        );
    }

    #[test]
    fn incomplete_or_out_of_order_windows_refused() {
        let stop = AtomicBool::new(false);
        let mut c = Collector::new(16000, 3, &stop).unwrap();
        assert!(
            c.observe(
                transcriber::STEP,
                &grid(0, true, &stop),
                &grid(0, false, &stop),
                &stop
            )
            .is_err()
        );
        assert!(c.finish(&stop).is_err());
        assert!(Collector::new(0, 3, &stop).is_err());
        assert!(Collector::new(16000, 513, &stop).is_err());
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(Collector::new(16000, 3, &stop).is_err());
    }
}
