//! Explicit LaneNet plan, matching the ModuleList construction at the
//! pinned Dettato revision 097b0bd. Unknown architecture fields are refused.
//! The network is not yet wired to durable jobs or to evidence/grouper/drums.
use super::{
    INVALID, check, frontend,
    lane::{BlockConfig, Grid, Head, LaneBlock, Stem, Temporal},
    sequence::{Attention, Axis, LaneGru},
    tensors::Index,
    transcriber::{self, Frame, Maps},
};
use pianino_midi::legacy::JsonReader;
use std::{
    fmt::Display,
    sync::{OnceLock, atomic::AtomicBool},
    time::Instant,
};

/// Explicit diagnostics only; no paths, tensors or private recording data.
pub(super) fn timed<T>(
    label: impl Display,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED
        .get_or_init(|| std::env::var("PIANINO_DETTATO_LAYER_PROFILE").as_deref() == Ok("1"))
    {
        return f();
    }
    let start = Instant::now();
    let result = f();
    eprintln!(
        r#"{{"layer_profile":"{label}","elapsed_us":{},"ok":{}}}"#,
        start.elapsed().as_micros(),
        result.is_ok()
    );
    result
}

#[path = "network/window_proof.rs"]
mod window_proof;

fn paired_windows() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_WINDOW_PAIRS").as_deref() == Ok("1"))
}

const HEADS: [&str; 6] = ["onset", "frame", "offset", "onset2", "frame2", "offset2"];

pub(super) fn stream_stem() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_STEM_STREAM").as_deref() != Ok("0"))
}

#[derive(Debug, Clone)]
pub struct Config {
    c: usize,
    depth: usize,
    exp: usize,
    kernel: usize,
    dilations: Vec<usize>,
    mid: usize,
    stride: usize,
    attn_at: Vec<usize>,
    axes: Vec<Axis>,
    heads: usize,
    gru_at: Vec<usize>,
    gru_hidden: usize,
    refine: usize,
    lanes: usize,
    offsets: Vec<i32>,
    front: frontend::Config,
}

impl Config {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let front = frontend::Config::from_json(bytes)?;
        let mut cfg = Self {
            c: 368,
            depth: 15,
            exp: 2,
            kernel: 7,
            dilations: vec![1, 2, 4, 8],
            mid: 64,
            stride: 2,
            attn_at: vec![5, 10, 15],
            axes: vec![Axis::Pitch, Axis::Time],
            heads: 8,
            gru_at: vec![5, 10, 15],
            gru_hidden: 192,
            refine: 2,
            lanes: 88,
            offsets: vec![-2, -1, 1, 2, -12, 12, -19, 19, -24, 24, -28, 28, -31, 31],
            front,
        };
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        r.object(&["model"], |r, key| {
            if key != "model" {
                return r.skip(0);
            }
            r.object(&[], |r, key| {
                match key {
                    "c" => cfg.c = uint(r)?,
                    "depth" => cfg.depth = uint(r)?,
                    "exp" => cfg.exp = uint(r)?,
                    "kt" => cfg.kernel = uint(r)?,
                    "dilations" => cfg.dilations = ints(r)?,
                    "mid" => cfg.mid = uint(r)?,
                    "t_stride" => cfg.stride = uint(r)?,
                    "attn_at" => cfg.attn_at = ints(r)?,
                    "attn_heads" => cfg.heads = uint(r)?,
                    "gru_at" => cfg.gru_at = ints(r)?,
                    "gru_hidden" => cfg.gru_hidden = uint(r)?,
                    "gru_bf16" => {
                        r.boolean()?;
                    } // CPU path is always f32.
                    "refine" => cfg.refine = uint(r)?,
                    "n_lanes" => cfg.lanes = uint(r)?,
                    "pmix" => {
                        cfg.offsets.clear();
                        r.array(|r| {
                            if cfg.offsets.len() >= 64 {
                                return Err(INVALID);
                            }
                            cfg.offsets.push(r.number()?.parse().map_err(|_| INVALID)?);
                            Ok(())
                        })?;
                    }
                    "attn_axes" => {
                        cfg.axes.clear();
                        r.array(|r| {
                            if cfg.axes.len() >= 2 {
                                return Err(INVALID);
                            }
                            cfg.axes.push(match r.string()?.as_ref() {
                                "pitch" => Axis::Pitch,
                                "time" => Axis::Time,
                                _ => return Err(INVALID),
                            });
                            Ok(())
                        })?;
                    }
                    "heads" => {
                        let mut i = 0;
                        r.array(|r| {
                            if HEADS.get(i).copied() != Some(r.string()?.as_ref()) {
                                return Err(INVALID);
                            }
                            i += 1;
                            Ok(())
                        })?;
                        if i != HEADS.len() {
                            return Err(INVALID);
                        }
                    }
                    // The frontend parser above owns these fields.
                    "harmonics" | "extra_nffts" | "n_fft" => r.skip(0)?,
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
        let in_range = |n, max| (1..=max).contains(&n);
        let positions = |v: &[usize]| {
            v.iter().all(|&n| in_range(n, self.depth))
                && v.iter().enumerate().all(|(i, n)| !v[..i].contains(n))
        };
        if !in_range(self.c, 512)
            || !in_range(self.mid, 128)
            || !in_range(self.depth, 32)
            || !in_range(self.exp, 4)
            || !in_range(self.kernel, 15)
            || self.kernel % 2 == 0
            || self.dilations.is_empty()
            || !self.dilations.iter().all(|&n| in_range(n, 16))
            || self.stride != 2
            || !in_range(self.heads, 32)
            || self.c % self.heads != 0
            || !in_range(self.gru_hidden, 512)
            || self.refine > 8
            || !(88..=96).contains(&self.lanes)
            || self.offsets.iter().any(|&x| !(-287..=287).contains(&x))
            || !positions(&self.attn_at)
            || !positions(&self.gru_at)
            || (!self.attn_at.is_empty() && self.axes.is_empty())
            || self
                .axes
                .iter()
                .enumerate()
                .any(|(i, a)| self.axes[..i].contains(a))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn block(&self, dilation: usize) -> BlockConfig {
        BlockConfig {
            channels: self.c,
            kernel: self.kernel,
            dilation,
            expansion: self.exp,
            offsets: self.offsets.clone(),
        }
    }

    fn schedule(&self) -> Vec<Stage> {
        let mut stages = Vec::new();
        for i in 0..self.depth {
            stages.push(Stage::Block(self.dilations[i % self.dilations.len()]));
            if self.attn_at.contains(&(i + 1)) {
                for &axis in &self.axes {
                    stages.push(Stage::Attention(axis));
                }
            }
            if self.gru_at.contains(&(i + 1)) {
                stages.push(Stage::Gru);
            }
        }
        stages
    }
}

fn uint(r: &mut JsonReader<'_>) -> Result<usize, &'static str> {
    r.number()?.parse().map_err(|_| INVALID)
}

fn ints(r: &mut JsonReader<'_>) -> Result<Vec<usize>, &'static str> {
    let mut v = Vec::new();
    r.array(|r| {
        if v.len() >= 32 {
            return Err(INVALID);
        }
        v.push(uint(r)?);
        Ok(())
    })?;
    Ok(v)
}

#[derive(Debug, PartialEq, Eq)]
enum Stage {
    Block(usize),
    Attention(Axis),
    Gru,
}

enum Layer {
    Block(Box<LaneBlock>),
    Attention(Box<Attention>),
    Gru(Box<LaneGru>),
}

impl Layer {
    fn kind(&self) -> &'static str {
        match self {
            Self::Block(_) => "block",
            Self::Attention(_) => "attention",
            Self::Gru(_) => "gru",
        }
    }

    fn apply(&self, x: Grid, stop: &AtomicBool) -> Result<Grid, String> {
        match self {
            Self::Block(l) => l.apply(x, stop),
            Self::Attention(l) => l.apply(x, stop),
            Self::Gru(l) => l.apply(x, stop),
        }
    }
}

pub struct Network {
    front: frontend::Plan,
    stem: Stem,
    temporal: Temporal,
    layers: Vec<Layer>,
    refine: Vec<LaneBlock>,
    head: Head,
    lanes: usize,
    channels: usize,
}

/// One actual window. Stem and hidden are the original per-window taps
/// for subsequent stages; probabilities use the known six-head order.
/// No false claim of final notes or grouped instruments.
pub struct Window {
    pub stem: Grid,
    pub hidden: Grid,
    pub probabilities: Vec<Frame>,
}

impl Network {
    #[cfg(feature = "frontend-research")]
    pub(super) fn select_portable_research(&mut self) {
        self.front.select_portable_research();
    }

    #[cfg(feature = "frontend-research")]
    pub(super) fn select_historical_log_research(&mut self) {
        self.front.select_historical_log_research();
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Explicit config + structural index; the caller is responsible for
    /// asset identity (production must use assets::load before this).
    pub fn load(cfg: &Config, index: &Index<'_>, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        cfg.validate()?;
        let front = frontend::Plan::new(&cfg.front)?;
        let cin = cfg.front.harmonics.len() + cfg.front.extra_nffts.len();
        let stem = Stem::load(index, cin, cfg.mid, cfg.c, cfg.stride, stop)?;
        let temporal = Temporal::load(index, cfg.c, stop)?;
        let mut layers = Vec::new();
        for (i, stage) in cfg.schedule().into_iter().enumerate() {
            let prefix = format!("layers.{i}");
            layers.push(match stage {
                Stage::Block(d) => Layer::Block(Box::new(LaneBlock::load(
                    index,
                    &prefix,
                    &cfg.block(d),
                    stop,
                )?)),
                Stage::Attention(axis) => Layer::Attention(Box::new(Attention::load(
                    index, &prefix, cfg.c, cfg.heads, axis, stop,
                )?)),
                Stage::Gru => Layer::Gru(Box::new(LaneGru::load(
                    index,
                    &prefix,
                    cfg.c,
                    cfg.gru_hidden,
                    stop,
                )?)),
            });
        }
        let mut refine = Vec::new();
        for i in 0..cfg.refine {
            refine.push(LaneBlock::load(
                index,
                &format!("refine.{i}"),
                &cfg.block(1),
                stop,
            )?);
        }
        let head = Head::load(index, cfg.c, stop)?;
        Ok(Self {
            front,
            stem,
            temporal,
            layers,
            refine,
            head,
            lanes: cfg.lanes,
            channels: cfg.c,
        })
    }

    /// Exactly 8 seconds of already retuned 16 kHz mono PCM, including
    /// explicit zero padding supplied by the existing window scheduler.
    pub fn window(&self, pcm: &[f32], stop: &AtomicBool) -> Result<Window, String> {
        self.evaluate_features(self.window_features(pcm, stop)?, stop)
    }

    fn window_features(&self, pcm: &[f32], stop: &AtomicBool) -> Result<Grid, String> {
        check(stop)?;
        if pcm.len() != transcriber::WINDOW {
            return Err(INVALID.into());
        }
        let features = timed("frontend", || self.front.compute(pcm, stop))?;
        let x = Grid::from_ctp(
            features.channels,
            features.frames,
            frontend::BINS,
            features.log_power(),
            stop,
        )?;
        Ok(x)
    }

    fn stem_features(&self, x: Grid, stop: &AtomicBool) -> Result<(Grid, usize), String> {
        check(stop)?;
        let [_, frames, bins] = x.shape();
        if bins != frontend::BINS {
            return Err(INVALID.into());
        }
        let frames = frames.div_ceil(2);
        let stem = timed("stem", || self.stem.apply(x, stop))?;
        Ok((stem, frames))
    }

    fn evaluate_features(&self, x: Grid, stop: &AtomicBool) -> Result<Window, String> {
        let (stem, frames) = self.stem_features(x, stop)?;
        let skip = stem.crop_pitch(self.lanes, stop)?;
        let (hidden, probabilities) = self.finish_window(skip, frames, false, stop)?;
        Ok(Window {
            stem,
            hidden,
            probabilities,
        })
    }

    fn finish_window(
        &self,
        skip: Grid,
        frames: usize,
        compact: bool,
        stop: &AtomicBool,
    ) -> Result<(Grid, Vec<Frame>), String> {
        let mut x = timed("down", || self.temporal.down(&skip, stop))?;
        for (i, layer) in self.layers.iter().enumerate() {
            x = timed(format_args!("layer_{i}_{}", layer.kind()), || {
                layer.apply(x, stop)
            })?;
        }
        x = timed("restore", || self.temporal.restore(&x, skip, stop))?;
        for (i, layer) in self.refine.iter().enumerate() {
            x = timed(format_args!("refine_{i}"), || layer.apply(x, stop))?;
        }
        let hidden = if compact {
            x.into_crop_pitch(88, stop)?
        } else {
            x.crop_pitch(88, stop)?
        };
        let output = timed("head", || self.head.probabilities(&hidden, stop))?;
        if output.shape() != [6, frames, 88] {
            return Err(INVALID.into());
        }
        let mut probabilities = Vec::with_capacity(frames);
        for t in 0..frames {
            check(stop)?;
            let mut frame = [[0.; 88]; 6];
            for p in 0..88 {
                for (row, &v) in frame.iter_mut().zip(output.row(t, p)) {
                    row[p] = v;
                }
            }
            probabilities.push(frame);
        }
        Ok((hidden, probabilities))
    }

    /// The evidence and grouper taps share exactly the same windows as
    /// the probabilities. No second LaneNet evaluation is performed.
    pub fn maps_with_taps(
        &self,
        pcm: &[f32],
        stop: &AtomicBool,
    ) -> Result<(Maps, super::taps::Averaged), String> {
        let cap = super::parallel::worker_cap();
        // The paired candidate is explicit and limited to two graphs of
        // the pinned architecture size. The normal streamed-stem route
        // remains the default until wall/CPU/peak-memory admission.
        let pair = paired_windows() && cap >= 2 && self.channels <= 368;
        let mut collector = super::taps::Collector::new(pcm.len(), self.channels, stop)?;
        let (maps, stats) = if pair {
            transcriber::paired::run(
                pcm,
                stop,
                cap,
                |_, input, stop| self.window(input, stop),
                |start, window, output| {
                    if output.len() != window.probabilities.len() {
                        return Err(INVALID.into());
                    }
                    timed("tap_accumulate", || {
                        collector.observe(start, &window.stem, &window.hidden, stop)
                    })?;
                    output.copy_from_slice(&window.probabilities);
                    Ok(())
                },
            )?
        } else {
            let maps = transcriber::average(pcm, stop, |start, input, output| {
                if stream_stem() {
                    let (stem, frames) =
                        self.stem_features(self.window_features(input, stop)?, stop)?;
                    // Save only the required half tap, then reuse the full
                    // stem allocation as the skip and eventually the hidden
                    // grid. No simultaneously live duplicate of either.
                    timed("tap_stem", || collector.observe_stem(start, &stem, stop))?;
                    let skip = stem.into_crop_pitch(self.lanes, stop)?;
                    let (hidden, probabilities) = self.finish_window(skip, frames, true, stop)?;
                    if output.len() != probabilities.len() {
                        return Err(INVALID.into());
                    }
                    timed("tap_accumulate", || {
                        collector.observe_hidden(start, &hidden, stop)
                    })?;
                    output.copy_from_slice(&probabilities);
                } else {
                    let window = self.window(input, stop)?;
                    if output.len() != window.probabilities.len() {
                        return Err(INVALID.into());
                    }
                    timed("tap_accumulate", || {
                        collector.observe(start, &window.stem, &window.hidden, stop)
                    })?;
                    output.copy_from_slice(&window.probabilities);
                }
                Ok(())
            })?;
            (
                maps,
                transcriber::paired::Stats {
                    windows: transcriber::starts(pcm.len()).count(),
                    pairs: 0,
                    inner_cap: cap,
                },
            )
        };
        let taps = timed("tap_finish", || collector.finish(stop))?;
        window_proof::report(&maps, &taps, stats, cap, stop)?;
        Ok((maps, taps))
    }

    /// Reuse existing overlapping-window average and avoid evaluating
    /// a second copy of the network for alternate (grouper) stride.
    pub fn maps(&self, pcm: &[f32], stop: &AtomicBool) -> Result<Maps, String> {
        transcriber::average(pcm, stop, |_, input, output| {
            let window = self.window(input, stop)?;
            if output.len() != window.probabilities.len() {
                return Err(INVALID.into());
            }
            output.copy_from_slice(&window.probabilities);
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "network/integrated.rs"]
mod integrated;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_module_indices_and_config_refusal() {
        let cfg = Config::from_json(br#"{"model":{}}"#).unwrap();
        let plan = cfg.schedule();
        assert_eq!(plan.len(), 24);
        assert_eq!(
            &plan[4..9],
            &[
                Stage::Block(1),
                Stage::Attention(Axis::Pitch),
                Stage::Attention(Axis::Time),
                Stage::Gru,
                Stage::Block(2)
            ]
        );
        assert_eq!(
            &plan[20..],
            &[
                Stage::Block(4),
                Stage::Attention(Axis::Pitch),
                Stage::Attention(Axis::Time),
                Stage::Gru
            ]
        );
        let mini = Config::from_json(br#"{"model":{"c":6,"mid":3,"depth":2,"exp":2,"kt":3,"attn_at":[1],"attn_axes":["time","pitch"],"attn_heads":2,"gru_at":[2],"gru_hidden":3,"refine":1,"pmix":[-1,1]}}"#).unwrap();
        assert_eq!(
            mini.schedule(),
            [
                Stage::Block(1),
                Stage::Attention(Axis::Time),
                Stage::Attention(Axis::Pitch),
                Stage::Block(2),
                Stage::Gru
            ]
        );
        for bytes in [
            br#"{"model":{"t_stride":1}}"#.as_slice(),
            br#"{"model":{"attn_at":[0]}}"#,
            br#"{"model":{"gru_at":[16]}}"#,
            br#"{"model":{"heads":["frame","onset","offset","onset2","frame2","offset2"]}}"#,
            br#"{"model":{"attn_axes":["pitch","pitch"]}}"#,
            br#"{"model":{"n_lanes":87}}"#,
            br#"{"model":{"c":369}}"#,
            br#"{"model":{"unknown_graph":true}}"#,
        ] {
            assert!(Config::from_json(bytes).is_err());
        }
    }

    #[test]
    fn missing_graph_weights_cannot_be_treated_as_noop() {
        let stop = AtomicBool::new(false);
        let cfg = Config::from_json(br#"{"model":{}}"#).unwrap();
        let header = r#"{"placeholder":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#;
        let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
        bytes.extend(header.as_bytes());
        bytes.extend(0f32.to_le_bytes());
        let index = Index::parse(&bytes, &stop).unwrap();
        assert!(Network::load(&cfg, &index, &stop).is_err());
    }
}
