//! B10.1: one bounded scan collects actual PCM duration, RMS, extrema
//! and the waveform. A fixed-resolution envelope never stores full PCM.
//! Normalization is non-destructive, separate from playback volume.

use super::{BLOCK, MAX_PERFORMANCE_FRAMES, VocalRead, stream::Analysis};
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_BINS: usize = 512;
const CEILING: i16 = 29_490; // 90% of full-scale, about -0.9 dBFS
const TARGET_RMS: f64 = 4096.0; // about -18 dBFS
const MAX_BOOST: f64 = 4.0;
const CANCELLED: &str = "Анализ вокала отменён.";
const TOO_LONG: &str = "Длительность вокальной дорожки превышает 24 часа.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peak {
    pub min: i16,
    pub max: i16,
}

impl Peak {
    fn merge(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    analysis: Analysis,
    frames_per_bin: u64,
    bins: Vec<Peak>,
}

impl Report {
    pub fn analysis(&self) -> Analysis {
        self.analysis
    }

    pub fn frames_per_bin(&self) -> u64 {
        self.frames_per_bin
    }

    pub fn bins(&self) -> &[Peak] {
        &self.bins
    }

    pub fn rms(&self) -> f64 {
        (self.analysis.square_sum as f64 / self.analysis.frames as f64).sqrt()
    }

    pub fn gain(&self, enabled: bool) -> Gain {
        if !enabled || self.analysis.peak == 0 {
            return Gain {
                factor: 1.0,
                normalized: false,
            };
        }
        let rms = self.rms();
        let factor = (TARGET_RMS / rms)
            .min(f64::from(CEILING) / f64::from(self.analysis.peak))
            .min(MAX_BOOST);
        Gain {
            factor,
            normalized: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gain {
    factor: f64,
    normalized: bool,
}

impl Gain {
    pub fn factor(self) -> f64 {
        self.factor
    }

    /// A ceiling remains even if the decoder returns different samples on
    /// reopen. With normalization disabled, preserve every PCM16 bit.
    pub fn apply(self, pcm: &mut [i16]) {
        if !self.normalized {
            return;
        }
        for sample in pcm {
            *sample = (f64::from(*sample) * self.factor)
                .round()
                .clamp(-f64::from(CEILING), f64::from(CEILING)) as i16;
        }
    }
}

pub(super) struct Accumulator {
    report: Report,
    used: u64,
}

impl Default for Accumulator {
    fn default() -> Self {
        Self {
            report: Report {
                analysis: Analysis {
                    frames: 0,
                    peak: 0,
                    square_sum: 0,
                },
                frames_per_bin: 1,
                bins: Vec::with_capacity(MAX_BINS),
            },
            used: 0,
        }
    }
}

impl Accumulator {
    pub(super) fn push(&mut self, mut pcm: &[i16]) -> Result<(), String> {
        let frames = self
            .report
            .analysis
            .frames
            .checked_add(pcm.len() as u64)
            .filter(|&n| n <= MAX_PERFORMANCE_FRAMES)
            .ok_or(TOO_LONG)?;
        // A bounded 24-hour PCM16 track has fewer than 2^32 frames;
        // its sum of squares is below 2^62. Keep the hot inner loop in
        // u64 and retain the public exact u128 result at the boundary.
        let mut squares = 0u64;
        while !pcm.is_empty() {
            let fresh = self.report.bins.is_empty() || self.used == self.report.frames_per_bin;
            if fresh && self.report.bins.len() == MAX_BINS {
                // Only full bins are compacted; preserve the exact same
                // power-of-two boundaries regardless of decoder block size.
                for i in 0..MAX_BINS / 2 {
                    self.report.bins[i] =
                        self.report.bins[i * 2].merge(self.report.bins[i * 2 + 1]);
                }
                self.report.bins.truncate(MAX_BINS / 2);
                self.report.frames_per_bin = self
                    .report
                    .frames_per_bin
                    .checked_mul(2)
                    .ok_or("Переполнение масштаба звуковой волны.")?;
            }
            let used = if fresh { 0 } else { self.used };
            let room = self.report.frames_per_bin - used;
            let count = room.min(pcm.len() as u64) as usize;
            let (part, rest) = pcm.split_at(count);
            let mut min = i16::MAX;
            let mut max = i16::MIN;
            for &sample in part {
                min = min.min(sample);
                max = max.max(sample);
                let magnitude = u64::from(sample.unsigned_abs());
                squares += magnitude * magnitude;
            }
            let peak = Peak { min, max };
            self.report.analysis.peak = self
                .report
                .analysis
                .peak
                .max(min.unsigned_abs().max(max.unsigned_abs()));
            if fresh {
                self.report.bins.push(peak);
            } else {
                let last = self.report.bins.last_mut().expect("non-empty waveform");
                *last = last.merge(peak);
            }
            self.used = used + count as u64;
            pcm = rest;
        }
        self.report.analysis.frames = frames;
        self.report.analysis.square_sum += u128::from(squares);
        Ok(())
    }

    pub(super) fn finish(self) -> Result<Report, String> {
        if self.report.analysis.frames == 0 {
            return Err("Вокальная дорожка не содержит PCM-отсчётов.".into());
        }
        Ok(self.report)
    }
}

fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

/// For native range-readable PCM, use the existing reader without a
/// second copy, temporary WAV, or independent sample-rate conversion.
pub fn analyze_vocal<R: VocalRead + ?Sized>(
    reader: &mut R,
    stop: &AtomicBool,
) -> Result<Report, String> {
    let mut pcm = [0; BLOCK];
    let mut acc = Accumulator::default();
    let mut at = 0;
    let frames = reader.frames();
    if frames > MAX_PERFORMANCE_FRAMES {
        return Err(TOO_LONG.into());
    }
    while at < frames {
        check(stop)?;
        let n = (frames - at).min(BLOCK as u64) as usize;
        if reader.read_at(at, &mut pcm[..n], stop)? != n {
            return Err("Вокал закончился до заявленной длительности.".into());
        }
        acc.push(&pcm[..n])?;
        at += n as u64;
    }
    check(stop)?;
    acc.finish()
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Codec {
    Wav,
    Vorbis,
    System,
}

/// In-memory result of a successful pinned PCM scan. Private identity
/// fields prevent an arbitrary Report from authorizing reuse. The token
/// carries no file handle, device, decoder, or full PCM across threads.
#[cfg(windows)]
#[derive(Clone)]
pub struct VerifiedReport {
    binding: super::super::binding::Binding,
    codec: Codec,
    report: Report,
}

#[cfg(windows)]
impl VerifiedReport {
    pub fn matches(&self, binding: &super::super::binding::Binding) -> bool {
        self.binding.same_audio_source(binding)
    }

    pub fn analysis(&self) -> Analysis {
        self.report.analysis()
    }

    pub fn bins(&self) -> &[Peak] {
        self.report.bins()
    }
}

/// One source and its measured report. The same prepared reader is usable
/// by the isolated vocal engine or a local-only audition, with no output
/// opened by this type. Non-Send native decoders stay on their owner thread.
pub struct PreparedVocal {
    reader: Box<dyn VocalRead>,
    report: Report,
    gain: Gain,
    #[cfg(windows)]
    _pin: Option<super::super::binding::PinnedSource>,
    #[cfg(windows)]
    verified: Option<(super::super::binding::Binding, Codec)>,
}

impl PreparedVocal {
    pub fn prepare<R: VocalRead + 'static>(
        mut reader: R,
        normalize: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let report = analyze_vocal(&mut reader, stop)?;
        Ok(Self::from_report(reader, report, normalize))
    }

    fn from_report<R: VocalRead + 'static>(reader: R, report: Report, normalize: bool) -> Self {
        let gain = report.gain(normalize);
        Self {
            reader: Box::new(reader),
            report,
            gain,
            #[cfg(windows)]
            _pin: None,
            #[cfg(windows)]
            verified: None,
        }
    }

    pub fn report(&self) -> &Report {
        &self.report
    }

    pub fn set_normalize(&mut self, enabled: bool) {
        self.gain = self.report.gain(enabled);
    }

    #[cfg(windows)]
    pub fn verified_report(&self) -> Result<VerifiedReport, String> {
        let (binding, codec) = self
            .verified
            .as_ref()
            .ok_or("Нет проверенной привязки PCM.")?;
        Ok(VerifiedReport {
            binding: binding.clone(),
            codec: *codec,
            report: self.report.clone(),
        })
    }

    #[cfg(windows)]
    pub fn open(
        binding: super::super::binding::Binding,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        Self::open_pinned(&binding, binding.pin(stop)?, None, stop)
    }

    /// Only local audition may reuse an in-memory analysis. A fresh
    /// SHA-256 under the same read-only lease is mandatory even on a hit.
    /// System codecs and live performance always keep the full scan.
    #[cfg(windows)]
    pub fn open_for_preview(
        binding: super::super::binding::Binding,
        cached: Option<&VerifiedReport>,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        let pin = binding.pin(stop)?;
        let cached = cached.filter(|r| r.matches(&binding) && r.codec != Codec::System);
        Self::open_pinned(&binding, pin, cached, stop)
    }

    /// Selecting a new file, reusing a saved vocal and restoring a path
    /// keep the same verified lease from hashing through PCM analysis.
    /// Return the draft only after both operations succeed.
    #[cfg(windows)]
    pub fn attach(
        song: super::super::binding::SongIdentity,
        path: std::path::PathBuf,
        settings: super::super::binding::Settings,
        stop: &AtomicBool,
    ) -> Result<(super::super::binding::Binding, Self), String> {
        let (binding, pin) =
            super::super::binding::Binding::attach_pinned(song, path, settings, stop)?;
        let reader = Self::open_pinned(&binding, pin, None, stop)?;
        Ok((binding, reader))
    }

    #[cfg(windows)]
    pub fn reuse(
        saved: &super::super::binding::Binding,
        song: super::super::binding::SongIdentity,
        settings: super::super::binding::Settings,
        stop: &AtomicBool,
    ) -> Result<(super::super::binding::Binding, Self), String> {
        let (binding, pin) = saved.reuse_pinned(song, settings, stop)?;
        let reader = Self::open_pinned(&binding, pin, None, stop)?;
        Ok((binding, reader))
    }

    #[cfg(windows)]
    pub fn relocate(
        saved: super::super::binding::Binding,
        path: std::path::PathBuf,
        stop: &AtomicBool,
    ) -> Result<(super::super::binding::Binding, Self), String> {
        let (binding, pin) = saved.relocate_pinned(path, stop)?;
        let reader = Self::open_pinned(&binding, pin, None, stop)?;
        Ok((binding, reader))
    }

    #[cfg(windows)]
    fn open_pinned(
        binding: &super::super::binding::Binding,
        pin: super::super::binding::PinnedSource,
        cached: Option<&VerifiedReport>,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        pin.check_path(stop)?;
        let normalize = binding.settings.normalize;
        let is_ext = |expected| {
            pin.path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
        };
        let mut result;
        let codec;
        if is_ext("ogg") {
            let report = cached
                .filter(|r| r.codec == Codec::Vorbis)
                .map(|r| &r.report);
            let (reader, report) = super::ogg::open_pinned(pin, report, stop)?;
            result = Self::from_report(reader, report, normalize);
            codec = Codec::Vorbis;
        } else if is_ext("wav") {
            match super::WavVocal::open(pin.path(), stop) {
                Ok(wav) => {
                    result = if let Some(cached) = cached.filter(|r| r.codec == Codec::Wav) {
                        if wav.frames() != cached.report.analysis().frames {
                            return Err("Длительность WAV изменилась после проверки.".into());
                        }
                        Self::from_report(wav, cached.report.clone(), normalize)
                    } else {
                        Self::prepare(wav, normalize, stop)?
                    };
                    pin.check_path(stop)?;
                    result._pin = Some(pin);
                    codec = Codec::Wav;
                }
                Err(error) if cached.is_some_and(|r| r.codec == Codec::Wav) => {
                    return Err(error);
                }
                Err(_) => {
                    check(stop)?;
                    let (reader, report) = super::stream::open_pinned_compressed_report(pin, stop)?;
                    result = Self::from_report(reader, report, normalize);
                    codec = Codec::System;
                }
            }
        } else {
            check(stop)?;
            let (reader, report) = super::stream::open_pinned_compressed_report(pin, stop)?;
            result = Self::from_report(reader, report, normalize);
            codec = Codec::System;
        }
        check(stop)?;
        result.verified = Some((binding.clone(), codec));
        Ok(result)
    }
}

impl VocalRead for PreparedVocal {
    fn cancel_pending(&mut self) {
        self.reader.cancel_pending();
    }

    fn check_health(&self) -> Result<(), String> {
        self.reader.check_health()
    }

    fn frames(&self) -> u64 {
        self.report.analysis.frames
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(0);
        check(stop)?;
        if start > self.frames() || dst.len() > BLOCK {
            return Err("Недопустимый диапазон вокальной дорожки.".into());
        }
        let count = (self.frames() - start).min(dst.len() as u64) as usize;
        if count == 0 {
            return Ok(0);
        }
        match self.reader.read_at(start, &mut dst[..count], stop) {
            Ok(n) if n == count && !stop.load(Ordering::Acquire) => {
                self.gain.apply(&mut dst[..n]);
                Ok(n)
            }
            Ok(_) => {
                dst.fill(0);
                Err("Некорректный или отменённый PCM-блок.".into())
            }
            Err(error) => {
                dst.fill(0);
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Reader(Vec<i16>);
    impl VocalRead for Reader {
        fn frames(&self) -> u64 {
            self.0.len() as u64
        }

        fn read_at(
            &mut self,
            start: u64,
            dst: &mut [i16],
            _: &AtomicBool,
        ) -> Result<usize, String> {
            let start = usize::try_from(start).map_err(|_| "range")?;
            let tail = self.0.get(start..).ok_or("range")?;
            let n = tail.len().min(dst.len());
            dst[..n].copy_from_slice(&tail[..n]);
            Ok(n)
        }
    }

    #[test]
    fn envelope_stays_bounded_and_preserves_all_extrema_after_compaction() {
        let stop = AtomicBool::new(false);
        let mut pcm = vec![15; 200_003];
        pcm[1023] = i16::MIN;
        pcm[200_002] = i16::MAX;
        let report = analyze_vocal(&mut Reader(pcm.clone()), &stop).unwrap();
        assert_eq!(report.analysis().frames, pcm.len() as u64);
        assert_eq!(report.analysis().peak, 32768);
        assert!(report.bins().len() <= MAX_BINS);
        let width = report.frames_per_bin() as usize;
        for (expected, actual) in pcm.chunks(width).zip(report.bins()) {
            assert_eq!(actual.min, *expected.iter().min().unwrap());
            assert_eq!(actual.max, *expected.iter().max().unwrap());
        }
        assert_eq!(report.bins().len(), pcm.len().div_ceil(width));
    }

    #[test]
    fn batched_analysis_is_exact_across_decoder_partition_boundaries() {
        let pcm: Vec<i16> = (0..65_539)
            .map(|i| (i as u16).wrapping_mul(40503) as i16)
            .collect();
        let mut reference = Accumulator::default();
        for sample in pcm.chunks(1) {
            reference.push(sample).unwrap();
        }
        let reference = reference.finish().unwrap();
        let squares: u128 = pcm
            .iter()
            .map(|&s| u128::from(s.unsigned_abs()).pow(2))
            .sum();
        assert_eq!(reference.analysis().square_sum, squares);
        for size in [7, 137, 512, BLOCK, 8193, pcm.len()] {
            let mut acc = Accumulator::default();
            for part in pcm.chunks(size) {
                acc.push(part).unwrap();
            }
            assert_eq!(acc.finish().unwrap(), reference);
        }
    }

    #[test]
    fn over_limit_analysis_refuses_before_reading_or_mutating_report() {
        struct Oversized;
        impl VocalRead for Oversized {
            fn frames(&self) -> u64 {
                MAX_PERFORMANCE_FRAMES + 1
            }

            fn read_at(&mut self, _: u64, _: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
                panic!("oversized known-length source must not be read");
            }
        }
        assert_eq!(
            analyze_vocal(&mut Oversized, &AtomicBool::new(false)).unwrap_err(),
            TOO_LONG
        );
        let mut acc = Accumulator::default();
        // Exercise the exact guard without allocating a day of audio.
        acc.report.analysis.frames = MAX_PERFORMANCE_FRAMES;
        let before = acc.report.clone();
        assert_eq!(acc.push(&[1]).unwrap_err(), TOO_LONG);
        assert_eq!(acc.report, before);
    }

    #[test]
    fn gain_bounds_loudness_and_peak_and_does_not_boost_silence() {
        let stop = AtomicBool::new(false);
        let loud = analyze_vocal(&mut Reader(vec![i16::MIN, 0, i16::MAX]), &stop).unwrap();
        assert!(loud.gain(true).factor() < 1.0);
        let mut pcm = [i16::MIN, i16::MAX];
        loud.gain(true).apply(&mut pcm);
        assert!(pcm.iter().all(|&v| v.unsigned_abs() <= CEILING as u16));
        let quiet = analyze_vocal(&mut Reader(vec![1, -1]), &stop).unwrap();
        assert_eq!(quiet.gain(true).factor(), MAX_BOOST);
        let silent = analyze_vocal(&mut Reader(vec![0; 10]), &stop).unwrap();
        assert_eq!(silent.gain(true).factor(), 1.0);
        assert_eq!(silent.rms(), 0.0);
    }

    #[test]
    fn prepared_reader_preserves_timing_and_exact_bytes_when_disabled() {
        let stop = AtomicBool::new(false);
        let original = vec![1000, -1000, i16::MIN, i16::MAX];
        let mut prepared = PreparedVocal::prepare(Reader(original.clone()), false, &stop).unwrap();
        let mut pcm = [0; 4];
        assert_eq!(prepared.read_at(0, &mut pcm, &stop).unwrap(), 4);
        assert_eq!(pcm.as_slice(), original);
        prepared.set_normalize(true);
        assert_eq!(prepared.read_at(2, &mut pcm[..2], &stop).unwrap(), 2);
        assert_eq!(prepared.frames(), 4);
        assert!(pcm[..2].iter().all(|&v| v.unsigned_abs() <= CEILING as u16));
        prepared.set_normalize(false);
        assert_eq!(prepared.read_at(0, &mut pcm, &stop).unwrap(), 4);
        assert_eq!(pcm.as_slice(), original);
    }

    #[cfg(windows)]
    #[test]
    fn selection_reuse_and_relocation_share_verified_source_and_keep_settings() {
        use crate::acapella::{
            binding::{Settings, SongIdentity},
            test_fs::TestDir,
        };
        use std::fs;

        let root = TestDir::new("selection");
        let pcm = [1000i16, -1000, 32767, -32768];
        let mut bytes = Vec::new();
        pianino_preview::wav::header(&mut bytes, pcm.len() as u64).unwrap();
        for sample in pcm {
            bytes.extend(sample.to_le_bytes());
        }
        let path = root.file("original.wav", &bytes);
        let moved = root.0.join("moved.wav");
        let stop = AtomicBool::new(false);
        let song = SongIdentity {
            id: 1,
            digest: [1; 32],
        };
        let settings = Settings {
            enabled: true,
            offset_ms: -11,
            ..Settings::default()
        };
        let (saved, mut reader) =
            PreparedVocal::attach(song, path.clone(), settings, &stop).unwrap();
        assert_eq!(saved.settings, settings);
        assert!(fs::rename(&path, &moved).is_err());
        let mut out = [0; 4];
        assert_eq!(reader.read_at(0, &mut out, &stop).unwrap(), 4);
        assert_eq!(out, pcm);
        let report = reader.report().clone();
        drop(reader);
        let other = SongIdentity {
            id: 2,
            digest: [2; 32],
        };
        let (reused, reader) =
            PreparedVocal::reuse(&saved, other, Settings::default(), &stop).unwrap();
        assert_eq!(reused.song(), other);
        assert_eq!(reused.settings, Settings::default());
        assert_eq!(reader.report(), &report);
        drop(reader);
        fs::rename(&path, &moved).unwrap();
        let wrong = root.file("wrong.wav", b"changed");
        assert!(PreparedVocal::relocate(saved.clone(), wrong, &stop).is_err());
        let (relocated, mut reader) =
            PreparedVocal::relocate(saved.clone(), moved.clone(), &stop).unwrap();
        assert_eq!(saved.path(), path);
        assert_eq!(relocated.path(), moved);
        assert_eq!(relocated.settings, settings);
        assert_eq!(reader.report(), &report);
        reader.read_at(0, &mut out, &stop).unwrap();
        assert_eq!(out, pcm);
        drop(reader);
        assert_eq!(fs::read(&moved).unwrap(), bytes);
        fs::write(&moved, b"changed").unwrap();
        assert!(PreparedVocal::reuse(&relocated, other, settings, &stop).is_err());
        stop.store(true, Ordering::Release);
        assert!(PreparedVocal::attach(song, moved, settings, &stop).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn cached_native_reports_rehash_source_and_reuse_raw_pcm_only() {
        use crate::acapella::{
            binding::{Binding, Settings, SongIdentity},
            test_fs::TestDir,
        };
        use std::fs;

        let root = TestDir::new("cached-report");
        let stop = AtomicBool::new(false);
        let song = SongIdentity {
            id: 1,
            digest: [1; 32],
        };
        let mut wav = Vec::new();
        pianino_preview::wav::header(&mut wav, 4).unwrap();
        for value in [1000i16, -1000, 2000, -2000] {
            wav.extend(value.to_le_bytes());
        }
        let ogg = include_bytes!("../../../../../fixtures/p09/stereo-22050.ogg");
        for (name, bytes, codec) in [
            ("voice.wav", wav.as_slice(), Codec::Wav),
            ("voice.ogg", ogg.as_slice(), Codec::Vorbis),
        ] {
            let path = root.file(name, bytes);
            let (mut binding, mut reader) =
                PreparedVocal::attach(song, path.clone(), Settings::default(), &stop).unwrap();
            let ticket = reader.verified_report().unwrap();
            assert_eq!(ticket.codec, codec);
            let mut expected = [0; 137];
            reader.read_at(0, &mut expected, &stop).unwrap();
            drop(reader);

            let mut resumed =
                PreparedVocal::open_for_preview(binding.clone(), Some(&ticket), &stop).unwrap();
            assert_eq!(resumed.report(), &ticket.report);
            let mut pcm = [0; 137];
            resumed.read_at(0, &mut pcm, &stop).unwrap();
            assert_eq!(pcm, expected);
            drop(resumed);

            binding.settings.normalize = true;
            binding.settings.offset_ms = -10;
            assert!(ticket.matches(&binding));
            let mut resumed =
                PreparedVocal::open_for_preview(binding.clone(), Some(&ticket), &stop).unwrap();
            resumed.read_at(0, &mut pcm, &stop).unwrap();
            ticket.report.gain(true).apply(&mut expected);
            assert_eq!(pcm, expected);
            drop(resumed);

            let mut other_bytes = bytes.to_vec();
            let last = other_bytes.len() - 1;
            other_bytes[last] ^= 1;
            fs::write(&path, &other_bytes).unwrap();
            assert!(
                PreparedVocal::open_for_preview(binding.clone(), Some(&ticket), &stop).is_err()
            );
            fs::write(&path, bytes).unwrap();
            let copy = root.file(&format!("copy-{name}"), bytes);
            let copy = Binding::attach(song, copy, binding.settings, &stop).unwrap();
            assert!(!ticket.matches(&copy));
            assert!(PreparedVocal::open_for_preview(copy, Some(&ticket), &stop).is_ok());
            stop.store(true, Ordering::Release);
            assert!(PreparedVocal::open_for_preview(binding, Some(&ticket), &stop).is_err());
            stop.store(false, Ordering::Release);
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "short local preparation A/B without WASAPI or game input"]
    fn measured_verified_native_preview_reuse() {
        use crate::acapella::{
            binding::{Settings, SongIdentity},
            test_fs::TestDir,
        };
        use std::{hint::black_box, time::Instant};

        let root = TestDir::new("preview-reuse-ab");
        let stop = AtomicBool::new(false);
        let song = SongIdentity {
            id: 1,
            digest: [1; 32],
        };
        let bytes = include_bytes!("../../../../../fixtures/p09/stereo-22050.ogg");
        let path = root.file("stereo.ogg", bytes);
        let (binding, mut reader) =
            PreparedVocal::attach(song, path, Settings::default(), &stop).unwrap();
        let cached = reader.verified_report().unwrap();
        let mut expected = [0; 137];
        reader.read_at(0, &mut expected, &stop).unwrap();
        drop(reader);

        let mut full_ns = Vec::new();
        let mut cached_ns = Vec::new();
        for trial in 0..3 {
            for reuse in if trial % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            } {
                let start = Instant::now();
                for _ in 0..2 {
                    let mut reader = PreparedVocal::open_for_preview(
                        binding.clone(),
                        if reuse { Some(&cached) } else { None },
                        &stop,
                    )
                    .unwrap();
                    assert_eq!(reader.report(), &cached.report);
                    let mut block = [0; 137];
                    assert_eq!(reader.read_at(0, &mut block, &stop).unwrap(), block.len());
                    assert_eq!(block, expected);
                    black_box(block);
                }
                let ns = start.elapsed().as_nanos();
                println!(
                    "P09_PREVIEW_REUSE_TRIAL trial={trial} reuse={reuse} elapsed_ns={ns} opens=2"
                );
                if reuse {
                    cached_ns.push(ns);
                } else {
                    full_ns.push(ns);
                }
            }
        }
        full_ns.sort_unstable();
        cached_ns.sort_unstable();
        println!(
            "P09_PREVIEW_REUSE_RESULT full_ns={} cached_ns={} trials=3 opens=2 pcm_exact=true scope=verified_prepare_first_block",
            full_ns[1], cached_ns[1]
        );
    }

    #[test]
    fn prepared_source_forwards_health_and_terminal_cancellation() {
        use std::sync::Arc;

        struct HealthReader(Arc<AtomicBool>);
        impl VocalRead for HealthReader {
            fn cancel_pending(&mut self) {
                self.0.store(true, Ordering::Release);
            }

            fn check_health(&self) -> Result<(), String> {
                if self.0.load(Ordering::Acquire) {
                    Err("fixture reader closed".into())
                } else {
                    Ok(())
                }
            }

            fn frames(&self) -> u64 {
                1
            }

            fn read_at(
                &mut self,
                _: u64,
                dst: &mut [i16],
                _: &AtomicBool,
            ) -> Result<usize, String> {
                self.check_health()?;
                dst[0] = 123;
                Ok(1)
            }
        }
        let closed = Arc::new(AtomicBool::new(false));
        let stop = AtomicBool::new(false);
        let mut prepared =
            PreparedVocal::prepare(HealthReader(Arc::clone(&closed)), false, &stop).unwrap();
        assert!(prepared.check_health().is_ok());
        prepared.cancel_pending();
        assert!(closed.load(Ordering::Acquire));
        assert_eq!(
            prepared.check_health().unwrap_err(),
            "fixture reader closed"
        );
        let mut out = [99];
        assert!(prepared.read_at(0, &mut out, &stop).is_err());
        assert_eq!(out, [0]);
        assert!(!stop.load(Ordering::Acquire));
    }

    #[test]
    fn cancelled_or_empty_analysis_never_returns_partial_report() {
        let stop = AtomicBool::new(true);
        assert!(analyze_vocal(&mut Reader(vec![100]), &stop).is_err());
        stop.store(false, Ordering::Release);
        assert!(analyze_vocal(&mut Reader(vec![]), &stop).is_err());
        let mut prepared = PreparedVocal::prepare(Reader(vec![123]), false, &stop).unwrap();
        stop.store(true, Ordering::Release);
        let mut pcm = [99];
        assert!(prepared.read_at(0, &mut pcm, &stop).is_err());
        assert_eq!(pcm, [0]);
    }
}
