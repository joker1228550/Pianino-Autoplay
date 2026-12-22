//! Legacy Dettato's final quiet-ending filter, for explicitly versioned jobs.
//! It removes only unsupported new attacks. Held notes, releases, velocity,
//! instrumentation, source duration and the model/stitching output are intact.
//! Reads bounded ranges; it never allocates another complete recording.
use crate::{audio::SourceReader, check, dettato::resample::RangeRate};
use std::{
    io::{Read, Seek},
    ops::Range,
    sync::atomic::AtomicBool,
};

const RATE: usize = 44_100;
const STRIDE: usize = 3528;
const BAD: &str = "Некорректный источник проверки тихой концовки.";

struct Source<'a, R> {
    wav: &'a mut SourceReader<R>,
    converter: Option<RangeRate>,
    samples: usize,
}

impl<'a, R: Read + Seek> Source<'a, R> {
    fn new(wav: &'a mut SourceReader<R>, stop: &AtomicBool) -> Result<Self, String> {
        let converter = if wav.rate() == RATE as u32 {
            None
        } else {
            Some(RangeRate::new(wav.rate(), RATE as u32, wav.frames(), stop)?)
        };
        let samples = converter.as_ref().map_or(wav.frames(), RangeRate::frames);
        if samples == 0 || samples > RATE * 1800 {
            return Err(BAD.into());
        }
        Ok(Self {
            wav,
            converter,
            samples,
        })
    }

    fn rms(&mut self, range: Range<usize>, stop: &AtomicBool) -> Result<f64, String> {
        check(stop)?;
        if range.start > range.end || range.end > self.samples {
            return Err(BAD.into());
        }
        if range.is_empty() {
            return Ok(0.);
        }
        let mut energy = 0.;
        for start in (range.start..range.end).step_by(RangeRate::BLOCK) {
            let count = RangeRate::BLOCK.min(range.end - start);
            let pcm = if let Some(converter) = &self.converter {
                let input = self
                    .wav
                    .read_range(converter.source_window(start, count)?, stop)?;
                let mut output = vec![0.; count];
                converter.render(start, &input, &mut output, stop)?;
                output
            } else {
                self.wav.read_range(start..start + count, stop)?
            };
            for value in pcm {
                if !value.is_finite() {
                    return Err(BAD.into());
                }
                energy += f64::from(value) * f64::from(value);
            }
        }
        Ok((energy / range.len() as f64).sqrt())
    }
}

/// One bool per original note, in precisely the same order. Source seconds
/// must be the already stitched absolute times within the chosen fragment.
pub fn keep(
    onsets: impl ExactSizeIterator<Item = f64>,
    wav: &mut SourceReader<impl Read + Seek>,
    stop: &AtomicBool,
    enabled: bool,
) -> Result<Vec<bool>, String> {
    check(stop)?;
    let count = onsets.len();
    if count > 200_000 {
        return Err(BAD.into());
    }
    if !enabled || count == 0 {
        return Ok(vec![true; count]);
    }
    let mut source = Source::new(wav, stop)?;
    let mut levels = Vec::with_capacity(source.samples.div_ceil(STRIDE));
    for start in (0..source.samples).step_by(STRIDE) {
        levels.push(source.rms(start..(start + STRIDE).min(source.samples), stop)?);
    }
    let mut sorted = levels.clone();
    sorted.sort_unstable_by(f64::total_cmp);
    let q = (sorted.len() - 1) as f64 * 0.9;
    let i = q as usize;
    let mut reference = sorted[i] + q.fract() * (sorted[(i + 1).min(sorted.len() - 1)] - sorted[i]);
    if reference <= 0. {
        reference = sorted[sorted.len() - 1];
    }
    let threshold = reference * 0.01;
    let tail = levels
        .iter()
        .rposition(|&v| reference > 0. && v >= threshold)
        .map_or(0, |i| ((i + 1) * STRIDE).min(source.samples));
    if (source.samples - tail) as f64 / (RATE as f64) < 0.8 {
        return Ok(vec![true; count]);
    }
    let ratio = 10f64.powf(6. / 20.);
    let mut kept = Vec::with_capacity(count);
    for onset in onsets {
        check(stop)?;
        if !onset.is_finite() || onset < 0. || onset > source.samples as f64 / RATE as f64 {
            return Err(BAD.into());
        }
        let at = (onset * RATE as f64).round_ties_even() as usize;
        let mut keep = true;
        if at >= tail {
            let local = source.rms(
                at.saturating_sub(1764)..(at + 1764).min(source.samples),
                stop,
            )?;
            let before = source.rms(at.saturating_sub(7056)..at.saturating_sub(2646), stop)?;
            let quiet = if reference > 0. {
                local < threshold
            } else {
                local == 0.
            };
            keep = !quiet || local > 0. && local >= before * ratio;
        }
        kept.push(keep);
    }
    check(stop)?;
    Ok(kept)
}
