//! Learned lane/audio trunk from Dettato 2.0.1 grouper/model.py,
//! KobiMusic 097b0bd, Apache-2.0. Reuses convolution, lane mixing and
//! relative pitch attention with the grouper's own normalization.
use super::{
    INVALID, check,
    frontend::{self, Features},
    grouper_audio,
    lane::{BlockConfig, Grid, LaneBlock},
    nn::{Conv, ConvSpec},
    sequence::{Attention, Linear},
    tensors::Index,
};
use std::sync::atomic::AtomicBool;

const OFFSETS: [i32; 14] = [-2, -1, 1, 2, -12, 12, -19, 19, -24, 24, -28, 28, -31, 31];

#[derive(Clone, Copy)]
pub(super) struct Config {
    pub channels: usize,
    pub depth: usize,
    pub stride: usize,
    pub attention: usize,
    pub expansion: usize,
    pub lanes: usize,
}

impl Config {
    pub(super) fn validate(self) -> Result<(), String> {
        if !(4..=256).contains(&self.channels)
            || self.channels % 4 != 0
            || !(1..=16).contains(&self.depth)
            || !(1..=15).contains(&self.stride)
            || self.attention > self.depth
            || !(1..=4).contains(&self.expansion)
            || self.lanes != 96
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn attention_at(self, i: usize) -> bool {
        self.attention != 0
            && (0..self.depth)
                .rev()
                .step_by((self.depth / self.attention.max(1)).max(1))
                .take(self.attention)
                .any(|j| j == i)
    }
}

pub(super) struct LaneFront {
    cfg: Config,
    stem: Conv,
    occ: Conv,
    blocks: Vec<(LaneBlock, Option<Attention>)>,
    read: Linear,
    d: usize,
}

impl LaneFront {
    pub(super) fn load(
        index: &Index<'_>,
        cfg: Config,
        audio_channels: usize,
        d: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        cfg.validate()?;
        let c = cfg.channels;
        let stem = Conv::load(
            index,
            "lanes.stem",
            ConvSpec {
                stride: [cfg.stride, 3],
                ..ConvSpec::standard(audio_channels, c, [cfg.stride, 3], [0, 1])
            },
            stop,
        )?;
        let occ = Conv::load(
            index,
            "lanes.occ",
            ConvSpec::standard(4, c, [1, 1], [0, 0]),
            stop,
        )?;
        let mut blocks = Vec::with_capacity(cfg.depth);
        for i in 0..cfg.depth {
            let block = LaneBlock::load_grouper(
                index,
                &format!("lanes.blocks.{i}"),
                &BlockConfig {
                    channels: c,
                    kernel: 7,
                    dilation: [1, 2, 4, 8][i % 4],
                    expansion: cfg.expansion,
                    offsets: OFFSETS.to_vec(),
                },
                stop,
            )?;
            let attention = if cfg.attention_at(i) {
                Some(Attention::load_pitch_lanes(
                    index,
                    &format!("lanes.attn.{i}"),
                    c,
                    cfg.lanes,
                    stop,
                )?)
            } else {
                None
            };
            blocks.push((block, attention));
        }
        Ok(Self {
            cfg,
            stem,
            occ,
            blocks,
            read: Linear::load(index, "lanes.read", 2 * c, d, stop)?,
            d,
        })
    }

    pub(super) fn add(
        &self,
        features: &Features,
        notes: &[[f32; 12]],
        tokens: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if notes.len() * self.d != tokens.len() {
            return Err(INVALID.into());
        }
        let x = Grid::from_ctp(
            features.channels,
            features.frames,
            frontend::BINS,
            features.log_power(),
            stop,
        )?;
        let mut y = self.stem.apply(&x, stop)?;
        drop(x);
        if y.p != self.cfg.lanes {
            return Err(INVALID.into());
        }
        let rasters = grouper_audio::rasters(
            notes,
            y.t,
            y.p,
            100. / self.cfg.stride as f32,
            stop,
        )?;
        let occ = Grid::from_ctp(4, y.t, y.p, &rasters.values, stop)?;
        let occ = self.occ.apply(&occ, stop)?;
        for (a, &b) in y.data.iter_mut().zip(&occ.data) {
            *a += b;
        }
        drop(occ);
        y.finite(stop)?;
        for (block, attention) in &self.blocks {
            y = block.apply(y, stop)?;
            if let Some(attention) = attention {
                y = attention.apply(y, stop)?;
            }
        }
        // Prefix sums reproduce reading over each note's entire span;
        // the zero prefix is independent for each lane and channel.
        let mut prefix = Grid::zeros(y.c, y.t + 1, y.p)?;
        let width = y.c * y.p;
        let mut running = vec![0f64; width];
        for (src, dst) in y
            .data
            .chunks_exact(width)
            .zip(prefix.data[width..].chunks_exact_mut(width))
        {
            check(stop)?;
            for ((sum, &v), out) in running.iter_mut().zip(src).zip(dst) {
                *sum += f64::from(v);
                *out = *sum as f32;
            }
        }
        prefix.finite(stop)?;
        let mut input = vec![0.; 2 * y.c];
        let mut output = vec![0.; self.d];
        for (loc, token) in rasters.locations.iter().zip(tokens.chunks_exact_mut(self.d)) {
            check(stop)?;
            let (at, mean) = input.split_at_mut(y.c);
            at.copy_from_slice(y.row(loc.on, loc.lane));
            let a = prefix.row(loc.on, loc.lane);
            let b = prefix.row(loc.off, loc.lane);
            for ((v, &a), &b) in mean.iter_mut().zip(a).zip(b) {
                *v = (b - a) / (loc.off - loc.on) as f32;
            }
            self.read.apply(&input, &mut output, stop)?;
            for (dst, &v) in token.iter_mut().zip(&output) {
                *dst += v;
            }
        }
        check(stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attention_indices_match_reference_schedule() {
        let cfg = Config {
            channels: 128,
            depth: 6,
            stride: 8,
            attention: 2,
            expansion: 2,
            lanes: 96,
        };
        cfg.validate().unwrap();
        let indices: Vec<_> = (0..cfg.depth).filter(|&i| cfg.attention_at(i)).collect();
        assert_eq!(indices, [2, 5]);
    }
}
