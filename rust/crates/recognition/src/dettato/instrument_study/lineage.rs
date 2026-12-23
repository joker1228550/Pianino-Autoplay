//! Explicit diagnostic: instrument labels from the same raw source owner.
//! Never restitch or replace the ordinary temporal events.
use super::{MAX_NOTES, MAX_SECONDS, ReplayContext, Stitched, Track, check};
use crate::dettato::instrument_scope::{StitchTrace, midi_pairing_preserved};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicBool},
};

pub struct LineageResult {
    pub song: Option<Stitched>,
    pub reason: Option<&'static str>,
    pub changed_notes: usize,
    // Only the explicit archive mode carries a separately verified source
    // and candidate SMF. The ordinary output is never replaced.
    pub archive: Option<(Vec<u8>, Vec<u8>)>,
}

pub(super) fn copy_track(track: &Track) -> Track {
    Track {
        program: track.program,
        drum: track.drum,
        name: track.name.clone(),
        notes: track.notes.clone(),
    }
}

type RawKey = [u64; 4];

fn raw_key(row: &[f64; 4]) -> RawKey {
    row.map(f64::to_bits)
}

struct OwnerIndex<'a> {
    original: BTreeMap<RawKey, usize>,
    candidate: BTreeMap<RawKey, Option<&'a Track>>,
}

impl<'a> OwnerIndex<'a> {
    fn new(context: &'a ReplayContext, stop: &AtomicBool) -> Result<Self, &'static str> {
        let baseline = context.baseline.as_ref().ok_or("capture-limit")?;
        let mut result = Self {
            original: BTreeMap::new(),
            candidate: BTreeMap::new(),
        };
        for track in baseline.iter().filter(|track| !track.drum) {
            for row in &track.notes {
                check(stop).map_err(|_| "cancelled")?;
                *result.original.entry(raw_key(row)).or_default() += 1;
            }
        }
        // Fixed distinct-evidence-v1, never select a threshold by truth.
        for track in context.variants.last().ok_or("missing-policy")? {
            if track.drum {
                continue;
            }
            for row in &track.notes {
                check(stop).map_err(|_| "cancelled")?;
                result
                    .candidate
                    .entry(raw_key(row))
                    .and_modify(|v| *v = None)
                    .or_insert(Some(track));
            }
        }
        Ok(result)
    }

    fn label(&self, row: &[f64; 4]) -> Result<&'a Track, &'static str> {
        let key = raw_key(row);
        if self.original.get(&key) != Some(&1) {
            return Err("ambiguous-original-owner");
        }
        self.candidate
            .get(&key)
            .ok_or("unmatched-raw-owner")?
            .ok_or("ambiguous-candidate-owner")
    }
}

fn project(
    baseline: &Stitched,
    contexts: &[ReplayContext],
    trace: &StitchTrace,
    rate: usize,
    lossless: bool,
    stop: &AtomicBool,
) -> Result<(Stitched, usize), &'static str> {
    check(stop).map_err(|_| "cancelled")?;
    if !(8000..=192000).contains(&rate)
        || baseline.notes.is_empty()
        || !(1..=MAX_SECONDS / 16).contains(&contexts.len())
        || baseline.notes.len() > 2 * MAX_NOTES * contexts.len()
    {
        return Err("source-limit-or-empty");
    }
    let owners = trace.owners()?;
    if owners.len() != baseline.notes.len() {
        return Err("lineage-not-bijective");
    }
    if !lossless && !midi_pairing_preserved(baseline, stop)? {
        return Err("baseline-midi-pairing-ambiguity");
    }
    let indexes = contexts
        .iter()
        .map(|context| OwnerIndex::new(context, stop))
        .collect::<Result<Vec<_>, _>>()?;
    let mut candidate = baseline.clone();
    let mut changed = 0;
    for (event, origin) in candidate.notes.iter_mut().zip(owners) {
        check(stop).map_err(|_| "cancelled")?;
        let context = contexts.get(origin.segment).ok_or("invalid-owner")?;
        let track = context
            .baseline
            .as_ref()
            .and_then(|tracks| tracks.get(origin.track))
            .ok_or("invalid-owner")?;
        let row = track.notes.get(origin.row).ok_or("invalid-owner")?;
        let onset = (context.chunk.context.start as f64 / rate as f64 + row[0]).max(0.);
        if event.note.start.to_bits() != onset.to_bits()
            || event.note.pitch != row[2] as u8
            || event.drum != track.drum
            || event.program != if track.drum { 0 } else { track.program }
        {
            return Err("invalid-owner");
        }
        if event.drum {
            continue;
        }
        let label = indexes[origin.segment].label(row)?;
        if label.program > 127 {
            return Err("invalid-instrument");
        }
        if event.program != label.program {
            event.program = label.program;
            event.name = label
                .name
                .as_ref()
                .map(|name| Arc::<str>::from(name.chars().take(160).collect::<String>()));
            changed += 1;
        }
    }
    if !lossless && !midi_pairing_preserved(&candidate, stop)? {
        return Err("candidate-midi-pairing-ambiguity");
    }
    check(stop).map_err(|_| "cancelled")?;
    Ok((candidate, changed))
}

pub(in crate::dettato) fn fixed_lineage(
    baseline: &Stitched,
    contexts: &[ReplayContext],
    trace: &StitchTrace,
    rate: usize,
    lossless: bool,
    stop: &AtomicBool,
) -> Result<LineageResult, String> {
    let result = project(baseline, contexts, trace, rate, lossless, stop).and_then(
        |(song, changed_notes)| {
            let archive = if lossless {
                // The existing writer independently parses its actual SMF
                // and compares the complete interval/program multiset.
                // Never infer the missing pairing from the lossy old SMF.
                let encode = |value: &Stitched, reason| {
                    value
                        .midi_lossless(stop)
                        .map_err(|_| reason)?
                        .map(|midi| midi.transcription)
                        .filter(|bytes| bytes.len() <= 512 * 1024)
                        .ok_or(reason)
                };
                Some((
                    encode(baseline, "lossless-baseline-refused")?,
                    encode(&song, "lossless-candidate-refused")?,
                ))
            } else {
                None
            };
            Ok((song, changed_notes, archive))
        },
    );
    check(stop)?;
    Ok(match result {
        Ok((song, changed_notes, archive)) => LineageResult {
            song: Some(song),
            reason: None,
            changed_notes,
            archive,
        },
        Err(reason) => LineageResult {
            song: None,
            reason: Some(reason),
            changed_notes: 0,
            archive: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dettato::{chunks_at_rate, stitch_at_rate_observed};

    fn track(program: u8, drum: bool, row: [f64; 4]) -> Track {
        Track {
            program,
            drum,
            name: None,
            notes: vec![row],
        }
    }

    fn fixture() -> (Stitched, Vec<ReplayContext>, StitchTrace) {
        let stop = AtomicBool::new(false);
        let rate = 16_000;
        let frames = 17 * rate;
        let mut contexts = Vec::new();
        for (segment, chunk) in chunks_at_rate(frames, rate)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let left = chunk.context.start as f64 / rate as f64;
            let end = if segment == 0 { 16.1 } else { 16.8 };
            let row = [15.9 - left, end - left, 60., 90.];
            let mut baseline = vec![track(40, false, row)];
            if segment == 1 {
                baseline.push(track(0, true, [16.2 - left, 16.3 - left, 36., 77.]));
            }
            contexts.push(ReplayContext {
                chunk,
                variants: std::array::from_fn(|_| {
                    vec![track(if segment == 0 { 42 } else { 40 }, false, row)]
                }),
                baseline: Some(baseline),
            });
        }
        let mut trace = StitchTrace::new();
        let mut pending = contexts.iter();
        let song = stitch_at_rate_observed(
            frames,
            rate,
            &stop,
            |_| {
                Ok(pending
                    .next()
                    .unwrap()
                    .baseline
                    .as_ref()
                    .unwrap()
                    .iter()
                    .map(copy_track)
                    .collect())
            },
            Some(&mut trace),
        )
        .unwrap();
        (song, contexts, trace)
    }

    #[test]
    fn fixed_lineage_keeps_original_continuation_clock_velocity_and_drums() {
        let stop = AtomicBool::new(false);
        let (baseline, contexts, trace) = fixture();
        assert_eq!(baseline.notes.len(), 2);
        assert_eq!(baseline.continuations, 1);
        let result = fixed_lineage(&baseline, &contexts, &trace, 16_000, false, &stop).unwrap();
        assert_eq!(result.changed_notes, 1);
        let candidate = result.song.unwrap();
        assert_eq!(candidate.duration.to_bits(), baseline.duration.to_bits());
        assert_eq!(candidate.continuations, baseline.continuations);
        assert_eq!(candidate.duplicates, baseline.duplicates);
        for (before, after) in baseline.notes.iter().zip(&candidate.notes) {
            assert_eq!(before.note, after.note);
            assert_eq!(before.drum, after.drum);
            if before.drum {
                assert_eq!(before, after);
            } else {
                assert_eq!(after.program, 42);
            }
        }
        assert_eq!(baseline.notes[0].program, 40);
        assert_eq!(baseline.notes[0].note.end.to_bits(), 16.8f64.to_bits());
    }

    #[test]
    fn lossless_lineage_preserves_inverted_same_pitch_releases_without_ordinary_promotion() {
        let stop = AtomicBool::new(false);
        let rate = 16_000;
        let frames = 17 * rate;
        let mut contexts = Vec::new();
        for (segment, chunk) in chunks_at_rate(frames, rate)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let rows = if segment == 0 {
                vec![
                    track(40, false, [1., 3., 60., 90.]),
                    track(40, false, [2., 2.5, 60., 70.]),
                    track(0, true, [2., 2.1, 36., 77.]),
                ]
            } else {
                Vec::new()
            };
            let variants = std::array::from_fn(|_| {
                rows.iter()
                    .map(|row| {
                        let mut row = copy_track(row);
                        if !row.drum {
                            row.program = 42;
                        }
                        row
                    })
                    .collect()
            });
            contexts.push(ReplayContext {
                chunk,
                variants,
                baseline: Some(rows),
            });
        }
        let mut trace = StitchTrace::new();
        let mut pending = contexts.iter();
        let baseline = stitch_at_rate_observed(
            frames,
            rate,
            &stop,
            |_| {
                Ok(pending
                    .next()
                    .unwrap()
                    .baseline
                    .as_ref()
                    .unwrap()
                    .iter()
                    .map(copy_track)
                    .collect())
            },
            Some(&mut trace),
        )
        .unwrap();
        let ordinary = baseline.midi().unwrap().unwrap().transcription;
        let old = fixed_lineage(&baseline, &contexts, &trace, rate, false, &stop).unwrap();
        assert_eq!(old.reason, Some("baseline-midi-pairing-ambiguity"));
        assert!(old.archive.is_none());
        let result = fixed_lineage(&baseline, &contexts, &trace, rate, true, &stop).unwrap();
        assert_eq!(result.changed_notes, 2);
        let candidate = result.song.unwrap();
        let (before, after) = result.archive.unwrap();
        assert_eq!(baseline.notes.len(), 3);
        for (a, b) in baseline.notes.iter().zip(&candidate.notes) {
            assert_eq!(a.note, b.note);
            assert_eq!(a.drum, b.drum);
            if a.drum {
                assert_eq!(a, b);
            }
        }
        assert_eq!(
            before,
            baseline
                .midi_lossless(&stop)
                .unwrap()
                .unwrap()
                .transcription
        );
        assert_eq!(
            after,
            candidate
                .midi_lossless(&stop)
                .unwrap()
                .unwrap()
                .transcription
        );
        assert_ne!(ordinary, before);
        assert_eq!(ordinary, baseline.midi().unwrap().unwrap().transcription);
        let parsed = pianino_midi::parse(&before).unwrap();
        let mut intervals: Vec<_> = parsed
            .notes
            .iter()
            .filter(|n| n.channel != 9)
            .map(|n| (n.start_tick, n.end_tick, n.velocity))
            .collect();
        intervals.sort_unstable();
        assert_eq!(intervals, [(9600, 28800, 90), (19200, 24000, 70)]);
    }

    #[test]
    fn fixed_lineage_refuses_duplicate_or_missing_raw_owner_and_cancel() {
        let stop = AtomicBool::new(false);
        let (baseline, mut contexts, trace) = fixture();
        let slot = super::super::REPLAY_MIN_NOTES.len() - 1;
        let row = contexts[0].variants[slot][0].notes[0];
        contexts[0].variants[slot].push(track(43, false, row));
        let result = fixed_lineage(&baseline, &contexts, &trace, 16_000, false, &stop).unwrap();
        assert!(result.song.is_none());
        assert_eq!(result.reason, Some("ambiguous-candidate-owner"));
        contexts[0].variants[slot].clear();
        let result = fixed_lineage(&baseline, &contexts, &trace, 16_000, false, &stop).unwrap();
        assert!(result.song.is_none());
        assert_eq!(result.reason, Some("unmatched-raw-owner"));
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(fixed_lineage(&baseline, &contexts, &trace, 16_000, false, &stop).is_err());
    }
}
