//! The UI never owns COM objects. Shutdown briefly waits for worker cleanup.
use crate::hud::CountIn;
use pianino_midi::Song;
use pianino_output::{Output, Sink, StartGate, State, wasapi::Wasapi};
use pianino_preview::{Preview, RATE, bank::Bank};
use std::cell::Cell;
use std::sync::{
    Arc, Mutex,
    atomic::{
        AtomicBool, AtomicU8, AtomicU64,
        Ordering::{AcqRel, Acquire, Release},
    },
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[repr(u8)]
pub enum Phase {
    Ready,
    Opening,
    Playing,
    Paused,
    Stopped,
    Finished,
    Error,
    Stopping,
    CountIn,
    CountPaused,
}
impl Phase {
    pub fn busy(self) -> bool {
        matches!(
            self,
            Self::Opening
                | Self::Playing
                | Self::Paused
                | Self::Stopping
                | Self::CountIn
                | Self::CountPaused
        )
    }
}

struct Run {
    id: u64,
    snapshot: AtomicU64,
    toggles: AtomicU64,
    applied: AtomicU64,
}
impl Run {
    fn new(id: u64) -> Self {
        Self {
            id,
            snapshot: AtomicU64::new(Phase::Opening as u64),
            toggles: AtomicU64::new(0),
            applied: AtomicU64::new(0),
        }
    }

    fn publish(&self, phase: Phase, frame: u64) {
        self.snapshot.store((frame << 8) | phase as u64, Release);
    }
    fn read(&self) -> (Phase, u64) {
        let word = self.snapshot.load(Acquire);
        let phase = match word as u8 {
            0 => Phase::Ready,
            1 => Phase::Opening,
            2 => Phase::Playing,
            3 => Phase::Paused,
            4 => Phase::Stopped,
            5 => Phase::Finished,
            7 => Phase::Stopping,
            _ => Phase::Error,
        };
        (phase, word >> 8)
    }
}

/// Only commands arriving before a device is opened use this slot. A newer
/// request replaces a cancelled one regardless of how long the old open takes.
/// The mixer never acquires this lock.
#[derive(Default)]
struct Mailbox {
    pending: Mutex<Option<Arc<Run>>>,
    closing: AtomicBool,
}
impl Mailbox {
    fn request(&self, run: Arc<Run>) {
        let mut slot = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(run);
    }

    fn take(&self) -> Option<Arc<Run>> {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
}

pub struct Player {
    pub rehearse: bool,
    count: Option<CountIn>,
    idle: Phase,
    gate: Arc<StartGate>,
    run: Option<Arc<Run>>,
    worker: Option<JoinHandle<()>>,
    mailbox: Arc<Mailbox>,
    volume: Arc<AtomicU8>,
}

impl Player {
    pub fn new(song: Song, bank: Bank, simulation: bool, duration: u64) -> Result<Self, String> {
        let mailbox = Arc::new(Mailbox::default());
        let requests = mailbox.clone();
        let gate = Arc::new(StartGate::default());
        let volume = Arc::new(AtomicU8::new(65));
        let check = gate.clone();
        let level = volume.clone();
        let handle = thread::Builder::new()
            .name("Neon audio".into())
            .spawn(move || {
                while !requests.closing.load(Acquire) {
                    let Some(run) = requests.take() else {
                        thread::park();
                        continue;
                    };
                    if !check.is_current(run.id) {
                        run.publish(Phase::Stopped, 0);
                        continue;
                    }
                    let result = Preview::prepare(&song, &bank)
                        .map_err(String::from)
                        .and_then(|mut preview| {
                            preview.pad_to(duration)?;
                            if !check.is_current(run.id) {
                                return Ok(());
                            }
                            if simulation {
                                drive(preview, TimedSink::new(), &run, &check, &level)
                            } else {
                                let opened = Wasapi::open();
                                if !check.is_current(run.id) {
                                    return Ok(());
                                }
                                drive(preview, opened?, &run, &check, &level)
                            }
                        });
                    // A failure to flush an active stream is observable even
                    // after cancellation. A previous run never owns the new UI.
                    if result.is_err() {
                        run.publish(Phase::Error, 0);
                    } else if !check.is_current(run.id) {
                        run.publish(Phase::Stopped, 0);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            rehearse: false,
            count: None,
            idle: Phase::Ready,
            worker: Some(handle),
            mailbox,
            gate,
            volume,
            run: None,
        })
    }

    pub fn read(&self) -> (Phase, u64) {
        if let Some(c) = &self.count {
            return (
                if c.paused() {
                    Phase::CountPaused
                } else {
                    Phase::CountIn
                },
                0,
            );
        }
        let Some(run) = &self.run else {
            return (self.idle, 0);
        };
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return (Phase::Error, 0);
        }
        let (phase, frame) = run.read();
        if !self.gate.is_current(run.id) {
            if phase.busy() {
                return (Phase::Stopping, frame);
            }
            if phase == Phase::Finished {
                return (Phase::Stopped, 0);
            }
        }
        (phase, frame)
    }

    /// A UI snapshot can be stale even if a new toggle has already been
    /// consumed. Load its acknowledgement before rechecking the phase.
    pub fn needs_poll(&self, phase: Phase) -> bool {
        if phase == Phase::Paused {
            return self.run.as_ref().is_some_and(|r| {
                r.applied.load(Acquire) != r.toggles.load(Acquire) || self.read().0 != Phase::Paused
            });
        }
        phase.busy() && phase != Phase::CountPaused
    }

    pub fn volume(&self) -> u8 {
        self.volume.load(Acquire)
    }
    pub fn set_volume(&self, level: u8) {
        self.volume.store(level.min(100), Release);
    }
    fn enqueue(&mut self) {
        let run = Arc::new(Run::new(self.gate.request()));
        self.mailbox.request(run.clone());
        self.run = Some(run);
    }

    // The sole count-in belongs to the transport. Neither HUD nor video can
    // start a second count. The UI timer samples elapsed time, never adds it.
    pub fn tick(&mut self, now: Instant) -> u8 {
        if let Some(c) = &self.count {
            let left = c.seconds(now);
            if left != 0 || c.paused() {
                return left.max(1);
            }
            self.count = None;
            self.enqueue();
            self.wake();
        }
        0
    }

    pub fn action(&mut self, key: usize) {
        self.command(key, Instant::now());
    }

    fn command(&mut self, key: usize, now: Instant) {
        if let Some(c) = &mut self.count {
            match key {
                1 => c.toggle(now),
                2 => {
                    self.count = None;
                    self.run = None;
                    self.idle = Phase::Stopped;
                }
                _ => {}
            }
            return;
        }
        let (phase, _) = self.read();
        match key {
            0 if !phase.busy() || phase == Phase::Stopping => {
                if self.rehearse {
                    self.count = Some(CountIn::start(now));
                    return;
                }
                self.enqueue();
            }
            1 if matches!(phase, Phase::Playing | Phase::Paused) => {
                if let Some(run) = &self.run {
                    run.toggles.fetch_add(1, AcqRel);
                }
            }
            2 if matches!(phase, Phase::Opening | Phase::Playing | Phase::Paused) => {
                self.gate.cancel();
            }
            _ => return,
        }
        self.wake();
    }

    fn wake(&self) {
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.gate.cancel();
        self.mailbox.closing.store(true, Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            // The window has already left its message loop. Give the device
            // owner a chance to reset and release COM even when paused.
            let until = Instant::now() + Duration::from_millis(350);
            while !worker.is_finished() && Instant::now() < until {
                thread::sleep(Duration::from_millis(1));
            }
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
    }
}

fn drive<S: Sink>(
    preview: Preview<'_>,
    sink: S,
    run: &Run,
    gate: &StartGate,
    volume: &AtomicU8,
) -> Result<(), String> {
    let mut out = Output::new(preview, sink)?;
    out.set_volume(volume.load(Acquire))?;
    if !out.play_guarded(gate, run.id)? {
        return Ok(());
    }
    let mut toggles = 0;
    while gate.is_current(run.id) {
        out.set_volume(volume.load(Acquire))?;
        let pending = run.toggles.load(Acquire);
        // Coalesce paired commands that arrived before the next device poll.
        if (toggles ^ pending) & 1 != 0 && gate.is_current(run.id) {
            if out.status().state == State::Playing {
                out.pause()?;
            } else if !out.play_guarded(gate, run.id)? {
                return Ok(());
            }
        }
        toggles = pending;
        if !gate.is_current(run.id) {
            break;
        }
        let done = out.pump()?;
        let s = out.status();
        let phase = match s.state {
            State::Playing => Phase::Playing,
            State::Paused => Phase::Paused,
            State::Finished => Phase::Finished,
            _ => return Err("invalid transport state".into()),
        };
        run.publish(phase, s.position);
        run.applied.store(toggles, Release);
        if done {
            return Ok(());
        }
        if phase == Phase::Paused {
            thread::park()
        } else {
            thread::park_timeout(Duration::from_millis(3))
        }
    }
    out.stop()
}

// Used only by --ci. The normal program never silently switches to a simulated device.
struct TimedSink {
    frames: Cell<usize>,
    start: Cell<Option<Instant>>,
    accounted: Cell<u64>,
}
impl TimedSink {
    fn new() -> Self {
        Self {
            frames: Cell::new(0),
            start: Cell::new(None),
            accounted: Cell::new(0),
        }
    }
}
impl Sink for TimedSink {
    fn capacity(&self) -> usize {
        2048
    }
    fn padding(&self) -> Result<usize, String> {
        if let Some(start) = self.start.get() {
            let now = (start.elapsed().as_nanos() * u128::from(RATE) / 1_000_000_000) as u64;
            let delta = now.saturating_sub(self.accounted.replace(now));
            self.frames
                .set(self.frames.get().saturating_sub(delta as usize));
        }
        Ok(self.frames.get())
    }
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        let n = self.frames.get() + pcm.len();
        if n > self.capacity() {
            return Err("queue overflow".into());
        }
        self.frames.set(n);
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        self.accounted.set(0);
        self.start.set(Some(Instant::now()));
        Ok(())
    }
    fn pause(&mut self) -> Result<(), String> {
        self.padding()?;
        self.start.set(None);
        Ok(())
    }
    fn reset(&mut self) -> Result<(), String> {
        self.frames.set(0);
        self.start.set(None);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A controllable, not-yet-scheduled worker makes the affected
    /// interleavings deterministic without sleeps or a sound device.
    fn fixture() -> Player {
        Player {
            gate: Arc::new(StartGate::new()),
            run: None,
            rehearse: false,
            count: None,
            idle: Phase::Ready,
            worker: None,
            mailbox: Arc::new(Mailbox::default()),
            volume: Arc::new(AtomicU8::new(65)),
        }
    }

    #[test]
    fn cancelled_pending_open_can_be_replaced_before_worker_runs() {
        let mut p = fixture();
        p.action(2);
        assert_eq!(p.read().0, Phase::Ready);
        p.action(0);
        let first = p.run.as_ref().unwrap().clone();
        p.action(2);
        assert_eq!(p.read().0, Phase::Stopping);
        assert!(p.needs_poll(Phase::Stopping));
        p.action(0);
        let last = p.mailbox.take().unwrap();
        assert!(!p.gate.is_current(first.id));
        assert!(p.gate.is_current(last.id));
        assert!(p.mailbox.take().is_none());
        first.publish(Phase::Error, 0);
        assert_eq!(p.read().0, Phase::Opening);
        last.publish(Phase::Finished, 100);
        p.action(2);
        assert_eq!(p.read(), (Phase::Finished, 100));
        p.action(0);
        p.action(2);
        p.mailbox.take().unwrap().publish(Phase::Stopped, 0);
        assert_eq!(p.read(), (Phase::Stopped, 0));
    }

    #[test]
    fn rapid_resume_keeps_polling_until_its_phase_is_observed() {
        let mut p = fixture();
        p.action(0);
        let run = p.mailbox.take().unwrap();
        run.publish(Phase::Playing, 4);
        p.action(1);
        run.publish(Phase::Paused, 8);
        run.applied.store(1, Release);
        assert!(!p.needs_poll(Phase::Paused));
        p.action(1);
        let stale = p.read().0;
        assert_eq!(stale, Phase::Paused);
        assert!(p.needs_poll(stale));
        run.publish(Phase::Playing, 8);
        run.applied.store(2, Release);
        assert!(p.needs_poll(stale));
        p.action(2);
        assert_eq!(p.read(), (Phase::Stopping, 8));
        run.publish(Phase::Error, 0);
        assert_eq!(p.read(), (Phase::Error, 0));
        assert!(!p.needs_poll(Phase::Error));
    }

    #[test]
    fn stopping_in_intro_or_on_its_pause_never_enqueues_audio() {
        for pause in [false, true] {
            let mut p = fixture();
            p.rehearse = true;
            let now = Instant::now();
            p.command(0, now);
            assert_eq!(p.tick(now), 3);
            if pause {
                p.command(1, now);
            }
            p.command(2, now + Duration::from_millis(2_999));
            p.tick(now + Duration::from_secs(100));
            assert!(p.mailbox.take().is_none());
            assert_eq!(p.read(), (Phase::Stopped, 0));
        }
    }

    #[test]
    fn paused_count_in_is_shared_and_enqueues_exactly_once() {
        let mut p = fixture();
        p.rehearse = true;
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        p.command(0, now);
        p.command(0, at(800));
        p.command(1, at(1120));
        assert_eq!(p.tick(at(10_000)), 2);
        assert!(!p.needs_poll(p.read().0));
        assert_eq!(p.read(), (Phase::CountPaused, 0));
        p.command(1, at(10_000));
        assert_eq!(p.tick(at(11_879)), 1);
        assert!(p.mailbox.take().is_none());
        assert_eq!(p.tick(at(11_880)), 0);
        assert_eq!(p.read().0, Phase::Opening);
        assert!(p.mailbox.take().is_some());
        p.tick(at(12_500));
        assert!(p.mailbox.take().is_none());
    }
}
