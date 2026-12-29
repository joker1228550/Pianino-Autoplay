//! Dettato 2.0.1 NoteNet (CPU), adapted from KobiMusic 097b0bd,
//! grouper/model.py, Apache-2.0. Learned audio and tap projections,
//! note transformer and per-note/track heads. No automatic activation.
use super::{
    INVALID, check,
    evidence::CHANNELS,
    frontend,
    grouper::{self, Window},
    grouper_audio,
    grouper_lane::{self, LaneFront},
    grouper_predictions::{self, SongPredictions},
    half::unpack,
    instruments::{self, COUNT},
    nn::{gelu, gelu_f64, param},
    sequence::{LayerNorm, Linear, NoteBlock},
    tensors::Index,
};
use pianino_midi::legacy::JsonReader;
use std::sync::atomic::AtomicBool;

const AUDIO_CHANNELS: usize = 9;
const MAX_TOKENS: usize = 4096;

#[derive(Clone)]
pub struct Config {
    d: usize,
    depth: usize,
    heads: usize,
    ff: usize,
    embedding: usize,
    harmonics: usize,
    sustain: usize,
    lane: grouper_lane::Config,
    taps: Vec<usize>,
    tap_hidden: usize,
    position_scale: f32,
}

impl Config {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 16384 {
            return Err(INVALID.into());
        }
        let mut cfg = Self {
            d: 176,
            depth: 7,
            heads: 4,
            ff: 352,
            embedding: 32,
            harmonics: 10,
            sustain: 4,
            lane: grouper_lane::Config {
                channels: 128,
                depth: 6,
                stride: 8,
                attention: 2,
                expansion: 2,
                lanes: 96,
            },
            taps: vec![0, 1, 2],
            tap_hidden: 256,
            position_scale: 10.,
        };
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        r.object(&["model", "instruments"], |r, key| {
            if key == "instruments" {
                return instruments::read(r);
            }
            if key != "model" {
                return r.skip(0);
            }
            r.object(&[], |r, key| {
                let uint =
                    |r: &mut JsonReader<'_>| r.number()?.parse::<usize>().map_err(|_| INVALID);
                match key {
                    "d" => cfg.d = uint(r)?,
                    "depth" => cfg.depth = uint(r)?,
                    "heads" => cfg.heads = uint(r)?,
                    "ff" => cfg.ff = uint(r)?,
                    "emb" => cfg.embedding = uint(r)?,
                    "hd" => cfg.harmonics = uint(r)?,
                    "hd_sus" => cfg.sustain = uint(r)?,
                    "lanes" => cfg.lane.channels = uint(r)?,
                    "lane_depth" => cfg.lane.depth = uint(r)?,
                    "lane_ts" => cfg.lane.stride = uint(r)?,
                    "lane_attn" => cfg.lane.attention = uint(r)?,
                    "lane_exp" => cfg.lane.expansion = uint(r)?,
                    "n_lanes" => cfg.lane.lanes = uint(r)?,
                    "s15_taps" => {
                        cfg.taps.clear();
                        r.array(|r| {
                            if cfg.taps.len() == 3 {
                                return Err(INVALID);
                            }
                            cfg.taps.push(uint(r)?);
                            Ok(())
                        })?;
                    }
                    "s15_hid" => cfg.tap_hidden = uint(r)?,
                    "s15_dim" => {
                        if uint(r)? != CHANNELS {
                            return Err(INVALID);
                        }
                    }
                    "pos_scale" => cfg.position_scale = r.real()? as f32,
                    _ => return Err(INVALID),
                }
                Ok(())
            })
        })?;
        r.finish()?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<(), String> {
        self.lane.validate()?;
        if !(1..=384).contains(&self.d)
            || !(1..=16).contains(&self.depth)
            || !(1..=32).contains(&self.heads)
            || self.d % self.heads != 0
            || !(1..=1536).contains(&self.ff)
            || !(1..=128).contains(&self.embedding)
            || !(1..=32).contains(&self.harmonics)
            || !(1..=16).contains(&self.sustain)
            || !(1..=3).contains(&self.taps.len())
            || self.taps.iter().any(|&i| i >= 3)
            || !(1..=1024).contains(&self.tap_hidden)
            || !(0.1..=100.).contains(&self.position_scale)
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
}

struct Mlp {
    first: Linear,
    last: Linear,
    hidden: usize,
}

impl Mlp {
    fn load(
        index: &Index<'_>,
        prefix: &str,
        input: usize,
        hidden: usize,
        output: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Ok(Self {
            first: Linear::load(index, &format!("{prefix}.0"), input, hidden, stop)?,
            last: Linear::load(index, &format!("{prefix}.2"), hidden, output, stop)?,
            hidden,
        })
    }

    fn add(
        &self,
        input: &[f32],
        output: &mut [f32],
        scratch: &mut Vec<f32>,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        scratch.resize(self.hidden + output.len(), 0.);
        let (hidden, dst) = scratch.split_at_mut(self.hidden);
        self.first.apply(input, hidden, stop)?;
        for v in &mut *hidden {
            *v = gelu(*v);
        }
        self.last.apply(hidden, dst, stop)?;
        for (a, &b) in output.iter_mut().zip(dst.iter()) {
            *a += b;
        }
        Ok(())
    }
}

pub struct Prediction {
    pub probabilities: [f32; COUNT],
    pub embedding: Vec<f32>,
    pub keep_logit: f32,
    pub hidden: Vec<f32>,
}

pub struct Model {
    cfg: Config,
    front: frontend::Plan,
    prior: Vec<f32>,
    demix: Mlp,
    profile: Mlp,
    lane: LaneFront,
    tap_norm: LayerNorm,
    tap: Mlp,
    pitch: Vec<f32>,
    feat: Mlp,
    ln_in: LayerNorm,
    blocks: Vec<NoteBlock>,
    ln_out: LayerNorm,
    inst: Linear,
    emb: Linear,
    keep: Linear,
    th: [Linear; 3],
}

fn softmax(row: &mut [f32]) -> Result<(), String> {
    let max = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut total = 0.;
    for x in &mut *row {
        *x = (*x - max).exp();
        total += *x;
    }
    if !total.is_finite() || total <= 0. {
        return Err(INVALID.into());
    }
    for x in row {
        *x /= total;
    }
    Ok(())
}

fn unit(row: &mut [f32]) -> Result<(), String> {
    let norm = row
        .iter()
        .map(|&x| f64::from(x).powi(2))
        .sum::<f64>()
        .sqrt();
    if !norm.is_finite() {
        return Err(INVALID.into());
    }
    let div = norm.max(1e-12);
    for x in row {
        *x = (f64::from(*x) / div) as f32;
    }
    Ok(())
}

impl Model {
    #[cfg(feature = "frontend-research")]
    pub(super) fn select_portable_research(&mut self) {
        self.front.select_portable_research();
    }

    pub fn load(cfg: &Config, index: &Index<'_>, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        cfg.validate()?;
        let d = cfg.d;
        let mut blocks = Vec::with_capacity(cfg.depth);
        for i in 0..cfg.depth {
            blocks.push(NoteBlock::load(
                index,
                &format!("blocks.{i}"),
                d,
                cfg.heads,
                cfg.ff,
                stop,
            )?);
        }
        Ok(Self {
            cfg: cfg.clone(),
            front: frontend::Plan::new(&frontend::Config::default())?,
            prior: param(index, "hd", "prior", &[cfg.harmonics], stop)?,
            demix: Mlp::load(
                index,
                "hd.enc",
                cfg.harmonics * (11 + cfg.sustain),
                160,
                d,
                stop,
            )?,
            profile: Mlp::load(index, "prof.net", 4 * AUDIO_CHANNELS, 64, d, stop)?,
            lane: LaneFront::load(index, cfg.lane, AUDIO_CHANNELS, d, stop)?,
            tap_norm: LayerNorm::load(index, "s15_ln", CHANNELS, stop)?,
            tap: Mlp::load(
                index,
                "s15_net",
                CHANNELS * cfg.taps.len(),
                cfg.tap_hidden,
                d,
                stop,
            )?,
            pitch: param(index, "pitch_emb", "weight", &[128, d], stop)?,
            feat: Mlp::load(index, "feat", 11, 64, d, stop)?,
            ln_in: LayerNorm::load(index, "ln_in", d, stop)?,
            blocks,
            ln_out: LayerNorm::load(index, "ln_out", d, stop)?,
            inst: Linear::load(index, "heads.inst", d, COUNT, stop)?,
            emb: Linear::load(index, "heads.emb", d, cfg.embedding, stop)?,
            keep: Linear::load(index, "heads.keep", d, 1, stop)?,
            th: [
                Linear::load(index, "heads.th.0", d + 6, d, stop)?,
                Linear::load(index, "heads.th.2", d, d, stop)?,
                Linear::load(index, "heads.th.4", d, COUNT, stop)?,
            ],
        })
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.cfg.d, self.cfg.embedding)
    }

    fn add_taps(
        &self,
        window: &Window,
        tokens: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let n = window.notes.len();
        let mut means = vec![[0f64; CHANNELS]; self.cfg.taps.len()];
        let mut vars = means.clone();
        for row in &window.taps {
            check(stop)?;
            for (&i, mean) in self.cfg.taps.iter().zip(&mut means) {
                for (sum, &v) in mean.iter_mut().zip(&row[i]) {
                    let v = unpack(v);
                    if !v.is_finite() {
                        return Err(INVALID.into());
                    }
                    *sum += f64::from(v);
                }
            }
        }
        for mean in &mut means {
            for v in mean {
                *v /= n as f64;
            }
        }
        for row in &window.taps {
            check(stop)?;
            for ((&i, mean), var) in self.cfg.taps.iter().zip(&means).zip(&mut vars) {
                for ((sum, &m), &v) in var.iter_mut().zip(mean).zip(&row[i]) {
                    *sum += (f64::from(unpack(v)) - m).powi(2);
                }
            }
        }
        for var in &mut vars {
            for v in var {
                *v = (*v / n as f64).sqrt().max(1e-3);
            }
        }
        let mut input = [0.; CHANNELS];
        let mut flat = vec![0.; CHANNELS * self.cfg.taps.len()];
        let mut scratch = Vec::new();
        for (row, token) in window.taps.iter().zip(tokens.chunks_exact_mut(self.cfg.d)) {
            check(stop)?;
            for (((&i, mean), var), dst) in self
                .cfg
                .taps
                .iter()
                .zip(&means)
                .zip(&vars)
                .zip(flat.chunks_exact_mut(CHANNELS))
            {
                for (((out, &m), &s), &v) in input.iter_mut().zip(mean).zip(var).zip(&row[i]) {
                    *out = ((f64::from(unpack(v)) - m) / s) as f32;
                }
                self.tap_norm.apply(&input, dst)?;
            }
            self.tap.add(&flat, token, &mut scratch, stop)?;
        }
        Ok(())
    }

    pub fn predict(&self, window: &Window, stop: &AtomicBool) -> Result<Vec<Prediction>, String> {
        check(stop)?;
        let n = window.notes.len();
        let d = self.cfg.d;
        if !(1..=MAX_TOKENS).contains(&n)
            || window.taps.len() != n
            || !(1..=n).contains(&window.real_count)
            || n != window.real_count.max(4)
        {
            return Err(INVALID.into());
        }
        let mut tokens = vec![0.; n * d];
        let mut scratch = Vec::new();
        for (note, token) in window.notes.iter().zip(tokens.chunks_exact_mut(d)) {
            check(stop)?;
            if !note.iter().all(|v| v.is_finite())
                || !(-0.5..=25.).contains(&note[0])
                || note[1] <= note[0]
                || !(0.0..=127.).contains(&note[2])
                || note[2].fract() != 0.
                || !matches!(note[3], 0. | 1.)
                || !note[4..].iter().all(|v| (0.0..=1.).contains(v))
            {
                return Err(INVALID.into());
            }
            let p = note[2] as usize * d;
            token.copy_from_slice(&self.pitch[p..p + d]);
            let mut scalars = [0.; 11];
            scalars[0] = (note[1] - note[0]).max(0.01).ln();
            scalars[1..10].copy_from_slice(&note[3..12]);
            scalars[10] = note[2] / 64. - 1.;
            self.feat.add(&scalars, token, &mut scratch, stop)?;
        }
        let features = self.front.compute_grouper(&window.audio, stop)?;
        #[cfg(feature = "frontend-research")]
        super::combined_research::features(false, &window.audio, &features, stop)?;
        if features.channels != AUDIO_CHANNELS {
            return Err(INVALID.into());
        }
        grouper_audio::readers(
            &features,
            &window.notes,
            &self.prior,
            self.cfg.sustain,
            stop,
            |i, demix, profile| {
                let token = &mut tokens[i * d..(i + 1) * d];
                self.demix.add(demix, token, &mut scratch, stop)?;
                self.profile.add(profile, token, &mut scratch, stop)
            },
        )?;
        self.lane.add(&features, &window.notes, &mut tokens, stop)?;
        drop(features);
        self.add_taps(window, &mut tokens, stop)?;
        let mut normal = vec![0.; d];
        for row in tokens.chunks_exact_mut(d) {
            check(stop)?;
            self.ln_in.apply(row, &mut normal)?;
            row.copy_from_slice(&normal);
        }
        let positions: Vec<_> = window
            .notes
            .iter()
            .map(|n| n[0] * self.cfg.position_scale)
            .collect();
        for block in &self.blocks {
            block.apply(&mut tokens, &positions, stop)?;
        }
        let mut out = Vec::with_capacity(window.real_count);
        for row in tokens.chunks_exact(d).take(window.real_count) {
            check(stop)?;
            self.ln_out.apply(row, &mut normal)?;
            let mut probabilities = [0.; COUNT];
            self.inst.apply(&normal, &mut probabilities, stop)?;
            softmax(&mut probabilities)?;
            let mut embedding = vec![0.; self.cfg.embedding];
            self.emb.apply(&normal, &mut embedding, stop)?;
            unit(&mut embedding)?;
            let mut keep = [0.];
            self.keep.apply(&normal, &mut keep, stop)?;
            out.push(Prediction {
                probabilities,
                embedding,
                keep_logit: keep[0],
                hidden: normal.clone(),
            });
        }
        Ok(out)
    }

    pub fn predict_song(
        &self,
        audio: &grouper::Audio,
        rows: &[grouper::Row],
        config: grouper::Config,
        stop: &AtomicBool,
    ) -> Result<SongPredictions, String> {
        grouper_predictions::collect(audio, rows, config, self.dimensions(), stop, |window| {
            self.predict(window, stop)
        })
    }

    /// Track head uses F64 accumulation and log-softmax, as the upstream
    /// decode path. The shared bounded-error GELU approximation remains.
    pub fn track_log_probs(
        &self,
        features: &[f64],
        stop: &AtomicBool,
    ) -> Result<[f64; COUNT], String> {
        check(stop)?;
        if features.len() != self.cfg.d + 6 || !features.iter().all(|v| v.is_finite()) {
            return Err(INVALID.into());
        }
        let mut x = vec![0.; self.cfg.d];
        let mut y = vec![0.; self.cfg.d];
        self.th[0].apply_f64(features, &mut x, stop)?;
        for v in &mut x {
            *v = gelu_f64(*v);
        }
        self.th[1].apply_f64(&x, &mut y, stop)?;
        for v in &mut y {
            *v = gelu_f64(*v);
        }
        let mut out = [0.; COUNT];
        self.th[2].apply_f64(&y, &mut out, stop)?;
        let max = out.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        for v in &mut out {
            *v -= max;
        }
        let log_sum = out.iter().map(|v| v.exp()).sum::<f64>().ln();
        for v in &mut out {
            *v -= log_sum;
            if !v.is_finite() {
                return Err(INVALID.into());
            }
        }
        Ok(out)
    }

    pub fn track_head(&self, features: &[f32], stop: &AtomicBool) -> Result<[f32; COUNT], String> {
        let features: Vec<_> = features.iter().map(|&v| f64::from(v)).collect();
        Ok(self
            .track_log_probs(&features, stop)?
            .map(|v| v.exp() as f32))
    }
}

#[cfg(test)]
mod tests;
