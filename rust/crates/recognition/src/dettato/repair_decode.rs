//! Dettato repair head decoding (KobiMusic 097b0bd, Apache-2.0).
//! Smoothed onset/duration-ratio bins, two insertions, absolute duration
//! tolerance matrix. CPU-only; no heuristic replacement for logits.
use super::{
    INVALID, check,
    nn::sigmoid,
    repair::{Change, Insertion},
    repair_features::Local,
};
use std::{ops::Range, sync::atomic::AtomicBool};

pub(super) const N_DON: usize = 201;
pub(super) const N_DR: usize = 161;
const N_P: usize = 49;
const N_T: usize = 401;
const N_DUR: usize = 128;
pub(super) const N_INS: usize = 1 + N_P + N_T + N_DUR;

pub(super) struct Logits {
    pub keep: f32,
    pub don: [f32; N_DON],
    pub dur: [f32; N_DR],
    pub insert: [[f32; N_INS]; 2],
}

impl Logits {
    pub(super) fn zeros() -> Self {
        Self {
            keep: 0.,
            don: [0.; N_DON],
            dur: [0.; N_DR],
            insert: [[0.; N_INS]; 2],
        }
    }
}

fn argmax(v: &[f32]) -> usize {
    let mut k = 0;
    for i in 1..v.len() {
        if v[i] > v[k] {
            k = i;
        }
    }
    k
}

fn softmax(v: &[f32], out: &mut [f32]) {
    let max = v.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut sum = 0.;
    for (o, &x) in out.iter_mut().zip(v) {
        *o = (x - max).exp();
        sum += *o;
    }
    for o in out {
        *o /= sum;
    }
}

fn box_argmax(v: &[f32], half: usize) -> usize {
    let mut p = vec![0.; v.len()];
    softmax(v, &mut p);
    let mut best = f32::NEG_INFINITY;
    let mut k = 0;
    for i in 0..v.len() {
        let s = p[i.saturating_sub(half)..=(i + half).min(v.len() - 1)]
            .iter()
            .sum::<f32>();
        if s > best {
            best = s;
            k = i;
        }
    }
    k
}

pub(super) struct Decoder {
    centers: [f32; N_DUR],
    duration_ranges: [Range<usize>; N_DUR],
}

impl Decoder {
    pub(super) fn new() -> Self {
        let edge =
            |i: usize| (0.01f64.ln() + (16f64.ln() - 0.01f64.ln()) * i as f64 / N_DUR as f64).exp();
        let centers = std::array::from_fn(|i| (edge(i) * edge(i + 1)).sqrt() as f32);
        // W[i,j] tests tolerance around duration i, not j.
        let duration_ranges = std::array::from_fn(|i| {
            let c = centers[i];
            let tol = (0.2 * c).max(0.05);
            let start = centers.partition_point(|&x| x < c && (x - c).abs() > tol);
            let end = centers.partition_point(|&x| x <= c || (x - c).abs() <= tol);
            start..end
        });
        Self {
            centers,
            duration_ranges,
        }
    }

    fn duration(&self, v: &[f32]) -> f32 {
        let mut p = [0.; N_DUR];
        softmax(v, &mut p);
        let mut votes = [0.; N_DUR];
        for (&mass, r) in p.iter().zip(&self.duration_ranges) {
            for dst in &mut votes[r.clone()] {
                *dst += mass;
            }
        }
        self.centers[argmax(&votes)]
    }

    pub(super) fn decode(
        &self,
        n: Local,
        l: &Logits,
        stop: &AtomicBool,
    ) -> Result<(Change, [Insertion; 2]), String> {
        check(stop)?;
        if !std::iter::once(&l.keep)
            .chain(&l.don)
            .chain(&l.dur)
            .chain(l.insert.iter().flatten())
            .all(|x| x.is_finite())
        {
            return Err(INVALID.into());
        }
        let on = n.on + (box_argmax(&l.don, 10) as f32 * 0.005 - 0.5);
        let dur = n.dur.max(1e-4) * (box_argmax(&l.dur, 3) as f32 * 0.05 - 4.).exp();
        let keep = Change {
            on,
            off: on + dur,
            score: sigmoid(l.keep),
        };
        let insert = l.insert.each_ref().map(|v| {
            let pitch =
                (i32::from(n.pitch) + argmax(&v[1..1 + N_P]) as i32 - 24).clamp(0, 127) as u8;
            let on = n.on + (box_argmax(&v[1 + N_P..1 + N_P + N_T], 5) as f32 * 0.01 - 1.);
            let dur = self.duration(&v[1 + N_P + N_T..]);
            Insertion {
                pitch,
                change: Change {
                    on,
                    off: on + dur,
                    score: sigmoid(v[0]),
                },
            }
        });
        if !std::iter::once(&keep)
            .chain(insert.iter().map(|v| &v.change))
            .all(|c| c.on.is_finite() && c.off.is_finite() && c.off > c.on)
        {
            return Err(INVALID.into());
        }
        check(stop)?;
        Ok((keep, insert))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gaussian(x: &mut [f32], center: usize, s: f32) {
        for (i, v) in x.iter_mut().enumerate() {
            *v = -((i as f32 - center as f32) / s).powi(2);
        }
    }

    #[test]
    fn smoothed_head_bins_and_duration_votes_match_torch_cpu() {
        let stop = AtomicBool::new(false);
        let mut l = Logits::zeros();
        l.keep = 1.5;
        gaussian(&mut l.don, 132, 7.);
        gaussian(&mut l.dur, 90, 4.);
        for v in &mut l.insert {
            v[0] = 0.8;
            gaussian(&mut v[1..50], 36, 3.);
            gaussian(&mut v[50..451], 165, 5.);
            gaussian(&mut v[451..], 70, 4.);
        }
        let n = Local {
            on: 0.4,
            dur: 0.2,
            pitch: 108,
            velocity: 80,
        };
        let (keep, insert) = Decoder::new().decode(n, &l, &stop).unwrap();
        assert!((keep.on - 0.56).abs() < 1e-6);
        assert!((keep.off - keep.on - 0.32974425).abs() < 1e-6);
        assert!((keep.score - 0.8175745).abs() < 1e-6);
        for i in insert {
            assert_eq!(i.pitch, 120);
            assert!((i.change.on - 1.05).abs() < 1e-6);
            assert!((i.change.off - i.change.on - 0.581794).abs() < 1e-6);
        }
        l.don[0] = f32::NAN;
        assert!(Decoder::new().decode(n, &l, &stop).is_err());
    }
}
