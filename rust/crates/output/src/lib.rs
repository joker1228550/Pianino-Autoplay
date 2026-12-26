//! Bounded, single-owner worker for 44.1 kHz mono/stereo preview. A device
//! padding count is a queue estimate, not an acoustic latency measurement.

use pianino_preview::{Preview, RATE};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub mod latency;
pub mod loopback;
pub mod midi_output;
#[cfg(windows)]
pub mod wasapi;

const CHUNK: usize = 512;
const MAX_WRITE: usize = CHUNK * 4;
const RAMP: usize = RATE as usize / 200;

/// An explicit source/session cancellation is distinct from a completed
/// decoder or endpoint failure. Only the boundary which observes the
/// cancellation may produce this variant; a later token cannot reclassify
/// an already returned fault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OperationError {
    Cancelled,
    Fault(String),
}

impl OperationError {
    pub fn check_stop(stop: &AtomicBool) -> Result<(), Self> {
        if stop.load(Ordering::Acquire) {
            Err(Self::Cancelled)
        } else {
            Ok(())
        }
    }
}

impl From<String> for OperationError {
    fn from(error: String) -> Self {
        Self::Fault(error)
    }
}

impl From<&str> for OperationError {
    fn from(error: &str) -> Self {
        Self::Fault(error.into())
    }
}

impl From<OperationError> for String {
    fn from(error: OperationError) -> Self {
        match error {
            OperationError::Cancelled => "Операция звукового выхода отменена.".into(),
            OperationError::Fault(error) => error,
        }
    }
}

/// Each count is in source frames. Successful submit accepts the entire
/// slice. Pause retains queued PCM; reset stops and flushes all pending PCM.
pub trait Sink {
    /// Immutable stream width. PCM slices are interleaved; all capacities,
    /// padding, clocks and submit results continue to count frames.
    fn channels(&self) -> usize {
        1
    }
    fn capacity(&self) -> usize;
    /// Requested owner-worker cadence. The default preserves the established
    /// playback loop; a negotiated small buffer can request a shorter wait.
    fn poll_interval(&self) -> std::time::Duration {
        std::time::Duration::from_millis(3)
    }
    fn padding(&self) -> Result<usize, String>;

    /// For a multi-route sink, identify the primary endpoint separately
    /// from the conservative queue bound used for feeding and draining.
    fn primary_padding(&self) -> Result<usize, String> {
        self.padding()
    }
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String>;

    /// Reuse an actual padding observation from this endpoint's sole owner,
    /// or an upper bound that adds every successful subsequent write.
    /// No intervening reset, unaccounted write or other producer is permitted.
    /// Implementations must still honor capacity and propagate acquisition
    /// failures.
    fn submit_observed(&mut self, pcm: &[i16], queued: usize) -> Result<(), String> {
        let channels = self.channels();
        if !matches!(channels, 1 | 2)
            || !pcm.len().is_multiple_of(channels)
            || self
                .capacity()
                .checked_sub(queued)
                .is_none_or(|room| pcm.len() / channels > room)
        {
            return Err("invalid observed output padding".into());
        }
        self.submit(pcm)
    }

    /// Optional same-owner batch path. `queued_upper` is a conservative
    /// frame count derived from this pass's padding read and all accepted
    /// writes since then. It is NOT a new clock or a consumed-frame estimate.
    /// Only single-producer sinks that can use this bound may opt in; the
    /// default preserves their normal per-packet submission and validation.
    fn submit_bounded(&mut self, pcm: &[i16], _queued_upper: usize) -> Result<(), String> {
        self.submit(pcm)
    }

    fn start(&mut self) -> Result<(), String>;
    fn pause(&mut self) -> Result<(), String>;
    fn reset(&mut self) -> Result<(), String>;

    /// A composite sink may still owe an initial cleanup even in a quiet
    /// transport state. The Engine is the sole final Reset owner; a wrapper
    /// must not also reset from its own destructor. This does not permit
    /// skipping an active or previously unconfirmed Engine reset.
    fn needs_idle_reset_on_drop(&self) -> bool {
        false
    }

    /// Optional hardware clock, sampled on the same worker as padding.
    /// A device that exposes a clock must report failures as errors.
    fn clock(&self) -> Result<Option<DeviceClock>, String> {
        Ok(None)
    }

    /// Optional diagnostics at the exact clock-validation boundary. This
    /// cannot acknowledge or suppress the error and has no effect on the
    /// existing sink/result contract.
    fn clock_fault(&self) {}
}

/// Units are device-specific. Never interpret the raw position as PCM frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceClock {
    pub position: u64,
    pub frequency: u64,
}

#[derive(Default)]
struct ClockGuard {
    anchor: Option<(DeviceClock, Instant)>,
}

impl ClockGuard {
    fn observe(
        &mut self,
        sample: Option<DeviceClock>,
        now: Instant,
        frozen: bool,
    ) -> Result<(), String> {
        let Some(current) = sample else {
            return if self.anchor.is_some() {
                Err("Пропали часы звукового выхода".into())
            } else {
                Ok(())
            };
        };
        if current.frequency == 0 {
            return Err("Нулевая частота часов звукового выхода".into());
        }
        if let Some((last, since)) = self.anchor {
            if current.frequency != last.frequency || current.position < last.position {
                return Err("Изменились часы звукового выхода".into());
            }
            let delta = current.position - last.position;
            if frozen {
                if delta != 0 {
                    return Err("Часы звукового выхода изменились во время паузы".into());
                }
            } else {
                // Bound stalled clocks and large jumps without extrapolating
                // the musical cursor. Use u128 even for byte-based clocks.
                let elapsed = now.saturating_duration_since(since);
                let ns = u128::from(delta) * 1_000_000_000 / u128::from(current.frequency);
                if ns.abs_diff(elapsed.as_nanos()) > Duration::from_millis(100).as_nanos() {
                    return Err("Разрыв часов звукового выхода".into());
                }
                if delta == 0 {
                    return Ok(());
                }
            }
        }
        self.anchor = Some((current, now));
        Ok(())
    }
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

/// The caller may abandon a rendered suffix on a newer command.
/// Superseded carries the consumed frame, after confirmed endpoint cleanup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PumpTick {
    Idle,
    Finished,
    Superseded(u64),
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
    /// Terminal stop/failure notification. A background source can release
    /// queued work here without joining a thread or waiting for codec I/O.
    fn cancel_pending(&mut self) {}

    /// Observe the terminal producer outcome after endpoint cleanup. This
    /// may join a decoder thread; a live input owner must release its keys
    /// before calling Engine::finish_source. Cancellation itself is normal
    /// here, but a completed producer fault must still be returned.
    fn finish_pending(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// A background decoder may fail even when no PCM is being requested.
    /// In-memory sources have no independent health state.
    fn check_health(&self) -> Result<(), String> {
        Ok(())
    }

    fn check_health_typed(&self) -> Result<(), OperationError> {
        self.check_health().map_err(Into::into)
    }

    fn duration(&self) -> u64;
    fn begin(&mut self);
    fn rewind(&mut self);
    fn fill(&mut self, dst: &mut [i16]) -> usize;

    /// File-backed sources can report a decoder or cancellation error
    /// without losing its cause. Existing in-memory previews are unchanged.
    fn try_fill(&mut self, dst: &mut [i16]) -> Result<usize, String> {
        Ok(self.fill(dst))
    }

    fn try_fill_typed(&mut self, dst: &mut [i16]) -> Result<usize, OperationError> {
        self.try_fill(dst).map_err(Into::into)
    }

    /// Optional two-channel source path. Existing mono sources are duplicated
    /// once into both sides in place, without allocations or extra advances.
    /// Return frames, not interleaved sample count.
    fn try_fill_stereo(&mut self, dst: &mut [i16]) -> Result<usize, String> {
        if !dst.len().is_multiple_of(2) {
            return Err("stereo output requires complete frames".into());
        }
        let frames = dst.len() / 2;
        let count = self.try_fill(&mut dst[..frames])?;
        if count > frames {
            return Err("source returned too many frames".into());
        }
        for i in (0..count).rev() {
            let sample = dst[i];
            dst[i * 2] = sample;
            dst[i * 2 + 1] = sample;
        }
        dst[count * 2..].fill(0);
        Ok(count)
    }

    fn try_fill_stereo_typed(&mut self, dst: &mut [i16]) -> Result<usize, OperationError> {
        // Preserve custom stereo renderers. A cancellable source overrides
        // this alongside its mono path if it supports stereo output.
        self.try_fill_stereo(dst).map_err(Into::into)
    }
}

/// Optional, nonterminal repositioning for sources with an absolute frame
/// grid. Preparation may continue on a decoder worker; polling must never
/// wait for codec I/O. Ordinary previews and terminal Stop are unchanged.
pub trait SeekSource: Source {
    fn begin_seek(&mut self, position: u64) -> Result<(), String>;
    fn seek_ready(&mut self) -> Result<bool, String>;

    fn begin_seek_typed(&mut self, position: u64) -> Result<(), OperationError> {
        self.begin_seek(position).map_err(Into::into)
    }

    fn seek_ready_typed(&mut self) -> Result<bool, OperationError> {
        self.seek_ready().map_err(Into::into)
    }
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

    fn try_fill_stereo(&mut self, dst: &mut [i16]) -> Result<usize, String> {
        self.render_stereo(dst).map_err(String::from)
    }
}

pub type Output<'a, S> = Engine<Preview<'a>, S>;

pub struct Engine<R: Source, S: Sink> {
    source: R,
    sink: S,
    capacity: usize,
    channels: usize,
    status: Status,
    submitted: u64,
    fence: u64,
    seeking: bool,
    // Failed Reset leaves the endpoint's queue/clock unconfirmed, even
    // when the public transport is already terminal.
    reset_pending: bool,
    clock: ClockGuard,
    samples: [i16; CHUNK * 2],
    gain: f32,
    target: f32,
    ramp: usize,
}

impl<R: Source, S: Sink> Engine<R, S> {
    pub fn new(mut source: R, sink: S) -> Result<Self, String> {
        let capacity = sink.capacity();
        let channels = sink.channels();
        if !matches!(channels, 1 | 2)
            || capacity == 0
            || capacity > RATE as usize * 2
            || sink.padding()? != 0
        {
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
            channels,
            status: Status {
                state: State::Ready,
                position: 0,
                duration,
                queued: 0,
            },
            submitted: 0,
            fence: duration,
            seeking: false,
            reset_pending: false,
            clock: ClockGuard::default(),
            samples: [0; CHUNK * 2],
            gain: 1.0,
            target: 1.0,
            ramp: 0,
        })
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn finish_source(&mut self) -> Result<(), String> {
        if !matches!(
            self.status.state,
            State::Stopped | State::Finished | State::Failed
        ) || self.status.queued != 0
            || self.reset_pending
        {
            return Err("source finalization requires confirmed output cleanup".into());
        }
        self.source.finish_pending()
    }

    pub fn seeking(&self) -> bool {
        self.seeking
    }

    /// Consumed PCM frames of the primary route, not the slower monitor.
    /// Device padding is still a queue measurement, not acoustic latency.
    pub fn primary_position(&self) -> Result<u64, String> {
        match self.status.state {
            State::Ready | State::Finished | State::Stopped => Ok(self.status.position),
            State::Failed => Err("reopen the failed output".into()),
            State::Playing | State::Paused => {
                let queued = self.sink.primary_padding()?;
                if self.sink.capacity() != self.capacity || queued > self.status.queued {
                    return Err("inconsistent primary output padding".into());
                }
                self.submitted
                    .checked_sub(queued as u64)
                    .ok_or_else(|| "invalid primary cursor".into())
            }
        }
    }

    /// Bound the actual submitted PCM, not just a displayed position.
    /// A fence at frame zero is valid. Once reached, only a strictly
    /// later fence can be installed. Ordinary playback uses duration.
    pub fn set_fence(&mut self, frame: u64) -> Result<(), String> {
        let ready = self.status.state == State::Ready;
        if self.seeking
            || frame > self.status.duration
            || frame < self.submitted
            || !(ready || self.at_fence() && frame > self.fence)
        {
            return Err("invalid or non-advancing output fence".into());
        }
        self.fence = frame;
        Ok(())
    }

    pub fn at_fence(&self) -> bool {
        !self.seeking
            && self.status.state == State::Paused
            && self.fence < self.status.duration
            && self.submitted == self.fence
            && self.status.position == self.fence
            && self.status.queued == 0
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
        for frame in self.samples[..n * self.channels].chunks_exact_mut(self.channels) {
            if self.ramp != 0 {
                self.gain += (self.target - self.gain) / self.ramp as f32;
                self.ramp -= 1;
            }
            for sample in frame {
                *sample = (f32::from(*sample) * self.gain).round() as i16;
            }
        }
    }

    /// Only a successful endpoint Reset acknowledges cleanup. Keep the
    /// obligation separate from State::Failed and the logical queue count.
    fn reset_sink(&mut self) -> Result<(), String> {
        self.reset_pending = true;
        self.sink.reset()?;
        self.reset_pending = false;
        Ok(())
    }

    fn clean_failure(&mut self) {
        self.seeking = false;
        self.status.state = State::Failed;
        self.source.cancel_pending();
        self.source.rewind();
        self.status.queued = 0;
        let _ = self.reset_sink();
    }

    fn reject_operation(&mut self, error: OperationError) -> OperationError {
        match error {
            OperationError::Cancelled => match self.stop() {
                Ok(()) => OperationError::Cancelled,
                Err(error) => OperationError::Fault(error),
            },
            error @ OperationError::Fault(_) => {
                self.clean_failure();
                error
            }
        }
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

    fn check_clock(&mut self, frozen: bool) -> Result<(), String> {
        let sample = self.sink.clock()?;
        if sample.is_none() && self.clock.anchor.is_none() {
            return Ok(());
        }
        self.clock
            .observe(sample, Instant::now(), frozen)
            .inspect_err(|_| self.sink.clock_fault())
    }

    /// Observe a prepared or paused route without submitting audio.
    /// A disappearing device must be noticed even during a long count-in.
    pub fn check_quiet_health(&mut self) -> Result<(), String> {
        self.check_quiet_health_typed().map_err(Into::into)
    }

    pub fn check_quiet_health_typed(&mut self) -> Result<(), OperationError> {
        if matches!(self.status.state, State::Ready | State::Paused) {
            let result = (|| {
                self.source.check_health_typed()?;
                self.check_frozen()?;
                self.check_clock(true)?;
                Ok(())
            })();
            if let Err(error) = result {
                return Err(self.reject_operation(error));
            }
        } else if self.status.state == State::Failed {
            return Err("reopen the failed output".into());
        }
        Ok(())
    }

    fn refresh(&mut self) -> Result<(), String> {
        let queued = self.padding()?;
        self.check_clock(false)?;
        self.status.queued = queued;
        self.status.position = self.submitted - queued as u64;
        Ok(())
    }

    /// Bound the live queue to the smaller of the endpoint and 2048 frames.
    /// Successful rendering and pumping use only the preallocated scratch array.
    fn feed(&mut self, allowed: &impl Fn() -> bool) -> Result<(), OperationError> {
        let mut room = self.capacity.min(MAX_WRITE) - self.status.queued;
        while room != 0 && self.submitted < self.fence && allowed() {
            let remaining = self.fence - self.submitted;
            let count = (room.min(CHUNK) as u64).min(remaining) as usize;
            let samples = &mut self.samples[..count * self.channels];
            let produced = if self.channels == 2 {
                self.source.try_fill_stereo_typed(samples)?
            } else {
                self.source.try_fill_typed(samples)?
            };
            if produced != count {
                return Err("source stopped before the declared end".into());
            }
            self.scale(count);
            // Rendering can overlap Stop. Never submit the newly rendered
            // chunk once the UI has invalidated this generation.
            if !allowed() {
                break;
            }
            // A background decoder can fail while this cached/rendered
            // block is being produced. Its earlier health poll cannot
            // authorize new device writes after that terminal publication.
            self.source.check_health_typed()?;
            // The fresh pass observation plus every acknowledged write
            // bounds actual queued frames from above. A sink may opt in
            // without an additional padding query for every 512-frame packet.
            self.sink
                .submit_bounded(&self.samples[..count * self.channels], self.status.queued)?;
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

    /// Both the session generation and the independent worker cancellation
    /// must remain live, including after rendering and before device start.
    pub fn play_cancellable(
        &mut self,
        gate: &StartGate,
        id: u64,
        cancel: &AtomicBool,
    ) -> Result<bool, String> {
        self.start_if(|| gate.is_current(id) && !cancel.load(Ordering::Acquire))
    }

    pub fn play_typed(
        &mut self,
        gate: &StartGate,
        id: u64,
        cancel: &AtomicBool,
    ) -> Result<bool, OperationError> {
        if self.status.state == State::Failed {
            return Err("reopen the failed output".into());
        }
        if self.start_when_typed(
            || gate.is_current(id) && !cancel.load(Ordering::Acquire),
            || true,
        )? {
            Ok(true)
        } else {
            Err(OperationError::Cancelled)
        }
    }

    /// A cancellable start can be superseded during source rendering.
    /// The caller reconstructs a stopped source before a subsequent start.
    pub fn play_cancellable_while(
        &mut self,
        gate: &StartGate,
        id: u64,
        cancel: &AtomicBool,
        ready: impl Fn() -> bool,
    ) -> Result<bool, String> {
        self.play_cancellable_while_typed(gate, id, cancel, ready)
            .map_err(Into::into)
    }

    pub fn play_cancellable_while_typed(
        &mut self,
        gate: &StartGate,
        id: u64,
        cancel: &AtomicBool,
        ready: impl Fn() -> bool,
    ) -> Result<bool, OperationError> {
        if self.status.state == State::Failed {
            return Err("reopen the failed output".into());
        }
        self.start_when_typed(
            || gate.is_current(id) && !cancel.load(Ordering::Acquire),
            ready,
        )
    }

    fn start_if(&mut self, allowed: impl Fn() -> bool) -> Result<bool, String> {
        self.start_when(allowed, || true)
    }

    fn start_when(
        &mut self,
        allowed: impl Fn() -> bool,
        ready: impl Fn() -> bool,
    ) -> Result<bool, String> {
        self.start_when_typed(allowed, ready).map_err(Into::into)
    }

    fn start_when_typed(
        &mut self,
        allowed: impl Fn() -> bool,
        ready: impl Fn() -> bool,
    ) -> Result<bool, OperationError> {
        if !allowed() || !ready() {
            return Ok(false);
        }
        if self.seeking {
            return Err("seek preparation is incomplete".into());
        }
        match self.status.state {
            State::Playing => return Ok(true),
            State::Failed => return Err("reopen the failed output".into()),
            State::Paused => {}
            _ => {
                self.clock = ClockGuard::default();
                self.submitted = 0;
                self.status.position = 0;
                self.source.rewind();
                self.source.begin();
                self.gain = self.target;
                self.ramp = 0;
            }
        }
        let result = (|| {
            self.source.check_health_typed()?;
            self.check_frozen()?;
            self.feed(&|| allowed() && ready())?;
            self.check_frozen()?;
            self.check_clock(true)?;
            Ok(())
        })();
        if let Err(error) = result {
            return Err(self.reject_operation(error));
        }
        if !allowed() || !ready() {
            self.stop()?;
            return Ok(false);
        }
        // Priming and endpoint observations may take time independently of
        // the decoder. Revalidate at the Start/Resume boundary, even when
        // a retained paused queue needed no newly rendered samples.
        if let Err(error) = self.source.check_health_typed() {
            return Err(self.reject_operation(error));
        }
        if self.fence < self.status.duration
            && self.submitted == self.fence
            && self.status.queued == 0
        {
            // Start into a wait at frame zero, without starting a device.
            self.status.state = State::Paused;
            return Ok(true);
        }
        // The final buffered frame may have left the device just before pause.
        // In that case let the next pump deliver the single completion event.
        if self.status.queued != 0 {
            if let Err(e) = self.sink.start() {
                self.clean_failure();
                return Err(e.into());
            }
        }
        self.status.state = State::Playing;
        if !allowed() {
            self.stop()?;
            return Ok(false);
        }
        if !ready() {
            // Start already happened before this pause request arrived. Keep
            // the remaining queue and the consumed cursor, rather than
            // replaying the part which may already have left the endpoint.
            self.pause()?;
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
        self.seeking = false;
        self.source.cancel_pending();
        self.source.rewind();
        self.submitted = 0;
        self.fence = self.status.duration;
        self.status.queued = 0;
        self.status.position = 0;
        if let Err(e) = self.reset_sink() {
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
        self.pump_if(|| true)
    }

    /// The caller owns one output per run and resets it on cancellation.
    /// A stale worker cannot report a natural end or queue a new chunk.
    pub fn pump_guarded(&mut self, gate: &StartGate, id: u64) -> Result<bool, String> {
        self.pump_if(|| gate.is_current(id))
    }

    pub fn pump_cancellable(
        &mut self,
        gate: &StartGate,
        id: u64,
        cancel: &AtomicBool,
    ) -> Result<bool, String> {
        self.pump_if(|| gate.is_current(id) && !cancel.load(Ordering::Acquire))
    }

    pub fn pump_typed(
        &mut self,
        gate: &StartGate,
        id: u64,
        cancel: &AtomicBool,
    ) -> Result<bool, OperationError> {
        if self.status.state == State::Failed {
            return Err("reopen the failed output".into());
        }
        let tick = self.pump_when_typed(
            || gate.is_current(id) && !cancel.load(Ordering::Acquire),
            || true,
        )?;
        if !gate.is_current(id) || cancel.load(Ordering::Acquire) {
            return Err(OperationError::Cancelled);
        }
        Ok(tick == PumpTick::Finished)
    }

    fn pump_if(&mut self, allowed: impl Fn() -> bool) -> Result<bool, String> {
        Ok(self.pump_when(allowed, || true)? == PumpTick::Finished)
    }

    /// During an independently supersedable audition, never submit a
    /// newly rendered block for an old command. Unlike a terminal Stop,
    /// a pause/seek replacement needs the exact already consumed cursor.
    pub fn pump_cancellable_while(
        &mut self,
        gate: &StartGate,
        id: u64,
        cancel: &AtomicBool,
        ready: impl Fn() -> bool,
    ) -> Result<PumpTick, String> {
        self.pump_cancellable_while_typed(gate, id, cancel, ready)
            .map_err(Into::into)
    }

    pub fn pump_cancellable_while_typed(
        &mut self,
        gate: &StartGate,
        id: u64,
        cancel: &AtomicBool,
        ready: impl Fn() -> bool,
    ) -> Result<PumpTick, OperationError> {
        if self.status.state == State::Failed {
            return Err("reopen the failed output".into());
        }
        self.pump_when_typed(
            || gate.is_current(id) && !cancel.load(Ordering::Acquire),
            ready,
        )
    }

    fn supersede_pump(&mut self) -> Result<PumpTick, String> {
        // A partially rendered but unsubmitted packet invalidates the
        // source cursor. Stop the physical clock first, then reset the
        // queue. The caller reconstructs at this consumed position.
        self.pause()?;
        let position = self.status.position;
        self.stop()?;
        Ok(PumpTick::Superseded(position))
    }

    fn pump_when(
        &mut self,
        allowed: impl Fn() -> bool,
        ready: impl Fn() -> bool,
    ) -> Result<PumpTick, String> {
        self.pump_when_typed(allowed, ready).map_err(Into::into)
    }

    fn pump_when_typed(
        &mut self,
        allowed: impl Fn() -> bool,
        ready: impl Fn() -> bool,
    ) -> Result<PumpTick, OperationError> {
        if self.status.state != State::Playing || !allowed() {
            return Ok(PumpTick::Idle);
        }
        if !ready() {
            return self.supersede_pump().map_err(Into::into);
        }
        let result = (|| {
            self.source.check_health_typed()?;
            self.refresh()?;
            self.feed(&|| allowed() && ready())?;
            Ok(())
        })();
        if let Err(error) = result {
            return Err(self.reject_operation(error));
        }
        if !allowed() {
            return Ok(PumpTick::Idle);
        }
        if !ready() {
            return self.supersede_pump().map_err(Into::into);
        }
        // The last padding/clock observation can overlap a background
        // source failure when there is no remaining block to fill. Such a
        // failed source must not become a successful natural completion.
        if let Err(error) = self.source.check_health_typed() {
            return Err(self.reject_operation(error));
        }
        if self.fence < self.status.duration
            && self.submitted == self.fence
            && self.status.queued == 0
        {
            // Both queues have drained to the boundary. Stop the clocks.
            if let Err(error) = self.sink.pause().and_then(|()| self.check_frozen()) {
                self.clean_failure();
                return Err(error.into());
            }
            self.clock = ClockGuard::default();
            if let Err(error) = self.check_clock(true) {
                self.clean_failure();
                return Err(error.into());
            }
            self.status.state = State::Paused;
            return Ok(PumpTick::Idle);
        }
        if self.submitted == self.status.duration && self.status.queued == 0 {
            if let Err(e) = self.reset_sink() {
                self.status.state = State::Failed;
                return Err(e.into());
            }
            // The endpoint has already reset. Do not query the old device
            // clock after this boundary or report a superseded natural end.
            if !allowed() {
                return Ok(PumpTick::Idle);
            }
            self.status.state = State::Finished;
            if !ready() {
                return Ok(PumpTick::Superseded(self.status.position));
            }
            return Ok(PumpTick::Finished);
        }
        Ok(PumpTick::Idle)
    }
}

impl<R: SeekSource, S: Sink> Engine<R, S> {
    /// Clear the previously queued PCM before requesting a new source
    /// position. No source cancellation, device reopen or Start occurs.
    /// The new position remains paused, including the exact end frame.
    pub fn seek_paused(&mut self, position: u64, fence: u64) -> Result<(), String> {
        self.seek_paused_typed(position, fence).map_err(Into::into)
    }

    pub fn seek_paused_typed(&mut self, position: u64, fence: u64) -> Result<(), OperationError> {
        if self.seeking
            || !matches!(self.status.state, State::Paused | State::Finished)
            || position > fence
            || fence > self.status.duration
        {
            return Err("seek requires a paused output and a valid frame range".into());
        }
        let result = (|| {
            self.source.check_health_typed()?;
            self.check_frozen()?;
            self.reset_sink()?;
            if self.sink.capacity() != self.capacity || self.sink.padding()? != 0 {
                return Err("output did not confirm an empty queue after seek reset".into());
            }
            self.source.begin_seek_typed(position)?;
            self.clock = ClockGuard::default();
            self.submitted = position;
            self.status.position = position;
            self.status.queued = 0;
            self.status.state = State::Paused;
            self.fence = fence;
            self.samples.fill(0);
            self.gain = self.target;
            self.ramp = 0;
            self.check_clock(true)?;
            self.seeking = true;
            Ok(())
        })();
        result.map_err(|error| self.reject_operation(error))
    }

    /// A successful result acknowledges source readiness and the still
    /// empty, stopped route. Playback needs a separate explicit resume.
    pub fn poll_seek(&mut self) -> Result<bool, String> {
        self.poll_seek_typed().map_err(Into::into)
    }

    pub fn poll_seek_typed(&mut self) -> Result<bool, OperationError> {
        if !self.seeking {
            return if self.status.state == State::Failed {
                Err("reopen the failed output".into())
            } else {
                Ok(true)
            };
        }
        self.check_quiet_health_typed()?;
        match self.source.seek_ready_typed() {
            Ok(ready) => {
                if ready {
                    self.seeking = false;
                }
                Ok(ready)
            }
            Err(error) => Err(self.reject_operation(error)),
        }
    }
}

impl<S: Sink> Engine<Preview<'_>, S> {
    /// Cue an idle, offline-planned audition. No sound is submitted until
    /// play_guarded. Unlike a practice loop, this keeps all release tails.
    pub fn cue(&mut self, position: u64) -> Result<(), String> {
        if self.status.state != State::Ready || self.source.monitoring() || position >= self.fence {
            return Err("cannot cue this preview".into());
        }
        self.source.seek(position)?;
        self.source.play();
        self.submitted = position;
        self.status.position = position;
        self.status.state = State::Paused;
        Ok(())
    }

    /// Reuse an offline preview only after its complete natural drain and
    /// successful endpoint reset. The captured position is in this preview's
    /// frame space; an excerpt keeps its original window and release boundary.
    /// This submits no PCM and does not start or reopen the endpoint. The
    /// caller must honour pause and use play_guarded for the next pass.
    pub fn recue_finished(&mut self, position: u64) -> Result<(), String> {
        if self.status.state != State::Finished
            || self.source.monitoring()
            || position >= self.status.duration
        {
            return Err("repeat requires a drained offline preview and a valid cue".into());
        }
        self.prepare_recue(position)
    }

    /// A repeat's pause token must remain unchanged throughout priming and
    /// device start, just like its generation. If only the pause token changes,
    /// discard partially primed audio and preserve the pre-start cursor for an
    /// explicit resume. A pause arriving after device start retains the queued
    /// suffix and actual played cursor. Requires Ready/Paused: a finished pass
    /// must first use recue_finished. The predicate must be non-blocking.
    pub fn play_guarded_while(
        &mut self,
        gate: &StartGate,
        id: u64,
        ready: impl Fn() -> bool,
    ) -> Result<bool, String> {
        if self.source.monitoring() || !matches!(self.status.state, State::Ready | State::Paused) {
            return Err("a guarded repeat start requires a quiet offline preview".into());
        }
        let position = self.status.position;
        let started = self.start_when(|| gate.is_current(id), ready)?;
        if !started && gate.is_current(id) && self.status.state == State::Stopped {
            self.prepare_recue(position)?;
        }
        Ok(started)
    }

    fn prepare_recue(&mut self, position: u64) -> Result<(), String> {
        let result = (|| {
            self.source.check_health()?;
            self.check_frozen()?;
            if position < self.status.duration {
                self.source.seek(position)?;
                self.source.play();
            } else {
                // A pause can win just as the final buffered sample drains.
                // Keep that end cursor: resume must deliver its one completion,
                // without replaying audio or seeking beyond Preview's bounds.
                self.source.stop();
            }
            self.clock = ClockGuard::default();
            self.submitted = position;
            self.status.position = position;
            self.status.queued = 0;
            self.status.state = State::Paused;
            self.gain = self.target;
            self.ramp = 0;
            self.check_clock(true)
        })();
        if result.is_err() {
            self.clean_failure();
        }
        result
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
                .reset_sink()
                .and_then(|()| self.source.seek(position).map_err(String::from))
            {
                self.clean_failure();
                return Err(e);
            }
            self.clock = ClockGuard::default();
            self.submitted = position;
            self.status.queued = 0;
            self.source.play();
        }
        Ok(())
    }
}

impl<R: Source, S: Sink> Drop for Engine<R, S> {
    fn drop(&mut self) {
        self.source.cancel_pending();
        if self.reset_pending
            || matches!(self.status.state, State::Playing | State::Paused)
            || self.sink.needs_idle_reset_on_drop()
        {
            // Bounded best effort on this owner: retry an unconfirmed reset
            // once. A successful earlier reset is not repeated merely because
            // the terminal transport was Failed. No device reopen or resume.
            let _ = self.reset_sink();
        }
    }
}

#[cfg(test)]
mod stereo_tests;

#[cfg(test)]
mod cancellation_tests;

#[cfg(test)]
mod clock_tests {
    use super::*;

    #[test]
    fn clock_tracks_device_units_wrap_jump_and_exact_stall_boundary() {
        let begin = Instant::now();
        let at = |ms| begin + Duration::from_millis(ms);
        let sample = |position| {
            Some(DeviceClock {
                position,
                frequency: 192_000,
            })
        };
        let mut guard = ClockGuard::default();
        guard.observe(sample(0), begin, true).unwrap();
        guard.observe(sample(1920), at(10), false).unwrap();
        guard.observe(sample(1920), at(75), false).unwrap();
        guard.observe(sample(1920), at(110), false).unwrap();
        assert!(guard.observe(sample(1920), at(111), false).is_err());
        assert!(guard.observe(sample(u64::MAX), at(111), false).is_err());
        assert!(guard.observe(sample(1919), at(111), false).is_err());
        guard.observe(sample(1920), at(9000), true).unwrap();
        guard.observe(sample(3840), at(9010), false).unwrap();
        assert!(guard.observe(sample(3841), at(9012), true).is_err());
    }
}
