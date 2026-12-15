//! Synthetic, original-decoder Repair boundary probes. These are not an
//! original-weight model run, and never adjust MIDI or the production gate.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

fn event(start: f64) -> Candidate {
    Candidate {
        start,
        end: start + 0.5,
        pitch: 60,
        confidence: 0.8,
        slot: 1,
    }
}

fn corrected(on: f32, off: f32, score: f32) -> Predictions {
    Predictions {
        changes: vec![Change { on, off, score }],
        insertions: Vec::new(),
    }
}

fn fixed() -> Thresholds {
    Thresholds {
        keep: 0.5,
        insert: 0.5,
    }
}

#[test]
fn synthetic_one_f32_ulp_crosses_original_round4_boundary_without_relabeling() {
    let stop = AtomicBool::new(false);
    let at = 0.10005f32;
    let lower = f32::from_bits(at.to_bits() - 1);
    assert!((f64::from(at) - f64::from(lower)) < 1e-8);

    let before = prepare(&[event(f64::from(lower))], &stop).unwrap();
    let after = prepare(&[event(f64::from(at))], &stop).unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(after.len(), 1);
    assert_eq!(before[0].source, after[0].source);
    assert_eq!(before[0].pitch, after[0].pitch);
    assert_eq!(before[0].on, 0.1f32);
    assert_eq!(after[0].on, 0.1001f32);
    assert_ne!(before[0].on.to_bits(), after[0].on.to_bits());
}

#[test]
fn synthetic_one_ulp_in_model_proposal_changes_repaired_time_not_identity() {
    let stop = AtomicBool::new(false);
    let at = 0.10005f32;
    let below = f32::from_bits(at.to_bits() - 1);
    let input = [event(0.09)];
    let lower = apply(&input, fixed(), &stop, |_, _| {
        Ok(corrected(below, 0.4, 0.75))
    })
    .unwrap();
    let upper = apply(&input, fixed(), &stop, |_, _| {
        Ok(corrected(at, 0.4, 0.75))
    })
    .unwrap();
    assert_eq!(lower.len(), 1);
    assert_eq!(upper.len(), 1);
    assert_eq!(lower[0].pitch, upper[0].pitch);
    assert_eq!(lower[0].source, upper[0].source);
    assert_eq!(lower[0].off, upper[0].off);
    assert_eq!(lower[0].on, 0.1);
    assert_eq!(upper[0].on, 0.1001);
    assert_ne!(lower[0], upper[0]);
}

#[test]
fn synthetic_one_ulp_can_be_erased_by_original_four_decimal_quantization() {
    let stop = AtomicBool::new(false);
    let on = 0.2f32;
    let before = f32::from_bits(on.to_bits() - 1);
    let input = [event(0.11)];
    let a = apply(&input, fixed(), &stop, |_, _| {
        Ok(corrected(before, 0.5, 0.8))
    })
    .unwrap();
    let b = apply(&input, fixed(), &stop, |_, _| {
        Ok(corrected(on, 0.5, 0.8))
    })
    .unwrap();
    assert_eq!(a, b);
    assert_eq!(a[0].on, 0.2);
    assert_eq!(a[0].source, Some(0));
}

#[test]
fn original_keep_cutoff_is_exclusive_below_and_inclusive_at_boundary() {
    let stop = AtomicBool::new(false);
    let below = f32::from_bits(0.5f32.to_bits() - 1);
    let input = [event(0.1)];
    let rejected = apply(&input, fixed(), &stop, |_, _| {
        Ok(corrected(0.1, 0.3, below))
    })
    .unwrap();
    let accepted = apply(&input, fixed(), &stop, |_, _| {
        Ok(corrected(0.1, 0.3, 0.5))
    })
    .unwrap();
    assert!(rejected.is_empty());
    assert_eq!(accepted.len(), 1);
    assert_eq!(accepted[0].source, Some(0));
    assert_eq!(accepted[0].pitch, 60);
}

#[test]
fn original_boundary_tests_do_not_override_cancellation_or_model_validity() {
    let stop = AtomicBool::new(false);
    let input = [event(0.1)];
    assert!(apply(&input, fixed(), &stop, |_, _| {
        Ok(corrected(0.1, 0.3, f32::NAN))
    })
    .is_err());
    stop.store(true, Ordering::Release);
    assert_eq!(
        apply(&input, fixed(), &stop, |_, _| unreachable!()).unwrap_err(),
        crate::CANCELLED
    );
}
