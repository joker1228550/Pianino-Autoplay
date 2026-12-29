//! HCQT and grouper PCEN front end adapted from Dettato 2.0.1
//! transcriber/frontend.py and grouper/front.py, KobiMusic 097b0bd,
//! Apache-2.0. Input is already retuned, mono 16 kHz; no model is run.
//! Batch-one, sparse triangular filters, reusable FFT plans and scratch,
//! explicit channel/time/bin layout and cancellable bounded computation.
use super::{
    INVALID, check, parallel,
    spectral::{Fft, validate_pcm, validate_pcm_limit},
    transcriber::RATE,
};
use pianino_midi::legacy::JsonReader;
use std::sync::atomic::AtomicBool;

pub const HOP: usize = 160;
pub const BINS: usize = 288;
const EPS: f32 = 1e-5;
const HARMONICS: [f64; 8] = [0.5, 1., 2., 3., 4., 5., 6., 7.];

// Static dispatch keeps the native operations unchanged. Alternative
// implementations are instantiated only by tests or the opt-in research target.
trait FrontendMath {
    #[inline]
    fn ln(x: f32) -> f32 {
        x.ln()
    }

    #[inline]
    fn exp(x: f32) -> f32 {
        x.exp()
    }

    #[inline]
    fn denominator(x: f32) -> f32 {
        x.powf(0.98)
    }
}

struct NativeMath;
impl FrontendMath for NativeMath {}

#[derive(Clone, Debug)]
pub struct Config {
    pub n_fft: usize,
    pub harmonics: Vec<f64>,
    pub extra_nffts: Vec<usize>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            n_fft: 2048,
            harmonics: HARMONICS.to_vec(),
            extra_nffts: vec![512],
        }
    }
}

impl Config {
    /// Read only the HCQT fields from the verified model config. Missing
    /// optional fields have the defaults of upstream LaneNet, not guesses
    /// about the installed weights. Other graph fields are not validated here.
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 16384 {
            return Err(INVALID.into());
        }
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        let mut cfg = Self::default();
        r.object(&["model"], |r, field| {
            if field != "model" {
                return r.skip(0);
            }
            r.object(&[], |r, field| {
                match field {
                    "n_fft" => cfg.n_fft = r.number()?.parse().map_err(|_| INVALID)?,
                    "harmonics" => {
                        cfg.harmonics.clear();
                        r.array(|r| {
                            if cfg.harmonics.len() >= 12 {
                                return Err(INVALID);
                            }
                            cfg.harmonics.push(r.real()?);
                            Ok(())
                        })?;
                    }
                    "extra_nffts" => {
                        cfg.extra_nffts.clear();
                        r.array(|r| {
                            if cfg.extra_nffts.len() >= 4 {
                                return Err(INVALID);
                            }
                            cfg.extra_nffts
                                .push(r.number()?.parse().map_err(|_| INVALID)?);
                            Ok(())
                        })?;
                    }
                    _ => r.skip(0)?,
                }
                Ok(())
            })
        })?;
        r.finish()?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<(), String> {
        let valid_fft = |n: usize| (128..=8192).contains(&n) && n.is_power_of_two();
        if !valid_fft(self.n_fft)
            || !(1..=12).contains(&self.harmonics.len())
            || self.extra_nffts.len() > 4
            || !self.extra_nffts.iter().all(|&n| valid_fft(n))
            || !self.harmonics.iter().all(|h| (0.25..=16.).contains(h))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
}

struct Bands {
    filters: Vec<Vec<(usize, f32)>>,
}

impl Bands {
    fn new(count: usize, n_fft: usize, fmin: f64) -> Self {
        let step = RATE as f64 / n_fft as f64;
        let mut filters = Vec::with_capacity(count);
        for i in 0..count {
            let center = fmin * 2f64.powf(i as f64 / 36.);
            // The minimum support is two FFT bins, even at A0.
            let width = (center * (2f64.powf(1. / 36.) - 2f64.powf(-1. / 36.))).max(2. * step);
            let lo = center - width / 2.;
            let hi = center + width / 2.;
            let first = (lo / step).ceil().max(0.) as usize;
            let last = ((hi / step).floor() as usize).min(n_fft / 2);
            let mut row = Vec::new();
            let mut sum = 0.;
            for bin in first..=last {
                let f = bin as f64 * step;
                let w = ((f - lo) / (center - lo))
                    .min((hi - f) / (hi - center))
                    .max(0.);
                if w > 0. {
                    row.push((bin, w));
                    sum += w;
                }
            }
            filters.push(
                row.into_iter()
                    .map(|(i, w)| (i, (w / sum) as f32))
                    .collect(),
            );
        }
        Self { filters }
    }

    fn apply(&self, power: &[f32], out: &mut [f32]) -> Result<(), String> {
        for (row, v) in self.filters.iter().zip(out) {
            *v = row.iter().map(|&(i, w)| power[i] * w).sum();
            if !v.is_finite() {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
}

struct Spectrum {
    fft: Fft,
    bands: Bands,
}

impl Spectrum {
    fn new(n_fft: usize, count: usize, fmin: f64) -> Result<Self, String> {
        Ok(Self {
            fft: Fft::new(n_fft)?,
            bands: Bands::new(count, n_fft, fmin),
        })
    }

    fn frames(
        &self,
        pcm: &[f32],
        count: usize,
        cancel: &AtomicBool,
        mut accept: impl FnMut(usize, &[f32]) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut work = self.fft.scratch();
        let mut power = vec![0.; self.fft.bins()];
        let mut bands = vec![0.; self.bands.filters.len()];
        for t in 0..count {
            self.fft
                .centered_power(pcm, t * HOP, &mut work, &mut power, cancel)?;
            self.bands.apply(&power, &mut bands)?;
            accept(t, &bands)?;
        }
        check(cancel)
    }

    /// Each output row keeps the original absolute centre, FFT operation
    /// order and filter sum. Scratch is private to a bounded worker.
    fn fill_rows(
        &self,
        pcm: &[f32],
        output: &mut [f32],
        cancel: &AtomicBool,
        workers: usize,
        transform: impl Fn(f32) -> f32 + Sync,
    ) -> Result<(), String> {
        let width = self.bands.filters.len();
        parallel::blocks(output, width, workers, |first, rows| {
            let mut work = self.fft.scratch();
            let mut power = vec![0.; self.fft.bins()];
            for (i, row) in rows.chunks_exact_mut(width).enumerate() {
                self.fft
                    .centered_power(pcm, (first + i) * HOP, &mut work, &mut power, cancel)?;
                self.bands.apply(&power, row)?;
                for value in row {
                    *value = transform(*value);
                }
            }
            check(cancel)
        })
    }
}

/// Output [channel, frame, bin], with no padded final frame. Extended
/// linear power is [frame, extended_bin] and kept for grouper demixing.
#[derive(Debug)]
pub struct Features {
    pub channels: usize,
    pub frames: usize,
    pub extended_bins: usize,
    pub lo: i32,
    log_power: Vec<f32>,
    extended_power: Vec<f32>,
}

impl Features {
    pub fn log_power(&self) -> &[f32] {
        &self.log_power
    }

    pub fn extended_power(&self) -> &[f32] {
        &self.extended_power
    }

    /// Same HCQT power, with grouper-only causal PCEN and active-region
    /// channel standardisation. Consumes the map to avoid an extra full copy.
    pub fn into_grouper(self, cancel: &AtomicBool) -> Result<Self, String> {
        self.into_grouper_with::<NativeMath>(cancel)
    }

    fn into_grouper_with<M: FrontendMath>(self, cancel: &AtomicBool) -> Result<Self, String> {
        let workers = parallel::spectral_workers(
            "pcen",
            self.channels,
            self.log_power.len().saturating_mul(20),
        );
        self.into_grouper_workers::<M>(cancel, workers)
    }

    fn into_grouper_workers<M: FrontendMath>(
        mut self,
        cancel: &AtomicBool,
        workers: usize,
    ) -> Result<Self, String> {
        check(cancel)?;
        if self.log_power.len() != self.channels * self.frames * BINS || self.frames == 0 {
            return Err(INVALID.into());
        }
        let frames = self.frames;
        // A complete channel is indivisible: the causal PCEN history and
        // both standardisation reductions retain their serial order.
        parallel::blocks(&mut self.log_power, frames * BINS, workers, |_, rows| {
            for channel in rows.chunks_exact_mut(frames * BINS) {
                pcen_with::<M>(channel, frames, cancel)?;
                standardise(channel, cancel)?;
            }
            Ok(())
        })?;
        check(cancel)?;
        Ok(self)
    }
}

#[cfg(feature = "frontend-research")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResearchMath {
    Native,
    Portable,
    HistoricalLog,
}

pub struct Plan {
    #[cfg(feature = "frontend-research")]
    research_math: ResearchMath,
    long: Spectrum,
    short: Vec<Spectrum>,
    shifts: Vec<usize>,
    lo: i32,
    extended_bins: usize,
}

impl Plan {
    pub fn new(cfg: &Config) -> Result<Self, String> {
        cfg.validate()?;
        let shifts: Vec<i32> = cfg
            .harmonics
            .iter()
            .map(|h| (36. * h.log2()).round_ties_even() as i32)
            .collect();
        let lo = shifts.iter().copied().min().unwrap_or(0).min(0);
        let hi = shifts.iter().copied().max().unwrap_or(0).max(0);
        let extended_bins = BINS + (hi - lo) as usize;
        let long = Spectrum::new(
            cfg.n_fft,
            extended_bins,
            27.5 * 2f64.powf(f64::from(lo) / 36.),
        )?;
        let short = cfg
            .extra_nffts
            .iter()
            .map(|&n| Spectrum::new(n, BINS, 27.5))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            #[cfg(feature = "frontend-research")]
            research_math: ResearchMath::Native,
            long,
            short,
            shifts: shifts.iter().map(|&s| (s - lo) as usize).collect(),
            lo,
            extended_bins,
        })
    }

    #[cfg(feature = "frontend-research")]
    pub(super) fn select_portable_research(&mut self) {
        self.research_math = ResearchMath::Portable;
    }

    #[cfg(feature = "frontend-research")]
    pub(super) fn select_historical_log_research(&mut self) {
        self.research_math = ResearchMath::HistoricalLog;
    }

    pub fn compute(&self, pcm: &[f32], cancel: &AtomicBool) -> Result<Features, String> {
        validate_pcm(pcm, HOP, cancel)?;
        self.compute_validated(pcm, cancel)
    }

    /// The grouper reads a 24-second window with 0.5 s of leading
    /// and 1 s of trailing context, even at the edge of a recording.
    /// Do not expand the limits of the transcriber or tuning paths.
    pub fn compute_grouper(&self, pcm: &[f32], cancel: &AtomicBool) -> Result<Features, String> {
        validate_pcm_limit(pcm, HOP, 408_000, cancel)?;
        #[cfg(feature = "frontend-research")]
        match self.research_math {
            ResearchMath::Portable => {
                return self
                    .compute_validated_with::<portable::AllPortable>(pcm, cancel)?
                    .into_grouper_with::<portable::AllPortable>(cancel);
            }
            ResearchMath::HistoricalLog => return Err(INVALID.into()),
            ResearchMath::Native => {}
        }
        self.compute_validated(pcm, cancel)?.into_grouper(cancel)
    }

    fn compute_validated(&self, pcm: &[f32], cancel: &AtomicBool) -> Result<Features, String> {
        #[cfg(feature = "frontend-research")]
        match self.research_math {
            ResearchMath::Portable => {
                return self.compute_validated_with::<portable::AllPortable>(pcm, cancel);
            }
            ResearchMath::HistoricalLog => {
                return self.compute_validated_with::<log_compat::TableSplit>(pcm, cancel);
            }
            ResearchMath::Native => {}
        }
        self.compute_validated_with::<NativeMath>(pcm, cancel)
    }

    fn compute_validated_with<M: FrontendMath>(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
    ) -> Result<Features, String> {
        let frames = pcm.len() / HOP;
        let workers = parallel::spectral_workers(
            "hcqt",
            frames,
            frames.saturating_mul(self.extended_bins).saturating_mul(64),
        );
        if workers == 1 {
            self.compute_serial_with::<M>(pcm, cancel)
        } else {
            self.compute_parallel_with::<M>(pcm, cancel, workers)
        }
    }

    fn compute_parallel_with<M: FrontendMath>(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
        workers: usize,
    ) -> Result<Features, String> {
        check(cancel)?;
        let frames = pcm.len() / HOP;
        let channels = self.shifts.len() + self.short.len();
        let mut result = Features {
            channels,
            frames,
            extended_bins: self.extended_bins,
            lo: self.lo,
            log_power: vec![0.; channels * frames * BINS],
            extended_power: vec![0.; frames * self.extended_bins],
        };
        // Write directly into the already allocated final feature maps.
        self.long
            .fill_rows(pcm, &mut result.extended_power, cancel, workers, |v| v)?;
        let width = frames * BINS;
        let (harmonic, short_maps) = result.log_power.split_at_mut(self.shifts.len() * width);
        let extended = &result.extended_power;
        parallel::blocks(harmonic, width, workers, |first, rows| {
            for (c, channel) in rows.chunks_exact_mut(width).enumerate() {
                let offset = self.shifts[first + c];
                for (row, bands) in channel
                    .chunks_exact_mut(BINS)
                    .zip(extended.chunks_exact(self.extended_bins))
                {
                    check(cancel)?;
                    for (dst, &v) in row.iter_mut().zip(&bands[offset..offset + BINS]) {
                        *dst = M::ln(v + EPS);
                    }
                }
            }
            Ok(())
        })?;
        for (short, channel) in self.short.iter().zip(short_maps.chunks_exact_mut(width)) {
            short.fill_rows(pcm, channel, cancel, workers, |v| M::ln(v + EPS))?;
        }
        if !result.log_power.iter().all(|x| x.is_finite()) {
            return Err(INVALID.into());
        }
        check(cancel)?;
        Ok(result)
    }

    // Preserve the original streaming reference for small recordings,
    // single-worker jobs and explicit numerical A/B checks.
    fn compute_serial_with<M: FrontendMath>(
        &self,
        pcm: &[f32],
        cancel: &AtomicBool,
    ) -> Result<Features, String> {
        let frames = pcm.len() / HOP;
        let channels = self.shifts.len() + self.short.len();
        let mut result = Features {
            channels,
            frames,
            extended_bins: self.extended_bins,
            lo: self.lo,
            log_power: vec![0.; channels * frames * BINS],
            extended_power: vec![0.; frames * self.extended_bins],
        };
        self.long.frames(pcm, frames, cancel, |t, bands| {
            result.extended_power[t * self.extended_bins..(t + 1) * self.extended_bins]
                .copy_from_slice(bands);
            for (c, &offset) in self.shifts.iter().enumerate() {
                let base = (c * frames + t) * BINS;
                for (dst, &v) in result.log_power[base..base + BINS]
                    .iter_mut()
                    .zip(&bands[offset..offset + BINS])
                {
                    *dst = M::ln(v + EPS);
                }
            }
            Ok(())
        })?;
        for (c, short) in self.short.iter().enumerate() {
            short.frames(pcm, frames, cancel, |t, bands| {
                let base = ((c + self.shifts.len()) * frames + t) * BINS;
                for (dst, &v) in result.log_power[base..base + BINS].iter_mut().zip(bands) {
                    *dst = M::ln(v + EPS);
                }
                Ok(())
            })?;
        }
        if !result.log_power.iter().all(|x| x.is_finite()) {
            return Err(INVALID.into());
        }
        check(cancel)?;
        Ok(result)
    }
}

// Same finite 200-tap kernel as the FFT convolution in Python, via a
// rolling recurrence; no unbounded EMA tail. f64 state avoids subtractive
// drift, f32 output is compared against independent torch CPU fixtures.
#[cfg(test)]
fn pcen(channel: &mut [f32], frames: usize, cancel: &AtomicBool) -> Result<(), String> {
    pcen_with::<NativeMath>(channel, frames, cancel)
}

fn pcen_with<M: FrontendMath>(
    channel: &mut [f32],
    frames: usize,
    cancel: &AtomicBool,
) -> Result<(), String> {
    const K: usize = 200;
    const S: f64 = 0.025;
    const D: f64 = 1. - S;
    let tail = S * D.powi(K as i32);
    for bin in 0..BINS {
        check(cancel)?;
        let mut history = [0f32; K];
        let mut mean = 0f64;
        for t in 0..frames {
            let x = &mut channel[t * BINS + bin];
            let e = M::exp(*x);
            let k = t % K;
            mean = D * mean + S * f64::from(e) - tail * f64::from(history[k]);
            history[k] = e;
            let m = mean.max(0.) as f32;
            *x = M::ln((e / M::denominator(1e-6 + m) + 2.).sqrt() - 2f32.sqrt() + 1e-4);
            if !x.is_finite() {
                return Err(INVALID.into());
            }
        }
    }
    Ok(())
}

fn standardise(channel: &mut [f32], cancel: &AtomicBool) -> Result<(), String> {
    check(cancel)?;
    let threshold = channel.iter().copied().fold(f32::NEG_INFINITY, f32::max) - 12.;
    let mut count = 0usize;
    let mut sum = 0f64;
    for chunk in channel.chunks(16384) {
        check(cancel)?;
        for &x in chunk {
            if x > threshold {
                count += 1;
                sum += f64::from(x);
            }
        }
    }
    let count = count.max(1) as f64;
    let mean = sum / count;
    let mut variance = 0.;
    for chunk in channel.chunks(16384) {
        check(cancel)?;
        for &x in chunk {
            if x > threshold {
                variance += (f64::from(x) - mean).powi(2);
            }
        }
    }
    let sd = (variance / count).sqrt().max(0.5);
    for chunk in channel.chunks_mut(16384) {
        check(cancel)?;
        for x in chunk {
            *x = ((f64::from(*x) - mean) / sd) as f32;
        }
    }
    Ok(())
}

// Independent stage replay with the same finite PCEN kernel. Use more
// than 200 frames so the subtractive tail is exercised. Check exact output
// against the normal path; only return generated-data diagnostics.
#[cfg(test)]
fn pcen_numeric_stages<M: FrontendMath>(
    stop: &AtomicBool,
) -> Result<Vec<(&'static str, Vec<f32>)>, String> {
    const K: usize = 200;
    const S: f64 = 0.025;
    const D: f64 = 1. - S;
    let frames = 240;
    let input: Vec<_> = (0..frames * BINS)
        .map(|i| ((i * 13) % 257) as f32 / 32. - 4.)
        .collect();
    let mut actual = input.clone();
    pcen_with::<M>(&mut actual, frames, stop)?;
    let tail = S * D.powi(K as i32);
    let mut exps = Vec::with_capacity(input.len());
    let mut means = Vec::with_capacity(input.len());
    let mut denoms = Vec::with_capacity(input.len());
    let mut prelogs = Vec::with_capacity(input.len());
    for bin in 0..BINS {
        check(stop)?;
        let mut history = [0f32; K];
        let mut mean = 0f64;
        for t in 0..frames {
            let index = t * BINS + bin;
            let e = M::exp(input[index]);
            let k = t % K;
            mean = D * mean + S * f64::from(e) - tail * f64::from(history[k]);
            history[k] = e;
            let m = mean.max(0.) as f32;
            let denom = M::denominator(1e-6 + m);
            let prelog = (e / denom + 2.).sqrt() - 2f32.sqrt() + 1e-4;
            assert_eq!(M::ln(prelog).to_bits(), actual[index].to_bits());
            exps.push(e);
            means.push(m);
            denoms.push(denom);
            prelogs.push(prelog);
        }
    }
    Ok(vec![
        ("fixed_pcen_long_input", input),
        ("fixed_pcen_exp", exps),
        ("fixed_pcen_mean", means),
        ("fixed_pcen_denom", denoms),
        ("fixed_pcen_prelog", prelogs),
        ("fixed_pcen_long", actual),
    ])
}

/// Independent fixed-input controls for the numeric portability lab.
/// Test-only: the normal frontend and its allocation path are unchanged.
#[cfg(test)]
pub(super) fn numeric_controls(
    pcm: &[f32],
    stop: &AtomicBool,
) -> Result<Vec<(&'static str, Vec<f32>)>, String> {
    numeric_controls_with::<NativeMath>(pcm, stop)
}

#[cfg(test)]
pub(super) fn numeric_controls_portable(
    pcm: &[f32],
    stop: &AtomicBool,
) -> Result<Vec<(&'static str, Vec<f32>)>, String> {
    numeric_controls_with::<portable::AllPortable>(pcm, stop)
}

#[cfg(test)]
struct NumericPowerOnly;

#[cfg(test)]
impl FrontendMath for NumericPowerOnly {
    fn denominator(x: f32) -> f32 {
        portable::portable_denominator(x)
    }
}

#[cfg(test)]
pub(super) fn numeric_controls_power_only(
    pcm: &[f32],
    stop: &AtomicBool,
) -> Result<Vec<(&'static str, Vec<f32>)>, String> {
    numeric_controls_with::<NumericPowerOnly>(pcm, stop)
}

#[cfg(test)]
pub(super) fn numeric_portable_primitives(x: f32) -> [f32; 3] {
    [
        portable::portable_ln(x),
        portable::portable_exp(x - 4.),
        portable::portable_denominator(x),
    ]
}

#[cfg(test)]
fn numeric_controls_with<M: FrontendMath>(
    pcm: &[f32],
    stop: &AtomicBool,
) -> Result<Vec<(&'static str, Vec<f32>)>, String> {
    let plan = Plan::new(&Config::default())?;
    validate_pcm(pcm, HOP, stop)?;
    let raw = plan.compute_validated_with::<M>(pcm, stop)?;
    let mut result = vec![
        ("fixed_hcqt_power", raw.extended_power().to_vec()),
        ("fixed_hcqt_log", raw.log_power().to_vec()),
    ];
    let grouped = raw.into_grouper_with::<M>(stop)?;
    result.push(("fixed_grouper_log", grouped.log_power().to_vec()));
    let mut short_bands = Vec::new();
    plan.short[0].frames(pcm, pcm.len() / HOP, stop, |_, bands| {
        short_bands.extend_from_slice(bands);
        Ok(())
    })?;
    result.push(("fixed_short_bands", short_bands));

    // Feed PCEN and normalisation exactly the same independently generated
    // log tensor, not a possibly different platform's HCQT result.
    let frames = 40;
    let input: Vec<_> = (0..frames * BINS)
        .map(|i| ((i * 13) % 257) as f32 / 32. - 4.)
        .collect();
    let mut only_pcen = input.clone();
    pcen_with::<M>(&mut only_pcen, frames, stop)?;
    let mut only_standardise = input.clone();
    standardise(&mut only_standardise, stop)?;
    result.push(("fixed_log_input", input));
    result.push(("fixed_pcen", only_pcen));
    result.push(("fixed_standardise", only_standardise));
    result.extend(pcen_numeric_stages::<M>(stop)?);
    Ok(result)
}

#[cfg(any(test, feature = "frontend-research"))]
mod portable;

#[cfg(any(test, feature = "frontend-research"))]
mod log_compat;

#[cfg(test)]
mod math_study;

#[cfg(test)]
mod tests;
