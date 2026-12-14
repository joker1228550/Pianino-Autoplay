//! Batch-one CPU operators for the Dettato LaneNet. Internal storage is
//! [time, pitch, channel] to keep feature vectors contiguous. PyTorch
//! checkpoint weights retain OIHW order. No generic graph execution.
use super::{INVALID, check, tensors::Index};
use std::sync::atomic::AtomicBool;

const MAX_ELEMENTS: usize = 32 * 1024 * 1024;
const MAX_CHANNELS: usize = 2048;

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
            weight: param(index, prefix, "weight", &shape[..rank], stop)?,
            bias: param(index, prefix, "bias", &[spec.cout], stop)?,
        })
    }

    pub(super) fn apply(&self, x: &Grid, stop: &AtomicBool) -> Result<Grid, String> {
        check(stop)?;
        let s = self.spec;
        if x.c != s.cin {
            return Err(INVALID.into());
        }
        let ot = s.output(x.t, 0)?;
        let op = s.output(x.p, 1)?;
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
        for t in 0..ot {
            for p in 0..op {
                check(stop)?;
                let row = out.row_mut(t, p);
                for (o, dst) in row.iter_mut().enumerate() {
                    let first = o / co * ci;
                    let w = &self.weight[o * ci * taps..(o + 1) * ci * taps];
                    let mut sum = self.bias[o];
                    if point {
                        let input = x.row(t * s.stride[0], p * s.stride[1]);
                        for (&a, &b) in input[first..first + ci].iter().zip(w) {
                            sum += a * b;
                        }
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
                                for (i, &a) in input[first..first + ci].iter().enumerate() {
                                    sum += a * w[i * taps + k * kp + j];
                                }
                            }
                        }
                    }
                    if !sum.is_finite() {
                        return Err(INVALID.into());
                    }
                    *dst = sum;
                }
            }
        }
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
