//! Window ownership and application of evidence-model predictions.
//! Adapted from Dettato 2.0.1 evidence/repair.py, KobiMusic 097b0bd,
//! Apache-2.0. The learned Repairer is separate in repair_model;
//! a callback must produce its actual per-window predictions.
use super::{INVALID, check, transcriber::Candidate};
use pianino_midi::legacy::JsonReader;
use std::sync::atomic::AtomicBool;

const WINDOW: f64 = 8.;
pub(super) const MAX_WINDOW_NOTES: usize = 4096;
const MAX_NOTES: usize = 200_000;
const DEDUP: f64 = 0.03;

#[derive(Clone, Copy, Debug)]
pub struct Thresholds {
    pub keep: f32,
    pub insert: f32,
}

impl Thresholds {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 16384 {
            return Err(INVALID.into());
        }
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        let mut out = Self {
            keep: 0.,
            insert: 0.,
        };
        r.object(&["keep_th", "insert_th"], |r, key| {
            let dst = match key {
                "keep_th" => &mut out.keep,
                "insert_th" => &mut out.insert,
                _ => return r.skip(0),
            };
            let value = r.real()?;
            if !(0.0..=1.).contains(&value) {
                return Err(INVALID);
            }
            *dst = value as f32;
            Ok(())
        })?;
        r.finish()?;
        Ok(out)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Input {
    /// Index in the transcriber's original candidate order, also the
    /// index emitted by evidence::extract. Sorting never loses this link.
    pub source: usize,
    pub pitch: u8,
    pub velocity: u8,
    pub on: f32,
    pub off: f32,
}

fn round4(value: f64) -> f64 {
    (value * 10000.).round_ties_even() / 10000.
}

pub fn prepare(notes: &[Candidate], stop: &AtomicBool) -> Result<Vec<Input>, String> {
    check(stop)?;
    if notes.len() > MAX_NOTES {
        return Err(INVALID.into());
    }
    let mut result = Vec::with_capacity(notes.len());
    for (source, n) in notes.iter().enumerate() {
        check(stop)?;
        if !(21..=108).contains(&n.pitch)
            || !matches!(n.slot, 1 | 2)
            || !(-0.02..=25.02).contains(&n.start)
            || !(0.0..=25.02).contains(&n.end)
            || n.end <= n.start
            || !(0.0..=1.).contains(&n.confidence)
        {
            return Err(INVALID.into());
        }
        let on = round4(n.start);
        let off = round4(n.end).max(on + 0.001);
        let velocity = (1. + 126. * (f64::from(n.confidence) - 0.25) / 0.75)
            .round_ties_even()
            .clamp(1., 127.) as u8;
        result.push(Input {
            source,
            pitch: n.pitch,
            velocity,
            on: on as f32,
            off: off as f32,
        });
    }
    // NumPy lexsort: primary onset, secondary pitch; stable ties.
    result.sort_by(|a, b| a.on.total_cmp(&b.on).then(a.pitch.cmp(&b.pitch)));
    check(stop)?;
    Ok(result)
}

#[derive(Clone, Copy, Debug)]
pub struct Change {
    /// Corrected local times, not source time. Out-of-window attacks
    /// are dropped even when the model assigns a high keep probability.
    pub on: f32,
    pub off: f32,
    pub score: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Insertion {
    pub pitch: u8,
    pub change: Change,
}

pub struct Predictions {
    /// Exactly one corrected candidate for every input row.
    pub changes: Vec<Change>,
    /// Up to two insertion proposals per input row (the model's slots).
    pub insertions: Vec<Insertion>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repaired {
    pub on: f64,
    pub off: f64,
    pub pitch: u8,
    pub score: f32,
    /// None means an inserted note. Two original voices can remain on
    /// one pitch; deduplication must never discard either original.
    pub source: Option<usize>,
}

fn valid(c: Change) -> bool {
    c.on.is_finite() && c.off.is_finite() && c.off > c.on && (0.0..=1.).contains(&c.score)
}

fn kept(note: Input) -> Repaired {
    Repaired {
        on: f64::from(note.on),
        off: f64::from(note.off),
        pitch: note.pitch,
        score: 1.,
        source: Some(note.source),
    }
}

fn corrected(pitch: u8, c: Change, origin: f64, source: Option<usize>) -> Repaired {
    // The legacy worker stores model proposals as f32, then adds the
    // f64 window origin. Keep that distinction until final round4.
    Repaired {
        on: f64::from(c.on) + origin,
        off: f64::from(c.off) + origin,
        pitch,
        score: c.score,
        source,
    }
}

fn filter_insertions(
    originals: &[Repaired],
    inserted: Vec<Repaired>,
    stop: &AtomicBool,
) -> Result<Vec<Repaired>, String> {
    let mut kept_times: [Vec<f64>; 128] = std::array::from_fn(|_| Vec::new());
    for n in originals {
        check(stop)?;
        kept_times[usize::from(n.pitch)].push(n.on);
    }
    for times in &mut kept_times {
        times.sort_by(f64::total_cmp);
    }
    let mut candidates = Vec::new();
    for n in inserted {
        check(stop)?;
        let times = &kept_times[usize::from(n.pitch)];
        let pos = times.partition_point(|&x| x < n.on);
        let near = times.get(pos).is_some_and(|&x| (x - n.on).abs() < DEDUP)
            || pos
                .checked_sub(1)
                .and_then(|i| times.get(i))
                .is_some_and(|&x| (x - n.on).abs() < DEDUP);
        if !near {
            candidates.push(n);
        }
    }
    // Same adjacent-pair rule and tie break as upstream _dedup_idx.
    // Do not implement a wider clustering that would merge more notes.
    let mut order: Vec<_> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| {
        candidates[a]
            .pitch
            .cmp(&candidates[b].pitch)
            .then(candidates[a].on.total_cmp(&candidates[b].on))
    });
    let mut retain = vec![true; candidates.len()];
    for pair in order.windows(2) {
        check(stop)?;
        let (a, b) = (pair[0], pair[1]);
        let x = candidates[a];
        let y = candidates[b];
        if retain[a] && x.pitch == y.pitch && y.on - x.on < DEDUP {
            if x.score >= y.score {
                retain[b] = false;
            } else {
                retain[a] = false;
            }
        }
    }
    Ok(candidates
        .into_iter()
        .zip(retain)
        .filter_map(|(n, keep)| keep.then_some(n))
        .collect())
}

/// Run the pure window orchestration around the learned Repairer.
/// Callback receives source-sorted rows with absolute f32 times and
/// the explicit window origin. It constructs local model input itself.
/// Empty or overcrowded windows are not evaluated, matching the source.
/// Output preserves original-row order and then insertion order; later
/// grouping owns its own sort. No partial result is returned on failure.
pub fn apply(
    notes: &[Candidate],
    thresholds: Thresholds,
    stop: &AtomicBool,
    mut predict: impl FnMut(f64, &[Input]) -> Result<Predictions, String>,
) -> Result<Vec<Repaired>, String> {
    check(stop)?;
    if !(0.0..=1.).contains(&thresholds.keep) || !(0.0..=1.).contains(&thresholds.insert) {
        return Err(INVALID.into());
    }
    let input = prepare(notes, stop)?;
    let mut originals = Vec::new();
    let mut inserted = Vec::new();
    let mut cursor = input.partition_point(|n| n.on < 0.);
    originals.extend(input[..cursor].iter().copied().map(kept));
    let mut origin = 0.;
    while cursor < input.len() {
        check(stop)?;
        let end = cursor + input[cursor..].partition_point(|n| f64::from(n.on) < origin + WINDOW);
        let window = &input[cursor..end];
        if window.len() > MAX_WINDOW_NOTES {
            originals.extend(window.iter().copied().map(kept));
        } else if !window.is_empty() {
            let p = predict(origin, window)?;
            check(stop)?;
            if p.changes.len() != window.len()
                || p.insertions.len() > 2 * window.len()
                || p.changes.iter().any(|&c| !valid(c))
                || p.insertions
                    .iter()
                    .any(|n| n.pitch > 127 || !valid(n.change))
            {
                return Err(INVALID.into());
            }
            for (&n, c) in window.iter().zip(p.changes) {
                check(stop)?;
                if c.score >= thresholds.keep && (0.0..WINDOW as f32).contains(&c.on) {
                    originals.push(corrected(n.pitch, c, origin, Some(n.source)));
                }
            }
            for n in p.insertions {
                check(stop)?;
                if n.change.score >= thresholds.insert
                    && (0.0..WINDOW as f32).contains(&n.change.on)
                {
                    if inserted.len() == 2 * MAX_NOTES {
                        return Err(INVALID.into());
                    }
                    inserted.push(corrected(n.pitch, n.change, origin, None));
                }
            }
        }
        cursor = end;
        origin += WINDOW;
    }
    let inserted = filter_insertions(&originals, inserted, stop)?;
    if originals.len() + inserted.len() > MAX_NOTES {
        return Err(INVALID.into());
    }
    originals.extend(inserted);
    for n in &mut originals {
        check(stop)?;
        n.off = round4(n.off.max(n.on + 0.01));
        n.on = round4(n.on);
    }
    Ok(originals)
}

// Exact, test-only f32 rounding/keep boundary probes; no production change.
#[cfg(test)]
#[path = "repair/ulp_time_tests.rs"]
mod ulp_time_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn note(on: f64, off: f64, pitch: u8, confidence: f32) -> Candidate {
        Candidate {
            start: on,
            end: off,
            pitch,
            confidence,
            slot: 1,
        }
    }

    fn change(on: f32, off: f32, score: f32) -> Change {
        Change { on, off, score }
    }

    fn insertion(pitch: u8, on: f32, score: f32) -> Insertion {
        Insertion {
            pitch,
            change: change(on, on + 0.1, score),
        }
    }

    #[test]
    fn original_voices_survive_and_insertions_use_legacy_adjacency() {
        let stop = AtomicBool::new(false);
        let input = [
            note(8.1, 8.4, 65, 0.9),
            note(0.0123, 0.2234, 60, 0.8),
            note(-0.01, 0.1, 55, 0.2),
            note(0.0001, 0.1122, 60, 0.7),
            note(0.5, 0.8, 61, 0.4),
        ];
        let t = Thresholds::from_json(br#"{"model":{},"keep_th":0.4,"insert_th":0.6}"#).unwrap();
        let ordered = prepare(&input, &stop).unwrap();
        assert_eq!(
            ordered.iter().map(|n| n.source).collect::<Vec<_>>(),
            [2, 3, 1, 4, 0]
        );
        assert_eq!(
            ordered.iter().map(|n| n.velocity).collect::<Vec<_>>(),
            [1, 77, 93, 26, 110]
        );
        let mut origins = Vec::new();
        let out = apply(&input, t, &stop, |origin, rows| {
            origins.push(origin);
            Ok(if origin == 0. {
                assert_eq!(rows.len(), 3);
                Predictions {
                    changes: vec![
                        change(0., 0.12, 0.8),
                        change(0.01, 0.22, 0.9),
                        change(-0.01, 0.8, 0.99),
                    ],
                    insertions: vec![
                        insertion(60, 0.025, 1.), // cannot displace either original
                        insertion(61, 0.5, 0.8),
                        insertion(61, 0.51, 0.9), // wins adjacent pair
                        insertion(61, 0.52, 0.7), // removed by previous winner
                        insertion(62, 0.7, 0.59), // below threshold
                        insertion(64, 8.1, 1.),   // outside owner window
                    ],
                }
            } else {
                assert_eq!(rows.len(), 1);
                Predictions {
                    changes: vec![change(0.1, 0.4, 0.7)],
                    insertions: vec![insertion(66, 0.2, 0.7)],
                }
            })
        })
        .unwrap();
        assert_eq!(origins, [0., 8.]);
        assert_eq!(
            out.iter()
                .map(|n| (n.pitch, n.on, n.source))
                .collect::<Vec<_>>(),
            [
                (55, -0.01, Some(2)),
                (60, 0., Some(3)),
                (60, 0.01, Some(1)),
                (65, 8.1, Some(0)),
                (61, 0.51, None),
                (66, 8.2, None)
            ]
        );
    }

    #[test]
    fn dense_window_is_unchanged_and_bad_model_results_fail_closed() {
        let stop = AtomicBool::new(false);
        let thresholds = Thresholds {
            keep: 0.4,
            insert: 0.6,
        };
        let notes: Vec<_> = (0..=MAX_WINDOW_NOTES)
            .map(|_| note(1., 1.1, 60, 0.8))
            .collect();
        let result = apply(&notes, thresholds, &stop, |_, _| unreachable!()).unwrap();
        assert_eq!(result.len(), notes.len());
        assert!(result.iter().all(|n| n.source.is_some() && n.score == 1.));
        assert!(
            apply(&notes[..1], thresholds, &stop, |_, _| Ok(Predictions {
                changes: vec![],
                insertions: vec![]
            }))
            .is_err()
        );
        assert!(
            apply(&notes[..1], thresholds, &stop, |_, _| Ok(Predictions {
                changes: vec![change(1., 1.1, f32::NAN)],
                insertions: vec![],
            }))
            .is_err()
        );
        assert!(
            apply(&notes[..1], thresholds, &stop, |_, _| {
                stop.store(true, Ordering::Release);
                Ok(Predictions {
                    changes: vec![],
                    insertions: vec![],
                })
            })
            .is_err()
        );
    }
}
