// Copyright 2022 Spotify AB. Adapted from Basic Pitch 0.4.0,
// fa5997af0a8210982619003269994a1be25eddf3, Apache License 2.0.
// Changes: Rust port of Pianino Studio 3.18.7 basic_pitch_core.py. Immutable
// source energy, bit-packed peaks, cancellable bounded heap, source-sample
// times and a relative quiet-tail test. No network, Python or runtime FFI.
use crate::options::BasicPitch;
use crate::{CANCELLED, HOP, KEPT, Note, SAMPLE_RATE as RATE, frame_sample};
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    sync::atomic::{AtomicBool, Ordering},
};

mod energy;
use energy::{Energy, MaskedEnergy};

type Row = [f32; 88];
const MAX_SAMPLES: usize = 30 * 60 * RATE;
const MAX_NOTES: usize = 100_000;
const TOLERANCE: usize = 11;
const BLOCK: usize = 256;
const INVALID: &str = "Модель вернула некорректные значения";
const TOO_MANY: &str = "Распознано больше 100 000 нот. Выберите более короткий фрагмент";

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

/// Input maps must already have their per-window overlap removed. A padded
/// final window is allowed. All decisions are made on the joined timeline.
pub fn decode(
    frames: Vec<[f32; 88]>,
    onsets: Vec<[f32; 88]>,
    pcm: &[f32],
    cancel: &AtomicBool,
) -> Result<Vec<Note>, String> {
    with_options(frames, onsets, pcm, cancel, BasicPitch::default())
}

pub fn with_options(
    frames: Vec<[f32; 88]>,
    onsets: Vec<[f32; 88]>,
    pcm: &[f32],
    cancel: &AtomicBool,
    options: BasicPitch,
) -> Result<Vec<Note>, String> {
    with_options_inner(frames, onsets, pcm, cancel, options, masked_extract)
}

fn masked_extract(
    frames: &[Row],
    onsets: Vec<Row>,
    peaks: &[u128],
    cancel: &AtomicBool,
    options: BasicPitch,
) -> Result<Vec<Event>, String> {
    // The activation onsets are no longer needed once their local peaks
    // have been recorded. Keep only immutable frame energy and erase bits.
    drop(onsets);
    extract_events(&mut MaskedEnergy::new(frames), peaks, cancel, options)
}

fn with_options_inner(
    mut frames: Vec<Row>,
    mut onsets: Vec<Row>,
    pcm: &[f32],
    cancel: &AtomicBool,
    options: BasicPitch,
    extract: impl FnOnce(
        &[Row],
        Vec<Row>,
        &[u128],
        &AtomicBool,
        BasicPitch,
    ) -> Result<Vec<Event>, String>,
) -> Result<Vec<Note>, String> {
    check(cancel)?;
    let options = options.validate()?;
    let onset_threshold = options.onset.value() as f32;
    if pcm.is_empty() || pcm.len() > MAX_SAMPLES {
        return Err("Для Basic Pitch нужна запись длительностью до 30 минут".into());
    }
    if frames.len() != onsets.len() || frames.len() > (MAX_SAMPLES + 3840).div_ceil(HOP) * KEPT {
        return Err("Неожиданный размер матриц нот".into());
    }
    for block in pcm.chunks(65_536) {
        check(cancel)?;
        if !block.iter().all(|s| s.is_finite()) {
            return Err("Аудио содержит некорректные числовые значения".into());
        }
    }
    for (i, (a, b)) in frames.iter().zip(&onsets).enumerate() {
        if i % 256 == 0 {
            check(cancel)?;
        }
        if !a.iter().chain(b).all(|x| x.is_finite()) {
            return Err(INVALID.into());
        }
    }
    let n = (0..frames.len())
        .find(|&i| frame_sample(i) >= pcm.len())
        .unwrap_or(frames.len());
    if n < 2 {
        return Ok(Vec::new());
    }
    frames.truncate(n);
    onsets.truncate(n);
    if options.midi_min != 21 || options.midi_max != 108 {
        let first = usize::from(options.midi_min - 21);
        let end = usize::from(options.midi_max - 21) + 1;
        for (i, row) in frames.iter_mut().chain(&mut onsets).enumerate() {
            if i % 256 == 0 {
                check(cancel)?;
            }
            row[..first].fill(0.);
            row[end..].fill(0.);
        }
    }
    if options.infer_onsets {
        inferred_onsets(&frames, &mut onsets, cancel)?;
    }
    // Avoid a third full activation map. One u128 per row is sufficient
    // to preserve every strict local peak including tied chord attacks.
    let mut peaks = vec![0u128; n];
    for i in 1..n - 1 {
        if i % 256 == 0 {
            check(cancel)?;
        }
        for (p, &value) in onsets[i].iter().enumerate() {
            if value >= onset_threshold && value > onsets[i - 1][p] && value > onsets[i + 1][p] {
                peaks[i] |= 1u128 << p;
            }
        }
    }
    let events = extract(&frames, onsets, &peaks, cancel, options)?;
    drop(peaks);
    let notes = timed_notes(events, &frames, pcm.len(), cancel)?;
    if options.suppress_quiet_tail {
        suppress_quiet_tail_onsets(notes, pcm, cancel)
    } else {
        Ok(notes)
    }
}

fn extract_events(
    remaining: &mut impl Energy,
    peaks: &[u128],
    cancel: &AtomicBool,
    options: BasicPitch,
) -> Result<Vec<Event>, String> {
    let n = remaining.len();
    let frame_threshold = options.frame.value() as f32;
    let minimum = options.minimum_frames();
    let mut events = Vec::new();
    for (start, &mask) in peaks.iter().enumerate().rev() {
        if start % 128 == 0 {
            check(cancel)?;
        }
        let mut bits = mask;
        while bits != 0 {
            let pitch = 127 - bits.leading_zeros() as usize;
            bits ^= 1u128 << pitch;
            let mut end = start + 1;
            let mut below = 0;
            while end < n - 1 && below < TOLERANCE {
                if end % 4096 == 0 {
                    check(cancel)?;
                }
                below = if remaining.value(end, pitch) < frame_threshold {
                    below + 1
                } else {
                    0
                };
                end += 1;
            }
            end -= below;
            if end > start + minimum {
                remaining.erase_span(start..end, pitch, cancel)?;
                add(&mut events, start, end, pitch)?;
            }
        }
    }
    if options.melodia {
        melodia(remaining, &mut events, cancel, options)?;
    }
    check(cancel)?;
    Ok(events)
}

fn inferred_onsets(frames: &[Row], onsets: &mut [Row], cancel: &AtomicBool) -> Result<(), String> {
    if frames.len() < 3 {
        return Ok(());
    }
    let diff = |i: usize, p: usize| {
        (frames[i][p] - frames[i - 1][p])
            .min(frames[i][p] - frames[i - 2][p])
            .max(0.)
    };
    let mut max_diff = 0f32;
    let mut highest = f32::NEG_INFINITY;
    for (i, row) in onsets.iter().enumerate() {
        if i % 256 == 0 {
            check(cancel)?;
        }
        for (p, &onset) in row.iter().enumerate() {
            highest = highest.max(onset);
            if i >= 2 {
                max_diff = max_diff.max(diff(i, p));
            }
        }
    }
    if !max_diff.is_finite() {
        return Err(INVALID.into());
    }
    if max_diff > 0. {
        let factor = highest / max_diff;
        for (i, row) in onsets.iter_mut().enumerate().skip(2) {
            if i % 256 == 0 {
                check(cancel)?;
            }
            for (p, onset) in row.iter_mut().enumerate() {
                let rise = diff(i, p);
                let scaled = if factor.is_finite() {
                    rise * factor
                } else {
                    (f64::from(rise) * f64::from(highest) / f64::from(max_diff)) as f32
                };
                *onset = onset.max(scaled);
            }
        }
    }
    Ok(())
}

// Sort and deduplicate by (onset, pitch, release) only after enforcing the
// original decoder's limit on all candidates, including duplicates.
type Event = (usize, usize, usize);
fn add(events: &mut Vec<Event>, start: usize, end: usize, pitch: usize) -> Result<(), String> {
    if events.len() >= MAX_NOTES {
        return Err(TOO_MANY.into());
    }
    events.push((start, pitch, end));
    Ok(())
}

// Positive f32 bit patterns preserve numerical order. A tie is won by the
// earliest flattened row-major index, including across block boundaries.
type Heap = BinaryHeap<(u32, Reverse<usize>)>;
fn refresh(energy: &impl Energy, start: usize, p: usize, heap: &mut Heap, threshold: f64) {
    let (value, at) = energy.column_max(start, p);
    // The reference heap converts numpy.float32 to Python float *before*
    // its strict comparison. The float32 nearest to 0.3 passes this test.
    if f64::from(value) > threshold {
        heap.push((value.to_bits(), Reverse(at * 88 + p)));
    }
}

fn melodia(
    remaining: &mut impl Energy,
    events: &mut Vec<Event>,
    cancel: &AtomicBool,
    options: BasicPitch,
) -> Result<(), String> {
    let n = remaining.len();
    let threshold = options.frame.value() as f32;
    let minimum = options.minimum_frames();
    let mut heap = Heap::with_capacity(n.div_ceil(BLOCK) * 88);
    for start in (0..n).step_by(BLOCK) {
        check(cancel)?;
        for (p, (value, at)) in remaining.block_maxima(start).into_iter().enumerate() {
            if f64::from(value) > options.frame.value() {
                heap.push((value.to_bits(), Reverse(at * 88 + p)));
            }
        }
    }
    while let Some((value, Reverse(flat))) = heap.pop() {
        check(cancel)?;
        let (mid, p) = (flat / 88, flat % 88);
        let block = mid / BLOCK * BLOCK;
        // Energy only decreases. An unchanged cached winner is still the
        // first maximum of its column. Refresh stale bounds lazily.
        if remaining.value(mid, p).to_bits() == value {
            remaining.erase(mid, p, false);
            let mut right = mid + 1;
            let mut below = 0;
            while right < n - 1 && below < TOLERANCE {
                if right % 4096 == 0 {
                    check(cancel)?;
                }
                below = if remaining.value(right, p) < threshold {
                    below + 1
                } else {
                    0
                };
                remaining.erase(right, p, true);
                right += 1;
            }
            let end = right - 1 - below;
            let mut left = mid;
            below = 0;
            while left > 1 && below < TOLERANCE {
                left -= 1;
                if left % 4096 == 0 {
                    check(cancel)?;
                }
                below = if remaining.value(left, p) < threshold {
                    below + 1
                } else {
                    0
                };
                remaining.erase(left, p, true);
            }
            let start = left + below;
            if end > start + minimum {
                add(events, start, end, p)?;
            }
        }
        refresh(remaining, block, p, &mut heap, options.frame.value());
    }
    check(cancel)
}

// NumPy's float32 pairwise sum uses eight independent lanes, splits on a
// multiple of eight above 128 values and then handles the scalar remainder.
fn sum(rows: &[Row], p: usize) -> f32 {
    if rows.len() > 128 {
        let mid = rows.len() / 2 / 8 * 8;
        return sum(&rows[..mid], p) + sum(&rows[mid..], p);
    }
    let mut lanes = [0f32; 8];
    let mut chunks = rows.chunks_exact(8);
    for block in &mut chunks {
        for (lane, row) in lanes.iter_mut().zip(block) {
            *lane += row[p];
        }
    }
    let [a, b, c, d, e, f, g, h] = lanes;
    let mut total = ((a + b) + (c + d)) + ((e + f) + (g + h));
    for row in chunks.remainder() {
        total += row[p];
    }
    total
}

fn timed_notes(
    mut events: Vec<Event>,
    frames: &[Row],
    samples: usize,
    cancel: &AtomicBool,
) -> Result<Vec<Note>, String> {
    check(cancel)?;
    events.sort_unstable();
    events.dedup();
    let mut out = Vec::with_capacity(events.len());
    for (i, (start, pitch, end)) in events.into_iter().enumerate() {
        if i % 128 == 0 {
            check(cancel)?;
        }
        let from = frame_sample(start);
        let to = frame_sample(end).min(samples);
        if from >= to {
            continue;
        }
        let amplitude = sum(&frames[start..end], pitch) / (end - start) as f32;
        if !amplitude.is_finite() {
            return Err(INVALID.into());
        }
        out.push(Note {
            start: from as f64 / RATE as f64,
            end: to as f64 / RATE as f64,
            pitch: pitch as u8 + 21,
            velocity: (f64::from(amplitude) * 127.)
                .round_ties_even()
                .clamp(1., 127.) as u8,
        });
    }
    Ok(out)
}

fn rms(block: &[f32]) -> f64 {
    if block.is_empty() {
        return 0.;
    }
    let energy = block
        .iter()
        .map(|&x| f64::from(x) * f64::from(x))
        .sum::<f64>();
    (energy / block.len() as f64).sqrt()
}

fn suppress_quiet_tail_onsets(
    notes: Vec<Note>,
    pcm: &[f32],
    cancel: &AtomicBool,
) -> Result<Vec<Note>, String> {
    check(cancel)?;
    if notes.is_empty() {
        return Ok(notes);
    }
    const STRIDE: usize = 1764; // 80 ms
    let mut levels = Vec::with_capacity(pcm.len().div_ceil(STRIDE));
    for (i, chunk) in pcm.chunks(STRIDE).enumerate() {
        if i % 128 == 0 {
            check(cancel)?;
        }
        levels.push(rms(chunk));
    }
    let mut sorted = levels.clone();
    sorted.sort_unstable_by(f64::total_cmp);
    let q = (sorted.len() - 1) as f64 * 0.9;
    let i = q as usize;
    let mut reference = sorted[i] + q.fract() * (sorted[(i + 1).min(sorted.len() - 1)] - sorted[i]);
    if reference <= 0. {
        reference = sorted[sorted.len() - 1];
    }
    let threshold = reference * 0.01;
    let tail = levels
        .iter()
        .rposition(|&x| reference > 0. && x >= threshold)
        .map_or(0, |i| ((i + 1) * STRIDE).min(pcm.len()));
    if pcm.len() - tail < 17_640 {
        return Ok(notes);
    }
    let mut kept = Vec::with_capacity(notes.len());
    let ratio = 10f64.powf(6. / 20.);
    for (i, note) in notes.into_iter().enumerate() {
        if i % 128 == 0 {
            check(cancel)?;
        }
        let at = (note.start * RATE as f64).round_ties_even() as usize;
        if at >= tail {
            let local = rms(&pcm[at.saturating_sub(882)..(at + 882).min(pcm.len())]);
            let before = rms(&pcm[at.saturating_sub(3528)..at.saturating_sub(1323)]);
            let quiet = if reference > 0. {
                local < threshold
            } else {
                local == 0.
            };
            if quiet && !(local > 0. && local >= before * ratio) {
                continue;
            }
        }
        kept.push(note);
    }
    check(cancel)?;
    Ok(kept)
}

#[cfg(test)]
mod tests;
