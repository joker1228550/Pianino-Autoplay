//! Research-only recovery of already observed pre-global tracklet membership.
//! Never assign a GM label from annotations or from the proposed anchor.
//! Re-run the original track classifier on exact proposed subgroups.
use super::{
    Config, INVALID, LocalEvidence, Model, Row, SongPredictions, blend_track_log, chain, check,
    label_track, posterior_top_two, track_components,
};
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

const MIN_SUPPORT: usize = 8;
const MASS: f64 = 0.8;
const MARGIN: f64 = 0.4;

fn strong(top: [(u8, f64); 2]) -> Option<u8> {
    (top[0].1 >= MASS && top[0].1 - top[1].1 >= MARGIN).then_some(top[0].0)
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
}

/// Intersect an existing final group with the exact pre-global
/// tracklets. Require independent learned head and blended agreement
/// on each supported piece. Ambiguous pieces stay together, never
/// receive a guessed class. Refuse a too-small ambiguous remainder.
pub(super) fn recover(
    ids: &[usize],
    early: &[usize],
    stop: &AtomicBool,
    classify: impl FnMut(&[usize]) -> Result<Option<u8>, String>,
    counts: &mut Counts,
) -> Result<Option<Vec<Vec<usize>>>, String> {
    recover_observed(ids, early, stop, classify, counts, |_, _| Ok(()))
}

pub(super) fn recover_observed(
    ids: &[usize],
    early: &[usize],
    stop: &AtomicBool,
    mut classify: impl FnMut(&[usize]) -> Result<Option<u8>, String>,
    counts: &mut Counts,
    mut observe: impl FnMut(&[usize], Option<u8>) -> Result<(), String>,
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
    // Only an entirely accepted split has a support witness. In particular
    // an ambiguous remainder is not evidence for a new program.
    for (&label, ids) in &named {
        observe(ids, Some(label))?;
    }
    if !remainder.is_empty() {
        observe(&remainder, None)?;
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
        let parts = recover(
            &ids,
            &early,
            stop,
            |piece| {
                let (note, head) = track_components(model, rows, pred, piece, true, stop)?;
                let head = head.ok_or(INVALID)?;
                let blended = blend_track_log(note, Some(&head), cfg.alpha, stop)?;
                let a = strong(posterior_top_two(&head)?);
                let b = strong(posterior_top_two(&blended)?);
                Ok(a.filter(|label| Some(*label) == b))
            },
            &mut counts,
        )?;
        if let Some(parts) = parts {
            result.extend(parts);
        } else {
            result.push(ids);
        }
    }
    eprintln!(
        r#"{{"tracklet_head_split":"v2","before":{before},"after":{},"examined":{},"supported":{},"ambiguous":{},"accepted":{},"split_rows":{},"aggregate_refusals":{},"remainder_refusals":{},"rows":{}}}"#,
        result.len(),
        counts.examined,
        counts.supported,
        counts.ambiguous,
        counts.accepted,
        counts.split_rows,
        counts.aggregate_refusals,
        counts.remainder_refusals,
        rows.len()
    );
    Ok(result)
}

/// Explicit diagnostic: preserve early-tracklet provenance instead of
/// rendering a new partition. The existing split thresholds are unchanged.
pub(super) fn support(
    model: &Model,
    rows: &[Row],
    pred: &SongPredictions,
    groups: Vec<Vec<usize>>,
    cfg: Config,
    stop: &AtomicBool,
) -> Result<Vec<LocalEvidence>, String> {
    check(stop)?;
    if rows.len() > super::instrument_study::MAX_NOTES {
        return Err(INVALID.into());
    }
    let early = chain(rows, pred, cfg, None, stop)?;
    let mut out = vec![LocalEvidence::Unsupported; rows.len()];
    let mut counts = Counts::default();
    for ids in groups {
        check(stop)?;
        recover_observed(
            &ids,
            &early,
            stop,
            |piece| {
                let (note, head) = track_components(model, rows, pred, piece, true, stop)?;
                let head = head.ok_or(INVALID)?;
                let blended = blend_track_log(note, Some(&head), cfg.alpha, stop)?;
                let a = strong(posterior_top_two(&head)?);
                let b = strong(posterior_top_two(&blended)?);
                Ok(a.filter(|label| Some(*label) == b))
            },
            &mut counts,
            |piece, proposal| {
                let evidence = if let Some(program) = proposal {
                    let chosen = label_track(
                        model,
                        rows,
                        pred,
                        piece,
                        cfg.alpha,
                        cfg.expected_credit,
                        stop,
                    )?;
                    if chosen.program == program {
                        LocalEvidence::Supported(program)
                    } else {
                        LocalEvidence::PolicyConflict(program)
                    }
                } else {
                    LocalEvidence::Remainder
                };
                for &id in piece {
                    check(stop)?;
                    let slot = out.get_mut(id).ok_or(INVALID)?;
                    if *slot != LocalEvidence::Unsupported {
                        return Err(INVALID.into());
                    }
                    *slot = evidence;
                }
                Ok(())
            },
        )?;
    }
    check(stop)?;
    Ok(out)
}
