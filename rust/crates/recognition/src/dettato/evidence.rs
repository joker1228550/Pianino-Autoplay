//! Evidence feature extraction for Dettato 2.0.1 (KobiMusic 097b0bd,
//! Apache-2.0, evidence/features.py). No learned repairer yet.
//! Each note receives 33 map/spread values and two quantized 368-vectors.
use super::{
    INVALID, check,
    half::{pack, unpack},
    taps::Tap,
    transcriber::{Candidate, Frame},
};
use std::sync::atomic::AtomicBool;

pub const CHANNELS: usize = 368;
pub const FEATURES: usize = 769;
const MAX_NOTES: usize = 200_000;
const HOP: f64 = 0.02;

#[derive(Clone, Copy)]
struct Bounds {
    lane: usize,
    start: usize,
    end: usize,
    own: usize,
}

fn bounds(note: &Candidate, frames: usize) -> Result<Bounds, String> {
    if !(21..=108).contains(&note.pitch)
        || !matches!(note.slot, 1 | 2)
        || !note.start.is_finite()
        || !note.end.is_finite()
        || note.end <= note.start
        || !(-HOP..=(25. + HOP)).contains(&note.start)
        || !(0.0..=(25. + HOP)).contains(&note.end)
        || !(0.0..=1.).contains(&note.confidence)
    {
        return Err(INVALID.into());
    }
    let start = (note.start / HOP)
        .round_ties_even()
        .clamp(0., (frames - 1) as f64) as usize;
    let end = (note.end / HOP)
        .round_ties_even()
        .clamp((start + 1) as f64, frames as f64) as usize;
    Ok(Bounds {
        lane: usize::from(note.pitch - 21),
        start,
        end,
        own: usize::from(note.slot - 1) * 3,
    })
}

fn map_values(maps: &[Frame], b: Bounds) -> [f32; 31] {
    let n = maps.len();
    let Bounds {
        lane,
        start: a,
        end: z,
        own,
    } = b;
    let other = 3 - own;
    let span = z - a;
    let read = |t: isize, h: usize, p: usize| maps[t.clamp(0, n as isize - 1) as usize][h][p];
    let a = a as isize;
    let mut out = [0.; 31];
    for (j, d) in (-2..=2).enumerate() {
        out[j] = read(a + d, own, lane);
    }
    for (j, v) in out[5..13].iter_mut().enumerate() {
        *v = read(a + (j * span / 8) as isize, own + 1, lane);
    }
    for (j, d) in [1, 3, 6, 12].into_iter().enumerate() {
        out[13 + j] = read(z as isize - 1 + d, own + 1, lane);
    }
    out[17] = (1..=5)
        .map(|k| {
            if a >= k {
                read(a - k, own + 1, lane)
            } else {
                0.
            }
        })
        .fold(0., f32::max);
    let mut offset = None;
    for (i, row) in maps
        .iter()
        .enumerate()
        .take((z + 12).min(n))
        .skip(b.start + 1)
    {
        let p = row[own + 2][lane];
        if offset.is_none_or(|(_, max)| p > max) {
            offset = Some((i, p));
        }
    }
    if let Some((i, p)) = offset {
        out[18] = p;
        out[19] = ((i - b.start) as f32 / span as f32).min(2.);
    }
    out[20] = read(z as isize - 1, own + 2, lane);
    out[21] = (-1..=1)
        .map(|d| read(a + d, other, lane))
        .fold(0., f32::max);
    out[22] = read(a, other + 1, lane);
    out[23] = (0..4)
        .map(|j| read(a + (j * span / 4) as isize, other + 1, lane))
        .sum::<f32>()
        / 4.;
    out[24] = if own == 3 { 1. } else { 0. };
    for (j, d) in [-1, 1, -12, 12, 19, 24].into_iter().enumerate() {
        if let Some(p) = lane.checked_add_signed(d).filter(|&p| p < 88) {
            out[25 + j] = (-1..=1).map(|d| read(a + d, 0, p)).fold(0., f32::max);
        }
    }
    out
}

fn standardise(values: &[f32; CHANNELS], output: &mut [f32]) -> Result<f32, String> {
    let mean = (values.iter().map(|&v| f64::from(v)).sum::<f64>() / CHANNELS as f64) as f32;
    let variance = values
        .iter()
        .map(|&v| f64::from((v - mean) * (v - mean)))
        .sum::<f64>()
        / CHANNELS as f64;
    let sd = (variance as f32).sqrt() + 1e-6;
    for (dst, &x) in output.iter_mut().zip(values) {
        let q = (((x - mean) / sd).clamp(-3.96, 3.96) * 32.).round_ties_even() as i8;
        *dst = f32::from(q) / 32.;
    }
    Ok(unpack(pack(sd.ln())?))
}

/// Emits row-aligned evidence via the original candidate index. Lanes
/// are visited in pitch order so one prefix buffer suffices, even for
/// many overlapping notes. The callback must use the supplied index
/// rather than assuming output order. No unbounded N x 769 allocation.
pub fn extract(
    maps: &[Frame],
    hidden: &Tap,
    notes: &[Candidate],
    stop: &AtomicBool,
    mut accept: impl FnMut(usize, &[f32; FEATURES]) -> Result<(), String>,
) -> Result<(), String> {
    check(stop)?;
    let frames = maps.len();
    if !(1..=1250).contains(&frames)
        || hidden.shape() != [frames, 88, CHANNELS]
        || notes.len() > MAX_NOTES
    {
        return Err(INVALID.into());
    }
    for frame in maps {
        check(stop)?;
        if !frame.as_flattened().iter().all(|p| (0.0..=1.).contains(p)) {
            return Err(INVALID.into());
        }
    }
    let mut groups: [Vec<(usize, Bounds)>; 88] = std::array::from_fn(|_| Vec::new());
    for (i, note) in notes.iter().enumerate() {
        check(stop)?;
        let b = bounds(note, frames)?;
        groups[b.lane].push((i, b));
    }
    let mut prefix = vec![[0f32; CHANNELS]; frames + 1];
    let mut running = [0f64; CHANNELS];
    for (lane, group) in groups.iter().enumerate() {
        if group.is_empty() {
            continue;
        }
        running.fill(0.);
        for t in 0..frames {
            check(stop)?;
            let row = hidden.row_bits(t, lane).ok_or(INVALID)?;
            for (c, &v) in row.iter().enumerate() {
                running[c] += f64::from(unpack(v));
                prefix[t + 1][c] = running[c] as f32;
            }
        }
        for &(i, b) in group {
            check(stop)?;
            let raw = map_values(maps, b);
            let mut out = [0.; FEATURES];
            for (dst, v) in out[..31].iter_mut().zip(raw) {
                *dst = unpack(pack(v)?);
            }
            let bits = hidden.row_bits(b.start, lane).ok_or(INVALID)?;
            let at = std::array::from_fn(|c| unpack(bits[c]));
            let mean = std::array::from_fn(|c| {
                (prefix[b.end][c] - prefix[b.start][c]) / (b.end - b.start) as f32
            });
            out[31] = standardise(&at, &mut out[33..33 + CHANNELS])?;
            out[32] = standardise(&mean, &mut out[33 + CHANNELS..])?;
            accept(i, &out)?;
        }
    }
    check(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(values: &[f32]) -> String {
        let bytes: Vec<_> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        pianino_midi::project_file::sha256(&bytes)
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect()
    }

    #[test]
    fn edge_notes_and_second_voice_match_numpy_torch_evidence() {
        let stop = AtomicBool::new(false);
        let maps: Vec<Frame> = (0..20)
            .map(|t| {
                std::array::from_fn(|h| {
                    std::array::from_fn(|l| ((t * 3 + h * 7 + l * 5) % 17) as f32 / 16.)
                })
            })
            .collect();
        let hidden = Tap::from_values(20, CHANNELS, |t, l, c| {
            (((t * 13 + l * 5 + c * 7) % 67) as f32 - 33.) / 16.
        })
        .unwrap();
        // Deliberately not sorted by pitch: callback receives source index.
        let notes = [
            Candidate {
                start: 0.35,
                end: 0.50,
                pitch: 108,
                confidence: 0.8,
                slot: 1,
            },
            Candidate {
                start: -0.01,
                end: 0.075,
                pitch: 21,
                confidence: 0.8,
                slot: 1,
            },
            Candidate {
                start: 0.075,
                end: 0.255,
                pitch: 45,
                confidence: 0.8,
                slot: 2,
            },
        ];
        let expected = [
            "1c3d91860cff440b05212d87af6d8d8047d52b7ca0ac22c8b0f22ed14e8b6b5a",
            "07cc98c03e7b0511b2f59740b0ba652c411ec1e90a4bf6696137cac285940b57",
            "514bd39237cb0d188ac1b0b2cd9e7f7de1bf2f7ad985a5a4e807b4be315f43cd",
        ];
        let mut order = Vec::new();
        extract(&maps, &hidden, &notes, &stop, |i, row| {
            order.push(i);
            assert_eq!(hash(row), expected[i]);
            Ok(())
        })
        .unwrap();
        assert_eq!(order, [1, 2, 0]);
        let bad = [Candidate {
            start: 0.,
            end: 0.1,
            pitch: 20,
            confidence: 0.8,
            slot: 1,
        }];
        assert!(extract(&maps, &hidden, &bad, &stop, |_, _| unreachable!()).is_err());
        let mut cancelled = 0;
        assert!(
            extract(&maps, &hidden, &notes, &stop, |_, _| {
                cancelled += 1;
                stop.store(true, std::sync::atomic::Ordering::Release);
                Ok(())
            })
            .is_err()
        );
        assert_eq!(cancelled, 1);
    }
}
