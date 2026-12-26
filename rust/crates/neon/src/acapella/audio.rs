//! P09 audio primitives: explicit endpoint identity, a shared frame timeline
//! and a bounded native-rate WAV reader. No external audio player or decoder.
//! Compressed sources use the bounded scan/stream adapter. Physical device
//! scheduling and runtime/UI integration remain separate work.

use pianino_output::OperationError;
use pianino_preview::RATE;
use pianino_recognition::{audio::SourceWav, dettato::resample::RangeRate};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(windows)]
pub use pianino_output::wasapi::media::MediaReader;

pub mod analysis;
pub mod audition;
pub mod fault;
pub(crate) mod ogg;
pub mod output;
pub mod prefetch;
pub mod stream;
pub mod test_signal;

const BLOCK: usize = 4096;
/// Existing live-session duration limit, also enforced during preflight.
pub(super) const MAX_PERFORMANCE_FRAMES: u64 = 24 * 3600 * RATE as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeline {
    midi_start: u64,
    midi_frames: u64,
    vocal_start: u64,
    vocal_frames: u64,
    duration: u64,
}

impl Timeline {
    /// The same 44.1 kHz frame grid as the existing musical transport.
    /// Positive offset delays vocal; negative offset delays MIDI, not the
    /// beginning of the vocal file. Round once, never per buffer.
    pub fn new(midi_frames: u64, vocal_frames: u64, offset_ms: i64) -> Result<Self, &'static str> {
        if midi_frames == 0 || vocal_frames == 0 {
            return Err("Выберите непустые MIDI и вокальную дорожку.");
        }
        let delta = (u128::from(offset_ms.unsigned_abs()) * u128::from(RATE) + 500) / 1000;
        let delta = u64::try_from(delta).map_err(|_| "Слишком большое смещение.")?;
        let (midi_start, vocal_start) = if offset_ms < 0 {
            (delta, 0)
        } else {
            (0, delta)
        };
        let midi_end = midi_start
            .checked_add(midi_frames)
            .ok_or("Слишком длинное выступление.")?;
        let vocal_end = vocal_start
            .checked_add(vocal_frames)
            .ok_or("Слишком длинное выступление.")?;
        let duration = midi_end.max(vocal_end);
        if duration > MAX_PERFORMANCE_FRAMES {
            return Err("Общая длительность выступления превышает 24 часа.");
        }
        Ok(Self {
            midi_start,
            midi_frames,
            vocal_start,
            vocal_frames,
            duration,
        })
    }

    /// Explicit clock for a reviewed MIDI-only performance. There is no
    /// silent substitute clip, audio endpoint or vocal synchronization.
    pub fn midi_only(midi_frames: u64) -> Result<Self, &'static str> {
        if midi_frames == 0 || midi_frames > MAX_PERFORMANCE_FRAMES {
            return Err("Некорректная длительность MIDI.");
        }
        Ok(Self {
            midi_start: 0,
            midi_frames,
            vocal_start: 0,
            vocal_frames: 0,
            duration: midi_frames,
        })
    }

    /// MIDI's existing tempo map converts ticks directly to absolute frames;
    /// do not round through floating-point seconds or microseconds first.
    pub fn from_midi(
        song: &pianino_midi::Song,
        vocal_frames: u64,
        offset_ms: i64,
    ) -> Result<Self, &'static str> {
        let midi_frames = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .ok_or("Некорректная длительность MIDI.")?;
        Self::new(midi_frames, vocal_frames, offset_ms)
    }

    pub fn midi_start(self) -> u64 {
        self.midi_start
    }

    pub fn midi_frames(self) -> u64 {
        self.midi_frames
    }

    pub fn vocal_start(self) -> u64 {
        self.vocal_start
    }

    pub fn vocal_frames(self) -> u64 {
        self.vocal_frames
    }

    pub fn duration(self) -> u64 {
        self.duration
    }

    pub fn midi_position(self, frame: u64) -> Option<u64> {
        frame
            .checked_sub(self.midi_start)
            .filter(|&p| p < self.midi_frames)
    }

    pub fn vocal_position(self, frame: u64) -> Option<u64> {
        frame
            .checked_sub(self.vocal_start)
            .filter(|&p| p < self.vocal_frames)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Route {
    vocal: String,
    monitor: Option<String>,
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && !id.contains('\0') && id.encode_utf16().take(4096).count() < 4096
}

/// Local audition carries only its explicitly selected output identity.
/// A missing game cable is allowed; a configured cable can never also be
/// the monitor. No default route or endpoint name-based inference.
#[derive(Debug, PartialEq, Eq)]
pub struct MonitorRoute {
    endpoint: String,
}

impl MonitorRoute {
    pub fn new(monitor: Option<&str>, vocal: Option<&str>) -> Result<Self, &'static str> {
        let endpoint = monitor.ok_or("Выберите отдельный монитор для прослушивания.")?;
        if !valid_id(endpoint) {
            return Err("Выберите доступный локальный монитор.");
        }
        if vocal == Some(endpoint) {
            return Err("Монитор и виртуальный аудиовыход должны различаться.");
        }
        Ok(Self {
            endpoint: endpoint.to_owned(),
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
}

impl Route {
    /// Never fall back to the default audio device. The user must explicitly
    /// choose and test the virtual cable; an endpoint name is not proof.
    pub fn new(vocal: String, monitor: Option<String>) -> Result<Self, &'static str> {
        if !valid_id(&vocal) || monitor.as_deref().is_some_and(|id| !valid_id(id)) {
            return Err("Выберите доступные аудиоустройства.");
        }
        if monitor.as_deref() == Some(vocal.as_str()) {
            return Err("Выберите отдельное устройство для локального прослушивания.");
        }
        Ok(Self { vocal, monitor })
    }

    pub fn vocal(&self) -> &str {
        &self.vocal
    }

    pub fn monitor(&self) -> Option<&str> {
        self.monitor.as_deref()
    }

    /// Check the exact IDs against a fresh active-endpoint snapshot.
    pub fn available(&self, active: &[String]) -> bool {
        self.check_active(active).is_ok()
    }

    /// Distinguish the missing route without exposing its endpoint ID.
    /// A successful enumeration is only a preflight, not proof of sound.
    pub fn check_active(&self, active: &[String]) -> Result<(), &'static str> {
        let vocal = active.contains(&self.vocal);
        let monitor = self.monitor.as_ref().is_none_or(|id| active.contains(id));
        match (vocal, monitor) {
            (true, true) => Ok(()),
            (false, true) => Err("Основной выход недоступен."),
            (true, false) => Err("Локальный монитор недоступен."),
            (false, false) => Err("Основной выход и локальный монитор недоступны."),
        }
    }

    #[cfg(windows)]
    pub fn open_vocal(&self) -> Result<pianino_output::wasapi::Wasapi, String> {
        pianino_output::wasapi::Wasapi::open_endpoint(self.vocal())
    }

    #[cfg(windows)]
    pub fn open_monitor(&self) -> Result<Option<pianino_output::wasapi::Wasapi>, String> {
        self.monitor()
            .map(pianino_output::wasapi::Wasapi::open_endpoint)
            .transpose()
    }
}

pub struct WavVocal {
    source: SourceWav,
    // Keep the exact native 44.1 kHz path free of resampling state.
    rate: Option<RangeRate>,
    converted: Option<Box<[f32; BLOCK]>>,
    pcm: Vec<f32>,
    scratch: Box<[u8; BLOCK * 8]>,
}

fn recognition_error(error: pianino_recognition::operation::OperationError) -> OperationError {
    match error {
        pianino_recognition::operation::OperationError::Cancelled => OperationError::Cancelled,
        pianino_recognition::operation::OperationError::Fault(error) => {
            OperationError::Fault(error)
        }
    }
}

fn wav_error(error: OperationError) -> String {
    match error {
        OperationError::Cancelled => "Воспроизведение вокала отменено.".into(),
        OperationError::Fault(error) => error,
    }
}

impl WavVocal {
    /// Reuse the existing RIFF reader and sinc kernel. Native 44.1 kHz
    /// preserves its original PCM conversion; other accepted rates use
    /// bounded absolute source windows, not a full decoded song.
    pub fn open(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        Self::open_typed(path, stop).map_err(wav_error)
    }

    pub fn open_typed(path: &Path, stop: &AtomicBool) -> Result<Self, OperationError> {
        let source = SourceWav::open_typed(path, stop).map_err(recognition_error)?;
        let rate = if source.rate() == RATE {
            None
        } else {
            Some(
                RangeRate::new_typed(source.rate(), RATE, source.frames(), stop)
                    .map_err(recognition_error)?,
            )
        };
        let capacity = rate.as_ref().map_or(0, RangeRate::window_capacity);
        let mut pcm = Vec::new();
        pcm.try_reserve_exact(capacity)
            .map_err(|_| "Недостаточно памяти для WAV")?;
        pcm.resize(capacity, 0.);
        let converted = rate.as_ref().map(|_| Box::new([0.; BLOCK]));
        Ok(Self {
            source,
            rate,
            converted,
            pcm,
            scratch: Box::new([0; BLOCK * 8]),
        })
    }

    pub fn frames(&self) -> u64 {
        self.rate
            .as_ref()
            .map_or_else(|| self.source.frames(), RangeRate::frames) as u64
    }

    /// Full preflight may read larger native-rate batches. No cache or
    /// inferred container duration may authorize playback. The resampled
    /// path retains the exact absolute sinc conversion for every sample.
    #[cfg(any(windows, test))]
    pub(super) fn native_rate(&self) -> bool {
        self.rate.is_none()
    }

    #[cfg(any(windows, test))]
    pub(super) fn read_native_batch_typed(
        &mut self,
        start: u64,
        dst: &mut [i16],
        scratch: &mut [u8],
        stop: &AtomicBool,
    ) -> Result<(), OperationError> {
        dst.fill(0);
        if !self.native_rate() {
            return Err("Нативный пакет WAV требует частоту 44 100 Гц.".into());
        }
        let start = usize::try_from(start).map_err(|_| "Неверная позиция WAV.")?;
        self.source
            .read_pcm16_into_typed(start, dst, scratch, stop)
            .map_err(recognition_error)
    }

    /// Decode only the requested source range on a worker, never in an audio
    /// callback. Existing reader checks file metadata before/after each read.
    pub fn read_at(
        &mut self,
        start: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, String> {
        self.read_at_typed(start, dst, stop).map_err(wav_error)
    }

    pub fn read_at_typed(
        &mut self,
        start: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        dst.fill(0);
        OperationError::check_stop(stop)?;
        if dst.len() > BLOCK || start > self.frames() {
            return Err("Недопустимый диапазон вокальной дорожки.".into());
        }
        let count = (self.frames() - start).min(dst.len() as u64) as usize;
        if count == 0 {
            return Ok(0);
        }
        let pcm = if let Some(rate) = &self.rate {
            let window = rate.source_window(start as usize, count)?;
            let pcm = &mut self.pcm[..window.len()];
            for (i, part) in pcm.chunks_mut(BLOCK).enumerate() {
                self.source
                    .read_block_into_typed(
                        window.start + i * BLOCK,
                        part,
                        self.scratch.as_mut_slice(),
                        stop,
                    )
                    .map_err(recognition_error)?;
            }
            let converted = &mut self.converted.as_mut().expect("rate buffer")[..count];
            rate.render_typed(start as usize, pcm, converted, stop)
                .map_err(recognition_error)?;
            &converted[..]
        } else {
            self.source
                .read_pcm16_into_typed(
                    start as usize,
                    &mut dst[..count],
                    self.scratch.as_mut_slice(),
                    stop,
                )
                .map_err(recognition_error)?;
            return Ok(count);
        };
        OperationError::check_stop(stop)?;
        for (out, &sample) in dst.iter_mut().zip(pcm.iter()) {
            *out = (sample * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
        }
        if stop.load(Ordering::Acquire) {
            dst.fill(0);
            return Err(OperationError::Cancelled);
        }
        Ok(count)
    }

    /// Render on the same absolute frame grid as compressed sources.
    pub fn render_at(
        &mut self,
        timeline: Timeline,
        frame: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, String> {
        render_vocal_at(self, timeline, frame, dst, stop)
    }
}

/// A source exposes absolute PCM frames, regardless of file encoding.
pub trait VocalRead {
    /// Signal cancellation without waiting for a blocking decoder call.
    /// Ordinary seekable readers have no independent work to cancel.
    fn cancel_pending(&mut self) {}

    /// Join an already stopped producer and retain its actual terminal
    /// fault. The live owner invokes this after audio and key cleanup;
    /// ordinary synchronous readers have no independent worker to join.
    fn finish_pending(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn check_health(&self) -> Result<(), String> {
        Ok(())
    }

    fn check_health_typed(&self) -> Result<(), pianino_output::OperationError> {
        self.check_health().map_err(Into::into)
    }

    /// Bounded typed causes, retained after a terminal source failure.
    /// Ordinary readers are classified at their actual read boundary.
    fn faults(&self) -> fault::Faults {
        fault::Faults::default()
    }

    fn frames(&self) -> u64;

    /// Absolute readers need no work before their next bounded read. A
    /// read-ahead adapter overrides this to discard its old queue and ask
    /// its existing decoder worker for the new range without blocking.
    fn begin_seek(&mut self, start: u64, stop: &AtomicBool) -> Result<(), String> {
        if start > self.frames() || stop.load(Ordering::Acquire) {
            return Err("Недопустимая или отменённая перемотка вокала.".into());
        }
        self.check_health()
    }

    fn seek_ready(&mut self, stop: &AtomicBool) -> Result<bool, String> {
        if stop.load(Ordering::Acquire) {
            return Err("Перемотка вокала отменена.".into());
        }
        self.check_health()?;
        Ok(true)
    }

    fn begin_seek_typed(
        &mut self,
        start: u64,
        stop: &AtomicBool,
    ) -> Result<(), pianino_output::OperationError> {
        self.begin_seek(start, stop).map_err(Into::into)
    }

    fn seek_ready_typed(
        &mut self,
        stop: &AtomicBool,
    ) -> Result<bool, pianino_output::OperationError> {
        self.seek_ready(stop).map_err(Into::into)
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String>;

    fn read_at_typed(
        &mut self,
        start: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, pianino_output::OperationError> {
        self.read_at(start, dst, stop).map_err(Into::into)
    }
}

impl VocalRead for WavVocal {
    fn frames(&self) -> u64 {
        WavVocal::frames(self)
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        WavVocal::read_at(self, start, dst, stop)
    }

    fn read_at_typed(
        &mut self,
        start: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        WavVocal::read_at_typed(self, start, dst, stop)
    }

    fn begin_seek_typed(&mut self, start: u64, stop: &AtomicBool) -> Result<(), OperationError> {
        if start > self.frames() {
            return Err("Недопустимый диапазон вокальной дорожки.".into());
        }
        OperationError::check_stop(stop)
    }

    fn seek_ready_typed(&mut self, stop: &AtomicBool) -> Result<bool, OperationError> {
        OperationError::check_stop(stop)?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "audio/producer_tests.rs"]
mod producer_tests;

/// Render a bounded block on the transport's shared clock. Silence precedes
/// a delayed vocal and follows its end. Errors never leak partial samples.
pub fn render_vocal_at<S: VocalRead + ?Sized>(
    source: &mut S,
    timeline: Timeline,
    frame: u64,
    dst: &mut [i16],
    stop: &AtomicBool,
) -> Result<usize, String> {
    render_vocal_at_typed(source, timeline, frame, dst, stop).map_err(Into::into)
}

pub fn render_vocal_at_typed<S: VocalRead + ?Sized>(
    source: &mut S,
    timeline: Timeline,
    frame: u64,
    dst: &mut [i16],
    stop: &AtomicBool,
) -> Result<usize, pianino_output::OperationError> {
    dst.fill(0);
    pianino_output::OperationError::check_stop(stop)?;
    if dst.len() > BLOCK || timeline.vocal_frames != source.frames() || frame > timeline.duration {
        return Err("Вокальная дорожка не соответствует шкале выступления.".into());
    }
    let count = (timeline.duration - frame).min(dst.len() as u64) as usize;
    let first = frame.max(timeline.vocal_start);
    let end = (frame + count as u64).min(timeline.vocal_start + timeline.vocal_frames);
    if first < end {
        let offset = (first - frame) as usize;
        let n = (end - first) as usize;
        match source.read_at_typed(
            first - timeline.vocal_start,
            &mut dst[offset..offset + n],
            stop,
        ) {
            Ok(actual) if actual == n => {}
            Ok(_) => {
                dst.fill(0);
                return Err("Вокальная дорожка закончилась раньше рассчитанной позиции.".into());
            }
            Err(error) => {
                dst.fill(0);
                return Err(error);
            }
        }
    }
    if stop.load(Ordering::Acquire) {
        dst.fill(0);
        return Err(pianino_output::OperationError::Cancelled);
    }
    Ok(count)
}

#[cfg(test)]
#[path = "audio/native_wav_tests.rs"]
mod native_wav_tests;

#[cfg(test)]
mod tests {
    use super::super::test_fs::TestDir;
    use super::*;
    use std::{fs, path::PathBuf};

    #[test]
    fn offsets_are_rounded_once_and_never_discard_the_first_vocal_sample() {
        let rate = u64::from(RATE);
        let positive = Timeline::new(3 * rate, rate, 1000).unwrap();
        assert_eq!(positive.midi_position(0), Some(0));
        assert_eq!(positive.vocal_position(rate - 1), None);
        assert_eq!(positive.vocal_position(rate), Some(0));
        assert_eq!(positive.vocal_position(2 * rate), None);
        assert_eq!(positive.duration(), 3 * rate);

        let negative = Timeline::new(rate, 3 * rate, -1000).unwrap();
        assert_eq!(negative.vocal_position(0), Some(0));
        assert_eq!(negative.midi_position(rate - 1), None);
        assert_eq!(negative.midi_position(rate), Some(0));
        assert_eq!(negative.duration(), 3 * rate);
        assert_eq!(Timeline::new(1, 1, 1).unwrap().vocal_position(44), Some(0));
        assert_eq!(Timeline::new(1, 1, 5).unwrap().vocal_position(221), Some(0));
    }

    #[test]
    fn long_shared_timeline_has_exact_boundaries_and_checked_overflow() {
        let hour = 3600 * u64::from(RATE);
        let t = Timeline::new(8 * hour, 8 * hour, 17).unwrap();
        for i in 0..1000 {
            let frame = i * 1234567;
            if let Some(vocal) = t.vocal_position(frame) {
                assert_eq!(frame - vocal, 750);
            }
        }
        assert_eq!(t.vocal_position(t.duration() - 1), Some(8 * hour - 1));
        assert_eq!(t.vocal_position(t.duration()), None);
        assert!(Timeline::new(0, 1, 0).is_err());
        assert!(Timeline::new(1, u64::MAX, 1).is_err());
        assert!(Timeline::new(1, 1, i64::MIN).is_err());
    }

    #[test]
    fn all_timeline_constructors_enforce_the_exact_session_bound() {
        let limit = MAX_PERFORMANCE_FRAMES;
        let second = u64::from(RATE);
        assert_eq!(Timeline::new(limit, limit, 0).unwrap().duration(), limit);
        for offset in [-1000, 1000] {
            assert_eq!(
                Timeline::new(limit - second, limit - second, offset)
                    .unwrap()
                    .duration(),
                limit
            );
            assert!(Timeline::new(limit, limit, offset).is_err());
        }
        assert!(Timeline::new(limit + 1, 1, 0).is_err());
        assert!(Timeline::new(1, limit + 1, 0).is_err());
        assert_eq!(Timeline::midi_only(limit).unwrap().duration(), limit);
        assert!(Timeline::midi_only(limit + 1).is_err());
    }

    #[test]
    fn route_never_accepts_default_duplicate_or_disappeared_endpoints() {
        assert!(Route::new(String::new(), None).is_err());
        assert!(Route::new("cable".into(), Some("cable".into())).is_err());
        assert!(Route::new("a\0b".into(), None).is_err());
        let route = Route::new("cable".into(), Some("headphones".into())).unwrap();
        assert_eq!(route.vocal(), "cable");
        assert_eq!(route.monitor(), Some("headphones"));
        assert!(route.available(&["headphones".into(), "cable".into()]));
        assert!(!route.available(&["headphones".into()]));
        assert!(!route.available(&["cable".into()]));
        assert_eq!(
            route.check_active(&["headphones".into()]),
            Err("Основной выход недоступен.")
        );
        assert_eq!(
            route.check_active(&["cable".into()]),
            Err("Локальный монитор недоступен.")
        );
        assert_eq!(
            route.check_active(&[]),
            Err("Основной выход и локальный монитор недоступны.")
        );
        let primary = Route::new("cable".into(), None).unwrap();
        assert_eq!(primary.check_active(&["cable".into()]), Ok(()));
    }

    fn fixture(samples: &[i16]) -> (TestDir, PathBuf, Vec<u8>) {
        let mut bytes = Vec::new();
        pianino_preview::wav::header(&mut bytes, samples.len() as u64).unwrap();
        for sample in samples {
            bytes.extend(sample.to_le_bytes());
        }
        let root = TestDir::new("wav");
        let path = root.file("vocal.wav", &bytes);
        (root, path, bytes)
    }

    #[test]
    fn real_wav_ranges_seek_and_preserve_the_original_file() {
        let samples = [-32768, -1234, -1, 0, 1, 2345, 32767];
        let (_root, file, bytes) = fixture(&samples);
        let stop = AtomicBool::new(false);
        let mut wav = WavVocal::open(&file, &stop).unwrap();
        let mut out = [0; 3];
        assert_eq!(wav.read_at(3, &mut out, &stop).unwrap(), 3);
        assert_eq!(out, [0, 1, 2345]);
        assert_eq!(wav.read_at(0, &mut out, &stop).unwrap(), 3);
        assert_eq!(out, [-32768, -1234, -1]);
        assert_eq!(wav.read_at(6, &mut out, &stop).unwrap(), 1);
        assert_eq!(out[0], 32767);
        assert!(wav.read_at(8, &mut out, &stop).is_err());
        assert!(wav.read_at(0, &mut [0; BLOCK + 1], &stop).is_err());
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }

    #[test]
    fn reusable_wav_buffers_preserve_exact_pcm_across_blocks_and_seeks() {
        let samples: Vec<i16> = (0..BLOCK * 3 + 17)
            .map(|i| (i as i32 * 311 - 32768) as i16)
            .collect();
        let (_root, file, bytes) = fixture(&samples);
        let stop = AtomicBool::new(false);
        let mut wav = WavVocal::open(&file, &stop).unwrap();
        let mut out = [0; BLOCK];
        for at in [0, BLOCK, BLOCK * 2, BLOCK * 3, 137, 0] {
            let count = (samples.len() - at).min(BLOCK);
            assert_eq!(wav.read_at(at as u64, &mut out, &stop).unwrap(), count);
            assert_eq!(&out[..count], &samples[at..at + count]);
            assert!(out[count..].iter().all(|&sample| sample == 0));
        }
        assert_eq!(fs::read(file).unwrap(), bytes);
        stop.store(true, Ordering::Release);
        assert!(wav.read_at(0, &mut out, &stop).is_err());
        assert_eq!(out, [0; BLOCK]);
    }

    #[test]
    fn native_rate_conversion_is_exact_between_scan_and_absolute_seek() {
        let stop = AtomicBool::new(false);
        for rate in [22050u32, 48000, 96000, 192000] {
            let frames = rate / 8;
            let mut bytes = Vec::new();
            pianino_preview::wav::header(&mut bytes, u64::from(frames)).unwrap();
            bytes[24..28].copy_from_slice(&rate.to_le_bytes());
            bytes[28..32].copy_from_slice(&(rate * 2).to_le_bytes());
            for i in 0..frames {
                bytes.extend(((i % 101) as i16 * 20 - 1000).to_le_bytes());
            }
            let root = TestDir::new("resampled");
            let path = root.file("native.wav", &bytes);
            let mut reader = WavVocal::open(&path, &stop).unwrap();
            assert_eq!(reader.frames(), 5512);
            let mut whole = vec![0; reader.frames() as usize];
            for (i, block) in whole.chunks_mut(BLOCK).enumerate() {
                assert_eq!(
                    reader.read_at((i * BLOCK) as u64, block, &stop).unwrap(),
                    block.len()
                );
            }
            assert!(whole.iter().any(|&v| v != 0));
            for at in [0usize, 137, BLOCK - 3, whole.len() - 2] {
                let mut out = [99; 137];
                let n = (whole.len() - at).min(out.len());
                assert_eq!(reader.read_at(at as u64, &mut out, &stop).unwrap(), n);
                assert_eq!(&out[..n], &whole[at..at + n]);
                assert!(out[n..].iter().all(|&v| v == 0));
            }
            stop.store(true, Ordering::Release);
            let mut out = [99; 3];
            assert!(reader.read_at(0, &mut out, &stop).is_err());
            assert_eq!(out, [0; 3]);
            stop.store(false, Ordering::Release);
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
    }

    #[test]
    fn rendering_silence_and_vocal_uses_absolute_transport_frames() {
        let (_root, file, _) = fixture(&[10, 20, 30, 40]);
        let stop = AtomicBool::new(false);
        let mut wav = WavVocal::open(&file, &stop).unwrap();
        let t = Timeline::new(60, wav.frames(), 1).unwrap();
        let mut out = [99; 8];
        assert_eq!(wav.render_at(t, 42, &mut out, &stop).unwrap(), 8);
        assert_eq!(out, [0, 0, 10, 20, 30, 40, 0, 0]);
        assert_eq!(wav.render_at(t, 58, &mut out, &stop).unwrap(), 2);
        assert_eq!(out, [0; 8]);
        let negative = Timeline::new(1, wav.frames(), -1).unwrap();
        assert_eq!(wav.render_at(negative, 0, &mut out, &stop).unwrap(), 8);
        assert_eq!(out, [10, 20, 30, 40, 0, 0, 0, 0]);
        stop.store(true, Ordering::Release);
        assert!(wav.render_at(t, 42, &mut out, &stop).is_err());
        assert_eq!(out, [0; 8]);
    }
}
