//! Dettato 2.0.1 grouper/core.py input stages, KobiMusic 097b0bd,
//! Apache-2.0. Consume alternate-stride maps and taps from the one
//! transcriber pass. No learned grouping or instrument assignments here.
use super::{
    INVALID, check,
    evidence::CHANNELS,
    half::{pack, unpack},
    repair::Repaired,
    taps::Tap,
    transcriber::{Candidate, Frame, RATE},
};
use pianino_midi::legacy::JsonReader;
use std::{ops::Range, sync::atomic::AtomicBool};

const MAX_NOTES: usize = 200_000;
const MAX_WINDOW: usize = 4096;
const HOP: f64 = 0.02;

#[derive(Debug)]
pub struct Row {
    pub source: usize,
    pub meta: [f32; 12],
    pub quantized: [[i8; CHANNELS]; 3],
    pub scales: [u16; 3],
}

impl Row {
    /// Reference collate stores dequantised features in binary16.
    pub fn model_taps(&self) -> Result<[[u16; CHANNELS]; 3], String> {
        let mut out = [[0; CHANNELS]; 3];
        for ((row, q), &scale) in out.iter_mut().zip(&self.quantized).zip(&self.scales) {
            for (dst, &x) in row.iter_mut().zip(q) {
                *dst = pack(f32::from(x) * unpack(scale))?;
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Copy)]
struct Note {
    source: usize,
    on: f64,
    off: f64,
    pitch: u8,
    slot: u8,
}

fn slots(
    notes: &[Repaired],
    transcribed: &[Candidate],
    stop: &AtomicBool,
) -> Result<Vec<Note>, String> {
    check(stop)?;
    if notes.len() > MAX_NOTES || transcribed.len() > MAX_NOTES {
        return Err(INVALID.into());
    }
    let mut lanes: [Vec<(f64, usize, u8)>; 128] = std::array::from_fn(|_| Vec::new());
    for (i, n) in transcribed.iter().enumerate() {
        check(stop)?;
        if !(21..=108).contains(&n.pitch)
            || !matches!(n.slot, 1 | 2)
            || !(-HOP..=25.02).contains(&n.start)
        {
            return Err(INVALID.into());
        }
        lanes[usize::from(n.pitch)].push((n.start, i, n.slot - 1));
    }
    for lane in &mut lanes {
        lane.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // NumPy argmin uses the first source row for equal onsets.
        lane.dedup_by(|a, b| a.0 == b.0);
    }
    let mut out = Vec::with_capacity(notes.len());
    for (source, n) in notes.iter().enumerate() {
        check(stop)?;
        if n.pitch > 127
            || !(-HOP..=25.02).contains(&n.on)
            || !(0.0..=1800.).contains(&n.off)
            || n.off <= n.on
        {
            return Err(INVALID.into());
        }
        let lane = &lanes[usize::from(n.pitch)];
        let pos = lane.partition_point(|x| x.0 < n.on);
        let mut best: Option<(f64, usize, u8)> = None;
        for r in [pos.checked_sub(1).and_then(|i| lane.get(i)), lane.get(pos)]
            .into_iter()
            .flatten()
        {
            let distance = (r.0 - n.on).abs();
            if distance <= 0.1
                && best.is_none_or(|b| distance < b.0 || (distance == b.0 && r.1 < b.1))
            {
                best = Some((distance, r.1, r.2));
            }
        }
        out.push(Note {
            source,
            on: n.on,
            off: n.off.max(n.on + HOP),
            pitch: n.pitch,
            slot: best.map_or(0, |r| r.2),
        });
    }
    out.sort_by(|a, b| a.on.total_cmp(&b.on).then(a.pitch.cmp(&b.pitch)));
    Ok(out)
}

fn quantize(row: &[f32; CHANNELS]) -> Result<([i8; CHANNELS], u16), String> {
    if !row.iter().all(|v| v.is_finite()) {
        return Err(INVALID.into());
    }
    let scale = row.iter().fold(1e-6f32, |m, v| m.max(v.abs())) / 127.;
    let q = row.map(|v| (v / scale).round_ties_even().clamp(-127., 127.) as i8);
    Ok((q, pack(scale)?))
}

/// Visit sorted repaired notes, retaining their original source index.
/// Three taps use H at onset, H over <=50 frames, and S over <=10.
/// Only the current feature row plus two probability prefixes is allocated.
pub fn gather(
    maps: &[Frame],
    hidden: &Tap,
    stem: &Tap,
    notes: &[Repaired],
    alternate_candidates: &[Candidate],
    stop: &AtomicBool,
    mut accept: impl FnMut(Row) -> Result<(), String>,
) -> Result<(), String> {
    check(stop)?;
    let frames = maps.len();
    if !(1..=1250).contains(&frames)
        || hidden.shape() != [frames, 88, CHANNELS]
        || stem.shape() != [frames, 88, CHANNELS]
    {
        return Err(INVALID.into());
    }
    let sorted = slots(notes, alternate_candidates, stop)?;
    let mut prefix = vec![[[0f32; 88]; 2]; frames + 1];
    let mut running = [[0f64; 88]; 2];
    for (i, f) in maps.iter().enumerate() {
        check(stop)?;
        if !f.as_flattened().iter().all(|p| (0.0..=1.).contains(p)) {
            return Err(INVALID.into());
        }
        for (voice, head) in [1, 4].into_iter().enumerate() {
            for (p, sum) in running[voice].iter_mut().enumerate() {
                *sum += f64::from(f[head][p]);
                prefix[i + 1][voice][p] = *sum as f32;
            }
        }
    }
    for n in sorted {
        check(stop)?;
        let lane = usize::from(n.pitch.saturating_sub(21)).min(87);
        let a = (n.on / HOP)
            .round_ties_even()
            .clamp(0., (frames - 1) as f64) as usize;
        let b = (n.off / HOP).ceil().clamp((a + 1) as f64, frames as f64) as usize;
        let mx = |head: usize, i: usize| {
            [i.saturating_sub(1), i, (i + 1).min(frames - 1)]
                .into_iter()
                .map(|t| maps[t][head][lane])
                .fold(0., f32::max)
        };
        let mean = |v: usize| (prefix[b][v][lane] - prefix[a][v][lane]) / (b - a) as f32;
        let meta = [
            n.on as f32,
            n.off as f32,
            f32::from(n.pitch),
            f32::from(n.slot),
            mx(0, a),
            mx(3, a),
            maps[a][1][lane],
            maps[a][4][lane],
            mean(0),
            mean(1),
            mx(2, b - 1),
            mx(5, b - 1),
        ];
        let at = hidden.row_bits(a, lane).ok_or(INVALID)?;
        let mut quantized = [[0; CHANNELS]; 3];
        let mut scales = [0; 3];
        (quantized[0], scales[0]) = quantize(&std::array::from_fn(|i| unpack(at[i])))?;
        for (i, (tap, cap)) in [(hidden, 50), (stem, 10)].into_iter().enumerate() {
            let end = b.min(a + cap);
            let mut avg = [0f32; CHANNELS];
            for t in a..end {
                check(stop)?;
                for (dst, &v) in avg.iter_mut().zip(tap.row_bits(t, lane).ok_or(INVALID)?) {
                    *dst += unpack(v);
                }
            }
            for v in &mut avg {
                *v /= (end - a) as f32;
            }
            (quantized[i + 1], scales[i + 1]) = quantize(&avg)?;
        }
        accept(Row {
            source: n.source,
            meta,
            quantized,
            scales,
        })?;
    }
    check(stop)
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    window: f64,
    hop_fraction: f64,
    max_notes: usize,
}

impl Config {
    pub fn window_seconds(self) -> f64 {
        self.window
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 16384 {
            return Err(INVALID.into());
        }
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        let mut c = Self {
            window: 0.,
            hop_fraction: 0.,
            max_notes: 0,
        };
        r.object(&["window_s", "window_hop", "max_notes"], |r, key| {
            match key {
                "window_s" => c.window = r.real()?,
                "window_hop" => c.hop_fraction = r.real()?,
                "max_notes" => c.max_notes = r.number()?.parse().map_err(|_| INVALID)?,
                _ => r.skip(0)?,
            }
            Ok(())
        })?;
        r.finish()?;
        if !(1.0..=24.).contains(&c.window)
            || !(0.05..=1.).contains(&c.hop_fraction)
            || !(4..=MAX_WINDOW).contains(&c.max_notes)
        {
            return Err(INVALID.into());
        }
        Ok(c)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub origin: f64,
    pub rows: Range<usize>,
}

/// Reference fixed/overcrowded window schedule. Two explicit edge
/// protections: negative refined attacks own time zero for scheduling;
/// supplemental jobs cover dense rows the reference stride could skip.
pub fn schedule(rows: &[Row], cfg: Config, stop: &AtomicBool) -> Result<Vec<Job>, String> {
    check(stop)?;
    if rows.len() > MAX_NOTES {
        return Err(INVALID.into());
    }
    let mut times = Vec::with_capacity(rows.len());
    for r in rows {
        check(stop)?;
        let on = f64::from(r.meta[0]);
        if !(-0.021..=25.021).contains(&on) || times.last().is_some_and(|&v| v > on.max(0.)) {
            return Err(INVALID.into());
        }
        times.push(on.max(0.));
    }
    let Some(&end) = times.last() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut covered = vec![false; times.len()];
    let hop = cfg.window * cfg.hop_fraction;
    let mut origin = 0.;
    while origin <= end {
        check(stop)?;
        let a = times.partition_point(|&t| t < origin);
        let b = times.partition_point(|&t| t < origin + cfg.window);
        let hi = b.min(a + cfg.max_notes);
        if hi > a {
            covered[a..hi].fill(true);
            out.push(Job {
                origin,
                rows: a..hi,
            });
        }
        if b == times.len() && hi == b {
            break;
        }
        origin = if b - a > cfg.max_notes {
            (origin + 0.25 * hop).max(times[a + cfg.max_notes / 2])
        } else {
            origin + hop
        };
    }
    // Preserve regular jobs unchanged; add only jobs for uncovered
    // notes. A dense unison at the same time must not vanish.
    let mut i = 0;
    while i < times.len() {
        check(stop)?;
        if covered[i] {
            i += 1;
            continue;
        }
        let origin = times[i];
        let hi = times
            .partition_point(|&t| t < origin + cfg.window)
            .min(i + cfg.max_notes);
        covered[i..hi].fill(true);
        out.push(Job {
            origin,
            rows: i..hi,
        });
        i = hi;
    }
    out.sort_by(|a, b| {
        a.origin
            .total_cmp(&b.origin)
            .then(a.rows.start.cmp(&b.rows.start))
    });
    check(stop)?;
    Ok(out)
}

pub struct Audio(Vec<i16>);

impl Audio {
    pub fn new(pcm: &[f32], stop: &AtomicBool) -> Result<Self, String> {
        super::spectral::validate_pcm(pcm, 1, stop)?;
        let mut data = Vec::with_capacity(pcm.len());
        for block in pcm.chunks(16384) {
            check(stop)?;
            data.extend(
                block
                    .iter()
                    .map(|&v| (v * 32768.).round_ties_even().clamp(-32768., 32767.) as i16),
            );
        }
        Ok(Self(data))
    }

    fn slice(&self, origin: f64, len: usize, stop: &AtomicBool) -> Result<Vec<f32>, String> {
        if len > 408_000 || !(-0.5..=25.021).contains(&origin) {
            return Err(INVALID.into());
        }
        let start = (origin * RATE as f64).round_ties_even() as isize;
        let mut out = vec![0.; len];
        let offset = start.checked_neg().unwrap_or(0).max(0) as usize;
        let lo = start.max(0) as usize;
        if offset < len && lo < self.0.len() {
            let count = (len - offset).min(self.0.len() - lo);
            for (dst, src) in out[offset..offset + count]
                .chunks_mut(16384)
                .zip(self.0[lo..lo + count].chunks(16384))
            {
                check(stop)?;
                for (v, &n) in dst.iter_mut().zip(src) {
                    *v = f32::from(n) / 32768.;
                }
            }
        }
        check(stop)?;
        Ok(out)
    }
}

pub struct Window {
    pub audio: Vec<f32>,
    pub notes: Vec<[f32; 12]>,
    pub taps: Vec<[[u16; CHANNELS]; 3]>,
    /// Only these leading rows correspond to real song notes. Smaller
    /// windows are repeated to four tokens, as in the Python reference.
    pub real_count: usize,
}

pub fn window(
    audio: &Audio,
    rows: &[Row],
    job: &Job,
    cfg: Config,
    stop: &AtomicBool,
) -> Result<Window, String> {
    check(stop)?;
    let src = rows.get(job.rows.clone()).ok_or(INVALID)?;
    if src.is_empty() || src.len() > cfg.max_notes || !(0.0..=25.021).contains(&job.origin) {
        return Err(INVALID.into());
    }
    let mut result = Window {
        audio: audio.slice(
            job.origin - 0.5,
            ((cfg.window + 1.5) * RATE as f64).round_ties_even() as usize,
            stop,
        )?,
        notes: Vec::with_capacity(src.len().max(4)),
        taps: Vec::with_capacity(src.len().max(4)),
        real_count: src.len(),
    };
    for i in 0..src.len().max(4) {
        check(stop)?;
        let r = &src[i % src.len()];
        let mut m = r.meta;
        if !m.iter().all(|v| v.is_finite())
            || f64::from(m[0]).max(0.) < job.origin
            || f64::from(m[0]) >= job.origin + cfg.window
            || m[1] <= m[0]
        {
            return Err(INVALID.into());
        }
        m[0] -= job.origin as f32;
        m[1] = (m[1] - job.origin as f32).min((cfg.window + 1.) as f32);
        result.notes.push(m);
        result.taps.push(r.model_taps()?);
    }
    Ok(result)
}

// Original nearest-voice and 20 ms indexing boundary tests; test-only.
#[cfg(test)]
#[path = "grouper/ulp_time_tests.rs"]
mod ulp_time_tests;

#[cfg(test)]
mod tests;
