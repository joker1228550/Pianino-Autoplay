//! Research-only recovery of already observed pre-global tracklet membership.
//! Never assign a GM label from annotations or from the proposed anchor.
//! Re-run the original track classifier on exact proposed subgroups.
use super::{
    Config, INVALID, Model, Row, SongPredictions, blend_track_log, chain, check, posterior_top_two,
    track_components,
};
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

const MIN_SUPPORT: usize = 8;
const MASS: f64 = 0.8;
const MARGIN: f64 = 0.4;

fn strong(top: [(u8, f64); 2]) -> Option<u8> {
    (top[0].1 >= MASS && top[0].1 - top[1].1 >= MARGIN).then_some(top[0].0)
}

// The blended score already includes the learned head. Agreement of the
// head with its blend alone is not corroboration by the raw note scores.
fn corroborated(note: [(u8, f64); 2], head: [(u8, f64); 2]) -> Option<u8> {
    strong(note).filter(|label| Some(*label) == strong(head))
}

fn subgroup_label(
    note: [(u8, f64); 2],
    head: [(u8, f64); 2],
    blended: [(u8, f64); 2],
) -> Option<u8> {
    corroborated(note, head).filter(|label| Some(*label) == strong(blended))
}

#[derive(Default)]
pub(super) struct Counts {
    examined: usize,
    supported: usize,
    ambiguous: usize,
    accepted: usize,
    split_rows: usize,
    aggregate_refusals: usize,
    remainder_refusals: usize,
    protected_parents: usize,
    note_refusals: usize,
}

/// Intersect an existing final group with the exact pre-global
/// tracklets. Require corroboration from the raw note and track scores
/// on each supported piece. Ambiguous pieces stay together, never
/// receive a guessed class. Refuse a too-small ambiguous remainder.
pub(super) fn recover(
    ids: &[usize],
    early: &[usize],
    stop: &AtomicBool,
    mut classify: impl FnMut(&[usize]) -> Result<Option<u8>, String>,
    counts: &mut Counts,
) -> Result<Option<Vec<Vec<usize>>>, String> {
    check(stop)?;
    if ids.len() < 2 * MIN_SUPPORT {
        return Ok(None);
    }
    counts.examined += 1;
    let mut pieces = BTreeMap::<usize, Vec<usize>>::new();
    for &id in ids {
        check(stop)?;
        pieces
            .entry(*early.get(id).ok_or(INVALID)?)
            .or_default()
            .push(id);
    }
    if pieces.len() < 2 {
        return Ok(None);
    }
    let mut named = BTreeMap::<u8, Vec<usize>>::new();
    let mut remainder = Vec::new();
    for piece in pieces.into_values() {
        check(stop)?;
        let label = if piece.len() >= MIN_SUPPORT {
            classify(&piece)?
        } else {
            None
        };
        if let Some(label) = label {
            counts.supported += 1;
            named.entry(label).or_default().extend(piece);
        } else {
            counts.ambiguous += 1;
            remainder.extend(piece);
        }
    }
    if named.len() < 2 || (!remainder.is_empty() && remainder.len() < MIN_SUPPORT) {
        return Ok(None);
    }
    // Agreement on individual pieces does not imply agreement after
    // regrouping them. Re-run the learned classifier on each exact union.
    // Refuse the entire proposal rather than keeping a partially relabelled
    // partition. This is a causal guard, not an annotation-driven threshold.
    for (&label, group) in &mut named {
        check(stop)?;
        group.sort_unstable();
        if classify(group)? != Some(label) {
            counts.aggregate_refusals += 1;
            return Ok(None);
        }
    }
    if !remainder.is_empty() {
        check(stop)?;
        remainder.sort_unstable();
        if classify(&remainder)?.is_some_and(|label| named.contains_key(&label)) {
            counts.remainder_refusals += 1;
            return Ok(None);
        }
    }
    let mut groups: Vec<_> = named.into_values().collect();
    if !remainder.is_empty() {
        groups.push(remainder);
    }
    groups.sort_by_key(|g| g[0]);
    counts.accepted += 1;
    counts.split_rows += ids.len();
    Ok(Some(groups))
}

pub(super) fn apply(
    model: &Model,
    rows: &[Row],
    pred: &SongPredictions,
    groups: Vec<Vec<usize>>,
    cfg: Config,
    stop: &AtomicBool,
) -> Result<Vec<Vec<usize>>, String> {
    check(stop)?;
    if !cfg.split_distinct || rows.len() > super::instrument_study::MAX_NOTES {
        return Err(INVALID.into());
    }
    // Re-use the exact local linkage and overlap machinery; do not
    // reconstruct an approximate partition from rendered MIDI.
    let early = chain(rows, pred, cfg, None, stop)?;
    let before = groups.len();
    let mut result = Vec::with_capacity(before);
    let mut counts = Counts::default();
    for ids in groups {
        check(stop)?;
        // Only inspect parents with at least two distinct pre-global pieces.
        // A confident parent supported by both raw scores is kept intact.
        if ids.len() >= 2 * MIN_SUPPORT {
            let first = early.get(ids[0]).ok_or(INVALID)?;
            let mut mixed = false;
            for &id in &ids {
                check(stop)?;
                mixed |= early.get(id).ok_or(INVALID)? != first;
            }
            if mixed {
                let (note, head) = track_components(model, rows, pred, &ids, true, stop)?;
                let head = head.ok_or(INVALID)?;
                if corroborated(posterior_top_two(&note)?, posterior_top_two(&head)?).is_some() {
                    counts.protected_parents += 1;
                    result.push(ids);
                    continue;
                }
            }
        }
        let mut note_refusals = 0;
        let parts = recover(
            &ids,
            &early,
            stop,
            |piece| {
                let (note, head) = track_components(model, rows, pred, piece, true, stop)?;
                let head = head.ok_or(INVALID)?;
                let blended = blend_track_log(note, Some(&head), cfg.alpha, stop)?;
                let raw_note = posterior_top_two(&note)?;
                let raw_head = posterior_top_two(&head)?;
                let combined = posterior_top_two(&blended)?;
                let old = strong(raw_head).filter(|label| Some(*label) == strong(combined));
                let proposed = subgroup_label(raw_note, raw_head, combined);
                if old.is_some() && proposed.is_none() {
                    note_refusals += 1;
                }
                Ok(proposed)
            },
            &mut counts,
        )?;
        counts.note_refusals += note_refusals;
        if let Some(parts) = parts {
            result.extend(parts);
        } else {
            result.push(ids);
        }
    }
    eprintln!(
        r#"{{"tracklet_head_split":"v4","before":{before},"after":{},"examined":{},"supported":{},"ambiguous":{},"accepted":{},"split_rows":{},"aggregate_refusals":{},"remainder_refusals":{},"protected_parents":{},"note_refusals":{},"rows":{}}}"#,
        result.len(),
        counts.examined,
        counts.supported,
        counts.ambiguous,
        counts.accepted,
        counts.split_rows,
        counts.aggregate_refusals,
        counts.remainder_refusals,
        counts.protected_parents,
        counts.note_refusals,
        rows.len()
    );
    Ok(result)
}

#[cfg(test)]
mod corroboration_tests {
    use super::{corroborated, subgroup_label};

    #[test]
    fn tracklet_v4_requires_raw_note_corroboration_and_protects_supported_parent() {
        let strong_a = [(40, 0.91), (41, 0.05)];
        let strong_b = [(41, 0.92), (40, 0.04)];
        let ambiguous = [(40, 0.55), (41, 0.4)];
        assert_eq!(corroborated(strong_a, strong_a), Some(40));
        assert_eq!(corroborated(strong_a, strong_b), None);
        assert_eq!(corroborated(ambiguous, strong_a), None);
        assert_eq!(subgroup_label(ambiguous, strong_a, strong_a), None);
        assert_eq!(subgroup_label(strong_b, strong_a, strong_a), None);
        assert_eq!(subgroup_label(strong_a, strong_a, strong_b), None);
        assert_eq!(subgroup_label(strong_a, strong_a, strong_a), Some(40));
        assert_eq!(subgroup_label(strong_b, strong_b, strong_b), Some(41));
    }
}
