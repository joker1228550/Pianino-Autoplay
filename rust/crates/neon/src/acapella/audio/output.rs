//! B05: isolated, worker-owned vocal render route. Reuses the existing
//! bounded output engine; never opens a default endpoint or emits game keys.
//! The session coordinator will explicitly authorize start after seating.

use super::{Timeline, VocalRead, render_vocal_at};
use pianino_output::{DeviceClock, Engine, Sink, Source, StartGate, State, Status};
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const PREFILL: usize = 2048;
// Provisional relative device-queue limit (20 ms at 44.1 kHz).
// Fail closed on a diverging monitor rather than silently shift the piano.
const MAX_MONITOR_SKEW: usize = 882;
// A second endpoint can stall with less than 882 queued frames, while
// the primary hardware clock continues. Bound that wait independently.
const DRAIN_TIMEOUT: Duration = Duration::from_millis(250);
const CANCELLED: &str = "Сессия вокала отменена.";

#[derive(Default)]
struct DrainWatch {
    anchor: Cell<Option<(u64, Instant)>>,
}

impl DrainWatch {
    fn clear(&self) {
        self.anchor.set(None);
    }

    fn observe(
        &self,
        submitted: u64,
        queued: usize,
        running: bool,
        now: Instant,
    ) -> Result<(), String> {
        let consumed = submitted
            .checked_sub(queued as u64)
            .ok_or("Очередь превышает число отправленных кадров.")?;
        if !running || queued == 0 {
            self.clear();
            return Ok(());
        }
        if let Some((last, since)) = self.anchor.get() {
            if consumed < last {
                return Err("Обратное движение очереди PCM.".into());
            }
            if consumed == last {
                if now.saturating_duration_since(since) >= DRAIN_TIMEOUT {
                    return Err("Нет потребления PCM при непустой очереди.".into());
                }
                return Ok(());
            }
        }
        self.anchor.set(Some((consumed, now)));
        Ok(())
    }
}

fn primary_result<T>(result: Result<T, String>) -> Result<T, String> {
    result.map_err(|error| format!("Основной выход: {error}"))
}

fn monitor_result<T>(result: Result<T, String>) -> Result<T, String> {
    result.map_err(|error| format!("Локальный монитор: {error}"))
}

fn both_results(primary: Result<(), String>, monitor: Result<(), String>) -> Result<(), String> {
    match (primary_result(primary), monitor_result(monitor)) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
        (Err(primary), Err(monitor)) => Err(format!("{primary}; {monitor}")),
    }
}

fn cleanup_result(
    operation: impl FnOnce() -> Result<(), String>,
    failure: &'static str,
) -> Result<(), String> {
    // Isolate the endpoints individually: unwinding from one must not
    // skip the other's Stop/Reset. Never expose an arbitrary panic payload.
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|_| Err(failure.into()))
}

/// Both endpoints receive exactly the same bounded PCM blocks. Use the
/// maximum queued count and minimum capacity to avoid overrunning either.
/// The conservative cursor controls feeding and draining. The separate
/// primary cursor controls MIDI and is not measured acoustic latency.
struct RoutedSink<S: Sink> {
    vocal: S,
    monitor: Option<S>,
    submitted: u64,
    running: bool,
    vocal_reset: bool,
    monitor_reset: bool,
    peak: Rc<Cell<u16>>,
    vocal_watch: DrainWatch,
    monitor_watch: DrainWatch,
    frozen: Cell<Option<(usize, Option<usize>)>>,
}

impl<S: Sink> RoutedSink<S> {
    fn new(vocal: S, monitor: Option<S>) -> Self {
        Self {
            vocal,
            monitor,
            submitted: 0,
            running: false,
            vocal_reset: false,
            monitor_reset: false,
            peak: Rc::new(Cell::new(0)),
            vocal_watch: DrainWatch::default(),
            monitor_watch: DrainWatch::default(),
            frozen: Cell::new(None),
        }
    }

    fn padding_for(sink: &S) -> Result<usize, String> {
        let queued = sink.padding()?;
        if queued > sink.capacity() {
            return Err("Некорректное заполнение аудиоустройства.".into());
        }
        Ok(queued)
    }

    fn paddings(&self) -> Result<(usize, Option<usize>), String> {
        self.paddings_at(Instant::now())
    }

    fn paddings_at(&self, now: Instant) -> Result<(usize, Option<usize>), String> {
        let vocal = primary_result(Self::padding_for(&self.vocal))?;
        let monitor = monitor_result(self.monitor.as_ref().map(Self::padding_for).transpose())?;
        if monitor.is_some_and(|n| vocal.abs_diff(n) > MAX_MONITOR_SKEW) {
            return Err("Расхождение очередей вокала и локального монитора.".into());
        }
        if !self.running {
            if let Some((previous_vocal, previous_monitor)) = self.frozen.get() {
                if vocal != previous_vocal {
                    return Err("Основной выход: очередь изменилась на паузе.".into());
                }
                if monitor != previous_monitor {
                    return Err("Локальный монитор: очередь изменилась на паузе.".into());
                }
            } else {
                // First observation after both Stop calls have completed.
                self.frozen.set(Some((vocal, monitor)));
            }
        }
        primary_result(
            self.vocal_watch
                .observe(self.submitted, vocal, self.running, now),
        )?;
        if let Some(queued) = monitor {
            monitor_result(
                self.monitor_watch
                    .observe(self.submitted, queued, self.running, now),
            )?;
        }
        Ok((vocal, monitor))
    }

    fn clear_watches(&self) {
        self.vocal_watch.clear();
        self.monitor_watch.clear();
    }
}

impl<S: Sink> Sink for RoutedSink<S> {
    fn capacity(&self) -> usize {
        self.monitor.as_ref().map_or(self.vocal.capacity(), |m| {
            m.capacity().min(self.vocal.capacity())
        })
    }

    fn padding(&self) -> Result<usize, String> {
        let (vocal, monitor) = self.paddings()?;
        Ok(vocal.max(monitor.unwrap_or(0)))
    }

    fn primary_padding(&self) -> Result<usize, String> {
        Ok(self.paddings()?.0)
    }

    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        // Preflight both before a potentially partial external operation.
        // Use each fresh observation again at its own endpoint, rather
        // than querying the same native padding twice per block.
        let (vocal_queued, monitor_queued) = self.paddings()?;
        let queued = vocal_queued.max(monitor_queued.unwrap_or(0));
        if self.capacity().saturating_sub(queued) < pcm.len() {
            return Err("Недостаточно места в аудиобуфере вокала.".into());
        }
        let next = self
            .submitted
            .checked_add(pcm.len() as u64)
            .ok_or("Переполнение счётчика PCM.")?;
        // Invalidate before the call: a failed operation can have
        // partially changed the endpoint. Only Reset may confirm cleanup.
        self.vocal_reset = false;
        primary_result(self.vocal.submit_observed(pcm, vocal_queued))?;
        if let Some(monitor) = &mut self.monitor {
            self.monitor_reset = false;
            let queued = monitor_queued.ok_or("Нет показания очереди монитора.")?;
            monitor_result(monitor.submit_observed(pcm, queued))?;
        }
        // If either write fails, Engine resets BOTH endpoints. Never retry
        // a partially accepted block or redirect it to another device.
        self.submitted = next;
        if !self.running {
            // A stopped endpoint must retain the old frames and every
            // accepted new frame, including during initial priming.
            self.frozen.set(Some((
                vocal_queued + pcm.len(),
                monitor_queued.map(|n| n + pcm.len()),
            )));
        }
        self.peak
            .set(pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0));
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.vocal_reset = false;
        primary_result(self.vocal.start())?;
        if let Some(monitor) = &mut self.monitor {
            self.monitor_reset = false;
            monitor_result(monitor.start())?;
        }
        self.running = true;
        self.frozen.set(None);
        self.clear_watches();
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        if self.running {
            // A device may consume its final frames before Stop returns.
            // Establish the exact pair only after both stops succeed.
            self.frozen.set(None);
        }
        self.running = false;
        self.peak.set(0);
        self.clear_watches();
        let vocal = cleanup_result(
            || self.vocal.pause(),
            "Авария при приостановке аудиовыхода.",
        );
        let monitor = cleanup_result(
            || {
                self.monitor
                    .as_mut()
                    .map(Sink::pause)
                    .transpose()
                    .map(|_| ())
            },
            "Авария при приостановке аудиовыхода.",
        );
        both_results(vocal, monitor)
    }

    fn reset(&mut self) -> Result<(), String> {
        // Attempt every unconfirmed route, even if another disconnected.
        // Never reopen a successfully reset route just to retry the other.
        self.running = false;
        self.frozen.set(None);
        self.peak.set(0);
        self.clear_watches();
        let vocal = if self.vocal_reset {
            Ok(())
        } else {
            let result = cleanup_result(|| self.vocal.reset(), "Авария при очистке аудиовыхода.");
            self.vocal_reset = result.is_ok();
            result
        };
        let monitor = if self.monitor_reset {
            Ok(())
        } else {
            let result = cleanup_result(
                || {
                    self.monitor
                        .as_mut()
                        .map(Sink::reset)
                        .transpose()
                        .map(|_| ())
                },
                "Авария при очистке аудиовыхода.",
            );
            self.monitor_reset = result.is_ok();
            result
        };
        both_results(vocal, monitor)?;
        self.submitted = 0;
        Ok(())
    }

    fn clock(&self) -> Result<Option<DeviceClock>, String> {
        primary_result(self.vocal.clock())
    }
}

/// Cache the first actual vocal frames, rather than the beginning of the
/// shared timeline (which can be entirely silence). Decoder reopening,
/// hash verification and the first PCM packet happen before voice Down.
struct WarmVocal<R> {
    reader: R,
    prefill: [i16; PREFILL],
    prefill_len: usize,
}

impl<R: VocalRead> WarmVocal<R> {
    fn prepare(mut reader: R, stop: &AtomicBool) -> Result<Self, String> {
        let mut prefill = [0; PREFILL];
        let prefill_len = reader.frames().min(PREFILL as u64) as usize;
        if prefill_len == 0 || stop.load(Ordering::Acquire) {
            return Err("Пустая или отменённая дорожка.".into());
        }
        if reader.read_at(0, &mut prefill[..prefill_len], stop)? != prefill_len
            || stop.load(Ordering::Acquire)
        {
            return Err("Не удалось подготовить начало вокальной дорожки.".into());
        }
        Ok(Self {
            reader,
            prefill,
            prefill_len,
        })
    }
}

impl<R: VocalRead> VocalRead for WarmVocal<R> {
    fn cancel_pending(&mut self) {
        self.reader.cancel_pending();
    }

    fn check_health(&self) -> Result<(), String> {
        self.reader.check_health()
    }

    fn frames(&self) -> u64 {
        self.reader.frames()
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(0);
        if start > self.frames() || dst.len() > super::BLOCK || stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let count = (self.frames() - start).min(dst.len() as u64) as usize;
        let cached = (self.prefill_len as u64)
            .saturating_sub(start)
            .min(count as u64) as usize;
        if cached != 0 {
            let at = start as usize;
            dst[..cached].copy_from_slice(&self.prefill[at..at + cached]);
        }
        if cached < count {
            match self
                .reader
                .read_at(start + cached as u64, &mut dst[cached..count], stop)
            {
                Ok(n) if n == count - cached => {}
                Ok(_) => {
                    dst.fill(0);
                    return Err("Вокальная дорожка закончилась раньше расчётной позиции.".into());
                }
                Err(error) => {
                    dst.fill(0);
                    return Err(error);
                }
            }
        }
        if stop.load(Ordering::Acquire) {
            dst.fill(0);
            return Err(CANCELLED.into());
        }
        Ok(count)
    }
}

struct VocalSource<R> {
    reader: WarmVocal<R>,
    timeline: Timeline,
    position: u64,
    cancel: Arc<AtomicBool>,
}

impl<R: VocalRead> VocalSource<R> {
    fn prepare(reader: R, timeline: Timeline, cancel: Arc<AtomicBool>) -> Result<Self, String> {
        if timeline.vocal_frames != reader.frames() {
            return Err("Дорожка не соответствует подготовленной шкале.".into());
        }
        let reader = WarmVocal::prepare(reader, &cancel)?;
        Ok(Self {
            reader,
            timeline,
            position: 0,
            cancel,
        })
    }

    fn render(&mut self, dst: &mut [i16]) -> Result<usize, String> {
        let n = render_vocal_at(
            &mut self.reader,
            self.timeline,
            self.position,
            dst,
            &self.cancel,
        )?;
        self.position += n as u64;
        Ok(n)
    }
}

impl<R: VocalRead> Source for VocalSource<R> {
    fn cancel_pending(&mut self) {
        self.reader.cancel_pending();
    }

    fn check_health(&self) -> Result<(), String> {
        self.reader.check_health()
    }

    fn duration(&self) -> u64 {
        self.timeline.duration()
    }

    fn begin(&mut self) {}

    fn rewind(&mut self) {
        self.position = 0;
    }

    fn fill(&mut self, dst: &mut [i16]) -> usize {
        self.render(dst).unwrap_or(0)
    }

    fn try_fill(&mut self, dst: &mut [i16]) -> Result<usize, String> {
        self.render(dst)
    }
}

/// Own one audio session on its dedicated worker. A stale generation is
/// never reused; a new performance constructs a new VocalOutput. The
/// controller cancels the gate before issuing Stop and releases its keys
/// only via its independent ownership path.
pub struct VocalOutput<R: VocalRead, S: Sink> {
    engine: Engine<VocalSource<R>, RoutedSink<S>>,
    peak: Rc<Cell<u16>>,
    timeline: Timeline,
    gate: Arc<StartGate>,
    session: u64,
    cancel: Arc<AtomicBool>,
}

impl<R: VocalRead, S: Sink> VocalOutput<R, S> {
    pub fn prepare(
        reader: R,
        timeline: Timeline,
        vocal: S,
        monitor: Option<S>,
        gate: Arc<StartGate>,
        session: u64,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        if !gate.is_current(session) || cancel.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let source = VocalSource::prepare(reader, timeline, Arc::clone(&cancel))?;
        let sink = RoutedSink::new(vocal, monitor);
        let peak = Rc::clone(&sink.peak);
        let engine = Engine::new(source, sink)?;
        if !gate.is_current(session) || cancel.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        Ok(Self {
            engine,
            peak,
            timeline,
            gate,
            session,
            cancel,
        })
    }

    pub fn status(&self) -> Status {
        self.engine.status()
    }

    /// Last accepted PCM block after gain. Not the microphone or an
    /// acoustic measurement; queued frames can still be ahead of playback.
    pub fn signal_peak(&self) -> u16 {
        if self.status().state == State::Playing {
            self.peak.get()
        } else {
            0
        }
    }

    pub fn timeline(&self) -> Timeline {
        self.timeline
    }

    pub fn primary_position(&self) -> Result<u64, String> {
        self.engine.primary_position()
    }

    pub fn set_fence(&mut self, frame: u64) -> Result<(), String> {
        if !self.live() {
            return Err(CANCELLED.into());
        }
        self.engine.set_fence(frame)
    }

    pub fn at_fence(&self) -> bool {
        self.engine.at_fence()
    }

    pub fn session(&self) -> u64 {
        self.session
    }

    pub fn current(&self) -> bool {
        self.live()
    }

    pub fn check_quiet_health(&mut self) -> Result<(), String> {
        if !self.live() {
            return Err(CANCELLED.into());
        }
        self.engine.check_quiet_health()
    }

    pub fn set_volume(&mut self, percent: u8) -> Result<(), String> {
        self.engine.set_volume(percent)
    }

    fn live(&self) -> bool {
        self.gate.is_current(self.session) && !self.cancel.load(Ordering::Acquire)
    }

    fn play(&mut self, expected: State) -> Result<bool, String> {
        if !self.live() {
            self.stop()?;
            return Ok(false);
        }
        if self.status().state != expected {
            return Err("Команда не соответствует состоянию вокала.".into());
        }
        let result = self
            .engine
            .play_cancellable(&self.gate, self.session, &self.cancel);
        if !self.live() {
            self.stop()?;
            return Ok(false);
        }
        result
    }

    /// Preparation decodes into a private bounded buffer, never submits PCM.
    /// Only the coordinator's explicit StartTransport calls this method.
    pub fn start(&mut self) -> Result<bool, String> {
        self.play(State::Ready)
    }

    pub fn pause(&mut self) -> Result<(), String> {
        if !self.live() {
            return self.stop();
        }
        self.engine.pause()?;
        if !self.live() {
            self.stop()?;
        }
        Ok(())
    }

    pub fn resume(&mut self) -> Result<bool, String> {
        if self.at_fence() {
            return Err("Сначала завершите ожидаемый аккорд.".into());
        }
        self.play(State::Paused)
    }

    /// Completion is reported once, after all queued audio is drained.
    pub fn pump(&mut self) -> Result<bool, String> {
        if !self.live() {
            self.stop()?;
            return Ok(false);
        }
        let result = self
            .engine
            .pump_cancellable(&self.gate, self.session, &self.cancel);
        if !self.live() {
            self.stop()?;
            return Ok(false);
        }
        result
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.cancel.store(true, Ordering::Release);
        self.engine.stop()
    }
}

impl<R: VocalRead, S: Sink> Drop for VocalOutput<R, S> {
    fn drop(&mut self) {
        // Also retry a previously failed reset; the coordinator must keep
        // its cleanup error visible if the device cannot acknowledge it.
        let _ = self.stop();
    }
}

#[cfg(windows)]
impl<R: VocalRead> VocalOutput<R, pianino_output::wasapi::Wasapi> {
    /// Run on the existing audio worker. Exact IDs only, including on a
    /// failed open; do not use the system default or open a speaker fallback.
    pub fn open_windows(
        reader: R,
        timeline: Timeline,
        route: &super::Route,
        gate: Arc<StartGate>,
        session: u64,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        if !gate.is_current(session) || cancel.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let vocal = route.open_vocal()?;
        let monitor = route.open_monitor()?;
        Self::prepare(reader, timeline, vocal, monitor, gate, session, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    #[derive(Default)]
    struct Device {
        queue: usize,
        accepted: Vec<i16>,
        running: bool,
        starts: usize,
        pauses: usize,
        resets: usize,
        fail_submit: bool,
        fail_reset: bool,
        fail_start: bool,
        panic_pause: bool,
        panic_reset: bool,
        padding_reads: usize,
        observed: Vec<usize>,
    }

    #[derive(Clone)]
    struct TestSink(Rc<RefCell<Device>>);

    impl TestSink {
        fn new() -> Self {
            Self(Rc::new(RefCell::new(Device::default())))
        }

        fn drain(&self) {
            let mut d = self.0.borrow_mut();
            if d.running {
                d.queue = 0;
            }
        }
    }

    impl Sink for TestSink {
        fn capacity(&self) -> usize {
            256
        }

        fn padding(&self) -> Result<usize, String> {
            let mut d = self.0.borrow_mut();
            d.padding_reads += 1;
            Ok(d.queue)
        }

        fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
            let mut d = self.0.borrow_mut();
            if d.fail_submit {
                return Err("fixture device disappeared".into());
            }
            assert!(d.queue + pcm.len() <= 256);
            d.queue += pcm.len();
            d.accepted.extend(pcm);
            Ok(())
        }

        fn submit_observed(&mut self, pcm: &[i16], queued: usize) -> Result<(), String> {
            {
                let mut d = self.0.borrow_mut();
                assert!(d.queue <= queued);
                assert!(queued + pcm.len() <= 256);
                d.observed.push(queued);
            }
            self.submit(pcm)
        }

        fn start(&mut self) -> Result<(), String> {
            let mut d = self.0.borrow_mut();
            if d.fail_start {
                return Err("fixture start failed".into());
            }
            d.running = true;
            d.starts += 1;
            Ok(())
        }

        fn pause(&mut self) -> Result<(), String> {
            let mut d = self.0.borrow_mut();
            d.pauses += 1;
            assert!(!d.panic_pause, "fixture private pause payload");
            d.running = false;
            Ok(())
        }

        fn reset(&mut self) -> Result<(), String> {
            let mut d = self.0.borrow_mut();
            d.resets += 1;
            assert!(!d.panic_reset, "fixture private reset payload");
            if d.fail_reset {
                return Err("fixture reset failed".into());
            }
            d.queue = 0;
            d.running = false;
            Ok(())
        }
    }

    struct Reader {
        frames: u64,
        cancel_at: Option<u64>,
        fail_at: Option<u64>,
        flag: Arc<AtomicBool>,
    }

    impl VocalRead for Reader {
        fn frames(&self) -> u64 {
            self.frames
        }

        fn read_at(
            &mut self,
            start: u64,
            dst: &mut [i16],
            _: &AtomicBool,
        ) -> Result<usize, String> {
            if self.cancel_at.is_some_and(|p| start >= p) {
                self.flag.store(true, Ordering::Release);
            }
            if self.fail_at.is_some_and(|p| start >= p) {
                return Err("fixture decoder error".into());
            }
            assert!(start + dst.len() as u64 <= self.frames);
            for (i, sample) in dst.iter_mut().enumerate() {
                *sample = ((start + i as u64) % 30_000 + 1) as i16;
            }
            Ok(dst.len())
        }
    }

    fn prepare(
        primary: &TestSink,
        monitor: Option<&TestSink>,
        cancel_at: Option<u64>,
        fail_at: Option<u64>,
    ) -> (
        VocalOutput<Reader, TestSink>,
        Arc<StartGate>,
        Arc<AtomicBool>,
    ) {
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        let flag = Arc::new(AtomicBool::new(false));
        let reader = Reader {
            frames: 3000,
            cancel_at,
            fail_at,
            flag: Arc::clone(&flag),
        };
        let timeline = Timeline::new(3000, 3000, 0).unwrap();
        let output = VocalOutput::prepare(
            reader,
            timeline,
            primary.clone(),
            monitor.cloned(),
            Arc::clone(&gate),
            session,
            Arc::clone(&flag),
        )
        .unwrap();
        (output, gate, flag)
    }

    #[test]
    fn explicit_test_opens_only_primary_and_meter_reports_submitted_pcm() {
        use super::super::{Route, test_signal};
        let route = Route::new("cable".into(), Some("monitor".into())).unwrap();
        let sink = TestSink::new();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut output = test_signal::prepare(&route, Arc::clone(&cancel), |id| {
            assert_eq!(id, "cable");
            Ok(sink.clone())
        })
        .unwrap();
        assert!(sink.0.borrow().accepted.is_empty());
        assert_eq!(output.signal_peak(), 0);
        output.start().unwrap();
        assert!(output.signal_peak() > 0 && output.signal_peak() <= 4096);
        output.pause().unwrap();
        assert_eq!(output.signal_peak(), 0);
        output.resume().unwrap();
        for _ in 0..200 {
            sink.drain();
            if output.pump().unwrap() {
                break;
            }
        }
        assert_eq!(output.status().state, State::Finished);
        assert_eq!(
            sink.0.borrow().accepted.len() as u64,
            test_signal::TEST_FRAMES
        );
        assert_eq!(output.signal_peak(), 0);
        output.stop().unwrap();
        assert!(
            test_signal::prepare::<TestSink>(&route, cancel, |_| {
                panic!("cancelled signal must not open an endpoint")
            })
            .is_err()
        );
    }

    #[test]
    fn delayed_vocal_is_warmed_before_start_even_when_timeline_begins_with_silence() {
        let sink = TestSink::new();
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        let cancel = Arc::new(AtomicBool::new(false));
        let timeline = Timeline::new(3000, 3000, 1000).unwrap();
        let reader = Reader {
            frames: 3000,
            cancel_at: None,
            fail_at: Some(0),
            flag: Arc::clone(&cancel),
        };
        let failed = VocalOutput::prepare(
            reader,
            timeline,
            sink.clone(),
            None,
            Arc::clone(&gate),
            session,
            Arc::clone(&cancel),
        );
        assert!(failed.is_err());
        assert!(sink.0.borrow().accepted.is_empty());
        assert_eq!(sink.0.borrow().starts, 0);

        let reader = Reader {
            frames: 3000,
            cancel_at: None,
            fail_at: Some(PREFILL as u64),
            flag: Arc::clone(&cancel),
        };
        let mut source = VocalSource::prepare(reader, timeline, cancel).unwrap();
        source.position = 44_098;
        let mut block = [99; 5];
        assert_eq!(source.render(&mut block).unwrap(), 5);
        assert_eq!(block, [0, 0, 1, 2, 3]);
        source.position = 44_100 + PREFILL as u64 - 2;
        assert!(source.render(&mut block).is_err());
        assert_eq!(block, [0; 5]);
    }

    #[test]
    fn prefill_is_private_pause_preserves_queue_and_both_routes_drain_once() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
        assert_eq!(output.status().state, State::Ready);
        assert!(primary.0.borrow().accepted.is_empty());
        assert!(monitor.0.borrow().accepted.is_empty());
        assert!(output.start().unwrap());
        assert_eq!(primary.0.borrow().queue, 256);
        assert!(output.start().is_err());
        output.pause().unwrap();
        assert_eq!(output.status().state, State::Paused);
        primary.drain();
        monitor.drain();
        assert!(!output.pump().unwrap());
        assert_eq!(primary.0.borrow().queue, 256);
        assert!(output.resume().unwrap());
        assert_eq!(primary.0.borrow().accepted.len(), 256);
        for _ in 0..20 {
            primary.drain();
            monitor.drain();
            if output.pump().unwrap() {
                break;
            }
        }
        assert_eq!(output.status().state, State::Finished);
        assert_eq!(output.status().position, 3000);
        assert!(!output.pump().unwrap());
        let expected: Vec<i16> = (1..=3000).collect();
        assert_eq!(primary.0.borrow().accepted, expected);
        assert_eq!(monitor.0.borrow().accepted, expected);
        assert_eq!(primary.0.borrow().queue, 0);
        assert_eq!(monitor.0.borrow().queue, 0);
    }

    #[test]
    fn route_reuses_individual_padding_without_a_second_read() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let mut route = RoutedSink::new(primary.clone(), Some(monitor.clone()));
        route.submit(&[1; 256]).unwrap();
        route.start().unwrap();
        primary.drain();
        monitor.0.borrow_mut().queue = 128;
        route.submit(&[2; 64]).unwrap();
        assert_eq!(primary.0.borrow().padding_reads, 2);
        assert_eq!(monitor.0.borrow().padding_reads, 2);
        assert_eq!(primary.0.borrow().observed, [0, 0]);
        assert_eq!(monitor.0.borrow().observed, [0, 128]);
        assert_eq!(primary.0.borrow().accepted, monitor.0.borrow().accepted);
        assert!(route.submit(&[3; 65]).is_err());
        assert_eq!(primary.0.borrow().accepted.len(), 320);
        assert_eq!(monitor.0.borrow().accepted.len(), 320);
        route.reset().unwrap();
    }

    #[test]
    fn either_paused_route_losing_one_frame_fails_even_when_max_is_unchanged() {
        for lose_primary in [false, true] {
            let primary = TestSink::new();
            let monitor = TestSink::new();
            let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
            output.start().unwrap();
            output.pause().unwrap();
            let (lost, expected) = if lose_primary {
                (&primary, "Основной выход:")
            } else {
                (&monitor, "Локальный монитор:")
            };
            lost.0.borrow_mut().queue -= 1;
            let error = output.check_quiet_health().unwrap_err();
            assert!(error.starts_with(expected));
            assert_eq!(output.status().state, State::Failed);
            assert_eq!(primary.0.borrow().queue, 0);
            assert_eq!(monitor.0.borrow().queue, 0);
            assert!(output.resume().is_err());
        }
    }

    #[test]
    fn small_stalled_monitor_queue_times_out_even_below_skew_limit() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let mut route = RoutedSink::new(primary.clone(), Some(monitor.clone()));
        route.submit(&[1; 256]).unwrap();
        route.start().unwrap();
        let start = Instant::now();
        assert_eq!(route.paddings_at(start).unwrap(), (256, Some(256)));
        primary.drain();
        assert_eq!(
            route
                .paddings_at(start + DRAIN_TIMEOUT - Duration::from_millis(1))
                .unwrap(),
            (0, Some(256))
        );
        let error = route.paddings_at(start + DRAIN_TIMEOUT).unwrap_err();
        assert!(error.starts_with("Локальный монитор:"));
        route.reset().unwrap();
        assert_eq!(
            route.paddings_at(start + DRAIN_TIMEOUT).unwrap(),
            (0, Some(0))
        );
    }

    #[test]
    fn queue_watch_excludes_explicit_pause_and_accepts_real_progress() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let mut route = RoutedSink::new(primary.clone(), Some(monitor.clone()));
        route.submit(&[1; 256]).unwrap();
        route.start().unwrap();
        let start = Instant::now();
        route.paddings_at(start).unwrap();
        primary.0.borrow_mut().queue = 128;
        monitor.0.borrow_mut().queue = 128;
        route.paddings_at(start + DRAIN_TIMEOUT).unwrap();
        route.pause().unwrap();
        route.paddings_at(start + Duration::from_secs(60)).unwrap();
        route.start().unwrap();
        let resumed = start + Duration::from_secs(61);
        route.paddings_at(resumed).unwrap();
        primary.drain();
        monitor.drain();
        assert_eq!(
            route.paddings_at(resumed + DRAIN_TIMEOUT).unwrap(),
            (0, Some(0))
        );
    }

    #[test]
    fn retry_resets_only_unconfirmed_route_and_new_pcm_invalidates_confirmation() {
        for failed_primary in [false, true] {
            let primary = TestSink::new();
            let monitor = TestSink::new();
            let mut route = RoutedSink::new(primary.clone(), Some(monitor.clone()));
            route.submit(&[1; 256]).unwrap();
            route.start().unwrap();
            let (failed, clean) = if failed_primary {
                (&primary, &monitor)
            } else {
                (&monitor, &primary)
            };
            failed.0.borrow_mut().fail_reset = true;
            assert!(route.reset().is_err());
            assert_eq!(clean.0.borrow().resets, 1);
            assert_eq!(clean.0.borrow().queue, 0);
            // A device that was already flushed may disappear meanwhile.
            // It must not turn a previously confirmed reset into failure.
            clean.0.borrow_mut().fail_reset = true;
            failed.0.borrow_mut().fail_reset = false;
            route.reset().unwrap();
            route.reset().unwrap();
            assert_eq!(clean.0.borrow().resets, 1);
            assert_eq!(failed.0.borrow().resets, 2);
            clean.0.borrow_mut().fail_reset = false;
            route.submit(&[2; 64]).unwrap();
            route.start().unwrap();
            route.reset().unwrap();
            assert_eq!(clean.0.borrow().resets, 2);
            assert_eq!(failed.0.borrow().resets, 3);
        }
    }

    #[test]
    fn simultaneous_reset_failures_identify_both_routes_and_retry_cleans_them() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
        output.start().unwrap();
        primary.0.borrow_mut().fail_reset = true;
        monitor.0.borrow_mut().fail_reset = true;
        let error = output.stop().unwrap_err();
        assert!(error.contains("Основной выход: fixture reset failed"));
        assert!(error.contains("Локальный монитор: fixture reset failed"));
        assert_eq!(primary.0.borrow().resets, 1);
        assert_eq!(monitor.0.borrow().resets, 1);
        primary.0.borrow_mut().fail_reset = false;
        monitor.0.borrow_mut().fail_reset = false;
        output.stop().unwrap();
        assert_eq!(primary.0.borrow().queue, 0);
        assert_eq!(monitor.0.borrow().queue, 0);
        assert!(!output.start().unwrap());
    }

    #[test]
    fn reset_unwind_cleans_other_output_and_retries_only_unconfirmed_route() {
        for panic_primary in [false, true] {
            let primary = TestSink::new();
            let monitor = TestSink::new();
            let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
            output.start().unwrap();
            let (failed, clean, prefix) = if panic_primary {
                (&primary, &monitor, "Основной выход:")
            } else {
                (&monitor, &primary, "Локальный монитор:")
            };
            failed.0.borrow_mut().panic_reset = true;
            let error = output.stop().unwrap_err();
            assert_eq!(error, format!("{prefix} Авария при очистке аудиовыхода."));
            assert_eq!(output.status().state, State::Failed);
            assert_eq!(failed.0.borrow().resets, 1);
            assert_eq!(clean.0.borrow().resets, 1);
            assert_eq!(clean.0.borrow().queue, 0);
            assert!(!clean.0.borrow().running);
            // A panic is never confirmation, even if it happened after a
            // partial native operation. Only that route needs a retry.
            failed.0.borrow_mut().panic_reset = false;
            clean.0.borrow_mut().fail_reset = true;
            output.stop().unwrap();
            output.stop().unwrap();
            assert!(!output.resume().unwrap());
            drop(output);
            assert_eq!(failed.0.borrow().resets, 2);
            assert_eq!(clean.0.borrow().resets, 1);
            assert_eq!(failed.0.borrow().queue, 0);
            assert!(!failed.0.borrow().running);
            assert_eq!(primary.0.borrow().starts, 1);
            assert_eq!(monitor.0.borrow().starts, 1);
        }
    }

    #[test]
    fn pause_unwind_stops_both_routes_and_never_resumes_partial_pause() {
        for panic_primary in [false, true] {
            let primary = TestSink::new();
            let monitor = TestSink::new();
            let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
            output.start().unwrap();
            let (failed, prefix) = if panic_primary {
                (&primary, "Основной выход:")
            } else {
                (&monitor, "Локальный монитор:")
            };
            failed.0.borrow_mut().panic_pause = true;
            let error = output.pause().unwrap_err();
            assert_eq!(
                error,
                format!("{prefix} Авария при приостановке аудиовыхода.")
            );
            assert_eq!(output.status().state, State::Failed);
            assert!(output.resume().is_err());
            drop(output);
            for device in [&primary, &monitor] {
                let device = device.0.borrow();
                assert_eq!(device.pauses, 1);
                assert_eq!(device.resets, 1);
                assert_eq!(device.starts, 1);
                assert_eq!(device.queue, 0);
                assert!(!device.running);
            }
        }
    }

    #[test]
    fn reset_error_and_unwind_keep_both_reasons_and_drop_retries_cleanup() {
        for panic_primary in [false, true] {
            let primary = TestSink::new();
            let monitor = TestSink::new();
            let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
            output.start().unwrap();
            let (panicking, failing) = if panic_primary {
                (&primary, &monitor)
            } else {
                (&monitor, &primary)
            };
            panicking.0.borrow_mut().panic_reset = true;
            failing.0.borrow_mut().fail_reset = true;
            let error = output.stop().unwrap_err();
            let panic_reason = "Авария при очистке аудиовыхода.";
            let failure_reason = "fixture reset failed";
            let (primary_reason, monitor_reason) = if panic_primary {
                (panic_reason, failure_reason)
            } else {
                (failure_reason, panic_reason)
            };
            assert_eq!(
                error,
                format!("Основной выход: {primary_reason}; Локальный монитор: {monitor_reason}")
            );
            assert_eq!(primary.0.borrow().resets, 1);
            assert_eq!(monitor.0.borrow().resets, 1);
            // Drop uses the same guarded retry path. A second unwind must
            // still allow the now healthy independent output to be reset.
            failing.0.borrow_mut().fail_reset = false;
            drop(output);
            assert_eq!(primary.0.borrow().resets, 2);
            assert_eq!(monitor.0.borrow().resets, 2);
            assert_eq!(failing.0.borrow().queue, 0);
            assert!(!failing.0.borrow().running);
        }
    }

    #[test]
    fn slower_monitor_bounds_queue_without_skipping_or_overwriting_pcm() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
        output.start().unwrap();
        primary.drain();
        assert!(!output.pump().unwrap());
        assert_eq!(output.status().position, 0);
        assert_eq!(output.primary_position().unwrap(), 256);
        assert_eq!(primary.0.borrow().accepted.len(), 256);
        monitor.drain();
        assert!(!output.pump().unwrap());
        assert_eq!(output.status().position, 256);
        assert_eq!(primary.0.borrow().accepted.len(), 512);
        assert_eq!(monitor.0.borrow().accepted.len(), 512);
    }

    #[test]
    fn hard_fences_prevent_both_routes_from_queuing_past_waiting_chord() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
        output.set_fence(0).unwrap();
        assert!(output.start().unwrap());
        assert!(output.at_fence());
        assert_eq!(primary.0.borrow().starts, 0);
        assert!(output.resume().is_err());
        assert!(output.set_fence(0).is_err());
        output.set_fence(300).unwrap();
        assert!(output.resume().unwrap());
        assert_eq!(primary.0.borrow().accepted.len(), 256);
        assert!(output.set_fence(200).is_err());
        primary.drain();
        monitor.drain();
        assert!(!output.pump().unwrap());
        assert_eq!(primary.0.borrow().accepted.len(), 300);
        primary.drain();
        assert!(!output.pump().unwrap());
        assert!(!output.at_fence());
        monitor.drain();
        assert!(!output.pump().unwrap());
        assert!(output.at_fence());
        assert_eq!(output.primary_position().unwrap(), 300);
        for _ in 0..100 {
            assert!(!output.pump().unwrap());
            output.check_quiet_health().unwrap();
        }
        assert_eq!(primary.0.borrow().accepted.len(), 300);
        output.set_fence(601).unwrap();
        assert!(output.resume().unwrap());
        for _ in 0..4 {
            primary.drain();
            monitor.drain();
            assert!(!output.pump().unwrap());
        }
        assert!(output.at_fence());
        assert_eq!(primary.0.borrow().accepted.len(), 601);
        assert_eq!(monitor.0.borrow().accepted, primary.0.borrow().accepted);
        let expected: Vec<i16> = (1..=601).collect();
        assert_eq!(primary.0.borrow().accepted, expected);
        output.stop().unwrap();
        assert_eq!(primary.0.borrow().queue, 0);
        assert_eq!(monitor.0.borrow().queue, 0);
    }

    #[test]
    fn stale_generation_cannot_submit_or_start_and_stop_is_session_local() {
        let primary = TestSink::new();
        let (mut output, gate, flag) = prepare(&primary, None, None, None);
        let new = gate.request();
        assert!(!output.start().unwrap());
        assert_eq!(primary.0.borrow().starts, 0);
        assert!(primary.0.borrow().accepted.is_empty());
        assert!(flag.load(Ordering::Acquire));
        assert!(gate.is_current(new));
    }

    #[test]
    fn cancellation_after_prefill_never_submits_newly_decoded_samples() {
        let primary = TestSink::new();
        let (mut output, _, _) = prepare(&primary, None, Some(PREFILL as u64), None);
        output.start().unwrap();
        for _ in 0..12 {
            primary.drain();
            assert!(!output.pump().unwrap());
        }
        assert_eq!(primary.0.borrow().accepted.len(), PREFILL);
        assert_eq!(primary.0.borrow().queue, 0);
        assert!(!primary.0.borrow().running);
    }

    #[test]
    fn decoder_error_propagates_and_clears_both_outputs() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, _) = prepare(&primary, Some(&monitor), None, Some(PREFILL as u64));
        output.start().unwrap();
        let mut observed = None;
        for _ in 0..12 {
            primary.drain();
            monitor.drain();
            if let Err(error) = output.pump() {
                observed = Some(error);
                break;
            }
        }
        assert_eq!(observed.as_deref(), Some("fixture decoder error"));
        assert_eq!(output.status().state, State::Failed);
        assert_eq!(primary.0.borrow().queue, 0);
        assert_eq!(monitor.0.borrow().queue, 0);
        assert!(output.resume().is_err());
    }

    #[test]
    fn partial_route_write_and_failed_start_reset_both_devices() {
        for start in [false, true] {
            let primary = TestSink::new();
            let monitor = TestSink::new();
            let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
            monitor.0.borrow_mut().fail_start = start;
            monitor.0.borrow_mut().fail_submit = !start;
            assert!(output.start().is_err());
            assert_eq!(output.status().state, State::Failed);
            assert_eq!(primary.0.borrow().queue, 0);
            assert_eq!(monitor.0.borrow().queue, 0);
            assert!(!primary.0.borrow().running);
        }
    }

    #[test]
    fn disconnect_does_not_skip_monitor_cleanup_or_enable_restart() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
        output.start().unwrap();
        primary.0.borrow_mut().fail_reset = true;
        assert!(output.stop().is_err());
        assert_eq!(monitor.0.borrow().queue, 0);
        assert!(!monitor.0.borrow().running);
        primary.0.borrow_mut().fail_reset = false;
        assert!(!output.start().unwrap());
        assert_eq!(primary.0.borrow().queue, 0);
        assert!(!primary.0.borrow().running);
    }
}
