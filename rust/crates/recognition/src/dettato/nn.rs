//! Batch-one CPU operators for the Dettato LaneNet. Internal storage is
//! [time, pitch, channel] to keep feature vectors contiguous. PyTorch
//! checkpoint weights retain OIHW order. No generic graph execution.
use super::{INVALID, check, packed, parallel, tensors::Index};
use std::sync::{OnceLock, atomic::AtomicBool};

const MAX_ELEMENTS: usize = 32 * 1024 * 1024;
const MAX_CHANNELS: usize = 2048;
const CONV_PANEL: usize = 32;

/// Same arithmetic, alternate interior convolution traversal.
/// A diagnostic process can force the previous row-at-a-time path.
pub(super) fn conv_panel_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_CONV_PANEL").as_deref() != Ok("0"))
}

#[derive(Debug)]
pub struct Grid {
    pub(super) c: usize,
    pub(super) t: usize,
    pub(super) p: usize,
    pub(super) data: Vec<f32>,
}

fn elements(c: usize, t: usize, p: usize) -> Result<usize, String> {
    if !(1..=MAX_CHANNELS).contains(&c) || !(1..=2551).contains(&t) || !(1..=288).contains(&p) {
        return Err(INVALID.into());
    }
    c.checked_mul(t)
        .and_then(|n| n.checked_mul(p))
        .filter(|&n| n <= MAX_ELEMENTS)
        .ok_or_else(|| INVALID.into())
}

impl Grid {
    pub(super) fn zeros(c: usize, t: usize, p: usize) -> Result<Self, String> {
        let n = elements(c, t, p)?;
        let mut data = Vec::new();
        data.try_reserve_exact(n)
            .map_err(|_| "Недостаточно памяти для Dettato")?;
        data.resize(n, 0.);
        Ok(Self { c, t, p, data })
    }

    /// Input is the HCQT [channel, time, pitch] layout.
    pub fn from_ctp(
        c: usize,
        t: usize,
        p: usize,
        values: &[f32],
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        if values.len() != elements(c, t, p)? {
            return Err(INVALID.into());
        }
        let mut out = Self::zeros(c, t, p)?;
        for time in 0..t {
            check(stop)?;
            for pitch in 0..p {
                let row = out.row_mut(time, pitch);
                for (ch, dst) in row.iter_mut().enumerate() {
                    *dst = values[(ch * t + time) * p + pitch];
                }
            }
        }
        out.finite(stop)?;
        Ok(out)
    }

    pub fn shape(&self) -> [usize; 3] {
        [self.c, self.t, self.p]
    }

    /// Contiguous [time, pitch, channel] values.
    pub fn values(&self) -> &[f32] {
        &self.data
    }

    pub(super) fn row(&self, t: usize, p: usize) -> &[f32] {
        let offset = (t * self.p + p) * self.c;
        &self.data[offset..offset + self.c]
    }

    pub(super) fn row_mut(&mut self, t: usize, p: usize) -> &mut [f32] {
        let offset = (t * self.p + p) * self.c;
        &mut self.data[offset..offset + self.c]
    }

    /// Borrow disjoint complete axial sequences, without transposing or
    /// copying the float grid. Only the small row-reference lists allocate.
    pub(super) fn sequences(&mut self, across_time: bool) -> Vec<Vec<&mut [f32]>> {
        if across_time {
            let mut lanes = (0..self.p)
                .map(|_| Vec::with_capacity(self.t))
                .collect::<Vec<_>>();
            for frame in self.data.chunks_exact_mut(self.p * self.c) {
                for (lane, row) in lanes.iter_mut().zip(frame.chunks_exact_mut(self.c)) {
                    lane.push(row);
                }
            }
            lanes
        } else {
            self.data
                .chunks_exact_mut(self.p * self.c)
                .map(|frame| frame.chunks_exact_mut(self.c).collect())
                .collect()
        }
    }

    pub(super) fn finite(&self, stop: &AtomicBool) -> Result<(), String> {
        for chunk in self.data.chunks(16384) {
            check(stop)?;
            if !chunk.iter().all(|v| v.is_finite()) {
                return Err(INVALID.into());
            }
        }
        check(stop)
    }

    /// Retain the leading lanes, never fold or wrap pitch.
    pub fn crop_pitch(&self, p: usize, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        if p == 0 || p > self.p {
            return Err(INVALID.into());
        }
        let mut out = Self::zeros(self.c, self.t, p)?;
        for t in 0..self.t {
            check(stop)?;
            let start = t * self.p * self.c;
            out.data[t * p * self.c..(t + 1) * p * self.c]
                .copy_from_slice(&self.data[start..start + p * self.c]);
        }
        Ok(out)
    }

    /// Consume the owned grid and compact leading pitch lanes in place.
    /// The old capacity stays reserved, but no second float grid is
    /// allocated. Earlier rows never overwrite unread later rows.
    pub(super) fn into_crop_pitch(mut self, p: usize, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        if p == 0 || p > self.p {
            return Err(INVALID.into());
        }
        if p != self.p {
            let old_stride = self.p * self.c;
            let stride = p * self.c;
            for t in 0..self.t {
                check(stop)?;
                let start = t * old_stride;
                self.data.copy_within(start..start + stride, t * stride);
            }
            self.data.truncate(self.t * stride);
            self.p = p;
        }
        check(stop)?;
        Ok(self)
    }

    pub(super) fn activate(
        &mut self,
        f: impl Fn(f32) -> f32,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        for chunk in self.data.chunks_mut(16384) {
            check(stop)?;
            for x in chunk {
                *x = f(*x);
                if !x.is_finite() {
                    return Err(INVALID.into());
                }
            }
        }
        check(stop)
    }
}

#[derive(Clone, Copy)]
pub(super) struct ConvSpec {
    pub cin: usize,
    pub cout: usize,
    pub kernel: [usize; 2],
    pub stride: [usize; 2],
    pub padding: [usize; 2],
    pub dilation: [usize; 2],
    pub groups: usize,
}

impl ConvSpec {
    pub(super) fn standard(
        cin: usize,
        cout: usize,
        kernel: [usize; 2],
        padding: [usize; 2],
    ) -> Self {
        Self {
            cin,
            cout,
            kernel,
            stride: [1, 1],
            padding,
            dilation: [1, 1],
            groups: 1,
        }
    }

    fn depthwise(self) -> bool {
        self.cin == self.cout && self.groups == self.cin
    }

    fn pack_weight(self, raw: Vec<f32>, stop: &AtomicBool) -> Result<Vec<f32>, String> {
        let taps = self.kernel[0] * self.kernel[1];
        if self.depthwise() {
            packed::channel_taps(raw, self.cin, taps, stop)
        } else {
            packed::pack(
                raw,
                self.cout,
                self.cin / self.groups,
                taps,
                self.groups,
                stop,
            )
        }
    }

    fn validate(self) -> Result<(), String> {
        let bounded = |n| (1..=MAX_CHANNELS).contains(&n);
        if !bounded(self.cin)
            || !bounded(self.cout)
            || self.groups == 0
            || self.cin % self.groups != 0
            || self.cout % self.groups != 0
            || self.kernel.iter().any(|n| !(1..=15).contains(n))
            || self.stride.iter().any(|n| !(1..=15).contains(n))
            || self.dilation.iter().any(|n| !(1..=16).contains(n))
            || self.padding.iter().any(|&n| n > 120)
        {
            return Err(INVALID.into());
        }
        let count = self
            .cout
            .checked_mul(self.cin / self.groups)
            .and_then(|n| n.checked_mul(self.kernel[0] * self.kernel[1]))
            .filter(|&n| n <= MAX_ELEMENTS);
        if count.is_none() {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn output(self, n: usize, axis: usize) -> Result<usize, String> {
        let extent = self.dilation[axis] * (self.kernel[axis] - 1) + 1;
        (n + 2 * self.padding[axis])
            .checked_sub(extent)
            .map(|n| n / self.stride[axis] + 1)
            .ok_or_else(|| INVALID.into())
    }
}

pub(super) fn param(
    index: &Index<'_>,
    prefix: &str,
    key: &str,
    shape: &[usize],
    stop: &AtomicBool,
) -> Result<Vec<f32>, String> {
    index.f32_values(&format!("{prefix}.{key}"), shape, stop)
}

pub(super) struct Conv {
    spec: ConvSpec,
    weight: Vec<f32>,
    bias: Vec<f32>,
}

impl Conv {
    pub(super) fn load(
        index: &Index<'_>,
        prefix: &str,
        spec: ConvSpec,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::load_rank(index, prefix, spec, false, stop)
    }

    pub(super) fn load_1d(
        index: &Index<'_>,
        prefix: &str,
        spec: ConvSpec,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::load_rank(index, prefix, spec, true, stop)
    }

    fn load_rank(
        index: &Index<'_>,
        prefix: &str,
        spec: ConvSpec,
        one_dimensional: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        spec.validate()?;
        let [kt, kp] = spec.kernel;
        if one_dimensional && (kp != 1 || spec.padding[1] != 0 || spec.stride[1] != 1) {
            return Err(INVALID.into());
        }
        let shape = [spec.cout, spec.cin / spec.groups, kt, kp];
        let rank = if one_dimensional { 3 } else { 4 };
        Ok(Self {
            spec,
            weight: spec
                .pack_weight(param(index, prefix, "weight", &shape[..rank], stop)?, stop)?,
            bias: param(index, prefix, "bias", &[spec.cout], stop)?,
        })
    }

    /// A 1x1 ungrouped, unstrided convolution is independent per row.
    /// Retain the original full-grid geometry limit even for tiled callers.
    pub(super) fn pointwise_width(&self, x: &Grid) -> Result<usize, String> {
        let s = self.spec;
        if s.cin != x.c
            || s.groups != 1
            || s.kernel != [1, 1]
            || s.stride != [1, 1]
            || s.padding != [0, 0]
        {
            return Err(INVALID.into());
        }
        elements(s.cout, x.t, x.p)?;
        Ok(s.cout)
    }

    pub(super) fn check_pointwise_shape(
        &self,
        cin: usize,
        t: usize,
        p: usize,
        cout: usize,
    ) -> Result<(), String> {
        let s = self.spec;
        if s.cin != cin
            || s.cout != cout
            || s.groups != 1
            || s.kernel != [1, 1]
            || s.stride != [1, 1]
            || s.padding != [0, 0]
        {
            return Err(INVALID.into());
        }
        elements(cin, t, p)?;
        elements(cout, t, p)?;
        Ok(())
    }

    /// Caller has already validated the pointwise geometry.
    pub(super) fn pointwise_rows(
        &self,
        input: &[f32],
        output: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let s = self.spec;
        if s.groups != 1 || s.kernel != [1, 1] || s.stride != [1, 1] || s.padding != [0, 0] {
            return Err(INVALID.into());
        }
        packed::dense_rows(input, s.cin, &self.weight, &self.bias, output, stop)
    }

    pub(super) fn apply(&self, x: &Grid, stop: &AtomicBool) -> Result<Grid, String> {
        check(stop)?;
        let s = self.spec;
        if x.c != s.cin {
            return Err(INVALID.into());
        }
        let ot = s.output(x.t, 0)?;
        let op = s.output(x.p, 1)?;
        let cost = ot
            .saturating_mul(op)
            .saturating_mul(s.cout)
            .saturating_mul(s.cin / s.groups)
            .saturating_mul(s.kernel[0] * s.kernel[1]);
        self.apply_workers(x, ot, op, parallel::workers(ot, cost), stop)
    }

    fn apply_workers(
        &self,
        x: &Grid,
        ot: usize,
        op: usize,
        workers: usize,
        stop: &AtomicBool,
    ) -> Result<Grid, String> {
        self.apply_workers_mode(x, ot, op, workers, conv_panel_enabled(), stop)
    }

    fn apply_workers_mode(
        &self,
        x: &Grid,
        ot: usize,
        op: usize,
        workers: usize,
        panel: bool,
        stop: &AtomicBool,
    ) -> Result<Grid, String> {
        check(stop)?;
        let s = self.spec;
        let mut out = Grid::zeros(s.cout, ot, op)?;
        let [kt, kp] = s.kernel;
        let ci = s.cin / s.groups;
        let co = s.cout / s.groups;
        let taps = kt * kp;
        let coordinate = |at: usize, k: usize, axis: usize, limit: usize| {
            (at * s.stride[axis] + k * s.dilation[axis])
                .checked_sub(s.padding[axis])
                .filter(|&i| i < limit)
        };
        let point = s.kernel == [1, 1] && s.padding == [0, 0];
        // The existing packed layout is output-block / tap / input /
        // output-lane, identical to a dense projection of flattened
        // (tap,input) rows. Only use it for completely valid taps.
        // Zero-padding in a dense row would introduce extra FP additions
        // and could change signed zero; all borders keep the old oracle.
        let lower = panel
            && s.groups == 1
            && !s.depthwise()
            && matches!(s.kernel, [3, 3] | [1, 3])
            && s.cout >= packed::WIDTH
            && taps * ci <= 4096;
        let interior_pitch = |p: usize| {
            coordinate(p, 0, 1, x.p).is_some() && coordinate(p, kp - 1, 1, x.p).is_some()
        };
        parallel::blocks(&mut out.data, op * s.cout, workers, |first, block| {
            if point && s.groups == 1 && s.stride == [1, 1] {
                let start = first * x.p * x.c;
                let count = block.len() / s.cout * s.cin;
                return packed::dense_rows(
                    &x.data[start..start + count],
                    s.cin,
                    &self.weight,
                    &self.bias,
                    block,
                    stop,
                );
            }
            let flat = taps * ci;
            let mut lowered = if lower {
                vec![0.; CONV_PANEL.min(op) * flat]
            } else {
                Vec::new()
            };
            for (frame, rows) in block.chunks_exact_mut(op * s.cout).enumerate() {
                let t = first + frame;
                let interior_time = lower
                    && coordinate(t, 0, 0, x.t).is_some()
                    && coordinate(t, kt - 1, 0, x.t).is_some();
                let mut p = 0;
                while p < op {
                    check(stop)?;
                    if interior_time && interior_pitch(p) {
                        let count = (p..(p + CONV_PANEL).min(op))
                            .take_while(|&j| interior_pitch(j))
                            .count();
                        let lowered = &mut lowered[..count * flat];
                        for (pitch, input) in (p..p + count).zip(lowered.chunks_exact_mut(flat)) {
                            for k in 0..kt {
                                let it = coordinate(t, k, 0, x.t).ok_or(INVALID)?;
                                for j in 0..kp {
                                    let ip = coordinate(pitch, j, 1, x.p).ok_or(INVALID)?;
                                    let at = (k * kp + j) * ci;
                                    input[at..at + ci].copy_from_slice(x.row(it, ip));
                                }
                            }
                        }
                        packed::dense_rows(
                            lowered,
                            flat,
                            &self.weight,
                            &self.bias,
                            &mut rows[p * s.cout..(p + count) * s.cout],
                            stop,
                        )?;
                        p += count;
                        continue;
                    }
                    let row = &mut rows[p * s.cout..(p + 1) * s.cout];
                    row.copy_from_slice(&self.bias);
                    if s.depthwise() {
                        // One input per channel: transpose the kernel once
                        // and process contiguous channels for each valid tap.
                        for k in 0..kt {
                            let Some(it) = coordinate(t, k, 0, x.t) else {
                                continue;
                            };
                            for j in 0..kp {
                                let Some(ip) = coordinate(p, j, 1, x.p) else {
                                    continue;
                                };
                                let tap = (k * kp + j) * s.cin;
                                for ((v, &a), &w) in row
                                    .iter_mut()
                                    .zip(x.row(it, ip))
                                    .zip(&self.weight[tap..tap + s.cin])
                                {
                                    *v += a * w;
                                }
                            }
                        }
                        if row.iter().any(|v| !v.is_finite()) {
                            return Err(INVALID.into());
                        }
                        p += 1;
                        continue;
                    }
                    for (group, outputs) in row.chunks_exact_mut(co).enumerate() {
                        let first = group * ci;
                        for (block, dst) in outputs.chunks_mut(packed::WIDTH).enumerate() {
                            let len = dst.len();
                            let start = (group * co + block * packed::WIDTH) * ci * taps;
                            let w = &self.weight[start..start + len * ci * taps];
                            if point {
                                let input = x.row(t * s.stride[0], p * s.stride[1]);
                                packed::add(dst, &input[first..first + ci], w);
                            } else {
                                for k in 0..kt {
                                    let Some(it) = coordinate(t, k, 0, x.t) else {
                                        continue;
                                    };
                                    for j in 0..kp {
                                        let Some(ip) = coordinate(p, j, 1, x.p) else {
                                            continue;
                                        };
                                        let input = x.row(it, ip);
                                        let tap = (k * kp + j) * ci * len;
                                        packed::add(
                                            dst,
                                            &input[first..first + ci],
                                            &w[tap..tap + ci * len],
                                        );
                                    }
                                }
                            }
                        }
                    }
                    if row.iter().any(|v| !v.is_finite()) {
                        return Err(INVALID.into());
                    }
                    p += 1;
                }
            }
            Ok(())
        })?;
        check(stop)?;
        Ok(out)
    }
}

pub(super) struct Norm {
    scale: Vec<f32>,
    offset: Vec<f32>,
}

impl Norm {
    pub(super) fn load(
        index: &Index<'_>,
        prefix: &str,
        c: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        if !(1..=MAX_CHANNELS).contains(&c) {
            return Err(INVALID.into());
        }
        let mean = param(index, prefix, "running_mean", &[c], stop)?;
        let var = param(index, prefix, "running_var", &[c], stop)?;
        let mut scale = param(index, prefix, "weight", &[c], stop)?;
        let mut offset = param(index, prefix, "bias", &[c], stop)?;
        for i in 0..c {
            if var[i] < 0. {
                return Err(INVALID.into());
            }
            scale[i] /= (var[i] + 1e-5).sqrt();
            offset[i] -= mean[i] * scale[i];
            if !scale[i].is_finite() || !offset[i].is_finite() {
                return Err(INVALID.into());
            }
        }
        Ok(Self { scale, offset })
    }

    /// Same frozen affine operation as the full-grid path.
    pub(super) fn apply_row(&self, row: &mut [f32]) -> Result<(), String> {
        if row.len() != self.scale.len() {
            return Err(INVALID.into());
        }
        for (i, v) in row.iter_mut().enumerate() {
            *v = *v * self.scale[i] + self.offset[i];
        }
        if row.iter().any(|v| !v.is_finite()) {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub(super) fn apply(&self, x: &mut Grid, stop: &AtomicBool) -> Result<(), String> {
        if x.c != self.scale.len() {
            return Err(INVALID.into());
        }
        for row in x.data.chunks_exact_mut(x.c) {
            check(stop)?;
            for (i, v) in row.iter_mut().enumerate() {
                *v = *v * self.scale[i] + self.offset[i];
            }
        }
        x.finite(stop)
    }
}

/// Exact-form GELU (not the tanh variant). Abramowitz-Stegun 7.1.26
/// approximates erf with maximum absolute error ~1.5e-7.
pub(super) fn gelu(x: f32) -> f32 {
    gelu_f64(f64::from(x)) as f32
}

pub(super) fn gelu_f64(x: f64) -> f64 {
    let z = x * std::f64::consts::FRAC_1_SQRT_2;
    let a = z.abs();
    let t = 1. / (1. + 0.3275911 * a);
    let poly = ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t
        + 0.254829592)
        * t;
    let tail = poly * (-a * a).exp();
    0.5 * x * if x < 0. { tail } else { 2. - tail }
}

pub(super) fn sigmoid(x: f32) -> f32 {
    if x >= 0. {
        1. / (1. + (-x).exp())
    } else {
        let e = x.exp();
        e / (1. + e)
    }
}

#[cfg(test)]
mod parallel_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn interior_panels_match_original_rows_including_padding_and_tail_lanes() {
        let stop = AtomicBool::new(false);
        for (time, pitch) in [(1, 1), (2, 7), (5, 35), (7, 101)] {
            let c = 6;
            let values = (0..c * time * pitch)
                .map(|i| {
                    if i % 11 == 0 {
                        -0.
                    } else {
                        (i % 23) as f32 / 17. - 0.4
                    }
                })
                .collect::<Vec<_>>();
            let x = Grid::from_ctp(c, time, pitch, &values, &stop).unwrap();
            for spec in [
                ConvSpec::standard(c, 35, [3, 3], [1, 1]),
                ConvSpec {
                    stride: [2, 3],
                    ..ConvSpec::standard(c, 32, [3, 3], [1, 1])
                },
                ConvSpec {
                    stride: [1, 3],
                    ..ConvSpec::standard(c, 19, [1, 3], [0, 1])
                },
                ConvSpec {
                    dilation: [2, 2],
                    ..ConvSpec::standard(c, 17, [3, 3], [2, 2])
                },
            ] {
                spec.validate().unwrap();
                let raw = (0..spec.cin * spec.cout * spec.kernel[0] * spec.kernel[1])
                    .map(|i| {
                        if i % 13 == 0 {
                            -0.
                        } else {
                            (i % 19) as f32 / 13. - 0.7
                        }
                    })
                    .collect::<Vec<_>>();
                let conv = Conv {
                    spec,
                    weight: spec.pack_weight(raw, &stop).unwrap(),
                    bias: vec![-0.; spec.cout],
                };
                let ot = spec.output(x.t, 0).unwrap();
                let op = spec.output(x.p, 1).unwrap();
                let original = conv
                    .apply_workers_mode(&x, ot, op, 1, false, &stop)
                    .unwrap();
                for workers in [1, 2, 4] {
                    let lowered = conv
                        .apply_workers_mode(&x, ot, op, workers, true, &stop)
                        .unwrap();
                    assert_eq!(original.shape(), lowered.shape());
                    assert!(
                        original
                            .values()
                            .iter()
                            .zip(lowered.values())
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                    );
                }
                stop.store(true, Ordering::Release);
                assert_eq!(
                    conv.apply_workers_mode(&x, ot, op, 2, true, &stop)
                        .unwrap_err(),
                    crate::CANCELLED
                );
                stop.store(false, Ordering::Release);
            }
        }
    }

    #[test]
    fn convolution_partitions_are_bit_exact_for_point_grouped_and_dilated_kernels() {
        let stop = AtomicBool::new(false);
        let values = (0..4 * 7 * 5)
            .map(|i| (i % 19) as f32 / 13. - 0.7)
            .collect::<Vec<_>>();
        let x = Grid::from_ctp(4, 7, 5, &values, &stop).unwrap();
        for spec in [
            ConvSpec::standard(4, 6, [1, 1], [0, 0]),
            ConvSpec::standard(4, 35, [1, 1], [0, 0]),
            ConvSpec {
                stride: [2, 2],
                ..ConvSpec::standard(4, 19, [1, 1], [0, 0])
            },
            ConvSpec::standard(4, 35, [3, 3], [1, 1]),
            ConvSpec {
                groups: 2,
                dilation: [2, 1],
                stride: [2, 1],
                ..ConvSpec::standard(4, 6, [3, 3], [2, 1])
            },
            ConvSpec {
                groups: 4,
                ..ConvSpec::standard(4, 4, [3, 1], [1, 0])
            },
            ConvSpec {
                groups: 4,
                dilation: [2, 1],
                stride: [2, 1],
                ..ConvSpec::standard(4, 4, [3, 3], [2, 1])
            },
        ] {
            spec.validate().unwrap();
            let count = spec.cout * (spec.cin / spec.groups) * spec.kernel[0] * spec.kernel[1];
            let raw = (0..count)
                .map(|i| (i % 23) as f32 / 17. - 0.4)
                .collect::<Vec<_>>();
            let conv = Conv {
                spec,
                weight: spec.pack_weight(raw.clone(), &stop).unwrap(),
                bias: (0..spec.cout).map(|i| i as f32 / 11.).collect(),
            };
            let ot = spec.output(x.t, 0).unwrap();
            let op = spec.output(x.p, 1).unwrap();
            let one = conv.apply_workers(&x, ot, op, 1, &stop).unwrap();
            let many = conv.apply_workers(&x, ot, op, 3, &stop).unwrap();
            // The pre-packing scalar OIHW implementation is an independent oracle.
            let ci = spec.cin / spec.groups;
            let co = spec.cout / spec.groups;
            let taps = spec.kernel[0] * spec.kernel[1];
            for t in 0..ot {
                for p in 0..op {
                    for o in 0..spec.cout {
                        let mut expected = conv.bias[o];
                        for k in 0..spec.kernel[0] {
                            let Some(it) = (t * spec.stride[0] + k * spec.dilation[0])
                                .checked_sub(spec.padding[0])
                                .filter(|&i| i < x.t)
                            else {
                                continue;
                            };
                            for j in 0..spec.kernel[1] {
                                let Some(ip) = (p * spec.stride[1] + j * spec.dilation[1])
                                    .checked_sub(spec.padding[1])
                                    .filter(|&i| i < x.p)
                                else {
                                    continue;
                                };
                                for i in 0..ci {
                                    expected += x.row(it, ip)[o / co * ci + i]
                                        * raw[(o * ci + i) * taps + k * spec.kernel[1] + j];
                                }
                            }
                        }
                        assert_eq!(expected.to_bits(), one.row(t, p)[o].to_bits());
                    }
                }
            }
            assert_eq!(one.shape(), many.shape());
            assert!(
                one.values()
                    .iter()
                    .zip(many.values())
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
            stop.store(true, Ordering::Release);
            assert_eq!(
                conv.apply_workers(&x, ot, op, 3, &stop).unwrap_err(),
                crate::CANCELLED
            );
            stop.store(false, Ordering::Release);
        }
    }
}
