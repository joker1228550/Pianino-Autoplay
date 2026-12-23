//! Legacy Dettato's final quiet-ending filter, for explicitly versioned jobs.
//! It removes only unsupported new attacks. Held notes, releases, velocity,
//! instrumentation, source duration and the model/stitching output are intact.
//! Reads bounded ranges; it never allocates another complete recording.
use crate::{audio::SourceReader, check, dettato::resample::RangeRate};
use std::{
    collections::VecDeque,
    io::{Read, Seek},
    ops::Range,
    sync::atomic::AtomicBool,
};

const RATE: usize = 44_100;
const STRIDE: usize = 3528;
const CACHE_BLOCKS: usize = 4;
const BAD: &str = "Некорректный источник проверки тихой концовки.";

struct Source<'a, R> {
    wav: &'a mut SourceReader<R>,
    converter: Option<RangeRate>,
    samples: usize,
    cache: Option<VecDeque<(usize, Vec<f32>)>>,
}

impl<'a, R: Read + Seek> Source<'a, R> {
    fn new(wav: &'a mut SourceReader<R>, stop: &AtomicBool, cached: bool) -> Result<Self, String> {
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
            cache: cached.then(VecDeque::new),
        })
    }

    fn decode(
        &mut self,
        start: usize,
        count: usize,
        stop: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        if let Some(converter) = &self.converter {
            let input = self
                .wav
                .read_range(converter.source_window(start, count)?, stop)?;
            let mut output = vec![0.; count];
            converter.render(start, &input, &mut output, stop)?;
            Ok(output)
        } else {
            self.wav.read_range(start..start + count, stop)
        }
    }

    // Only the immutable, caller-verified queue image is read. Retain at
    // most four complete absolute-clock PCM blocks for overlapping queries.
    // Neither energy prefixes nor changed floating-point reductions.
    fn block(&mut self, start: usize, stop: &AtomicBool) -> Result<&[f32], String> {
        check(stop)?;
        let hit = self
            .cache
            .as_ref()
            .and_then(|cache| cache.iter().position(|(at, _)| *at == start));
        let block = if let Some(index) = hit {
            self.cache
                .as_mut()
                .expect("cache enabled")
                .remove(index)
                .expect("known cached block")
        } else {
            let count = RangeRate::BLOCK.min(self.samples - start);
            (start, self.decode(start, count, stop)?)
        };
        let cache = self.cache.as_mut().expect("cache enabled");
        if cache.len() == CACHE_BLOCKS {
            cache.pop_front();
        }
        cache.push_back(block);
        check(stop)?;
        Ok(&cache.back().expect("inserted block").1)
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
        let mut add = |pcm: &[f32]| -> Result<(), String> {
            for &value in pcm {
                if !value.is_finite() {
                    return Err(BAD.into());
                }
                energy += f64::from(value) * f64::from(value);
            }
            Ok(())
        };
        if self.cache.is_some() {
            let mut at = range.start;
            while at < range.end {
                let start = at / RangeRate::BLOCK * RangeRate::BLOCK;
                let pcm = self.block(start, stop)?;
                let offset = at - start;
                let count = (pcm.len() - offset).min(range.end - at);
                add(&pcm[offset..offset + count])?;
                at += count;
            }
        } else {
            // Independent historical partitioning for exact A/B tests.
            for start in (range.start..range.end).step_by(RangeRate::BLOCK) {
                let count = RangeRate::BLOCK.min(range.end - start);
                add(&self.decode(start, count, stop)?)?;
            }
        }
        check(stop)?;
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
    keep_mode(onsets, wav, stop, enabled, true)
}

fn keep_mode(
    onsets: impl ExactSizeIterator<Item = f64>,
    wav: &mut SourceReader<impl Read + Seek>,
    stop: &AtomicBool,
    enabled: bool,
    cached: bool,
) -> Result<Vec<bool>, String> {
    check(stop)?;
    let count = onsets.len();
    if count > 200_000 {
        return Err(BAD.into());
    }
    if !enabled || count == 0 {
        return Ok(vec![true; count]);
    }
    let mut source = Source::new(wav, stop, cached)?;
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
    let mut previous = None;
    for onset in onsets {
        check(stop)?;
        if !onset.is_finite() || onset < 0. || onset > source.samples as f64 / RATE as f64 {
            return Err(BAD.into());
        }
        let at = (onset * RATE as f64).round_ties_even() as usize;
        // Chord notes sharing one rounded source attack use the same
        // immutable PCM ranges and the exact same decision.
        if cached
            && let Some((last, keep)) = previous
            && last == at
        {
            kept.push(keep);
            continue;
        }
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
        previous = Some((at, keep));
        kept.push(keep);
    }
    check(stop)?;
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, io::Cursor};

    fn fixture(rate: u32, float: bool) -> Vec<u8> {
        let bytes = if float { 4u16 } else { 2 };
        let frames = rate * 4;
        let size = frames * u32::from(bytes);
        let mut out = b"RIFF".to_vec();
        out.extend((36 + size).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend((if float { 3u16 } else { 1 }).to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * u32::from(bytes)).to_le_bytes());
        out.extend(bytes.to_le_bytes());
        out.extend((bytes * 8).to_le_bytes());
        out.extend(b"data");
        out.extend(size.to_le_bytes());
        for i in 0..frames {
            let signal = if i < rate {
                (i as i32 * 73) as i16
            } else if i > 2 * rate && i < 2 * rate + rate / 40 {
                (i % 11) as i16 - 5
            } else if i.is_multiple_of(17) {
                1
            } else {
                0
            };
            if float {
                out.extend((f32::from(signal) / 32768.).to_le_bytes());
            } else {
                out.extend(signal.to_le_bytes());
            }
        }
        out
    }

    struct Measured<'a> {
        cursor: Cursor<&'a [u8]>,
        bytes: &'a Cell<usize>,
        seeks: &'a Cell<usize>,
    }

    impl Read for Measured<'_> {
        fn read(&mut self, dst: &mut [u8]) -> std::io::Result<usize> {
            let count = self.cursor.read(dst)?;
            self.bytes.set(self.bytes.get() + count);
            Ok(count)
        }
    }

    impl Seek for Measured<'_> {
        fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
            self.seeks.set(self.seeks.get() + 1);
            self.cursor.seek(pos)
        }
    }

    fn measured(wav: &[u8], notes: &[f64], cached: bool) -> (Vec<bool>, usize, usize, u128) {
        let stop = AtomicBool::new(false);
        let bytes = Cell::new(0);
        let seeks = Cell::new(0);
        let mut input = SourceReader::open_reader(
            Measured {
                cursor: Cursor::new(wav),
                bytes: &bytes,
                seeks: &seeks,
            },
            wav.len() as u64,
            &stop,
        )
        .unwrap();
        bytes.set(0);
        seeks.set(0);
        let begin = std::time::Instant::now();
        let mask = keep_mode(notes.iter().copied(), &mut input, &stop, true, cached).unwrap();
        (mask, bytes.get(), seeks.get(), begin.elapsed().as_nanos())
    }

    #[test]
    fn exact_rms_windows_match_legacy_bits_across_rates_and_cache_eviction() {
        let stop = AtomicBool::new(false);
        for (rate, float) in [
            (8000, false),
            (22050, true),
            (44100, false),
            (48000, true),
            (192000, false),
        ] {
            let wav = fixture(rate, float);
            let mut a = SourceReader::open(&wav, &stop).unwrap();
            let mut b = SourceReader::open(&wav, &stop).unwrap();
            let mut old = Source::new(&mut a, &stop, false).unwrap();
            let mut new = Source::new(&mut b, &stop, true).unwrap();
            for (start, count) in [
                (0, 1),
                (4095, 2),
                (73, 4410),
                (32753, 3528),
                (80013, 7940),
                (90001, 4410),
                (4095, 8193),
                (0, 3528),
                (old.samples - 4410, 4410),
                (old.samples, 0),
            ] {
                assert_eq!(
                    old.rms(start..start + count, &stop).unwrap().to_bits(),
                    new.rms(start..start + count, &stop).unwrap().to_bits()
                );
                assert!(new.cache.as_ref().unwrap().len() <= CACHE_BLOCKS);
            }
            let mut notes = (0..96)
                .map(|i| 4. * ((i * 71) % 97) as f64 / 97.)
                .collect::<Vec<_>>();
            notes.extend([1., 1.000001, 2., 2.000001, 2.02, 4., 0.]);
            let before = measured(&wav, &notes, false);
            let after = measured(&wav, &notes, true);
            assert_eq!(before.0, after.0);
        }
    }

    #[test]
    fn dense_tail_chords_share_exact_decisions_and_bounded_source_reads() {
        let wav = fixture(44100, false);
        let notes = (0..1024)
            .map(|i| 1.8 + (i / 8) as f64 / 100.)
            .collect::<Vec<_>>();
        let old = measured(&wav, &notes, false);
        let new = measured(&wav, &notes, true);
        assert_eq!(old.0, new.0);
        assert!(new.1 < old.1 / 4 && new.2 < old.2 / 4);
        let dense = vec![2.5; 200_000];
        let many = measured(&wav, &dense, true);
        let one = measured(&wav, &[2.5], false);
        assert_eq!(many.0, vec![one.0[0]; dense.len()]);
        assert!(many.1 <= wav.len() * 2);
    }

    #[test]
    fn quiet_tail_cache_keeps_refusals_and_disabled_contract() {
        let wav = fixture(44100, false);
        let stop = AtomicBool::new(false);
        let mut source = SourceReader::open(&wav, &stop).unwrap();
        assert_eq!(
            keep([f64::NAN, -1.].into_iter(), &mut source, &stop, false).unwrap(),
            [true, true]
        );
        assert!(keep([2., f64::NAN].into_iter(), &mut source, &stop, true).is_err());
        let too_many = vec![2.; 200_001];
        assert!(keep(too_many.into_iter(), &mut source, &stop, false).is_err());
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(keep([2.].into_iter(), &mut source, &stop, true).is_err());
    }

    #[test]
    #[ignore = "paired exact quiet-tail IO component measurements"]
    fn measured_bounded_quiet_tail() {
        let wav = fixture(44100, false);
        let notes = (0..4096)
            .map(|i| 1.8 + (i / 16) as f64 / 140.)
            .collect::<Vec<_>>();
        for pair in 0..5 {
            let (old, new) = if pair % 2 == 0 {
                (measured(&wav, &notes, false), measured(&wav, &notes, true))
            } else {
                let new = measured(&wav, &notes, true);
                (measured(&wav, &notes, false), new)
            };
            assert_eq!(old.0, new.0);
            assert!(new.1 < old.1 / 4 && new.2 < old.2 / 4);
            println!(
                "PN_QUIET_TAIL_PAIR pair={pair} notes=4096 old_bytes={} new_bytes={} old_seeks={} new_seeks={} old_ns={} new_ns={} exact=true",
                old.1, new.1, old.2, new.2, old.3, new.3
            );
        }
    }
}
