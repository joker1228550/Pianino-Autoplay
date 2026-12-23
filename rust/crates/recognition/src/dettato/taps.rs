//! Dettato 2.0.1 transcriber/core.py overlap-averaged internal states.
//! KobiMusic 097b0bd, Apache-2.0. CPU path uses the same explicit
//! binary16 multiply, addition and division boundaries as PyTorch.
//! Only three needed buffers: all hidden; alternate hidden and stem.
use super::{
    INVALID, check,
    half::{pack, unpack},
    lane::Grid,
    parallel,
    transcriber::{self, FRAMES},
};
use std::sync::{OnceLock, atomic::AtomicBool};

const LANES: usize = 88;
const MAX_CHANNELS: usize = 512;
const MAX_BYTES: usize = 384 * 1024 * 1024;

pub(super) fn fused_taps() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_TAP_FUSED").as_deref() != Ok("0"))
}

mod half_batch;
use half_batch::{add_pair, add_row, divide_row};

pub(super) fn half_hardware_enabled() -> bool {
    half_batch::selected()
}

pub(super) fn parallel_finish_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("PIANINO_DETTATO_TAP_FINISH_PARALLEL").as_deref() == Ok("1")
    })
}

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
            add_row(row, src.row(local, p), weight)?;
        }
        Ok(())
    }

    fn finish(&mut self, weights: &[f32], stop: &AtomicBool) -> Result<(), String> {
        self.finish_mode(weights, parallel_finish_enabled(), stop)
    }

    fn finish_mode(
        &mut self,
        weights: &[f32],
        parallel_finish: bool,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let stride = LANES * self.channels;
        if weights.len() != self.frames {
            return Err(INVALID.into());
        }
        let workers = if parallel_finish {
            parallel::workers(self.frames, self.data.len())
        } else {
            1
        };
        parallel::blocks(&mut self.data, stride, workers, |first, rows| {
            for (i, row) in rows.chunks_exact_mut(stride).enumerate() {
                check(stop)?;
                let divisor = unpack(pack(weights[first + i].max(1e-6))?);
                divide_row(row, divisor)?;
            }
            Ok(())
        })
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
    stem_ready: bool,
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
            stem_ready: false,
        })
    }

    pub(super) fn observe(
        &mut self,
        start: usize,
        stem: &Grid,
        hidden: &Grid,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let work = FRAMES * LANES * self.result.hidden.channels * 4;
        let workers = fused_taps().then(|| parallel::workers(FRAMES, work));
        self.observe_mode(start, stem, hidden, workers, stop)
    }

    /// Record the stem before consuming its allocation as the residual
    /// skip. Only the alternate windows need this particular tap.
    pub(super) fn observe_stem(
        &mut self,
        start: usize,
        stem: &Grid,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let work = FRAMES * LANES * self.result.hidden.channels;
        let workers = fused_taps().then(|| parallel::workers(FRAMES, work));
        self.observe_stem_mode(start, stem, workers, stop)
    }

    fn observe_stem_mode(
        &mut self,
        start: usize,
        stem: &Grid,
        workers: Option<usize>,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        let c = self.result.hidden.channels;
        if self.stem_ready
            || start != self.next_start
            || start >= self.samples + transcriber::WINDOW / 2
            || stem.shape()[0] != c
            || stem.shape()[1] != FRAMES
            || !(LANES..=96).contains(&stem.shape()[2])
        {
            return Err(INVALID.into());
        }
        if transcriber::alternate_window(start) {
            if let Some(workers) = workers {
                let first_local = (FRAMES / 2).saturating_sub(start / 320);
                if let Some(first) =
                    transcriber::frame_index(start, first_local, self.all_sum.len())
                {
                    let count = (FRAMES - first_local).min(self.all_sum.len() - first);
                    let stride = LANES * c;
                    let weights = &self.weights[first_local..first_local + count];
                    parallel::blocks(
                        &mut self.result.alternate_stem.data
                            [first * stride..(first + count) * stride],
                        stride,
                        workers,
                        |offset, rows| {
                            for (i, frame) in rows.chunks_exact_mut(stride).enumerate() {
                                check(stop)?;
                                let local = first_local + offset + i;
                                let weight = weights[offset + i];
                                for (p, dst) in frame.chunks_exact_mut(c).enumerate() {
                                    add_row(dst, stem.row(local, p), weight)?;
                                }
                            }
                            Ok(())
                        },
                    )?;
                }
            } else {
                for (local, &weight) in self.weights.iter().enumerate() {
                    if let Some(frame) = transcriber::frame_index(start, local, self.all_sum.len())
                    {
                        self.result
                            .alternate_stem
                            .add(frame, local, stem, weight, stop)?;
                    }
                }
            }
        }
        check(stop)?;
        self.stem_ready = true;
        Ok(())
    }

    pub(super) fn observe_hidden(
        &mut self,
        start: usize,
        hidden: &Grid,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let work = FRAMES * LANES * self.result.hidden.channels * 4;
        let workers = fused_taps().then(|| parallel::workers(FRAMES, work));
        self.observe_window(start, None, hidden, workers, stop)
    }

    fn observe_mode(
        &mut self,
        start: usize,
        stem: &Grid,
        hidden: &Grid,
        workers: Option<usize>,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.observe_window(start, Some(stem), hidden, workers, stop)
    }

    fn observe_window(
        &mut self,
        start: usize,
        stem: Option<&Grid>,
        hidden: &Grid,
        workers: Option<usize>,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        let channels = self.result.hidden.channels;
        if start != self.next_start
            || start >= self.samples + transcriber::WINDOW / 2
            || stem.is_none() != self.stem_ready
            || hidden.shape() != [channels, FRAMES, LANES]
            || stem.is_some_and(|s| {
                s.shape()[0] != channels
                    || s.shape()[1] != FRAMES
                    || !(LANES..=96).contains(&s.shape()[2])
            })
        {
            return Err(INVALID.into());
        }
        if let Some(workers) = workers {
            self.observe_fused(start, stem, hidden, workers, stop)?;
        } else {
            self.observe_scalar(start, stem, hidden, stop)?;
        }
        self.stem_ready = false;
        self.next_start += transcriber::STEP;
        Ok(())
    }

    fn observe_scalar(
        &mut self,
        start: usize,
        stem: Option<&Grid>,
        hidden: &Grid,
        stop: &AtomicBool,
    ) -> Result<(), String> {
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
                if let Some(stem) = stem {
                    self.result
                        .alternate_stem
                        .add(frame, local, stem, weight, stop)?;
                }
                self.alternate_sum[frame] += weight;
            }
        }
        Ok(())
    }

    fn observe_fused(
        &mut self,
        start: usize,
        stem: Option<&Grid>,
        hidden: &Grid,
        workers: usize,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        // A window contributes to one contiguous intersection with the
        // real frame clock. Do not allocate or process padded output frames.
        let first_local = (FRAMES / 2).saturating_sub(start / 320);
        let Some(first) = transcriber::frame_index(start, first_local, self.all_sum.len()) else {
            return Ok(());
        };
        let count = (FRAMES - first_local).min(self.all_sum.len() - first);
        if count == 0 {
            return Ok(());
        }
        let c = self.result.hidden.channels;
        let stride = LANES * c;
        let range = first * stride..(first + count) * stride;
        let weights = &self.weights[first_local..first_local + count];
        let alternate = transcriber::alternate_window(start);
        if alternate {
            // Borrow only disjoint per-frame slices from the existing
            // three buffers. No additional feature grid or worker nesting.
            let mut frames = self.result.hidden.data[range.clone()]
                .chunks_exact_mut(stride)
                .zip(self.result.alternate_hidden.data[range.clone()].chunks_exact_mut(stride))
                .zip(self.result.alternate_stem.data[range].chunks_exact_mut(stride))
                .collect::<Vec<_>>();
            parallel::blocks(&mut frames, 1, workers, |offset, frames| {
                for (i, ((all, alt), stem_dst)) in frames.iter_mut().enumerate() {
                    check(stop)?;
                    let local = first_local + offset + i;
                    let weight = weights[offset + i];
                    for (p, ((a, b), s)) in all
                        .chunks_exact_mut(c)
                        .zip(alt.chunks_exact_mut(c))
                        .zip(stem_dst.chunks_exact_mut(c))
                        .enumerate()
                    {
                        add_pair(a, b, hidden.row(local, p), weight)?;
                        if let Some(stem) = stem {
                            add_row(s, stem.row(local, p), weight)?;
                        }
                    }
                }
                Ok(())
            })?;
        } else {
            parallel::blocks(
                &mut self.result.hidden.data[range],
                stride,
                workers,
                |offset, rows| {
                    for (i, frame) in rows.chunks_exact_mut(stride).enumerate() {
                        check(stop)?;
                        let local = first_local + offset + i;
                        let weight = weights[offset + i];
                        for (p, dst) in frame.chunks_exact_mut(c).enumerate() {
                            add_row(dst, hidden.row(local, p), weight)?;
                        }
                    }
                    Ok(())
                },
            )?;
        }
        // Keep the original chronological f32 weight accumulation.
        for (i, &weight) in weights.iter().enumerate() {
            self.all_sum[first + i] += weight;
            if alternate {
                self.alternate_sum[first + i] += weight;
            }
        }
        check(stop)
    }

    pub(super) fn finish(mut self, stop: &AtomicBool) -> Result<Averaged, String> {
        check(stop)?;
        if self.stem_ready
            || self.next_start < self.samples + transcriber::WINDOW / 2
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
    fn fused_taps_match_scalar_for_partial_windows_and_worker_counts() {
        let stop = AtomicBool::new(false);
        for samples in [1, 101000, 400000] {
            let mut scalar = Collector::new(samples, 3, &stop).unwrap();
            let mut fused = [1, 2, 4].map(|_| Collector::new(samples, 3, &stop).unwrap());
            for (j, start) in transcriber::starts(samples).enumerate() {
                let stem = grid(j, true, &stop);
                let hidden = grid(j, false, &stop);
                scalar
                    .observe_mode(start, &stem, &hidden, None, &stop)
                    .unwrap();
                for (c, workers) in fused.iter_mut().zip([1, 2, 4]) {
                    c.observe_mode(start, &stem, &hidden, Some(workers), &stop)
                        .unwrap();
                }
            }
            let reference = scalar.finish(&stop).unwrap();
            for c in fused {
                let result = c.finish(&stop).unwrap();
                assert_eq!(result.hidden.data, reference.hidden.data);
                assert_eq!(
                    result.alternate_hidden.data,
                    reference.alternate_hidden.data
                );
                assert_eq!(result.alternate_stem.data, reference.alternate_stem.data);
            }
        }
        let mut c = Collector::new(16000, 3, &stop).unwrap();
        let stem = grid(0, true, &stop);
        let hidden = grid(0, false, &stop);
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert_eq!(
            c.observe_mode(0, &stem, &hidden, Some(4), &stop)
                .unwrap_err(),
            crate::CANCELLED
        );
    }

    #[test]
    fn streamed_stem_matches_combined_taps_and_refuses_incomplete_window() {
        let stop = AtomicBool::new(false);
        for samples in [1, 101000, 400000] {
            let mut combined = Collector::new(samples, 3, &stop).unwrap();
            let mut streamed =
                [None, Some(1), Some(4)].map(|_| Collector::new(samples, 3, &stop).unwrap());
            for (j, start) in transcriber::starts(samples).enumerate() {
                let stem = grid(j, true, &stop);
                let hidden = grid(j, false, &stop);
                combined
                    .observe_mode(start, &stem, &hidden, None, &stop)
                    .unwrap();
                for (c, workers) in streamed.iter_mut().zip([None, Some(1), Some(4)]) {
                    c.observe_stem_mode(start, &stem, workers, &stop).unwrap();
                    c.observe_window(start, None, &hidden, workers, &stop)
                        .unwrap();
                }
            }
            let expected = combined.finish(&stop).unwrap();
            for c in streamed {
                let got = c.finish(&stop).unwrap();
                assert_eq!(expected.hidden.data, got.hidden.data);
                assert_eq!(expected.alternate_hidden.data, got.alternate_hidden.data);
                assert_eq!(expected.alternate_stem.data, got.alternate_stem.data);
            }
        }
        let mut c = Collector::new(1, 3, &stop).unwrap();
        let stem = grid(0, true, &stop);
        let hidden = grid(0, false, &stop);
        assert!(c.observe_hidden(0, &hidden, &stop).is_err());
        c.observe_stem(0, &stem, &stop).unwrap();
        assert!(c.observe_stem(0, &stem, &stop).is_err());
        assert!(c.observe(0, &stem, &hidden, &stop).is_err());
        assert!(c.finish(&stop).is_err());
    }

    #[test]
    fn fused_row_preserves_signed_zero_rounding_and_overflow_checks() {
        let mut all = [0x8000, 0x3c00, 0x0001, 0x3c01];
        let mut alt = [0, 0xbc00, 0x8001, 0x3c00];
        let values = [-0., 1. / 2048., 2f32.powi(-25), 3. / 2048.];
        let mut old_all = all;
        let mut old_alt = alt;
        add_row(&mut old_all, &values, 1.).unwrap();
        add_row(&mut old_alt, &values, 1.).unwrap();
        add_pair(&mut all, &mut alt, &values, 1.).unwrap();
        assert_eq!(all, old_all);
        assert_eq!(alt, old_alt);
        assert!(add_pair(&mut [0], &mut [0], &[f32::NAN], 1.).is_err());
    }

    #[test]
    fn parallel_finalization_preserves_all_half_bits_and_bounds() {
        let stop = AtomicBool::new(false);
        let mut scalar = Tap::zeros(96, 368).unwrap();
        for (i, value) in scalar.data.iter_mut().enumerate() {
            *value = pack(((i % 53) as f32 - 26.) / 11.).unwrap();
        }
        let mut parallel = Tap::zeros(96, 368).unwrap();
        parallel.data.copy_from_slice(&scalar.data);
        let weights: Vec<f32> = (0..96).map(|i| 0.75 + (i % 17) as f32 / 16.).collect();
        scalar.finish_mode(&weights, false, &stop).unwrap();
        parallel.finish_mode(&weights, true, &stop).unwrap();
        assert!(scalar.data == parallel.data);
        assert!(parallel.finish_mode(&weights[..95], true, &stop).is_err());
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(parallel.finish_mode(&weights, true, &stop).is_err());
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
