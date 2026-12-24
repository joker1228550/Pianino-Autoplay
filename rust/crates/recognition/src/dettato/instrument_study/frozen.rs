//! Research only: retain the original stitch clock and assign labels by
//! exact creation lineage. Never use annotations, nearest-note matching,
//! or a new label as the boundary deduplication key.
use super::{MAX_NOTES, ReplayContext, replay_guard};
use crate::dettato::{INVALID, Stitched, Track, check, event_order, instrument_scope::StitchTrace};
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

type Row = [u64; 4];

pub(super) struct Context {
    baseline: Vec<Track>,
    labels: Vec<Vec<Option<u8>>>,
}

fn row_key(row: &[f64; 4]) -> Row {
    row.map(f64::to_bits)
}

impl Context {
    pub(super) fn capture(
        baseline: &[Track],
        proposal: &[Track],
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        for tracks in [baseline, proposal] {
            if tracks.len() > 2 * MAX_NOTES
                || tracks.iter().map(|t| t.notes.len()).sum::<usize>() > 2 * MAX_NOTES
            {
                return Err(INVALID.into());
            }
        }
        if !replay_guard::local_exact(baseline, proposal, stop)? {
            return Err("Нельзя сопоставить исходные локальные ноты".into());
        }
        let mut unique = BTreeMap::<Row, Option<u8>>::new();
        for track in proposal.iter().filter(|t| !t.drum) {
            check(stop)?;
            if track.program > 127 {
                return Err(INVALID.into());
            }
            for row in &track.notes {
                check(stop)?;
                unique
                    .entry(row_key(row))
                    .and_modify(|old| {
                        if *old != Some(track.program) {
                            *old = None;
                        }
                    })
                    .or_insert(Some(track.program));
            }
        }
        let mut labels = Vec::with_capacity(baseline.len());
        let mut tracks = Vec::with_capacity(baseline.len());
        for track in baseline {
            check(stop)?;
            let mut local = Vec::with_capacity(track.notes.len());
            for row in &track.notes {
                check(stop)?;
                local.push(if track.drum {
                    None
                } else {
                    *unique.get(&row_key(row)).ok_or(INVALID)?
                });
            }
            labels.push(local);
            tracks.push(Track {
                program: track.program,
                drum: track.drum,
                name: track.name.clone(),
                notes: track.notes.clone(),
            });
        }
        Ok(Self {
            baseline: tracks,
            labels,
        })
    }
}

pub(super) fn replay(
    samples: usize,
    rate: usize,
    contexts: &mut [ReplayContext],
    baseline: &Stitched,
    stop: &AtomicBool,
) -> Result<Stitched, String> {
    check(stop)?;
    let mut trace = StitchTrace::new();
    let mut pending = contexts.iter_mut();
    // Use the original track order, names and original program keys for
    // every boundary decision. Retain the same creation lineage.
    let mut song = crate::dettato::stitch_at_rate_observed(
        samples,
        rate,
        stop,
        |chunk| {
            let item = pending.next().ok_or(INVALID)?;
            if item.chunk.core != chunk.core || item.chunk.context != chunk.context {
                return Err(INVALID.into());
            }
            Ok(std::mem::take(
                &mut item.frozen.as_mut().ok_or(INVALID)?.baseline,
            ))
        },
        Some(&mut trace),
    )?;
    if pending.next().is_some()
        || song.notes != baseline.notes
        || song.duration.to_bits() != baseline.duration.to_bits()
        || song.duplicates != baseline.duplicates
        || song.continuations != baseline.continuations
    {
        return Err("Повтор исходной сборки не совпал".into());
    }
    let owners = trace.owners().ok_or(INVALID)?;
    if owners.len() != song.notes.len() {
        return Err(INVALID.into());
    }
    let mut changed = 0;
    let mut ambiguous = 0;
    for (event, owner) in song.notes.iter_mut().zip(owners) {
        check(stop)?;
        if event.drum {
            continue;
        }
        let label = contexts
            .get(owner.segment)
            .and_then(|ctx| ctx.frozen.as_ref())
            .and_then(|ctx| ctx.labels.get(owner.track))
            .and_then(|labels| labels.get(owner.row))
            .ok_or(INVALID)?;
        if let Some(program) = label {
            if event.program != *program {
                event.program = *program;
                // Do not carry the old instrument's display name.
                event.name = None;
                changed += 1;
            }
        } else {
            ambiguous += 1;
        }
    }
    song.notes.sort_by(event_order);
    check(stop)?;
    eprintln!(
        r#"{{"frozen_origin_replay":"v1","baseline_reproduced":true,"owned_notes":{},"changed_labels":{changed},"ambiguous_owners":{ambiguous},"duplicates":{},"continuations":{}}}"#,
        song.notes.len(),
        song.duplicates,
        song.continuations
    );
    Ok(song)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dettato::{chunks_at_rate, stitch_at_rate};

    fn track(program: u8, row: [f64; 4]) -> Track {
        Track {
            program,
            drum: false,
            name: None,
            notes: vec![row],
        }
    }

    #[test]
    fn frozen_origin_preserves_baseline_boundary_continuation() {
        let stop = AtomicBool::new(false);
        let rate = 16_000;
        let frames = 17 * rate;
        let geometry = chunks_at_rate(frames, rate).unwrap();
        assert_eq!(geometry.len(), 2);
        let left = geometry[1].context.start as f64 / rate as f64;
        // Both original observations are the same sustained attack;
        // new grouping changes only its program in the first chunk.
        let rows = [[15.9, 16.1, 60., 90.], [15.9 - left, 16.7 - left, 60., 90.]];
        let mut i = 0;
        let baseline = stitch_at_rate(frames, rate, &stop, |_| {
            let result = vec![track(40, rows[i])];
            i += 1;
            Ok(result)
        })
        .unwrap();
        assert_eq!(baseline.notes.len(), 1);
        assert_eq!(baseline.continuations, 1);
        let mut i = 0;
        let changed = stitch_at_rate(frames, rate, &stop, |_| {
            let result = vec![track(if i == 0 { 41 } else { 40 }, rows[i])];
            i += 1;
            Ok(result)
        })
        .unwrap();
        assert!(changed.notes[0].note.end < baseline.notes[0].note.end);
        let mut contexts = geometry
            .into_iter()
            .enumerate()
            .map(|(i, chunk)| ReplayContext {
                chunk,
                variants: std::array::from_fn(|_| Vec::new()),
                frozen: Some(
                    Context::capture(
                        &[track(40, rows[i])],
                        &[track(if i == 0 { 41 } else { 40 }, rows[i])],
                        &stop,
                    )
                    .unwrap(),
                ),
            })
            .collect::<Vec<_>>();
        let result = replay(frames, rate, &mut contexts, &baseline, &stop).unwrap();
        assert_eq!(result.notes[0].note, baseline.notes[0].note);
        assert_eq!(result.notes[0].program, 41);
        assert_eq!(result.continuations, baseline.continuations);
    }

    #[test]
    fn frozen_origin_abstains_on_ambiguous_identical_rows() {
        let stop = AtomicBool::new(false);
        let row = [0., 1., 60., 90.];
        let baseline = [track(40, row), track(41, row)];
        let proposal = [track(42, row), track(43, row)];
        let context = Context::capture(&baseline, &proposal, &stop).unwrap();
        assert_eq!(context.labels, vec![vec![None], vec![None]]);
        assert!(Context::capture(&baseline, &proposal[..1], &stop).is_err());
    }
}
