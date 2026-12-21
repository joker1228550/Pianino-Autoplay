//! Dettato 2.0.1 intermediate stages. Inputs are explicitly separated:
//! source PCM time (44.1 kHz), retuned pitched audio (16 kHz), probability
//! maps, and grouped tracks. There is no network inference in this module.
//! Windowing/decoding adapted from KobiMusic 097b0bd, Apache-2.0.
//! Changes: bounded Rust CPU operations with cancellation, using the
//! segment ownership rules from Pianino Studio 3.18.7 dettato_worker.py.
use crate::{Note, check, writer};
use std::{
    collections::BTreeMap,
    ops::Range,
    sync::{Arc, atomic::AtomicBool},
};

pub mod acoustic;
pub mod assets;
pub mod checkpoint;
pub mod context_labels;
pub mod diagnostics;
pub mod drum_features;
pub mod drum_model;
pub mod drums;
pub mod engine;
pub mod evidence;
pub mod frontend;
pub mod grouper;
pub mod grouper_audio;
mod grouper_cluster;
pub mod grouper_decode;
mod grouper_lane;
pub mod grouper_model;
pub mod grouper_predictions;
mod half;
pub mod instrument_scope;
pub mod instrument_study;
pub mod instruments;
pub mod lane;
pub mod network;
mod nn;
mod packed;
mod parallel;
pub mod pitched;
pub mod repair;
mod repair_decode;
mod repair_features;
pub mod repair_model;
pub mod resample;
pub mod sequence;
mod spectral;
pub mod taps;
pub mod tensors;
pub mod transcriber;
pub mod tuning;
mod tuning_math;

/// Maximum independent CPU workers for this process (small ops stay serial).
pub fn cpu_worker_cap() -> usize {
    parallel::worker_cap()
}

/// A JOB-4 request may lower the existing bounded worker ceiling. It cannot
/// change graph arithmetic or raise the native maximum. Historical callers
/// retain the previous process default. The override is scoped to this task.
pub fn with_cpu_limit<T>(limit: u8, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    parallel::limited(usize::from(limit), work)
}

/// Independent time-major recurrent lanes per worker.
pub fn cpu_gru_batch() -> usize {
    sequence::gru_batch()
}

/// Bounded exact interior convolution panels are enabled for eligible shapes.
pub fn cpu_conv_panel() -> bool {
    nn::conv_panel_enabled()
}

/// Bounded attention scratch and independent query tiles are enabled.
pub fn cpu_attention_panel() -> bool {
    sequence::attention_panel()
}

/// Exact fused lane panels reuse the original residual allocation.
pub fn cpu_lane_fused() -> bool {
    lane::fused_panels()
}

/// Opt-in pitch-route planning, off by default.
pub fn cpu_lane_plan() -> bool {
    lane::pitch_plan_enabled()
}

/// Effective fused projection panel width.
pub fn cpu_lane_panel() -> usize {
    lane::projection_panel()
}

/// Immediate release of superseded stem convolution allocations.
pub fn cpu_grid_release() -> bool {
    lane::release_stem_grids()
}

/// One reusable prefix for the grouper's raw spectral moments.
pub fn cpu_profile_stream() -> bool {
    grouper_audio::stream_profiles()
}

/// Bounded parallel preparation for condensed clustering matrices of 512+ rows.
pub fn cpu_cluster_parallel() -> bool {
    grouper_cluster::parallel_distances()
}

/// Bounded independent repair attention and feed-forward rows for 128+ tokens.
pub fn cpu_repair_parallel() -> bool {
    repair_model::parallel_rows()
}

/// Exact bounded note-token panels for the grouper.
pub fn cpu_note_panel() -> bool {
    sequence::note_panel()
}

/// Fused, bounded, exact hidden-tap accumulation.
pub fn cpu_tap_fused() -> bool {
    taps::fused_taps()
}

/// Save the stem tap before reusing its owned grid.
pub fn cpu_stem_stream() -> bool {
    network::stream_stem()
}

/// CPU dispatch receipt: measured medians are the sum of the two
/// representative dense shapes, three executions per paired trial.
#[derive(Clone, Copy, Debug)]
pub struct CpuKernelReceipt {
    pub name: &'static str,
    pub mode: &'static str,
    pub wide_median_ns: Option<u128>,
    pub split_median_ns: Option<u128>,
}

pub fn cpu_kernel_receipt() -> CpuKernelReceipt {
    packed::receipt()
}

pub const RATE: usize = 44_100;
#[cfg(test)]
const OWNED: usize = 16 * RATE;
#[cfg(test)]
const CONTEXT: usize = 4 * RATE;
const LIMIT: usize = 200_000;
const INVALID: &str = "Некорректные данные Dettato";

/// All bounds are in the selected fragment, in real samples, end exclusive.
#[derive(Debug, PartialEq)]
pub struct Chunk {
    pub core: Range<usize>,
    pub context: Range<usize>,
}

pub fn chunks(samples: usize) -> Result<Vec<Chunk>, String> {
    chunks_at_rate(samples, RATE)
}

/// Keep ownership on the actual source sample clock, including rates
/// which do not divide 44.1 kHz. Do not resample a complete file first.
pub fn chunks_at_rate(samples: usize, rate: usize) -> Result<Vec<Chunk>, String> {
    if !(8000..=192_000).contains(&rate) || !(1..=1800 * rate).contains(&samples) {
        return Err("Нужна непустая запись длительностью до 30 минут".into());
    }
    let owned = 16 * rate;
    let context = 4 * rate;
    Ok((0..samples)
        .step_by(owned)
        .map(|start| {
            let end = (start + owned).min(samples);
            Chunk {
                core: start..end,
                context: start.saturating_sub(context)..(end + context).min(samples),
            }
        })
        .collect())
}

/// Explicit experiment: one source-wide context without increasing the
/// maximum size of any ordinary 24-second context. No checkpoint reuse.
pub fn whole_context_at_rate(samples: usize, rate: usize) -> Result<Vec<Chunk>, String> {
    if !(8000..=192_000).contains(&rate) || !(1..=24 * rate).contains(&samples) {
        return Err("Исследование Dettato принимает запись до 24 секунд".into());
    }
    Ok(vec![Chunk {
        core: 0..samples,
        context: 0..samples,
    }])
}

/// The rate is that of the original recording, before any conversion.
pub fn drum_warning(source_rate: Option<u32>) -> Option<&'static str> {
    match source_rate {
        None => Some("Ударные пропущены. Исходная частота звука неизвестна."),
        Some(0..40_000) => Some("Ударные пропущены. Исходная частота звука ниже 40 кГц."),
        _ => None,
    }
}

/// Raw grouped output from one chunk. Times are local to its context.
/// Rows are onset seconds, release seconds, MIDI pitch and velocity (1..127).
pub struct Track {
    pub program: u8,
    pub drum: bool,
    pub name: Option<String>,
    pub notes: Vec<[f64; 4]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub note: Note,
    pub program: u8,
    pub drum: bool,
    pub name: Option<Arc<str>>,
}

#[derive(Clone, Debug)]
pub struct Stitched {
    pub notes: Vec<Event>,
    pub duration: f64,
    pub duplicates: usize,
    pub continuations: usize,
}

impl Stitched {
    /// As in the worker, no notes means no MIDI file.
    pub fn midi(&self) -> Result<Option<writer::Dettato>, String> {
        if self.notes.is_empty() {
            return Ok(None);
        }
        let rows = self
            .notes
            .iter()
            .map(|row| writer::InstrumentNote {
                note: row.note,
                program: row.program,
                drum: row.drum,
                name: row.name.as_deref(),
            })
            .collect::<Vec<_>>();
        writer::dettato(&rows, self.duration).map(Some)
    }

    /// Explicit source-interval-preserving archive; ordinary MIDI stays v1.
    pub fn midi_lossless(&self, stop: &AtomicBool) -> Result<Option<writer::Dettato>, String> {
        check(stop)?;
        if self.notes.is_empty() {
            return Ok(None);
        }
        let rows = self
            .notes
            .iter()
            .map(|row| writer::InstrumentNote {
                note: row.note,
                program: row.program,
                drum: row.drum,
                name: row.name.as_deref(),
            })
            .collect::<Vec<_>>();
        writer::dettato_lossless(&rows, self.duration, stop).map(Some)
    }
}

fn tick(t: f64) -> f64 {
    (t * f64::from(writer::TICKS_PER_SECOND)).round_ties_even()
}

type Key = (u8, bool, u8);

/// Consume one chunk of post-grouping results at a time. The callback may
/// supply restored tracks. A failed or cancelled chunk yields no partial song.
pub fn stitch(
    samples: usize,
    cancel: &AtomicBool,
    tracks: impl FnMut(&Chunk) -> Result<Vec<Track>, String>,
) -> Result<Stitched, String> {
    stitch_at_rate(samples, RATE, cancel, tracks)
}

pub fn stitch_at_rate(
    samples: usize,
    rate: usize,
    cancel: &AtomicBool,
    tracks: impl FnMut(&Chunk) -> Result<Vec<Track>, String>,
) -> Result<Stitched, String> {
    stitch_at_rate_observed(samples, rate, cancel, tracks, None)
}

fn event_order(a: &Event, b: &Event) -> std::cmp::Ordering {
    a.note
        .start
        .total_cmp(&b.note.start)
        .then(a.program.cmp(&b.program))
        .then(a.note.pitch.cmp(&b.note.pitch))
        .then(a.note.end.total_cmp(&b.note.end))
}

fn stitch_at_rate_observed(
    samples: usize,
    rate: usize,
    cancel: &AtomicBool,
    tracks: impl FnMut(&Chunk) -> Result<Vec<Track>, String>,
    trace: Option<&mut instrument_scope::StitchTrace>,
) -> Result<Stitched, String> {
    check(cancel)?;
    stitch_planned(
        samples,
        rate,
        chunks_at_rate(samples, rate)?,
        cancel,
        tracks,
        trace,
    )
}

fn stitch_planned(
    samples: usize,
    rate: usize,
    chunks: Vec<Chunk>,
    cancel: &AtomicBool,
    mut tracks: impl FnMut(&Chunk) -> Result<Vec<Track>, String>,
    mut trace: Option<&mut instrument_scope::StitchTrace>,
) -> Result<Stitched, String> {
    check(cancel)?;
    let time = |s: usize| s as f64 / rate as f64;
    let mut song = Stitched {
        notes: Vec::new(),
        duration: time(samples),
        duplicates: 0,
        continuations: 0,
    };
    let mut previous: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
    for (segment, chunk) in chunks.into_iter().enumerate() {
        check(cancel)?;
        let start = time(chunk.core.start);
        let end = time(chunk.core.end);
        let left = time(chunk.context.start);
        let right = time(chunk.context.end);
        let first = song.notes.len();
        // Only older chunks can own matching attacks. Do not collapse
        // simultaneous notes from the current chunk, even on the same key.
        for (track_index, track) in tracks(&chunk)?.into_iter().enumerate() {
            check(cancel)?;
            if track.program > 127 {
                return Err(INVALID.into());
            }
            let drum = track.drum;
            let program = if drum { 0 } else { track.program };
            let name = track
                .name
                .map(|s| Arc::<str>::from(s.chars().take(160).collect::<String>()));
            for (i, row) in track.notes.into_iter().enumerate() {
                if i % 128 == 0 {
                    check(cancel)?;
                }
                let [on, off, pitch, velocity] = row;
                let origin = instrument_scope::Origin {
                    segment,
                    track: track_index,
                    row: i,
                };
                if let Some(trace) = trace.as_deref_mut() {
                    trace.raw_row();
                }
                if !on.is_finite()
                    || !off.is_finite()
                    || pitch.fract() != 0.
                    || !(0.0..=127.).contains(&pitch)
                    || !(1.0..=127.).contains(&velocity)
                {
                    return Err(INVALID.into());
                }
                let pitch = pitch as u8;
                let velocity = velocity.round_ties_even() as u8;
                let onset = (left + on).max(0.);
                let release = (left + off).min(right);
                if onset >= end || release <= onset || tick(release) <= tick(onset) {
                    if let Some(trace) = trace.as_deref_mut() {
                        trace.dropped();
                    }
                    continue;
                }
                let mut matches = previous
                    .get(&(program, drum, pitch))
                    .into_iter()
                    .flatten()
                    .rev();
                if onset < start {
                    // A note clipped by the left context can continue an
                    // older attack. An unmatched context note never starts one.
                    if let Some(&idx) = matches.find(|&&idx| {
                        let n = song.notes[idx].note;
                        n.end >= start - 0.04 && (on <= 0.10 || (n.start - onset).abs() <= 0.04)
                    }) {
                        let n = &mut song.notes[idx].note;
                        if release > n.end {
                            n.end = release;
                            song.continuations += 1;
                            if let Some(trace) = trace.as_deref_mut() {
                                trace.continuation();
                            }
                        }
                    }
                    if let Some(trace) = trace.as_deref_mut() {
                        trace.dropped();
                    }
                    continue;
                }
                if onset - start <= 0.08
                    && let Some(&idx) =
                        matches.find(|&&idx| (song.notes[idx].note.start - onset).abs() <= 0.04)
                {
                    let n = &mut song.notes[idx].note;
                    n.end = n.end.max(release);
                    n.velocity = n.velocity.max(velocity);
                    song.duplicates += 1;
                    if let Some(trace) = trace.as_deref_mut() {
                        trace.duplicate();
                    }
                    continue;
                }
                if song.notes.len() == LIMIT {
                    return Err(
                        "Распознано больше 200 000 нот. Выберите более короткий фрагмент".into(),
                    );
                }
                song.notes.push(Event {
                    note: Note {
                        start: onset,
                        end: release,
                        pitch,
                        velocity,
                    },
                    program,
                    drum,
                    name: name.clone(),
                });
                if let Some(trace) = trace.as_deref_mut() {
                    trace.created(origin);
                }
            }
        }
        // Keep extended sustains, including those spanning several chunks.
        previous.retain(|_, ids| {
            ids.retain(|&id| song.notes[id].note.end >= end - 0.08);
            !ids.is_empty()
        });
        for (i, row) in song.notes.iter().enumerate().skip(first) {
            if row.note.end >= end - 0.08 {
                previous
                    .entry((row.program, row.drum, row.note.pitch))
                    .or_default()
                    .push(i);
            }
        }
    }
    check(cancel)?;
    if let Some(trace) = trace {
        trace.sort(&song.notes, cancel)?;
    }
    song.notes.sort_by(event_order);
    check(cancel)?;
    Ok(song)
}

#[cfg(test)]
mod tests;
