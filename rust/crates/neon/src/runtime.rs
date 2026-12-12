//! The UI never owns COM objects or waits for the audio device.
use pianino_midi::Song;
use pianino_output::{Output, Sink, StartGate, State, wasapi::Wasapi};
use pianino_preview::{Preview, RATE, bank::Bank};
use std::cell::Cell;
use std::sync::{
    Arc,
    atomic::{
        AtomicU8, AtomicU64,
        Ordering::{AcqRel, Acquire, Release},
    },
    mpsc::{SyncSender, sync_channel},
};
use std::thread::{self, Thread};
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
}
impl Phase {
    pub fn busy(self) -> bool {
        matches!(self, Self::Opening | Self::Playing | Self::Paused)
    }
}

struct Run {
    id: u64,
    snapshot: AtomicU64,
    toggles: AtomicU64,
}
impl Run {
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
            _ => Phase::Error,
        };
        (phase, word >> 8)
    }
}

pub struct Player {
    gate: Arc<StartGate>,
    run: Option<Arc<Run>>,
    worker: Thread,
    tx: SyncSender<Arc<Run>>,
    volume: Arc<AtomicU8>,
    stopped: bool,
}

impl Player {
    pub fn new(song: Song, bank: Bank, simulation: bool) -> Result<Self, String> {
        let (tx, rx) = sync_channel::<Arc<Run>>(1);
        let gate = Arc::new(StartGate::default());
        let volume = Arc::new(AtomicU8::new(65));
        let check = gate.clone();
        let level = volume.clone();
        let handle = thread::Builder::new()
            .name("Neon audio".into())
            .spawn(move || {
                while let Ok(run) = rx.recv() {
                    if !check.is_current(run.id) {
                        continue;
                    }
                    let result = Preview::prepare(&song, &bank)
                        .map_err(String::from)
                        .and_then(|preview| {
                            if simulation {
                                drive(preview, TimedSink::new(), &run, &check, &level)
                            } else {
                                let device = Wasapi::open()?;
                                drive(preview, device, &run, &check, &level)
                            }
                        });
                    if result.is_err() && check.is_current(run.id) {
                        run.publish(Phase::Error, 0);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            worker: handle.thread().clone(),
            tx,
            gate,
            volume,
            run: None,
            stopped: false,
        })
    }
    pub fn read(&self) -> (Phase, u64) {
        self.run.as_ref().map_or(
            (
                if self.stopped {
                    Phase::Stopped
                } else {
                    Phase::Ready
                },
                0,
            ),
            |r| r.read(),
        )
    }
    pub fn volume(&self) -> u8 {
        self.volume.load(Acquire)
    }
    pub fn set_volume(&self, level: u8) {
        self.volume.store(level.min(100), Release);
    }
    pub fn action(&mut self, key: usize) {
        let (phase, _) = self.read();
        match key {
            0 if !phase.busy() => {
                let run = Arc::new(Run {
                    id: self.gate.request(),
                    snapshot: AtomicU64::new(Phase::Opening as u64),
                    toggles: AtomicU64::new(0),
                });
                if self.tx.try_send(run.clone()).is_err() {
                    run.publish(Phase::Error, 0);
                }
                self.run = Some(run);
            }
            1 if matches!(phase, Phase::Playing | Phase::Paused) => {
                if let Some(run) = &self.run {
                    run.toggles.fetch_add(1, AcqRel);
                }
            }
            2 => {
                self.gate.cancel();
                self.run = None;
                self.stopped = true;
            }
            _ => return,
        }
        self.worker.unpark();
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.action(2);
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
        while toggles != pending && gate.is_current(run.id) {
            if out.status().state == State::Playing {
                out.pause()?;
            } else if !out.play_guarded(gate, run.id)? {
                return Ok(());
            }
            toggles += 1;
        }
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
