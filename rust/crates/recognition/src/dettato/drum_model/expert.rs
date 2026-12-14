//! Concert percussion branch and router; same pinned source as DrumNet.
use super::*;

struct GroupNorm {
    weight: Vec<f32>,
    bias: Vec<f32>,
}
impl GroupNorm {
    fn load(index: &Index<'_>, prefix: &str, c: usize, stop: &AtomicBool) -> Result<Self, String> {
        if c % 4 != 0 {
            return Err(INVALID.into());
        }
        Ok(Self {
            weight: param(index, prefix, "weight", &[c], stop)?,
            bias: param(index, prefix, "bias", &[c], stop)?,
        })
    }
    fn apply(&self, x: &mut Grid, stop: &AtomicBool) -> Result<(), String> {
        check(stop)?;
        if x.c != self.weight.len() || x.c % 4 != 0 {
            return Err(INVALID.into());
        }
        let g = x.c / 4;
        let n = (x.t * x.p * g) as f64;
        let mut mean = [0.; 4];
        let mut var = [0.; 4];
        for row in x.data.chunks_exact(x.c) {
            check(stop)?;
            for (i, &v) in row.iter().enumerate() {
                mean[i / g] += f64::from(v);
            }
        }
        for m in &mut mean {
            *m /= n;
        }
        for row in x.data.chunks_exact(x.c) {
            check(stop)?;
            for (i, &v) in row.iter().enumerate() {
                var[i / g] += (f64::from(v) - mean[i / g]).powi(2);
            }
        }
        let inv = var.map(|v| (v / n + 1e-5).sqrt().recip());
        for row in x.data.chunks_exact_mut(x.c) {
            check(stop)?;
            for (i, v) in row.iter_mut().enumerate() {
                *v = ((f64::from(*v) - mean[i / g]) * inv[i / g]) as f32 * self.weight[i]
                    + self.bias[i];
            }
        }
        x.finite(stop)
    }
}
struct CqBranch {
    c1: Conv,
    c2: Conv,
    c3: Conv,
    n1: GroupNorm,
    n2: GroupNorm,
    n3: GroupNorm,
    proj: Linear,
    d: usize,
}
impl CqBranch {
    fn load(index: &Index<'_>, prefix: &str, d: usize, stop: &AtomicBool) -> Result<Self, String> {
        let name = format!("{prefix}.cq");
        Ok(Self {
            c1: Conv::load(
                index,
                &format!("{name}.c1"),
                ConvSpec::standard(3, 24, [5, 7], [2, 3]),
                stop,
            )?,
            c2: Conv::load(
                index,
                &format!("{name}.c2"),
                ConvSpec {
                    stride: [2, 1],
                    ..ConvSpec::standard(24, 32, [3, 5], [1, 2])
                },
                stop,
            )?,
            c3: Conv::load(
                index,
                &format!("{name}.c3"),
                ConvSpec::standard(32, 32, [3, 5], [1, 2]),
                stop,
            )?,
            n1: GroupNorm::load(index, &format!("{name}.n1"), 24, stop)?,
            n2: GroupNorm::load(index, &format!("{name}.n2"), 32, stop)?,
            n3: GroupNorm::load(index, &format!("{name}.n3"), 32, stop)?,
            proj: Linear::load(index, &format!("{name}.proj"), 32 * CQ, d, stop)?,
            d,
        })
    }
    fn apply(&self, features: &[[f32; BANDS]], stop: &AtomicBool) -> Result<Grid, String> {
        let mut sum = 0f64;
        let mut minimum = f32::INFINITY;
        for row in features {
            check(stop)?;
            for &v in &row[MEL..] {
                sum += f64::from(v);
                minimum = minimum.min(v);
            }
        }
        let mean = (sum / (features.len() * CQ) as f64) as f32;
        let lo = (minimum - mean) / 4.;
        let mut x = Grid::zeros(3, features.len(), CQ)?;
        for (t, row) in features.iter().enumerate() {
            check(stop)?;
            for p in 0..CQ {
                for (dst, shift) in x.row_mut(t, p).iter_mut().zip([0, 14, 24]) {
                    *dst = if p + shift < CQ {
                        (row[MEL + p + shift] - mean) / 4.
                    } else {
                        lo
                    };
                }
            }
        }
        let mut x = self.c1.apply(&x, stop)?;
        self.n1.apply(&mut x, stop)?;
        x.activate(|v| Act::Silu.apply(v), stop)?;
        let mut x = self.c2.apply(&x, stop)?;
        self.n2.apply(&mut x, stop)?;
        x.activate(|v| Act::Silu.apply(v), stop)?;
        let mut y = self.c3.apply(&x, stop)?;
        self.n3.apply(&mut y, stop)?;
        y.activate(|v| Act::Silu.apply(v), stop)?;
        let x = residual(x, y, stop)?;
        let mut input = vec![0.; 32 * CQ];
        let mut out = Grid::zeros(self.d, x.t, 1)?;
        for t in 0..x.t {
            check(stop)?;
            // PyTorch permute B,T,C,F then reshape: channel-major.
            for p in 0..CQ {
                for (c, &v) in x.row(t, p).iter().enumerate() {
                    input[c * CQ + p] = v;
                }
            }
            self.proj.apply(&input, out.row_mut(t, 0), stop)?;
        }
        out.activate(|v| Act::Silu.apply(v), stop)?;
        Ok(out)
    }
}
pub(super) struct Expert {
    base: Kit,
    cq: CqBranch,
    input: Linear,
    rnn: BiGru,
    att: ContentAttention,
    norm: LayerNorm,
    delta: Linear,
    timp: Linear,
    gate1: Linear,
    gate2: Linear,
    d: usize,
    h: usize,
}
impl Expert {
    pub(super) fn load(
        index: &Index<'_>,
        prefix: &str,
        kit: &KitConfig,
        a: &Adapter,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let w = 2 * a.h;
        Ok(Self {
            base: Kit::load(index, &format!("{prefix}.base"), kit, stop)?,
            cq: CqBranch::load(index, prefix, a.cq, stop)?,
            input: Linear::load(
                index,
                &format!("{prefix}.inp"),
                kit.width + a.cq + KEYS,
                a.d,
                stop,
            )?,
            rnn: BiGru::load(index, &format!("{prefix}.rnn"), a.d, a.h, a.layers, stop)?,
            att: ContentAttention::load(index, prefix, (w, w, a.heads), "ao", stop)?,
            norm: LayerNorm::load(index, &format!("{prefix}.ln"), w, stop)?,
            delta: Linear::load(index, &format!("{prefix}.delta"), w, KEYS, stop)?,
            timp: Linear::load(index, &format!("{prefix}.timp"), w, TIMPANI, stop)?,
            gate1: Linear::load(index, &format!("{prefix}.gate.0"), w, 64, stop)?,
            gate2: Linear::load(index, &format!("{prefix}.gate.2"), 64, 1, stop)?,
            d: a.d,
            h: a.h,
        })
    }
    pub(super) fn apply(
        &self,
        features: &[[f32; BANDS]],
        stop: &AtomicBool,
    ) -> Result<ExpertLogits, String> {
        let (base, kit) = self.base.apply(features, stop)?;
        let cq = self.cq.apply(features, stop)?;
        let n = base.t;
        if n != cq.t {
            return Err(INVALID.into());
        }
        let mut input = vec![0.; base.c + cq.c + KEYS];
        let mut a = vec![0.; n * self.d];
        for (t, dst) in a.chunks_exact_mut(self.d).enumerate() {
            check(stop)?;
            input[..base.c].copy_from_slice(base.row(t, 0));
            input[base.c..base.c + cq.c].copy_from_slice(cq.row(t, 0));
            for (dst, &v) in input[base.c + cq.c..].iter_mut().zip(&kit.onset[t]) {
                *dst = sigmoid(v);
            }
            self.input.apply(&input, dst, stop)?;
            for v in dst {
                *v = Act::Silu.apply(*v);
            }
        }
        let mut r = self.rnn.apply(&a, stop)?;
        let attention = self.att.apply(&r, stop)?;
        let w = 2 * self.h;
        let mut row = vec![0.; w];
        let mut mean = vec![0f64; w];
        let mut drum = vec![[0.; KEYS]; n];
        let mut timpani = vec![[0.; TIMPANI]; n];
        for (t, (x, att)) in r
            .chunks_exact_mut(w)
            .zip(attention.chunks_exact(w))
            .enumerate()
        {
            check(stop)?;
            for (v, &a) in x.iter_mut().zip(att) {
                *v += a;
            }
            self.norm.apply(x, &mut row)?;
            for (m, &v) in mean.iter_mut().zip(&row) {
                *m += f64::from(v);
            }
            self.delta.apply(&row, &mut drum[t], stop)?;
            for (dst, &v) in drum[t].iter_mut().zip(&kit.onset[t]) {
                *dst += v;
                if !dst.is_finite() {
                    return Err(INVALID.into());
                }
            }
            self.timp.apply(&row, &mut timpani[t], stop)?;
        }
        for (dst, m) in row.iter_mut().zip(mean) {
            *dst = (m / n as f64) as f32;
        }
        let mut gate = [0.; 64];
        let mut router = [0.];
        self.gate1.apply(&row, &mut gate, stop)?;
        for v in &mut gate {
            *v = Act::Silu.apply(*v);
        }
        self.gate2.apply(&gate, &mut router, stop)?;
        Ok(ExpertLogits {
            base: kit.onset,
            drum,
            timpani,
            velocity: kit.velocity,
            router: router[0],
        })
    }
}
