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
use std::{
    sync::{Mutex, OnceLock, atomic::AtomicBool},
    time::Instant,
};

const PROJECTION_PANEL: usize = 64;
const BREAKDOWN_NAMES: [&str; 5] = [
    "lane_worker_mix_norm",
    "lane_worker_pw1",
    "lane_worker_gelu",
    "lane_worker_pw2",
    "lane_worker_residual",
];

fn breakdown_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_LANE_BREAKDOWN").as_deref() == Ok("1"))
}

#[derive(Default)]
struct LaneBreakdown {
    nanos: Mutex<[u128; BREAKDOWN_NAMES.len()]>,
}

impl LaneBreakdown {
    fn accumulate(&self, sample: [u128; BREAKDOWN_NAMES.len()]) -> Result<(), String> {
        let mut nanos = self.nanos.lock().map_err(|_| INVALID)?;
        for (total, value) in nanos.iter_mut().zip(sample) {
            *total = total.saturating_add(value);
        }
        Ok(())
    }

    fn emit(&self, ok: bool) {
        if let Ok(nanos) = self.nanos.lock() {
            for (&name, &ns) in BREAKDOWN_NAMES.iter().zip(nanos.iter()) {
                // Sum of elapsed times inside independent workers, NOT
                // exclusive process CPU or block wall time.
                eprintln!(
                    r#"{{"layer_profile":"{name}","elapsed_us":{},"ok":{ok}}}"#,
                    ns / 1000
                );
            }
        }
    }
}

#[inline]
fn measure_part<T>(
    enabled: bool,
    nanos: &mut u128,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if !enabled {
        return work();
    }
    let start = Instant::now();
    let result = work();
    *nanos = nanos.saturating_add(start.elapsed().as_nanos());
    result
}

pub(super) fn fused_panels() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_LANE_FUSED").as_deref() != Ok("0"))
}

/// Diagnostic override; production remains unplanned.
pub(super) fn pitch_plan_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    fused_panels()
        && *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_LANE_PLAN").as_deref() == Ok("1"))
}

/// Effective fused projection panel width.
pub(super) fn projection_panel() -> usize {
    static WIDTH: OnceLock<usize> = OnceLock::new();
    if !fused_panels() {
        return PROJECTION_PANEL;
    }
    *WIDTH.get_or_init(|| {
        std::env::var("PIANINO_DETTATO_LANE_PANEL")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|n| matches!(n, 32 | 64 | 128))
            .unwrap_or(PROJECTION_PANEL)
    })
}

/// Release superseded stem grids immediately. Retain the original
/// allocation lifetime as an explicit diagnostic comparison.
pub(super) fn release_stem_grids() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_GRID_RELEASE").as_deref() != Ok("0"))
}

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

    pub fn apply(&self, x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        if release_stem_grids() {
            self.apply_releasing(x, stop)
        } else {
            self.apply_retained(x, stop)
        }
    }

    fn apply_releasing(&self, mut x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        self.inorm.apply(&mut x, stop)?;
        // Assignment drops the old Vec after the convolution returns.
        // Shadowing retained all preceding grids until the scope ended.
        x = self.c1.apply(&x, stop)?;
        self.n1.apply(&mut x, stop)?;
        x.activate(gelu, stop)?;
        x = self.c2.apply(&x, stop)?;
        self.n2.apply(&mut x, stop)?;
        x.activate(gelu, stop)?;
        x = self.down.apply(&x, stop)?;
        self.n3.apply(&mut x, stop)?;
        Ok(x)
    }

    fn apply_retained(&self, mut x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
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
    fn apply_row(&self, row: &mut [f32], scratch: &mut [f32]) -> Result<(), String> {
        match self {
            Self::Batch(norm) => norm.apply_row(row),
            Self::Layer(norm) => {
                norm.apply(row, scratch)?;
                row.copy_from_slice(scratch);
                Ok(())
            }
        }
    }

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
        timed("lane_post_depthwise", || {
            if fused_panels() {
                let hidden = self.pw1.pointwise_width(&x)?;
                let cost = x.data.len().saturating_mul(hidden).saturating_mul(2);
                let workers = parallel::workers(x.t * x.p, cost);
                self.apply_fused(x, &y, hidden, workers, stop)
            } else {
                self.apply_full(x, y, stop)
            }
        })
    }

    // All taps read the immutable depthwise grid. The destination must
    // start at zero, and its original lane is added only after the taps.
    fn mix_row(&self, y: &Grid, t: usize, p: usize, row: &mut [f32]) {
        for (k, &offset) in self.offsets.iter().enumerate() {
            let Some(q) = p.checked_add_signed(offset as isize).filter(|&q| q < y.p) else {
                continue;
            };
            let weights = &self.taps[k * y.c..(k + 1) * y.c];
            for ((v, &source), &w) in row.iter_mut().zip(y.row(t, q)).zip(weights) {
                *v += source * w;
            }
        }
        for (v, &source) in row.iter_mut().zip(y.row(t, p)) {
            *v += source;
        }
    }

    // Candidate: resolve every zero-padding decision once per pitch.
    // Keep original tap order, including duplicates and zero offsets.
    fn pitch_mix_plan(&self, pitch: usize) -> Vec<Vec<(usize, usize)>> {
        (0..pitch)
            .map(|p| {
                self.offsets
                    .iter()
                    .enumerate()
                    .filter_map(|(k, &offset)| {
                        p.checked_add_signed(offset as isize)
                            .filter(|&q| q < pitch)
                            .map(|q| (q, k))
                    })
                    .collect()
            })
            .collect()
    }

    fn mix_row_planned(
        &self,
        y: &Grid,
        t: usize,
        p: usize,
        row: &mut [f32],
        routes: &[(usize, usize)],
    ) {
        for &(q, k) in routes {
            let weights = &self.taps[k * y.c..(k + 1) * y.c];
            for ((v, &source), &w) in row.iter_mut().zip(y.row(t, q)).zip(weights) {
                *v += source * w;
            }
        }
        for (v, &source) in row.iter_mut().zip(y.row(t, p)) {
            *v += source;
        }
    }

    fn apply_full(&self, x: Grid, y: Grid, stop: &AtomicBool) -> Result<Grid, String> {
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
                            self.mix_row(&y, t, p, row);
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

    /// Once depthwise convolution has finished, the residual grid is
    /// independent per row. Fuse pitch mixing, normalization and both
    /// projections into bounded panels, then update that grid in place.
    fn apply_fused(
        &self,
        x: Grid,
        y: &Grid,
        hidden: usize,
        workers: usize,
        stop: &AtomicBool,
    ) -> Result<Grid, String> {
        self.apply_fused_mode(
            x,
            y,
            hidden,
            workers,
            (pitch_plan_enabled(), projection_panel()),
            stop,
        )
    }

    // Explicit candidates are exercised by exact tests and original-weight A/B.
    fn apply_fused_mode(
        &self,
        x: Grid,
        y: &Grid,
        hidden: usize,
        workers: usize,
        mode: (bool, usize),
        stop: &AtomicBool,
    ) -> Result<Grid, String> {
        let profile = breakdown_enabled().then(LaneBreakdown::default);
        let result = self.apply_fused_profiled(x, y, hidden, workers, mode, profile.as_ref(), stop);
        if let Some(profile) = profile {
            profile.emit(result.is_ok());
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_fused_profiled(
        &self,
        mut x: Grid,
        y: &Grid,
        hidden: usize,
        workers: usize,
        mode: (bool, usize),
        profile: Option<&LaneBreakdown>,
        stop: &AtomicBool,
    ) -> Result<Grid, String> {
        check(stop)?;
        let (planned, panel_width) = mode;
        if !matches!(panel_width, 32 | 64 | 128)
            || x.shape() != y.shape()
            || self.gamma.len() != x.c
            || hidden != self.pw1.pointwise_width(&x)?
        {
            return Err(INVALID.into());
        }
        self.pw2.check_pointwise_shape(hidden, x.t, x.p, x.c)?;
        let (c, pitch) = (x.c, x.p);
        let plan = planned.then(|| self.pitch_mix_plan(pitch));
        parallel::blocks(&mut x.data, c, workers, |first, rows| {
            let count = (rows.len() / c).min(panel_width);
            let mut mixed = vec![0.; count * c];
            let mut expanded = vec![0.; count * hidden];
            let mut normal = vec![0.; c];
            let mut times = [0; BREAKDOWN_NAMES.len()];
            let enabled = profile.is_some();
            for (panel, residual) in rows.chunks_mut(panel_width * c).enumerate() {
                check(stop)?;
                let count = residual.len() / c;
                let mixed = &mut mixed[..count * c];
                let expanded = &mut expanded[..count * hidden];
                let start = first + panel * panel_width;
                measure_part(enabled, &mut times[0], || {
                    for (i, row) in mixed.chunks_exact_mut(c).enumerate() {
                        check(stop)?;
                        row.fill(0.);
                        let lane = start + i;
                        let p = lane % pitch;
                        if let Some(plan) = &plan {
                            self.mix_row_planned(y, lane / pitch, p, row, &plan[p]);
                        } else {
                            self.mix_row(y, lane / pitch, p, row);
                        }
                        self.norm.apply_row(row, &mut normal)?;
                    }
                    Ok(())
                })?;
                measure_part(enabled, &mut times[1], || {
                    self.pw1.pointwise_rows(mixed, expanded, stop)
                })?;
                measure_part(enabled, &mut times[2], || activate_expanded(expanded, stop))?;
                measure_part(enabled, &mut times[3], || {
                    self.pw2.pointwise_rows(expanded, mixed, stop)
                })?;
                measure_part(enabled, &mut times[4], || {
                    for (row, projected) in residual.chunks_exact_mut(c).zip(mixed.chunks_exact(c))
                    {
                        check(stop)?;
                        for ((value, &v), &gamma) in row.iter_mut().zip(projected).zip(&self.gamma)
                        {
                            *value += v * gamma;
                            if !value.is_finite() {
                                return Err(INVALID.into());
                            }
                        }
                    }
                    Ok(())
                })?;
            }
            if let Some(profile) = profile {
                profile.accumulate(times)?;
            }
            Ok(())
        })?;
        check(stop)?;
        Ok(x)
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
        let c = mixed.c;
        parallel::blocks(&mut mixed.data, c, workers, |first, rows| {
            let count = (rows.len() / c).min(PROJECTION_PANEL);
            let mut expanded = vec![0.; count * hidden];
            for (panel, dst) in rows.chunks_mut(PROJECTION_PANEL * c).enumerate() {
                check(stop)?;
                let n = dst.len() / c;
                let expanded = &mut expanded[..n * hidden];
                self.pw1.pointwise_rows(dst, expanded, stop)?;
                activate_expanded(expanded, stop)?;
                // pw1 has consumed the original panel. pw2 can write
                // directly into it: expanded and residual are disjoint.
                self.pw2.pointwise_rows(expanded, dst, stop)?;
                let start = (first + panel * PROJECTION_PANEL) * c;
                let source = &residual.data[start..start + dst.len()];
                for (row, source) in dst.chunks_exact_mut(c).zip(source.chunks_exact(c)) {
                    check(stop)?;
                    for ((value, &s), &gamma) in row.iter_mut().zip(source).zip(&self.gamma) {
                        *value = s + *value * gamma;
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

fn activate_expanded(expanded: &mut [f32], stop: &AtomicBool) -> Result<(), String> {
    for chunk in expanded.chunks_mut(16384) {
        check(stop)?;
        for value in chunk {
            *value = gelu(*value);
            if !value.is_finite() {
                return Err(INVALID.into());
            }
        }
    }
    check(stop)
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
