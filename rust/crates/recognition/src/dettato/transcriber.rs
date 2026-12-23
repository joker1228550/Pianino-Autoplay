//! Rust CPU window layout, probability averaging and peak detection
//! adapted from Dettato 2.0.1 transcriber/{core,decode}.py.
//! Copyright 2026 KobiMusic, Apache-2.0. No trained parameters here.
use super::{INVALID, check};
use std::sync::atomic::AtomicBool;

pub const RATE: usize = 16_000;
pub const WINDOW: usize = 8 * RATE;
pub const FRAMES: usize = 400;
pub(super) const STEP: usize = WINDOW / 4;
const PAD: usize = WINDOW / 2;
const HOP: f64 = 0.02;
// At most 24 seconds of context, possibly retuned by up to 50 cents.
const MAX: usize = 25 * RATE;
/// Head order: onset, frame, offset, then the same for the second voice.
/// Key zero is MIDI 21.
pub type Frame = [[f32; 88]; 6];
const ZERO: Frame = [[0.; 88]; 6];

#[path = "transcriber/paired.rs"]
pub(super) mod paired;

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

pub(super) fn frame_count(samples: usize) -> Result<usize, String> {
    if !(1..=MAX).contains(&samples) {
        return Err(INVALID.into());
    }
    // Preserve the reference floating-point operation order.
    Ok((samples as f64 / RATE as f64 / HOP).ceil() as usize)
}

pub(super) fn starts(samples: usize) -> impl Iterator<Item = usize> {
    (0..samples + PAD).step_by(STEP)
}

pub(super) fn weights() -> [f32; FRAMES] {
    std::array::from_fn(|i| {
        let angle = std::f64::consts::TAU * (i + 1) as f64 / (FRAMES + 1) as f64;
        (0.5 - 0.5 * angle.cos()) as f32
    })
}

pub(super) fn frame_index(start: usize, local: usize, count: usize) -> Option<usize> {
    (start / 320 + local)
        .checked_sub(FRAMES / 2)
        .filter(|&i| i < count)
}

pub(super) fn alternate_window(start: usize) -> bool {
    start % (2 * STEP) == 0
}

/// The same absolute padded input for both reference and paired evaluation.
fn window_input(pcm: &[f32], start: usize, dst: &mut [f32]) {
    dst.fill(0.);
    let offset = PAD.saturating_sub(start);
    let source = &pcm[start.saturating_sub(PAD)..(start + PAD).min(pcm.len())];
    dst[offset..offset + source.len()].copy_from_slice(source);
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
    let count = frame_count(pcm.len())?;
    let mut all = Mean::new(count);
    let mut alternate = Mean::new(count);
    let mut x = vec![0.; WINDOW];
    let mut output = vec![ZERO; FRAMES];
    // np.hanning(402)[1:-1] has no zero-weight endpoints.
    let weights = weights();
    for start in starts(pcm.len()) {
        check(cancel)?;
        window_input(pcm, start, &mut x);
        output.fill([[f32::NAN; 88]; 6]);
        evaluate(start, &x, &mut output)?;
        check(cancel)?;
        for (local, frame) in output.iter().enumerate() {
            if !frame.as_flattened().iter().all(|p| (0.0..=1.).contains(p)) {
                return Err(INVALID.into());
            }
            let Some(i) = frame_index(start, local, count) else {
                continue;
            };
            all.add(i, frame, weights[local]);
            if alternate_window(start) {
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

impl Thresholds {
    /// Read the original transcriber thresholds; required keys have no
    /// guessed defaults. Optional second voice and NMS follow upstream.
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        use pianino_midi::legacy::JsonReader;
        if bytes.len() > 16384 {
            return Err(INVALID.into());
        }
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        let mut out = Self {
            onset: 0.,
            second_onset: None,
            offset: 0.,
            frame: 0.,
            low_frames: 0,
            suppression: 0,
        };
        r.object(&["thresholds"], |r, key| {
            if key != "thresholds" {
                return r.skip(0);
            }
            r.object(&["on_th", "off_th", "fr_th", "fr_low_frames"], |r, key| {
                let probability = |r: &mut JsonReader<'_>| {
                    let value = r.real()?;
                    if (0.0..=1.).contains(&value) {
                        Ok(value as f32)
                    } else {
                        Err(INVALID)
                    }
                };
                match key {
                    "on_th" => out.onset = probability(r)?,
                    "off_th" => out.offset = probability(r)?,
                    "fr_th" => out.frame = probability(r)?,
                    "v2_th" => {
                        if !r.null() {
                            out.second_onset = Some(probability(r)?);
                        }
                    }
                    "fr_low_frames" => {
                        out.low_frames = r.number()?.parse().map_err(|_| INVALID)?;
                    }
                    "on_nms" => {
                        out.suppression = r.number()?.parse().map_err(|_| INVALID)?;
                    }
                    _ => return Err(INVALID),
                }
                Ok(())
            })
        })?;
        r.finish()?;
        if !(1..=1250).contains(&out.low_frames) || out.suppression > 1250 {
            return Err(INVALID.into());
        }
        Ok(out)
    }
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

#[cfg(feature = "frontend-research")]
pub mod threshold_study;

// One-ULP original decoder boundary probes (synthetic, test-only).
#[cfg(test)]
#[path = "transcriber/ulp_time_tests.rs"]
mod ulp_time_tests;

#[cfg(test)]
mod threshold_tests {
    use super::*;

    #[test]
    fn required_thresholds_and_optional_second_voice_are_checked() {
        let first = br#"{"thresholds":{"on_th":0.25,"off_th":0.4,"fr_th":0.2,"fr_low_frames":3}}"#;
        let t = Thresholds::from_json(first).unwrap();
        assert_eq!(t.onset, 0.25);
        assert_eq!(t.offset, 0.4);
        assert_eq!(t.frame, 0.2);
        assert_eq!(t.low_frames, 3);
        assert_eq!(t.second_onset, None);
        assert_eq!(t.suppression, 0);
        let next = br#"{"thresholds":{"on_th":0.25,"v2_th":0.5,"off_th":0.4,"fr_th":0.2,"fr_low_frames":3,"on_nms":4}}"#;
        let t = Thresholds::from_json(next).unwrap();
        assert_eq!(t.second_onset, Some(0.5));
        assert_eq!(t.suppression, 4);
        for bad in [
            br#"{}"#.as_slice(),
            br#"{"thresholds":{"on_th":0.25}}"#,
            br#"{"thresholds":{"on_th":2,"off_th":0.4,"fr_th":0.2,"fr_low_frames":3}}"#,
            br#"{"thresholds":{"on_th":0.25,"off_th":0.4,"fr_th":0.2,"fr_low_frames":0}}"#,
            br#"{"thresholds":{"on_th":0.25,"off_th":0.4,"fr_th":0.2,"fr_low_frames":3,"on_nms":-1}}"#,
        ] {
            assert!(Thresholds::from_json(bad).is_err());
        }
    }
}
