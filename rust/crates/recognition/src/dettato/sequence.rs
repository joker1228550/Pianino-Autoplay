//! Dettato 2.0.1 axial attention and bidirectional lane GRU (CPU).
//! Adapted from KobiMusic 097b0bd, Apache-2.0, transcriber/model.py.
//! Batch one, explicit row-major [time, pitch, channel], fixed SafeTensors
//! names. Attention streams one query/head at a time (no L x L allocation).
use super::{
    INVALID, check,
    lane::Grid,
    nn::{param, sigmoid},
    packed, parallel,
    tensors::Index,
};
use std::sync::{OnceLock, atomic::AtomicBool};

const MAX_CHANNELS: usize = 1024;
const MAX_PROJECTION: usize = 3072;
const MAX_LINEAR_INPUT: usize = 4096;
const MAX_LINEAR_WEIGHTS: usize = MAX_PROJECTION * MAX_PROJECTION;
const MAX_SEQUENCE: usize = 400;
const GRU_BATCH: usize = 4;
const ATTENTION_PANEL: usize = 32;
const ATTENTION_QUERIES: usize = 4;
const NOTE_PANEL: usize = 16;

pub(super) fn note_panel() -> bool {
    static PANEL: OnceLock<bool> = OnceLock::new();
    *PANEL.get_or_init(|| std::env::var("PIANINO_DETTATO_NOTE_PANEL").as_deref() != Ok("0"))
}

/// Keep the previous full-sequence scratch path available for exact
/// comparisons. Panels change storage and scheduling, not the model.
pub(super) fn attention_panel() -> bool {
    static PANEL: OnceLock<bool> = OnceLock::new();
    *PANEL.get_or_init(|| std::env::var("PIANINO_DETTATO_ATTENTION_PANEL").as_deref() != Ok("0"))
}

/// Independent lane count, not a new model or additional CPU workers.
/// Actual same-runner A/B showed no consistent gain from four lanes and
/// an increased peak RSS. Keep the smaller path by default; four-lane
/// panels remain an explicit diagnostic experiment.
pub(super) fn gru_batch() -> usize {
    static BATCH: OnceLock<usize> = OnceLock::new();
    *BATCH.get_or_init(|| {
        if std::env::var("PIANINO_DETTATO_GRU_BATCH").as_deref() == Ok("4") {
            GRU_BATCH
        } else {
            1
        }
    })
}

fn width(c: usize) -> Result<(), String> {
    if (1..=MAX_CHANNELS).contains(&c) {
        Ok(())
    } else {
        Err(INVALID.into())
    }
}

pub(super) struct Linear {
    input: usize,
    output: usize,
    weights: Vec<f32>,
    bias: Vec<f32>,
}

impl Linear {
    pub(super) fn load(
        index: &Index<'_>,
        name: &str,
        input: usize,
        output: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::named(index, name, ("weight", "bias"), [input, output], stop)
    }

    pub(super) fn without_bias(
        index: &Index<'_>,
        name: &str,
        input: usize,
        output: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        if !(1..=MAX_LINEAR_INPUT).contains(&input)
            || !(1..=MAX_PROJECTION).contains(&output)
            || input * output > MAX_LINEAR_WEIGHTS
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            input,
            output,
            weights: packed::pack(
                param(index, name, "weight", &[output, input], stop)?,
                output,
                input,
                1,
                1,
                stop,
            )?,
            bias: vec![0.; output],
        })
    }

    fn named(
        index: &Index<'_>,
        name: &str,
        keys: (&str, &str),
        shape: [usize; 2],
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let [input, output] = shape;
        if !(1..=MAX_LINEAR_INPUT).contains(&input)
            || !(1..=MAX_PROJECTION).contains(&output)
            || input * output > MAX_LINEAR_WEIGHTS
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            input,
            output,
            weights: packed::pack(
                param(index, name, keys.0, &[output, input], stop)?,
                output,
                input,
                1,
                1,
                stop,
            )?,
            bias: param(index, name, keys.1, &[output], stop)?,
        })
    }

    pub(super) fn apply(
        &self,
        x: &[f32],
        dst: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if x.len() != self.input || dst.len() != self.output {
            return Err(INVALID.into());
        }
        dst.copy_from_slice(&self.bias);
        for (block, output) in dst.chunks_mut(packed::WIDTH).enumerate() {
            check(stop)?;
            let start = block * packed::WIDTH * self.input;
            packed::add(
                output,
                x,
                &self.weights[start..start + self.input * output.len()],
            );
            if output.iter().any(|v| !v.is_finite()) {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
    /// Independent sequence positions share the same packed weights.
    fn apply_rows(
        &self,
        input: &[f32],
        output: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        packed::dense_rows(input, self.input, &self.weights, &self.bias, output, stop)
    }

    /// The reference track classifier performs its dense layers in F64.
    pub(super) fn apply_f64(
        &self,
        x: &[f64],
        dst: &mut [f64],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if x.len() != self.input || dst.len() != self.output {
            return Err(INVALID.into());
        }
        for (out, &bias) in dst.iter_mut().zip(&self.bias) {
            *out = f64::from(bias);
        }
        for (block, output) in dst.chunks_mut(packed::WIDTH).enumerate() {
            check(stop)?;
            let start = block * packed::WIDTH * self.input;
            packed::add_f64(
                output,
                x,
                &self.weights[start..start + self.input * output.len()],
            );
            if output.iter().any(|v| !v.is_finite()) {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
}

pub(super) struct LayerNorm {
    scale: Vec<f32>,
    bias: Vec<f32>,
    epsilon: f64,
}

impl LayerNorm {
    pub(super) fn load(
        index: &Index<'_>,
        name: &str,
        c: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::named(index, name, c, false, stop)
    }

    /// Grouper LayerNorm2d has w/b and epsilon 1e-6, whereas
    /// standard nn.LayerNorm uses weight/bias and epsilon 1e-5.
    pub(super) fn named(
        index: &Index<'_>,
        name: &str,
        c: usize,
        lane_norm: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        width(c)?;
        let (w, b, epsilon) = if lane_norm {
            ("w", "b", 1e-6)
        } else {
            ("weight", "bias", 1e-5)
        };
        Ok(Self {
            scale: param(index, name, w, &[c], stop)?,
            bias: param(index, name, b, &[c], stop)?,
            epsilon,
        })
    }

    pub(super) fn apply(&self, x: &[f32], dst: &mut [f32]) -> Result<(), String> {
        if x.len() != self.scale.len() || x.len() != dst.len() {
            return Err(INVALID.into());
        }
        let n = x.len() as f64;
        let mean = x.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
        let var = x
            .iter()
            .map(|&v| (f64::from(v) - mean).powi(2))
            .sum::<f64>()
            / n;
        let inv = (var + self.epsilon).sqrt().recip();
        for (i, (&v, out)) in x.iter().zip(dst).enumerate() {
            *out = ((f64::from(v) - mean) * inv) as f32 * self.scale[i] + self.bias[i];
            if !out.is_finite() {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Pitch,
    Time,
}

pub struct Attention {
    axis: Axis,
    heads: usize,
    norm: LayerNorm,
    qkv: Linear,
    output: Linear,
    gamma: Vec<f32>,
    bias: Vec<f32>,
    pitch_lanes: usize,
}

// The time positions are shared across pitch lanes and heads.
struct RopeTable {
    half: usize,
    angles: Vec<(f32, f32)>,
}

impl RopeTable {
    fn new(len: usize, width: usize, stop: &AtomicBool) -> Result<Self, String> {
        let half = width / 2;
        let mut angles = Vec::with_capacity(len * half);
        for pos in 0..len {
            check(stop)?;
            for i in 0..half {
                let freq = 1. / 10_000f32.powf(i as f32 / half as f32);
                angles.push((pos as f32 * freq).sin_cos());
            }
        }
        Ok(Self { half, angles })
    }

    fn apply(&self, row: &mut [f32], pos: usize) {
        debug_assert_eq!(row.len() / 2, self.half);
        for (i, &(s, c)) in self.angles[pos * self.half..(pos + 1) * self.half]
            .iter()
            .enumerate()
        {
            let (a, b) = (row[i], row[self.half + i]);
            row[i] = a * c - b * s;
            row[self.half + i] = a * s + b * c;
        }
    }
}

/// K uses independent key blocks while retaining feature summation order.
/// Storage is O(sequence * channels), not an N x N attention matrix.
fn pack_keys(
    qkv: &[f32],
    keys: &mut [f32],
    n: usize,
    c: usize,
    heads: usize,
    stop: &AtomicBool,
) -> Result<(), String> {
    check(stop)?;
    if heads == 0
        || c == 0
        || c % heads != 0
        || n == 0
        || qkv.len() != n * 3 * c
        || keys.len() != n * c
    {
        return Err(INVALID.into());
    }
    let d = c / heads;
    for h in 0..heads {
        for first in (0..n).step_by(packed::WIDTH) {
            check(stop)?;
            let count = packed::WIDTH.min(n - first);
            let base = h * n * d + first * d;
            for feature in 0..d {
                for j in 0..count {
                    keys[base + feature * count + j] =
                        qkv[(first + j) * 3 * c + c + h * d + feature];
                }
            }
        }
    }
    Ok(())
}

fn key_scores(
    query: &[f32],
    keys: &[f32],
    scores: &mut [f32],
    stop: &AtomicBool,
) -> Result<(), String> {
    check(stop)?;
    let d = query.len();
    if d == 0 || scores.is_empty() || d.checked_mul(scores.len()) != Some(keys.len()) {
        return Err(INVALID.into());
    }
    scores.fill(0.);
    for (block, dst) in scores.chunks_mut(packed::WIDTH).enumerate() {
        check(stop)?;
        let start = block * packed::WIDTH * d;
        packed::add(dst, query, &keys[start..start + dst.len() * d]);
    }
    Ok(())
}

fn rope_position(row: &mut [f32], pos: f32) {
    let half = row.len() / 2;
    for i in 0..half {
        let freq = 1. / 10_000f32.powf(i as f32 / half as f32);
        let (s, c) = (pos * freq).sin_cos();
        let (a, b) = (row[i], row[half + i]);
        row[i] = a * c - b * s;
        row[half + i] = a * s + b * c;
    }
}

impl Attention {
    pub fn load(
        index: &Index<'_>,
        prefix: &str,
        c: usize,
        heads: usize,
        axis: Axis,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::load_with_lanes(index, prefix, c, heads, axis, 128, stop)
    }

    pub(super) fn load_pitch_lanes(
        index: &Index<'_>,
        prefix: &str,
        c: usize,
        lanes: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::load_with_lanes(index, prefix, c, 4, Axis::Pitch, lanes, stop)
    }

    fn load_with_lanes(
        index: &Index<'_>,
        prefix: &str,
        c: usize,
        heads: usize,
        axis: Axis,
        pitch_lanes: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        width(c)?;
        if heads == 0 || heads > 32 || c % heads != 0 || !(1..=128).contains(&pitch_lanes) {
            return Err(INVALID.into());
        }
        Ok(Self {
            axis,
            heads,
            norm: LayerNorm::load(index, &format!("{prefix}.ln"), c, stop)?,
            qkv: Linear::load(index, &format!("{prefix}.qkv"), c, 3 * c, stop)?,
            output: Linear::load(index, &format!("{prefix}.out"), c, c, stop)?,
            gamma: param(index, prefix, "gamma", &[c], stop)?,
            bias: if axis == Axis::Pitch {
                param(
                    index,
                    prefix,
                    "rel_bias",
                    &[heads, 2 * pitch_lanes - 1],
                    stop,
                )?
            } else {
                Vec::new()
            },
            pitch_lanes,
        })
    }

    pub fn apply(&self, x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        let (groups, len) = match self.axis {
            Axis::Time => (x.p, x.t),
            Axis::Pitch => (x.t, x.p),
        };
        let cost = groups
            .saturating_mul(len)
            .saturating_mul(x.c)
            .saturating_mul(4 * x.c + len);
        self.apply_workers(x, parallel::workers(groups, cost), stop)
    }

    fn apply_workers(&self, x: Grid, workers: usize, stop: &AtomicBool) -> Result<Grid, String> {
        self.apply_workers_panel(x, workers, attention_panel(), stop)
    }

    fn apply_workers_panel(
        &self,
        mut x: Grid,
        workers: usize,
        panel: bool,
        stop: &AtomicBool,
    ) -> Result<Grid, String> {
        check(stop)?;
        let c = x.c;
        let len = match self.axis {
            Axis::Time => x.t,
            Axis::Pitch => x.p,
        };
        if c != self.gamma.len()
            || len > MAX_SEQUENCE
            || (self.axis == Axis::Pitch && len > self.pitch_lanes)
        {
            return Err(INVALID.into());
        }
        let d = c / self.heads;
        let scale = (d as f32).sqrt().recip();
        let rope = if self.axis == Axis::Time {
            Some(RopeTable::new(len, d, stop)?)
        } else {
            None
        };
        let rows = if panel { len.min(ATTENTION_PANEL) } else { len };
        let queries = if panel { ATTENTION_QUERIES } else { 1 };
        let mut groups = x.sequences(self.axis == Axis::Time);
        parallel::blocks(&mut groups, 1, workers, |_, groups| {
            let mut qkv = vec![0.; len * 3 * c];
            let mut keys = vec![0.; len * c];
            let mut normalized = vec![0.; rows * c];
            let mut scores = vec![0.; queries * len];
            let mut query_rows = vec![0.; if panel { queries * d } else { 0 }];
            let bias = vec![0.; if panel { len } else { 0 }];
            let mut joined = vec![0.; rows * c];
            for sequence in groups {
                // All Q/K/V are computed before updating any residual.
                // A multiple of four preserves the existing dense tiles.
                for (block, sources) in sequence.chunks(rows).enumerate() {
                    let count = sources.len();
                    let scratch = &mut normalized[..count * c];
                    for (source, target) in sources.iter().zip(scratch.chunks_exact_mut(c)) {
                        check(stop)?;
                        self.norm.apply(source, target)?;
                    }
                    let first = block * rows * 3 * c;
                    self.qkv
                        .apply_rows(scratch, &mut qkv[first..first + count * 3 * c], stop)?;
                }
                if let Some(rope) = &rope {
                    for (i, row) in qkv.chunks_exact_mut(3 * c).enumerate() {
                        check(stop)?;
                        for h in 0..self.heads {
                            let k = h * d;
                            rope.apply(&mut row[k..k + d], i);
                            rope.apply(&mut row[c + k..c + k + d], i);
                        }
                    }
                }
                pack_keys(&qkv, &mut keys, len, c, self.heads, stop)?;
                // Immutable Q/K/V, streamed independent output panels.
                for (block, destinations) in sequence.chunks_mut(rows).enumerate() {
                    let count = destinations.len();
                    let first = block * rows;
                    let joined = &mut joined[..count * c];
                    for (group, targets) in joined.chunks_mut(queries * c).enumerate() {
                        check(stop)?;
                        let start_query = first + group * queries;
                        let count = targets.len() / c;
                        for h in 0..self.heads {
                            let k = h * d;
                            let start = h * len * d;
                            let keys = &keys[start..start + len * d];
                            let scores = &mut scores[..count * len];
                            if panel && count > 1 {
                                let input = &mut query_rows[..count * d];
                                for (r, dst) in input.chunks_exact_mut(d).enumerate() {
                                    let q = (start_query + r) * 3 * c + k;
                                    dst.copy_from_slice(&qkv[q..q + d]);
                                }
                                // Reuse the packed key block across independent
                                // queries, preserving each dot-product sum order.
                                packed::dense_rows(input, d, keys, &bias, scores, stop)?;
                            } else {
                                let q = start_query * 3 * c + k;
                                key_scores(&qkv[q..q + d], keys, scores, stop)?;
                            }
                            for (r, (destination, scores)) in targets
                                .chunks_exact_mut(c)
                                .zip(scores.chunks_exact_mut(len))
                                .enumerate()
                            {
                                let i = start_query + r;
                                let mut max = f32::NEG_INFINITY;
                                for (j, score) in scores.iter_mut().enumerate() {
                                    let mut s = *score * scale;
                                    if self.axis == Axis::Pitch {
                                        s += self.bias[h * (2 * self.pitch_lanes - 1)
                                            + (j + self.pitch_lanes - 1 - i)];
                                    }
                                    if !s.is_finite() {
                                        return Err(INVALID.into());
                                    }
                                    *score = s;
                                    max = max.max(s);
                                }
                                let mut total = 0.;
                                for s in scores.iter_mut() {
                                    *s = (*s - max).exp();
                                    total += *s;
                                }
                                let dst = &mut destination[k..k + d];
                                dst.fill(0.);
                                for (j, &s) in scores.iter().enumerate() {
                                    let start = j * 3 * c + 2 * c + k;
                                    let weight = s / total;
                                    for (a, &b) in dst.iter_mut().zip(&qkv[start..start + d]) {
                                        *a += weight * b;
                                    }
                                }
                            }
                        }
                    }
                    // Reuse normalization scratch for this output panel.
                    let projected = &mut normalized[..count * c];
                    self.output.apply_rows(joined, projected, stop)?;
                    for (destination, out) in destinations.iter_mut().zip(projected.chunks_exact(c))
                    {
                        check(stop)?;
                        for ((dst, &v), &gamma) in destination.iter_mut().zip(out).zip(&self.gamma)
                        {
                            *dst += v * gamma;
                        }
                    }
                }
            }
            Ok(())
        })?;
        drop(groups);
        x.finite(stop)?;
        Ok(x)
    }
}

pub(super) struct NoteBlock {
    heads: usize,
    d: usize,
    ff: usize,
    ln1: LayerNorm,
    qkv: Linear,
    output: Linear,
    ln2: LayerNorm,
    up: Linear,
    down: Linear,
}

impl NoteBlock {
    pub(super) fn load(
        index: &Index<'_>,
        prefix: &str,
        d: usize,
        heads: usize,
        ff: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        width(d)?;
        if heads == 0 || heads > 32 || d % heads != 0 || !(1..=1536).contains(&ff) {
            return Err(INVALID.into());
        }
        Ok(Self {
            heads,
            d,
            ff,
            ln1: LayerNorm::load(index, &format!("{prefix}.ln1"), d, stop)?,
            qkv: Linear::load(index, &format!("{prefix}.qkv"), d, 3 * d, stop)?,
            output: Linear::load(index, &format!("{prefix}.o"), d, d, stop)?,
            ln2: LayerNorm::load(index, &format!("{prefix}.ln2"), d, stop)?,
            up: Linear::load(index, &format!("{prefix}.ff.0"), d, ff, stop)?,
            down: Linear::load(index, &format!("{prefix}.ff.2"), ff, d, stop)?,
        })
    }

    /// All entries are real tokens, including the source's explicit
    /// repetitions for short windows. Padding tokens are never inserted.
    pub(super) fn apply(
        &self,
        x: &mut [f32],
        pos: &[f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        super::network::timed("grouper_note_block", || {
            self.apply_mode(x, pos, note_panel(), stop)
        })
    }

    fn apply_mode(
        &self,
        x: &mut [f32],
        pos: &[f32],
        panel: bool,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        let (n, c) = (pos.len(), self.d);
        if !(1..=4096).contains(&n) || x.len() != n * c || !pos.iter().all(|v| v.is_finite()) {
            return Err(INVALID.into());
        }
        if panel {
            return self.apply_panel(x, pos, stop);
        }
        let d = c / self.heads;
        let scale = (d as f32).sqrt().recip();
        let mut qkv = vec![0.; n * 3 * c];
        let mut normal = vec![0.; c];
        for ((src, row), &position) in x.chunks_exact(c).zip(qkv.chunks_exact_mut(3 * c)).zip(pos) {
            check(stop)?;
            self.ln1.apply(src, &mut normal)?;
            self.qkv.apply(&normal, row, stop)?;
            for h in 0..self.heads {
                let k = h * d;
                rope_position(&mut row[k..k + d], position);
                rope_position(&mut row[c + k..c + k + d], position);
            }
        }
        // Stream one query and one head. No N x N allocation.
        let mut scores = vec![0.; n];
        let mut joined = vec![0.; c];
        let mut residual = vec![0.; c];
        let mut hidden = vec![0.; self.ff];
        for (i, row) in x.chunks_exact_mut(c).enumerate() {
            check(stop)?;
            for h in 0..self.heads {
                let k = h * d;
                let q = &qkv[i * 3 * c + k..i * 3 * c + k + d];
                let mut max = f32::NEG_INFINITY;
                for (j, score) in scores.iter_mut().enumerate() {
                    if j % 128 == 0 {
                        check(stop)?;
                    }
                    let start = j * 3 * c + c + k;
                    *score = q
                        .iter()
                        .zip(&qkv[start..start + d])
                        .map(|(&a, &b)| a * b)
                        .sum::<f32>()
                        * scale;
                    if !score.is_finite() {
                        return Err(INVALID.into());
                    }
                    max = max.max(*score);
                }
                let mut total = 0.;
                for s in &mut scores {
                    *s = (*s - max).exp();
                    total += *s;
                }
                let dst = &mut joined[k..k + d];
                dst.fill(0.);
                for (j, &score) in scores.iter().enumerate() {
                    if j % 128 == 0 {
                        check(stop)?;
                    }
                    let start = j * 3 * c + 2 * c + k;
                    for (a, &b) in dst.iter_mut().zip(&qkv[start..start + d]) {
                        *a += (score / total) * b;
                    }
                }
            }
            self.output.apply(&joined, &mut residual, stop)?;
            for (a, &b) in row.iter_mut().zip(&residual) {
                *a += b;
            }
            self.ln2.apply(row, &mut normal)?;
            self.up.apply(&normal, &mut hidden, stop)?;
            for v in &mut hidden {
                *v = super::nn::gelu(*v);
            }
            self.down.apply(&hidden, &mut residual, stop)?;
            for (a, &b) in row.iter_mut().zip(&residual) {
                *a += b;
                if !a.is_finite() {
                    return Err(INVALID.into());
                }
            }
        }
        check(stop)
    }

    // Only the original Q/K/V allocation spans the full token sequence.
    // All dense operations reuse exact output-blocked kernels on bounded
    // panels; attention scores and reductions keep the scalar order.
    fn apply_panel(&self, x: &mut [f32], pos: &[f32], stop: &AtomicBool) -> Result<(), String> {
        let (n, c) = (pos.len(), self.d);
        let d = c / self.heads;
        let scale = (d as f32).sqrt().recip();
        let rows = n.min(NOTE_PANEL);
        let mut qkv = vec![0.; n * 3 * c];
        let mut normal = vec![0.; rows * c];
        let mut joined = vec![0.; rows * c];
        let mut residual = vec![0.; rows * c];
        let mut hidden = vec![0.; rows * self.ff];
        let mut scores = vec![0.; n];
        for (block, src) in x.chunks(rows * c).enumerate() {
            let count = src.len() / c;
            let scratch = &mut normal[..count * c];
            for (row, target) in src.chunks_exact(c).zip(scratch.chunks_exact_mut(c)) {
                check(stop)?;
                self.ln1.apply(row, target)?;
            }
            let first = block * rows;
            let values = &mut qkv[first * 3 * c..(first + count) * 3 * c];
            self.qkv.apply_rows(scratch, values, stop)?;
            for (row, &position) in values
                .chunks_exact_mut(3 * c)
                .zip(&pos[first..first + count])
            {
                check(stop)?;
                for h in 0..self.heads {
                    let k = h * d;
                    rope_position(&mut row[k..k + d], position);
                    rope_position(&mut row[c + k..c + k + d], position);
                }
            }
        }
        for (block, dst) in x.chunks_mut(rows * c).enumerate() {
            let count = dst.len() / c;
            let first = block * rows;
            let joined = &mut joined[..count * c];
            for (r, row) in joined.chunks_exact_mut(c).enumerate() {
                check(stop)?;
                let i = first + r;
                for h in 0..self.heads {
                    let k = h * d;
                    let q = &qkv[i * 3 * c + k..i * 3 * c + k + d];
                    let mut max = f32::NEG_INFINITY;
                    for (j, score) in scores.iter_mut().enumerate() {
                        if j % 128 == 0 {
                            check(stop)?;
                        }
                        let start = j * 3 * c + c + k;
                        *score = q
                            .iter()
                            .zip(&qkv[start..start + d])
                            .map(|(&a, &b)| a * b)
                            .sum::<f32>()
                            * scale;
                        if !score.is_finite() {
                            return Err(INVALID.into());
                        }
                        max = max.max(*score);
                    }
                    let mut total = 0.;
                    for s in &mut scores {
                        *s = (*s - max).exp();
                        total += *s;
                    }
                    let values = &mut row[k..k + d];
                    values.fill(0.);
                    for (j, &score) in scores.iter().enumerate() {
                        if j % 128 == 0 {
                            check(stop)?;
                        }
                        let start = j * 3 * c + 2 * c + k;
                        for (a, &b) in values.iter_mut().zip(&qkv[start..start + d]) {
                            *a += (score / total) * b;
                        }
                    }
                }
            }
            let residual = &mut residual[..count * c];
            self.output.apply_rows(joined, residual, stop)?;
            let normal = &mut normal[..count * c];
            for ((row, add), norm) in dst
                .chunks_exact_mut(c)
                .zip(residual.chunks_exact(c))
                .zip(normal.chunks_exact_mut(c))
            {
                check(stop)?;
                for (a, &b) in row.iter_mut().zip(add) {
                    *a += b;
                }
                self.ln2.apply(row, norm)?;
            }
            let hidden = &mut hidden[..count * self.ff];
            self.up.apply_rows(normal, hidden, stop)?;
            for chunk in hidden.chunks_mut(16384) {
                check(stop)?;
                for v in chunk {
                    *v = super::nn::gelu(*v);
                }
            }
            self.down.apply_rows(hidden, residual, stop)?;
            for (a, &b) in dst.iter_mut().zip(residual.iter()) {
                *a += b;
                if !a.is_finite() {
                    return Err(INVALID.into());
                }
            }
        }
        check(stop)
    }
}

struct Direction {
    input: Linear,
    hidden: Linear,
}

impl Direction {
    fn load(
        index: &Index<'_>,
        prefix: &str,
        c: usize,
        h: usize,
        reverse: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::load_layer(index, prefix, c, h, 0, reverse, stop)
    }

    fn load_layer(
        index: &Index<'_>,
        prefix: &str,
        c: usize,
        h: usize,
        layer: usize,
        reverse: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let suffix = if reverse { "_reverse" } else { "" };
        let wi = format!("weight_ih_l{layer}{suffix}");
        let wh = format!("weight_hh_l{layer}{suffix}");
        let bi = format!("bias_ih_l{layer}{suffix}");
        let bh = format!("bias_hh_l{layer}{suffix}");
        Ok(Self {
            input: Linear::named(index, prefix, (&wi, &bi), [c, 3 * h], stop)?,
            hidden: Linear::named(index, prefix, (&wh, &bh), [h, 3 * h], stop)?,
        })
    }

    // PyTorch r,z,n. Keep exact operation order shared between the
    // single-lane oracle and time-major independent lane panels.
    fn step(state: &mut [f32], a: &[f32], b: &[f32]) -> Result<(), String> {
        let h = state.len();
        for (i, prev) in state.iter_mut().enumerate() {
            let r = sigmoid(a[i] + b[i]);
            let z = sigmoid(a[h + i] + b[h + i]);
            let n = (a[2 * h + i] + r * b[2 * h + i]).tanh();
            *prev = (1. - z) * n + z * *prev;
            if !prev.is_finite() {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }

    fn run(
        &self,
        input: &[f32],
        joined: &mut [f32],
        reverse: bool,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let c = self.input.input;
        let h = self.hidden.input;
        let len = input.len() / c;
        if input.len() % c != 0 || joined.len() != len * 2 * h {
            return Err(INVALID.into());
        }
        // Input gates depend on x(t), not the recurrent state. Precompute
        // a bounded tile, then consume it in the original temporal order.
        const TILE: usize = 32;
        let mut state = vec![0.; h];
        let mut a = vec![0.; TILE.min(len) * 3 * h];
        let mut b = vec![0.; 3 * h];
        for first in (0..len).step_by(TILE) {
            check(stop)?;
            let count = TILE.min(len - first);
            let start = if reverse { len - first - count } else { first };
            let end = start + count;
            self.input
                .apply_rows(&input[start * c..end * c], &mut a[..count * 3 * h], stop)?;
            for i in 0..count {
                check(stop)?;
                let t = if reverse { end - 1 - i } else { start + i };
                let a = &a[(t - start) * 3 * h..(t - start + 1) * 3 * h];
                self.hidden.apply(&state, &mut b, stop)?;
                Self::step(&mut state, a, &b)?;
                let start = t * 2 * h + if reverse { h } else { 0 };
                joined[start..start + h].copy_from_slice(&state);
            }
        }
        Ok(())
    }

    /// Time-major [frame, lane, feature]. Batch independent recurrent
    /// states at one time position; no reduction across lanes and no
    /// change to forward/backward temporal dependencies.
    fn run_group(
        &self,
        input: &[f32],
        joined: &mut [f32],
        lanes: usize,
        reverse: bool,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if !(1..=GRU_BATCH).contains(&lanes) {
            return Err(INVALID.into());
        }
        if lanes == 1 {
            return self.run(input, joined, reverse, stop);
        }
        let c = self.input.input;
        let h = self.hidden.input;
        let stride = lanes * c;
        let len = input.len() / stride;
        if input.len() % stride != 0
            || !(1..=MAX_SEQUENCE).contains(&len)
            || joined.len() != len * lanes * 2 * h
        {
            return Err(INVALID.into());
        }
        const TILE: usize = 32;
        let gates = lanes * 3 * h;
        let mut state = vec![0.; lanes * h];
        let mut a = vec![0.; TILE.min(len) * gates];
        let mut b = vec![0.; gates];
        for first in (0..len).step_by(TILE) {
            check(stop)?;
            let count = TILE.min(len - first);
            let start = if reverse { len - first - count } else { first };
            let end = start + count;
            self.input.apply_rows(
                &input[start * stride..end * stride],
                &mut a[..count * gates],
                stop,
            )?;
            for i in 0..count {
                check(stop)?;
                let t = if reverse { end - 1 - i } else { start + i };
                let projected = &a[(t - start) * gates..(t - start + 1) * gates];
                // One packed dense call reuses the hidden weights for
                // the independent lanes. Each lane still sees its own
                // previous state and bias in the original input order.
                self.hidden.apply_rows(&state, &mut b, stop)?;
                for (lane, ((state, a), b)) in state
                    .chunks_exact_mut(h)
                    .zip(projected.chunks_exact(3 * h))
                    .zip(b.chunks_exact(3 * h))
                    .enumerate()
                {
                    Self::step(state, a, b)?;
                    let at = (t * lanes + lane) * 2 * h + if reverse { h } else { 0 };
                    joined[at..at + h].copy_from_slice(state);
                }
            }
        }
        check(stop)
    }
}

pub(super) struct BiGru {
    input: usize,
    hidden: usize,
    layers: Vec<(Direction, Direction)>,
}

impl BiGru {
    pub(super) fn load(
        index: &Index<'_>,
        prefix: &str,
        input: usize,
        hidden: usize,
        layers: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        width(input)?;
        width(hidden)?;
        if hidden > 384 || !(1..=8).contains(&layers) {
            return Err(INVALID.into());
        }
        let mut weights = Vec::with_capacity(layers);
        for l in 0..layers {
            check(stop)?;
            let c = if l == 0 { input } else { 2 * hidden };
            weights.push((
                Direction::load_layer(index, prefix, c, hidden, l, false, stop)?,
                Direction::load_layer(index, prefix, c, hidden, l, true, stop)?,
            ));
        }
        Ok(Self {
            input,
            hidden,
            layers: weights,
        })
    }

    /// Sequence rows are time-major, forward and reverse states joined
    /// in PyTorch order. No implicit resetting inside a layer.
    pub(super) fn apply(&self, input: &[f32], stop: &AtomicBool) -> Result<Vec<f32>, String> {
        check(stop)?;
        if input.len() % self.input != 0 {
            return Err(INVALID.into());
        }
        let n = input.len() / self.input;
        if !(1..=2500).contains(&n) || !input.iter().all(|x| x.is_finite()) {
            return Err(INVALID.into());
        }
        let mut current = input.to_vec();
        for (forward, reverse) in &self.layers {
            check(stop)?;
            let mut joined = vec![0.; n * 2 * self.hidden];
            forward.run(&current, &mut joined, false, stop)?;
            reverse.run(&current, &mut joined, true, stop)?;
            current = joined;
        }
        Ok(current)
    }
}

/// Content-only self attention used by both drum networks. Deliberately
/// shares the checked linear projections and the streaming softmax rule,
/// but applies no positional encoding and no implicit normalization.
pub(super) struct ContentAttention {
    width: usize,
    inner: usize,
    heads: usize,
    qkv: Linear,
    output: Linear,
}

impl ContentAttention {
    pub(super) fn load(
        index: &Index<'_>,
        prefix: &str,
        shape: (usize, usize, usize),
        output_name: &str,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let (width, inner, heads) = shape;
        if !(1..=768).contains(&width)
            || !(1..=768).contains(&inner)
            || !(1..=32).contains(&heads)
            || inner % heads != 0
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            width,
            inner,
            heads,
            qkv: Linear::load(index, &format!("{prefix}.qkv"), width, 3 * inner, stop)?,
            output: Linear::load(
                index,
                &format!("{prefix}.{output_name}"),
                inner,
                width,
                stop,
            )?,
        })
    }

    pub(super) fn apply(&self, x: &[f32], stop: &AtomicBool) -> Result<Vec<f32>, String> {
        static PANELS: OnceLock<bool> = OnceLock::new();
        static REPORT: OnceLock<bool> = OnceLock::new();
        let panel = *PANELS
            .get_or_init(|| std::env::var("PIANINO_DETTATO_CONTENT_PANEL").as_deref() == Ok("1"));
        let report = *REPORT
            .get_or_init(|| std::env::var("PIANINO_DETTATO_CONTENT_REPORT").as_deref() == Ok("1"));
        let n = x.len() / self.width;
        let workers = parallel::workers(n, n.saturating_mul(n).saturating_mul(self.inner));
        let started = report.then(std::time::Instant::now);
        let result = if panel {
            self.apply_panel(x, workers, stop)
        } else {
            self.apply_scalar(x, stop)
        }?;
        if let Some(started) = started {
            let elapsed = started.elapsed().as_nanos();
            // Hash only the actual returned output, not a second inference.
            // This observation is explicitly opt-in and outside stage timing.
            let mut digest = pianino_midi::project_file::Sha256::new();
            for row in result.chunks(self.width) {
                check(stop)?;
                for value in row {
                    digest
                        .update(&value.to_bits().to_le_bytes())
                        .map_err(|_| INVALID)?;
                }
            }
            let mut hex = String::new();
            use std::fmt::Write;
            for byte in digest.finish() {
                write!(&mut hex, "{byte:02x}").map_err(|_| INVALID)?;
            }
            eprintln!(
                r#"{{"content_attention":true,"panel":{panel},"rows":{n},"width":{},"inner":{},"heads":{},"workers":{},"elapsed_ns":{elapsed},"output_sha256":"{hex}"}}"#,
                self.width,
                self.inner,
                self.heads,
                if panel { workers } else { 1 }
            );
        }
        Ok(result)
    }

    fn apply_scalar(&self, x: &[f32], stop: &AtomicBool) -> Result<Vec<f32>, String> {
        check(stop)?;
        if x.len() % self.width != 0 {
            return Err(INVALID.into());
        }
        let n = x.len() / self.width;
        if !(1..=1250).contains(&n) {
            return Err(INVALID.into());
        }
        let c = self.inner;
        let d = c / self.heads;
        let scale = (d as f32).sqrt().recip();
        let mut qkv = vec![0.; n * 3 * c];
        for (row, dst) in x.chunks_exact(self.width).zip(qkv.chunks_exact_mut(3 * c)) {
            self.qkv.apply(row, dst, stop)?;
        }
        let mut output = vec![0.; x.len()];
        let mut joined = vec![0.; c];
        let mut scores = vec![0.; n];
        for (i, dst) in output.chunks_exact_mut(self.width).enumerate() {
            check(stop)?;
            for h in 0..self.heads {
                let k = h * d;
                let query = &qkv[i * 3 * c + k..i * 3 * c + k + d];
                let mut max = f32::NEG_INFINITY;
                for (j, score) in scores.iter_mut().enumerate() {
                    if j % 128 == 0 {
                        check(stop)?;
                    }
                    let start = j * 3 * c + c + k;
                    *score = query
                        .iter()
                        .zip(&qkv[start..start + d])
                        .map(|(&a, &b)| a * b)
                        .sum::<f32>()
                        * scale;
                    if !score.is_finite() {
                        return Err(INVALID.into());
                    }
                    max = max.max(*score);
                }
                let mut total = 0.;
                for s in &mut scores {
                    *s = (*s - max).exp();
                    total += *s;
                }
                let out = &mut joined[k..k + d];
                out.fill(0.);
                for (j, &s) in scores.iter().enumerate() {
                    if j % 128 == 0 {
                        check(stop)?;
                    }
                    let start = j * 3 * c + 2 * c + k;
                    for (a, &b) in out.iter_mut().zip(&qkv[start..start + d]) {
                        *a += (s / total) * b;
                    }
                }
            }
            self.output.apply(&joined, dst, stop)?;
        }
        Ok(output)
    }

    // The existing scalar path stays the independent oracle. Each query
    // sees every key in the same order, and every output feature sees
    // every normalized value in the same order. Only independent queries
    // and dense projection rows are scheduled together.
    fn apply_panel(
        &self,
        x: &[f32],
        workers: usize,
        stop: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        check(stop)?;
        if x.len() % self.width != 0 {
            return Err(INVALID.into());
        }
        let n = x.len() / self.width;
        if !(1..=1250).contains(&n) {
            return Err(INVALID.into());
        }
        let c = self.inner;
        let d = c / self.heads;
        let scale = (d as f32).sqrt().recip();
        let mut qkv = vec![0.; n * 3 * c];
        self.qkv.apply_rows(x, &mut qkv, stop)?;
        let mut keys = vec![0.; n * c];
        pack_keys(&qkv, &mut keys, n, c, self.heads, stop)?;
        let mut output = vec![0.; x.len()];
        parallel::blocks(&mut output, self.width, workers, |first, rows| {
            let count = (rows.len() / self.width).min(ATTENTION_PANEL);
            let mut joined = vec![0.; count * c];
            let mut scores = vec![0.; n];
            for (panel, dst) in rows.chunks_mut(ATTENTION_PANEL * self.width).enumerate() {
                check(stop)?;
                let count = dst.len() / self.width;
                let joined = &mut joined[..count * c];
                for (i, row) in joined.chunks_exact_mut(c).enumerate() {
                    check(stop)?;
                    let query_index = first + panel * ATTENTION_PANEL + i;
                    for h in 0..self.heads {
                        let k = h * d;
                        let start = query_index * 3 * c + k;
                        key_scores(
                            &qkv[start..start + d],
                            &keys[h * n * d..(h + 1) * n * d],
                            &mut scores,
                            stop,
                        )?;
                        let mut max = f32::NEG_INFINITY;
                        for score in &mut scores {
                            *score *= scale;
                            if !score.is_finite() {
                                return Err(INVALID.into());
                            }
                            max = max.max(*score);
                        }
                        let mut total = 0.;
                        for score in &mut scores {
                            *score = (*score - max).exp();
                            total += *score;
                        }
                        let out = &mut row[k..k + d];
                        out.fill(0.);
                        for (j, &score) in scores.iter().enumerate() {
                            if j % 128 == 0 {
                                check(stop)?;
                            }
                            let start = j * 3 * c + 2 * c + k;
                            let weight = score / total;
                            for (a, &b) in out.iter_mut().zip(&qkv[start..start + d]) {
                                *a += weight * b;
                            }
                        }
                    }
                }
                self.output.apply_rows(joined, dst, stop)?;
            }
            Ok(())
        })?;
        check(stop)?;
        Ok(output)
    }
}

pub struct LaneGru {
    norm: LayerNorm,
    forward: Direction,
    backward: Direction,
    output: Linear,
    hidden: usize,
}

impl LaneGru {
    pub fn load(
        index: &Index<'_>,
        prefix: &str,
        c: usize,
        hidden: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        width(c)?;
        width(hidden)?;
        let gru = format!("{prefix}.gru");
        Ok(Self {
            norm: LayerNorm::load(index, &format!("{prefix}.ln"), c, stop)?,
            forward: Direction::load(index, &gru, c, hidden, false, stop)?,
            backward: Direction::load(index, &gru, c, hidden, true, stop)?,
            output: Linear::load(index, &format!("{prefix}.out"), 2 * hidden, c, stop)?,
            hidden,
        })
    }

    pub fn apply(&self, x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        let cost =
            x.p.saturating_mul(x.t)
                .saturating_mul(self.hidden)
                .saturating_mul(8 * (x.c + self.hidden));
        let workers = parallel::workers(x.p, cost);
        self.apply_workers(x, workers, stop)
    }

    fn apply_workers(&self, x: Grid, workers: usize, stop: &AtomicBool) -> Result<Grid, String> {
        self.apply_workers_batched(x, workers, gru_batch(), stop)
    }

    fn apply_workers_batched(
        &self,
        mut x: Grid,
        workers: usize,
        batch: usize,
        stop: &AtomicBool,
    ) -> Result<Grid, String> {
        check(stop)?;
        if x.c != self.output.output || x.t > MAX_SEQUENCE || !(1..=GRU_BATCH).contains(&batch) {
            return Err(INVALID.into());
        }
        let c = x.c;
        let h = self.hidden;
        let time = x.t;
        let mut lanes = x.sequences(true);
        parallel::blocks(&mut lanes, 1, workers, |_, lanes| {
            let count = lanes.len().min(batch);
            // Per worker: <=4*400*(c+2h) floats plus bounded gate tile.
            // Reuse the panels across groups; last group may be partial.
            let mut normalized = vec![0.; count * time * c];
            let mut joined = vec![0.; count * time * 2 * h];
            for group in lanes.chunks_mut(batch) {
                check(stop)?;
                let count = group.len();
                let normalized = &mut normalized[..count * time * c];
                let joined = &mut joined[..count * time * 2 * h];
                for (lane, sequence) in group.iter().enumerate() {
                    for (t, source) in sequence.iter().enumerate() {
                        check(stop)?;
                        let at = (t * count + lane) * c;
                        self.norm.apply(source, &mut normalized[at..at + c])?;
                    }
                }
                self.forward
                    .run_group(normalized, joined, count, false, stop)?;
                self.backward
                    .run_group(normalized, joined, count, true, stop)?;
                self.output.apply_rows(joined, normalized, stop)?;
                for (lane, sequence) in group.iter_mut().enumerate() {
                    for (t, destination) in sequence.iter_mut().enumerate() {
                        check(stop)?;
                        let at = (t * count + lane) * c;
                        for (dst, &v) in destination.iter_mut().zip(&normalized[at..at + c]) {
                            *dst += v;
                        }
                    }
                }
            }
            Ok(())
        })?;
        drop(lanes);
        x.finite(stop)?;
        Ok(x)
    }
}

#[cfg(test)]
mod tests;
