//! Test-only f64/f32 timing and original nearest-slot boundary mechanisms.
//! Synthetic fixtures only: neither original 2382 nor original 2416 proves
//! an actual one-ULP perturbation at any of these locations.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

fn original(start: f64, slot: u8) -> Candidate {
    Candidate {
        start,
        end: start + 0.2,
        pitch: 60,
        confidence: 0.75,
        slot,
    }
}

fn repaired(on: f64) -> Repaired {
    Repaired {
        on,
        off: on + 0.2,
        pitch: 60,
        score: 0.7,
        source: Some(0),
    }
}

#[test]
fn synthetic_one_f64_ulp_crosses_original_nearest_slot_limit() {
    let stop = AtomicBool::new(false);
    let boundary = 0.1f64;
    let outside = f64::from_bits(boundary.to_bits() + 1);
    let alternatives = [original(0., 2)];
    let within = slots(&[repaired(boundary)], &alternatives, &stop).unwrap();
    let beyond = slots(&[repaired(outside)], &alternatives, &stop).unwrap();
    assert_eq!(within.len(), beyond.len());
    assert_eq!(within[0].source, beyond[0].source);
    assert_eq!(within[0].pitch, beyond[0].pitch);
    assert_eq!(within[0].slot, 1); // second voice, zero-based
    assert_eq!(beyond[0].slot, 0); // no match: unchanged original 100 ms limit
}

#[test]
fn synthetic_exact_tie_and_one_ulp_change_nearest_voice_without_note_loss() {
    let stop = AtomicBool::new(false);
    let center = 0.25f64;
    let left = f64::from_bits(center.to_bits() - 1);
    let right = f64::from_bits(center.to_bits() + 1);
    let alternatives = [original(0.1875, 1), original(0.3125, 2)];
    let exact = slots(&[repaired(center)], &alternatives, &stop).unwrap();
    let before = slots(&[repaired(left)], &alternatives, &stop).unwrap();
    let after = slots(&[repaired(right)], &alternatives, &stop).unwrap();
    assert_eq!(exact[0].slot, 0); // first original source wins exact tie
    assert_eq!(before[0].slot, 0);
    assert_eq!(after[0].slot, 1);
    assert_eq!(
        (before[0].source, before[0].pitch),
        (after[0].source, after[0].pitch)
    );
}

#[test]
fn synthetic_sub_f32_ulp_time_change_can_shift_original_grouper_frame() {
    let stop = AtomicBool::new(false);
    // The f64 ULP is erased by f32 meta storage, yet the unchanged
    // 20 ms / round_ties_even frame index is computed before that cast.
    let threshold = 0.01f64;
    let after = f64::from_bits(threshold.to_bits() + 1);
    assert_eq!((threshold / HOP).round_ties_even(), 0.);
    assert_eq!((after / HOP).round_ties_even(), 1.);
    assert_eq!((threshold as f32).to_bits(), (after as f32).to_bits());

    let frames = 16;
    let maps: Vec<Frame> = (0..frames)
        .map(|t| {
            std::array::from_fn(|h| {
                std::array::from_fn(|p| ((t * 7 + h * 5 + p * 3) % 23) as f32 / 24.)
            })
        })
        .collect();
    let hidden = Tap::from_values(frames, CHANNELS, |t, p, c| {
        (((t * 5 + p * 3 + c) % 31) as f32 - 15.) / 16.
    })
    .unwrap();
    let stem = Tap::from_values(frames, CHANNELS, |t, p, c| {
        (((t * 7 + p + c * 3) % 41) as f32 - 20.) / 24.
    })
    .unwrap();
    let own = [original(0.01, 2)];
    let collect = |time| {
        let mut result = Vec::new();
        gather(
            &maps,
            &hidden,
            &stem,
            &[repaired(time)],
            &own,
            &stop,
            |row| {
                result.push(row);
                Ok(())
            },
        )
        .unwrap();
        result
    };
    let before = collect(threshold);
    let after = collect(after);
    assert_eq!((before.len(), after.len()), (1, 1));
    assert_eq!(before[0].source, after[0].source);
    assert_eq!(before[0].meta[0].to_bits(), after[0].meta[0].to_bits());
    assert_eq!(before[0].meta[1].to_bits(), after[0].meta[1].to_bits());
    assert_eq!(before[0].meta[2], after[0].meta[2]);
    assert_eq!(before[0].meta[3], after[0].meta[3]);
    assert_ne!(before[0].meta[6].to_bits(), after[0].meta[6].to_bits());
}

#[test]
fn original_strict_time_range_and_cancellation_remain_binding() {
    let stop = AtomicBool::new(false);
    assert!(slots(&[repaired(0.1)], &[original(0., 3)], &stop).is_err());
    assert!(slots(&[repaired(-0.021)], &[], &stop).is_err());
    stop.store(true, Ordering::Release);
    assert!(slots(&[repaired(0.1)], &[original(0., 1)], &stop).is_err());
}
