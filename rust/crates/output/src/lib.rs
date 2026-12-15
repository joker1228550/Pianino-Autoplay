//! Bounded, single-owner worker for the 44.1 kHz mono preview. A device
//! padding count is a queue estimate, not an acoustic latency measurement.

use pianino_preview::{Preview, RATE};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(windows)]
pub mod wasapi;

const CHUNK: usize = 512;
const MAX_WRITE: usize = CHUNK * 4;
const RAMP: usize = RATE as usize / 200;

/// Each count is in source frames. Successful submit accepts the entire
/// slice. Pause retains queued PCM; reset stops and flushes all pending PCM.
pub trait Sink {
    fn capacity(&self) -> usize;
    fn padding(&self) -> Result<usize, String>;
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String>;
    fn start(&mut self) -> Result<(), String>;
    fn pause(&mut self) -> Result<(), String>;
    fn reset(&mut self) -> Result<(), String>;
}

/// Issue a fresh token for each asynchronous open. Odd tokens are active.
/// The UI must invalidate the token before sending stop to the device worker.
#[derive(Default)]
pub struct StartGate(AtomicU64);

impl StartGate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn request(&self) -> u64 {
        let previous = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                Some(n.wrapping_add(2) | 1)
            })
            .expect("infallible generation update");
        previous.wrapping_add(2) | 1
    }

    pub fn cancel(&self) {
        self.0.fetch_and(!1, Ordering::AcqRel);
    }

    pub fn is_current(&self, id: u64) -> bool {
        id & 1 == 1 && self.0.load(Ordering::Acquire) == id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    Playing,
    Paused,
    Stopped,
    Finished,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub position: u64,
    pub duration: u64,
    pub queued: usize,
}

/// Only the worker advances the source, and only when a free sink slot exists.
/// A pause never rewinds the source or regenerates already submitted frames.
pub trait Source {
    fn duration(&self) -> u64;
    fn begin(&mut self);
    fn rewind(&mut self);
    fn fill(&mut self, dst: &mut [i16]) -> usize;
}

impl Source for Preview<'_> {
    fn duration(&self) -> u64 {
        self.status().duration
    }

    fn begin(&mut self) {
        self.play();
    }

    fn rewind(&mut self) {
        self.stop();
    }

    fn fill(&mut self, dst: &mut [i16]) -> usize {
        self.render(dst)
    }
}

pub type Output<'a, S> = Engine<Preview<'a>, S>;

pub struct Engine<R: Source, S: Sink> {
    source: R,
    sink: S,
    capacity: usize,
    status: Status,
    submitted: u64,
    samples: [i16; CHUNK],
    gain: f32,
    target: f32,
    ramp: usize,
}

impl<R: Source, S: Sink> Engine<R, S> {
    pub fn new(mut source: R, sink: S) -> Result<Self, String> {
        let capacity = sink.capacity();
        if capacity == 0 || capacity > RATE as usize * 2 || sink.padding()? != 0 {
            return Err("invalid output capacity or non-empty initial queue".into());
        }
        source.rewind();
        let duration = source.duration();
        if duration == 0 {
            return Err("empty preview".into());
        }
        Ok(Self {
            source,
            sink,
            capacity,
            status: Status {
                state: State::Ready,
                position: 0,
                duration,
                queued: 0,
            },
            submitted: 0,
            samples: [0; CHUNK],
            gain: 1.0,
            target: 1.0,
            ramp: 0,
        })
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn set_volume(&mut self, percent: u8) -> Result<(), String> {
        if percent > 100 {
            return Err("volume outside 0..100".into());
        }
        let next = f32::from(percent) / 100.0;
        if next != self.target {
            self.target = next;
            if self.submitted == 0 {
                self.gain = self.target;
                self.ramp = 0;
            } else {
                self.ramp = RAMP;
            }
        }
        Ok(())
    }

    fn scale(&mut self, n: usize) {
        if self.ramp == 0 && self.gain == 1.0 {
            return;
        }
        for sample in &mut self.samples[..n] {
            if self.ramp != 0 {
                self.gain += (self.target - self.gain) / self.ramp as f32;
                self.ramp -= 1;
            }
            *sample = (f32::from(*sample) * self.gain).round() as i16;
        }
    }

    fn clean_failure(&mut self) {
        self.status.state = State::Failed;
        self.source.rewind();
        self.status.queued = 0;
        let _ = self.sink.reset();
    }

    fn padding(&self) -> Result<usize, String> {
        if self.sink.capacity() != self.capacity {
            return Err("output capacity changed during playback".into());
        }
        let queued = self.sink.padding()?;
        if queued > self.status.queued {
            return Err("inconsistent output padding".into());
        }
        Ok(queued)
    }

    // A stopped clock cannot consume frames. A disappearing queue during
    // pause must not count as played audio or advance the playlist.
    fn check_frozen(&self) -> Result<(), String> {
        if self.padding()? != self.status.queued {
            return Err("output lost queued audio while paused".into());
        }
        Ok(())
    }

    fn refresh(&mut self) -> Result<(), String> {
        let queued = self.padding()?;
        self.status.queued = queued;
        self.status.position = self.submitted - queued as u64;
        Ok(())
    }

    /// Bound the live queue to the smaller of the endpoint and 2048 frames.
    /// Successful rendering and pumping use only the preallocated scratch array.
    fn feed(&mut self) -> Result<(), String> {
        let mut room = self.capacity.min(MAX_WRITE) - self.status.queued;
        while room != 0 && self.submitted < self.status.duration {
            let remaining = self.status.duration - self.submitted;
            let count = (room.min(CHUNK) as u64).min(remaining) as usize;
            if self.source.fill(&mut self.samples[..count]) != count {
                return Err("source stopped before the declared end".into());
            }
            self.scale(count);
            self.sink.submit(&self.samples[..count])?;
            self.status.queued += count;
            self.submitted += count as u64;
            room -= count;
        }
        Ok(())
    }

    pub fn play(&mut self) -> Result<(), String> {
        self.start_if(|| true).map(|_| ())
    }

    /// Recheck the UI generation at the device boundary, including after
    /// priming. A late open must not start after its command was cancelled.
    pub fn play_guarded(&mut self, gate: &StartGate, id: u64) -> Result<bool, String> {
        self.start_if(|| gate.is_current(id))
    }

    fn start_if(&mut self, allowed: impl Fn() -> bool) -> Result<bool, String> {
        if !allowed() {
            return Ok(false);
        }
        match self.status.state {
            State::Playing => return Ok(true),
            State::Failed => return Err("reopen the failed output".into()),
            State::Paused => {}
            _ => {
                self.submitted = 0;
                self.status.position = 0;
                self.source.rewind();
                self.source.begin();
                self.gain = self.target;
                self.ramp = 0;
            }
        }
        if let Err(e) = self
            .check_frozen()
            .and_then(|()| self.feed())
            .and_then(|()| self.check_frozen())
        {
            self.clean_failure();
            return Err(e);
        }
        if !allowed() {
            self.stop()?;
            return Ok(false);
        }
        // The final buffered frame may have left the device just before pause.
        // In that case let the next pump deliver the single completion event.
        if self.status.queued != 0 {
            if let Err(e) = self.sink.start() {
                self.clean_failure();
                return Err(e);
            }
        }
        self.status.state = State::Playing;
        if !allowed() {
            self.stop()?;
            return Ok(false);
        }
        Ok(true)
    }

    pub fn pause(&mut self) -> Result<(), String> {
        if self.status.state == State::Playing {
            if let Err(e) = self.sink.pause().and_then(|()| self.refresh()) {
                self.clean_failure();
                return Err(e);
            }
            self.status.state = State::Paused;
        }
        Ok(())
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.source.rewind();
        self.submitted = 0;
        self.status.queued = 0;
        self.status.position = 0;
        if let Err(e) = self.sink.reset() {
            self.status.state = State::Failed;
            return Err(e);
        }
        if self.status.state != State::Failed {
            self.status.state = State::Stopped;
        }
        Ok(())
    }

    /// True only for the tick that completes a successful drain. Errors and
    /// user cancellations never advance a playlist.
    pub fn pump(&mut self) -> Result<bool, String> {
        if self.status.state != State::Playing {
            return Ok(false);
        }
        if let Err(e) = self.refresh().and_then(|()| self.feed()) {
            self.clean_failure();
            return Err(e);
        }
        if self.submitted == self.status.duration && self.status.queued == 0 {
            if let Err(e) = self.sink.reset() {
                self.status.state = State::Failed;
                return Err(e);
            }
            self.status.state = State::Finished;
            return Ok(true);
        }
        Ok(false)
    }
}

impl<S: Sink> Engine<Preview<'_>, S> {
    /// Cue an idle, offline-planned audition. No sound is submitted until
    /// play_guarded. Unlike a practice loop, this keeps all release tails.
    pub fn cue(&mut self, position: u64) -> Result<(), String> {
        if self.status.state != State::Ready
            || self.source.monitoring()
            || position >= self.status.duration
        {
            return Err("cannot cue this preview".into());
        }
        self.source.seek(position)?;
        self.source.play();
        self.submitted = position;
        self.status.position = position;
        self.status.state = State::Paused;
        Ok(())
    }

    /// Practice pauses must not replay a previously held live key when the
    /// window regains focus. Reconstruct *only* the backing from the played
    /// cursor. The ordinary preview keeps its exact pending PCM as before.
    pub fn pause_session(&mut self) -> Result<(), String> {
        if self.status.state != State::Playing {
            return Ok(());
        }
        self.pause()?;
        // Zero padding does not imply zero held voices in the source.
        if self.source.monitoring() && self.status.position < self.status.duration {
            let position = self.status.position;
            if let Err(e) = self
                .sink
                .reset()
                .and_then(|()| self.source.seek(position).map_err(String::from))
            {
                self.clean_failure();
                return Err(e);
            }
            self.submitted = position;
            self.status.queued = 0;
            self.source.play();
        }
        Ok(())
    }
}

impl<R: Source, S: Sink> Drop for Engine<R, S> {
    fn drop(&mut self) {
        if matches!(self.status.state, State::Playing | State::Paused) {
            let _ = self.sink.reset();
        }
    }
}
