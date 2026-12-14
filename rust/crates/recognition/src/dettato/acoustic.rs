//! Experimental source-audio postprocessor, separate from model parity.
//! A bounded harmonic envelope estimates RELATIVE dynamics and, only
//! near a clear falling edge, a conservative earlier acoustic release.
//! It does not recover key velocity or pedal state from a mixed recording.
//! Neither the normal Dettato queue nor Basic Pitch invokes this module.
use super::{INVALID, Stitched, check, resample, spectral};
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

const RATE: usize = 16000;
const N: usize = 2048;
const HOP: usize = 160;
const STEP: f64 = HOP as f64 / RATE as f64;
const LIMIT: usize = 4096;
const MIN_ATTACK: f64 = 1e-5;

#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    level: f64,
    contrast: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proposal {
    pub index: usize,
    pub offset: f64,
    pub velocity: u8,
    pub attack_level: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub examined: usize,
    pub eligible_attacks: usize,
    pub velocity_changed: usize,
    pub offset_changed: usize,
}

fn interpolate(power: &[f32], bin: f64) -> f64 {
    if !(0.0..(power.len() - 1) as f64).contains(&bin) {
        return 0.;
    }
    let index = bin as usize;
    let frac = bin - index as f64;
    f64::from(power[index]) * (1. - frac) + f64::from(power[index + 1]) * frac
}

/// Ignore unresolved partials. Subtract local spectral background before
/// converting weighted harmonic power to a relative amplitude.
#[cfg(test)]
fn sample_scalar(power: &[f32], pitch: u8, cents: f64) -> Sample {
    let hz = 440. * 2f64.powf((f64::from(pitch) - 69.) / 12. + cents / 1200.);
    let mut raw = 0.;
    let mut clean = 0.;
    let mut weight = 0.;
    for harmonic in 1..=6 {
        let f = hz * f64::from(harmonic);
        let bin = f * N as f64 / RATE as f64;
        if f > 7200. || bin * (2f64.powf(1. / 12.) - 1.) < 1.5 {
            continue;
        }
        let w = 1. / f64::from(harmonic);
        let peak = interpolate(power, bin);
        let side = (interpolate(power, bin - 3.) + interpolate(power, bin + 3.)) * 0.5;
        raw += w * peak;
        clean += w * (peak - side).max(0.);
        weight += w;
    }
    if raw <= 0. || weight == 0. {
        return Sample::default();
    }
    Sample {
        level: (clean / weight).sqrt() * (4. / N as f64),
        contrast: (clean / raw).clamp(0., 1.),
    }
}

// Frequencies, bin geometry and harmonic weights depend only on pitch
// and the source's fixed tuning. Compute once, not for every FFT frame.
struct HarmonicPlan {
    taps: Vec<(f64, f64)>,
    weight: f64,
}

impl HarmonicPlan {
    fn new(pitch: u8, cents: f64) -> Self {
        let hz = 440. * 2f64.powf((f64::from(pitch) - 69.) / 12. + cents / 1200.);
        let mut taps = Vec::with_capacity(6);
        let mut weight = 0.;
        for harmonic in 1..=6 {
            let f = hz * f64::from(harmonic);
            let bin = f * N as f64 / RATE as f64;
            if f > 7200. || bin * (2f64.powf(1. / 12.) - 1.) < 1.5 {
                continue;
            }
            let w = 1. / f64::from(harmonic);
            taps.push((bin, w));
            weight += w;
        }
        Self { taps, weight }
    }

    fn sample(&self, power: &[f32]) -> Sample {
        let mut raw = 0.;
        let mut clean = 0.;
        for &(bin, w) in &self.taps {
            let peak = interpolate(power, bin);
            let side = (interpolate(power, bin - 3.) + interpolate(power, bin + 3.)) * 0.5;
            raw += w * peak;
            clean += w * (peak - side).max(0.);
        }
        if raw <= 0. || self.weight == 0. {
            return Sample::default();
        }
        Sample {
            level: (clean / self.weight).sqrt() * (4. / N as f64),
            contrast: (clean / raw).clamp(0., 1.),
        }
    }
}

fn frame(time: f64, len: usize) -> usize {
    ((time / STEP).round().max(0.) as usize).min(len - 1)
}

/// Same-pitch, adjacent-pitch and shared low harmonic interference is
/// not identifiable from this simple envelope. Abstain in that region.
fn interferes(a: u8, b: u8) -> bool {
    let d = a.abs_diff(b);
    d <= 1 || matches!(d, 12 | 19 | 24 | 28 | 31 | 36)
}

#[cfg(test)]
fn conflict_scalar(
    song: &Stitched,
    index: usize,
    from: f64,
    to: f64,
    stop: &AtomicBool,
) -> Result<bool, String> {
    let pitch = song.notes[index].note.pitch;
    for (j, other) in song.notes.iter().enumerate() {
        if j % 128 == 0 {
            check(stop)?;
        }
        if index == j {
            continue;
        }
        if other.drum {
            if other.note.start >= from - 0.05 && other.note.start <= to + 0.05 {
                return Ok(true);
            }
        } else if interferes(pitch, other.note.pitch)
            && other.note.start < to
            && other.note.end > from
        {
            return Ok(true);
        }
    }
    Ok(false)
}

// For each pitch, an onset-sorted prefix stores the two largest end
// times and their source indices. The second maximum is needed to
// exclude the current note without losing overlapping same-pitch notes.
#[derive(Clone, Copy)]
struct IntervalPrefix {
    start: f64,
    first: (f64, usize),
    second: Option<(f64, usize)>,
}

struct ConflictIndex {
    pitches: [Vec<IntervalPrefix>; 128],
    drums: Vec<(f64, usize)>,
}

impl ConflictIndex {
    fn new(song: &Stitched, stop: &AtomicBool) -> Result<Self, String> {
        let mut by_pitch: [Vec<usize>; 128] = std::array::from_fn(|_| Vec::new());
        let mut drums = Vec::new();
        for (index, event) in song.notes.iter().enumerate() {
            check(stop)?;
            if event.drum {
                drums.push((event.note.start, index));
            } else {
                by_pitch[usize::from(event.note.pitch)].push(index);
            }
        }
        drums.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut pitches: [Vec<IntervalPrefix>; 128] = std::array::from_fn(|_| Vec::new());
        for (indices, prefixes) in by_pitch.iter_mut().zip(&mut pitches) {
            check(stop)?;
            indices.sort_by(|&a, &b| {
                song.notes[a]
                    .note
                    .start
                    .total_cmp(&song.notes[b].note.start)
                    .then(a.cmp(&b))
            });
            prefixes.reserve(indices.len());
            let mut first = None::<(f64, usize)>;
            let mut second = None::<(f64, usize)>;
            for &index in indices.iter() {
                check(stop)?;
                let n = song.notes[index].note;
                let item = (n.end, index);
                if first.is_none_or(|v| item.0 > v.0) {
                    second = first;
                    first = Some(item);
                } else if second.is_none_or(|v| item.0 > v.0) {
                    second = Some(item);
                }
                prefixes.push(IntervalPrefix {
                    start: n.start,
                    first: first.ok_or(INVALID)?,
                    second,
                });
            }
        }
        Ok(Self { pitches, drums })
    }

    fn conflict(
        &self,
        index: usize,
        pitch: u8,
        from: f64,
        to: f64,
        stop: &AtomicBool,
    ) -> Result<bool, String> {
        check(stop)?;
        let lo = self.drums.partition_point(|v| v.0 < from - 0.05);
        for &(start, j) in &self.drums[lo..] {
            if start > to + 0.05 {
                break;
            }
            if j != index {
                return Ok(true);
            }
        }
        for (other, prefixes) in self.pitches.iter().enumerate() {
            if prefixes.is_empty() || !interferes(pitch, other as u8) {
                continue;
            }
            check(stop)?;
            let count = prefixes.partition_point(|v| v.start < to);
            if count == 0 {
                continue;
            }
            let last = prefixes[count - 1];
            let candidate = if last.first.1 == index {
                last.second
            } else {
                Some(last.first)
            };
            if candidate.is_some_and(|v| v.0 > from) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn attack(envelope: &[Sample], on: f64, off: f64) -> Option<f64> {
    // Do not interpret a short transient or a window extending beyond
    // the available note as an attack level.
    let from = on + 0.04;
    let to = (on + 0.13).min(off - 0.025);
    if to - from < 0.02 {
        return None;
    }
    let mut levels: Vec<_> = envelope[frame(from, envelope.len())..=frame(to, envelope.len())]
        .iter()
        .filter(|s| s.contrast >= 0.55 && s.level >= MIN_ATTACK)
        .map(|s| s.level)
        .collect();
    if levels.len() < 3 {
        return None;
    }
    levels.sort_by(f64::total_cmp);
    Some(levels[levels.len() / 2])
}

/// Require a sustained low floor following a sharp local drop. Only
/// shorten by <=200 ms and <=25% of duration; never infer a longer key
/// hold from a reverberant tail. Search is close to the predicted end.
fn earlier_release(envelope: &[Sample], on: f64, off: f64, level: f64) -> Option<f64> {
    let earliest = (off - 0.20).max(on + 0.75 * (off - on)).max(on + 0.08);
    let latest = off - 0.025;
    if latest <= earliest || envelope.len() < 16 {
        return None;
    }
    let first = frame(earliest, envelope.len()).max(10);
    let last = frame(off + 0.05, envelope.len()).min(envelope.len() - 5);
    if first > last {
        return None;
    }
    for low in first..=last {
        if !envelope[low..low + 5]
            .iter()
            .all(|s| s.level <= level * 0.12)
        {
            continue;
        }
        let before = &envelope[low - 10..low];
        let (peak_at, peak) = before
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.level.total_cmp(&b.1.level))?;
        if peak.level < level * 0.30 || peak.contrast < 0.55 {
            continue;
        }
        let high = low - 10 + peak_at;
        let half = peak.level * 0.5;
        let crossing = (high + 1..=low).find(|&k| envelope[k].level <= half)?;
        let a = envelope[crossing - 1].level;
        let b = envelope[crossing].level;
        let fraction = if a > b {
            ((a - half) / (a - b)).clamp(0., 1.)
        } else {
            1.
        };
        let end = (crossing as f64 - 1. + fraction) * STEP;
        if (earliest..=latest).contains(&end) {
            return Some(end);
        }
    }
    None
}

/// Detect a local change in decay rate, rather than comparing a quiet
/// late sustain with the original (possibly much louder) attack.
/// The 128 ms centered FFT blurs a sharp edge. A continuous hinge fit
/// to the log envelope uses symmetric support before and after the
/// candidate. Smooth exponential decay, a rising/repeated attack, low
/// spectral contrast, and insufficient right-hand support abstain.
fn damped_release(envelope: &[Sample], on: f64, off: f64, attack: f64) -> Option<f64> {
    const SIDE: usize = 8;
    let earliest = (off - 0.20).max(on + 0.75 * (off - on)).max(on + 0.15);
    let latest = off - 0.025;
    if latest <= earliest || envelope.len() <= 2 * SIDE {
        return None;
    }
    let first = ((earliest / STEP).ceil() as usize).max(SIDE);
    let last = ((latest / STEP).floor() as usize).min(envelope.len() - SIDE - 1);
    let mut best = None::<(f64, f64)>;
    for center in first..=last {
        if (center - SIDE) as f64 * STEP < on + 0.07 {
            continue;
        }
        let values = &envelope[center - SIDE..=center + SIDE];
        let pre = &values[..SIDE];
        let post = &values[SIDE + 1..];
        let left = pre.iter().map(|s| s.level).sum::<f64>() / SIDE as f64;
        let right = post.iter().map(|s| s.level).sum::<f64>() / SIDE as f64;
        if left < (attack * 0.035).max(MIN_ATTACK)
            || right > left * 0.66
            || pre.iter().filter(|s| s.contrast >= 0.55).count() < 6
            || post.iter().filter(|s| s.level > left * 0.9).count() > 1
        {
            continue;
        }
        // Fixed small least-squares model: y = intercept + slope*x
        // + extra_slope*max(x,0). Fit centered and orthogonalized
        // regressors, so no matrix inversion or training is necessary.
        let floor = (left * 0.008).max(1e-12);
        let y = std::array::from_fn::<_, { 2 * SIDE + 1 }, _>(|i| {
            (values[i].level.max(floor) / left).ln()
        });
        let count = y.len() as f64;
        let mean = y.iter().sum::<f64>() / count;
        let hinge_mean = (SIDE * (SIDE + 1) / 2) as f64 / count;
        let mut xx = 0.;
        let mut hh = 0.;
        let mut xy = 0.;
        let mut hy = 0.;
        let mut yy = 0.;
        for (i, &v) in y.iter().enumerate() {
            let x = i as f64 - SIDE as f64;
            let h = x.max(0.) - hinge_mean - 0.5 * x;
            let dy = v - mean;
            xx += x * x;
            hh += h * h;
            xy += x * dy;
            hy += h * dy;
            yy += dy * dy;
        }
        let extra = hy / hh;
        let before = xy / xx - 0.5 * extra;
        let after = before + extra;
        // Require a genuine acceleration of decay, not merely an
        // arbitrary shortening. Ignore natural smooth decay.
        if !(-0.085..=0.025).contains(&before) || after > -0.09 || extra > -0.065 || yy <= 1e-12 {
            continue;
        }
        let linear = (yy - xy * xy / xx).max(0.);
        let improvement = hy * hy / hh;
        if linear <= 1e-12 || improvement / linear < 0.55 {
            continue;
        }
        // Compare how much of the *linear-fit residual* the hinge
        // explains. Normalizing by total variance favors an earlier
        // window with less pre-release decay, even on an exact hinge.
        let score = (improvement / linear).min(1.);
        let time = center as f64 * STEP;
        if best.is_none_or(|(s, t)| score > s + 1e-9 || ((score - s).abs() <= 1e-9 && time > t)) {
            best = Some((score, time));
        }
    }
    // Fit first, then abstain: restricting the fit search to earlier
    // candidates would just move an ambiguous near-end edge backwards.
    // A 128 ms centered window cannot reliably justify a correction
    // smaller than its half-width. Keep the original note in that case.
    let (_, time) = best?;
    (off - time >= N as f64 / (2. * RATE as f64)).then_some(time)
}

/// Slow damping may start well before the model's release. Search
/// a wider observation interval, but require an identifiable change in
/// log-amplitude slope at two support scales. No ground truth or model
/// threshold is used by this experimental postprocessor.
fn slow_edge(
    envelope: &[Sample],
    on: f64,
    off: f64,
    attack: f64,
    duration: f64,
    side: usize,
) -> Option<f64> {
    let uncertainty = N as f64 / (2. * RATE as f64);
    let first = (((off - 0.45).max(on + 0.24) / STEP).ceil() as usize).max(side);
    let last = (((off - 0.025).min(duration - uncertainty) / STEP).floor() as usize)
        .min(envelope.len().checked_sub(side + 1)?);
    let mut best = None::<(f64, f64)>;
    for center in first..=last {
        if (center - side) as f64 * STEP < on + 0.10
            || (center + side) as f64 * STEP > duration - uncertainty
        {
            continue;
        }
        let values = &envelope[center - side..=center + side];
        let pre = &values[..side];
        let post = &values[side + 1..];
        let left = pre.iter().map(|s| s.level).sum::<f64>() / side as f64;
        let right = post.iter().map(|s| s.level).sum::<f64>() / side as f64;
        if left < (attack * 0.035).max(MIN_ATTACK)
            || right > left * 0.82
            || values.iter().any(|s| s.level < left * 0.02)
            || pre.iter().filter(|s| s.contrast >= 0.55).count() * 4 < side * 3
            || post.iter().filter(|s| s.contrast >= 0.55).count() * 4 < side * 3
        {
            continue;
        }
        let n = values.len() as f64;
        let mean = values.iter().map(|s| (s.level / left).ln()).sum::<f64>() / n;
        let hinge_mean = (side * (side + 1) / 2) as f64 / n;
        let (mut xx, mut hh, mut xy, mut hy, mut yy) = (0., 0., 0., 0., 0.);
        for (i, s) in values.iter().enumerate() {
            let x = i as f64 - side as f64;
            let h = x.max(0.) - hinge_mean - 0.5 * x;
            let y = (s.level / left).ln() - mean;
            xx += x * x;
            hh += h * h;
            xy += x * y;
            hy += h * y;
            yy += y * y;
        }
        let extra = hy / hh;
        let before = xy / xx - 0.5 * extra;
        let after = before + extra;
        let linear = (yy - xy * xy / xx).max(0.);
        let explained = hy * hy / hh;
        let residual = (linear - explained).max(0.);
        if !(-0.08..=0.01).contains(&before)
            || after > -0.035
            || extra > -0.025
            || linear <= 1e-12
            || explained / linear < 0.70
            || (residual / n).sqrt() > 0.10
        {
            continue;
        }
        let score = (explained / linear).min(1.);
        let time = center as f64 * STEP;
        if best.is_none_or(|(s, t)| score > s + 1e-9 || ((score - s).abs() <= 1e-9 && time > t)) {
            best = Some((score, time));
        }
    }
    best.map(|(_, time)| time)
}

fn slow_release(envelope: &[Sample], on: f64, off: f64, attack: f64, duration: f64) -> Option<f64> {
    let a = slow_edge(envelope, on, off, attack, duration, 8)?;
    let b = slow_edge(envelope, on, off, attack, duration, 12)?;
    if (a - b).abs() > 0.030001 {
        return None;
    }
    // Stay on the later side of the observed edge plus half an FFT
    // window. If the edge is outside the edit budget, move only as far
    // as the unchanged 200 ms / 25% cap permits. Never lengthen.
    let uncertainty = N as f64 / (2. * RATE as f64);
    let cap = 0.20_f64.min(0.25 * (off - on));
    let end = (a.max(b) + uncertainty).max(off - cap);
    (end > on && off - end >= uncertainty).then_some(end)
}

/// A weak change of slope can be indistinguishable from natural curved
/// decay. Require a hinge to fit materially better than a smooth
/// quadratic at three support scales, rather than merely lowering the
/// v3 slope threshold. This is a separate, diagnostic-only hypothesis.
fn gentle_edge(
    envelope: &[Sample],
    on: f64,
    off: f64,
    attack: f64,
    duration: f64,
    side: usize,
) -> Option<f64> {
    let uncertainty = N as f64 / (2. * RATE as f64);
    let first = (((off - 0.50).max(on + 0.30) / STEP).ceil() as usize).max(side);
    let last = (((off - 0.025).min(duration - uncertainty) / STEP).floor() as usize)
        .min(envelope.len().checked_sub(side + 1)?);
    let mut best = None::<(f64, f64)>;
    for center in first..=last {
        if (center - side) as f64 * STEP < on + 0.10
            || (center + side) as f64 * STEP > duration - uncertainty
        {
            continue;
        }
        let values = &envelope[center - side..=center + side];
        let pre = &values[..side];
        let post = &values[side + 1..];
        let left = pre.iter().map(|s| s.level).sum::<f64>() / side as f64;
        let right = post.iter().map(|s| s.level).sum::<f64>() / side as f64;
        if left < (attack * 0.035).max(MIN_ATTACK)
            || right > left * 0.90
            || values.iter().any(|s| s.level < left * 0.03)
            || pre.iter().filter(|s| s.contrast >= 0.55).count() * 4 < side * 3
            || post.iter().filter(|s| s.contrast >= 0.55).count() * 4 < side * 3
        {
            continue;
        }
        let n = values.len() as f64;
        let mean = values.iter().map(|s| (s.level / left).ln()).sum::<f64>() / n;
        let hinge_mean = (side * (side + 1) / 2) as f64 / n;
        let quad_mean = (side * (side + 1)) as f64 / 3.;
        let (mut xx, mut hh, mut qq, mut xy, mut hy, mut qy, mut yy) = (0., 0., 0., 0., 0., 0., 0.);
        for (i, s) in values.iter().enumerate() {
            let x = i as f64 - side as f64;
            let h = x.max(0.) - hinge_mean - 0.5 * x;
            let q = x * x - quad_mean;
            let y = (s.level / left).ln() - mean;
            xx += x * x;
            hh += h * h;
            qq += q * q;
            xy += x * y;
            hy += h * y;
            qy += q * y;
            yy += y * y;
        }
        let extra = hy / hh;
        let before = xy / xx - 0.5 * extra;
        let after = before + extra;
        let linear = (yy - xy * xy / xx).max(0.);
        let explained = hy * hy / hh;
        let residual = (linear - explained).max(0.);
        let quadratic = (linear - qy * qy / qq).max(0.);
        if !(-0.06..=0.01).contains(&before)
            || after > -0.025
            || extra > -0.015
            || linear <= 1e-12
            || explained / linear < 0.80
            || (residual / n).sqrt() > 0.06
            || quadratic <= 1e-12
            || residual > quadratic * 0.65
        {
            continue;
        }
        let score = 1. - residual / quadratic;
        let time = center as f64 * STEP;
        if best.is_none_or(|(s, t)| score > s + 1e-9 || ((score - s).abs() <= 1e-9 && time > t)) {
            best = Some((score, time));
        }
    }
    best.map(|(_, time)| time)
}

fn gentle_release(
    envelope: &[Sample],
    on: f64,
    off: f64,
    attack: f64,
    duration: f64,
) -> Option<f64> {
    let a = gentle_edge(envelope, on, off, attack, duration, 10)?;
    let b = gentle_edge(envelope, on, off, attack, duration, 14)?;
    let c = gentle_edge(envelope, on, off, attack, duration, 16)?;
    let latest = a.max(b).max(c);
    if latest - a.min(b).min(c) > 0.030001 {
        return None;
    }
    let uncertainty = N as f64 / (2. * RATE as f64);
    let cap = 0.20_f64.min(0.25 * (off - on));
    let end = (latest + uncertainty).max(off - cap);
    (end > on && off - end >= uncertainty).then_some(end)
}

fn relative_velocity(level: f64, median: f64) -> u8 {
    // Untrained, gain-invariant mapping. The arbitrary neutral anchor
    // is not an assertion about the original instrument's MIDI velocity.
    (76. + 24. * (level / median).log2())
        .round_ties_even()
        .clamp(1., 127.) as u8
}

/// Compute all proposals first. No mutation of note identity, drum notes,
/// onset, track grouping or the original recognition result. Full source
/// read is bounded to one <=16-second context and <=4096 output notes.
pub fn propose(
    pcm: &[f32],
    rate: u32,
    cents: f64,
    song: &Stitched,
    stop: &AtomicBool,
) -> Result<Vec<Proposal>, String> {
    propose_inner(pcm, rate, cents, song, false, stop).map(|study| study.v1)
}

/// Shared spectral and attack analysis for a controlled comparison.
/// The existing v1 is retained exactly; v2 adds only an independently
/// identified local damping edge when v1 has no release proposal.
pub fn propose_pair(
    pcm: &[f32],
    rate: u32,
    cents: f64,
    song: &Stitched,
    stop: &AtomicBool,
) -> Result<(Vec<Proposal>, Vec<Proposal>), String> {
    propose_study(pcm, rate, cents, song, stop).map(|study| (study.v1, study.v2))
}

#[derive(Clone, Copy)]
enum Decision {
    Drum,
    UnsupportedPitch,
    AttackConflict,
    AttackUnreliable,
    ReleaseConflict,
    WiderConflict,
    V1,
    V2,
    V3,
    V4,
    NoEdge,
}

const DECISION_NAMES: [&str; 11] = [
    "drum",
    "unsupported_pitch",
    "attack_conflict",
    "attack_unreliable",
    "release_conflict",
    "wider_conflict",
    "v1",
    "v2",
    "v3",
    "v4",
    "no_edge",
];

#[derive(Default)]
pub struct ReleaseDecisions {
    counts: [usize; DECISION_NAMES.len()],
}

impl ReleaseDecisions {
    fn record(&mut self, reason: Decision) {
        self.counts[reason as usize] += 1;
    }

    pub fn counts(&self) -> impl Iterator<Item = (&'static str, usize)> + '_ {
        DECISION_NAMES.into_iter().zip(self.counts)
    }
}

pub struct StudyProposals {
    pub v1: Vec<Proposal>,
    pub v2: Vec<Proposal>,
    pub v3: Vec<Proposal>,
    pub v4: Vec<Proposal>,
    pub decisions: ReleaseDecisions,
}

/// One shared spectral pass; v3 adds only a conservative slow-damping
/// proposal where the earlier variants abstained.
pub fn propose_study(
    pcm: &[f32],
    rate: u32,
    cents: f64,
    song: &Stitched,
    stop: &AtomicBool,
) -> Result<StudyProposals, String> {
    propose_inner(pcm, rate, cents, song, true, stop)
}

fn propose_inner(
    pcm: &[f32],
    rate: u32,
    cents: f64,
    song: &Stitched,
    study: bool,
    stop: &AtomicBool,
) -> Result<StudyProposals, String> {
    check(stop)?;
    if !(8000..=192000).contains(&rate)
        || !(1..=16 * rate as usize).contains(&pcm.len())
        || song.notes.len() > LIMIT
        || !(-50.0..=50.).contains(&cents)
        || !song.duration.is_finite()
        || (song.duration - pcm.len() as f64 / f64::from(rate)).abs() > 1. / f64::from(rate)
    {
        return Err(INVALID.into());
    }
    spectral::validate_pcm_limit(pcm, 1, 16 * rate as usize, stop)?;
    let mut levels = BTreeMap::<u8, (HarmonicPlan, Vec<Sample>)>::new();
    let mut proposals = Vec::with_capacity(song.notes.len());
    let mut decisions = ReleaseDecisions::default();
    for (index, event) in song.notes.iter().enumerate() {
        check(stop)?;
        let n = event.note;
        if !(0.0 <= n.start && n.start < n.end && n.end <= song.duration)
            || n.pitch > 127
            || event.program > 127
            || !(1..=127).contains(&n.velocity)
        {
            return Err(INVALID.into());
        }
        proposals.push(Proposal {
            index,
            offset: n.end,
            velocity: n.velocity,
            attack_level: None,
        });
        if !event.drum && (21..=108).contains(&n.pitch) {
            levels
                .entry(n.pitch)
                .or_insert_with(|| (HarmonicPlan::new(n.pitch, cents), Vec::new()));
        }
    }
    if levels.is_empty() {
        for event in &song.notes {
            check(stop)?;
            decisions.record(if event.drum {
                Decision::Drum
            } else {
                Decision::UnsupportedPitch
            });
        }
        let other = if study { proposals.clone() } else { Vec::new() };
        return Ok(StudyProposals {
            v1: proposals,
            v2: other.clone(),
            v3: other.clone(),
            v4: other,
            decisions,
        });
    }
    let conflicts = super::network::timed("acoustic_index", || ConflictIndex::new(song, stop))?;
    let mut extra = if study {
        vec![None; proposals.len()]
    } else {
        Vec::new()
    };
    let mut slow = extra.clone();
    let mut gentle = extra.clone();
    let mono = resample::convert(pcm, f64::from(rate), RATE as f64, stop)?;
    let fft = spectral::Fft::new(N)?;
    let mut scratch = fft.scratch();
    let mut power = vec![0.; fft.bins()];
    let frames = mono.len() / HOP + 1;
    for (_, envelope) in levels.values_mut() {
        envelope.reserve_exact(frames);
    }
    super::network::timed("acoustic_envelopes", || {
        for center in (0..=mono.len()).step_by(HOP) {
            check(stop)?;
            fft.centered_power(&mono, center, &mut scratch, &mut power, stop)?;
            for (plan, envelope) in levels.values_mut() {
                envelope.push(plan.sample(&power));
            }
        }
        Ok(())
    })?;
    // The pitch envelopes are shared between all events, never recomputed
    // for each note. Group dynamics only on reliable attacks of one GM
    // program; no inference across different instruments.
    let mut groups = BTreeMap::<u8, Vec<(usize, f64)>>::new();
    for (event, proposal) in song.notes.iter().zip(&mut proposals) {
        check(stop)?;
        let n = event.note;
        if event.drum {
            decisions.record(Decision::Drum);
            continue;
        }
        let Some((_, envelope)) = levels.get(&n.pitch) else {
            decisions.record(Decision::UnsupportedPitch);
            continue;
        };
        let index = proposal.index;
        let blocked = |from, to| conflicts.conflict(index, n.pitch, from, to, stop);
        if blocked((n.start - 0.03).max(0.), (n.start + 0.19).min(n.end))? {
            decisions.record(Decision::AttackConflict);
            continue;
        }
        let Some(level) = attack(envelope, n.start, n.end) else {
            decisions.record(Decision::AttackUnreliable);
            continue;
        };
        proposal.attack_level = Some(level);
        groups
            .entry(event.program)
            .or_default()
            .push((proposal.index, level));
        let decision = if blocked((n.end - 0.30).max(n.start), n.end + 0.10)? {
            Decision::ReleaseConflict
        } else if let Some(end) = earlier_release(envelope, n.start, n.end, level) {
            proposal.offset = end;
            Decision::V1
        } else if !study {
            Decision::NoEdge
        } else if let Some(end) = damped_release(envelope, n.start, n.end, level) {
            extra[proposal.index] = Some(end);
            Decision::V2
        } else if blocked((n.end - 0.65).max(n.start), n.end + 0.20)? {
            Decision::WiderConflict
        } else if let Some(end) = slow_release(envelope, n.start, n.end, level, song.duration) {
            slow[proposal.index] = Some(end);
            Decision::V3
        } else if blocked((n.end - 0.75).max(n.start), n.end + 0.30)? {
            Decision::WiderConflict
        } else if let Some(end) = gentle_release(envelope, n.start, n.end, level, song.duration) {
            gentle[proposal.index] = Some(end);
            Decision::V4
        } else {
            Decision::NoEdge
        };
        decisions.record(decision);
    }
    for group in groups.values_mut() {
        check(stop)?;
        if group.len() < 3 {
            continue;
        }
        group.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let low = group[(group.len() - 1) / 5].1;
        let high = group[(group.len() - 1) * 4 / 5].1;
        if high / low < 1.3 {
            continue; // no confidently observed dynamics
        }
        let median = group[group.len() / 2].1;
        for &(i, level) in group.iter() {
            proposals[i].velocity = relative_velocity(level, median);
        }
    }
    check(stop)?;
    let mut other = if study { proposals.clone() } else { Vec::new() };
    for (proposal, end) in other.iter_mut().zip(extra) {
        check(stop)?;
        if let Some(end) = end {
            proposal.offset = end;
        }
    }
    let mut third = other.clone();
    for (proposal, end) in third.iter_mut().zip(slow) {
        check(stop)?;
        if let Some(end) = end {
            proposal.offset = end;
        }
    }
    let mut fourth = third.clone();
    for (proposal, end) in fourth.iter_mut().zip(gentle) {
        check(stop)?;
        if let Some(end) = end {
            proposal.offset = end;
        }
    }
    Ok(StudyProposals {
        v1: proposals,
        v2: other,
        v3: third,
        v4: fourth,
        decisions,
    })
}

/// Apply a validated experimental result only after checking the entire
/// batch; callers can choose velocity and duration independently. No
/// partial mutation if cancelled or a proposal is malformed.
pub fn apply(
    song: &mut Stitched,
    proposals: &[Proposal],
    velocity: bool,
    duration: bool,
    stop: &AtomicBool,
) -> Result<Summary, String> {
    check(stop)?;
    if proposals.len() != song.notes.len() || proposals.len() > LIMIT {
        return Err(INVALID.into());
    }
    let mut summary = Summary {
        examined: proposals.len(),
        eligible_attacks: 0,
        velocity_changed: 0,
        offset_changed: 0,
    };
    for (i, (event, p)) in song.notes.iter().zip(proposals).enumerate() {
        check(stop)?;
        let n = event.note;
        if p.index != i
            || !(n.start < p.offset && p.offset <= n.end)
            || n.end - p.offset > 0.200001
            || n.end - p.offset > 0.25 * (n.end - n.start) + 1e-9
            || !(1..=127).contains(&p.velocity)
            || p.attack_level
                .is_some_and(|v| !v.is_finite() || v < MIN_ATTACK)
            || (p.attack_level.is_none() && (p.offset != n.end || p.velocity != n.velocity))
            || (event.drum
                && (p.offset != n.end || p.velocity != n.velocity || p.attack_level.is_some()))
        {
            return Err(INVALID.into());
        }
        summary.eligible_attacks += usize::from(p.attack_level.is_some());
        summary.velocity_changed += usize::from(velocity && p.velocity != n.velocity);
        summary.offset_changed += usize::from(duration && p.offset != n.end);
    }
    check(stop)?;
    for (event, p) in song.notes.iter_mut().zip(proposals) {
        if velocity {
            event.note.velocity = p.velocity;
        }
        if duration {
            event.note.end = p.offset;
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Note, dettato::Event};
    use std::{f64::consts::TAU, sync::atomic::Ordering};

    fn event(on: f64, off: f64, pitch: u8, drum: bool) -> Event {
        Event {
            note: Note {
                start: on,
                end: off,
                pitch,
                velocity: 115,
            },
            program: 0,
            drum,
            name: None,
        }
    }

    fn fixture(gain: f64) -> (Vec<f32>, Stitched) {
        let mut pcm = vec![0.; 3 * RATE];
        let mut notes = Vec::new();
        for (i, amplitude) in [0.08, 0.16, 0.32].into_iter().enumerate() {
            let on = 0.2 + i as f64 * 0.8;
            let off = on + 0.4;
            let start = (on * RATE as f64).round() as usize;
            let count = (0.4 * RATE as f64).round() as usize;
            for (k, dst) in pcm[start..start + count].iter_mut().enumerate() {
                let phase = TAU * 440. * k as f64 / RATE as f64;
                *dst = (gain * amplitude * (phase.sin() + 0.35 * (2. * phase).sin())) as f32;
            }
            notes.push(event(on, off + 0.1, 69, false));
        }
        notes.push(event(2.7, 2.8, 36, true));
        (
            pcm,
            Stitched {
                notes,
                duration: 3.,
                duplicates: 0,
                continuations: 0,
            },
        )
    }

    #[test]
    fn harmonic_plan_matches_scalar_for_all_pitches_and_tunings() {
        let mut power = vec![0.; N / 2 + 1];
        for cents in [-50., -12.25, 0., 17.5, 50.] {
            for seed in 0..5 {
                for (i, v) in power.iter_mut().enumerate() {
                    *v = ((i * 23 + seed * 13) % 127) as f32 * seed as f32;
                }
                for pitch in 0..=127 {
                    let a = sample_scalar(&power, pitch, cents);
                    let b = HarmonicPlan::new(pitch, cents).sample(&power);
                    assert_eq!(a.level.to_bits(), b.level.to_bits());
                    assert_eq!(a.contrast.to_bits(), b.contrast.to_bits());
                }
            }
        }
    }

    #[test]
    #[ignore = "explicit same-runner acoustic microbenchmark"]
    fn measured_acoustic_plan_comparison() {
        use std::{hint::black_box, time::Instant};
        let powers = (0..128)
            .map(|seed| {
                (0..N / 2 + 1)
                    .map(|i| ((i * 23 + seed * 13) % 127) as f32)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let plans = (21..=108)
            .map(|pitch| HarmonicPlan::new(pitch, 13.25))
            .collect::<Vec<_>>();
        let run = |planned| {
            let mut checksum = 0u64;
            for power in &powers {
                for (i, plan) in plans.iter().enumerate() {
                    let s = if planned {
                        black_box(plan).sample(black_box(power))
                    } else {
                        sample_scalar(black_box(power), i as u8 + 21, 13.25)
                    };
                    checksum = checksum.wrapping_add(s.level.to_bits());
                    checksum = checksum.wrapping_add(s.contrast.to_bits());
                }
            }
            black_box(checksum)
        };
        assert_eq!(run(true), run(false));
        let mut old = Vec::new();
        let mut new = Vec::new();
        for trial in 0..6 {
            for planned in [trial % 2 == 0, trial % 2 != 0] {
                let start = Instant::now();
                for _ in 0..8 {
                    black_box(run(planned));
                }
                let us = start.elapsed().as_micros();
                if planned {
                    new.push(us);
                } else {
                    old.push(us);
                }
            }
        }
        old.sort_unstable();
        new.sort_unstable();
        println!(
            "M1_DETTATO_ACOUSTIC_PLAN old_us={} planned_us={} frames=128 pitches=88 repeats=8",
            (old[2] + old[3]) / 2,
            (new[2] + new[3]) / 2
        );
    }

    #[test]
    fn indexed_interference_matches_scan_with_ties_self_exclusion_and_boundaries() {
        let stop = AtomicBool::new(false);
        let mut notes = vec![
            event(0.2, 0.8, 60, false),
            event(0.2, 0.8, 60, false),
            event(0.8, 1.0, 72, false),
            event(0.4, 0.6, 36, true),
        ];
        for i in 0..128 {
            let on = ((i * 17) % 53) as f64 * 0.025;
            notes.push(event(
                on,
                on + 0.025 * (1 + i % 13) as f64,
                (i * 19 % 128) as u8,
                i % 17 == 0,
            ));
        }
        notes.reverse();
        let song = Stitched {
            notes,
            duration: 2.,
            duplicates: 0,
            continuations: 0,
        };
        let indexed = ConflictIndex::new(&song, &stop).unwrap();
        for (i, event) in song.notes.iter().enumerate() {
            for k in 0..81 {
                let from = k as f64 * 0.025;
                let to = from + (i % 5) as f64 * 0.025;
                assert_eq!(
                    indexed
                        .conflict(i, event.note.pitch, from, to, &stop)
                        .unwrap(),
                    conflict_scalar(&song, i, from, to, &stop).unwrap()
                );
            }
        }
        let solo = Stitched {
            notes: vec![event(0.2, 0.8, 60, false)],
            ..song
        };
        let indexed = ConflictIndex::new(&solo, &stop).unwrap();
        assert!(!indexed.conflict(0, 60, 0.1, 0.9, &stop).unwrap());
        stop.store(true, Ordering::Release);
        assert_eq!(
            indexed.conflict(0, 60, 0.1, 0.9, &stop).unwrap_err(),
            crate::CANCELLED
        );
    }

    #[test]
    fn decision_receipt_partitions_notes_and_includes_every_release_edit() {
        let stop = AtomicBool::new(false);
        let (pcm, mut song) = fixture(1.);
        song.notes.push(event(2.7, 2.8, 10, false));
        let silence = vec![0.; pcm.len()];
        for source in [&pcm[..], &silence[..]] {
            let study = propose_study(source, RATE as u32, 0., &song, &stop).unwrap();
            let counts = study.decisions.counts().collect::<BTreeMap<_, _>>();
            assert_eq!(counts.values().sum::<usize>(), song.notes.len());
            assert_eq!(counts["drum"], 1);
            assert_eq!(counts["unsupported_pitch"], 1);
            let mut expected = 0;
            for (name, proposals) in [
                ("v1", &study.v1),
                ("v2", &study.v2),
                ("v3", &study.v3),
                ("v4", &study.v4),
            ] {
                expected += counts[name];
                let mut changed = song.clone();
                let receipt = apply(&mut changed, proposals, false, true, &stop).unwrap();
                assert_eq!(receipt.offset_changed, expected);
            }
        }
    }

    #[test]
    fn local_damping_requires_a_real_slope_change_and_right_support() {
        let make = |edge: bool, gain: f64| {
            (0..120)
                .map(|i| {
                    let time = i as f64 * STEP;
                    let level = gain
                        * (-2.0 * time
                            - if edge {
                                14. * (time - 0.65).max(0.)
                            } else {
                                0.
                            })
                        .exp();
                    Sample {
                        level,
                        contrast: 0.95,
                    }
                })
                .collect::<Vec<_>>()
        };
        let sharp = make(true, 1.);
        let found = damped_release(&sharp, 0.1, 0.79, 0.8).unwrap();
        // The exact hinge must win, not an earlier window favored
        // by total-variance normalization.
        assert!((found - 0.65).abs() <= 0.010001, "{found}");
        assert_eq!(
            damped_release(&make(true, 0.25), 0.1, 0.79, 0.2),
            Some(found)
        );
        assert!(damped_release(&make(false, 1.), 0.1, 0.79, 0.8).is_none());
        // The same strong acoustic edge is too close to an existing
        // release to warrant a correction at this FFT resolution.
        assert!(damped_release(&sharp, 0.1, 0.69, 0.8).is_none());
        assert!(damped_release(&sharp[..66], 0.1, 0.79, 0.8).is_none());
        let noisy: Vec<_> = sharp
            .iter()
            .map(|s| Sample {
                contrast: 0.1,
                ..*s
            })
            .collect();
        assert!(damped_release(&noisy, 0.1, 0.79, 0.8).is_none());
    }

    #[test]
    fn slow_damping_needs_two_consistent_edges_and_keeps_the_edit_cap() {
        let make = |slope: f64, gain: f64| {
            (0..120)
                .map(|i| {
                    let t = i as f64 * STEP;
                    Sample {
                        level: gain * (-1.6 * t - slope * (t - 0.55).max(0.)).exp(),
                        contrast: 0.95,
                    }
                })
                .collect::<Vec<_>>()
        };
        let edge = make(4., 1.);
        let end = slow_release(&edge, 0.1, 0.8, 0.8, 1.19).unwrap();
        assert!((end - 0.625).abs() < 1e-6, "{end}");
        assert_eq!(
            slow_release(&make(4., 0.25), 0.1, 0.8, 0.2, 1.19),
            Some(end)
        );
        assert!(slow_release(&make(0., 1.), 0.1, 0.8, 0.8, 1.19).is_none());
        assert!(slow_release(&edge, 0.1, 0.62, 0.8, 1.19).is_none());
        assert!(slow_release(&edge[..61], 0.1, 0.8, 0.8, 0.60).is_none());
        let crowded = edge
            .iter()
            .map(|s| Sample {
                contrast: 0.1,
                ..*s
            })
            .collect::<Vec<_>>();
        assert!(slow_release(&crowded, 0.1, 0.8, 0.8, 1.19).is_none());
    }

    #[test]
    fn gentle_release_distinguishes_a_weak_hinge_from_smooth_curvature() {
        let make = |kind: usize, gain: f64| {
            (0..160)
                .map(|i| {
                    let t = i as f64 * STEP;
                    let extra = match kind {
                        0 => -2.5 * (t - 0.65).max(0.),
                        1 => -1.5 * t * t,
                        2 => -0.15 * (((t - 0.65) / 0.06).exp()).ln_1p(),
                        _ => 0.,
                    };
                    Sample {
                        level: gain * (-1.6 * t + extra).exp(),
                        contrast: 0.95,
                    }
                })
                .collect::<Vec<_>>()
        };
        let edge = make(0, 1.);
        let end = gentle_release(&edge, 0.1, 0.92, 0.8, 1.59).unwrap();
        assert!((end - 0.72).abs() < 1e-6, "{end}");
        assert_eq!(
            gentle_release(&make(0, 0.25), 0.1, 0.92, 0.2, 1.59),
            Some(end)
        );
        for kind in 1..=3 {
            assert!(gentle_release(&make(kind, 1.), 0.1, 0.92, 0.8, 1.59).is_none());
        }
        assert!(gentle_release(&edge, 0.1, 0.71, 0.8, 1.59).is_none());
        assert!(gentle_release(&edge[..70], 0.1, 0.92, 0.8, 0.69).is_none());
    }

    #[test]
    fn paired_study_keeps_v1_and_preserves_all_identity_fields() {
        let stop = AtomicBool::new(false);
        let (pcm, song) = fixture(1.);
        let ordinary = propose(&pcm, RATE as u32, 0., &song, &stop).unwrap();
        let study = propose_study(&pcm, RATE as u32, 0., &song, &stop).unwrap();
        let (v1, v2) = propose_pair(&pcm, RATE as u32, 0., &song, &stop).unwrap();
        assert_eq!(study.v1, v1);
        assert_eq!(study.v2, v2);
        assert_eq!(ordinary, v1);
        assert!(study.v3.iter().zip(&v2).all(|(a, b)| a.index == b.index
            && a.velocity == b.velocity
            && a.attack_level == b.attack_level
            && a.offset <= b.offset));
        let mut third = song.clone();
        apply(&mut third, &study.v3, false, true, &stop).unwrap();
        assert_eq!(third.notes[3], song.notes[3]);
        assert!(
            study
                .v4
                .iter()
                .zip(&study.v3)
                .all(|(a, b)| a.index == b.index
                    && a.velocity == b.velocity
                    && a.attack_level == b.attack_level
                    && a.offset <= b.offset)
        );
        let mut fourth = song.clone();
        apply(&mut fourth, &study.v4, false, true, &stop).unwrap();
        assert_eq!(fourth.notes[3], song.notes[3]);
        assert_eq!(v1.len(), v2.len());
        assert!(v1.iter().zip(&v2).all(|(a, b)| a.index == b.index
            && a.velocity == b.velocity
            && a.attack_level == b.attack_level));
        let mut experiment = song.clone();
        apply(&mut experiment, &v2, false, true, &stop).unwrap();
        for (original, changed) in song.notes.iter().zip(&experiment.notes) {
            assert_eq!(original.note.start, changed.note.start);
            assert_eq!(original.note.pitch, changed.note.pitch);
            assert_eq!(original.note.velocity, changed.note.velocity);
            assert_eq!(original.program, changed.program);
            assert_eq!(original.drum, changed.drum);
        }
        assert_eq!(experiment.notes[3], song.notes[3]);
    }

    #[test]
    fn relative_dynamics_gain_invariance_and_conservative_release() {
        let stop = AtomicBool::new(false);
        let (pcm, mut song) = fixture(1.);
        let (quiet, _) = fixture(0.25);
        let a = propose(&pcm, RATE as u32, 0., &song, &stop).unwrap();
        let b = propose(&quiet, RATE as u32, 0., &song, &stop).unwrap();
        assert!(a[..3].windows(2).all(|w| w[0].velocity < w[1].velocity));
        for (i, (p, q)) in a[..3].iter().zip(&b).enumerate() {
            assert_eq!(p.velocity, q.velocity);
            assert!((p.offset - q.offset).abs() < 1e-8);
            assert!((p.offset - (song.notes[i].note.start + 0.4)).abs() < 0.055);
        }
        let drum = song.notes[3].note;
        let onsets: Vec<_> = song.notes.iter().map(|e| e.note.start).collect();
        let receipt = apply(&mut song, &a, true, true, &stop).unwrap();
        assert_eq!(receipt.eligible_attacks, 3);
        assert_eq!(receipt.offset_changed, 3);
        assert_eq!(receipt.velocity_changed, 3);
        assert_eq!(song.notes[3].note, drum);
        assert_eq!(
            onsets,
            song.notes.iter().map(|e| e.note.start).collect::<Vec<_>>()
        );
        let midi = song.midi().unwrap().unwrap();
        assert_eq!(
            pianino_midi::parse(&midi.transcription)
                .unwrap()
                .notes
                .len(),
            4
        );
    }

    #[test]
    fn silence_interference_cancel_and_invalid_proposals_do_not_edit() {
        let stop = AtomicBool::new(false);
        let (pcm, mut song) = fixture(1.);
        let silent = propose(&vec![0.; pcm.len()], RATE as u32, 0., &song, &stop).unwrap();
        assert!(
            silent
                .iter()
                .all(|p| p.attack_level.is_none() && p.velocity == 115)
        );
        song.notes.push(event(0.2, 0.8, 81, false));
        let crowded = propose(&pcm, RATE as u32, 0., &song, &stop).unwrap();
        assert_eq!(crowded[0].attack_level, None);
        let mut invalid = crowded.clone();
        invalid[0].offset = 0.;
        let before: Vec<_> = song.notes.iter().map(|e| e.note).collect();
        assert!(apply(&mut song, &invalid, true, true, &stop).is_err());
        assert_eq!(
            before,
            song.notes.iter().map(|e| e.note).collect::<Vec<_>>()
        );
        stop.store(true, Ordering::Release);
        assert_eq!(
            propose(&pcm, RATE as u32, 0., &song, &stop).unwrap_err(),
            crate::CANCELLED
        );
        assert_eq!(
            apply(&mut song, &crowded, true, true, &stop).unwrap_err(),
            crate::CANCELLED
        );
    }
}
