//! Deterministic, synthetic, original Transcriber note-decoding ULP tests.
//! Never used for inference, tuning, thresholds or the stable release.
use super::*;
use std::sync::atomic::AtomicBool;

fn map(on: &[f32], off: &[f32], fade_at: usize) -> Vec<Frame> {
    assert_eq!(on.len(), off.len());
    let mut out = vec![[[0.; 88]; 6]; on.len()];
    for (t, f) in out.iter_mut().enumerate() {
        f[0][39] = on[t];
        f[1][39] = if t < fade_at { 0.9 } else { 0. };
        f[2][39] = off[t];
    }
    out
}

fn thresholds() -> Thresholds {
    Thresholds {
        onset: 0.5,
        second_onset: None,
        offset: 0.4,
        frame: 0.2,
        low_frames: 1,
        suppression: 0,
    }
}

#[test]
fn synthetic_one_f32_ulp_in_peak_neighbor_changes_refined_onset_only() {
    let stop = AtomicBool::new(false);
    let on = [0.25, 0.75, 0.625, 0., 0., 0.];
    let mut first = map(&on, &[0., 0., 0., 0.8, 0., 0.], 5);
    let before = candidates(&first, &thresholds(), &stop).unwrap();
    first[2][0][39] = f32::from_bits(on[2].to_bits() + 1);
    let after = candidates(&first, &thresholds(), &stop).unwrap();
    assert_eq!((before.len(), after.len()), (1, 1));
    assert_eq!(before[0].pitch, after[0].pitch);
    assert_eq!(before[0].slot, after[0].slot);
    assert_eq!(before[0].confidence, after[0].confidence);
    assert_eq!(before[0].end, after[0].end);
    let change = after[0].start - before[0].start;
    assert!(change > 0. && change < 1e-7);
}

#[test]
fn synthetic_one_f32_ulp_at_original_offset_peak_changes_release_path() {
    let stop = AtomicBool::new(false);
    let off = 0.4f32;
    let mut maps = map(&[0., 0.75, 0.3, 0., 0., 0.],
                       &[0., 0., 0., off, 0., 0.], 4);
    let at_threshold = candidates(&maps, &thresholds(), &stop).unwrap();
    maps[3][2][39] = f32::from_bits(off.to_bits() - 1);
    let below_threshold = candidates(&maps, &thresholds(), &stop).unwrap();
    assert_eq!(at_threshold.len(), 1);
    assert_eq!(below_threshold.len(), 1);
    assert_eq!(at_threshold[0].pitch, below_threshold[0].pitch);
    assert_eq!(at_threshold[0].start, below_threshold[0].start);
    assert_eq!(at_threshold[0].slot, below_threshold[0].slot);
    assert_eq!(at_threshold[0].confidence, below_threshold[0].confidence);
    assert!((at_threshold[0].end - 0.06).abs() < 1e-12);
    assert!((below_threshold[0].end - 0.07).abs() < 1e-12);
}

#[test]
fn no_second_voice_emitted_and_invalid_original_cutoff_is_rejected() {
    let stop = AtomicBool::new(false);
    let maps = map(&[0., 0.75, 0.3, 0., 0., 0.],
                   &[0., 0., 0., 0.4, 0., 0.], 5);
    let out = candidates(&maps, &thresholds(), &stop).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].slot, 1);
    let mut bad = thresholds();
    bad.onset = f32::NAN;
    assert!(candidates(&maps, &bad, &stop).is_err());
}
