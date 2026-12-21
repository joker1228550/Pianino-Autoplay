//! Grouper window reduction from Dettato 2.0.1 grouper/core.py,
//! KobiMusic 097b0bd, Apache-2.0. Keeps per-window FP16 observations for
//! the later tracklet decoder and a deterministic song-level average.
//! Track labels are evaluated only for explicitly supplied note groups.
use super::{
    INVALID, check,
    grouper::{self, Audio, Row, Window},
    grouper_model::{Model, Prediction},
    half::{pack, unpack},
    instruments::{self, COUNT},
};
use std::{ops::Range, sync::atomic::AtomicBool};

// Bound the owned reducer allocations, including simultaneous F64
// accumulators, final F32 output and all retained FP16 window rows.
// This is not a bound on the complete process or model working set.
const BUFFER_LIMIT: usize = 384 * 1024 * 1024;

pub struct WindowPrediction {
    pub origin: f64,
    pub rows: Range<usize>,
    pub probabilities: Vec<u16>,
    pub embeddings: Vec<u16>,
}

pub struct SongPredictions {
    pub probabilities: Vec<[f32; COUNT]>,
    pub embeddings: Vec<f32>,
    pub hidden: Vec<u16>,
    pub windows: Vec<WindowPrediction>,
    pub window_seconds: f64,
    hidden_width: usize,
    embedding_width: usize,
}

impl SongPredictions {
    pub(super) fn scope_empty(
        n: usize,
        d: usize,
        e: usize,
        window_seconds: f64,
    ) -> Result<Self, String> {
        if !(1..=384).contains(&d)
            || !(1..=128).contains(&e)
            || !(1.0..=24.).contains(&window_seconds)
        {
            return Err(INVALID.into());
        }
        reserve_bytes(n, 0, d, e)?;
        let mut probabilities = Vec::new();
        let mut embeddings = Vec::new();
        let mut hidden = Vec::new();
        probabilities.try_reserve_exact(n).map_err(|_| INVALID)?;
        embeddings
            .try_reserve_exact(n.checked_mul(e).ok_or(INVALID)?)
            .map_err(|_| INVALID)?;
        hidden
            .try_reserve_exact(n.checked_mul(d).ok_or(INVALID)?)
            .map_err(|_| INVALID)?;
        Ok(Self {
            probabilities,
            embeddings,
            hidden,
            windows: Vec::new(),
            window_seconds,
            hidden_width: d,
            embedding_width: e,
        })
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.hidden_width, self.embedding_width)
    }

    pub fn embedding(&self, i: usize) -> Option<&[f32]> {
        let a = i.checked_mul(self.embedding_width)?;
        self.embeddings.get(a..a.checked_add(self.embedding_width)?)
    }

    pub fn hidden(&self, i: usize) -> Option<&[u16]> {
        let a = i.checked_mul(self.hidden_width)?;
        self.hidden.get(a..a.checked_add(self.hidden_width)?)
    }
}

fn reserve_bytes(n: usize, visits: usize, d: usize, e: usize) -> Result<(), String> {
    // Individual dimensions are validated before the checked products.
    let song = n.checked_mul(12 * (COUNT + e) + 2 * d + 12);
    let windows = visits.checked_mul(2 * (COUNT + e));
    if song
        .zip(windows)
        .and_then(|(a, b)| a.checked_add(b))
        .is_none_or(|n| n > BUFFER_LIMIT)
    {
        return Err("Превышен лимит промежуточных данных Grouper".into());
    }
    Ok(())
}

fn valid(p: &Prediction, d: usize, e: usize) -> bool {
    p.hidden.len() == d
        && p.embedding.len() == e
        && p.keep_logit.is_finite()
        && p.probabilities.iter().all(|v| (0.0..=1.).contains(v))
        && (p.probabilities.iter().map(|&v| f64::from(v)).sum::<f64>() - 1.).abs() < 1e-4
        && p.hidden.iter().all(|v| v.is_finite())
        && p.embedding.iter().all(|v| v.is_finite())
        && p.embedding
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum::<f64>()
            <= 1.001
}

pub fn collect(
    audio: &Audio,
    rows: &[Row],
    config: grouper::Config,
    (d, e): (usize, usize),
    stop: &AtomicBool,
    mut predict: impl FnMut(&Window) -> Result<Vec<Prediction>, String>,
) -> Result<SongPredictions, String> {
    check(stop)?;
    if !(1..=384).contains(&d) || !(1..=128).contains(&e) {
        return Err(INVALID.into());
    }
    let n = rows.len();
    let jobs = grouper::schedule(rows, config, stop)?;
    let visits = jobs
        .iter()
        .try_fold(0usize, |acc, j| acc.checked_add(j.rows.len()))
        .ok_or(INVALID)?;
    reserve_bytes(n, visits, d, e)?;
    let mut probs = vec![[0f64; COUNT]; n];
    let mut embeddings = vec![0f64; n * e];
    let mut hidden = vec![0u16; n * d];
    let mut weight_sum = vec![0f64; n];
    let mut best = vec![-1f32; n];
    let mut windows = Vec::with_capacity(jobs.len());
    let seconds = config.window_seconds();
    for job in jobs {
        check(stop)?;
        let window = grouper::window(audio, rows, &job, config, stop)?;
        let predicted = predict(&window)?;
        // All observations own their outputs; the window's PCM and tap
        // arrays are no longer needed while folding them into the song.
        drop(window);
        check(stop)?;
        if predicted.len() != job.rows.len() {
            return Err(INVALID.into());
        }
        let mut receipt = WindowPrediction {
            origin: job.origin,
            rows: job.rows.clone(),
            probabilities: Vec::with_capacity(job.rows.len() * COUNT),
            embeddings: Vec::with_capacity(job.rows.len() * e),
        };
        for (i, p) in job.rows.zip(predicted) {
            check(stop)?;
            if !valid(&p, d, e) {
                return Err(INVALID.into());
            }
            // NumPy computes the window weight and products in F32,
            // accumulating them into F64 song sums.
            let local = rows[i].meta[0] - receipt.origin as f32;
            let w = (1. - ((local / seconds as f32 - 0.5).abs() * 2.)).clamp(0.05, 1.);
            for (sum, &v) in probs[i].iter_mut().zip(&p.probabilities) {
                *sum += f64::from(v * w);
                receipt.probabilities.push(pack(v)?);
            }
            for (sum, &v) in embeddings[i * e..(i + 1) * e].iter_mut().zip(&p.embedding) {
                *sum += f64::from(v * w);
                receipt.embeddings.push(pack(v)?);
            }
            weight_sum[i] += f64::from(w);
            // Strict > keeps the first window on exact ties.
            if w > best[i] {
                for (dst, &v) in hidden[i * d..(i + 1) * d].iter_mut().zip(&p.hidden) {
                    *dst = pack(v)?;
                }
                best[i] = w;
            }
        }
        windows.push(receipt);
    }
    // The best-window scores are no longer used after the last visit.
    drop(best);
    let mut final_probs = Vec::with_capacity(n);
    let mut final_embeddings = Vec::with_capacity(n * e);
    for ((p, row), w) in probs
        .into_iter()
        .zip(embeddings.chunks_exact(e))
        .zip(weight_sum)
    {
        check(stop)?;
        if !(w > 0. && w.is_finite()) {
            // A missing scheduled observation is an error, not a
            // zero-confidence note that would be silently dropped.
            return Err(INVALID.into());
        }
        final_probs.push(p.map(|v| (v / w) as f32));
        let norm = row.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-9);
        final_embeddings.extend(row.iter().map(|v| (v / norm) as f32));
    }
    check(stop)?;
    Ok(SongPredictions {
        probabilities: final_probs,
        embeddings: final_embeddings,
        hidden,
        windows,
        window_seconds: seconds,
        hidden_width: d,
        embedding_width: e,
    })
}

#[derive(Debug, PartialEq)]
pub struct TrackLabel {
    pub index: usize,
    pub name: &'static str,
    pub program: u8,
}

pub(super) fn select(log: &[f64; COUNT], expected_credit: bool) -> Result<TrackLabel, String> {
    if !log.iter().all(|v| v.is_finite()) {
        return Err(INVALID.into());
    }
    let max = log.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let masses = log.map(|v| (v - max).exp());
    let mut best = f64::NEG_INFINITY;
    let mut index = 0;
    for (k, &v) in log.iter().enumerate() {
        let score = if expected_credit {
            masses
                .iter()
                .enumerate()
                .map(|(j, &p)| p * instruments::credit(k, j).unwrap())
                .sum()
        } else {
            v
        };
        if score > best {
            best = score;
            index = k;
        }
    }
    let (name, program, _) = instruments::TABLE[index];
    Ok(TrackLabel {
        index,
        name,
        program,
    })
}

/// Exact strict 30 ms overlap count. A qualifying note matches itself.
/// Keep the two greatest ends in each prefix of eligible starts, so
/// self can be excluded without a quadratic search.
fn polyphonic_notes(span: &[(f64, f64)], stop: &AtomicBool) -> Result<usize, String> {
    check(stop)?;
    let mut eligible: Vec<_> = (0..span.len())
        .filter(|&i| span[i].1 > span[i].0 + 0.03)
        .collect();
    eligible.sort_by(|&i, &j| span[i].0.total_cmp(&span[j].0));
    let mut prefix = Vec::with_capacity(eligible.len());
    let (mut first, mut second): (Option<usize>, Option<usize>) = (None, None);
    for &i in &eligible {
        check(stop)?;
        if first.is_none_or(|j| span[i].1 > span[j].1) {
            second = first;
            first = Some(i);
        } else if second.is_none_or(|j| span[i].1 > span[j].1) {
            second = Some(i);
        }
        prefix.push((first, second));
    }
    let mut count = 0;
    for &i in &eligible {
        check(stop)?;
        let (a, b) = span[i];
        let end = eligible.partition_point(|&j| b > span[j].0 + 0.03);
        if end == 0 {
            continue;
        }
        let (first, second) = prefix[end - 1];
        let other = if first == Some(i) { second } else { first };
        if let Some(j) = other {
            let (c, d) = span[j];
            if b.min(d) > a.max(c) + 0.03 {
                count += 1;
            }
        }
    }
    Ok(count)
}

/// Reference's six register statistics, using the original source
/// duration floor, F64 arithmetic and the <=3000 note polyphony rule.
fn track_features(
    rows: &[Row],
    predictions: &SongPredictions,
    ids: &[usize],
    stop: &AtomicBool,
) -> Result<Vec<f64>, String> {
    check(stop)?;
    if ids.is_empty() || predictions.probabilities.len() != rows.len() {
        return Err(INVALID.into());
    }
    let mut seen = vec![false; rows.len()];
    let mut span = Vec::with_capacity(ids.len());
    let d = predictions.hidden_width;
    let mut features = vec![0.; d + 6];
    let mut pitches = Vec::with_capacity(ids.len());
    for &id in ids {
        check(stop)?;
        let unique = seen.get_mut(id).ok_or(INVALID)?;
        if *unique {
            return Err(INVALID.into());
        }
        *unique = true;
        let row = &rows[id].meta;
        let (on, off, pitch) = (f64::from(row[0]), f64::from(row[1]), f64::from(row[2]));
        if !on.is_finite() || !off.is_finite() || off <= on || !(0.0..=127.).contains(&pitch) {
            return Err(INVALID.into());
        }
        span.push((on, off.max(on + 0.02)));
        pitches.push(pitch / 64. - 1.);
        for (dst, &v) in features[..d]
            .iter_mut()
            .zip(predictions.hidden(id).ok_or(INVALID)?)
        {
            let v = unpack(v);
            if !v.is_finite() {
                return Err(INVALID.into());
            }
            *dst += f64::from(v);
        }
    }
    let n = ids.len() as f64;
    for v in &mut features[..d] {
        *v /= n;
    }
    let mean = pitches.iter().sum::<f64>() / n;
    let sd = (pitches.iter().map(|p| (p - mean).powi(2)).sum::<f64>() / n).sqrt();
    let polyphony = if ids.len() <= 3000 {
        polyphonic_notes(&span, stop)?
    } else {
        0
    };
    features[d..].copy_from_slice(&[
        mean,
        sd,
        pitches.iter().copied().fold(f64::INFINITY, f64::min),
        pitches.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        n.ln_1p() / 5.,
        polyphony as f64 / n,
    ]);
    Ok(features)
}

/// Classify an explicitly determined track. Combines the summed
/// per-note probabilities with the learned F64 track head. Clustering
/// is deliberately separate; this routine never invents a group.
pub fn label_track(
    model: &Model,
    rows: &[Row],
    predictions: &SongPredictions,
    ids: &[usize],
    alpha: f64,
    expected_credit: bool,
    stop: &AtomicBool,
) -> Result<TrackLabel, String> {
    let log = track_log(model, rows, predictions, ids, alpha, stop)?;
    select(&log, expected_credit)
}

/// The exact learned label evidence before expected-credit selection.
/// The ordinary decoder uses this same vector without modification.
pub(super) fn track_log(
    model: &Model,
    rows: &[Row],
    predictions: &SongPredictions,
    ids: &[usize],
    alpha: f64,
    stop: &AtomicBool,
) -> Result<[f64; COUNT], String> {
    let (note, head) = track_components(model, rows, predictions, ids, alpha > 0., stop)?;
    blend_track_log(note, head.as_ref(), alpha, stop)
}

/// Separate original note-probability mass from the learned track head.
/// Ordinary decoding only invokes the head when alpha is positive.
pub(super) fn track_components(
    model: &Model,
    rows: &[Row],
    predictions: &SongPredictions,
    ids: &[usize],
    include_head: bool,
    stop: &AtomicBool,
) -> Result<([f64; COUNT], Option<[f64; COUNT]>), String> {
    if predictions.dimensions() != model.dimensions() {
        return Err(INVALID.into());
    }
    let features = track_features(rows, predictions, ids, stop)?;
    let mut mass = [0f64; COUNT];
    for &id in ids {
        check(stop)?;
        for (sum, &p) in mass.iter_mut().zip(&predictions.probabilities[id]) {
            if !(0.0..=1.).contains(&p) {
                return Err(INVALID.into());
            }
            *sum += f64::from(p);
        }
    }
    let total = mass.iter().sum::<f64>();
    if total <= 0. || !total.is_finite() {
        return Err(INVALID.into());
    }
    let note = mass.map(|p| (p / total).max(1e-9).ln());
    let head = if include_head {
        Some(model.track_log_probs(&features, stop)?)
    } else {
        None
    };
    check(stop)?;
    Ok((note, head))
}

pub(super) fn blend_track_log(
    mut note: [f64; COUNT],
    head: Option<&[f64; COUNT]>,
    alpha: f64,
    stop: &AtomicBool,
) -> Result<[f64; COUNT], String> {
    check(stop)?;
    if !(0.0..=1.).contains(&alpha) {
        return Err(INVALID.into());
    }
    if alpha > 0. {
        let head = head.ok_or(INVALID)?;
        for (dst, &v) in note.iter_mut().zip(head) {
            *dst = alpha * v + (1. - alpha) * *dst;
        }
    }
    Ok(note)
}

/// Top two raw posterior labels, sorted by score then original index.
/// Probability margins are normalized within each head, not calibrated
/// confidence and not a permission to relabel an instrument.
pub(super) fn posterior_top_two(log: &[f64; COUNT]) -> Result<[(u8, f64); 2], String> {
    if !log.iter().all(|v| v.is_finite()) {
        return Err(INVALID.into());
    }
    let mut ids: Vec<_> = (0..COUNT).collect();
    ids.sort_by(|&a, &b| log[b].partial_cmp(&log[a]).unwrap().then(a.cmp(&b)));
    let max = log[ids[0]];
    let sum = log.iter().map(|v| (v - max).exp()).sum::<f64>();
    if !sum.is_finite() || sum <= 0. {
        return Err(INVALID.into());
    }
    Ok(std::array::from_fn(|i| {
        let id = ids[i];
        (instruments::TABLE[id].1, (log[id] - max).exp() / sum)
    }))
}

#[cfg(test)]
mod tests;
