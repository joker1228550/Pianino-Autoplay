//! Native note-transformer Evidence Repairer for Dettato 2.0.1.
//! Adapted from KobiMusic 097b0bd, Apache-2.0, evidence/model.py.
//! Uses previously verified SafeTensors, Linear and repair window policy.
//! Batch one, real note tokens only; bounded scratch and cooperative cancel.
//! Actual trained weights and numerical/performance parity remain a gate.
use super::{
    INVALID, check,
    evidence::{self, FEATURES},
    network::timed,
    nn::{param, sigmoid},
    parallel,
    repair::{self, Input, Predictions, Repaired, Thresholds},
    repair_decode::{Decoder, Logits, N_DON, N_DR, N_INS},
    repair_features::{self, CONT, Local, periods},
    sequence::Linear,
    taps::Tap,
    tensors::Index,
    transcriber::{Candidate, Frame},
};
use pianino_midi::legacy::JsonReader;
use std::{
    f32::consts::TAU,
    sync::{OnceLock, atomic::AtomicBool},
};

/// Enable the replicated row optimization, retaining a serial override.
pub(super) fn parallel_rows() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_REPAIR_PARALLEL").as_deref() != Ok("0"))
}

const PARALLEL_MIN_ROWS: usize = 128;

fn repair_workers(n: usize, enabled: bool, cap: usize) -> (usize, usize) {
    if enabled && n >= PARALLEL_MIN_ROWS {
        let workers = cap.clamp(1, 4);
        (workers, workers)
    } else {
        (1, 1)
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    d: usize,
    layers: usize,
    heads: usize,
    hidden: usize,
}

impl Config {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 16384 {
            return Err(INVALID.into());
        }
        let mut cfg = Self {
            d: 192,
            layers: 9,
            heads: 6,
            hidden: 0,
        };
        let mut ff_mult = 3f64;
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        r.object(&["model"], |r, key| {
            if key != "model" {
                return r.skip(0);
            }
            r.object(&[], |r, key| {
                let uint =
                    |r: &mut JsonReader<'_>| r.number()?.parse::<usize>().map_err(|_| INVALID);
                match key {
                    "d" => cfg.d = uint(r)?,
                    "layers" => cfg.layers = uint(r)?,
                    "heads" => cfg.heads = uint(r)?,
                    "ff_mult" => ff_mult = r.real()?,
                    "n_ev" => {
                        if uint(r)? != FEATURES {
                            return Err(INVALID);
                        }
                    }
                    _ => return Err(INVALID),
                }
                Ok(())
            })
        })?;
        r.finish()?;
        if !(0.5..=4.).contains(&ff_mult)
            || !(32..=384).contains(&cfg.d)
            || !(1..=16).contains(&cfg.layers)
            || !(1..=16).contains(&cfg.heads)
            || cfg.d % cfg.heads != 0
            || cfg.d / cfg.heads < 28
        {
            return Err(INVALID.into());
        }
        cfg.hidden = (cfg.d as f64 * ff_mult / 32.).round_ties_even() as usize * 32;
        if !(32..=1536).contains(&cfg.hidden) {
            return Err(INVALID.into());
        }
        Ok(cfg)
    }
}

struct Rms {
    w: Vec<f32>,
}

impl Rms {
    fn load(index: &Index<'_>, name: &str, d: usize, stop: &AtomicBool) -> Result<Self, String> {
        Ok(Self {
            w: param(index, name, "w", &[d], stop)?,
        })
    }
    fn apply(&self, x: &[f32], out: &mut [f32]) -> Result<(), String> {
        if x.len() != self.w.len() || out.len() != x.len() {
            return Err(INVALID.into());
        }
        let variance = x.iter().map(|&v| f64::from(v * v)).sum::<f64>() / x.len() as f64;
        let variance = variance as f32;
        if !variance.is_finite() {
            return Err(INVALID.into());
        }
        let inv = (variance + 1e-6).sqrt().recip();
        for ((dst, &v), &w) in out.iter_mut().zip(x).zip(&self.w) {
            *dst = v * inv * w;
            if !dst.is_finite() {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
}

struct Mlp {
    first: Linear,
    last: Linear,
}
impl Mlp {
    fn load(
        index: &Index<'_>,
        name: &str,
        input: usize,
        d: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Ok(Self {
            first: Linear::load(index, &format!("{name}.0"), input, d, stop)?,
            last: Linear::load(index, &format!("{name}.2"), d, d, stop)?,
        })
    }
    fn add(
        &self,
        input: &[f32],
        out: &mut [f32],
        tmp: &mut [f32],
        scratch: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.first.apply(input, tmp, stop)?;
        for v in &mut *tmp {
            *v *= sigmoid(*v);
        }
        self.last.apply(tmp, scratch, stop)?;
        for (v, &x) in out.iter_mut().zip(scratch.iter()) {
            *v += x;
        }
        Ok(())
    }
}

struct Embed {
    inst: Vec<f32>,
    pitch: Vec<f32>,
    vel: Vec<f32>,
    continuous: Mlp,
    evidence: Mlp,
    norm: Rms,
}
impl Embed {
    fn load(index: &Index<'_>, d: usize, stop: &AtomicBool) -> Result<Self, String> {
        Ok(Self {
            inst: param(index, "emb.inst", "weight", &[130, d], stop)?,
            pitch: param(index, "emb.pitch", "weight", &[256, d], stop)?,
            vel: param(index, "emb.vel", "weight", &[16, d], stop)?,
            continuous: Mlp::load(index, "emb.cont", CONT, d, stop)?,
            evidence: Mlp::load(index, "emb.evm", FEATURES, d, stop)?,
            norm: Rms::load(index, "emb.norm", d, stop)?,
        })
    }
    fn encode(
        &self,
        notes: &[Local],
        ev: &[[f32; FEATURES]],
        d: usize,
        stop: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        if notes.len() != ev.len() {
            return Err(INVALID.into());
        }
        let features = repair_features::continuous(notes, stop)?;
        let mut out = vec![0.; notes.len() * d];
        let mut tmp = vec![0.; d];
        let mut scratch = vec![0.; d];
        let mut row = vec![0.; d];
        for (((n, c), e), dst) in notes
            .iter()
            .zip(&features)
            .zip(ev)
            .zip(out.chunks_exact_mut(d))
        {
            check(stop)?;
            if !e.iter().all(|v| v.is_finite()) {
                return Err(INVALID.into());
            }
            let p = usize::from(n.pitch) * d;
            let v = usize::from(n.velocity / 8) * d;
            for (j, dst) in row.iter_mut().enumerate() {
                *dst = self.inst[j] + self.pitch[p + j] + self.vel[v + j];
            }
            self.continuous
                .add(c, &mut row, &mut tmp, &mut scratch, stop)?;
            self.evidence
                .add(e, &mut row, &mut tmp, &mut scratch, stop)?;
            self.norm.apply(&row, dst)?;
        }
        Ok(out)
    }
}

// MultiAxisRope: adjacent pairs for the first 28 dimensions, unlike
// the transcriber's split-half time RoPE. The remaining channels pass through.
fn angles(notes: &[Local]) -> Vec<[(f32, f32); 14]> {
    let t = periods::<10>(0.02, 40.);
    let p = periods::<4>(2., 96.);
    notes
        .iter()
        .map(|n| {
            std::array::from_fn(|i| {
                let x = if i < 10 {
                    n.on * (TAU / t[i])
                } else {
                    f32::from(n.pitch) * (TAU / p[i - 10])
                };
                x.sin_cos()
            })
        })
        .collect()
}

fn rope(row: &mut [f32], angles: &[(f32, f32); 14]) {
    for (pair, &(s, c)) in row[..28].chunks_exact_mut(2).zip(angles) {
        let (a, b) = (pair[0], pair[1]);
        pair[0] = a * c - b * s;
        pair[1] = a * s + b * c;
    }
}

struct Attention {
    q: Linear,
    kv: Linear,
    out: Linear,
}
impl Attention {
    fn load(index: &Index<'_>, name: &str, d: usize, stop: &AtomicBool) -> Result<Self, String> {
        Ok(Self {
            q: Linear::without_bias(index, &format!("{name}.q"), d, d, stop)?,
            kv: Linear::without_bias(index, &format!("{name}.kv"), d, 2 * d, stop)?,
            out: Linear::without_bias(index, &format!("{name}.o"), d, d, stop)?,
        })
    }

    fn add(
        &self,
        tokens: &mut [f32],
        norm: &Rms,
        cfg: &Config,
        angle: &[[(f32, f32); 14]],
        workers: usize,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        let d = cfg.d;
        let hd = d / cfg.heads;
        let n = angle.len();
        if n == 0 || tokens.len() != n * d || !(1..=4).contains(&workers) {
            return Err(INVALID.into());
        }
        let mut q = vec![0.; n * d];
        let mut kv = vec![0.; n * 2 * d];
        let mut tmp = vec![0.; d];
        for (i, x) in tokens.chunks_exact(d).enumerate() {
            check(stop)?;
            norm.apply(x, &mut tmp)?;
            self.q.apply(&tmp, &mut q[i * d..(i + 1) * d], stop)?;
            self.kv
                .apply(&tmp, &mut kv[i * 2 * d..(i + 1) * 2 * d], stop)?;
            for h in 0..cfg.heads {
                let start = h * hd;
                rope(&mut q[i * d + start..i * d + start + hd], &angle[i]);
                rope(
                    &mut kv[i * 2 * d + start..i * 2 * d + start + hd],
                    &angle[i],
                );
            }
        }
        let scale = (hd as f32).sqrt().recip();
        parallel::blocks(tokens, d, workers, |first, rows| {
            let mut joined = vec![0.; d];
            let mut scores = vec![0.; n];
            let mut tmp = vec![0.; d];
            for (offset, x) in rows.chunks_exact_mut(d).enumerate() {
                let i = first + offset;
                check(stop)?;
                for h in 0..cfg.heads {
                    let start = h * hd;
                    let query = &q[i * d + start..i * d + start + hd];
                    let mut max = f32::NEG_INFINITY;
                    for (j, s) in scores.iter_mut().enumerate() {
                        if j % 128 == 0 {
                            check(stop)?;
                        }
                        let key = &kv[j * 2 * d + start..j * 2 * d + start + hd];
                        *s = query.iter().zip(key).map(|(&a, &b)| a * b).sum::<f32>() * scale;
                        if !s.is_finite() {
                            return Err(INVALID.into());
                        }
                        max = max.max(*s);
                    }
                    let mut total = 0.;
                    for s in &mut scores {
                        *s = (*s - max).exp();
                        total += *s;
                    }
                    let dst = &mut joined[start..start + hd];
                    dst.fill(0.);
                    for (j, &s) in scores.iter().enumerate() {
                        if j % 128 == 0 {
                            check(stop)?;
                        }
                        let value = &kv[j * 2 * d + d + start..j * 2 * d + d + start + hd];
                        for (a, &b) in dst.iter_mut().zip(value) {
                            *a += (s / total) * b;
                        }
                    }
                }
                self.out.apply(&joined, &mut tmp, stop)?;
                for (v, &z) in x.iter_mut().zip(&tmp) {
                    *v += z;
                }
            }
            Ok(())
        })
    }
}

struct Block {
    n1: Rms,
    att: Attention,
    n2: Rms,
    w1: Linear,
    w2: Linear,
}
impl Block {
    fn load(
        index: &Index<'_>,
        name: &str,
        cfg: &Config,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Ok(Self {
            n1: Rms::load(index, &format!("{name}.n1"), cfg.d, stop)?,
            att: Attention::load(index, &format!("{name}.att"), cfg.d, stop)?,
            n2: Rms::load(index, &format!("{name}.n2"), cfg.d, stop)?,
            w1: Linear::without_bias(index, &format!("{name}.ff.w1"), cfg.d, 2 * cfg.hidden, stop)?,
            w2: Linear::without_bias(index, &format!("{name}.ff.w2"), cfg.hidden, cfg.d, stop)?,
        })
    }
    fn apply(
        &self,
        x: &mut [f32],
        cfg: &Config,
        angle: &[[(f32, f32); 14]],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let (attention, feedforward) =
            repair_workers(angle.len(), parallel_rows(), parallel::worker_cap());
        self.apply_mode(x, cfg, angle, (attention, feedforward), stop)
    }

    fn apply_mode(
        &self,
        x: &mut [f32],
        cfg: &Config,
        angle: &[[(f32, f32); 14]],
        (attention, feedforward): (usize, usize),
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if !(1..=4).contains(&feedforward) {
            return Err(INVALID.into());
        }
        timed(format_args!("repair_attention_w{attention}"), || {
            self.att.add(x, &self.n1, cfg, angle, attention, stop)
        })?;
        timed(format_args!("repair_feedforward_w{feedforward}"), || {
            parallel::blocks(x, cfg.d, feedforward, |_, rows| {
                let mut normal = vec![0.; cfg.d];
                let mut hidden = vec![0.; 2 * cfg.hidden];
                for row in rows.chunks_exact_mut(cfg.d) {
                    check(stop)?;
                    self.n2.apply(row, &mut normal)?;
                    self.w1.apply(&normal, &mut hidden, stop)?;
                    let (a, b) = hidden.split_at_mut(cfg.hidden);
                    for (a, &b) in a.iter_mut().zip(b.iter()) {
                        *a = *a * sigmoid(*a) * b;
                    }
                    self.w2.apply(a, &mut normal, stop)?;
                    for (v, &a) in row.iter_mut().zip(&normal) {
                        *v += a;
                    }
                }
                Ok(())
            })
        })
    }
}

pub struct Model {
    cfg: Config,
    embed: Embed,
    blocks: Vec<Block>,
    norm: Rms,
    keep: Linear,
    don: Linear,
    dur: Linear,
    insert: [Linear; 2],
    decoder: Decoder,
}

impl Model {
    pub fn load(cfg: &Config, index: &Index<'_>, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        let d = cfg.d;
        let mut blocks = Vec::with_capacity(cfg.layers);
        for i in 0..cfg.layers {
            check(stop)?;
            blocks.push(Block::load(index, &format!("bb.blocks.{i}"), cfg, stop)?);
        }
        Ok(Self {
            cfg: cfg.clone(),
            embed: Embed::load(index, d, stop)?,
            blocks,
            norm: Rms::load(index, "bb.norm", d, stop)?,
            keep: Linear::load(index, "keep", d, 1, stop)?,
            don: Linear::load(index, "don", d, N_DON, stop)?,
            dur: Linear::load(index, "dur", d, N_DR, stop)?,
            insert: [
                Linear::load(index, "ins.0", d, N_INS, stop)?,
                Linear::load(index, "ins.1", d, N_INS, stop)?,
            ],
            decoder: Decoder::new(),
        })
    }

    fn encode(
        &self,
        notes: &[Local],
        ev: &[[f32; FEATURES]],
        stop: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        let mut x = self.embed.encode(notes, ev, self.cfg.d, stop)?;
        let angles = angles(notes);
        for b in &self.blocks {
            b.apply(&mut x, &self.cfg, &angles, stop)?;
        }
        let mut row = vec![0.; self.cfg.d];
        for x in x.chunks_exact_mut(self.cfg.d) {
            check(stop)?;
            self.norm.apply(x, &mut row)?;
            x.copy_from_slice(&row);
        }
        Ok(x)
    }

    fn logits(&self, x: &[f32], stop: &AtomicBool) -> Result<Logits, String> {
        let mut l = Logits::zeros();
        self.keep
            .apply(x, std::slice::from_mut(&mut l.keep), stop)?;
        self.don.apply(x, &mut l.don, stop)?;
        self.dur.apply(x, &mut l.dur, stop)?;
        for (h, l) in self.insert.iter().zip(&mut l.insert) {
            h.apply(x, l, stop)?;
        }
        Ok(l)
    }

    /// Actual learned predictions for a single owned window. Inputs must
    /// be row-aligned; there is no substitute/default prediction path.
    pub fn predict(
        &self,
        origin: f64,
        input: &[Input],
        ev: &[[f32; FEATURES]],
        stop: &AtomicBool,
    ) -> Result<Predictions, String> {
        let notes = repair_features::local(origin, input, stop)?;
        let encoded = self.encode(&notes, ev, stop)?;
        let mut result = Predictions {
            changes: Vec::with_capacity(notes.len()),
            insertions: Vec::with_capacity(2 * notes.len()),
        };
        for (&n, x) in notes.iter().zip(encoded.chunks_exact(self.cfg.d)) {
            check(stop)?;
            let (keep, ins) = self.decoder.decode(n, &self.logits(x, stop)?, stop)?;
            result.changes.push(keep);
            result.insertions.extend(ins);
        }
        Ok(result)
    }

    /// Connect the already implemented feature extractor and ownership
    /// policy to the neural model. Only one window's evidence is allocated
    /// (<=4096 x 769 floats); oversized windows follow the upstream rule.
    pub fn repair(
        &self,
        maps: &[Frame],
        hidden: &Tap,
        notes: &[Candidate],
        thresholds: Thresholds,
        stop: &AtomicBool,
    ) -> Result<Vec<Repaired>, String> {
        check(stop)?;
        if !(1..=1250).contains(&maps.len())
            || hidden.shape() != [maps.len(), 88, evidence::CHANNELS]
        {
            return Err(INVALID.into());
        }
        repair::apply(notes, thresholds, stop, |origin, rows| {
            let subset: Vec<_> = rows
                .iter()
                .map(|r| {
                    let n = &notes[r.source];
                    Candidate {
                        start: n.start,
                        end: n.end,
                        pitch: n.pitch,
                        confidence: n.confidence,
                        slot: n.slot,
                    }
                })
                .collect();
            let mut ev = vec![[0.; FEATURES]; rows.len()];
            evidence::extract(maps, hidden, &subset, stop, |i, row| {
                ev[i].copy_from_slice(row);
                Ok(())
            })?;
            self.predict(origin, rows, &ev, stop)
        })
    }
}

#[cfg(test)]
mod tests;
