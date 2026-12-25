//! Local-only vocal audition. The output factory receives the explicit
//! monitor ID, never the cable or a default endpoint. No input backend.

use super::{MonitorRoute, Route, VocalRead};
use pianino_output::{Engine, PumpTick, Sink, Source, StartGate, State, Status};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const CANCELLED: &str = "Предпрослушивание отменено.";

struct Segment<R> {
    reader: Rc<RefCell<R>>,
    start: u64,
    frames: u64,
    position: u64,
    cancel: Arc<AtomicBool>,
}

impl<R: VocalRead> Source for Segment<R> {
    // Engine::stop also runs on a seek, so do not forward terminal
    // cancellation here: the reader is shared with the next segment.
    fn check_health(&self) -> Result<(), String> {
        self.reader.borrow().check_health()
    }

    fn duration(&self) -> u64 {
        self.frames
    }

    fn begin(&mut self) {}

    fn rewind(&mut self) {
        self.position = 0;
    }

    fn fill(&mut self, dst: &mut [i16]) -> usize {
        self.try_fill(dst).unwrap_or(0)
    }

    fn try_fill(&mut self, dst: &mut [i16]) -> Result<usize, String> {
        dst.fill(0);
        if self.cancel.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let count = (self.frames - self.position).min(dst.len() as u64) as usize;
        if count == 0 {
            return Ok(0);
        }
        let n = self.reader.borrow_mut().read_at(
            self.start + self.position,
            &mut dst[..count],
            &self.cancel,
        );
        match n {
            Ok(n) if n == count && !self.cancel.load(Ordering::Acquire) => {
                self.position += n as u64;
                Ok(n)
            }
            Ok(_) => {
                dst.fill(0);
                Err("Дорожка изменилась или воспроизведение отменено.".into())
            }
            Err(error) => {
                dst.fill(0);
                Err(error)
            }
        }
    }
}

/// Reuse a prepared decoder on the same worker when seeking. A seek
/// resets the old sink immediately, but opens a new one only on play.
/// Paused scrubbing neither opens devices nor decodes intermediate
/// positions. Old queued PCM is never played after an acknowledged seek.
pub struct Audition<R: VocalRead, S: Sink, F: FnMut(&str) -> Result<S, String>> {
    reader: Rc<RefCell<R>>,
    engine: Option<Engine<Segment<R>, S>>,
    endpoint: String,
    open: F,
    gate: StartGate,
    generation: u64,
    cancel: Arc<AtomicBool>,
    total: u64,
    start: u64,
    volume: u8,
    paused: bool,
    failed: bool,
}

impl<R: VocalRead, S: Sink, F: FnMut(&str) -> Result<S, String>> Audition<R, S, F> {
    pub fn new(
        reader: R,
        route: &Route,
        volume: u8,
        cancel: Arc<AtomicBool>,
        open: F,
    ) -> Result<Self, String> {
        let monitor = MonitorRoute::new(route.monitor(), Some(route.vocal()))?;
        Self::new_monitor(reader, &monitor, volume, cancel, open)
    }

    pub fn new_monitor(
        reader: R,
        route: &MonitorRoute,
        volume: u8,
        cancel: Arc<AtomicBool>,
        open: F,
    ) -> Result<Self, String> {
        let total = reader.frames();
        if total == 0 || volume > 100 {
            return Err("Некорректные параметры предпрослушивания.".into());
        }
        let gate = StartGate::new();
        let generation = gate.request();
        Ok(Self {
            reader: Rc::new(RefCell::new(reader)),
            engine: None,
            endpoint: route.endpoint().to_owned(),
            open,
            gate,
            generation,
            cancel,
            total,
            start: 0,
            volume,
            paused: false,
            failed: false,
        })
    }

    fn live(&self) -> Result<(), String> {
        if self.failed || self.cancel.load(Ordering::Acquire) {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }

    fn reset(&mut self) -> Result<(), String> {
        if let Some(engine) = &mut self.engine
            && let Err(error) = engine.stop()
        {
            self.failed = true;
            return Err(error);
        }
        self.engine = None;
        Ok(())
    }

    /// Commit the absolute frame only after confirmed queue cleanup.
    /// Do not open a route until playback is explicitly resumed.
    pub fn seek(&mut self, frame: u64) -> Result<(), String> {
        self.live()?;
        if frame > self.total {
            return Err("Позиция вне вокальной дорожки.".into());
        }
        self.reset()?;
        self.live()?;
        self.start = frame;
        Ok(())
    }

    fn prepare_segment(&mut self) -> Result<(), String> {
        self.live()?;
        let source = Segment {
            reader: Rc::clone(&self.reader),
            start: self.start,
            frames: self.total - self.start,
            position: 0,
            cancel: Arc::clone(&self.cancel),
        };
        let sink = (self.open)(&self.endpoint)?;
        self.live()?;
        let mut engine = Engine::new(source, sink)?;
        engine.set_volume(self.volume)?;
        self.engine = Some(engine);
        Ok(())
    }

    pub fn status(&self) -> Status {
        if let Some(engine) = &self.engine {
            let s = engine.status();
            Status {
                position: self.start + s.position,
                duration: self.total,
                state: if self.failed {
                    State::Failed
                } else if self.paused && s.state == State::Ready {
                    State::Paused
                } else {
                    s.state
                },
                ..s
            }
        } else {
            Status {
                state: if self.failed {
                    State::Failed
                } else if self.start == self.total {
                    State::Finished
                } else if self.paused {
                    State::Paused
                } else {
                    State::Ready
                },
                position: self.start,
                duration: self.total,
                queued: 0,
            }
        }
    }

    pub fn play(&mut self) -> Result<(), String> {
        if self.play_while(|| true)? {
            Ok(())
        } else {
            Err(CANCELLED.into())
        }
    }

    /// A newer cue or pause can arrive during a slow open or cold decode.
    /// If priming is discarded, preserve the previous played cursor.
    pub fn play_while(&mut self, ready: impl Fn() -> bool) -> Result<bool, String> {
        self.live()?;
        if !ready() {
            return Ok(false);
        }
        let before = self.status();
        if before.state == State::Finished {
            return Ok(true);
        }
        if self.engine.is_none()
            && let Err(error) = self.prepare_segment()
        {
            self.failed = true;
            return Err(error);
        }
        let engine = self.engine.as_mut().ok_or("Нет локального аудиовыхода.")?;
        let started =
            engine.play_cancellable_while(&self.gate, self.generation, &self.cancel, ready);
        let started = match started {
            Ok(started) => started,
            Err(error) => {
                self.failed = true;
                return Err(error);
            }
        };
        if !started {
            if self.cancel.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            if engine.status().state == State::Stopped {
                self.engine = None;
                self.start = before.position;
                self.paused = true;
            }
            return Ok(false);
        }
        self.paused = false;
        Ok(true)
    }

    pub fn pause(&mut self) -> Result<(), String> {
        self.live()?;
        if let Some(engine) = &mut self.engine
            && let Err(error) = engine.pause()
        {
            self.failed = true;
            return Err(error);
        }
        self.paused = true;
        Ok(())
    }

    pub fn pump(&mut self) -> Result<bool, String> {
        self.pump_while(|| true)
    }

    pub fn pump_while(&mut self, ready: impl Fn() -> bool) -> Result<bool, String> {
        self.live()?;
        if let Some(engine) = &mut self.engine {
            let result = (|| {
                if engine.status().state == State::Paused {
                    engine.check_quiet_health()?;
                }
                engine.pump_cancellable_while(&self.gate, self.generation, &self.cancel, ready)
            })();
            match result {
                Ok(PumpTick::Idle) => Ok(false),
                Ok(PumpTick::Finished) => Ok(true),
                Ok(PumpTick::Superseded(position)) => {
                    self.start += position;
                    self.engine = None;
                    self.paused = true;
                    Ok(false)
                }
                Err(error) => {
                    self.failed = true;
                    Err(error)
                }
            }
        } else {
            Ok(false)
        }
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.gate.cancel();
        self.cancel.store(true, Ordering::Release);
        self.reset()
    }
}

impl<R: VocalRead, S: Sink, F: FnMut(&str) -> Result<S, String>> Drop for Audition<R, S, F> {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Reader;

    impl VocalRead for Reader {
        fn frames(&self) -> u64 {
            1000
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
            Ok(dst.len())
        }
    }

    #[derive(Default)]
    struct Device {
        queued: usize,
        submitted: Vec<i16>,
        running: bool,
        fail_reset: bool,
        resets: usize,
        fail_submit: bool,
        reset_revokes: Option<Rc<std::cell::Cell<bool>>>,
    }

    #[derive(Clone, Default)]
    struct TestSink(Rc<RefCell<Device>>);

    impl Sink for TestSink {
        fn capacity(&self) -> usize {
            128
        }

        fn padding(&self) -> Result<usize, String> {
            Ok(self.0.borrow().queued)
        }

        fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
            let mut d = self.0.borrow_mut();
            if d.fail_submit {
                return Err("submit refused".into());
            }
            d.queued += pcm.len();
            d.submitted.extend_from_slice(pcm);
            Ok(())
        }

        fn start(&mut self) -> Result<(), String> {
            self.0.borrow_mut().running = true;
            Ok(())
        }

        fn pause(&mut self) -> Result<(), String> {
            self.0.borrow_mut().running = false;
            Ok(())
        }

        fn reset(&mut self) -> Result<(), String> {
            let mut d = self.0.borrow_mut();
            d.resets += 1;
            if d.fail_reset {
                return Err("reset refused".into());
            }
            d.queued = 0;
            d.running = false;
            if let Some(ready) = d.reset_revokes.take() {
                ready.set(false);
            }
            Ok(())
        }
    }

    #[test]
    fn no_monitor_means_no_device_open() {
        let route = Route::new("cable".into(), None).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let result = Audition::<Reader, TestSink, _>::new(Reader, &route, 100, cancel, |_| {
            panic!("unexpected device open")
        });
        assert!(result.is_err());
    }

    #[test]
    fn local_monitor_only_isolated_from_missing_cable_and_default_endpoint() {
        let route = MonitorRoute::new(Some("explicit headphones"), None).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let sink = TestSink::default();
        let mut p = Audition::new_monitor(Reader, &route, 100, cancel, |id| {
            assert_eq!(id, "explicit headphones");
            Ok(sink.clone())
        })
        .unwrap();
        p.play().unwrap();
        assert!(sink.0.borrow().running);
        assert_eq!(sink.0.borrow().submitted[0], 1);
        p.stop().unwrap();
        assert_eq!(sink.0.borrow().queued, 0);
        let route = MonitorRoute::new(Some("disconnected"), None).unwrap();
        let mut p = Audition::<Reader, TestSink, _>::new_monitor(
            Reader,
            &route,
            100,
            Arc::new(AtomicBool::new(false)),
            |id| {
                assert_eq!(id, "disconnected");
                Err("device unavailable".into())
            },
        )
        .unwrap();
        assert_eq!(p.play().unwrap_err(), "device unavailable");
    }

    #[test]
    fn only_monitor_opens_and_seek_resets_queue_before_new_samples() {
        let route = Route::new("cable".into(), Some("speaker".into())).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let sink = TestSink::default();
        let mut opens = 0;
        let mut p = Audition::new(Reader, &route, 100, cancel, |id| {
            assert_eq!(id, "speaker");
            opens += 1;
            Ok(sink.clone())
        })
        .unwrap();
        p.play().unwrap();
        assert_eq!(sink.0.borrow().submitted[0], 1);
        p.pause().unwrap();
        assert_eq!(p.status().state, State::Paused);
        p.seek(500).unwrap();
        assert_eq!(p.status().position, 500);
        assert_eq!(sink.0.borrow().queued, 0);
        p.play().unwrap();
        assert_eq!(sink.0.borrow().submitted[128], 501);
        p.seek(1000).unwrap();
        assert_eq!(p.status().state, State::Finished);
        assert_eq!(sink.0.borrow().queued, 0);
        drop(p);
        assert_eq!(opens, 2);
    }

    #[test]
    fn paused_scrubbing_defers_all_device_opens_and_decoder_reads() {
        use std::cell::Cell;
        let route = Route::new("cable".into(), Some("speaker".into())).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let sink = TestSink::default();
        let opens = Cell::new(0);
        let mut p = Audition::new(Reader, &route, 100, cancel, |id| {
            assert_eq!(id, "speaker");
            opens.set(opens.get() + 1);
            Ok(sink.clone())
        })
        .unwrap();
        p.pause().unwrap();
        for frame in [900, 1, 400, 137, 999] {
            p.seek(frame).unwrap();
            assert_eq!(p.status().state, State::Paused);
            assert_eq!(p.status().position, frame);
            assert_eq!(p.status().queued, 0);
            assert!(!p.pump().unwrap());
            assert_eq!(opens.get(), 0);
            assert!(sink.0.borrow().submitted.is_empty());
        }
        p.play().unwrap();
        assert_eq!(opens.get(), 1);
        assert_eq!(&sink.0.borrow().submitted, &[1000]);
        p.pause().unwrap();
        for frame in [100, 500, 250] {
            p.seek(frame).unwrap();
            assert_eq!(opens.get(), 1);
            assert_eq!(sink.0.borrow().queued, 0);
        }
        p.play().unwrap();
        assert_eq!(opens.get(), 2);
        assert_eq!(sink.0.borrow().submitted[1], 251);
        p.stop().unwrap();
    }

    #[test]
    fn cancellation_and_failed_cleanup_cannot_open_another_endpoint() {
        let route = Route::new("cable".into(), Some("speaker".into())).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let sink = TestSink::default();
        let mut opens = 0;
        let mut p = Audition::new(Reader, &route, 100, Arc::clone(&cancel), |_| {
            opens += 1;
            Ok(sink.clone())
        })
        .unwrap();
        p.play().unwrap();
        sink.0.borrow_mut().fail_reset = true;
        assert!(p.seek(500).is_err());
        assert!(p.play().is_err());
        sink.0.borrow_mut().fail_reset = false;
        p.stop().unwrap();
        assert!(!sink.0.borrow().running);
        assert!(cancel.load(Ordering::Acquire));
        drop(p);
        assert_eq!(opens, 1);
    }

    #[test]
    fn superseded_vocal_start_never_submits_stale_priming_and_retains_cue() {
        use std::cell::Cell;

        struct Interrupted<'a> {
            permit: &'a Cell<bool>,
            first: bool,
        }
        impl VocalRead for Interrupted<'_> {
            fn frames(&self) -> u64 {
                1000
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
                if self.first {
                    self.first = false;
                    self.permit.set(false);
                }
                Ok(dst.len())
            }
        }

        let ready = Cell::new(true);
        let route = MonitorRoute::new(Some("speaker"), None).unwrap();
        let sink = TestSink::default();
        let opens = Cell::new(0);
        let mut output = Audition::new_monitor(
            Interrupted {
                permit: &ready,
                first: true,
            },
            &route,
            100,
            Arc::new(AtomicBool::new(false)),
            |_| {
                opens.set(opens.get() + 1);
                Ok(sink.clone())
            },
        )
        .unwrap();
        output.seek(500).unwrap();
        assert!(!output.play_while(|| ready.get()).unwrap());
        assert_eq!(output.status().position, 500);
        assert_eq!(output.status().state, State::Paused);
        assert!(!sink.0.borrow().running);
        assert!(sink.0.borrow().submitted.is_empty());
        assert_eq!(sink.0.borrow().queued, 0);
        assert_eq!(opens.get(), 1);
        ready.set(true);
        assert!(output.play_while(|| ready.get()).unwrap());
        assert_eq!(sink.0.borrow().submitted[0], 501);
        assert_eq!(opens.get(), 2);
        output.stop().unwrap();
    }

    #[test]
    fn superseded_resume_preserves_consumed_cursor_and_terminal_failure_never_reopens() {
        use std::cell::Cell;

        let route = MonitorRoute::new(Some("speaker"), None).unwrap();
        let sink = TestSink::default();
        let opens = Cell::new(0);
        let mut output = Audition::new_monitor(
            Reader,
            &route,
            100,
            Arc::new(AtomicBool::new(false)),
            |_| {
                opens.set(opens.get() + 1);
                Ok(sink.clone())
            },
        )
        .unwrap();
        output.seek(200).unwrap();
        output.play().unwrap();
        sink.0.borrow_mut().queued = 64;
        output.pause().unwrap();
        assert_eq!(output.status().position, 264);

        let checks = Cell::new(0);
        assert!(
            !output
                .play_while(|| {
                    checks.set(checks.get() + 1);
                    checks.get() < 4
                })
                .unwrap()
        );
        assert!(!sink.0.borrow().running);
        assert_eq!(output.status().position, 264);
        assert_eq!(sink.0.borrow().queued, 0);
        let sent = sink.0.borrow().submitted.len();
        output.play().unwrap();
        assert_eq!(sink.0.borrow().submitted[sent], 265);
        sink.0.borrow_mut().queued = 0;
        sink.0.borrow_mut().fail_submit = true;
        assert_eq!(output.pump().unwrap_err(), "submit refused");
        assert_eq!(output.status().state, State::Failed);
        assert!(output.seek(600).is_err());
        assert!(output.play().is_err());
        assert_eq!(opens.get(), 2);
        output.stop().unwrap();
    }

    #[test]
    fn running_pump_revocation_discards_unsubmitted_pcm_and_resumes_consumed_frame() {
        use std::cell::Cell;

        struct ReaderAfterStart<'a> {
            ready: &'a Cell<bool>,
            interrupt: &'a Cell<bool>,
        }
        impl VocalRead for ReaderAfterStart<'_> {
            fn frames(&self) -> u64 {
                1000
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
                if self.interrupt.replace(false) {
                    self.ready.set(false);
                }
                Ok(dst.len())
            }
        }

        let ready = Cell::new(true);
        let interrupt = Cell::new(false);
        let sink = TestSink::default();
        let opens = Cell::new(0);
        let route = MonitorRoute::new(Some("speaker"), None).unwrap();
        let mut output = Audition::new_monitor(
            ReaderAfterStart {
                ready: &ready,
                interrupt: &interrupt,
            },
            &route,
            100,
            Arc::new(AtomicBool::new(false)),
            |_| {
                opens.set(opens.get() + 1);
                Ok(sink.clone())
            },
        )
        .unwrap();
        output.seek(200).unwrap();
        output.play().unwrap();
        assert_eq!(sink.0.borrow().submitted.len(), 128);
        sink.0.borrow_mut().queued = 64;
        interrupt.set(true);
        assert!(!output.pump_while(|| ready.get()).unwrap());
        assert_eq!(output.status().position, 264);
        assert_eq!(output.status().state, State::Paused);
        assert_eq!(sink.0.borrow().submitted.len(), 128);
        assert!(!sink.0.borrow().running);
        assert_eq!(sink.0.borrow().queued, 0);
        ready.set(true);
        output.play().unwrap();
        assert_eq!(sink.0.borrow().submitted[128], 265);
        assert_eq!(opens.get(), 2);
        output.stop().unwrap();
    }

    #[test]
    fn replacement_during_final_reset_never_reports_old_natural_completion() {
        use std::cell::Cell;

        let ready = Rc::new(Cell::new(true));
        let route = MonitorRoute::new(Some("speaker"), None).unwrap();
        let sink = TestSink::default();
        let mut output = Audition::new_monitor(
            Reader,
            &route,
            100,
            Arc::new(AtomicBool::new(false)),
            |_| Ok(sink.clone()),
        )
        .unwrap();
        output.seek(950).unwrap();
        output.play().unwrap();
        sink.0.borrow_mut().queued = 0;
        sink.0.borrow_mut().reset_revokes = Some(ready.clone());
        assert!(!output.pump_while(|| ready.get()).unwrap());
        assert_eq!(output.status().position, 1000);
        assert!(!sink.0.borrow().running);
        ready.set(true);
        output.seek(500).unwrap();
        output.play().unwrap();
        assert_eq!(sink.0.borrow().submitted[50], 501);
        output.stop().unwrap();
    }

    #[test]
    fn failed_monitor_open_latches_terminal_audition() {
        use std::cell::Cell;

        let opens = Cell::new(0);
        let route = MonitorRoute::new(Some("speaker"), None).unwrap();
        let mut output = Audition::<Reader, TestSink, _>::new_monitor(
            Reader,
            &route,
            100,
            Arc::new(AtomicBool::new(false)),
            |_| {
                opens.set(opens.get() + 1);
                Err("unavailable".into())
            },
        )
        .unwrap();
        assert_eq!(output.play().unwrap_err(), "unavailable");
        assert_eq!(output.status().state, State::Failed);
        assert!(output.play().is_err());
        assert!(output.seek(100).is_err());
        assert_eq!(opens.get(), 1);
        output.stop().unwrap();
    }
}
