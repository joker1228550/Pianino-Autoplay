//! Explicit, bounded cross-context instrument hypothesis. Never used by the
//! queue or ordinary recognition. Link only uniquely repeated attacks in
//! real overlap; pool learned local label evidence, not program votes.
use super::{
    Chunk, INVALID, Stitched, Track, check,
    grouper::Row,
    grouper_predictions::{SongPredictions, select},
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

// Read-only receipts for an explicitly requested same-context reference.
// Ordinary inference never calls these helpers or hashes model inputs.
pub(super) fn context_trace_enabled() -> bool {
    std::env::var("PIANINO_DETTATO_CONTEXT_TRACE").as_deref() == Ok("1")
}

fn trace_sha(bytes: Vec<u8>) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in pianino_midi::project_file::sha256(&bytes) {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

pub(super) fn trace_source_context(
    chunk: &Chunk,
    pcm: &[f32],
    rate: u32,
    stop: &AtomicBool,
) -> Result<(), String> {
    if !context_trace_enabled() {
        return Ok(());
    }
    check(stop)?;
    if pcm.len() != chunk.context.len() || pcm.iter().any(|x| !x.is_finite()) {
        return Err(INVALID.into());
    }
    let sha = trace_sha(pcm.iter().flat_map(|x| x.to_le_bytes()).collect());
    check(stop)?;
    eprintln!(
        r#"{{"instrument_context_input":"source-pcm-f32le-v1","rate":{rate},"core":[{},{}],"context":[{},{}],"frames":{},"pcm_sha256":"{sha}"}}"#,
        chunk.core.start,
        chunk.core.end,
        chunk.context.start,
        chunk.context.end,
        pcm.len()
    );
    Ok(())
}

pub(super) fn trace_decoder_context(
    rows: &[Row],
    pred: &SongPredictions,
    ratio: f64,
    members: &[Vec<usize>],
    stop: &AtomicBool,
) -> Result<(), String> {
    check(stop)?;
    if rows.is_empty()
        || rows.len() > MAX_NOTES
        || pred.probabilities.len() != rows.len()
        || !ratio.is_finite()
        || ratio <= 0.
        || rows.iter().any(|r| r.meta.iter().any(|x| !x.is_finite()))
    {
        return Err(INVALID.into());
    }
    let (hidden_width, embedding_width) = pred.dimensions();
    let notes_sha = trace_sha(
        rows.iter()
            .flat_map(|r| r.meta[..4].iter().flat_map(|x| x.to_le_bytes()))
            .collect(),
    );
    let meta_sha = trace_sha(
        rows.iter()
            .flat_map(|r| r.meta.iter().flat_map(|x| x.to_le_bytes()))
            .collect(),
    );
    let probs_sha = trace_sha(
        pred.probabilities
            .iter()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .collect(),
    );
    let embeddings_sha = trace_sha(
        pred.embeddings
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect(),
    );
    let hidden_sha = trace_sha(pred.hidden.iter().flat_map(|x| x.to_le_bytes()).collect());
    let notes = rows
        .iter()
        .map(|r| format!("[{},{},{},{}]", r.meta[0], r.meta[1], r.meta[2], r.meta[3]))
        .collect::<Vec<_>>()
        .join(",");
    let groups = members
        .iter()
        .map(|ids| {
            format!(
                "[{}]",
                ids.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    check(stop)?;
    eprintln!(
        r#"{{"instrument_context_decode":"grouper-pre-writer-v1","rows":{},"ratio":{ratio},"notes":[{notes}],"notes_sha256":"{notes_sha}","meta_sha256":"{meta_sha}","probs_sha256":"{probs_sha}","embeddings_sha256":"{embeddings_sha}","hidden_sha256":"{hidden_sha}","dimensions":[{COUNT},{hidden_width},{embedding_width}],"pre_merge_members":[{groups}]}}"#,
        rows.len()
    );
    Ok(())
}

pub(super) struct TrackObservation {
    pub program: u8,
    pub log: [f64; COUNT],
    pub notes: Vec<[f64; 4]>,
}

pub(super) struct ContextObservation {
    pub chunk: Chunk,
    pub tracks: Vec<TrackObservation>,
}

pub const REPLAY_MIN_NOTES: [usize; 5] = [1, 8, 16, 24, 30];

pub struct ReplayResult {
    pub min_notes: usize,
    pub song: Stitched,
}

pub(super) struct FragmentObservation {
    pub tracks: Vec<TrackObservation>,
    pub replay: Option<[Vec<Track>; REPLAY_MIN_NOTES.len()]>,
}

impl FragmentObservation {
    pub(super) fn new(replay: bool) -> Self {
        Self {
            tracks: Vec::new(),
            replay: replay.then(|| std::array::from_fn(|_| Vec::new())),
        }
    }
}

pub(super) struct ReplayContext {
    chunk: Chunk,
    variants: [Vec<Track>; REPLAY_MIN_NOTES.len()],
}

pub(super) struct StudyCapture {
    pub contexts: Vec<ContextObservation>,
    pub replay: Option<Vec<ReplayContext>>,
}

impl StudyCapture {
    pub(super) fn new(replay: bool) -> Self {
        Self {
            contexts: Vec::new(),
            replay: replay.then(Vec::new),
        }
    }

    /// Save only decoded notes, never the expensive model tensors. Each
    /// alternative receives the very same percussion tracks as baseline.
    pub(super) fn record(
        &mut self,
        chunk: &Chunk,
        observation: FragmentObservation,
        baseline: &[Track],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        let geometry = || Chunk {
            core: chunk.core.clone(),
            context: chunk.context.clone(),
        };
        match (&mut self.replay, observation.replay) {
            (Some(contexts), Some(mut variants)) => {
                let drums: Vec<_> = baseline.iter().filter(|t| t.drum).collect();
                let drum_notes = drums.iter().map(|t| t.notes.len()).sum::<usize>();
                if drum_notes > MAX_NOTES {
                    return Err("Превышен лимит ударных диагностики".into());
                }
                for tracks in &mut variants {
                    check(stop)?;
                    if tracks.iter().any(|t| t.drum)
                        || tracks.iter().map(|t| t.notes.len()).sum::<usize>() > MAX_NOTES
                    {
                        return Err(INVALID.into());
                    }
                    for track in &drums {
                        check(stop)?;
                        tracks.push(Track {
                            program: track.program,
                            drum: true,
                            name: track.name.clone(),
                            notes: track.notes.clone(),
                        });
                    }
                }
                contexts.push(ReplayContext {
                    chunk: geometry(),
                    variants,
                });
            }
            (None, None) => {}
            _ => return Err(INVALID.into()),
        }
        self.contexts.push(ContextObservation {
            chunk: geometry(),
            tracks: observation.tracks,
        });
        Ok(())
    }
}

/// Reuse the ordinary integer-clock stitcher separately for each policy.
/// No variant can publish its partial song or modify the baseline.
pub(super) fn stitch_replays(
    samples: usize,
    rate: usize,
    mut contexts: Vec<ReplayContext>,
    stop: &AtomicBool,
) -> Result<Vec<ReplayResult>, String> {
    check(stop)?;
    if samples > MAX_SECONDS.saturating_mul(rate)
        || !(1..=MAX_SECONDS / 16).contains(&contexts.len())
    {
        return Err(INVALID.into());
    }
    let mut result = Vec::with_capacity(REPLAY_MIN_NOTES.len());
    for (slot, min_notes) in REPLAY_MIN_NOTES.into_iter().enumerate() {
        let mut pending = contexts.iter_mut();
        let song = super::stitch_at_rate(samples, rate, stop, |chunk| {
            let item = pending.next().ok_or(INVALID)?;
            if item.chunk.core != chunk.core || item.chunk.context != chunk.context {
                return Err(INVALID.into());
            }
            Ok(std::mem::take(&mut item.variants[slot]))
        })?;
        if pending.next().is_some() {
            return Err(INVALID.into());
        }
        result.push(ReplayResult { min_notes, song });
    }
    Ok(result)
}

/// A relabelling experiment cannot create, delete or retime a baseline
/// attack. Match only exact unique onset/pitch/velocity identities; a
/// candidate may propose a different release, but never publishes it.
pub(super) fn freeze_replay_labels(
    baseline: &Stitched,
    proposed: &Stitched,
    stop: &AtomicBool,
) -> Result<Stitched, &'static str> {
    type Attack = (u64, u8, u8);
    let checked = || check(stop).map_err(|_| "cancelled");
    checked()?;
    if baseline.duration.to_bits() != proposed.duration.to_bits()
        || baseline.notes.len() != proposed.notes.len()
        || baseline.notes.len() > MAX_NOTES * (MAX_SECONDS / 16)
    {
        return Err("different-event-count-or-clock");
    }
    let key = |n: &super::Event| (n.note.start.to_bits(), n.note.pitch, n.note.velocity);
    let mut labels = BTreeMap::<Attack, &super::Event>::new();
    for event in proposed.notes.iter().filter(|n| !n.drum) {
        checked()?;
        if labels.insert(key(event), event).is_some() {
            return Err("ambiguous-proposed-attack");
        }
    }
    let mut result = baseline.clone();
    let mut changed = 0usize;
    let mut restored = 0usize;
    for event in result.notes.iter_mut().filter(|n| !n.drum) {
        checked()?;
        let source = labels
            .remove(&key(event))
            .ok_or("missing-or-ambiguous-attack")?;
        changed += usize::from(event.program != source.program);
        restored += usize::from(event.note.end.to_bits() != source.note.end.to_bits());
        event.program = source.program;
        event.name.clone_from(&source.name);
    }
    if !labels.is_empty()
        || !baseline
            .notes
            .iter()
            .filter(|n| n.drum)
            .eq(proposed.notes.iter().filter(|n| n.drum))
    {
        return Err("unmatched-attack-or-drums");
    }

    // Read the actual ordinary transcription bytes, including FIFO note
    // pairing; a new program assignment can otherwise change decoded ends.
    // This readback is restricted to the bounded experiment.
    let identity = |song: &Stitched| -> Result<_, &'static str> {
        checked()?;
        let midi = song
            .midi()
            .map_err(|_| "midi-write-refused")?
            .ok_or("no-result")?;
        let decoded = pianino_midi::parse(&midi.transcription).map_err(|_| "midi-read-refused")?;
        let mut rows = Vec::with_capacity(decoded.notes.len());
        for note in decoded.notes {
            checked()?;
            rows.push((
                note.channel == 9,
                note.pitch,
                note.start_tick,
                note.end_tick,
                note.velocity,
            ));
        }
        rows.sort_unstable();
        Ok((decoded.ppq, decoded.duration_ticks, rows))
    };
    if identity(baseline)? != identity(&result)? {
        return Err("serialized-interval-change");
    }
    checked()?;
    eprintln!(
        r#"{{"frozen_program_projection":"v1","accepted":true,"reason":null,"changed":{changed},"restored_releases":{restored}}}"#
    );
    Ok(result)
}

pub struct Study {
    pub partition_replay: Vec<ReplayResult>,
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
        partition_replay: Vec::new(),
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

    fn replay_track(program: u8, drum: bool, notes: Vec<[f64; 4]>) -> Track {
        Track {
            program,
            drum,
            name: None,
            notes,
        }
    }

    #[test]
    fn frozen_replay_changes_only_unambiguous_programs_and_refuses_wire_drift() {
        let stop = AtomicBool::new(false);
        let event = |program, on, off, pitch, velocity| Event {
            note: Note {
                start: on,
                end: off,
                pitch,
                velocity,
            },
            program,
            drum: false,
            name: None,
        };
        let song = |notes| Stitched {
            notes,
            duration: 4.,
            duplicates: 0,
            continuations: 0,
        };
        let baseline = song(vec![
            event(40, 0.1, 0.5, 60, 70),
            event(42, 1.0, 1.4, 64, 90),
        ]);
        let candidate = song(vec![
            event(41, 0.1, 0.8, 60, 70),
            event(42, 1.0, 1.4, 64, 90),
        ]);
        let result = freeze_replay_labels(&baseline, &candidate, &stop).unwrap();
        assert_eq!(result.notes[0].program, 41);
        assert_eq!(result.notes[0].note, baseline.notes[0].note);
        assert_eq!(result.notes[1], baseline.notes[1]);
        let missing = song(vec![event(41, 0.1, 0.8, 60, 70)]);
        assert!(freeze_replay_labels(&baseline, &missing, &stop).is_err());
        let ambiguous = song(vec![candidate.notes[0].clone(), candidate.notes[0].clone()]);
        assert!(freeze_replay_labels(&baseline, &ambiguous, &stop).is_err());

        let baseline = song(vec![
            event(40, 0.1, 2., 60, 70),
            event(42, 1.0, 1.4, 60, 90),
        ]);
        let candidate = song(vec![
            event(41, 0.1, 2., 60, 70),
            event(41, 1.0, 1.4, 60, 90),
        ]);
        assert_eq!(
            freeze_replay_labels(&baseline, &candidate, &stop).unwrap_err(),
            "serialized-interval-change"
        );
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(freeze_replay_labels(&baseline, &candidate, &stop).is_err());
    }

    #[test]
    fn replay_stitches_each_policy_with_identical_drum_contexts() {
        let stop = AtomicBool::new(false);
        let rate = 16_000;
        let frames = 33 * rate;
        let geometry = super::super::chunks_at_rate(frames, rate).unwrap();
        let mut capture = StudyCapture::new(true);
        let mut expected_drums = Vec::new();
        for chunk in &geometry {
            let offset = (chunk.core.start - chunk.context.start) as f64 / rate as f64;
            let mut observation = FragmentObservation::new(true);
            for (slot, tracks) in observation.replay.as_mut().unwrap().iter_mut().enumerate() {
                // Distinct learned-label stand-ins; the production sweep
                // obtains these rows only by calling the real decoder.
                tracks.push(replay_track(
                    40 + slot as u8,
                    false,
                    vec![[offset + 0.2, offset + 0.5, 60., 90.]],
                ));
            }
            let hit = [offset + 0.3, offset + 0.4, 36., 77.];
            expected_drums.push(replay_track(0, true, vec![hit]));
            capture
                .record(
                    chunk,
                    observation,
                    &[replay_track(0, true, vec![hit])],
                    &stop,
                )
                .unwrap();
        }
        let mut drums = expected_drums.into_iter();
        let expected = super::super::stitch_at_rate(frames, rate, &stop, |_| {
            Ok(vec![drums.next().ok_or(INVALID)?])
        })
        .unwrap();
        let result = stitch_replays(frames, rate, capture.replay.unwrap(), &stop).unwrap();
        assert_eq!(
            result.iter().map(|r| r.min_notes).collect::<Vec<_>>(),
            REPLAY_MIN_NOTES
        );
        for (slot, variant) in result.iter().enumerate() {
            assert_eq!(variant.song.duration, 33.);
            let drums: Vec<_> = variant
                .song
                .notes
                .iter()
                .filter(|n| n.drum)
                .cloned()
                .collect();
            assert_eq!(drums, expected.notes);
            let pitched: Vec<_> = variant.song.notes.iter().filter(|n| !n.drum).collect();
            assert_eq!(pitched.len(), 3);
            assert!(pitched.iter().all(|n| n.program == 40 + slot as u8));
        }
    }

    #[test]
    fn replay_accepts_empty_pitched_context_and_rejects_missing_geometry() {
        let stop = AtomicBool::new(false);
        let rate = 16_000;
        let frames = 17 * rate;
        let geometry = super::super::chunks_at_rate(frames, rate).unwrap();
        let mut capture = StudyCapture::new(true);
        capture
            .record(&geometry[0], FragmentObservation::new(true), &[], &stop)
            .unwrap();
        assert!(stitch_replays(frames, rate, capture.replay.unwrap(), &stop).is_err());
        let mut capture = StudyCapture::new(true);
        for chunk in &geometry {
            capture
                .record(chunk, FragmentObservation::new(true), &[], &stop)
                .unwrap();
        }
        assert!(
            stitch_replays(frames, rate, capture.replay.unwrap(), &stop)
                .unwrap()
                .iter()
                .all(|r| r.song.notes.is_empty())
        );
        let mut capture = StudyCapture::new(false);
        assert!(
            capture
                .record(&geometry[0], FragmentObservation::new(true), &[], &stop)
                .is_err()
        );
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(
            capture
                .record(&geometry[0], FragmentObservation::new(false), &[], &stop)
                .is_err()
        );
    }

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
