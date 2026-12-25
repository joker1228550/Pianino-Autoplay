//! B05: isolated, worker-owned vocal render route. Reuses the existing
//! bounded output engine; never opens a default endpoint or emits game keys.
//! The session coordinator will explicitly authorize start after seating.

use super::{
    Timeline, VocalRead,
    fault::{Fault, FaultLog, Faults},
    render_vocal_at,
};
use pianino_output::{DeviceClock, Engine, SeekSource, Sink, Source, StartGate, State, Status};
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

enum DrainFailure {
    Queue,
    Backward,
    Stalled,
}

impl DrainFailure {
    fn message(&self) -> &'static str {
        match self {
            Self::Queue => "Очередь превышает число отправленных кадров.",
            Self::Backward => "Обратное движение очереди PCM.",
            Self::Stalled => "Нет потребления PCM при непустой очереди.",
        }
    }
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
    ) -> Result<(), DrainFailure> {
        let consumed = submitted
            .checked_sub(queued as u64)
            .ok_or(DrainFailure::Queue)?;
        if !running || queued == 0 {
            self.clear();
            return Ok(());
        }
        if let Some((last, since)) = self.anchor.get() {
            if consumed < last {
                return Err(DrainFailure::Backward);
            }
            if consumed == last {
                if now.saturating_duration_since(since) >= DRAIN_TIMEOUT {
                    return Err(DrainFailure::Stalled);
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
    faults: FaultLog,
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
            faults: FaultLog::default(),
        }
    }

    fn padding_for(&self, sink: &S, monitor: bool) -> Result<usize, String> {
        let failure = if monitor {
            Fault::MonitorPadding
        } else {
            Fault::CablePadding
        };
        let queued = self.faults.observe(sink.padding(), failure)?;
        if queued > sink.capacity() {
            self.faults.record(if monitor {
                Fault::MonitorQueueInvariant
            } else {
                Fault::CableQueueInvariant
            });
            return Err("Некорректное заполнение аудиоустройства.".into());
        }
        Ok(queued)
    }

    fn paddings(&self) -> Result<(usize, Option<usize>), String> {
        self.paddings_at(Instant::now())
    }

    fn paddings_at(&self, now: Instant) -> Result<(usize, Option<usize>), String> {
        let vocal = primary_result(self.padding_for(&self.vocal, false))?;
        let monitor = monitor_result(
            self.monitor
                .as_ref()
                .map(|sink| self.padding_for(sink, true))
                .transpose(),
        )?;
        if monitor.is_some_and(|n| vocal.abs_diff(n) > MAX_MONITOR_SKEW) {
            self.faults.record(Fault::RouteSkew);
            return Err("Расхождение очередей вокала и локального монитора.".into());
        }
        if !self.running {
            if let Some((previous_vocal, previous_monitor)) = self.frozen.get() {
                if vocal != previous_vocal {
                    self.faults.record(Fault::CableFrozenQueue);
                    return Err("Основной выход: очередь изменилась на паузе.".into());
                }
                if monitor != previous_monitor {
                    self.faults.record(Fault::MonitorFrozenQueue);
                    return Err("Локальный монитор: очередь изменилась на паузе.".into());
                }
            } else {
                // First observation after both Stop calls have completed.
                self.frozen.set(Some((vocal, monitor)));
            }
        }
        self.observe_drain(&self.vocal_watch, vocal, false, now)?;
        if let Some(queued) = monitor {
            self.observe_drain(&self.monitor_watch, queued, true, now)?;
        }
        Ok((vocal, monitor))
    }

    fn clear_watches(&self) {
        self.vocal_watch.clear();
        self.monitor_watch.clear();
    }

    fn observe_drain(
        &self,
        watch: &DrainWatch,
        queued: usize,
        monitor: bool,
        now: Instant,
    ) -> Result<(), String> {
        let result = watch
            .observe(self.submitted, queued, self.running, now)
            .map_err(|error| {
                let stalled = matches!(error, DrainFailure::Stalled);
                self.faults.record(match (monitor, stalled) {
                    (false, true) => Fault::CableStalled,
                    (false, false) => Fault::CableQueueInvariant,
                    (true, true) => Fault::MonitorStalled,
                    (true, false) => Fault::MonitorQueueInvariant,
                });
                error.message().into()
            });
        if monitor {
            monitor_result(result)
        } else {
            primary_result(result)
        }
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
            self.faults.record(Fault::BufferOverflow);
            return Err("Недостаточно места в аудиобуфере вокала.".into());
        }
        let next = self
            .submitted
            .checked_add(pcm.len() as u64)
            .ok_or_else(|| {
                self.faults.record(Fault::BufferOverflow);
                "Переполнение счётчика PCM."
            })?;
        // Invalidate before the call: a failed operation can have
        // partially changed the endpoint. Only Reset may confirm cleanup.
        self.vocal_reset = false;
        primary_result(self.faults.observe(
            self.vocal.submit_observed(pcm, vocal_queued),
            Fault::CableSubmit,
        ))?;
        if let Some(monitor) = &mut self.monitor {
            self.monitor_reset = false;
            let queued = monitor_queued.ok_or_else(|| {
                self.faults.record(Fault::MonitorQueueInvariant);
                "Нет показания очереди монитора."
            })?;
            monitor_result(
                self.faults
                    .observe(monitor.submit_observed(pcm, queued), Fault::MonitorSubmit),
            )?;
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
        primary_result(self.faults.observe(self.vocal.start(), Fault::CableStart))?;
        if let Some(monitor) = &mut self.monitor {
            self.monitor_reset = false;
            monitor_result(self.faults.observe(monitor.start(), Fault::MonitorStart))?;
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
        both_results(
            self.faults.observe(vocal, Fault::CablePause),
            self.faults.observe(monitor, Fault::MonitorPause),
        )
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
        both_results(
            self.faults.observe(vocal, Fault::CableReset),
            self.faults.observe(monitor, Fault::MonitorReset),
        )?;
        self.submitted = 0;
        Ok(())
    }

    fn needs_idle_reset_on_drop(&self) -> bool {
        !self.vocal_reset || (self.monitor.is_some() && !self.monitor_reset)
    }

    fn clock(&self) -> Result<Option<DeviceClock>, String> {
        primary_result(
            self.faults
                .observe(self.vocal.clock(), Fault::DeviceClockRead),
        )
    }

    fn clock_fault(&self) {
        self.faults.record(Fault::ClockDiscontinuity);
    }
}

/// Cache the first actual vocal frames, rather than the beginning of the
/// shared timeline (which can be entirely silence). Decoder reopening,
/// hash verification and the first PCM packet happen before voice Down.
struct WarmVocal<R> {
    reader: R,
    prefill: [i16; PREFILL],
    prefill_len: usize,
    faults: FaultLog,
}

impl<R: VocalRead> WarmVocal<R> {
    fn prepare(mut reader: R, stop: &AtomicBool, faults: FaultLog) -> Result<Self, String> {
        let mut prefill = [0; PREFILL];
        let prefill_len = reader.frames().min(PREFILL as u64) as usize;
        if stop.load(Ordering::Acquire) {
            return Err("Пустая или отменённая дорожка.".into());
        }
        if prefill_len == 0 {
            faults.record(Fault::SourceInvariant);
            return Err("Пустая или отменённая дорожка.".into());
        }
        let read = reader.read_at(0, &mut prefill[..prefill_len], stop);
        let observed = reader.faults();
        faults.extend(observed);
        let read = read.inspect_err(|_| {
            if !stop.load(Ordering::Acquire) && observed.is_empty() {
                faults.record(Fault::Decoder);
            }
        })?;
        if stop.load(Ordering::Acquire) {
            return Err("Не удалось подготовить начало вокальной дорожки.".into());
        }
        if read != prefill_len {
            faults.record(Fault::SourceInvariant);
            return Err("Не удалось подготовить начало вокальной дорожки.".into());
        }
        Ok(Self {
            reader,
            prefill,
            prefill_len,
            faults,
        })
    }

    fn observe<T>(&self, result: Result<T, String>, stop: &AtomicBool) -> Result<T, String> {
        let observed = self.reader.faults();
        self.faults.extend(observed);
        result.inspect_err(|_| {
            if !stop.load(Ordering::Acquire) && observed.is_empty() {
                self.faults.record(Fault::Decoder);
            }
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

    fn faults(&self) -> Faults {
        self.faults.snapshot().union(self.reader.faults())
    }

    fn frames(&self) -> u64 {
        self.reader.frames()
    }

    fn begin_seek(&mut self, start: u64, stop: &AtomicBool) -> Result<(), String> {
        let result = self.reader.begin_seek(start, stop);
        self.observe(result, stop)?;
        // The initial cache consumed the reader's first frames. After a
        // rebase the reader owns the entire new range, including frame 0.
        self.prefill_len = 0;
        Ok(())
    }

    fn seek_ready(&mut self, stop: &AtomicBool) -> Result<bool, String> {
        let result = self.reader.seek_ready(stop);
        self.observe(result, stop)
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(0);
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        if start > self.frames() || dst.len() > super::BLOCK {
            self.faults.record(Fault::SourceInvariant);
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
            let read = self
                .reader
                .read_at(start + cached as u64, &mut dst[cached..count], stop);
            match self.observe(read, stop) {
                Ok(n) if n == count - cached => {}
                Ok(_) => {
                    dst.fill(0);
                    if !stop.load(Ordering::Acquire) {
                        self.faults.record(Fault::SourceInvariant);
                    }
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
    faults: FaultLog,
}

impl<R: VocalRead> VocalSource<R> {
    fn prepare(
        reader: R,
        timeline: Timeline,
        cancel: Arc<AtomicBool>,
        faults: FaultLog,
    ) -> Result<Self, String> {
        if timeline.vocal_frames != reader.frames() {
            faults.record(Fault::SourceInvariant);
            return Err("Дорожка не соответствует подготовленной шкале.".into());
        }
        let reader = WarmVocal::prepare(reader, &cancel, faults.clone())?;
        Ok(Self {
            reader,
            timeline,
            position: 0,
            cancel,
            faults,
        })
    }

    fn render(&mut self, dst: &mut [i16]) -> Result<usize, String> {
        let result = render_vocal_at(
            &mut self.reader,
            self.timeline,
            self.position,
            dst,
            &self.cancel,
        );
        self.faults.extend(self.reader.faults());
        let n = result.inspect_err(|_| {
            if !self.cancel.load(Ordering::Acquire) && self.faults.snapshot().is_empty() {
                self.faults.record(Fault::SourceInvariant);
            }
        })?;
        self.position += n as u64;
        Ok(n)
    }
}

impl<R: VocalRead> Source for VocalSource<R> {
    fn cancel_pending(&mut self) {
        self.reader.cancel_pending();
    }

    fn check_health(&self) -> Result<(), String> {
        self.reader
            .observe(self.reader.check_health(), &self.cancel)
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

impl<R: VocalRead> SeekSource for VocalSource<R> {
    fn begin_seek(&mut self, position: u64) -> Result<(), String> {
        if position > self.timeline.duration() {
            self.faults.record(Fault::SeekPosition);
            return Err("Позиция вне общей шкалы выступления.".into());
        }
        let vocal = position
            .saturating_sub(self.timeline.vocal_start())
            .min(self.timeline.vocal_frames());
        self.reader.begin_seek(vocal, &self.cancel)?;
        self.position = position;
        Ok(())
    }

    fn seek_ready(&mut self) -> Result<bool, String> {
        self.reader.seek_ready(&self.cancel)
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
    faults: FaultLog,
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
        Self::prepare_with_faults(
            reader,
            timeline,
            vocal,
            monitor,
            gate,
            session,
            cancel,
            FaultLog::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_with_faults(
        reader: R,
        timeline: Timeline,
        vocal: S,
        monitor: Option<S>,
        gate: Arc<StartGate>,
        session: u64,
        cancel: Arc<AtomicBool>,
        faults: FaultLog,
    ) -> Result<Self, String> {
        if !gate.is_current(session) || cancel.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let source = VocalSource::prepare(reader, timeline, Arc::clone(&cancel), faults.clone())?;
        let mut sink = RoutedSink::new(vocal, monitor);
        sink.faults = faults.clone();
        let peak = Rc::clone(&sink.peak);
        let engine = faults.fallback(Engine::new(source, sink))?;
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
            faults,
        })
    }

    pub fn faults(&self) -> Faults {
        self.faults.snapshot()
    }

    fn observe<T>(&self, result: Result<T, String>) -> Result<T, String> {
        if self.live() {
            self.faults.fallback(result)
        } else {
            result
        }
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
        self.observe(self.engine.primary_position())
    }

    pub fn set_fence(&mut self, frame: u64) -> Result<(), String> {
        if !self.live() {
            return Err(CANCELLED.into());
        }
        let result = self.engine.set_fence(frame);
        self.observe(result)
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
        let result = self.engine.check_quiet_health();
        self.observe(result)
    }

    pub fn set_volume(&mut self, percent: u8) -> Result<(), String> {
        let result = self.engine.set_volume(percent);
        self.observe(result)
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
        self.observe(result)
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
        let result = self.engine.pause();
        self.observe(result)?;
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

    /// Reposition only after an ordinary pause. Both endpoint queues are
    /// reset together; source preparation continues on its decoder worker.
    pub fn begin_seek(&mut self, frame: u64, fence: u64) -> Result<(), String> {
        if !self.live() {
            self.stop()?;
            return Err(CANCELLED.into());
        }
        let result = self.engine.seek_paused(frame, fence);
        self.observe(result)?;
        if !self.live() {
            self.stop()?;
            return Err(CANCELLED.into());
        }
        Ok(())
    }

    pub fn poll_seek(&mut self) -> Result<bool, String> {
        if !self.live() {
            self.stop()?;
            return Err(CANCELLED.into());
        }
        let result = self.engine.poll_seek();
        let ready = self.observe(result)?;
        if !self.live() {
            self.stop()?;
            return Err(CANCELLED.into());
        }
        Ok(ready)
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
        self.observe(result)
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.cancel.store(true, Ordering::Release);
        self.faults.fallback(self.engine.stop())
    }
}

impl<R: VocalRead, S: Sink> Drop for VocalOutput<R, S> {
    fn drop(&mut self) {
        // Publish cancellation before releasing the Engine. The Engine
        // owns the one final reset attempt, including a quiet prepared
        // route and an earlier unconfirmed reset. RoutedSink keeps the
        // per-endpoint acknowledgements and fault log. Do not duplicate
        // that attempt here if one endpoint refuses or unwinds again.
        self.cancel.store(true, Ordering::Release);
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
        let faults = FaultLog::default();
        let vocal = faults.observe(route.open_vocal(), Fault::CableOpen)?;
        let monitor = faults.observe(route.open_monitor(), Fault::MonitorOpen)?;
        Self::prepare_with_faults(
            reader, timeline, vocal, monitor, gate, session, cancel, faults,
        )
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
        fail_clock: bool,
        clock: Option<DeviceClock>,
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

        fn clock(&self) -> Result<Option<DeviceClock>, String> {
            let device = self.0.borrow();
            if device.fail_clock {
                Err("fixture private device identifier".into())
            } else {
                Ok(device.clock)
            }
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
    fn terminal_reader_fault_after_render_resets_both_routes_without_submitting_the_block() {
        struct TerminalReader {
            failed: Rc<Cell<bool>>,
            fail_on_read: Rc<Cell<bool>>,
        }

        impl VocalRead for TerminalReader {
            fn frames(&self) -> u64 {
                4096
            }

            fn check_health(&self) -> Result<(), String> {
                if self.failed.get() {
                    Err("fixture asynchronous decoder failure".into())
                } else {
                    Ok(())
                }
            }

            fn read_at(
                &mut self,
                start: u64,
                dst: &mut [i16],
                _: &AtomicBool,
            ) -> Result<usize, String> {
                for (i, sample) in dst.iter_mut().enumerate() {
                    *sample = (start + i as u64 + 1) as i16;
                }
                if self.fail_on_read.replace(false) {
                    self.failed.set(true);
                }
                Ok(dst.len())
            }
        }

        let failed = Rc::new(Cell::new(false));
        let fail_on_read = Rc::new(Cell::new(false));
        let reader = TerminalReader {
            failed: Rc::clone(&failed),
            fail_on_read: Rc::clone(&fail_on_read),
        };
        let vocal = TestSink::new();
        let monitor = TestSink::new();
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut output = VocalOutput::prepare(
            reader,
            Timeline::new(4096, 4096, 0).unwrap(),
            vocal.clone(),
            Some(monitor.clone()),
            gate,
            session,
            Arc::clone(&cancel),
        )
        .unwrap();
        assert!(output.start().unwrap());
        for _ in 0..7 {
            vocal.drain();
            monitor.drain();
            assert!(!output.pump().unwrap());
        }
        // All 2048 initial cached samples have now been submitted exactly
        // once. The next read returns a full block as a background error
        // becomes visible; neither endpoint may accept that new block.
        assert_eq!(vocal.0.borrow().accepted.len(), PREFILL);
        fail_on_read.set(true);
        vocal.drain();
        monitor.drain();
        assert_eq!(
            output.pump().unwrap_err(),
            "fixture asynchronous decoder failure"
        );
        assert!(failed.get());
        assert_eq!(output.status().state, State::Failed);
        assert!(output.faults().contains(Fault::Decoder));
        assert_eq!(output.signal_peak(), 0);
        assert!(!cancel.load(Ordering::Acquire));
        for endpoint in [&vocal, &monitor] {
            let device = endpoint.0.borrow();
            assert_eq!(device.accepted, (1..=PREFILL as i16).collect::<Vec<_>>());
            assert_eq!(device.starts, 1);
            assert_eq!(device.resets, 1);
            assert!(!device.running);
            assert_eq!(device.queue, 0);
        }
        output.stop().unwrap();
        assert!(output.faults().contains(Fault::Decoder));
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
    fn seek_resets_both_routes_and_never_starts_until_explicit_resume() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, cancel) = prepare(&primary, Some(&monitor), None, None);
        output.start().unwrap();
        output.pause().unwrap();
        for frame in [1500, 0, 3000] {
            let before = primary.0.borrow().accepted.len();
            let starts = primary.0.borrow().starts;
            output.begin_seek(frame, 3000).unwrap();
            assert_eq!(primary.0.borrow().queue, 0);
            assert_eq!(monitor.0.borrow().queue, 0);
            assert_eq!(primary.0.borrow().starts, starts);
            assert_eq!(monitor.0.borrow().starts, starts);
            assert_eq!(output.status().state, State::Paused);
            assert_eq!(output.primary_position().unwrap(), frame);
            assert!(!cancel.load(Ordering::Acquire));
            assert!(output.resume().is_err());
            assert!(output.poll_seek().unwrap());
            assert_eq!(primary.0.borrow().accepted.len(), before);
            assert!(output.resume().unwrap());
            if frame < 3000 {
                assert_eq!(primary.0.borrow().accepted[before], (frame + 1) as i16);
                assert_eq!(primary.0.borrow().accepted, monitor.0.borrow().accepted);
                output.pause().unwrap();
            } else {
                assert_eq!(primary.0.borrow().starts, starts);
                assert!(output.pump().unwrap());
                assert_eq!(output.status().state, State::Finished);
                assert_eq!(output.primary_position().unwrap(), 3000);
            }
        }
        assert_eq!(primary.0.borrow().resets, 3);
        assert_eq!(monitor.0.borrow().resets, 3);
        output.stop().unwrap();
    }

    #[test]
    fn seek_negative_offset_lead_positive_silence_and_tails_share_absolute_frames() {
        for offset in [-100, 100] {
            let primary = TestSink::new();
            let gate = Arc::new(StartGate::new());
            let session = gate.request();
            let cancel = Arc::new(AtomicBool::new(false));
            let timeline = Timeline::new(6000, 3000, offset).unwrap();
            let reader = Reader {
                frames: 3000,
                cancel_at: None,
                fail_at: None,
                flag: Arc::clone(&cancel),
            };
            let mut output = VocalOutput::prepare(
                reader,
                timeline,
                primary.clone(),
                None,
                gate,
                session,
                cancel,
            )
            .unwrap();
            output.start().unwrap();
            output.pause().unwrap();
            for frame in [0, timeline.vocal_start() + 1000, timeline.duration() - 100] {
                let before = primary.0.borrow().accepted.len();
                output.begin_seek(frame, timeline.duration()).unwrap();
                assert!(output.poll_seek().unwrap());
                output.resume().unwrap();
                let device = primary.0.borrow();
                let new = &device.accepted[before..];
                for (index, sample) in new.iter().enumerate() {
                    let expected = timeline
                        .vocal_position(frame + index as u64)
                        .map_or(0, |position| (position + 1) as i16);
                    assert_eq!(*sample, expected);
                }
                if offset < 0 && frame == 0 {
                    assert_eq!(new[0], 1);
                    assert_eq!(timeline.midi_start(), 4410);
                }
                drop(device);
                output.pause().unwrap();
            }
        }
    }

    #[test]
    fn seek_failure_or_cancel_cannot_reuse_old_pcm_or_reopen_a_route() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, gate, _) = prepare(&primary, Some(&monitor), None, None);
        assert!(output.begin_seek(1, 3000).is_err());
        output.start().unwrap();
        assert!(output.begin_seek(1, 3000).is_err());
        output.pause().unwrap();
        output.begin_seek(100, 3000).unwrap();
        gate.cancel();
        assert!(output.poll_seek().is_err());
        assert!(!output.resume().unwrap());
        assert_eq!(primary.0.borrow().queue, 0);
        assert_eq!(monitor.0.borrow().queue, 0);
        assert_eq!(primary.0.borrow().starts, 1);

        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
        output.start().unwrap();
        output.pause().unwrap();
        monitor.0.borrow_mut().fail_reset = true;
        assert!(
            output
                .begin_seek(100, 3000)
                .unwrap_err()
                .contains("Локальный монитор")
        );
        assert_eq!(output.status().state, State::Failed);
        assert_eq!(primary.0.borrow().queue, 0);
        assert_eq!(primary.0.borrow().resets, 1);
        assert!(output.poll_seek().is_err());
        monitor.0.borrow_mut().fail_reset = false;
        output.stop().unwrap();
        assert_eq!(primary.0.borrow().resets, 1);
        assert_eq!(monitor.0.borrow().queue, 0);
        assert_eq!(monitor.0.borrow().starts, 1);
    }

    #[test]
    fn seek_prefetched_source_rebases_initial_warm_cache_without_blocking_audio_owner() {
        use super::super::prefetch::PrefetchedVocal;
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        let cancel = Arc::new(AtomicBool::new(false));
        let reader_cancel = Arc::clone(&cancel);
        let reader = PrefetchedVocal::prepare(
            move |_| {
                Ok(Reader {
                    frames: 3000,
                    cancel_at: None,
                    fail_at: None,
                    flag: reader_cancel,
                })
            },
            &cancel,
        )
        .unwrap();
        let timeline = Timeline::new(3000, 3000, 0).unwrap();
        let mut output = VocalOutput::prepare(
            reader,
            timeline,
            primary.clone(),
            Some(monitor.clone()),
            gate,
            session,
            cancel,
        )
        .unwrap();
        output.start().unwrap();
        output.pause().unwrap();
        for frame in [1000, 0, 2800, 0] {
            let before = primary.0.borrow().accepted.len();
            output.begin_seek(frame, timeline.duration()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            while !output.poll_seek().unwrap() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(primary.0.borrow().queue, 0);
            assert_eq!(monitor.0.borrow().queue, 0);
            output.resume().unwrap();
            assert_eq!(primary.0.borrow().accepted[before], (frame + 1) as i16);
            assert_eq!(primary.0.borrow().accepted, monitor.0.borrow().accepted);
            output.pause().unwrap();
        }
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
        let mut source =
            VocalSource::prepare(reader, timeline, cancel, FaultLog::default()).unwrap();
        source.position = 44_098;
        let mut block = [99; 5];
        assert_eq!(source.render(&mut block).unwrap(), 5);
        assert_eq!(block, [0, 0, 1, 2, 3]);
        source.position = 44_100 + PREFILL as u64 - 2;
        assert!(source.render(&mut block).is_err());
        assert_eq!(block, [0; 5]);
        assert!(source.faults.snapshot().contains(Fault::Decoder));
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
            assert!(output.faults().contains(if lose_primary {
                Fault::CableFrozenQueue
            } else {
                Fault::MonitorFrozenQueue
            }));
            assert!(!output.faults().contains(Fault::TransportInvariant));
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
        assert!(route.faults.snapshot().contains(Fault::MonitorStalled));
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
    fn drop_delegates_one_cleanup_to_engine_in_every_transport_state() {
        for mode in ["prepared", "playing", "paused", "finished", "stopped"] {
            let primary = TestSink::new();
            let monitor = TestSink::new();
            let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
            if mode != "prepared" {
                output.start().unwrap();
            }
            match mode {
                "paused" => output.pause().unwrap(),
                "stopped" => output.stop().unwrap(),
                "finished" => {
                    for _ in 0..100 {
                        primary.drain();
                        monitor.drain();
                        if output.pump().unwrap() {
                            break;
                        }
                    }
                    assert_eq!(output.status().state, State::Finished);
                }
                _ => {}
            }
            let cancel = Arc::clone(&output.cancel);
            assert_eq!(
                primary.0.borrow().resets,
                usize::from(matches!(mode, "finished" | "stopped"))
            );
            drop(output);
            assert!(cancel.load(Ordering::Acquire));
            for device in [&primary, &monitor] {
                let device = device.0.borrow();
                assert_eq!(device.resets, 1, "{mode}");
                assert_eq!(device.starts, usize::from(mode != "prepared"));
                assert_eq!(device.queue, 0);
                assert!(!device.running);
            }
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
        assert!(output.faults().is_empty());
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
        output.stop().unwrap();
        assert_eq!(output.faults().iter().collect::<Vec<_>>(), [Fault::Decoder]);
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
            assert_eq!(
                output.faults().iter().collect::<Vec<_>>(),
                [if start {
                    Fault::MonitorStart
                } else {
                    Fault::MonitorSubmit
                }]
            );
        }
    }

    #[test]
    fn typed_faults_keep_original_route_failure_and_later_cleanup_failure() {
        let primary = TestSink::new();
        let monitor = TestSink::new();
        let (mut output, _, _) = prepare(&primary, Some(&monitor), None, None);
        primary.0.borrow_mut().fail_submit = true;
        monitor.0.borrow_mut().fail_reset = true;
        assert!(output.start().is_err());
        let faults = output.faults();
        assert_eq!(
            faults.iter().collect::<Vec<_>>(),
            [Fault::CableSubmit, Fault::MonitorReset]
        );
        monitor.0.borrow_mut().fail_reset = false;
        output.stop().unwrap();
        // Cleanup acknowledgement cannot reopen a terminally failed
        // transport or erase its original route observations.
        assert_eq!(output.status().state, State::Failed);
        assert_eq!(output.faults(), faults);
        assert_eq!(primary.0.borrow().queue, 0);
        assert_eq!(monitor.0.borrow().queue, 0);
    }

    #[test]
    fn typed_clock_observation_separates_read_error_from_guard_discontinuity() {
        for read_error in [false, true] {
            let primary = TestSink::new();
            let (mut output, _, _) = prepare(&primary, None, None, None);
            {
                let mut device = primary.0.borrow_mut();
                device.fail_clock = read_error;
                device.clock = Some(DeviceClock {
                    position: 0,
                    frequency: 0,
                });
            }
            assert!(output.start().is_err());
            output.stop().unwrap();
            assert_eq!(
                output.faults().iter().collect::<Vec<_>>(),
                [if read_error {
                    Fault::DeviceClockRead
                } else {
                    Fault::ClockDiscontinuity
                }]
            );
            assert_eq!(primary.0.borrow().queue, 0);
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
