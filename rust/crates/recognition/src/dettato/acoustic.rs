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
fn sample(power: &[f32], pitch: u8, cents: f64) -> Sample {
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

fn frame(time: f64, len: usize) -> usize {
    ((time / STEP).round().max(0.) as usize).min(len - 1)
}

/// Same-pitch, adjacent-pitch and shared low harmonic interference is
/// not identifiable from this simple envelope. Abstain in that region.
fn interferes(a: u8, b: u8) -> bool {
    let d = a.abs_diff(b);
    d <= 1 || matches!(d, 12 | 19 | 24 | 28 | 31 | 36)
}

fn conflict(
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
    let mut levels = BTreeMap::<u8, Vec<Sample>>::new();
    let mut proposals = Vec::with_capacity(song.notes.len());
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
            levels.entry(n.pitch).or_default();
        }
    }
    if levels.is_empty() {
        return Ok(proposals);
    }
    let mono = resample::convert(pcm, f64::from(rate), RATE as f64, stop)?;
    let fft = spectral::Fft::new(N)?;
    let mut scratch = fft.scratch();
    let mut power = vec![0.; fft.bins()];
    for center in (0..=mono.len()).step_by(HOP) {
        check(stop)?;
        fft.centered_power(&mono, center, &mut scratch, &mut power, stop)?;
        for (&pitch, envelope) in &mut levels {
            envelope.push(sample(&power, pitch, cents));
        }
    }
    // The pitch envelopes are shared between all events, never recomputed
    // for each note. Group dynamics only on reliable attacks of one GM
    // program; no inference across different instruments.
    let mut groups = BTreeMap::<u8, Vec<(usize, f64)>>::new();
    for (event, proposal) in song.notes.iter().zip(&mut proposals) {
        check(stop)?;
        let n = event.note;
        if event.drum {
            continue;
        }
        let Some(envelope) = levels.get(&n.pitch) else {
            continue;
        };
        if conflict(
            song,
            proposal.index,
            (n.start - 0.03).max(0.),
            (n.start + 0.19).min(n.end),
            stop,
        )? {
            continue;
        }
        let Some(level) = attack(envelope, n.start, n.end) else {
            continue;
        };
        proposal.attack_level = Some(level);
        groups
            .entry(event.program)
            .or_default()
            .push((proposal.index, level));
        if !conflict(
            song,
            proposal.index,
            (n.end - 0.30).max(n.start),
            n.end + 0.10,
            stop,
        )? {
            if let Some(end) = earlier_release(envelope, n.start, n.end, level) {
                proposal.offset = end;
            }
        }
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
    Ok(proposals)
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
