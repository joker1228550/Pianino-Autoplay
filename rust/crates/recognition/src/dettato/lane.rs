//! Native convolutional pathway of the Dettato 2.0.1 LaneNet.
//! Adapted from KobiMusic 097b0bd transcriber/model.py, Apache-2.0.
//! All weights are loaded by exact name, shape and dtype from SafeTensors.
//! This is not a complete transcriber: attention/GRU must be inserted
//! between blocks before probabilities are valid for real recognition.
use super::{
    INVALID, check,
    network::timed,
    nn::{Conv, ConvSpec, Norm, gelu, param, sigmoid},
    packed, parallel,
    sequence::LayerNorm,
    tensors::Index,
};
use std::sync::atomic::AtomicBool;

pub use super::nn::Grid;

pub struct Stem {
    inorm: Norm,
    c1: Conv,
    n1: Norm,
    c2: Conv,
    n2: Norm,
    down: Conv,
    n3: Norm,
}

impl Stem {
    pub fn load(
        index: &Index<'_>,
        cin: usize,
        mid: usize,
        c: usize,
        time_stride: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        if !matches!(time_stride, 1 | 2) {
            return Err(INVALID.into());
        }
        let kt = if time_stride == 2 { 3 } else { 1 };
        let down = ConvSpec {
            stride: [time_stride, 3],
            ..ConvSpec::standard(mid, c, [kt, 3], [kt / 2, 1])
        };
        Ok(Self {
            inorm: Norm::load(index, "stem.inorm", cin, stop)?,
            c1: Conv::load(
                index,
                "stem.c1",
                ConvSpec::standard(cin, mid, [3, 3], [1, 1]),
                stop,
            )?,
            n1: Norm::load(index, "stem.n1", mid, stop)?,
            c2: Conv::load(
                index,
                "stem.c2",
                ConvSpec::standard(mid, mid, [3, 3], [1, 1]),
                stop,
            )?,
            n2: Norm::load(index, "stem.n2", mid, stop)?,
            down: Conv::load(index, "stem.down", down, stop)?,
            n3: Norm::load(index, "stem.n3", c, stop)?,
        })
    }

    pub fn apply(&self, mut x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        self.inorm.apply(&mut x, stop)?;
        let mut x = self.c1.apply(&x, stop)?;
        self.n1.apply(&mut x, stop)?;
        x.activate(gelu, stop)?;
        let mut x = self.c2.apply(&x, stop)?;
        self.n2.apply(&mut x, stop)?;
        x.activate(gelu, stop)?;
        let mut x = self.down.apply(&x, stop)?;
        self.n3.apply(&mut x, stop)?;
        Ok(x)
    }
}

#[derive(Clone)]
pub struct BlockConfig {
    pub channels: usize,
    pub kernel: usize,
    pub dilation: usize,
    pub expansion: usize,
    pub offsets: Vec<i32>,
}

pub struct LaneBlock {
    dw: Conv,
    taps: Vec<f32>,
    offsets: Vec<i32>,
    norm: BlockNorm,
    pw1: Conv,
    pw2: Conv,
    gamma: Vec<f32>,
}

enum BlockNorm {
    Batch(Norm),
    Layer(LayerNorm),
}

impl BlockNorm {
    fn apply(&self, x: &mut Grid, stop: &AtomicBool) -> Result<(), String> {
        match self {
            Self::Batch(norm) => norm.apply(x, stop),
            Self::Layer(norm) => {
                let mut row = vec![0.; x.c];
                for src in x.data.chunks_exact_mut(x.c) {
                    check(stop)?;
                    norm.apply(src, &mut row)?;
                    src.copy_from_slice(&row);
                }
                x.finite(stop)
            }
        }
    }
}

impl LaneBlock {
    /// Prefix must refer to the actual ModuleList index, e.g. layers.0
    /// or refine.0. Attention and GRU occupy their own indices.
    pub fn load(
        index: &Index<'_>,
        prefix: &str,
        cfg: &BlockConfig,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::load_kind(index, prefix, cfg, false, stop)
    }

    pub(super) fn load_grouper(
        index: &Index<'_>,
        prefix: &str,
        cfg: &BlockConfig,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::load_kind(index, prefix, cfg, true, stop)
    }

    fn load_kind(
        index: &Index<'_>,
        prefix: &str,
        cfg: &BlockConfig,
        grouper: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        let c = cfg.channels;
        if !(1..=2048).contains(&c)
            || !(1..=15).contains(&cfg.kernel)
            || cfg.kernel % 2 == 0
            || !(1..=16).contains(&cfg.dilation)
            || !(1..=4).contains(&cfg.expansion)
            || cfg.offsets.len() > 64
            || cfg.offsets.iter().any(|&o| !(-287..=287).contains(&o))
        {
            return Err(INVALID.into());
        }
        let hidden = c * cfg.expansion;
        let dw = ConvSpec {
            groups: c,
            dilation: [cfg.dilation, 1],
            ..ConvSpec::standard(c, c, [cfg.kernel, 1], [cfg.kernel / 2 * cfg.dilation, 0])
        };
        let mix = if grouper { "pm" } else { "pmix" };
        Ok(Self {
            dw: Conv::load(index, &format!("{prefix}.dw_t"), dw, stop)?,
            taps: packed::channel_taps(
                param(
                    index,
                    &format!("{prefix}.{mix}"),
                    "taps",
                    &[c, cfg.offsets.len()],
                    stop,
                )?,
                c,
                cfg.offsets.len(),
                stop,
            )?,
            offsets: cfg.offsets.clone(),
            norm: if grouper {
                BlockNorm::Layer(LayerNorm::named(
                    index,
                    &format!("{prefix}.norm"),
                    c,
                    true,
                    stop,
                )?)
            } else {
                BlockNorm::Batch(Norm::load(index, &format!("{prefix}.norm"), c, stop)?)
            },
            pw1: Conv::load(
                index,
                &format!("{prefix}.pw1"),
                ConvSpec::standard(c, hidden, [1, 1], [0, 0]),
                stop,
            )?,
            pw2: Conv::load(
                index,
                &format!("{prefix}.pw2"),
                ConvSpec::standard(hidden, c, [1, 1], [0, 0]),
                stop,
            )?,
            gamma: param(index, prefix, "gamma", &[c], stop)?,
        })
    }

    pub fn apply(&self, x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        let y = timed("lane_depthwise", || self.dw.apply(&x, stop))?;
        let mut mixed = Grid::zeros(y.c, y.t, y.p)?;
        // Every tap reads the original depthwise result, never a previously
        // mixed lane. Out-of-range pitch is zero, not a circular shift.
        let cost = y.data.len().saturating_mul(self.offsets.len().max(1));
        timed("lane_pitch_mix", || {
            parallel::blocks(
                &mut mixed.data,
                y.p * y.c,
                parallel::workers(y.t, cost),
                |first, frames| {
                    for (i, frame) in frames.chunks_exact_mut(y.p * y.c).enumerate() {
                        let t = first + i;
                        for (p, row) in frame.chunks_exact_mut(y.c).enumerate() {
                            check(stop)?;
                            for (k, &offset) in self.offsets.iter().enumerate() {
                                let Some(q) =
                                    p.checked_add_signed(offset as isize).filter(|&q| q < y.p)
                                else {
                                    continue;
                                };
                                let weights = &self.taps[k * y.c..(k + 1) * y.c];
                                for ((v, &source), &w) in
                                    row.iter_mut().zip(y.row(t, q)).zip(weights)
                                {
                                    *v += source * w;
                                }
                            }
                            for (v, &source) in row.iter_mut().zip(y.row(t, p)) {
                                *v += source;
                            }
                        }
                    }
                    Ok(())
                },
            )
        })?;
        drop(y);
        timed("lane_norm", || self.norm.apply(&mut mixed, stop))?;
        let hidden = self.pw1.pointwise_width(&mixed)?;
        let cost = mixed.data.len().saturating_mul(hidden).saturating_mul(2);
        let workers = parallel::workers(mixed.t * mixed.p, cost);
        timed("lane_projection_pair", || {
            self.project(&x, mixed, hidden, workers, stop)
        })
    }

    /// Stream both pointwise layers, GELU and the residual through bounded
    /// row panels. No full-sized expanded hidden or extra output grid.
    fn project(
        &self,
        residual: &Grid,
        mut mixed: Grid,
        hidden: usize,
        workers: usize,
        stop: &AtomicBool,
    ) -> Result<Grid, String> {
        check(stop)?;
        if residual.shape() != mixed.shape()
            || self.gamma.len() != mixed.c
            || hidden != self.pw1.pointwise_width(&mixed)?
        {
            return Err(INVALID.into());
        }
        // Validate the second projection against the original geometry
        // without allocating the expanded grid.
        self.pw2
            .check_pointwise_shape(hidden, mixed.t, mixed.p, mixed.c)?;
        const PANEL: usize = 64;
        let c = mixed.c;
        parallel::blocks(&mut mixed.data, c, workers, |first, rows| {
            let count = (rows.len() / c).min(PANEL);
            let mut expanded = vec![0.; count * hidden];
            let mut projected = vec![0.; count * c];
            for (panel, dst) in rows.chunks_mut(PANEL * c).enumerate() {
                check(stop)?;
                let n = dst.len() / c;
                let expanded = &mut expanded[..n * hidden];
                let projected = &mut projected[..n * c];
                self.pw1.pointwise_rows(dst, expanded, stop)?;
                for chunk in expanded.chunks_mut(16384) {
                    check(stop)?;
                    for value in chunk {
                        *value = gelu(*value);
                        if !value.is_finite() {
                            return Err(INVALID.into());
                        }
                    }
                }
                self.pw2.pointwise_rows(expanded, projected, stop)?;
                let start = (first + panel * PANEL) * c;
                let source = &residual.data[start..start + dst.len()];
                for ((row, projected), source) in dst
                    .chunks_exact_mut(c)
                    .zip(projected.chunks_exact(c))
                    .zip(source.chunks_exact(c))
                {
                    check(stop)?;
                    for (((value, &v), &s), &gamma) in
                        row.iter_mut().zip(projected).zip(source).zip(&self.gamma)
                    {
                        *value = s + v * gamma;
                        if !value.is_finite() {
                            return Err(INVALID.into());
                        }
                    }
                }
            }
            Ok(())
        })?;
        check(stop)?;
        Ok(mixed)
    }
}

pub struct Temporal {
    down: Conv,
    up_norm: Norm,
}

impl Temporal {
    pub fn load(index: &Index<'_>, c: usize, stop: &AtomicBool) -> Result<Self, String> {
        let spec = ConvSpec {
            stride: [2, 1],
            groups: c,
            ..ConvSpec::standard(c, c, [3, 1], [1, 0])
        };
        Ok(Self {
            down: Conv::load(index, "down", spec, stop)?,
            up_norm: Norm::load(index, "up_norm", c, stop)?,
        })
    }

    pub fn down(&self, x: &Grid, stop: &AtomicBool) -> Result<Grid, String> {
        self.down.apply(x, stop)
    }

    /// Repeat frames twice and clip to the original, possibly odd length.
    /// Add the stem skip before the frozen batch norm, as upstream.
    pub fn restore(&self, low: &Grid, mut skip: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        check(stop)?;
        if low.c != skip.c || low.p != skip.p || low.t != skip.t.div_ceil(2) {
            return Err(INVALID.into());
        }
        for t in 0..skip.t {
            check(stop)?;
            for p in 0..skip.p {
                for (dst, &src) in skip.row_mut(t, p).iter_mut().zip(low.row(t / 2, p)) {
                    *dst += src;
                }
            }
        }
        self.up_norm.apply(&mut skip, stop)?;
        Ok(skip)
    }
}

pub struct Head {
    conv: Conv,
}

impl Head {
    pub fn load(index: &Index<'_>, c: usize, stop: &AtomicBool) -> Result<Self, String> {
        Ok(Self {
            conv: Conv::load(
                index,
                "head",
                ConvSpec::standard(c, 6, [1, 1], [0, 0]),
                stop,
            )?,
        })
    }

    /// Caller must supply the completed hidden representation, including
    /// attention and GRU. The result is [time, pitch, six probabilities].
    pub fn probabilities(&self, hidden: &Grid, stop: &AtomicBool) -> Result<Grid, String> {
        let mut out = self.conv.apply(hidden, stop)?;
        out.activate(sigmoid, stop)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
