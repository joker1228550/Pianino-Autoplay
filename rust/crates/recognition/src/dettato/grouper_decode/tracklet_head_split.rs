//! Research-only recovery of already observed pre-global tracklet membership.
//! Never assign a GM label from annotations or from the proposed anchor.
//! Re-run the original track classifier on exact proposed subgroups.
use super::{
    Config, INVALID, Model, Row, SongPredictions, blend_track_log, chain, check, posterior_top_two,
    select, track_components,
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
    confirmed_parent: usize,
    refused_reclassification: usize,
}

/// Intersect an existing final group with the exact pre-global
/// tracklets. Require independent learned head and blended agreement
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
    let mut groups: Vec<_> = named.into_values().collect();
    if !remainder.is_empty() {
        groups.push(remainder);
    }
    for group in &mut groups {
        check(stop)?;
        group.sort_unstable();
    }
    groups.sort_by_key(|g| g[0]);
    counts.accepted += 1;
    counts.split_rows += ids.len();
    Ok(Some(groups))
}

/// Unlike v1, a supported piece is not permission to invent a new label
/// for the ambiguous remainder. Keep that remainder with the original
/// parent program, and independently rerun the normal learned naming on
/// every resulting union. If any proposed name changes, retain the parent.
pub(super) fn recover_confirmed(
    ids: &[usize],
    early: &[usize],
    stop: &AtomicBool,
    mut classify: impl FnMut(&[usize]) -> Result<(u8, Option<u8>), String>,
    counts: &mut Counts,
) -> Result<Option<Vec<Vec<usize>>>, String> {
    check(stop)?;
    if ids.len() < 2 * MIN_SUPPORT {
        return Ok(None);
    }
    counts.examined += 1;
    let parent = classify(ids)?.0;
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
    let mut groups = BTreeMap::<u8, Vec<usize>>::new();
    for piece in pieces.into_values() {
        check(stop)?;
        let evidence = if piece.len() >= MIN_SUPPORT {
            let (selected, strong) = classify(&piece)?;
            strong.filter(|label| *label == selected)
        } else {
            None
        };
        if evidence.is_some() {
            counts.supported += 1;
        } else {
            counts.ambiguous += 1;
        }
        groups
            .entry(evidence.unwrap_or(parent))
            .or_default()
            .extend(piece);
    }
    if groups.len() < 2
        || groups
            .get(&parent)
            .is_none_or(|rows| rows.len() < MIN_SUPPORT)
    {
        return Ok(None);
    }
    for (&label, rows) in &mut groups {
        check(stop)?;
        rows.sort_unstable();
        let (selected, strong) = classify(rows)?;
        if selected != label || (label != parent && strong != Some(label)) {
            counts.refused_reclassification += 1;
            return Ok(None);
        }
    }
    let mut result: Vec<_> = groups.into_values().collect();
    result.sort_by_key(|g| g[0]);
    counts.accepted += 1;
    counts.confirmed_parent += 1;
    counts.split_rows += ids.len();
    check(stop)?;
    Ok(Some(result))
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
    let confirmed =
        std::env::var("PIANINO_DETTATO_TRACKLET_CONSENSUS_REPLAY").as_deref() == Ok("1");
    for ids in groups {
        check(stop)?;
        let parts = if confirmed {
            recover_confirmed(
                &ids,
                &early,
                stop,
                |piece| {
                    let (note, head) = track_components(model, rows, pred, piece, true, stop)?;
                    let head = head.ok_or(INVALID)?;
                    let blended = blend_track_log(note, Some(&head), cfg.alpha, stop)?;
                    let selected = select(&blended, cfg.expected_credit)?.program;
                    let note_top = posterior_top_two(&note)?[0].0;
                    let a = strong(posterior_top_two(&head)?);
                    let b = strong(posterior_top_two(&blended)?);
                    let consensus = a.filter(|label| {
                        Some(*label) == b && *label == note_top && *label == selected
                    });
                    Ok((selected, consensus))
                },
                &mut counts,
            )?
        } else {
            recover(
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
            )?
        };
        if let Some(parts) = parts {
            result.extend(parts);
        } else {
            result.push(ids);
        }
    }
    if confirmed {
        eprintln!(
            r#"{{"tracklet_consensus":"v1","confirmed_parent":{},"refused_reclassification":{}}}"#,
            counts.confirmed_parent, counts.refused_reclassification
        );
    }
    eprintln!(
        r#"{{"tracklet_head_split":"v1","before":{before},"after":{},"examined":{},"supported":{},"ambiguous":{},"accepted":{},"split_rows":{},"rows":{}}}"#,
        result.len(),
        counts.examined,
        counts.supported,
        counts.ambiguous,
        counts.accepted,
        counts.split_rows,
        rows.len()
    );
    Ok(result)
}
