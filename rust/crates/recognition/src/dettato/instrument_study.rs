//! Explicit, bounded cross-context instrument hypothesis. Never used by the
//! queue or ordinary recognition. Link only uniquely repeated attacks in
//! real overlap; pool learned local label evidence, not program votes.
use super::{
    Chunk, INVALID, Stitched, check,
    grouper_predictions::select,
    instruments::{self, COUNT},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, atomic::AtomicBool},
};

pub(super) const MAX_SECONDS: usize = 128;
pub(super) const MAX_NOTES: usize = 4096;
const ANCHOR_TOLERANCE: f64 = 0.040;
const EDGE_MARGIN: f64 = 0.12;
const LABEL_MARGIN: f64 = 0.025;

pub(super) struct TrackObservation {
    pub program: u8,
    pub log: [f64; COUNT],
    pub notes: Vec<[f64; 4]>,
}

pub(super) struct ContextObservation {
    pub chunk: Chunk,
    pub tracks: Vec<TrackObservation>,
}

pub struct Study {
    pub song: Stitched,
    pub linked_edges: usize,
    pub linked_components: usize,
    pub relabeled_components: usize,
    pub changed_notes: usize,
    pub abstained_components: usize,
    pub collision_rejected: bool,
    pub local_partition_rejected: bool,
}

#[derive(Clone, Copy)]
struct Anchor {
    on: f64,
    off: f64,
    track: usize,
}

type Anchors = BTreeMap<u8, Vec<Anchor>>;
type Identity = (u8, u8, u32);

fn ticks(t: f64) -> u32 {
    (t * 9600.).round_ties_even() as u32
}

fn source_note(chunk: &Chunk, row: &[f64; 4], rate: usize) -> Option<(f64, f64, u8)> {
    let left = chunk.context.start as f64 / rate as f64;
    let right = chunk.context.end as f64 / rate as f64;
    let on = (left + row[0]).max(0.);
    let off = (left + row[1]).min(right);
    (row.iter().all(|x| x.is_finite())
        && row[2].fract() == 0.
        && (0.0..=127.).contains(&row[2])
        && (1.0..=127.).contains(&row[3])
        && on < off
        && ticks(on) < ticks(off))
    .then_some((on, off, row[2] as u8))
}

fn anchors(
    ctx: &ContextObservation,
    base: usize,
    rate: usize,
    from: f64,
    to: f64,
    stop: &AtomicBool,
) -> Result<Anchors, String> {
    let mut out = Anchors::new();
    for (i, track) in ctx.tracks.iter().enumerate() {
        for note in &track.notes {
            check(stop)?;
            if let Some((on, off, pitch)) = source_note(&ctx.chunk, note, rate)
                && on >= from
                && on < to
            {
                out.entry(pitch).or_default().push(Anchor {
                    on,
                    off,
                    track: base + i,
                });
            }
        }
    }
    for rows in out.values_mut() {
        rows.sort_by(|a, b| a.on.total_cmp(&b.on).then(a.track.cmp(&b.track)));
    }
    Ok(out)
}

fn unique(rows: &[Anchor], on: f64) -> Option<Anchor> {
    let first = rows.partition_point(|a| a.on < on - ANCHOR_TOLERANCE);
    let last = rows.partition_point(|a| a.on <= on + ANCHOR_TOLERANCE);
    (last == first + 1).then(|| rows[first])
}

fn links(
    left: &ContextObservation,
    right: &ContextObservation,
    bases: [usize; 2],
    rate: usize,
    stop: &AtomicBool,
) -> Result<Vec<(usize, usize)>, String> {
    let from =
        left.chunk.context.start.max(right.chunk.context.start) as f64 / rate as f64 + EDGE_MARGIN;
    let to = left.chunk.context.end.min(right.chunk.context.end) as f64 / rate as f64 - EDGE_MARGIN;
    if from >= to {
        return Ok(Vec::new());
    }
    let a = anchors(left, bases[0], rate, from, to, stop)?;
    let b = anchors(right, bases[1], rate, from, to, stop)?;
    let mut counts = BTreeMap::<(usize, usize), usize>::new();
    for (pitch, rows) in &a {
        let Some(other) = b.get(pitch) else {
            continue;
        };
        for row in rows {
            check(stop)?;
            let Some(matched) = unique(other, row.on) else {
                continue;
            };
            // Reject even same-track repeated attacks if the inverse
            // correspondence is not unique. Do not use GM as a link key.
            if unique(rows, matched.on)
                .is_some_and(|x| x.on.to_bits() == row.on.to_bits() && x.track == row.track)
                && ((row.off - matched.off).abs() <= 0.15 || row.off >= to && matched.off >= to)
            {
                *counts.entry((row.track, matched.track)).or_default() += 1;
            }
        }
    }
    let mut left_degree = BTreeMap::<usize, usize>::new();
    let mut right_degree = BTreeMap::<usize, usize>::new();
    for &(a, b) in counts.keys() {
        *left_degree.entry(a).or_default() += 1;
        *right_degree.entry(b).or_default() += 1;
    }
    Ok(counts
        .into_iter()
        .filter_map(|((a, b), n)| {
            (n >= 2 && left_degree[&a] == 1 && right_degree[&b] == 1).then_some((a, b))
        })
        .collect())
}

fn owned(ctx: &ContextObservation, track: &TrackObservation, rate: usize) -> Vec<Identity> {
    let start = ctx.chunk.core.start as f64 / rate as f64;
    let end = ctx.chunk.core.end as f64 / rate as f64;
    track
        .notes
        .iter()
        .filter_map(|row| {
            let (on, _, pitch) = source_note(&ctx.chunk, row, rate)?;
            (on >= start && on < end).then_some((track.program, pitch, ticks(on)))
        })
        .collect()
}

fn pooled_label(
    tracks: &[(&TrackObservation, usize)],
    expected_credit: bool,
    stop: &AtomicBool,
) -> Result<Option<usize>, String> {
    let mut mass = [0.; COUNT];
    let mut total = 0.;
    for &(track, count) in tracks {
        check(stop)?;
        if count == 0 {
            continue;
        }
        if !track.log.iter().all(|v| v.is_finite()) {
            return Err(INVALID.into());
        }
        let max = track.log.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let local = track.log.map(|v| (v - max).exp());
        let sum = local.iter().sum::<f64>();
        for (dst, &p) in mass.iter_mut().zip(&local) {
            *dst += count as f64 * (p / sum);
        }
        total += count as f64;
    }
    if total == 0. {
        return Ok(None);
    }
    let log = mass.map(|p| (p / total).max(1e-300).ln());
    let winner = select(&log, expected_credit)?.index;
    let score = |i: usize| {
        if expected_credit {
            mass.iter()
                .enumerate()
                .map(|(j, &p)| p / total * instruments::credit(i, j).unwrap())
                .sum::<f64>()
        } else {
            mass[i] / total
        }
    };
    let other = (0..COUNT)
        .filter(|&i| i != winner)
        .map(score)
        .fold(f64::NEG_INFINITY, f64::max);
    // An experimental abstention rule, not a trained threshold.
    Ok((score(winner) - other >= LABEL_MARGIN).then_some(winner))
}

// Reassigning two formerly separate GM tracks to one channel can make
// otherwise valid overlapping same-pitch MIDI notes ambiguous. Reject
// the entire hypothesis if it would create any such new overlap.
fn collision(song: &Stitched, proposed: &[u8], stop: &AtomicBool) -> Result<bool, String> {
    let mut intervals: Vec<_> = song
        .notes
        .iter()
        .zip(proposed)
        .filter(|(n, _)| !n.drum)
        .map(|(n, &p)| {
            (
                p,
                n.note.pitch,
                ticks(n.note.start),
                ticks(n.note.end),
                n.program,
            )
        })
        .collect();
    intervals.sort_unstable();
    let mut pair = None;
    let mut ends = [0u32; 128];
    for (program, pitch, on, off, original) in intervals {
        check(stop)?;
        if pair != Some((program, pitch)) {
            pair = Some((program, pitch));
            ends.fill(0);
        }
        if ends
            .iter()
            .enumerate()
            .any(|(p, &end)| p != usize::from(original) && end > on)
        {
            return Ok(true);
        }
        ends[usize::from(original)] = ends[usize::from(original)].max(off);
    }
    Ok(false)
}

// Cross-context reconciliation must not merge or split distinct program
// groups inside an already classified ownership interval. This check
// protects even non-overlapping notes and different pitches, which the
// same-pitch MIDI collision test cannot see. It is conservative: local
// classification can itself be wrong, so abstain instead of repairing
// an ambiguous within-context group from cross-context evidence.
fn local_partition_collision(
    song: &Stitched,
    proposed: &[u8],
    stop: &AtomicBool,
) -> Result<bool, String> {
    if song.notes.len() != proposed.len() {
        return Err(INVALID.into());
    }
    let mut forward = BTreeMap::new();
    let mut reverse = BTreeMap::new();
    for (event, &target) in song.notes.iter().zip(proposed) {
        check(stop)?;
        if event.drum {
            continue;
        }
        let segment = (event.note.start / 16.).floor() as usize;
        if forward
            .insert((segment, event.program), target)
            .is_some_and(|old| old != target)
            || reverse
                .insert((segment, target), event.program)
                .is_some_and(|old| old != event.program)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn reconcile(
    song: &Stitched,
    contexts: &[ContextObservation],
    rate: usize,
    expected_credit: bool,
    stop: &AtomicBool,
) -> Result<Study, String> {
    check(stop)?;
    if !(8000..=192000).contains(&rate)
        || !(1..=MAX_SECONDS / 16).contains(&contexts.len())
        || song.notes.len() > MAX_NOTES * contexts.len()
    {
        return Err(INVALID.into());
    }
    let mut bases = Vec::with_capacity(contexts.len());
    let mut views = Vec::new();
    let mut owned_notes = Vec::new();
    let mut owners = BTreeMap::<Identity, usize>::new();
    for ctx in contexts {
        check(stop)?;
        bases.push(views.len());
        if ctx.tracks.len() > MAX_NOTES
            || ctx.tracks.iter().map(|t| t.notes.len()).sum::<usize>() > MAX_NOTES
        {
            return Err(INVALID.into());
        }
        for track in &ctx.tracks {
            check(stop)?;
            if track.program > 127 || !track.log.iter().all(|v| v.is_finite()) {
                return Err(INVALID.into());
            }
            let keys = owned(ctx, track, rate);
            for &key in &keys {
                *owners.entry(key).or_default() += 1;
            }
            owned_notes.push(keys);
            views.push(track);
        }
    }
    let mut parent: Vec<_> = (0..views.len()).collect();
    let mut linked_edges = 0;
    for i in 1..contexts.len() {
        for (a, b) in links(
            &contexts[i - 1],
            &contexts[i],
            [bases[i - 1], bases[i]],
            rate,
            stop,
        )? {
            parent[b] = parent[a];
            linked_edges += 1;
        }
    }
    let mut components = BTreeMap::<usize, Vec<usize>>::new();
    for (i, &root) in parent.iter().enumerate() {
        components.entry(root).or_default().push(i);
    }
    let mut index = BTreeMap::<Identity, Option<usize>>::new();
    for (i, event) in song.notes.iter().enumerate() {
        check(stop)?;
        if !event.drum {
            let key = (event.program, event.note.pitch, ticks(event.note.start));
            index
                .entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some(i));
        }
    }
    let mut target: Vec<_> = song.notes.iter().map(|n| n.program).collect();
    let mut names = BTreeMap::<u8, Arc<str>>::new();
    let mut result = Study {
        song: song.clone(),
        linked_edges,
        linked_components: 0,
        relabeled_components: 0,
        changed_notes: 0,
        abstained_components: 0,
        collision_rejected: false,
        local_partition_rejected: false,
    };
    for group in components.values().filter(|g| g.len() >= 2) {
        check(stop)?;
        result.linked_components += 1;
        if group
            .iter()
            .all(|&i| views[i].program == views[group[0]].program)
        {
            continue;
        }
        let mut ids = BTreeSet::new();
        let mut votes = Vec::new();
        let mut valid = true;
        for &i in group {
            let keys = &owned_notes[i];
            for key in keys {
                if owners.get(key) != Some(&1) {
                    valid = false;
                    break;
                }
                if let Some(Some(j)) = index.get(key) {
                    valid &= ids.insert(*j);
                } else {
                    valid = false;
                }
            }
            votes.push((views[i], keys.len()));
        }
        if !valid || votes.iter().filter(|(_, n)| *n > 0).count() < 2 {
            result.abstained_components += 1;
            continue;
        }
        let Some(label) = pooled_label(&votes, expected_credit, stop)? else {
            result.abstained_components += 1;
            continue;
        };
        let (name, program, _) = instruments::TABLE[label];
        let mut changed = 0;
        for i in ids {
            if target[i] != program {
                target[i] = program;
                changed += 1;
            }
        }
        if changed > 0 {
            names.insert(program, Arc::from(name));
            result.relabeled_components += 1;
            result.changed_notes += changed;
        }
    }
    if result.changed_notes > 0 && collision(song, &target, stop)? {
        result.collision_rejected = true;
        result.changed_notes = 0;
        result.relabeled_components = 0;
        return Ok(result);
    }
    if result.changed_notes > 0 && local_partition_collision(song, &target, stop)? {
        result.local_partition_rejected = true;
        result.changed_notes = 0;
        result.relabeled_components = 0;
        return Ok(result);
    }
    for (event, program) in result.song.notes.iter_mut().zip(target) {
        check(stop)?;
        if event.program != program {
            event.program = program;
            event.name = names.get(&program).cloned();
        }
    }
    if result.changed_notes > 0 {
        result.song.notes.sort_by(|a, b| {
            a.note
                .start
                .total_cmp(&b.note.start)
                .then(a.program.cmp(&b.program))
                .then(a.note.pitch.cmp(&b.note.pitch))
                .then(a.note.end.total_cmp(&b.note.end))
        });
    }
    check(stop)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Note, dettato::Event};

    fn track(program: u8, notes: &[[f64; 4]], best: usize) -> TrackObservation {
        let mut log = [-20.; COUNT];
        log[best] = 0.;
        TrackObservation {
            program,
            log,
            notes: notes.to_vec(),
        }
    }

    fn event(on: f64, off: f64, pitch: u8, program: u8, drum: bool) -> Event {
        Event {
            note: Note {
                start: on,
                end: off,
                pitch,
                velocity: 90,
            },
            program,
            drum,
            name: None,
        }
    }

    fn fixture() -> (Stitched, Vec<ContextObservation>) {
        let rate = 16000;
        let contexts = vec![
            ContextObservation {
                chunk: Chunk {
                    core: 0..16 * rate,
                    context: 0..20 * rate,
                },
                tracks: vec![track(
                    71,
                    &[
                        [7., 7.4, 60., 90.],
                        [15., 15.5, 62., 90.],
                        [16.5, 17., 64., 90.],
                    ],
                    47,
                )],
            },
            ContextObservation {
                chunk: Chunk {
                    core: 16 * rate..32 * rate,
                    context: 12 * rate..32 * rate,
                },
                tracks: vec![track(
                    68,
                    &[
                        [3., 3.5, 62., 90.],
                        [4.5, 5., 64., 90.],
                        [11., 11.5, 65., 90.],
                        [15., 15.5, 67., 90.],
                    ],
                    47,
                )],
            },
        ];
        let song = Stitched {
            notes: vec![
                event(7., 7.4, 60, 71, false),
                event(15., 15.5, 62, 71, false),
                event(16.5, 17., 64, 68, false),
                event(23., 23.5, 65, 68, false),
                event(27., 27.5, 67, 68, false),
                event(28., 28.1, 36, 0, true),
            ],
            duration: 32.,
            duplicates: 0,
            continuations: 0,
        };
        (song, contexts)
    }

    #[test]
    fn linked_tracks_use_model_evidence_and_preserve_musical_events() {
        let stop = AtomicBool::new(false);
        let (song, contexts) = fixture();
        let study = reconcile(&song, &contexts, 16000, false, &stop).unwrap();
        assert_eq!(study.linked_edges, 1);
        assert_eq!(study.changed_notes, 2);
        assert_eq!(study.relabeled_components, 1);
        assert!(study.song.notes[..5].iter().all(|n| n.program == 68));
        for (a, b) in song.notes.iter().zip(&study.song.notes) {
            assert_eq!(a.note, b.note);
            assert_eq!(a.drum, b.drum);
        }
        assert_eq!(study.song.notes[5], song.notes[5]);
    }

    #[test]
    fn local_partition_guard_preserves_nonoverlapping_groups_and_allows_cross_core_links() {
        let stop = AtomicBool::new(false);
        let (mut song, contexts) = fixture();
        // An independent program in the first core, different pitch and
        // time from the linked notes: no old same-pitch collision.
        song.notes.push(event(10., 10.4, 50, 68, false));
        let study = reconcile(&song, &contexts, 16000, false, &stop).unwrap();
        assert!(study.local_partition_rejected);
        assert!(!study.collision_rejected);
        assert_eq!(study.changed_notes, 0);
        assert_eq!(study.song.notes, song.notes);

        let (song, _) = fixture();
        let original: Vec<_> = song.notes.iter().map(|n| n.program).collect();
        assert!(!local_partition_collision(&song, &original, &stop).unwrap());
        let mut proposed = original.clone();
        proposed[0] = 68;
        assert!(local_partition_collision(&song, &proposed, &stop).unwrap());
        proposed[1] = 68;
        assert!(!local_partition_collision(&song, &proposed, &stop).unwrap());
        assert!(local_partition_collision(&song, &proposed[..1], &stop).is_err());
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(local_partition_collision(&song, &proposed, &stop).is_err());
    }

    #[test]
    fn ambiguous_anchor_and_new_unison_collision_abstain() {
        let stop = AtomicBool::new(false);
        let (song, mut contexts) = fixture();
        contexts[1]
            .tracks
            .push(track(0, &[[3.01, 3.5, 62., 90.]], 0));
        let study = reconcile(&song, &contexts, 16000, false, &stop).unwrap();
        assert_eq!(study.linked_edges, 0);
        assert_eq!(study.song.notes, song.notes);
        let (mut song, contexts) = fixture();
        song.notes.push(event(7.1, 7.3, 60, 68, false));
        let study = reconcile(&song, &contexts, 16000, false, &stop).unwrap();
        assert!(study.collision_rejected);
        assert_eq!(study.song.notes, song.notes);
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(reconcile(&song, &contexts, 16000, false, &stop).is_err());
    }
}
