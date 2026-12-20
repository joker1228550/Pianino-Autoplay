#![forbid(unsafe_code)]
pub mod audio;
pub mod checkpoint;
pub mod decode;
pub mod dettato;
pub mod options;
#[cfg(test)]
mod options_oracle_tests;
pub mod quiet_tail;
pub mod writer;
pub const CANCELLED: &str = "Распознавание отменено";
pub const SAMPLE_RATE: usize = 22_050;
pub const KEPT: usize = 142;
pub const HOP: usize = 36_164;
pub const fn frame_sample(i: usize) -> usize {
    (i / KEPT) * HOP + i % KEPT * 256
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub velocity: u8,
}

mod graph;
/// Immutable inventory shared with the signed model distribution manager.
pub use graph::{BYTES as BASIC_PITCH_BYTES, PIN as BASIC_PITCH_SHA256};
pub use graph::{Model, PIN};
use std::sync::atomic::{AtomicBool, Ordering};

const WINDOW: usize = 43844;
const ROWS: usize = 172;
const TRIM: usize = 15;
const PAD: usize = TRIM * 256;

fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

/// One frame and one onset matrix, in source time, clipped to real samples.
/// Each matrix is contiguous in pitch (21..108) and then time.
pub struct Activations {
    pub notes: Vec<[f32; 88]>,
    pub onsets: Vec<[f32; 88]>,
}

fn window_into(pcm: &[f32], index: usize, data: &mut [f32; WINDOW]) {
    data.fill(0.);
    let origin = index * HOP;
    let left = origin.saturating_sub(PAD);
    let right = (origin + WINDOW - PAD).min(pcm.len());
    let first = PAD.saturating_sub(origin);
    if left < right {
        data[first..first + right - left].copy_from_slice(&pcm[left..right]);
    }
}

pub fn frames_for(samples: usize) -> usize {
    let rest = samples % HOP;
    samples / HOP * KEPT + rest.div_ceil(256).min(KEPT)
}

impl Model {
    /// The caller supplies mono 22,050 Hz PCM. Windows are evaluated in
    /// order. The progress callback reports completed windows, not notes.
    pub fn infer(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Activations, String> {
        self.infer_with(pcm, cancel, None, |done, total, _| progress(done, total))
    }

    /// Optional native checkpoints contain the exact trimmed activations.
    /// Progress distinguishes restored windows from freshly evaluated ones.
    pub fn infer_with(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
        cache: Option<&mut dyn checkpoint::Windows>,
        progress: impl FnMut(usize, usize, bool),
    ) -> Result<Activations, String> {
        check(cancel)?;
        if pcm.is_empty() || pcm.len() > SAMPLE_RATE * 1800 {
            return Err("Допустима запись длительностью до 30 минут".into());
        }
        for chunk in pcm.chunks(65536) {
            check(cancel)?;
            if !chunk.iter().all(|v| v.is_finite()) {
                return Err("Недопустимое значение в звуковой записи".into());
            }
        }
        let mut data = vec![0.; WINDOW];
        checkpoint::collect(
            pcm.len(),
            cancel,
            cache,
            |i, frames| {
                window_into(pcm, i, data.as_mut_slice().try_into().unwrap());
                let out = self.window(&data, cancel)?;
                let mut map = Activations {
                    notes: Vec::with_capacity(frames),
                    onsets: Vec::with_capacity(frames),
                };
                for j in TRIM..TRIM + frames {
                    let range = 88 * j..88 * (j + 1);
                    map.notes.push(out.notes[range.clone()].try_into().unwrap());
                    map.onsets.push(out.onsets[range].try_into().unwrap());
                }
                Ok(map)
            },
            progress,
        )
    }

    pub fn recognize(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
        progress: impl FnMut(usize, usize),
    ) -> Result<Vec<Note>, String> {
        self.recognize_options(pcm, cancel, options::BasicPitch::default(), progress)
    }

    pub fn recognize_options(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
        options: options::BasicPitch,
        progress: impl FnMut(usize, usize),
    ) -> Result<Vec<Note>, String> {
        options.validate()?;
        let map = self.infer(pcm, cancel, progress)?;
        decode::with_options(map.notes, map.onsets, pcm, cancel, options)
    }

    pub fn recognize_with(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
        cache: &mut dyn checkpoint::Windows,
        progress: impl FnMut(usize, usize, bool),
    ) -> Result<Vec<Note>, String> {
        self.recognize_cached_options(pcm, cancel, cache, options::BasicPitch::default(), progress)
    }

    pub fn recognize_cached_options(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
        cache: &mut dyn checkpoint::Windows,
        options: options::BasicPitch,
        progress: impl FnMut(usize, usize, bool),
    ) -> Result<Vec<Note>, String> {
        options.validate()?;
        let map = self.infer_with(pcm, cancel, Some(cache), progress)?;
        decode::with_options(map.notes, map.onsets, pcm, cancel, options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_drift_through_thirty_minutes() {
        assert_eq!(frame_sample(141), 36096);
        assert_eq!(frame_sample(142), 36164);
        assert_eq!(frame_sample(143), 36420);
        let end = SAMPLE_RATE * 1800;
        assert_eq!(frames_for(end), 155845);
        for i in 0..=frames_for(end) {
            let cursor = frame_sample(i);
            assert_eq!(frames_for(cursor), i);
            assert_eq!(frames_for(cursor + 1), i + 1);
            if i > 0 {
                assert_eq!(frames_for(cursor - 1), i)
            }
        }
        assert!(frame_sample(frames_for(end) - 1) < end);
        assert!(frame_sample(frames_for(end)) >= end);
    }
    #[test]
    fn centered_windows_preserve_every_real_sample_and_clip_edges() {
        let pcm: Vec<f32> = (1..=(HOP * 2 + 1)).map(|n| n as f32).collect();
        let mut w = vec![0.; WINDOW];
        for (i, b) in [0, 1, 2].into_iter().enumerate() {
            window_into(&pcm, b, w.as_mut_slice().try_into().unwrap());
            for (j, &v) in w.iter().enumerate() {
                let expected = (i * HOP + j)
                    .checked_sub(PAD)
                    .and_then(|idx| pcm.get(idx))
                    .copied()
                    .unwrap_or(0.);
                assert_eq!(v, expected);
            }
        }
    }
    #[test]
    fn invalid_weights_rejected_before_graph_read() {
        assert!(Model::load(&[0; 12]).is_err());
        assert!(Model::load(&vec![0; 230_444]).is_err());
    }
}
