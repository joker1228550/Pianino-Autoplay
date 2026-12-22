//! Grouper audio readers from Dettato 2.0.1 grouper/front.py,
//! KobiMusic 097b0bd, Apache-2.0. Shared HCQT/PCEN, raw harmonic
//! demixing and profile features plus lane occupancy rasters. Learned
//! projections and the grouping network are separate future stages.
use super::{
    INVALID, check,
    frontend::{self, Features},
    parallel,
};
use std::sync::{OnceLock, atomic::AtomicBool};

const MAX_FRAMES: usize = 2550;
const MAX_NOTES: usize = 4096;
const ATTACK: [isize; 10] = [-2, 0, 2, 4, 8, 12, 16, 24, 32, 48];

/// Keep only one HCQT moment prefix at a time, with an exact retained
/// reference available to isolated diagnostic processes.
pub(super) fn stream_profiles() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_PROFILE_STREAM").as_deref() != Ok("0"))
}

pub fn front(audio: &[f32], stop: &AtomicBool) -> Result<Features, String> {
    frontend::Plan::new(&frontend::Config::default())?.compute_grouper(audio, stop)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub on: usize,
    pub off: usize,
    pub lane: usize,
}

fn bounds(
    row: &[f32; 12],
    frames: usize,
    lanes: usize,
    fps: f32,
    nearest: bool,
) -> Result<Bounds, String> {
    if !row.iter().all(|v| v.is_finite())
        || !(-0.5..=25.).contains(&row[0])
        || row[1] <= row[0]
        || !(0.0..=127.).contains(&row[2])
        || row[2].fract() != 0.
        || !matches!(row[3], 0. | 1.)
        || !row[4..].iter().all(|v| (0.0..=1.).contains(v))
    {
        return Err(INVALID.into());
    }
    let idx = |v: f32| {
        let x = (v + 0.5) * fps;
        if nearest {
            x.round_ties_even()
        } else {
            x.trunc()
        }
    };
    let on = idx(row[0]).clamp(0., (frames - 1) as f32) as usize;
    let off = idx(row[1]).clamp((on + 1) as f32, frames as f32) as usize;
    let lane = (row[2] as usize).saturating_sub(21).min(lanes - 1);
    Ok(Bounds { on, off, lane })
}

struct Spectra<'a> {
    frames: usize,
    channels: usize,
    bins: usize,
    lo: i32,
    power: &'a [f32],
    log: &'a [f32],
}

impl Spectra<'_> {
    fn validate(&self, stop: &AtomicBool) -> Result<(), String> {
        check(stop)?;
        if !(1..=MAX_FRAMES).contains(&self.frames)
            || !(1..=16).contains(&self.channels)
            || !(1..=600).contains(&self.bins)
            || !(-100..=0).contains(&self.lo)
            || self.power.len() != self.frames * self.bins
            || self.log.len() != self.channels * self.frames * frontend::BINS
        {
            return Err(INVALID.into());
        }
        for block in self.power.chunks(16384) {
            check(stop)?;
            if !block.iter().all(|v| v.is_finite() && *v >= 0.) {
                return Err(INVALID.into());
            }
        }
        for block in self.log.chunks(16384) {
            check(stop)?;
            if !block.iter().all(|v| v.is_finite()) {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
}

/// Per-note raw features: H*(10+sustain)+H demixing numbers,
/// followed separately by 4*channels profile numbers. The callback
/// must consume the borrowed buffers before returning.
pub fn readers(
    features: &Features,
    notes: &[[f32; 12]],
    prior: &[f32],
    sustain: usize,
    stop: &AtomicBool,
    accept: impl FnMut(usize, &[f32], &[f32]) -> Result<(), String>,
) -> Result<(), String> {
    raw(
        &Spectra {
            frames: features.frames,
            channels: features.channels,
            bins: features.extended_bins,
            lo: features.lo,
            power: features.extended_power(),
            log: features.log_power(),
        },
        notes,
        prior,
        sustain,
        stop,
        accept,
    )
}

fn raw(
    f: &Spectra<'_>,
    notes: &[[f32; 12]],
    prior: &[f32],
    sustain: usize,
    stop: &AtomicBool,
    accept: impl FnMut(usize, &[f32], &[f32]) -> Result<(), String>,
) -> Result<(), String> {
    raw_mode(f, notes, prior, sustain, stream_profiles(), stop, accept)
}

// Preserve the original F64 chronological sums and F32 prefix rounding.
// In particular, do not subtract F64 accumulators at the note endpoints.
fn fill_moments(
    f: &Spectra<'_>,
    bin: usize,
    channel: usize,
    prefix: &mut [[f32; 2]],
    stop: &AtomicBool,
) -> Result<(), String> {
    check(stop)?;
    let mut sum = 0f64;
    let mut sq = 0f64;
    prefix[0] = [0.; 2];
    for (t, dst) in prefix[1..].iter_mut().enumerate() {
        let x = f.log[(channel * f.frames + t) * frontend::BINS + bin];
        sum += f64::from(x);
        sq += f64::from(x * x);
        let moments = [sum as f32, sq as f32];
        if !moments.iter().all(|v| v.is_finite()) {
            return Err(INVALID.into());
        }
        *dst = moments;
    }
    Ok(())
}

fn profile_pair(prefix: &[[f32; 2]], loc: Bounds) -> (f32, f32) {
    pair_moments(prefix[loc.on], prefix[loc.off], loc)
}

fn pair_moments(a: [f32; 2], b: [f32; 2], loc: Bounds) -> (f32, f32) {
    let dur = (loc.off - loc.on) as f32;
    let mu = (b[0] - a[0]) / dur;
    let var = ((b[1] - a[1]) / dur - mu * mu).max(0.);
    (mu, (var + 1e-4).sqrt())
}

#[derive(Clone, Copy)]
struct Endpoint {
    time: usize,
    note: usize,
    release: bool,
}

fn endpoints(locations: &[Bounds]) -> Vec<Endpoint> {
    let mut events = Vec::with_capacity(locations.len() * 2);
    for (note, loc) in locations.iter().enumerate() {
        events.push(Endpoint {
            time: loc.on,
            note,
            release: false,
        });
        events.push(Endpoint {
            time: loc.off,
            note,
            release: true,
        });
    }
    // Each note has on < off. Independent same-frame observations do not
    // change the moments; original note identities are retained.
    events.sort_unstable_by_key(|e| (e.time, e.note, e.release));
    events
}

/// A single channel scans the same 176 pitch-bin series in time-major
/// order. Keep all F64 chronological sums and round BOTH moments to F32
/// at every prefix, including unused lanes (old overflow refusal).
/// Store only each note's two start moments and final four features.
/// No frame x lane prefix matrix, no callback reordering.
fn endpoint_channel(
    f: &Spectra<'_>,
    channel: usize,
    locations: &[Bounds],
    events: &[Endpoint],
    result: &mut [[f32; 4]],
    stop: &AtomicBool,
) -> Result<(), String> {
    if result.len() != locations.len() || channel >= f.channels {
        return Err(INVALID.into());
    }
    let mut sums = [0f64; 176];
    let mut squares = [0f64; 176];
    let mut moments = [[0f32; 2]; 176];
    let mut starts = vec![[[0f32; 2]; 2]; locations.len()];
    let mut cursor = 0;
    for t in 0..=f.frames {
        check(stop)?;
        if t != 0 {
            let base = (channel * f.frames + t - 1) * frontend::BINS;
            let row = &f.log[base..base + frontend::BINS];
            for (lane, bins) in row.chunks_exact(3).take(88).enumerate() {
                for (k, &x) in bins[..2].iter().enumerate() {
                    let b = 2 * lane + k;
                    sums[b] += f64::from(x);
                    squares[b] += f64::from(x * x);
                    let pair = [sums[b] as f32, squares[b] as f32];
                    if !pair.iter().all(|v| v.is_finite()) {
                        return Err(INVALID.into());
                    }
                    moments[b] = pair;
                }
            }
        }
        while let Some(event) = events.get(cursor).filter(|event| event.time == t) {
            check(stop)?;
            let loc = locations[event.note];
            let base = 2 * loc.lane;
            let now = [moments[base], moments[base + 1]];
            if event.release {
                for (k, &end) in now.iter().enumerate() {
                    let (mu, sd) = pair_moments(starts[event.note][k], end, loc);
                    result[event.note][2 * k] = mu;
                    result[event.note][2 * k + 1] = sd;
                }
            } else {
                starts[event.note] = now;
            }
            cursor += 1;
        }
    }
    if cursor != events.len() {
        return Err(INVALID.into());
    }
    check(stop)
}

enum ProfileCache {
    Retained(Vec<[f32; 2]>),
    Streamed(Vec<f32>),
    Endpoint(Vec<[f32; 4]>),
}

impl ProfileCache {
    fn new(
        f: &Spectra<'_>,
        locations: &[Bounds],
        stream: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        // Log a route receipt even for the old path. The original
        // full-prefix reference remains available when stream=false.
        let workers = parallel::postprocess_workers(
            "profile-endpoints",
            f.channels,
            f.frames.saturating_mul(f.channels).saturating_mul(176),
        );
        if stream && parallel::postprocess_enabled() {
            return Self::endpoint(f, locations, workers, stop);
        }
        Self::legacy(f, locations, stream, stop)
    }

    fn endpoint(
        f: &Spectra<'_>,
        locations: &[Bounds],
        workers: usize,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        let events = endpoints(locations);
        let mut rows = vec![[0.; 4]; locations.len() * f.channels];
        if locations.is_empty() {
            // No note output does not waive the old unused-bin validation.
            for c in 0..f.channels {
                endpoint_channel(f, c, locations, &events, &mut [], stop)?;
            }
        } else {
            parallel::blocks(&mut rows, locations.len(), workers, |first, channels| {
                for (c, output) in channels.chunks_exact_mut(locations.len()).enumerate() {
                    endpoint_channel(f, first + c, locations, &events, output, stop)?;
                }
                Ok(())
            })?;
        }
        check(stop)?;
        Ok(Self::Endpoint(rows))
    }

    fn legacy(
        f: &Spectra<'_>,
        locations: &[Bounds],
        stream: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let stride = f.frames + 1;
        if !stream {
            let mut prefix = vec![[0f32; 2]; 88 * 2 * f.channels * stride];
            for lane in 0..88 {
                for k in 0..2 {
                    for c in 0..f.channels {
                        let base = ((lane * 2 + k) * f.channels + c) * stride;
                        fill_moments(f, 3 * lane + k, c, &mut prefix[base..base + stride], stop)?;
                    }
                }
            }
            return Ok(Self::Retained(prefix));
        }
        let mut by_lane: [Vec<usize>; 88] = std::array::from_fn(|_| Vec::new());
        for (i, loc) in locations.iter().enumerate() {
            check(stop)?;
            by_lane[loc.lane].push(i);
        }
        let width = 4 * f.channels;
        let mut rows = vec![0.; locations.len() * width];
        let mut prefix = vec![[0f32; 2]; stride];
        for (lane, ids) in by_lane.iter().enumerate() {
            for k in 0..2 {
                for c in 0..f.channels {
                    // Even unused lanes retain the old overflow checks.
                    fill_moments(f, 3 * lane + k, c, &mut prefix, stop)?;
                    for &id in ids {
                        let (mu, sd) = profile_pair(&prefix, locations[id]);
                        rows[id * width + 2 * k * f.channels + c] = mu;
                        rows[id * width + (2 * k + 1) * f.channels + c] = sd;
                    }
                }
            }
        }
        Ok(Self::Streamed(rows))
    }

    fn read(&self, f: &Spectra<'_>, id: usize, loc: Bounds, out: &mut [f32]) {
        match self {
            Self::Endpoint(rows) => {
                let count = rows.len() / f.channels;
                for c in 0..f.channels {
                    let values = rows[c * count + id];
                    for (k, &value) in values.iter().enumerate() {
                        out[k * f.channels + c] = value;
                    }
                }
            }
            Self::Streamed(rows) => {
                let width = out.len();
                out.copy_from_slice(&rows[id * width..(id + 1) * width]);
            }
            Self::Retained(prefix) => {
                let stride = f.frames + 1;
                for k in 0..2 {
                    for c in 0..f.channels {
                        let base = ((loc.lane * 2 + k) * f.channels + c) * stride;
                        let (mu, sd) = profile_pair(&prefix[base..base + stride], loc);
                        out[2 * k * f.channels + c] = mu;
                        out[(2 * k + 1) * f.channels + c] = sd;
                    }
                }
            }
        }
    }
}

fn occupancy_prefix(
    occupancy: &mut [f32],
    stride: usize,
    workers: usize,
    stop: &AtomicBool,
) -> Result<(), String> {
    parallel::blocks(occupancy, stride, workers, |_, rows| {
        for row in rows.chunks_exact_mut(stride) {
            check(stop)?;
            let mut sum = 0f64;
            for v in row {
                sum += f64::from(*v);
                *v = sum as f32;
                if !v.is_finite() {
                    return Err(INVALID.into());
                }
            }
        }
        Ok(())
    })
}

fn raw_mode(
    f: &Spectra<'_>,
    notes: &[[f32; 12]],
    prior: &[f32],
    sustain: usize,
    stream: bool,
    stop: &AtomicBool,
    mut accept: impl FnMut(usize, &[f32], &[f32]) -> Result<(), String>,
) -> Result<(), String> {
    f.validate(stop)?;
    if notes.len() > MAX_NOTES
        || !(1..=32).contains(&prior.len())
        || !(1..=16).contains(&sustain)
        || !prior.iter().all(|v| v.is_finite())
    {
        return Err(INVALID.into());
    }
    let locations = notes
        .iter()
        .map(|n| bounds(n, f.frames, 88, 100., true))
        .collect::<Result<Vec<_>, _>>()?;
    let shares: Vec<_> = prior
        .iter()
        .map(|&x| x.max(0.) + (-x.abs()).exp().ln_1p())
        .collect();
    let shifts: Vec<_> = (1..=prior.len())
        .map(|h| (36. * (h as f64).log2()).round_ties_even() as usize)
        .collect();
    let harmonics = |loc: Bounds| {
        shifts
            .iter()
            .map(move |&s| 3 * loc.lane + (-f.lo) as usize + s)
    };
    let stride = f.frames + 1;
    // Difference arrays: accumulate all starts, then all releases.
    // This preserves the upstream scatter_add order on CPU.
    let mut occ = vec![0f32; f.bins * stride];
    for is_end in [false, true] {
        for &loc in &locations {
            check(stop)?;
            for (h, bin) in harmonics(loc).enumerate() {
                if bin < f.bins {
                    occ[bin * stride + if is_end { loc.off } else { loc.on }] +=
                        if is_end { -shares[h] } else { shares[h] };
                }
            }
        }
    }
    let workers = parallel::postprocess_workers("occupancy-prefix", f.bins, occ.len());
    super::network::timed("grouper_occupancy_prefix", || {
        occupancy_prefix(&mut occ, stride, workers, stop)
    })?;
    // Streamed cache stores one prefix and row-aligned note features.
    // Callback ordering, harmonic demixing and error checks are unchanged.
    let profiles = super::network::timed("grouper_profile_cache", || {
        ProfileCache::new(f, &locations, stream, stop)
    })?;
    let nt = ATTACK.len() + sustain;
    let mut demix = vec![0.; prior.len() * (nt + 1)];
    let mut profile = vec![0.; 4 * f.channels];
    let mut times = Vec::with_capacity(nt);
    for (i, &loc) in locations.iter().enumerate() {
        check(stop)?;
        times.clear();
        for offset in ATTACK {
            times.push(loc.on.saturating_add_signed(offset).min(f.frames - 1));
        }
        let dur = (loc.off - loc.on) as f32;
        for k in 0..sustain {
            let frac = if sustain == 4 {
                [0.25, 0.5, 0.75, 0.95][k]
            } else if sustain == 1 {
                0.25
            } else {
                0.25 + 0.7 * k as f32 / (sustain - 1) as f32
            };
            times.push((loc.on + (dur * frac) as usize).min(f.frames - 1));
        }
        for (h, bin) in harmonics(loc).enumerate() {
            let valid = bin < f.bins;
            demix[prior.len() * nt + h] = if valid { 1. } else { 0. };
            for (k, &t) in times.iter().enumerate() {
                let v = if valid {
                    let active = (loc.on..loc.off).contains(&t);
                    let denom =
                        (occ[bin * stride + t] + if active { 0. } else { shares[h] }).max(1e-6);
                    let share = (shares[h] / denom).min(1.);
                    (f.power[t * f.bins + bin] * share + 1e-7).ln()
                } else {
                    0.
                };
                if !v.is_finite() {
                    return Err(INVALID.into());
                }
                demix[h * nt + k] = v;
            }
        }
        let energy = &mut demix[..prior.len() * nt];
        let max = energy.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        for v in energy {
            *v = (*v - max).max(-20.) / 10.;
        }
        profiles.read(f, i, loc, &mut profile);
        if !profile.iter().all(|v| v.is_finite()) {
            return Err(INVALID.into());
        }
        accept(i, &demix, &profile)?;
    }
    check(stop)
}

#[derive(Debug)]
pub struct Raster {
    pub frames: usize,
    pub lanes: usize,
    /// [4, frames, lanes]: attacks, sustained count, confidence, voice2.
    pub values: Vec<f32>,
    pub locations: Vec<Bounds>,
}

/// LaneFront's stride uses truncation, unlike the 100 Hz audio readers.
pub fn rasters(
    notes: &[[f32; 12]],
    frames: usize,
    lanes: usize,
    fps: f32,
    stop: &AtomicBool,
) -> Result<Raster, String> {
    check(stop)?;
    if notes.len() > MAX_NOTES
        || !(1..=MAX_FRAMES).contains(&frames)
        || !(88..=96).contains(&lanes)
        || !(1.0..=100.).contains(&fps)
    {
        return Err(INVALID.into());
    }
    let locations = notes
        .iter()
        .map(|n| bounds(n, frames, lanes, fps, false))
        .collect::<Result<Vec<_>, _>>()?;
    let plane = frames * lanes;
    let mut values = vec![0.; 4 * plane];
    for (n, b) in notes.iter().zip(&locations) {
        check(stop)?;
        let at = b.on * lanes + b.lane;
        values[at] += 1.;
        values[plane + at] += 1.;
        if b.off < frames {
            values[plane + b.off * lanes + b.lane] -= 1.;
        }
        values[2 * plane + at] += if n[3] > 0.5 { n[5] } else { n[4] };
        values[3 * plane + at] += if n[3] > 0.5 { 1. } else { 0. };
    }
    for t in 1..frames {
        check(stop)?;
        for lane in 0..lanes {
            let i = plane + t * lanes + lane;
            values[i] += values[i - lanes];
        }
    }
    Ok(Raster {
        frames,
        lanes,
        values,
        locations,
    })
}

#[cfg(test)]
mod tests;
