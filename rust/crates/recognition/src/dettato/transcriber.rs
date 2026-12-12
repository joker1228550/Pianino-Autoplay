//! Rust CPU window layout, probability averaging and peak detection
//! adapted from Dettato 2.0.1 transcriber/{core,decode}.py.
//! Copyright 2026 KobiMusic, Apache-2.0. No trained parameters here.
use super::{INVALID, check};
use std::sync::atomic::AtomicBool;

pub const RATE: usize = 16_000;
pub const WINDOW: usize = 8 * RATE;
pub const FRAMES: usize = 400;
const STEP: usize = WINDOW / 4;
const PAD: usize = WINDOW / 2;
const HOP: f64 = 0.02;
// At most 24 seconds of context, possibly retuned by up to 50 cents.
const MAX: usize = 25 * RATE;
/// Head order: onset, frame, offset, then the same for the second voice.
/// Key zero is MIDI 21.
pub type Frame = [[f32; 88]; 6];
const ZERO: Frame = [[0.; 88]; 6];

pub struct Maps {
    pub all: Vec<Frame>,
    pub alternate: Vec<Frame>,
}

struct Mean {
    frames: Vec<Frame>,
    weights: Vec<f32>,
}

impl Mean {
    fn new(count: usize) -> Self {
        Self {
            frames: vec![ZERO; count],
            weights: vec![0.; count],
        }
    }
    fn add(&mut self, i: usize, frame: &Frame, w: f32) {
        for (out, p) in self.frames[i]
            .as_flattened_mut()
            .iter_mut()
            .zip(frame.as_flattened())
        {
            *out += w * p;
        }
        self.weights[i] += w;
    }
    fn finish(mut self) -> Vec<Frame> {
        for (frame, w) in self.frames.iter_mut().zip(self.weights) {
            for p in frame.as_flattened_mut() {
                *p /= w.max(1e-6);
            }
        }
        self.frames
    }
}

/// Input must already be retuned mono at 16 kHz. For every start on
/// the padded timeline, supply six sigmoid maps of 400 x 88 values.
/// No second evaluation is needed for the grouper's 4 s stride.
pub fn average(
    pcm: &[f32],
    cancel: &AtomicBool,
    mut evaluate: impl FnMut(usize, &[f32], &mut [Frame]) -> Result<(), String>,
) -> Result<Maps, String> {
    check(cancel)?;
    if !(1..=MAX).contains(&pcm.len()) || !pcm.iter().all(|v| v.is_finite()) {
        return Err(INVALID.into());
    }
    // Keep Python's operation order. E.g. 2240 / 16000 / .02 is just
    // above seven in f64. This affects the model maps, never source EOT.
    let count = (pcm.len() as f64 / RATE as f64 / HOP).ceil() as usize;
    let mut all = Mean::new(count);
    let mut alternate = Mean::new(count);
    let mut x = vec![0.; WINDOW];
    let mut output = vec![ZERO; FRAMES];
    // np.hanning(402)[1:-1] has no zero-weight endpoints.
    let weights: [f32; FRAMES] = std::array::from_fn(|i| {
        let angle = std::f64::consts::TAU * (i + 1) as f64 / (FRAMES + 1) as f64;
        (0.5 - 0.5 * angle.cos()) as f32
    });
    for start in (0..pcm.len() + PAD).step_by(STEP) {
        check(cancel)?;
        x.fill(0.);
        let offset = PAD.saturating_sub(start);
        let src = &pcm[start.saturating_sub(PAD)..(start + PAD).min(pcm.len())];
        x[offset..offset + src.len()].copy_from_slice(src);
        output.fill([[f32::NAN; 88]; 6]);
        evaluate(start, &x, &mut output)?;
        check(cancel)?;
        let origin = start / 320;
        for (local, frame) in output.iter().enumerate() {
            if !frame.as_flattened().iter().all(|p| (0.0..=1.).contains(p)) {
                return Err(INVALID.into());
            }
            let Some(i) = (origin + local)
                .checked_sub(FRAMES / 2)
                .filter(|&i| i < count)
            else {
                continue;
            };
            all.add(i, frame, weights[local]);
            if start % (2 * STEP) == 0 {
                alternate.add(i, frame, weights[local]);
            }
        }
    }
    let maps = Maps {
        all: all.finish(),
        alternate: alternate.finish(),
    };
    check(cancel)?;
    Ok(maps)
}

/// Supply these from the verified configuration. No guessed thresholds.
pub struct Thresholds {
    pub onset: f32,
    pub second_onset: Option<f32>,
    pub offset: f32,
    pub frame: f32,
    pub low_frames: usize,
    pub suppression: usize,
}

/// Transcriber output before evidence repair or inverse tuning.
/// Start may be negative after sub-frame refinement at frame zero.
#[derive(Debug)]
pub struct Candidate {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub confidence: f32,
    pub slot: u8,
}

fn peak(y: &[f32], i: usize, min: f32) -> bool {
    y[i] >= min && (i == 0 || y[i] > y[i - 1]) && (i + 1 == y.len() || y[i] >= y[i + 1])
}

fn refine(y: &[f32], i: usize) -> f64 {
    let a = y[i.saturating_sub(1)];
    let b = y[(i + 1).min(y.len() - 1)];
    let d = 2. * f64::from(y[i] - a.min(b));
    i as f64
        + if d <= 1e-6 {
            0.
        } else {
            (f64::from(b - a) / d).clamp(-0.5, 0.5)
        }
}

/// Decode the two independent voices on one timeline. Suppression ties
/// use the earlier peak. The reference NumPy argsort need not be stable.
pub fn candidates(
    maps: &[Frame],
    th: &Thresholds,
    cancel: &AtomicBool,
) -> Result<Vec<Candidate>, String> {
    check(cancel)?;
    let n = maps.len();
    if !(1..=MAX / 320).contains(&n)
        || th.low_frames == 0
        || ![th.onset, th.second_onset.unwrap_or(0.), th.frame, th.offset]
            .iter()
            .all(|p| (0.0..=1.).contains(p))
        || !maps
            .iter()
            .all(|f| f.as_flattened().iter().all(|p| (0.0..=1.).contains(p)))
    {
        return Err(INVALID.into());
    }
    let mut out = Vec::new();
    for (slot, threshold) in [Some(th.onset), th.second_onset].into_iter().enumerate() {
        let Some(min) = threshold else { continue };
        let head = slot * 3;
        for lane in 0..88 {
            check(cancel)?;
            let on: Vec<_> = maps.iter().map(|t| t[head][lane]).collect();
            let off: Vec<_> = maps.iter().map(|t| t[head + 2][lane]).collect();
            let mut peaks: Vec<_> = (0..n).filter(|&i| peak(&on, i, min)).collect();
            if peaks.is_empty() {
                continue;
            }
            if th.suppression > 0 {
                peaks.sort_by(|&a, &b| on[b].total_cmp(&on[a]));
                let mut blocked = vec![false; n];
                peaks.retain(|&i| {
                    if blocked[i] {
                        return false;
                    }
                    blocked[i.saturating_sub(th.suppression)
                        ..=i.saturating_add(th.suppression).min(n - 1)]
                        .fill(true);
                    true
                });
                peaks.sort_unstable();
            }
            // Each attack searches only up to the next attack. A low run
            // at the right edge need not have frames beyond the recording.
            let mut low = vec![0usize; n + 1];
            for i in (0..n).rev() {
                if maps[i][head + 1][lane] < th.frame {
                    low[i] = 1 + low[i + 1];
                }
            }
            for (j, &i) in peaks.iter().enumerate() {
                let next = peaks.get(j + 1).copied().unwrap_or(n);
                let range = i + 1..(next + 1).min(n);
                let release = range
                    .clone()
                    .find(|&k| k >= i + 2 && peak(&off, k, th.offset))
                    .unwrap_or(n);
                let fade = range
                    .into_iter()
                    .find(|&k| low[k] >= th.low_frames.min(n - k))
                    .unwrap_or(n);
                let stop = if release < n && release <= fade {
                    refine(&off, release)
                } else if fade <= next {
                    fade as f64 - 0.5
                } else {
                    refine(&on, next)
                };
                let t = refine(&on, i);
                let start = t * HOP;
                let index = t.round_ties_even().clamp(0., (n - 1) as f64) as usize;
                out.push(Candidate {
                    start,
                    end: (stop * HOP).max(start + HOP),
                    pitch: 21 + lane as u8,
                    confidence: on[index],
                    slot: 1 + slot as u8,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then(a.end.total_cmp(&b.end))
            .then(a.pitch.cmp(&b.pitch))
    });
    check(cancel)?;
    Ok(out)
}
