//! Native DrumNet and OrchestralExpert from Dettato 2.0.1,
//! KobiMusic 097b0bd drums/model.py, Apache-2.0.
//! Exact checkpoint names; bounded per-fragment execution, no fallback.
use super::{
    INVALID, check,
    drum_features::{BANDS, CQ, Features, MEL},
    drums::{self, ExpertLogits, KEYS, KitLogits, TIMPANI},
    nn::{Conv, ConvSpec, Grid, Norm, gelu, param, sigmoid},
    sequence::{BiGru, ContentAttention, LayerNorm, Linear},
    tensors::{Dtype, Index},
};
use pianino_midi::legacy::JsonReader;
use std::sync::atomic::AtomicBool;

#[derive(Clone, Copy)]
enum Act {
    Relu,
    Silu,
    Gelu,
}

impl Act {
    fn apply(self, x: f32) -> f32 {
        match self {
            Self::Relu => x.max(0.),
            Self::Silu => x * sigmoid(x),
            Self::Gelu => gelu(x),
        }
    }
}

#[derive(Clone, Copy)]
enum StemSpec {
    Conv(usize),
    Residual,
    Pool(usize, usize),
}

#[derive(Clone, Copy)]
enum TemporalSpec {
    Conv(usize, usize),
    Gru(usize),
    Attention(usize, usize),
}

#[derive(Clone)]
struct KitConfig {
    stem: Vec<StemSpec>,
    act: Act,
    width: usize,
    collapse: usize,
    temporal: Vec<TemporalSpec>,
    groups: Vec<Vec<usize>>,
    tower: usize,
}

#[derive(Clone)]
struct Adapter {
    d: usize,
    h: usize,
    layers: usize,
    heads: usize,
    cq: usize,
}

pub struct Config {
    decode: drums::Config,
    kit: KitConfig,
    adapter: Adapter,
}

fn uint(r: &mut JsonReader<'_>) -> Result<usize, &'static str> {
    r.number()?.parse().map_err(|_| INVALID)
}

fn stem_spec(s: &str) -> Result<Vec<StemSpec>, &'static str> {
    let mut result = Vec::new();
    let (mut t, mut f, mut c) = (1usize, MEL, 1usize);
    for word in s.split(',') {
        if result.len() == 32 {
            return Err(INVALID);
        }
        let word = word.trim();
        let (kind, arg) = word.split_at_checked(1).ok_or(INVALID)?;
        let item = match kind {
            "c" => {
                c = arg.parse().map_err(|_| INVALID)?;
                if !(1..=128).contains(&c) {
                    return Err(INVALID);
                }
                StemSpec::Conv(c)
            }
            "r" if arg.is_empty() => StemSpec::Residual,
            "p" => {
                let (a, b) = arg.split_at_checked(1).ok_or(INVALID)?;
                let a: usize = a.parse().map_err(|_| INVALID)?;
                let b: usize = b.parse().map_err(|_| INVALID)?;
                if !(1..=2).contains(&a) || !(1..=16).contains(&b) || f < b {
                    return Err(INVALID);
                }
                t *= a;
                f /= b;
                if t > 2 {
                    return Err(INVALID);
                }
                StemSpec::Pool(a, b)
            }
            _ => return Err(INVALID),
        };
        // Bound the largest possible grid before building the graph.
        if (2500 / t) * f * c > 32 * 1024 * 1024 {
            return Err(INVALID);
        }
        result.push(item);
    }
    if t != 2 || result.is_empty() {
        return Err(INVALID);
    }
    Ok(result)
}

fn temporal(r: &mut JsonReader<'_>) -> Result<Vec<TemporalSpec>, &'static str> {
    let mut result = Vec::new();
    r.array(|r| {
        let mut kind = String::new();
        let (mut k, mut d, mut h, mut da, mut heads, mut n) = (15, 1, 48, 32, 2, 1);
        r.object(&["t"], |r, key| {
            match key {
                "t" => kind = r.string()?.into_owned(),
                "k" => k = uint(r)?,
                "d" => d = uint(r)?,
                "h" => h = uint(r)?,
                "da" => da = uint(r)?,
                "heads" => heads = uint(r)?,
                "n" => n = uint(r)?,
                _ => return Err(INVALID),
            }
            Ok(())
        })?;
        if !(1..=16).contains(&n) || result.len() + n > 32 {
            return Err(INVALID);
        }
        let spec = match kind.as_str() {
            "tb" if (1..=15).contains(&k) && k % 2 == 1 && (1..=16).contains(&d) => {
                TemporalSpec::Conv(k, d)
            }
            "gru" if (1..=384).contains(&h) => TemporalSpec::Gru(h),
            "attn" if (1..=384).contains(&da) && (1..=32).contains(&heads) && da % heads == 0 => {
                TemporalSpec::Attention(da, heads)
            }
            _ => return Err(INVALID),
        };
        result.extend(std::iter::repeat_n(spec, n));
        Ok(())
    })?;
    Ok(result)
}

fn kit_config(r: &mut JsonReader<'_>) -> Result<KitConfig, &'static str> {
    let mut c = KitConfig {
        stem: Vec::new(),
        act: Act::Relu,
        width: 0,
        collapse: 0,
        temporal: Vec::new(),
        groups: Vec::new(),
        tower: 24,
    };
    let mut seen = [false; KEYS];
    r.object(
        &["stem", "w", "collapse_m", "temporal", "towers"],
        |r, key| {
            match key {
                "stem" => c.stem = stem_spec(&r.string()?)?,
                "act" => {
                    c.act = match r.string()?.as_ref() {
                        "relu" => Act::Relu,
                        "silu" => Act::Silu,
                        "gelu" => Act::Gelu,
                        _ => return Err(INVALID),
                    }
                }
                "w" => c.width = uint(r)?,
                "collapse" => {
                    if r.string()?.as_ref() != "fgru" {
                        return Err(INVALID);
                    }
                }
                "collapse_m" => c.collapse = uint(r)?,
                "temporal" => c.temporal = temporal(r)?,
                "tower_h" => c.tower = uint(r)?,
                "towers" => r.array(|r| {
                    if c.groups.len() >= KEYS {
                        return Err(INVALID);
                    }
                    let mut group = Vec::new();
                    r.array(|r| {
                        let key = uint(r)?;
                        if !(27..88).contains(&key) || seen[key - 27] {
                            return Err(INVALID);
                        }
                        seen[key - 27] = true;
                        group.push(key - 27);
                        Ok(())
                    })?;
                    if group.is_empty() {
                        return Err(INVALID);
                    }
                    c.groups.push(group);
                    Ok(())
                })?,
                _ => return Err(INVALID),
            }
            Ok(())
        },
    )?;
    if !(1..=384).contains(&c.width)
        || !(1..=192).contains(&c.collapse)
        || !(1..=192).contains(&c.tower)
        || c.groups.is_empty()
    {
        return Err(INVALID);
    }
    Ok(c)
}

impl Config {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let decode = drums::Config::from_json(bytes)?;
        let mut kit = None;
        let mut adapter = Adapter {
            d: 192,
            h: 128,
            layers: 2,
            heads: 4,
            cq: 128,
        };
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        r.object(&["drum_kit", "orchestral"], |r, key| {
            match key {
                "drum_kit" => kit = Some(kit_config(r)?),
                "orchestral" => r.object(&["adapter"], |r, key| {
                    if key != "adapter" {
                        return r.skip(0);
                    }
                    r.object(&[], |r, key| {
                        let dst = match key {
                            "d" => &mut adapter.d,
                            "h" => &mut adapter.h,
                            "layers" => &mut adapter.layers,
                            "heads" => &mut adapter.heads,
                            "cq_d" => &mut adapter.cq,
                            _ => return Err(INVALID),
                        };
                        *dst = uint(r)?;
                        Ok(())
                    })
                })?,
                _ => r.skip(0)?,
            }
            Ok(())
        })?;
        r.finish()?;
        if !(1..=384).contains(&adapter.d)
            || !(1..=384).contains(&adapter.h)
            || !(1..=8).contains(&adapter.layers)
            || !(1..=32).contains(&adapter.heads)
            || (2 * adapter.h) % adapter.heads != 0
            || !(1..=384).contains(&adapter.cq)
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            decode,
            kit: kit.ok_or(INVALID)?,
            adapter,
        })
    }
}

fn residual(mut x: Grid, y: Grid, stop: &AtomicBool) -> Result<Grid, String> {
    if x.shape() != y.shape() {
        return Err(INVALID.into());
    }
    for (a, b) in x.data.chunks_mut(16384).zip(y.data.chunks(16384)) {
        check(stop)?;
        for (a, &b) in a.iter_mut().zip(b) {
            *a += b;
        }
    }
    x.finite(stop)?;
    Ok(x)
}

fn pool(x: &Grid, t: usize, p: usize, stop: &AtomicBool) -> Result<Grid, String> {
    let mut out = Grid::zeros(x.c, x.t / t, x.p / p)?;
    for i in 0..out.t {
        check(stop)?;
        for j in 0..out.p {
            let row = out.row_mut(i, j);
            row.fill(f32::NEG_INFINITY);
            for a in 0..t {
                for b in 0..p {
                    for (dst, &v) in row.iter_mut().zip(x.row(i * t + a, j * p + b)) {
                        *dst = dst.max(v);
                    }
                }
            }
        }
    }
    out.finite(stop)?;
    Ok(out)
}

struct Residual2 {
    dw: Conv,
    bn1: Norm,
    pw: Conv,
    bn2: Norm,
    act: Act,
}
impl Residual2 {
    fn load(
        index: &Index<'_>,
        name: &str,
        c: usize,
        act: Act,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Ok(Self {
            dw: Conv::load(
                index,
                &format!("{name}.dw"),
                ConvSpec {
                    groups: c,
                    ..ConvSpec::standard(c, c, [3, 3], [1, 1])
                },
                stop,
            )?,
            bn1: Norm::load(index, &format!("{name}.bn1"), c, stop)?,
            pw: Conv::load(
                index,
                &format!("{name}.pw1"),
                ConvSpec::standard(c, c, [1, 1], [0, 0]),
                stop,
            )?,
            bn2: Norm::load(index, &format!("{name}.bn2"), c, stop)?,
            act,
        })
    }
    fn apply(&self, x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        let mut y = self.dw.apply(&x, stop)?;
        self.bn1.apply(&mut y, stop)?;
        y.activate(|v| self.act.apply(v), stop)?;
        let mut y = self.pw.apply(&y, stop)?;
        self.bn2.apply(&mut y, stop)?;
        residual(x, y, stop)
    }
}
enum StemLayer {
    Conv(Box<(Conv, Norm)>),
    Residual(Box<Residual2>),
    Pool(usize, usize),
}
struct Stem {
    layers: Vec<StemLayer>,
    c: usize,
    act: Act,
}
impl Stem {
    fn load(
        index: &Index<'_>,
        prefix: &str,
        cfg: &KitConfig,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let (mut c, mut i) = (1, 0);
        let mut layers = Vec::new();
        for spec in &cfg.stem {
            check(stop)?;
            let name = format!("{prefix}.stem.net.{i}");
            layers.push(match *spec {
                StemSpec::Conv(n) => {
                    let conv =
                        Conv::load(index, &name, ConvSpec::standard(c, n, [3, 3], [1, 1]), stop)?;
                    let norm = Norm::load(index, &format!("{prefix}.stem.net.{}", i + 1), n, stop)?;
                    c = n;
                    i += 3;
                    StemLayer::Conv(Box::new((conv, norm)))
                }
                StemSpec::Residual => {
                    i += 1;
                    StemLayer::Residual(Box::new(Residual2::load(index, &name, c, cfg.act, stop)?))
                }
                StemSpec::Pool(t, p) => {
                    i += 1;
                    StemLayer::Pool(t, p)
                }
            });
        }
        Ok(Self {
            layers,
            c,
            act: cfg.act,
        })
    }
    fn apply(&self, mut x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        for l in &self.layers {
            x = match l {
                StemLayer::Conv(pair) => {
                    let mut y = pair.0.apply(&x, stop)?;
                    pair.1.apply(&mut y, stop)?;
                    y.activate(|v| self.act.apply(v), stop)?;
                    y
                }
                StemLayer::Residual(r) => r.apply(x, stop)?,
                StemLayer::Pool(t, p) => pool(&x, *t, *p, stop)?,
            }
        }
        Ok(x)
    }
}

struct BandGru {
    rnn: BiGru,
    proj: Linear,
    h: usize,
    w: usize,
}
impl BandGru {
    fn load(
        index: &Index<'_>,
        prefix: &str,
        c: usize,
        cfg: &KitConfig,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Ok(Self {
            rnn: BiGru::load(
                index,
                &format!("{prefix}.collapse.rnn"),
                c,
                cfg.collapse,
                1,
                stop,
            )?,
            proj: Linear::load(
                index,
                &format!("{prefix}.collapse.proj"),
                4 * cfg.collapse,
                cfg.width,
                stop,
            )?,
            h: cfg.collapse,
            w: cfg.width,
        })
    }
    fn apply(&self, x: &Grid, stop: &AtomicBool) -> Result<Grid, String> {
        let mut out = Grid::zeros(self.w, x.t, 1)?;
        let h = self.h;
        let mut features = vec![0.; 4 * h];
        for t in 0..x.t {
            check(stop)?;
            let offset = t * x.p * x.c;
            let y = self.rnn.apply(&x.data[offset..offset + x.p * x.c], stop)?;
            features[..h].copy_from_slice(&y[(x.p - 1) * 2 * h..(x.p - 1) * 2 * h + h]);
            features[h..2 * h].copy_from_slice(&y[h..2 * h]);
            features[2 * h..].fill(0.);
            for row in y.chunks_exact(2 * h) {
                for (dst, &v) in features[2 * h..].iter_mut().zip(row) {
                    *dst += v;
                }
            }
            for v in &mut features[2 * h..] {
                *v /= x.p as f32;
            }
            self.proj.apply(&features, out.row_mut(t, 0), stop)?;
        }
        Ok(out)
    }
}
struct TemporalConv {
    dw: Conv,
    bn: Norm,
    pw: Conv,
}
struct TemporalGru {
    norm: LayerNorm,
    rnn: BiGru,
    out: Linear,
    h: usize,
}
struct TemporalAttention {
    norm: LayerNorm,
    att: ContentAttention,
}
enum Temporal {
    Conv(Box<TemporalConv>),
    Gru(Box<TemporalGru>),
    Attention(Box<TemporalAttention>),
}
fn normalized(x: &Grid, norm: &LayerNorm, stop: &AtomicBool) -> Result<Vec<f32>, String> {
    let mut out = vec![0.; x.data.len()];
    for (src, dst) in x.data.chunks_exact(x.c).zip(out.chunks_exact_mut(x.c)) {
        check(stop)?;
        norm.apply(src, dst)?;
    }
    Ok(out)
}
impl Temporal {
    fn load(
        index: &Index<'_>,
        name: &str,
        w: usize,
        spec: TemporalSpec,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Ok(match spec {
            TemporalSpec::Conv(k, d) => Self::Conv(Box::new(TemporalConv {
                dw: Conv::load_1d(
                    index,
                    &format!("{name}.dw"),
                    ConvSpec {
                        groups: w,
                        dilation: [d, 1],
                        ..ConvSpec::standard(w, w, [k, 1], [d * (k / 2), 0])
                    },
                    stop,
                )?,
                bn: Norm::load(index, &format!("{name}.bn"), w, stop)?,
                pw: Conv::load_1d(
                    index,
                    &format!("{name}.pw"),
                    ConvSpec::standard(w, w, [1, 1], [0, 0]),
                    stop,
                )?,
            })),
            TemporalSpec::Gru(h) => Self::Gru(Box::new(TemporalGru {
                norm: LayerNorm::load(index, &format!("{name}.norm"), w, stop)?,
                rnn: BiGru::load(index, &format!("{name}.rnn"), w, h, 1, stop)?,
                out: Linear::load(index, &format!("{name}.out"), 2 * h, w, stop)?,
                h,
            })),
            TemporalSpec::Attention(da, heads) => Self::Attention(Box::new(TemporalAttention {
                norm: LayerNorm::load(index, &format!("{name}.n"), w, stop)?,
                att: ContentAttention::load(index, name, (w, da, heads), "o", stop)?,
            })),
        })
    }
    fn apply(&self, x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        let y = match self {
            Self::Conv(b) => {
                let mut y = b.dw.apply(&x, stop)?;
                b.bn.apply(&mut y, stop)?;
                y.activate(|v| Act::Silu.apply(v), stop)?;
                b.pw.apply(&y, stop)?
            }
            Self::Gru(b) => {
                let input = normalized(&x, &b.norm, stop)?;
                let y = b.rnn.apply(&input, stop)?;
                let mut out = Grid::zeros(x.c, x.t, 1)?;
                for (src, dst) in y.chunks_exact(2 * b.h).zip(out.data.chunks_exact_mut(x.c)) {
                    b.out.apply(src, dst, stop)?;
                }
                out
            }
            Self::Attention(b) => {
                let input = normalized(&x, &b.norm, stop)?;
                Grid {
                    c: x.c,
                    t: x.t,
                    p: 1,
                    data: b.att.apply(&input, stop)?,
                }
            }
        };
        residual(x, y, stop)
    }
}

struct Family {
    keys: Vec<usize>,
    rnn: BiGru,
    head: Linear,
}
struct Kit {
    stem: Stem,
    collapse: BandGru,
    temporal: Vec<Temporal>,
    rest: Linear,
    families: Vec<Family>,
    vel1: Linear,
    vel2: Linear,
    w: usize,
    h: usize,
}
impl Kit {
    fn load(
        index: &Index<'_>,
        prefix: &str,
        cfg: &KitConfig,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let stem = Stem::load(index, prefix, cfg, stop)?;
        let collapse = BandGru::load(index, prefix, stem.c, cfg, stop)?;
        let w = cfg.width;
        let mut temporal = Vec::new();
        for (i, &spec) in cfg.temporal.iter().enumerate() {
            temporal.push(Temporal::load(
                index,
                &format!("{prefix}.temporal.{i}"),
                w,
                spec,
                stop,
            )?);
        }
        let mut families = Vec::new();
        let expected: Vec<_> = cfg.groups.iter().flatten().copied().collect();
        let bytes = index.tensor(&format!("{prefix}.on.idx"), Dtype::I64, &[expected.len()])?;
        for (b, &v) in bytes.chunks_exact(8).zip(&expected) {
            if i64::from_le_bytes(b.try_into().unwrap()) != v as i64 {
                return Err(INVALID.into());
            }
        }
        for (i, keys) in cfg.groups.iter().enumerate() {
            families.push(Family {
                keys: keys.clone(),
                rnn: BiGru::load(
                    index,
                    &format!("{prefix}.on.towers.{i}"),
                    w,
                    cfg.tower,
                    1,
                    stop,
                )?,
                head: Linear::load(
                    index,
                    &format!("{prefix}.on.heads.{i}"),
                    2 * cfg.tower + w,
                    keys.len(),
                    stop,
                )?,
            });
        }
        Ok(Self {
            stem,
            collapse,
            temporal,
            rest: Linear::load(index, &format!("{prefix}.on.rest"), w, KEYS, stop)?,
            families,
            vel1: Linear::load(index, &format!("{prefix}.vel.0"), w, 16, stop)?,
            vel2: Linear::load(index, &format!("{prefix}.vel.1"), 16, KEYS, stop)?,
            w,
            h: cfg.tower,
        })
    }
    fn apply(
        &self,
        features: &[[f32; BANDS]],
        stop: &AtomicBool,
    ) -> Result<(Grid, KitLogits), String> {
        let mut x = Grid::zeros(1, features.len(), MEL)?;
        for (src, dst) in features.iter().zip(x.data.chunks_exact_mut(MEL)) {
            check(stop)?;
            for (&v, dst) in src[..MEL].iter().zip(dst) {
                *dst = (v + 5.) / 3.;
            }
        }
        let x = self.stem.apply(x, stop)?;
        let mut x = self.collapse.apply(&x, stop)?;
        if x.t != features.len() / 2 {
            return Err(INVALID.into());
        }
        for b in &self.temporal {
            x = b.apply(x, stop)?;
        }
        let mut onset = vec![[0.; KEYS]; x.t];
        let mut velocity = onset.clone();
        let mut tmp = [0.; 16];
        for (i, row) in x.data.chunks_exact(self.w).enumerate() {
            self.rest.apply(row, &mut onset[i], stop)?;
            self.vel1.apply(row, &mut tmp, stop)?;
            self.vel2.apply(&tmp, &mut velocity[i], stop)?;
        }
        let mut input = vec![0.; 2 * self.h + self.w];
        for f in &self.families {
            check(stop)?;
            let states = f.rnn.apply(&x.data, stop)?;
            let mut out = vec![0.; f.keys.len()];
            for (i, (r, state)) in x
                .data
                .chunks_exact(self.w)
                .zip(states.chunks_exact(2 * self.h))
                .enumerate()
            {
                input[..2 * self.h].copy_from_slice(state);
                input[2 * self.h..].copy_from_slice(r);
                f.head.apply(&input, &mut out, stop)?;
                for (&k, &v) in f.keys.iter().zip(&out) {
                    onset[i][k] = v;
                }
            }
        }
        Ok((x, KitLogits { onset, velocity }))
    }
}

mod expert;
use expert::Expert;

pub struct Model {
    decode: drums::Config,
    kit: Kit,
    experts: Vec<Expert>,
}
impl Model {
    pub fn load(cfg: &Config, index: &Index<'_>, stop: &AtomicBool) -> Result<Self, String> {
        let kit = Kit::load(index, "drum_kit", &cfg.kit, stop)?;
        let mut experts = Vec::with_capacity(cfg.decode.experts());
        for i in 0..cfg.decode.experts() {
            experts.push(Expert::load(
                index,
                &format!("orchestral.{i}"),
                &cfg.kit,
                &cfg.adapter,
                stop,
            )?);
        }
        Ok(Self {
            decode: cfg.decode,
            kit,
            experts,
        })
    }
    pub fn predict(
        &self,
        features: &Features,
        stop: &AtomicBool,
    ) -> Result<drums::Decoded, String> {
        self.predict_mode(features, false, stop)
    }

    pub(super) fn predict_mode(
        &self,
        features: &Features,
        study: bool,
        stop: &AtomicBool,
    ) -> Result<drums::Decoded, String> {
        check(stop)?;
        let n = features.frames() / 2 * 2;
        if !(2..=2500).contains(&n) {
            return Err(INVALID.into());
        }
        let mut frames = Vec::with_capacity(n);
        for i in 0..n {
            check(stop)?;
            let row = features.row(i).ok_or(INVALID)?;
            if !row.iter().all(|v| v.is_finite()) {
                return Err(INVALID.into());
            }
            frames.push(row);
        }
        if study {
            self.predict_rows_mode(&frames, true, stop)
        } else {
            self.predict_rows(&frames, stop)
        }
    }

    fn predict_rows(
        &self,
        frames: &[[f32; BANDS]],
        stop: &AtomicBool,
    ) -> Result<drums::Decoded, String> {
        self.predict_rows_mode(frames, false, stop)
    }

    fn predict_rows_mode(
        &self,
        frames: &[[f32; BANDS]],
        study: bool,
        stop: &AtomicBool,
    ) -> Result<drums::Decoded, String> {
        let (_, kit) = self.kit.apply(frames, stop)?;
        let mut ensemble = drums::Ensemble::new(self.decode, kit, stop)?;
        for expert in &self.experts {
            check(stop)?;
            ensemble.add(expert.apply(frames, stop)?, stop)?;
        }
        if study {
            ensemble.finish_studied(stop)
        } else {
            ensemble.finish(stop)
        }
    }
}
#[cfg(test)]
mod tests;
