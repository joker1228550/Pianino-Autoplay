//! Opt-in, bounded survey of the *original* six probability maps and
//! thresholds. Diagnostics are not retuning, rescoring, or threshold policy.
//! This thread-local capture is activated only in the explicit research host;
//! ordinary recognition never allocates or retains a survey.
use super::{Frame, Thresholds, peak};
use crate::check;
use std::{cell::RefCell, sync::atomic::AtomicBool};

const BINS: usize = 7;
// Fixed diagnostic magnitudes around the exact, unchanged model cutoff.
// These bins are NOT numeric tolerances for notes, MIDI or quality.
const MARGINS: [f64; 6] = [0., 1e-7, 1e-6, 1e-5, 1e-4, 1e-3];

thread_local! {
    static CAPTURE: RefCell<Option<Vec<Survey>>> = const { RefCell::new(None) };
}

fn margin(value: f32, cutoff: f32) -> usize {
    let delta = (f64::from(value) - f64::from(cutoff)).abs();
    MARGINS
        .iter()
        .position(|&edge| delta <= edge)
        .unwrap_or(BINS - 1)
}

fn add(bucket: &mut [u64; BINS], value: f32, cutoff: f32) {
    bucket[margin(value, cutoff)] += 1;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    slot: usize,
    present: bool,
    onset_bits: u32,
    local_peaks: u64,
    above_onset: [u64; BINS],
    below_onset: [u64; BINS],
    raw_onsets: u64,
    suppressed_onsets: u64,
    offset_peaks_above: [u64; BINS],
    offset_peaks_below: [u64; BINS],
    frames_above: [u64; BINS],
    frames_below: [u64; BINS],
}

impl Head {
    fn new(slot: usize, onset: Option<f32>) -> Self {
        Self {
            slot,
            present: onset.is_some(),
            onset_bits: onset.unwrap_or_default().to_bits(),
            local_peaks: 0,
            above_onset: [0; BINS],
            below_onset: [0; BINS],
            raw_onsets: 0,
            suppressed_onsets: 0,
            offset_peaks_above: [0; BINS],
            offset_peaks_below: [0; BINS],
            frames_above: [0; BINS],
            frames_below: [0; BINS],
        }
    }

    fn inspect(
        &mut self,
        maps: &[Frame],
        th: &Thresholds,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        if !self.present {
            return Ok(());
        }
        let base = (self.slot - 1) * 3;
        let onset = f32::from_bits(self.onset_bits);
        let n = maps.len();
        for lane in 0..88 {
            check(stop)?;
            let on: Vec<_> = maps.iter().map(|f| f[base][lane]).collect();
            let off: Vec<_> = maps.iter().map(|f| f[base + 2][lane]).collect();
            let mut selected = Vec::new();
            for i in 0..n {
                let value = on[i];
                if peak(&on, i, 0.) {
                    self.local_peaks += 1;
                    if value >= onset {
                        add(&mut self.above_onset, value, onset);
                    } else {
                        add(&mut self.below_onset, value, onset);
                    }
                }
                if peak(&on, i, onset) {
                    selected.push(i);
                }
                let off_value = off[i];
                if peak(&off, i, 0.) {
                    if off_value >= th.offset {
                        add(&mut self.offset_peaks_above, off_value, th.offset);
                    } else {
                        add(&mut self.offset_peaks_below, off_value, th.offset);
                    }
                }
                let fr = maps[i][base + 1][lane];
                if fr >= th.frame {
                    add(&mut self.frames_above, fr, th.frame);
                } else {
                    add(&mut self.frames_below, fr, th.frame);
                }
            }
            self.raw_onsets += selected.len() as u64;
            if th.suppression != 0 {
                selected.sort_by(|&a, &b| on[b].total_cmp(&on[a]));
                let mut blocked = vec![false; n];
                selected.retain(|&i| {
                    if blocked[i] {
                        return false;
                    }
                    blocked[i.saturating_sub(th.suppression)
                        ..=i.saturating_add(th.suppression).min(n - 1)]
                        .fill(true);
                    true
                });
            }
            self.suppressed_onsets += selected.len() as u64;
        }
        Ok(())
    }

    fn json(&self) -> String {
        format!(
            r#"{{"slot":{},"present":{},"onset_bits":"{:08x}","local_peaks":{},"onset_above":{:?},"onset_below":{:?},"raw_onsets":{},"retained_onsets":{},"offset_peak_above":{:?},"offset_peak_below":{:?},"frame_above":{:?},"frame_below":{:?}}}"#,
            self.slot,
            self.present,
            self.onset_bits,
            self.local_peaks,
            self.above_onset,
            self.below_onset,
            self.raw_onsets,
            self.suppressed_onsets,
            self.offset_peaks_above,
            self.offset_peaks_below,
            self.frames_above,
            self.frames_below,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survey {
    frames: usize,
    candidates: usize,
    offset_bits: u32,
    frame_bits: u32,
    low_frames: usize,
    suppression: usize,
    heads: [Head; 2],
}

impl Survey {
    fn collect(
        maps: &[Frame],
        thresholds: &Thresholds,
        candidate_count: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        if maps.is_empty()
            || maps.len() > 1250
            || ![
                thresholds.onset,
                thresholds.second_onset.unwrap_or_default(),
                thresholds.offset,
                thresholds.frame,
            ]
            .iter()
            .all(|v| (0.0..=1.).contains(v))
            || maps
                .iter()
                .any(|frame| frame.as_flattened().iter().any(|v| !(0.0..=1.).contains(v)))
        {
            return Err(super::INVALID.into());
        }
        let mut heads = [
            Head::new(1, Some(thresholds.onset)),
            Head::new(2, thresholds.second_onset),
        ];
        for head in &mut heads {
            head.inspect(maps, thresholds, stop)?;
        }
        if heads
            .iter()
            .map(|head| head.suppressed_onsets as usize)
            .sum::<usize>()
            != candidate_count
        {
            return Err("Transcriber threshold study differs from the original decoder".into());
        }
        check(stop)?;
        Ok(Self {
            frames: maps.len(),
            candidates: candidate_count,
            offset_bits: thresholds.offset.to_bits(),
            frame_bits: thresholds.frame.to_bits(),
            low_frames: thresholds.low_frames,
            suppression: thresholds.suppression,
            heads,
        })
    }

    pub fn json(&self) -> String {
        format!(
            r#"{{"frames":{},"candidates":{},"offset_bits":"{:08x}","frame_bits":"{:08x}","low_frames":{},"suppression":{},"heads":[{},{}]}}"#,
            self.frames,
            self.candidates,
            self.offset_bits,
            self.frame_bits,
            self.low_frames,
            self.suppression,
            self.heads[0].json(),
            self.heads[1].json(),
        )
    }
}

pub struct CaptureGuard {
    live: bool,
}

impl CaptureGuard {
    pub fn begin() -> Result<Self, String> {
        CAPTURE.with(|store| {
            let mut guard = store.borrow_mut();
            if guard.is_some() {
                return Err("Nested Transcriber threshold study".into());
            }
            *guard = Some(Vec::new());
            Ok(Self { live: true })
        })
    }

    pub fn finish(mut self) -> Result<Vec<Survey>, String> {
        let rows = CAPTURE.with(|store| {
            store
                .borrow_mut()
                .take()
                .ok_or_else(|| "Missing Transcriber threshold survey".to_string())
        })?;
        self.live = false;
        if rows.is_empty() || rows.len() > 3 {
            return Err("Incomplete bounded Transcriber threshold study".into());
        }
        Ok(rows)
    }
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        if self.live {
            CAPTURE.with(|store| {
                *store.borrow_mut() = None;
            });
        }
    }
}

/// The original probability maps are read-only; never cache PCM, maps,
/// per-note annotations, or inference candidates in a durable artifact.
pub(crate) fn observe(
    maps: &[Frame],
    thresholds: &Thresholds,
    count: usize,
    stop: &AtomicBool,
) -> Result<(), String> {
    let enabled = CAPTURE.with(|store| store.borrow().is_some());
    if enabled {
        let row = Survey::collect(maps, thresholds, count, stop)?;
        CAPTURE.with(|store| -> Result<(), String> {
            let mut active = store.borrow_mut();
            let rows = active.as_mut().ok_or(super::INVALID)?;
            if rows.len() >= 3 {
                return Err(super::INVALID.into());
            }
            rows.push(row);
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn example() -> (Vec<Frame>, Thresholds) {
        let mut maps = vec![[[0.; 88]; 6]; 4];
        for (i, value) in [0.1, 0.6, 0.2, 0.1].into_iter().enumerate() {
            maps[i][0][39] = value;
            maps[i][1][39] = if i < 2 { 0.7 } else { 0.1 };
            maps[i][2][39] = if i == 2 { 0.7 } else { 0.1 };
        }
        let th = Thresholds {
            onset: 0.5,
            second_onset: None,
            offset: 0.4,
            frame: 0.2,
            low_frames: 2,
            suppression: 0,
        };
        (maps, th)
    }

    #[test]
    fn exact_original_decoder_and_near_threshold_buckets() {
        let stop = AtomicBool::new(false);
        let (mut maps, thresholds) = example();
        let candidates = super::super::candidates(&maps, &thresholds, &stop).unwrap();
        assert_eq!(candidates.len(), 1);
        let summary = Survey::collect(&maps, &thresholds, 1, &stop).unwrap();
        assert_eq!(summary.heads[0].suppressed_onsets, 1);
        assert!(!summary.heads[1].present);
        assert_eq!(
            summary.heads[0].above_onset.iter().sum::<u64>(),
            summary.heads[0].raw_onsets
        );
        assert!(summary.json().contains(r#""onset_bits":"3f000000""#));
        maps[1][0][39] = f32::from_bits(thresholds.onset.to_bits() - 1);
        let no_notes = super::super::candidates(&maps, &thresholds, &stop).unwrap();
        assert!(no_notes.is_empty());
        let below = Survey::collect(&maps, &thresholds, 0, &stop).unwrap();
        assert!(below.heads[0].below_onset[1] >= 1);
        assert!(Survey::collect(&maps, &thresholds, 1, &stop).is_err());
    }

    #[test]
    fn explicit_capture_is_thread_local_and_non_resumable() {
        let stop = AtomicBool::new(false);
        let (maps, th) = example();
        observe(&maps, &th, 1, &stop).unwrap();
        let guard = CaptureGuard::begin().unwrap();
        assert!(CaptureGuard::begin().is_err());
        observe(&maps, &th, 1, &stop).unwrap();
        assert_eq!(guard.finish().unwrap().len(), 1);
        assert!(CaptureGuard::begin().unwrap().finish().is_err());
        {
            let abandoned = CaptureGuard::begin().unwrap();
            drop(abandoned);
        }
        let guard = CaptureGuard::begin().unwrap();
        stop.store(true, Ordering::Release);
        assert_eq!(observe(&maps, &th, 1, &stop).unwrap_err(), crate::CANCELLED);
        drop(guard);
        stop.store(false, Ordering::Release);
        let second = std::thread::spawn(|| CaptureGuard::begin().unwrap().finish().is_err());
        assert!(second.join().unwrap());
    }
}
