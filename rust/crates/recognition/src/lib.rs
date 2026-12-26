#![forbid(unsafe_code)]
pub mod audio;
pub mod checkpoint;
pub mod decode;
pub mod dettato;
pub mod operation;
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
    /// The caller supplies mono 22,050 Hz PCM. Windows may be computed
    /// concurrently; progress and publication always follow source order.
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
        self.infer_with_threads(
            pcm,
            cancel,
            cache,
            options::BasicPitch::default().threads,
            progress,
        )
    }

    /// Use at most the requested number of persistent CPU workers. Each
    /// owns one window scratch buffer. No shared mutable graph, reordered
    /// float operation, partial checkpoint or background worker survives.
    pub fn infer_with_threads(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
        cache: Option<&mut dyn checkpoint::Windows>,
        threads: u8,
        progress: impl FnMut(usize, usize, bool),
    ) -> Result<Activations, String> {
        check(cancel)?;
        if !(1..=8).contains(&threads) {
            return Err("Предел потоков Basic Pitch: от 1 до 8.".into());
        }
        if pcm.is_empty() || pcm.len() > SAMPLE_RATE * 1800 {
            return Err("Допустима запись длительностью до 30 минут".into());
        }
        for chunk in pcm.chunks(65536) {
            check(cancel)?;
            if !chunk.iter().all(|v| v.is_finite()) {
                return Err("Недопустимое значение в звуковой записи".into());
            }
        }
        checkpoint::collect_parallel(
            pcm.len(),
            cancel,
            cache,
            threads,
            || {
                let mut data = vec![0.; WINDOW];
                move |i, frames| {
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
                }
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
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Vec<Note>, String> {
        options.validate()?;
        let map =
            self.infer_with_threads(pcm, cancel, None, options.threads, |done, total, _| {
                progress(done, total);
            })?;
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
        let map = self.infer_with_threads(pcm, cancel, Some(cache), options.threads, progress)?;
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
    #[ignore = "requires exact original model supplied by recognition CI"]
    fn measured_original_model_parallel_windows() {
        use std::{path::Path, time::Instant};

        let model_path = std::env::var_os("PIANINO_BP_PARALLEL_MODEL").unwrap();
        let model = Model::open(Path::new(&model_path)).unwrap();
        let stop = AtomicBool::new(false);
        let pcm: Vec<f32> = (0..HOP * 12 + 257)
            .map(|i| {
                let note = (i / 22_050) % 4;
                let position = i % 22_050;
                if !(1_000..18_000).contains(&position) {
                    return 0.;
                }
                let frequency = [261.6256f32, 329.6276, 391.9954, 523.2511][note];
                let phase = std::f32::consts::TAU * position as f32 * frequency / 22_050.;
                0.3 * (phase.sin() + 0.3 * (phase * 2.).sin())
            })
            .collect();
        let run = |threads| {
            let start = Instant::now();
            let mut progress = Vec::new();
            let map = model
                .infer_with_threads(&pcm, &stop, None, threads, |done, total, restored| {
                    assert!(!restored);
                    progress.push((done, total));
                })
                .unwrap();
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(progress, (1..=13).map(|i| (i, 13)).collect::<Vec<_>>());
            (map, elapsed)
        };
        let (reference, _) = run(1);
        let exact = |map: &Activations| {
            for (a, b) in [
                (&reference.notes, &map.notes),
                (&reference.onsets, &map.onsets),
            ] {
                assert_eq!(a.len(), b.len());
                assert!(
                    a.iter()
                        .flatten()
                        .zip(b.iter().flatten())
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
            }
        };
        let mut a = Vec::new();
        let mut b = Vec::new();
        for pair in 0..5 {
            let ((serial, serial_ms), (parallel, parallel_ms)) = if pair % 2 == 0 {
                let serial = run(1);
                let parallel = run(2);
                (serial, parallel)
            } else {
                let parallel = run(2);
                let serial = run(1);
                (serial, parallel)
            };
            exact(&serial);
            exact(&parallel);
            a.push(serial_ms);
            b.push(parallel_ms);
            println!(
                "PN_BP_WORKERS_PAIR pair={pair} serial_ms={serial_ms:.6} parallel_ms={parallel_ms:.6}"
            );
        }
        for threads in [4, 8] {
            let (map, elapsed) = run(threads);
            exact(&map);
            println!("PN_BP_WORKERS_EXACT threads={threads} elapsed_ms={elapsed:.6}");
        }
        let options = options::BasicPitch::default();
        let expected =
            decode::with_options(reference.notes, reference.onsets, &pcm, &stop, options).unwrap();
        assert!(
            !expected.is_empty(),
            "original model comparison needs actual notes"
        );
        let expected = writer::basic(&expected, pcm.len() as f64 / SAMPLE_RATE as f64).unwrap();
        for threads in [1, 2, 4, 8] {
            let notes = model
                .recognize_options(
                    &pcm,
                    &stop,
                    options::BasicPitch { threads, ..options },
                    |_, _| {},
                )
                .unwrap();
            let midi = writer::basic(&notes, pcm.len() as f64 / SAMPLE_RATE as f64).unwrap();
            assert_eq!(midi, expected);
        }
        a.sort_by(f64::total_cmp);
        b.sort_by(f64::total_cmp);
        println!(
            "PN_BP_WORKERS_RESULT pairs=5 windows=13 exact_caps=4 serial_median_ms={:.6} parallel_median_ms={:.6}",
            a[2], b[2]
        );
    }

    #[test]
    fn invalid_weights_rejected_before_graph_read() {
        assert!(Model::load(&[0; 12]).is_err());
        assert!(Model::load(&vec![0; 230_444]).is_err());
    }
}
