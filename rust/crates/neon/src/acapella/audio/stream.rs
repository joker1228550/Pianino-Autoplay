//! Exact, bounded streaming adapter for native compressed audio. A preflight
//! scan counts decoded PCM, not container duration. Seeking backwards uses
//! a fresh decoder and a bounded forward discard on a cold seek. Verified
//! native sources can retain a small rolling PCM window for local seeks;
//! no approximate timestamp seeks or persistent decoded song.

use super::{
    BLOCK, VocalRead,
    analysis::{Accumulator, Report, ScanObserver, ScanProgress},
};
use pianino_output::OperationError;
use std::sync::atomic::AtomicBool;

#[path = "stream/history.rs"]
mod history;
use history::History;

const CANCELLED: &str = "Декодирование вокала отменено.";
const CHANGED: &str = "Вокальная дорожка изменилась после проверки.";

pub trait Decoder {
    /// Read up to the provided buffer length; zero means end of stream.
    fn read_frames(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String>;

    fn read_frames_typed(
        &mut self,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        self.read_frames(dst, stop).map_err(Into::into)
    }
}

#[cfg(windows)]
impl Decoder for super::MediaReader {
    fn read_frames(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        super::MediaReader::read_frames(self, dst, stop)
    }

    fn read_frames_typed(
        &mut self,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        super::MediaReader::read_frames_typed(self, dst, stop)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Analysis {
    pub frames: u64,
    pub peak: u16,
    pub square_sum: u128,
}

fn legacy_error(error: OperationError) -> String {
    match error {
        OperationError::Cancelled => CANCELLED.into(),
        OperationError::Fault(error) => error,
    }
}

fn read<D: Decoder>(
    decoder: &mut D,
    dst: &mut [i16],
    stop: &AtomicBool,
) -> Result<usize, OperationError> {
    OperationError::check_stop(stop)?;
    let n = decoder.read_frames_typed(dst, stop)?;
    if n > dst.len() {
        return Err("Декодер вернул неверный размер блока.".into());
    }
    OperationError::check_stop(stop)?;
    Ok(n)
}

pub fn analyze<D: Decoder>(decoder: &mut D, stop: &AtomicBool) -> Result<Analysis, String> {
    Ok(analyze_report(decoder, stop)?.analysis())
}

/// Collect duration, levels and a bounded waveform in one decoding pass.
pub fn analyze_report<D: Decoder>(decoder: &mut D, stop: &AtomicBool) -> Result<Report, String> {
    analyze_report_typed(decoder, stop).map_err(legacy_error)
}

pub fn analyze_report_typed<D: Decoder>(
    decoder: &mut D,
    stop: &AtomicBool,
) -> Result<Report, OperationError> {
    analyze_report_tracked(decoder, stop, None, None)
}

fn analyze_report_tracked<D: Decoder>(
    decoder: &mut D,
    stop: &AtomicBool,
    total: Option<u64>,
    progress: Option<&ScanProgress>,
) -> Result<Report, OperationError> {
    let mut scratch = [0; BLOCK];
    let mut accumulator = Accumulator::default();
    let mut frames = 0;
    let mut observer = ScanObserver::new(progress, total);
    loop {
        let n = read(decoder, &mut scratch, stop)?;
        if n == 0 {
            break;
        }
        accumulator.push(&scratch[..n])?;
        frames += n as u64;
        observer.accepted(frames);
    }
    Ok(accumulator.finish()?)
}

/// Each new decoder opens the same verified source. This owns no device
/// and must run on a worker, not in an audio callback or GUI thread.
pub struct ExactStream<D, F> {
    // Drop the decoder before the opener's read lease.
    decoder: Option<D>,
    open: F,
    report: Report,
    position: u64,
    failure: Option<OperationError>,
    history: Option<History>,
}

impl<D: Decoder, F: FnMut(&AtomicBool) -> Result<D, String>> ExactStream<D, F> {
    pub fn prepare(open: F, stop: &AtomicBool) -> Result<Self, String> {
        Self::prepare_tracked(open, stop, None, None)
    }

    pub(super) fn prepare_tracked(
        open: F,
        stop: &AtomicBool,
        total: Option<u64>,
        progress: Option<&ScanProgress>,
    ) -> Result<Self, String> {
        Self::prepare_core(open, stop, total, progress).map_err(legacy_error)
    }

    /// The caller must already have a fresh verified source lease and
    /// a matching native-codec report. This never accepts a disk cache.
    #[cfg(test)]
    pub(super) fn from_verified_report(
        open: F,
        report: Report,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::from_report_core(open, report, stop).map_err(legacy_error)
    }
}

impl<D: Decoder, F: FnMut(&AtomicBool) -> Result<D, OperationError>> ExactStream<D, F> {
    pub fn prepare_typed(open: F, stop: &AtomicBool) -> Result<Self, OperationError> {
        Self::prepare_tracked_typed(open, stop, None, None)
    }

    pub(super) fn prepare_tracked_typed(
        open: F,
        stop: &AtomicBool,
        total: Option<u64>,
        progress: Option<&ScanProgress>,
    ) -> Result<Self, OperationError> {
        Self::prepare_core(open, stop, total, progress)
    }

    #[cfg(any(windows, test))]
    pub(super) fn from_verified_report_typed(
        open: F,
        report: Report,
        stop: &AtomicBool,
    ) -> Result<Self, OperationError> {
        Self::from_report_core(open, report, stop)
    }
}

impl<D, F, E> ExactStream<D, F>
where
    D: Decoder,
    F: FnMut(&AtomicBool) -> Result<D, E>,
    E: Into<OperationError>,
{
    fn prepare_core(
        mut open: F,
        stop: &AtomicBool,
        total: Option<u64>,
        progress: Option<&ScanProgress>,
    ) -> Result<Self, OperationError> {
        OperationError::check_stop(stop)?;
        let report =
            analyze_report_tracked(&mut open(stop).map_err(Into::into)?, stop, total, progress)?;
        Self::from_report_core(open, report, stop)
    }

    fn from_report_core(
        open: F,
        report: Report,
        stop: &AtomicBool,
    ) -> Result<Self, OperationError> {
        OperationError::check_stop(stop)?;
        Ok(Self {
            open,
            decoder: None,
            report,
            position: 0,
            failure: None,
            history: None,
        })
    }

    /// Opt in only for an already verified, retained native source.
    /// Keep the independent uncached adapter available as a reference.
    #[cfg(any(windows, test))]
    pub(super) fn with_recent_seek_cache(mut self) -> Result<Self, String> {
        self.history = Some(History::new(self.report.analysis().frames)?);
        Ok(self)
    }

    pub fn analysis(&self) -> Analysis {
        self.report.analysis()
    }

    pub fn report(&self) -> &Report {
        &self.report
    }

    fn consume(
        &mut self,
        dst: &mut [i16],
        retain_from: u64,
        stop: &AtomicBool,
    ) -> Result<(), OperationError> {
        let decoder = self.decoder.as_mut().ok_or("Декодер ещё не открыт.")?;
        let mut written = 0;
        while written < dst.len() {
            let n = read(decoder, &mut dst[written..], stop)?;
            if n == 0 {
                return Err(CHANGED.into());
            }
            written += n;
        }
        let start = self.position;
        self.position = self
            .position
            .checked_add(dst.len() as u64)
            .ok_or("Переполнение позиции вокала.")?;
        if self.position == self.report.analysis().frames {
            let mut probe = [0];
            if read(decoder, &mut probe, stop)? != 0 {
                return Err(CHANGED.into());
            }
        }
        if let Some(history) = &mut self.history {
            history.append(start, dst, retain_from)?;
        }
        Ok(())
    }

    fn read_range(
        &mut self,
        start: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        self.check_health_typed()?;
        OperationError::check_stop(stop)?;
        if start > self.report.analysis().frames || dst.len() > BLOCK {
            return Err("Недопустимый диапазон или остановленный декодер.".into());
        }
        let count = (self.report.analysis().frames - start).min(dst.len() as u64) as usize;
        if count == 0 {
            return Ok(0);
        }
        // The decoder cursor is the end of the exact contiguous history.
        // A short backward seek can replay that PCM, then continue reading
        // directly from the still-open decoder without another full scan.
        let cached = self
            .history
            .as_ref()
            .map_or(0, |history| history.copy(start, &mut dst[..count]));
        if cached == count {
            OperationError::check_stop(stop)?;
            return Ok(count);
        }
        let next = start + cached as u64;
        if self.decoder.is_none() || next < self.position {
            // A cold seek discards the whole old generation before opening.
            self.decoder = None;
            if let Some(history) = &mut self.history {
                history.clear();
            }
            OperationError::check_stop(stop)?;
            self.decoder = Some((self.open)(stop).map_err(Into::into)?);
            self.position = 0;
        }
        if self.position < next {
            let retain_from = self.history.as_ref().map_or(0, |h| h.floor_for(next));
            let mut skip = [0; BLOCK];
            while self.position < next {
                let n = (next - self.position).min(BLOCK as u64) as usize;
                self.consume(&mut skip[..n], retain_from, stop)?;
            }
        }
        self.consume(&mut dst[cached..count], 0, stop)?;
        OperationError::check_stop(stop)?;
        Ok(count)
    }
}

impl<D, F, E> VocalRead for ExactStream<D, F>
where
    D: Decoder,
    F: FnMut(&AtomicBool) -> Result<D, E>,
    E: Into<OperationError>,
{
    fn cancel_pending(&mut self) {
        self.failure.get_or_insert(OperationError::Cancelled);
        self.decoder = None;
        self.history = None;
    }

    fn check_health(&self) -> Result<(), String> {
        self.check_health_typed().map_err(legacy_error)
    }

    fn check_health_typed(&self) -> Result<(), OperationError> {
        self.failure.clone().map_or(Ok(()), Err)
    }

    fn begin_seek_typed(&mut self, start: u64, stop: &AtomicBool) -> Result<(), OperationError> {
        self.check_health_typed()?;
        if start > self.frames() {
            return Err("Недопустимый диапазон вокальной дорожки.".into());
        }
        OperationError::check_stop(stop)
    }

    fn seek_ready_typed(&mut self, stop: &AtomicBool) -> Result<bool, OperationError> {
        self.check_health_typed()?;
        OperationError::check_stop(stop)?;
        Ok(true)
    }

    fn frames(&self) -> u64 {
        self.report.analysis().frames
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        self.read_at_typed(start, dst, stop).map_err(legacy_error)
    }

    fn read_at_typed(
        &mut self,
        start: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        dst.fill(0);
        let result = self.read_range(start, dst, stop);
        if let Err(error) = &result {
            self.failure.get_or_insert_with(|| error.clone());
            self.decoder = None;
            self.history = None;
            dst.fill(0);
        }
        result
    }
}

/// Pin the verified source before the full scan. The exact native PCM
/// count is the transport duration. No temporary decoded song is written.
#[cfg(windows)]
pub fn open_compressed(
    binding: super::super::binding::Binding,
    stop: &AtomicBool,
) -> Result<impl VocalRead + 'static, String> {
    open_compressed_report(binding, stop).map(|(source, _)| source)
}

#[cfg(windows)]
pub fn open_compressed_report(
    binding: super::super::binding::Binding,
    stop: &AtomicBool,
) -> Result<(impl VocalRead + 'static, Report), String> {
    open_pinned_compressed_report(binding.pin(stop)?, stop, None)
}

#[cfg(windows)]
pub(super) fn open_pinned_compressed_report(
    pin: super::super::binding::PinnedSource,
    stop: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> Result<(impl VocalRead + 'static, Report), String> {
    open_pinned_compressed_report_typed(pin, stop, progress).map_err(legacy_error)
}

#[cfg(windows)]
pub(super) fn open_pinned_compressed_report_typed(
    pin: super::super::binding::PinnedSource,
    stop: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> Result<(impl VocalRead + 'static, Report), OperationError> {
    // The opener owns a read lease, including during later backward seeks.
    let pin = std::rc::Rc::new(pin);
    let captured = std::rc::Rc::clone(&pin);
    let source = ExactStream::prepare_tracked_typed(
        move |cancel: &AtomicBool| {
            captured.check_path_typed(cancel)?;
            let reader = super::MediaReader::open_typed(captured.path(), cancel)?;
            captured.check_path_typed(cancel)?;
            Ok(reader)
        },
        stop,
        None,
        progress,
    )?
    .with_recent_seek_cache()?;
    pin.check_path_typed(stop)?;
    let report = source.report().clone();
    Ok((source, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::audio::{Timeline, render_vocal_at};
    use std::cell::Cell;
    use std::sync::atomic::Ordering;

    struct Mock<'a> {
        samples: &'a [i16],
        position: usize,
        chunk: usize,
    }

    impl Decoder for Mock<'_> {
        fn read_frames(&mut self, dst: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
            let n = (self.samples.len() - self.position)
                .min(dst.len())
                .min(self.chunk);
            dst[..n].copy_from_slice(&self.samples[self.position..self.position + n]);
            self.position += n;
            Ok(n)
        }
    }

    fn mock(samples: &[i16]) -> Mock<'_> {
        Mock {
            samples,
            position: 0,
            chunk: 3,
        }
    }

    #[test]
    fn exact_scan_handles_short_reads_and_negative_full_scale() {
        let stop = AtomicBool::new(false);
        let a = analyze(&mut mock(&[-32768, 100, -200, 0, 300]), &stop).unwrap();
        assert_eq!(a.frames, 5);
        assert_eq!(a.peak, 32768);
        assert_eq!(a.square_sum, 1_073_881_824);
        assert!(analyze(&mut mock(&[]), &stop).is_err());
    }

    #[test]
    fn absolute_reads_reopen_only_for_backward_seek() {
        let stop = AtomicBool::new(false);
        let opens = Cell::new(0);
        let samples = [10, 20, 30, 40, 50, 60, 70];
        let mut source = ExactStream::prepare(
            |_: &AtomicBool| {
                opens.set(opens.get() + 1);
                Ok(mock(&samples))
            },
            &stop,
        )
        .unwrap();
        let mut out = [99; 3];
        assert_eq!(source.read_at(2, &mut out, &stop).unwrap(), 3);
        assert_eq!(out, [30, 40, 50]);
        assert_eq!(source.read_at(5, &mut out, &stop).unwrap(), 2);
        assert_eq!(out, [60, 70, 0]);
        assert_eq!(opens.get(), 2);
        assert_eq!(source.read_at(0, &mut out, &stop).unwrap(), 3);
        assert_eq!(out, [10, 20, 30]);
        assert_eq!(opens.get(), 3);
    }

    #[test]
    fn verified_reopen_defers_scan_but_checks_exact_end_and_cancellation() {
        let stop = AtomicBool::new(false);
        let samples = [10, 20, 30, 40, 50];
        let report = analyze_report(&mut mock(&samples), &stop).unwrap();
        let opens = Cell::new(0);
        let mut source = ExactStream::from_verified_report(
            |_: &AtomicBool| {
                opens.set(opens.get() + 1);
                Ok(mock(&samples))
            },
            report.clone(),
            &stop,
        )
        .unwrap();
        assert_eq!(opens.get(), 0);
        let mut out = [0; 3];
        assert_eq!(source.read_at(2, &mut out, &stop).unwrap(), 3);
        assert_eq!(out, [30, 40, 50]);
        assert_eq!(opens.get(), 1);
        let mut short = ExactStream::from_verified_report(
            |_: &AtomicBool| Ok(mock(&samples[..4])),
            report,
            &stop,
        )
        .unwrap();
        assert!(short.read_at(2, &mut out, &stop).is_err());
        assert_eq!(out, [0; 3]);
    }

    #[test]
    fn backward_seek_never_overlaps_decoder_lifetimes() {
        struct Exclusive<'a> {
            inner: Mock<'a>,
            active: &'a Cell<bool>,
        }

        impl Decoder for Exclusive<'_> {
            fn read_frames(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
                self.inner.read_frames(dst, stop)
            }
        }

        impl Drop for Exclusive<'_> {
            fn drop(&mut self) {
                self.active.set(false);
            }
        }

        let active = Cell::new(false);
        let opens = Cell::new(0);
        let stop = AtomicBool::new(false);
        let mut source = ExactStream::prepare(
            |_: &AtomicBool| {
                if active.replace(true) {
                    return Err("overlapping decoder lifetimes".into());
                }
                opens.set(opens.get() + 1);
                Ok(Exclusive {
                    inner: mock(&[10, 20, 30, 40, 50]),
                    active: &active,
                })
            },
            &stop,
        )
        .unwrap();
        assert!(!active.get());
        let mut out = [0; 2];
        assert_eq!(source.read_at(2, &mut out, &stop).unwrap(), 2);
        assert_eq!(out, [30, 40]);
        assert!(active.get());
        assert_eq!(source.read_at(0, &mut out, &stop).unwrap(), 2);
        assert_eq!(out, [10, 20]);
        assert_eq!(opens.get(), 3);
        assert!(source.check_health().is_ok());
        source.cancel_pending();
        assert!(!active.get());
        assert!(source.check_health().is_err());
        assert!(source.read_at(0, &mut out, &stop).is_err());
        assert_eq!(out, [0; 2]);
        assert!(!stop.load(Ordering::Acquire));
    }

    #[test]
    fn length_change_or_cancellation_clears_samples_and_poison_stream() {
        let stop = AtomicBool::new(false);
        for replay in [&[1, 2][..], &[1, 2, 3, 4, 5][..]] {
            let opens = Cell::new(0);
            let mut source = ExactStream::prepare(
                |_: &AtomicBool| {
                    opens.set(opens.get() + 1);
                    Ok(mock(if opens.get() == 1 {
                        &[1, 2, 3, 4]
                    } else {
                        replay
                    }))
                },
                &stop,
            )
            .unwrap();
            let mut out = [99; 4];
            assert!(source.read_at(0, &mut out, &stop).is_err());
            assert_eq!(out, [0; 4]);
            assert!(source.read_at(0, &mut out, &stop).is_err());
        }
        let mut source =
            ExactStream::prepare(|_: &AtomicBool| Ok(mock(&[1, 2, 3])), &stop).unwrap();
        stop.store(true, Ordering::Release);
        let mut out = [99; 3];
        assert!(source.read_at(0, &mut out, &stop).is_err());
        assert_eq!(out, [0; 3]);
    }

    #[test]
    fn recent_seek_cache_replays_exact_pcm_without_reopening_and_cold_seek_still_validates() {
        let stop = AtomicBool::new(false);
        let samples: Vec<i16> = (0..700_000).map(|i| (i * 31 % 65521) as i16).collect();
        let opens = Cell::new(0);
        let mut source = ExactStream::prepare(
            |_: &AtomicBool| {
                opens.set(opens.get() + 1);
                Ok(Mock {
                    samples: &samples,
                    position: 0,
                    chunk: 173,
                })
            },
            &stop,
        )
        .unwrap()
        .with_recent_seek_cache()
        .unwrap();
        let mut out = [0; BLOCK];
        let read_at = |source: &mut ExactStream<_, _>, at: usize, out: &mut [i16]| {
            let count = source.read_at(at as u64, out, &stop).unwrap();
            assert_eq!(&out[..count], &samples[at..at + count]);
            assert!(out[count..].iter().all(|&sample| sample == 0));
        };
        read_at(&mut source, 650_000, &mut out);
        assert_eq!(opens.get(), 2);
        assert_eq!(source.history.as_ref().unwrap().retained(), 512 * 1024);
        for at in [429_500, 650_000, 652_000, 430_000, 655_000, 659_096] {
            read_at(&mut source, at, &mut out);
            assert_eq!(opens.get(), 2);
        }
        read_at(&mut source, 0, &mut out);
        assert_eq!(opens.get(), 3);
        read_at(&mut source, samples.len() - 31, &mut out);
        assert_eq!(opens.get(), 3);
        read_at(&mut source, samples.len() - 220_500, &mut out);
        assert_eq!(opens.get(), 3);
        stop.store(true, Ordering::Release);
        assert!(source.read_at(600_000, &mut out, &stop).is_err());
        assert!(source.history.is_none());
        assert!(out.iter().all(|&sample| sample == 0));
    }

    #[test]
    fn long_forward_seek_decodes_every_frame_but_copies_only_useful_pcm() {
        let stop = AtomicBool::new(false);
        let samples: Vec<i16> = (0..2_000_000).map(|i| (i * 73) as i16).collect();
        let report = analyze_report(&mut mock(&samples), &stop).unwrap();
        let mut source = ExactStream::from_verified_report(
            |_: &AtomicBool| {
                Ok(Mock {
                    samples: &samples,
                    position: 0,
                    chunk: 173,
                })
            },
            report.clone(),
            &stop,
        )
        .unwrap()
        .with_recent_seek_cache()
        .unwrap();
        assert_eq!(source.history.as_ref().unwrap().allocated(), 0);
        let mut out = [0; BLOCK];
        let target = 1_900_003;
        assert_eq!(source.read_at(target, &mut out, &stop).unwrap(), BLOCK);
        assert_eq!(out, samples[target as usize..target as usize + BLOCK]);
        assert_eq!(
            source.decoder.as_ref().unwrap().position,
            target as usize + BLOCK
        );
        let history = source.history.as_ref().unwrap();
        assert_eq!(history.retained(), 524_288);
        assert_eq!(history.copied(), 524_288 + BLOCK as u64);
        let first = target + BLOCK as u64 - 524_288;
        assert_eq!(source.read_at(first, &mut out, &stop).unwrap(), BLOCK);
        assert_eq!(out, samples[first as usize..first as usize + BLOCK]);

        // Even discarded prefix PCM must be decoded and checked. A short
        // source fails before the target and leaves no cache or partial PCM.
        let mut short = ExactStream::from_verified_report(
            |_: &AtomicBool| Ok(mock(&samples[..700_000])),
            report,
            &stop,
        )
        .unwrap()
        .with_recent_seek_cache()
        .unwrap();
        out.fill(99);
        assert!(short.read_at(target, &mut out, &stop).is_err());
        assert_eq!(out, [0; BLOCK]);
        assert!(short.history.is_none() && short.decoder.is_none());
    }

    #[test]
    fn rolling_history_matches_uncached_adapter_for_mixed_partitions_and_seeks() {
        let stop = AtomicBool::new(false);
        let samples: Vec<_> = (0..80_000).map(|i| (i * 71) as i16).collect();
        let mut reference =
            ExactStream::prepare(|_: &AtomicBool| Ok(mock(&samples)), &stop).unwrap();
        let mut cached = ExactStream::prepare(|_: &AtomicBool| Ok(mock(&samples)), &stop)
            .unwrap()
            .with_recent_seek_cache()
            .unwrap();
        let mut random = 0x83da52b1u32;
        let mut left = [0; BLOCK];
        let mut right = [0; BLOCK];
        for _ in 0..96 {
            random = random.wrapping_mul(1664525).wrapping_add(1013904223);
            let start = u64::from(random) % (samples.len() as u64 + 1);
            let count = (random as usize % BLOCK) + 1;
            let a = reference.read_at(start, &mut left[..count], &stop).unwrap();
            let b = cached.read_at(start, &mut right[..count], &stop).unwrap();
            assert_eq!(a, b);
            assert_eq!(&left[..count], &right[..count]);
        }
    }

    #[test]
    fn compressed_adapter_obeys_shared_timeline_and_silence() {
        let stop = AtomicBool::new(false);
        let mut source =
            ExactStream::prepare(|_: &AtomicBool| Ok(mock(&[10, 20, 30, 40])), &stop).unwrap();
        let t = Timeline::new(60, source.frames(), 1).unwrap();
        let mut out = [99; 8];
        assert_eq!(
            render_vocal_at(&mut source, t, 42, &mut out, &stop).unwrap(),
            8
        );
        assert_eq!(out, [0, 0, 10, 20, 30, 40, 0, 0]);
        let t = Timeline::new(1, source.frames(), -1).unwrap();
        assert_eq!(
            render_vocal_at(&mut source, t, 0, &mut out, &stop).unwrap(),
            8
        );
        assert_eq!(out, [10, 20, 30, 40, 0, 0, 0, 0]);
    }
}
