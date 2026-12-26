//! B07.1: connect Launch, the input ownership ledger and the vocal output
//! on one serialized session owner. The UI must never invoke raw effects.
//! B07.2 adds an optional absolute-frame MIDI driver. Physical calibration
//! and desktop UI integration remain open.

use super::{
    audio::{
        Timeline, VocalRead,
        fault::{Fault, Faults},
        output::VocalOutput,
    },
    input::{InputBackend, Ledger, Phase},
    launch::{Config, Effect, Event, Launch, Stage},
    manual_sync::{ChordKeys, ManualPlan},
    operation::OperationError,
    scheduler::{DeliveryKind, Driver, TimingStats},
    voice_key::PhysicalKey,
};
use pianino_output::{Sink, State, Status};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    time::Instant,
};

/// Provisional interaction hold on the worker's monotonic clock. The
/// mandatory 1000 ms PRECEDES this Down, never includes the hold itself.
pub const INTERACTION_HOLD_MS: u64 = 30;
/// Decoder work stays off the live owner. A stuck seek cannot keep voice
/// ownership indefinitely even when the owner itself remains responsive.
pub const SEEK_TIMEOUT_MS: u64 = 120_000;

pub trait Clock {
    fn now_ms(&self) -> u64;
}

pub struct Monotonic(Instant);

impl Default for Monotonic {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for Monotonic {
    fn now_ms(&self) -> u64 {
        self.0.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
    }
}

pub trait VocalPort {
    fn session(&self) -> u64;
    fn current(&self) -> bool;
    fn status(&self) -> Status;
    fn signal_peak(&self) -> u16 {
        0
    }
    fn faults(&self) -> Faults {
        Faults::default()
    }
    fn timeline(&self) -> Timeline;
    fn clock_frame(&self) -> Result<u64, String>;
    fn set_fence(&mut self, frame: u64) -> Result<(), String>;
    fn at_fence(&self) -> bool;
    fn quiet_health(&mut self) -> Result<(), String>;
    fn start(&mut self) -> Result<bool, String>;
    fn pause(&mut self) -> Result<(), String>;
    fn resume(&mut self) -> Result<bool, String>;
    fn begin_seek(&mut self, frame: u64, fence: u64) -> Result<(), String>;
    fn poll_seek(&mut self) -> Result<bool, String>;
    fn pump(&mut self) -> Result<bool, String>;
    fn stop(&mut self) -> Result<(), String>;
    fn finish_source(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn check_current_cancellable(&self) -> Result<(), OperationError> {
        if self.current() {
            Ok(())
        } else {
            Err(UNSAFE.into())
        }
    }
    fn clock_frame_cancellable(&self) -> Result<u64, OperationError> {
        self.clock_frame().map_err(Into::into)
    }
    fn set_fence_cancellable(&mut self, frame: u64) -> Result<(), OperationError> {
        self.set_fence(frame).map_err(Into::into)
    }
    fn quiet_health_cancellable(&mut self) -> Result<(), OperationError> {
        self.quiet_health().map_err(Into::into)
    }
    fn start_cancellable(&mut self) -> Result<bool, OperationError> {
        self.start().map_err(Into::into)
    }
    fn pause_cancellable(&mut self) -> Result<(), OperationError> {
        self.pause().map_err(Into::into)
    }
    fn resume_cancellable(&mut self) -> Result<bool, OperationError> {
        self.resume().map_err(Into::into)
    }
    fn begin_seek_cancellable(&mut self, frame: u64, fence: u64) -> Result<(), OperationError> {
        self.begin_seek(frame, fence).map_err(Into::into)
    }
    fn poll_seek_cancellable(&mut self) -> Result<bool, OperationError> {
        self.poll_seek().map_err(Into::into)
    }
    fn pump_cancellable(&mut self) -> Result<bool, OperationError> {
        self.pump().map_err(Into::into)
    }
}

fn audio_operation(error: pianino_output::OperationError) -> OperationError {
    match error {
        pianino_output::OperationError::Cancelled => OperationError::Cancelled,
        pianino_output::OperationError::Fault(error) => OperationError::Fault(error),
    }
}

impl<R: VocalRead, S: Sink> VocalPort for VocalOutput<R, S> {
    fn session(&self) -> u64 {
        VocalOutput::session(self)
    }

    fn current(&self) -> bool {
        VocalOutput::current(self)
    }

    fn status(&self) -> Status {
        VocalOutput::status(self)
    }

    fn signal_peak(&self) -> u16 {
        VocalOutput::signal_peak(self)
    }

    fn faults(&self) -> Faults {
        VocalOutput::faults(self)
    }

    fn timeline(&self) -> Timeline {
        VocalOutput::timeline(self)
    }

    fn clock_frame(&self) -> Result<u64, String> {
        self.primary_position()
    }

    fn set_fence(&mut self, frame: u64) -> Result<(), String> {
        VocalOutput::set_fence(self, frame)
    }

    fn at_fence(&self) -> bool {
        VocalOutput::at_fence(self)
    }

    fn quiet_health(&mut self) -> Result<(), String> {
        self.check_quiet_health()
    }

    fn start(&mut self) -> Result<bool, String> {
        VocalOutput::start(self)
    }

    fn pause(&mut self) -> Result<(), String> {
        VocalOutput::pause(self)
    }

    fn resume(&mut self) -> Result<bool, String> {
        VocalOutput::resume(self)
    }

    fn begin_seek(&mut self, frame: u64, fence: u64) -> Result<(), String> {
        VocalOutput::begin_seek(self, frame, fence)
    }

    fn poll_seek(&mut self) -> Result<bool, String> {
        VocalOutput::poll_seek(self)
    }

    fn pump(&mut self) -> Result<bool, String> {
        VocalOutput::pump(self)
    }

    fn stop(&mut self) -> Result<(), String> {
        VocalOutput::stop(self)
    }

    fn finish_source(&mut self) -> Result<(), String> {
        VocalOutput::finish_source(self)
    }

    fn check_current_cancellable(&self) -> Result<(), OperationError> {
        self.check_current_typed().map_err(audio_operation)
    }
    fn clock_frame_cancellable(&self) -> Result<u64, OperationError> {
        self.primary_position_typed().map_err(audio_operation)
    }
    fn set_fence_cancellable(&mut self, frame: u64) -> Result<(), OperationError> {
        self.set_fence_typed(frame).map_err(audio_operation)
    }
    fn quiet_health_cancellable(&mut self) -> Result<(), OperationError> {
        self.check_quiet_health_typed().map_err(audio_operation)
    }
    fn start_cancellable(&mut self) -> Result<bool, OperationError> {
        self.start_typed().map_err(audio_operation)
    }
    fn pause_cancellable(&mut self) -> Result<(), OperationError> {
        self.pause_typed().map_err(audio_operation)
    }
    fn resume_cancellable(&mut self) -> Result<bool, OperationError> {
        self.resume_typed().map_err(audio_operation)
    }
    fn begin_seek_cancellable(&mut self, frame: u64, fence: u64) -> Result<(), OperationError> {
        self.begin_seek_typed(frame, fence).map_err(audio_operation)
    }
    fn poll_seek_cancellable(&mut self) -> Result<bool, OperationError> {
        self.poll_seek_typed().map_err(audio_operation)
    }
    fn pump_cancellable(&mut self) -> Result<bool, OperationError> {
        self.pump_typed().map_err(audio_operation)
    }
}

const UNSAFE: &str = "Сессия, голосовая клавиша или игровая цель недоступны.";
const STALE: &str = "Команда относится к другой сессии.";

/// Bounded, session-local diagnostic timestamps on the owner's monotonic
/// clock. These are acknowledgements/observations, not game or acoustic
/// timestamps. Manual interaction is never reported as an injected key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartTiming {
    pub voice_ms: Option<u64>,
    pub interaction_down_ms: Option<u64>,
    pub interaction_up_ms: Option<u64>,
    pub manual_ready_ms: Option<u64>,
    pub transport_ms: Option<u64>,
    pub first_midi_ms: Option<u64>,
    pub vocal_observed_ms: Option<u64>,
    pub cleaned_ms: Option<u64>,
}

impl StartTiming {
    pub fn since_voice(self, at: Option<u64>) -> Option<u64> {
        at?.checked_sub(self.voice_ms?)
    }

    pub fn voice_lead_ms(self) -> Option<u64> {
        self.since_voice(self.interaction_down_ms)
    }
}

pub struct Performance<B: InputBackend, A: VocalPort, C: Clock> {
    launch: Launch,
    keys: Ledger<B>,
    audio: A,
    clock: C,
    config: Config,
    session: u64,
    e_up_at: Option<u64>,
    midi_done: bool,
    driver: Option<Driver>,
    terminal_acks: [usize; 2],
    manual_end: Option<u64>,
    manual_step: Option<ManualPlan>,
    manual_resume_baseline: bool,
    closed: bool,
    audio_cleaned: bool,
    cleanup_ok: bool,
    last_frame: u64,
    seek: Option<PendingSeek>,
    start_timing: StartTiming,
    error: Option<String>,
    faults: Faults,
}

#[derive(Clone, Copy)]
struct PendingSeek {
    frame: u64,
    started_ms: u64,
}

impl<B: InputBackend, A: VocalPort, C: Clock> Performance<B, A, C> {
    pub fn new(keys: Ledger<B>, audio: A, clock: C, config: Config) -> Result<Self, String> {
        Self::validate_prepared(&keys, &audio, config)?;
        Ok(Self::from_prepared(keys, audio, clock, config))
    }

    pub fn new_cancellable(
        keys: Ledger<B>,
        audio: A,
        clock: C,
        config: Config,
    ) -> Result<Self, OperationError> {
        Self::validate_prepared_cancellable(&keys, &audio, config)?;
        Ok(Self::from_prepared(keys, audio, clock, config))
    }

    // The armed owner can validate before transferring resources. A
    // failed preflight must leave the output available for explicit Reset.
    pub(super) fn validate_prepared(
        keys: &Ledger<B>,
        audio: &A,
        config: Config,
    ) -> Result<(), String> {
        Self::validate_prepared_cancellable(keys, audio, config).map_err(Into::into)
    }

    pub(super) fn validate_prepared_cancellable(
        keys: &Ledger<B>,
        audio: &A,
        config: Config,
    ) -> Result<(), OperationError> {
        let session = keys.session();
        if session == 0
            || session != audio.session()
            || !keys.matches_config(config)
            || keys.phase() != Phase::Preparing
            || keys.held_count() != 0
            || audio.status().state != State::Ready
            || audio.status().duration != audio.timeline().duration()
        {
            return Err("Несогласованные подготовленные ресурсы выступления.".into());
        }
        keys.check_target()?;
        audio.check_current_cancellable()?;
        Ok(())
    }

    /// Only after validate_prepared; Start still rechecks the current
    /// generation, target and source health before any external effect.
    pub(super) fn from_prepared(keys: Ledger<B>, audio: A, clock: C, config: Config) -> Self {
        let session = keys.session();
        Self {
            launch: Launch::default(),
            keys,
            audio,
            clock,
            config,
            session,
            e_up_at: None,
            midi_done: false,
            driver: None,
            terminal_acks: [0; 2],
            manual_end: None,
            manual_step: None,
            manual_resume_baseline: false,
            closed: false,
            audio_cleaned: false,
            cleanup_ok: false,
            last_frame: 0,
            seek: None,
            start_timing: StartTiming::default(),
            error: None,
            faults: Faults::default(),
        }
    }

    /// Automatic mode must install the exact prepared plan before Start.
    /// Manual modes leave it absent and never generate automatic attacks.
    pub fn install_driver(&mut self, driver: Driver) -> Result<(), String> {
        if self.closed
            || self.launch.stage() != Stage::Idle
            || self.driver.is_some()
            || self.manual_end.is_some()
            || self.manual_step.is_some()
            || driver.timeline() != self.audio.timeline()
        {
            return Err("План не соответствует подготовленной аудиошкале.".into());
        }
        self.driver = Some(driver);
        Ok(())
    }

    /// Continuous manual performance uses the shared timeline as a guide.
    /// No automatic music edges may enter this session. The voice and
    /// vocal output retain the same preparation and cleanup rules.
    pub fn install_manual_continuous(&mut self) -> Result<(), String> {
        if self.closed
            || self.launch.stage() != Stage::Idle
            || self.driver.is_some()
            || self.manual_end.is_some()
            || self.manual_step.is_some()
        {
            return Err("Нельзя сменить режим текущего выступления.".into());
        }
        let timeline = self.audio.timeline();
        self.manual_end = Some(timeline.midi_start() + timeline.midi_frames());
        Ok(())
    }

    /// Install the initial chord boundary before any PCM is submitted.
    pub fn install_manual_synchronized(&mut self, plan: ManualPlan) -> Result<(), String> {
        self.install_manual_synchronized_cancellable(plan)
            .map_err(Into::into)
    }

    pub fn install_manual_synchronized_cancellable(
        &mut self,
        plan: ManualPlan,
    ) -> Result<(), OperationError> {
        if self.closed
            || self.launch.stage() != Stage::Idle
            || self.driver.is_some()
            || self.manual_end.is_some()
            || self.manual_step.is_some()
            || plan.timeline() != self.audio.timeline()
        {
            return Err("Ручная партия не соответствует подготовленному выступлению.".into());
        }
        self.audio.set_fence_cancellable(plan.fence())?;
        self.manual_step = Some(plan);
        Ok(())
    }

    pub fn waiting_for_chord(&self) -> bool {
        self.launch.stage() == Stage::Playing && self.manual_step.is_some() && self.audio.at_fence()
    }

    pub fn start_timing(&self) -> StartTiming {
        self.start_timing
    }

    pub fn timing_stats(&self) -> Option<TimingStats> {
        self.driver.as_ref().map(|driver| {
            let mut stats = driver.stats();
            stats.delivered += self.terminal_acks[0];
            stats.restored += self.terminal_acks[1];
            stats
        })
    }

    pub fn manual_progress(&self) -> Option<(usize, usize)> {
        self.manual_step.as_ref().map(ManualPlan::progress)
    }

    pub fn manual_chord(&self) -> impl Iterator<Item = (u8, bool)> + '_ {
        self.manual_step.iter().flat_map(ManualPlan::chord)
    }

    pub fn manual_chord_keys(&self) -> Option<ChordKeys> {
        self.manual_step.as_ref()?.chord_keys()
    }

    pub fn stage(&self) -> Stage {
        if self.closed && self.cleanup_ok && self.error.is_some() {
            return Stage::Error;
        }
        if self.closed && self.launch.stage() == Stage::Idle {
            if !self.cleanup_ok {
                Stage::CleanupFailed
            } else if self.error.is_some() {
                Stage::Error
            } else {
                Stage::Stopped
            }
        } else {
            self.launch.stage()
        }
    }

    /// Local ownership and transport state only, not confirmed in-game
    /// microphone transmission or seating.
    pub fn voice_held(&self) -> bool {
        self.keys.voice_held()
    }

    pub fn midi_done(&self) -> bool {
        self.midi_done
    }

    pub fn audio_status(&self) -> Status {
        self.audio.status()
    }

    /// Sticky audio observations survive successful Stop/Reset and are
    /// separate from the final transport state or the human error text.
    pub fn audio_faults(&self) -> Faults {
        self.faults.union(self.audio.faults())
    }

    pub fn signal_peak(&self) -> u16 {
        self.audio.signal_peak()
    }

    pub fn frame(&self) -> u64 {
        self.last_frame
    }

    pub fn seeking(&self) -> bool {
        self.seek.is_some()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn cleanup_confirmed(&self) -> bool {
        self.cleanup_ok && self.keys.held_count() == 0
    }

    /// Finish a background source only after both local resource owners
    /// have acknowledged cleanup. This may join a decoder; it must never
    /// delay release of a parent-owned voice or musical key.
    pub fn finish_source(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        if !self.cleanup_confirmed() {
            return Err("Сначала подтвердите остановку звука и освобождение клавиш.".into());
        }
        let result = catch_unwind(AssertUnwindSafe(|| self.audio.finish_source()))
            .unwrap_or_else(|_| Err("Авария при завершении декодера.".into()));
        if let Err(error) = &result {
            self.error.get_or_insert_with(|| error.clone());
            if self.audio_faults().is_empty() {
                self.faults.insert(Fault::Decoder);
            }
        }
        result
    }

    fn admit(&self) -> Result<(), OperationError> {
        self.keys.check_target()?;
        self.audio.check_current_cancellable()
    }

    fn admit_owned(&mut self) -> Result<(), OperationError> {
        match self.admit() {
            Ok(()) => Ok(()),
            Err(error) => self.fail(error),
        }
    }

    fn active(&self) -> bool {
        matches!(
            self.launch.stage(),
            Stage::VoicePending
                | Stage::VoiceDelay
                | Stage::Interacting
                | Stage::ManualReady
                | Stage::SeatingDelay
                | Stage::Starting
                | Stage::Playing
                | Stage::Paused
        )
    }

    fn observe_frame(&mut self) -> Result<u64, OperationError> {
        Self::observe_primary_frame(
            &self.audio,
            &self.clock,
            &mut self.last_frame,
            &mut self.start_timing.vocal_observed_ms,
            &mut self.faults,
        )
    }

    fn observe_primary_frame(
        audio: &A,
        clock: &C,
        last_frame: &mut u64,
        vocal_observed_ms: &mut Option<u64>,
        faults: &mut Faults,
    ) -> Result<u64, OperationError> {
        let frame = audio.clock_frame_cancellable()?;
        let timeline = audio.timeline();
        if frame < *last_frame || frame > timeline.duration() {
            faults.insert(Fault::ClockDiscontinuity);
            return Err("Некорректная позиция звуковой шкалы.".into());
        }
        *last_frame = frame;
        // This is an observed device cursor, not acoustic latency.
        // Pause itself may consume the first vocal frame before Stop returns.
        if vocal_observed_ms.is_none() && frame > timeline.vocal_start() {
            *vocal_observed_ms = Some(clock.now_ms());
        }
        Ok(frame)
    }

    fn acknowledge(&mut self, event: Event) -> Result<Option<Effect>, OperationError> {
        // Sample the clock AFTER the external effect succeeds. This makes
        // the full voice lead and seating delay relative to accepted edges.
        let now = self.clock.now_ms();
        if !matches!(event, Event::Stop | Event::Failed) {
            self.admit_owned()?;
        }
        match event {
            Event::VoiceHeld => self.start_timing.voice_ms = Some(now),
            Event::InteractionDone => self.start_timing.interaction_up_ms = Some(now),
            Event::ManualReady => self.start_timing.manual_ready_ms = Some(now),
            Event::TransportStarted => self.start_timing.transport_ms = Some(now),
            _ => {}
        }
        Ok(self.launch.event(self.session, now, true, event))
    }

    fn cleanup(&mut self) -> Result<(), String> {
        self.closed = true;
        self.e_up_at = None;
        if self.seek.is_none() {
            self.last_frame = self.last_frame.max(self.audio.status().position);
        }
        self.seek = None;
        // Stop the audio first, but never skip owned key release if the
        // endpoint fails. Retain both reasons when cleanup is incomplete.
        let audio = if self.audio_cleaned {
            Ok(())
        } else {
            let result = catch_unwind(AssertUnwindSafe(|| self.audio.stop()))
                .unwrap_or_else(|_| Err("Авария при очистке аудио.".into()));
            if result.is_err() && self.audio_faults().is_empty() {
                self.faults.insert(Fault::TransportInvariant);
            }
            self.audio_cleaned = result.is_ok();
            result
        };
        // A Rust unwind in audio cleanup must not skip release of owned
        // keys. Failed releases stay in the existing ledger for retry.
        let keys = catch_unwind(AssertUnwindSafe(|| self.keys.stop(self.session)))
            .unwrap_or_else(|_| Err("Авария при освобождении клавиш.".into()));
        let result = match (audio, keys) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(a), Ok(())) | (Ok(()), Err(a)) => Err(a),
            (Err(a), Err(b)) => Err(format!("{a}; {b}")),
        };
        self.cleanup_ok = result.is_ok() && self.keys.held_count() == 0;
        let now = self.clock.now_ms();
        if self.cleanup_ok {
            self.start_timing.cleaned_ms = Some(now);
        }
        self.launch
            .event(self.session, now, false, Event::Cleaned(self.cleanup_ok));
        if let Err(error) = &result {
            self.error.get_or_insert_with(|| error.clone());
        }
        result
    }

    fn fail(&mut self, error: OperationError) -> Result<(), OperationError> {
        let reason = match error {
            OperationError::Cancelled if self.error.is_none() => {
                self.launch
                    .event(self.session, self.clock.now_ms(), false, Event::Stop);
                self.cleanup()?;
                return Err(OperationError::Cancelled);
            }
            OperationError::Cancelled => self.error.clone().expect("checked prior fault"),
            OperationError::Fault(reason) => self.error.clone().unwrap_or(reason),
        };
        self.error = Some(reason.clone());
        if self.active() {
            self.launch
                .event(self.session, self.clock.now_ms(), false, Event::Failed);
        }
        if !self.closed || !self.cleanup_confirmed() {
            if let Err(cleanup) = self.cleanup() {
                let combined = format!("{reason}; очистка: {cleanup}");
                self.error = Some(combined.clone());
                return Err(combined.into());
            }
        }
        Err(reason.into())
    }

    fn effect(&mut self, effect: Effect) -> Result<Option<Effect>, OperationError> {
        if effect == Effect::StopAndRelease {
            self.cleanup()?;
            return Ok(None);
        }
        self.admit()?;
        match effect {
            Effect::HoldVoice(_) => {
                self.keys.hold_voice_cancellable(self.session)?;
                self.acknowledge(Event::VoiceHeld)
            }
            Effect::Interact(_) => {
                self.audio.quiet_health_cancellable()?;
                self.keys.interaction_down_cancellable(self.session)?;
                let now = self.clock.now_ms();
                self.start_timing.interaction_down_ms = Some(now);
                self.e_up_at = Some(
                    now.checked_add(INTERACTION_HOLD_MS)
                        .ok_or("Переполнение таймера взаимодействия.")?,
                );
                Ok(None)
            }
            Effect::StartTransport => {
                self.audio.quiet_health_cancellable()?;
                self.keys.enter_playing_cancellable(self.session)?;
                if !self.audio.start_cancellable()? {
                    return Err(OperationError::Cancelled);
                }
                self.acknowledge(Event::TransportStarted)
            }
            Effect::PauseTransport => {
                self.audio.pause_cancellable()?;
                self.keys.pause_cancellable(self.session)?;
                self.observe_frame()?;
                if let Some(driver) = &mut self.driver {
                    driver.pause(self.clock.now_ms());
                }
                Ok(None)
            }
            Effect::ResumeTransport => {
                self.audio.quiet_health_cancellable()?;
                if self.audio.clock_frame_cancellable()? != self.last_frame {
                    return Err("Звуковая шкала изменилась во время паузы.".into());
                }
                self.keys.resume_cancellable(self.session)?;
                if self.audio.status().state != State::Finished
                    && !self.audio.at_fence()
                    && !self.audio.resume_cancellable()?
                {
                    return Err(OperationError::Cancelled);
                }
                if let Some(driver) = &mut self.driver {
                    driver.resume();
                }
                // The live owner handles Resume before sampling notes.
                // An unseen attack since its last paused poll may predate
                // Resume, so the first sample only reconciles held notes.
                self.manual_resume_baseline = self.manual_step.is_some();
                Ok(None)
            }
            Effect::StopAndRelease => unreachable!(),
        }
    }

    fn dispatch(&mut self, mut effect: Option<Effect>) -> Result<(), OperationError> {
        while let Some(next) = effect {
            match self.effect(next) {
                Ok(followup) => effect = followup,
                Err(error) if next == Effect::StopAndRelease => return Err(error),
                Err(error) => return self.fail(error),
            }
        }
        Ok(())
    }

    pub fn start(&mut self, authorized: bool) -> Result<(), String> {
        self.start_cancellable(authorized).map_err(Into::into)
    }

    pub fn poll(&mut self) -> Result<(), String> {
        self.poll_cancellable().map_err(Into::into)
    }

    pub fn manual_ready(&mut self, session: u64) -> Result<(), String> {
        self.manual_ready_cancellable(session).map_err(Into::into)
    }

    pub fn manual_note(
        &mut self,
        session: u64,
        pitch: u8,
        down: bool,
        repeated: bool,
    ) -> Result<(), String> {
        self.manual_note_cancellable(session, pitch, down, repeated)
            .map_err(Into::into)
    }

    pub fn manual_sample(&mut self, session: u64, edges: &[(u8, bool)]) -> Result<(), String> {
        self.manual_sample_cancellable(session, edges)
            .map_err(Into::into)
    }

    pub fn toggle_pause(&mut self, session: u64) -> Result<(), String> {
        self.toggle_pause_cancellable(session).map_err(Into::into)
    }

    pub fn seek(&mut self, session: u64, frame: u64) -> Result<(), String> {
        self.seek_cancellable(session, frame).map_err(Into::into)
    }

    pub fn music_down(&mut self, session: u64, key: PhysicalKey) -> Result<(), String> {
        self.music_down_cancellable(session, key)
            .map_err(Into::into)
    }

    pub fn music_up(&mut self, session: u64, key: PhysicalKey) -> Result<(), String> {
        self.music_up_cancellable(session, key).map_err(Into::into)
    }

    pub fn midi_finished(&mut self, session: u64) -> Result<(), String> {
        self.midi_finished_cancellable(session).map_err(Into::into)
    }

    /// A caller may authorize only an explicitly selected target under
    /// confirmed allowed server input rules; never auto-start at UI load.
    pub fn start_cancellable(&mut self, authorized: bool) -> Result<(), OperationError> {
        if !authorized || self.closed || self.launch.stage() != Stage::Idle {
            return Err("Нет явного допуска или готового нового выступления.".into());
        }
        self.admit_owned()?;
        if let Err(error) = self.audio.quiet_health_cancellable() {
            return self.fail(error);
        }
        let effect = self
            .launch
            .begin(self.session, self.config, self.clock.now_ms(), true)
            .map_err(|e| format!("Не удалось начать выступление: {e:?}"))?;
        self.dispatch(Some(effect))
    }

    /// A serialized worker polls this method; no sleeps or accumulated
    /// timing delays are used here. During preparation and pause the
    /// output is checked without submitting PCM.
    pub fn poll_cancellable(&mut self) -> Result<(), OperationError> {
        if !self.active() {
            return Ok(());
        }
        self.admit_owned()?;
        if self.launch.stage() != Stage::VoicePending && !self.keys.voice_held() {
            return self.fail(UNSAFE.into());
        }
        if let Some(seek) = self.seek {
            if self.launch.stage() != Stage::Paused {
                self.faults.insert(Fault::TransportInvariant);
                return self.fail("Нарушено состояние паузы во время перемотки.".into());
            }
            let Some(elapsed) = self.clock.now_ms().checked_sub(seek.started_ms) else {
                self.faults.insert(Fault::ClockDiscontinuity);
                return self.fail("Обратное движение часов во время перемотки.".into());
            };
            if elapsed >= SEEK_TIMEOUT_MS {
                self.faults.insert(Fault::SeekTimeout);
                return self.fail("Не удалось подготовить перемотку за 120 секунд.".into());
            }
            match self.audio.poll_seek_cancellable() {
                Ok(false) => return Ok(()),
                Err(error) => return self.fail(error),
                Ok(true) => {}
            }
            self.admit_owned()?;
            if !self.keys.voice_held()
                || self.keys.phase() != Phase::Paused
                || self.keys.held_count() != 1
                || self.audio.status().state != State::Paused
                || self.audio.status().queued != 0
            {
                return self.fail("Не подтверждена безопасная пауза после перемотки.".into());
            }
            match self.audio.clock_frame_cancellable() {
                Ok(frame) if frame == seek.frame => {}
                Ok(_) => {
                    self.faults.insert(Fault::SeekPosition);
                    return self.fail("Не подтверждена новая позиция звуковой шкалы.".into());
                }
                Err(error) => return self.fail(error),
            }
            // Only this acknowledged operation permits a backward clock
            // move. All ordinary pause/play observations remain monotonic.
            self.last_frame = seek.frame;
            self.seek = None;
            self.midi_done = self.driver.as_ref().is_some_and(Driver::finished)
                || self.manual_end.is_some_and(|end| seek.frame >= end)
                || self
                    .manual_step
                    .as_ref()
                    .is_some_and(|plan| plan.midi_done(seek.frame));
            return Ok(());
        }
        if self.launch.stage() == Stage::Playing {
            if let Err(error) = self.audio.pump_cancellable() {
                return self.fail(error);
            }
            self.admit_owned()?;
            let frame = match self.observe_frame() {
                Ok(frame) => frame,
                Err(error) => return self.fail(error),
            };
            if self.manual_end.is_some_and(|end| frame >= end)
                || self
                    .manual_step
                    .as_ref()
                    .is_some_and(|plan| plan.midi_done(frame))
            {
                self.midi_done = true;
            }
            if self.audio.at_fence()
                && let Err(error) = self.audio.quiet_health_cancellable()
            {
                return self.fail(error);
            }
            if let Some(driver) = &mut self.driver {
                let keys = &mut self.keys;
                let audio = &self.audio;
                let session = self.session;
                let clock = &self.clock;
                let first_midi = &mut self.start_timing.first_midi_ms;
                let vocal_observed_ms = &mut self.start_timing.vocal_observed_ms;
                let last_frame = &mut self.last_frame;
                let faults = &mut self.faults;
                let terminal_acks = &mut self.terminal_acks;
                let result = driver.advance_clocked_delivery_cancellable(
                    || {
                        Self::observe_primary_frame(
                            audio,
                            clock,
                            last_frame,
                            vocal_observed_ms,
                            faults,
                        )
                    },
                    || clock.now_ms(),
                    |key, edge, kind| {
                        keys.check_target()?;
                        audio.check_current_cancellable()?;
                        match edge {
                            super::input::Edge::Down if audio.status().state == State::Playing => {
                                let owned_before = keys.owned_music(key);
                                let result = keys.music_down_cancellable(session, key);
                                let accepted = !owned_before && keys.owned_music(key);
                                // A post-ACK admission failure prevents the
                                // Driver cursor commit, but the acknowledged
                                // Down remains owned until explicit cleanup.
                                if result.is_err() && accepted {
                                    terminal_acks[usize::from(kind == DeliveryKind::Restore)] += 1;
                                }
                                if accepted && first_midi.is_none() && !matches!(key.0, 0x2a | 0x36)
                                {
                                    *first_midi = Some(clock.now_ms());
                                }
                                result
                            }
                            super::input::Edge::Down => Err("Атака после конца шкалы.".into()),
                            super::input::Edge::Up => keys.music_up_cancellable(session, key),
                        }
                    },
                );
                if let Err(error) = result {
                    return self.fail(error);
                }
                if driver.finished() {
                    if self.keys.held_count() != 1 || !self.keys.voice_held() {
                        return self.fail("Музыкальные удержания не завершены.".into());
                    }
                    self.midi_done = true;
                }
            }
            if self.midi_done && self.audio.status().state == State::Finished {
                let effect = self.acknowledge(Event::Finished)?;
                return self.dispatch(effect);
            }
        } else if let Err(error) = self.audio.quiet_health_cancellable() {
            return self.fail(error);
        }
        if self.launch.stage() == Stage::Interacting
            && self.e_up_at.is_some_and(|at| self.clock.now_ms() >= at)
        {
            self.e_up_at = None;
            if let Err(error) = self.keys.interaction_up_cancellable(self.session) {
                return self.fail(error);
            }
            let effect = self.acknowledge(Event::InteractionDone)?;
            return self.dispatch(effect);
        }
        let effect = self.acknowledge(Event::Poll)?;
        self.dispatch(effect)
    }

    pub fn manual_ready_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.launch.stage() != Stage::ManualReady {
            return Err("Сначала дождитесь активации голоса.".into());
        }
        let effect = self.acknowledge(Event::ManualReady)?;
        self.dispatch(effect)
    }

    /// Observed user input only. Never generates keyboard events.
    pub fn manual_note_cancellable(
        &mut self,
        session: u64,
        pitch: u8,
        down: bool,
        repeated: bool,
    ) -> Result<(), OperationError> {
        self.observe_manual(session, |plan, waiting| {
            plan.observe(waiting, pitch, down, repeated)
        })
    }

    /// A complete foreground keyboard sample belongs to one displayed
    /// chord, including when distinct musical onsets share one PCM frame.
    /// The first sample after an explicit Resume establishes the current
    /// holds without credit; preserve original pitch/Up pairing in Notes.
    pub fn manual_sample_cancellable(
        &mut self,
        session: u64,
        edges: &[(u8, bool)],
    ) -> Result<(), OperationError> {
        let baseline = self.manual_resume_baseline;
        self.observe_manual(session, |plan, waiting| {
            plan.observe_sample(waiting && !baseline, edges)
        })?;
        self.manual_resume_baseline = false;
        Ok(())
    }

    fn observe_manual(
        &mut self,
        session: u64,
        observe: impl FnOnce(&mut ManualPlan, bool) -> bool,
    ) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.manual_step.is_none()
            || !matches!(self.launch.stage(), Stage::Playing | Stage::Paused)
        {
            return Err("Нет активного ручного выступления.".into());
        }
        self.admit_owned()?;
        if !self.keys.voice_held() {
            return self.fail(UNSAFE.into());
        }
        if self.seeking() {
            // The owner discards and reseeds its observed physical notes
            // after acknowledgement. Pending seek edges earn no credit.
            return Ok(());
        }
        let waiting = self.waiting_for_chord();
        let plan = self.manual_step.as_mut().expect("checked manual mode");
        let previous = plan.fence();
        if observe(plan, waiting) {
            let next = plan.fence();
            // Several distinct musical onsets can round to the same PCM
            // frame. Stay silent until every such chord is completed.
            if next == previous {
                return Ok(());
            }
            if let Err(error) = self.audio.set_fence_cancellable(next) {
                return self.fail(error);
            }
            match self.audio.resume_cancellable() {
                Ok(true) => {}
                Ok(false) => return self.fail(OperationError::Cancelled),
                Err(error) => return self.fail(error),
            }
        }
        Ok(())
    }

    pub fn toggle_pause_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.seeking() {
            return Err("Дождитесь завершения перемотки или нажмите Стоп.".into());
        }
        if !matches!(self.launch.stage(), Stage::Playing | Stage::Paused) {
            return Err("Пауза недоступна в этой фазе.".into());
        }
        let effect = self.acknowledge(Event::TogglePause)?;
        self.dispatch(effect)
    }

    /// Request one shared MIDI/vocal position from an ordinary pause.
    /// Musical holds have already been released, voice remains owned,
    /// and no interaction or playback is restarted. The owner keeps
    /// polling health/Stop while the existing decoder prepares the range.
    pub fn seek_cancellable(&mut self, session: u64, frame: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.closed || self.launch.stage() != Stage::Paused || self.seeking() {
            return Err("Перемотка доступна только после завершённой паузы.".into());
        }
        if frame > self.audio.timeline().duration()
            || self.driver.is_none() && self.manual_end.is_none() && self.manual_step.is_none()
        {
            return Err("Нет подготовленной позиции MIDI и вокала для перемотки.".into());
        }
        self.admit_owned()?;
        if !self.keys.voice_held()
            || self.keys.phase() != Phase::Paused
            || self.keys.held_count() != 1
        {
            return self.fail(UNSAFE.into());
        }
        if let Err(error) = self.audio.quiet_health_cancellable() {
            return self.fail(error);
        }
        if let Some(driver) = &mut self.driver
            && let Err(error) = driver.seek(frame)
        {
            return self.fail(error.into());
        }
        if let Some(plan) = &mut self.manual_step
            && let Err(error) = plan.seek(frame)
        {
            return self.fail(error.into());
        }
        let fence = self
            .manual_step
            .as_ref()
            .map_or(self.audio.timeline().duration(), ManualPlan::fence);
        self.seek = Some(PendingSeek {
            frame,
            started_ms: self.clock.now_ms(),
        });
        if let Err(error) = self.audio.begin_seek_cancellable(frame, fence) {
            return self.fail(error);
        }
        Ok(())
    }

    fn check_session(&self, session: u64) -> Result<(), String> {
        if session != self.session {
            Err(STALE.into())
        } else {
            Ok(())
        }
    }

    /// Called only by the planned MIDI scheduler, never from local preview.
    pub fn music_down_cancellable(
        &mut self,
        session: u64,
        key: PhysicalKey,
    ) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.launch.stage() != Stage::Playing
            || self.midi_done
            || self.driver.is_some()
            || self.manual_end.is_some()
            || self.manual_step.is_some()
        {
            return Err("Музыкальный ввод сейчас недоступен.".into());
        }
        self.admit_owned()?;
        if self.audio.status().state != State::Playing {
            return self.fail("Музыкальная атака после окончания общей шкалы.".into());
        }
        if let Err(error) = self.keys.music_down_cancellable(session, key) {
            return self.fail(error);
        }
        if self.start_timing.first_midi_ms.is_none() && !matches!(key.0, 0x2a | 0x36) {
            self.start_timing.first_midi_ms = Some(self.clock.now_ms());
        }
        Ok(())
    }

    pub fn music_up_cancellable(
        &mut self,
        session: u64,
        key: PhysicalKey,
    ) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.launch.stage() != Stage::Playing
            || self.midi_done
            || self.driver.is_some()
            || self.manual_end.is_some()
            || self.manual_step.is_some()
        {
            return Err("Музыкальный ввод сейчас недоступен.".into());
        }
        self.admit_owned()?;
        if let Err(error) = self.keys.music_up_cancellable(session, key) {
            return self.fail(error);
        }
        Ok(())
    }

    pub fn midi_finished_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.launch.stage() != Stage::Playing
            || self.driver.is_some()
            || self.manual_end.is_some()
            || self.manual_step.is_some()
        {
            return Err("Ручное завершение недоступно в этой фазе.".into());
        }
        if self.keys.held_count() != 1 || !self.keys.voice_held() {
            return self.fail("Музыкальные удержания не завершены.".into());
        }
        self.midi_done = true;
        // Do not release the voice if the longer vocal still plays.
        self.poll_cancellable()
    }

    pub fn stop(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        if self.cleanup_confirmed() {
            return Ok(());
        }
        if self.launch.stage() == Stage::Idle {
            return self.cleanup();
        }
        let effect = self.acknowledge(Event::Stop).map_err(String::from)?;
        self.dispatch(effect).map_err(Into::into)
    }
}

impl<B: InputBackend, A: VocalPort, C: Clock> Drop for Performance<B, A, C> {
    fn drop(&mut self) {
        let _ = self.stop(self.session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{input::Edge, voice_key::VoiceKey};
    use pianino_assist::majestic::{Key, Layout};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    const E: PhysicalKey = PhysicalKey(0x12);
    const A: PhysicalKey = PhysicalKey(0x1e);
    const F8: PhysicalKey = PhysicalKey(0x42);

    #[derive(Clone, Default)]
    struct TestClock(Rc<Cell<u64>>);

    impl Clock for TestClock {
        fn now_ms(&self) -> u64 {
            self.0.get()
        }
    }

    impl TestClock {
        fn set(&self, ms: u64) {
            self.0.set(ms);
        }
    }

    #[derive(Clone, Copy)]
    enum Revocation {
        Focus,
        Audio,
    }

    type PrimaryObservation = Result<u64, &'static str>;
    type DelayedPrimaryObservation = (u64, PrimaryObservation);

    #[derive(Clone, Default)]
    struct Fixture {
        clock: TestClock,
        events: Rc<RefCell<Vec<String>>>,
        focus: Rc<Cell<bool>>,
        finish_audio: Rc<Cell<bool>>,
        requested_frame: Rc<Cell<u64>>,
        pause_frame: Rc<Cell<Option<u64>>>,
        fail_audio_stop: Rc<Cell<bool>>,
        reset_failure: Rc<Cell<Option<&'static str>>>,
        finish_failure: Rc<Cell<bool>>,
        panic_audio_stop: Rc<Cell<bool>>,
        fail_voice_up: Rc<Cell<bool>>,
        fail_health: Rc<Cell<bool>>,
        seek_blocked: Rc<Cell<bool>>,
        fail_seek: Rc<Cell<bool>>,
        device_frame: Rc<Cell<Option<PrimaryObservation>>>,
        after_music_ack: Rc<Cell<Option<DelayedPrimaryObservation>>>,
        revoke_after_music_ack: Rc<Cell<Option<Revocation>>>,
        audio_revoked: Rc<Cell<bool>>,
        stopped: Rc<Cell<bool>>,
        cancel_after_down: Rc<Cell<Option<PhysicalKey>>>,
        reject_music_down: Rc<Cell<bool>>,
        cancel_on_health: Rc<Cell<bool>>,
    }

    impl Fixture {
        fn new() -> Self {
            let result = Self::default();
            result.focus.set(true);
            result
        }

        fn push(&self, value: &str) {
            self.events.borrow_mut().push(value.into());
        }
    }

    impl InputBackend for Fixture {
        fn target_current(&self) -> bool {
            self.focus.get() && !self.stopped.get()
        }

        fn check_target(&self) -> Result<(), OperationError> {
            if !self.focus.get() {
                Err("fixture focus fault".into())
            } else if self.stopped.get() {
                Err(OperationError::Cancelled)
            } else {
                Ok(())
            }
        }

        fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
            Ok(false)
        }

        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            if edge == Edge::Down && self.cancel_after_down.get() == Some(key) {
                self.stopped.set(true);
            }
            if edge == Edge::Down && key == A && self.reject_music_down.get() {
                return Err("fixture missing Down ACK".into());
            }
            self.push(&format!("{:02x}:{edge:?}", key.0));
            if key == A && edge == Edge::Down {
                match self.revoke_after_music_ack.take() {
                    Some(Revocation::Focus) => self.focus.set(false),
                    Some(Revocation::Audio) => self.audio_revoked.set(true),
                    None => {}
                }
            }
            let delay = if key == A && edge == Edge::Down {
                self.after_music_ack.take().map(|(delay, frame)| {
                    self.device_frame.set(Some(frame));
                    delay
                })
            } else {
                None
            };
            self.clock.set(self.clock.now_ms() + delay.unwrap_or(7));
            if key == F8 && edge == Edge::Up && self.fail_voice_up.get() {
                return Err("fixture voice release failed".into());
            }
            Ok(())
        }
    }

    struct Audio {
        fixture: Fixture,
        state: State,
        frame: u64,
        timeline: Timeline,
        fence: u64,
    }

    impl VocalPort for Audio {
        fn session(&self) -> u64 {
            1
        }

        fn current(&self) -> bool {
            self.state != State::Stopped && !self.fixture.audio_revoked.get()
        }

        fn status(&self) -> Status {
            Status {
                state: self.state,
                position: self.frame,
                duration: self.timeline.duration(),
                queued: 0,
            }
        }

        fn timeline(&self) -> Timeline {
            self.timeline
        }

        fn clock_frame(&self) -> Result<u64, String> {
            self.fixture
                .device_frame
                .get()
                .unwrap_or(Ok(self.frame))
                .map_err(str::to_owned)
        }

        fn set_fence(&mut self, frame: u64) -> Result<(), String> {
            if frame > self.timeline.duration()
                || frame < self.frame
                || !(self.state == State::Ready || self.at_fence() && frame > self.fence)
            {
                return Err("invalid test fence".into());
            }
            self.fence = frame;
            Ok(())
        }

        fn at_fence(&self) -> bool {
            self.state == State::Paused
                && self.fence < self.timeline.duration()
                && self.frame == self.fence
        }

        fn quiet_health(&mut self) -> Result<(), String> {
            if self.fixture.cancel_on_health.get() {
                self.fixture.stopped.set(true);
            }
            if self.fixture.fail_health.get() {
                Err("audio disconnected".into())
            } else {
                Ok(())
            }
        }

        fn start(&mut self) -> Result<bool, String> {
            self.fixture.push("audio:start");
            self.state = if self.fence == 0 {
                State::Paused
            } else {
                State::Playing
            };
            Ok(true)
        }

        fn pause(&mut self) -> Result<(), String> {
            self.fixture.push("audio:pause");
            if let Some(frame) = self.fixture.pause_frame.get() {
                self.frame = frame;
            }
            self.state = State::Paused;
            Ok(())
        }

        fn resume(&mut self) -> Result<bool, String> {
            if self.at_fence() {
                return Err("unreleased test fence".into());
            }
            self.fixture.push("audio:resume");
            self.state = State::Playing;
            Ok(true)
        }

        fn begin_seek(&mut self, frame: u64, fence: u64) -> Result<(), String> {
            self.fixture.push("audio:seek");
            if self.fixture.fail_seek.get() {
                return Err("fixture seek reset failed".into());
            }
            assert_eq!(self.state, State::Paused);
            assert!(frame <= fence && fence <= self.timeline.duration());
            self.frame = frame;
            self.fence = fence;
            self.fixture.requested_frame.set(frame);
            Ok(())
        }

        fn poll_seek(&mut self) -> Result<bool, String> {
            self.quiet_health()?;
            Ok(!self.fixture.seek_blocked.get())
        }

        fn pump(&mut self) -> Result<bool, String> {
            if self.state == State::Playing {
                let requested = if self.fixture.finish_audio.get() {
                    self.timeline.duration()
                } else {
                    self.fixture.requested_frame.get()
                };
                self.frame = requested.min(self.fence);
                if self.frame == self.fence {
                    if self.fence == self.timeline.duration() {
                        self.state = State::Finished;
                        return Ok(true);
                    }
                    self.state = State::Paused;
                }
            }
            Ok(false)
        }

        fn stop(&mut self) -> Result<(), String> {
            self.fixture.push("audio:stop");
            assert!(
                !self.fixture.panic_audio_stop.replace(false),
                "fixture reset panic"
            );
            if self.fixture.fail_audio_stop.get() {
                return Err("fixture reset failed".into());
            }
            if let Some(error) = self.fixture.reset_failure.get() {
                return Err(error.into());
            }
            self.state = State::Stopped;
            self.frame = 0;
            Ok(())
        }

        fn finish_source(&mut self) -> Result<(), String> {
            assert_eq!(self.state, State::Stopped);
            self.fixture.push("source:join");
            if self.fixture.finish_failure.get() {
                Err("fixture late decoder fault".into())
            } else {
                Ok(())
            }
        }
    }

    type TestPerformance = Performance<Fixture, Audio, TestClock>;

    fn make(f: &Fixture, auto: bool) -> TestPerformance {
        make_with_timeline(f, auto, Timeline::new(100, 100, 0).unwrap())
    }

    fn make_with_timeline(f: &Fixture, auto: bool, timeline: Timeline) -> TestPerformance {
        let mut layout: Layout = [None; 128];
        layout[60] = Some(Key {
            code: 0x1e,
            shift: false,
        });
        make_with_layout(f, auto, timeline, &layout)
    }

    fn make_with_layout(
        f: &Fixture,
        auto: bool,
        timeline: Timeline,
        layout: &Layout,
    ) -> TestPerformance {
        let voice = VoiceKey::validate(F8, E, &[]).unwrap();
        let config = Config {
            voice,
            interaction: E,
            automatic_interaction: auto,
            seating_ms: 250,
        };
        let keys = Ledger::new(f.clone(), 1, voice, E, auto, layout, &[]).unwrap();
        let audio = Audio {
            fixture: f.clone(),
            state: State::Ready,
            frame: 0,
            timeline,
            fence: timeline.duration(),
        };
        Performance::new(keys, audio, f.clock.clone(), config).unwrap()
    }

    fn playing(f: &Fixture) -> TestPerformance {
        let mut p = make(f, true);
        p.start(true).unwrap();
        f.clock.set(1007);
        p.poll().unwrap();
        f.clock.set(1044);
        p.poll().unwrap();
        f.clock.set(1301);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Playing);
        p
    }

    #[test]
    fn accepted_voice_down_then_stop_is_cancelled_and_releases_the_owned_voice() {
        let f = Fixture::new();
        let mut p = make(&f, true);
        f.cancel_after_down.set(Some(F8));
        assert_eq!(p.start_cancellable(true), Err(OperationError::Cancelled));
        assert_eq!(p.stage(), Stage::Stopped);
        assert!(p.cleanup_confirmed());
        assert!(!p.voice_held());
        assert!(p.last_error().is_none());
        assert!(p.audio_faults().is_empty());
        assert_eq!(&*f.events.borrow(), &["42:Down", "audio:stop", "42:Up"]);
    }

    #[test]
    fn stop_between_owner_poll_and_performance_poll_keeps_normal_cleanup() {
        let f = Fixture::new();
        let mut p = playing(&f);
        f.stopped.set(true);
        assert_eq!(p.poll_cancellable(), Err(OperationError::Cancelled));
        assert_eq!(p.stage(), Stage::Stopped);
        assert!(p.cleanup_confirmed());
        assert!(p.last_error().is_none());
        assert!(p.audio_faults().is_empty());
    }

    #[test]
    fn audio_fault_returned_with_stop_is_retained_before_cleanup() {
        let f = Fixture::new();
        let mut p = make(&f, true);
        p.start(true).unwrap();
        f.cancel_on_health.set(true);
        f.fail_health.set(true);
        assert_eq!(
            p.poll_cancellable(),
            Err(OperationError::Fault("audio disconnected".into()))
        );
        assert_eq!(p.stage(), Stage::Error);
        assert_eq!(p.last_error(), Some("audio disconnected"));
        assert!(p.cleanup_confirmed());
    }

    #[test]
    fn cancelled_voice_start_cannot_hide_failed_audio_reset() {
        let f = Fixture::new();
        let mut p = make(&f, true);
        f.cancel_after_down.set(Some(F8));
        f.fail_audio_stop.set(true);
        assert_eq!(
            p.start_cancellable(true),
            Err(OperationError::Fault("fixture reset failed".into()))
        );
        assert_eq!(p.stage(), Stage::CleanupFailed);
        assert!(!p.cleanup_confirmed());
        assert!(!p.voice_held());
        f.fail_audio_stop.set(false);
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
        assert_eq!(p.stage(), Stage::Error);
        assert_eq!(p.last_error(), Some("fixture reset failed"));
    }

    #[test]
    fn scheduled_post_ack_stop_counts_only_the_accepted_down_before_cleanup() {
        for reject in [false, true] {
            let f = Fixture::new();
            let mut p = chord_performance(&f);
            f.cancel_after_down.set(Some(A));
            f.reject_music_down.set(reject);
            let expected = if reject {
                OperationError::Fault("fixture missing Down ACK".into())
            } else {
                OperationError::Cancelled
            };
            assert_eq!(p.poll_cancellable(), Err(expected));
            assert_eq!(p.timing_stats().unwrap().delivered, usize::from(!reject));
            assert_eq!(p.timing_stats().unwrap().restored, 0);
            assert_eq!(
                p.stage(),
                if reject { Stage::Error } else { Stage::Stopped }
            );
            assert!(p.cleanup_confirmed());
            assert!(!f.events.borrow().iter().any(|event| event == "1f:Down"));
            assert_eq!(
                f.events
                    .borrow()
                    .iter()
                    .filter(|event| event.as_str() == "1e:Up")
                    .count(),
                usize::from(!reject)
            );
            p.stop(1).unwrap();
            assert_eq!(p.timing_stats().unwrap().delivered, usize::from(!reject));
        }
    }

    #[test]
    fn restored_post_ack_stop_does_not_count_a_new_planned_attack_or_cleanup_up() {
        let f = Fixture::new();
        let mut p = chord_performance(&f);
        p.poll().unwrap();
        assert_eq!(p.timing_stats().unwrap().delivered, 2);
        p.toggle_pause(1).unwrap();
        p.seek(1, 1).unwrap();
        p.poll().unwrap();
        p.toggle_pause(1).unwrap();
        f.clock.set(f.clock.now_ms() + 100);
        f.cancel_after_down.set(Some(A));
        assert_eq!(p.poll_cancellable(), Err(OperationError::Cancelled));
        assert_eq!(p.timing_stats().unwrap().delivered, 2);
        assert_eq!(p.timing_stats().unwrap().restored, 1);
        assert_eq!(p.stage(), Stage::Stopped);
        assert!(p.cleanup_confirmed());
    }

    #[test]
    fn exact_sequence_uses_acknowledged_edges_and_no_early_audio() {
        let f = Fixture::new();
        let mut p = make(&f, true);
        assert!(p.start(false).is_err());
        assert!(f.events.borrow().is_empty());
        p.start(true).unwrap();
        f.clock.set(1006);
        p.poll().unwrap();
        assert_eq!(*f.events.borrow(), ["42:Down"]);
        f.clock.set(1007);
        p.poll().unwrap();
        assert_eq!(*f.events.borrow(), ["42:Down", "12:Down"]);
        f.clock.set(1043);
        p.poll().unwrap();
        assert_eq!(f.events.borrow().len(), 2);
        f.clock.set(1044);
        p.poll().unwrap();
        f.clock.set(1300);
        p.poll().unwrap();
        assert_eq!(*f.events.borrow(), ["42:Down", "12:Down", "12:Up"]);
        f.clock.set(1301);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Playing);
        assert_eq!(f.events.borrow().last().unwrap(), "audio:start");
        let t = p.start_timing();
        assert_eq!(t.voice_ms, Some(7));
        assert_eq!(t.interaction_down_ms, Some(1014));
        assert_eq!(t.voice_lead_ms(), Some(1007));
        assert_eq!(t.interaction_up_ms, Some(1051));
        assert_eq!(t.transport_ms, Some(1301));
        assert_eq!(t.manual_ready_ms, None);
        assert_eq!(t.first_midi_ms, None);
        assert_eq!(t.vocal_observed_ms, None);
        p.stop(1).unwrap();
        assert_eq!(p.start_timing().cleaned_ms, Some(1308));
    }

    #[test]
    fn pause_keeps_voice_and_stop_precedes_voice_release() {
        let f = Fixture::new();
        let mut p = playing(&f);
        p.music_down(1, A).unwrap();
        p.toggle_pause(1).unwrap();
        assert_eq!(p.stage(), Stage::Paused);
        p.toggle_pause(1).unwrap();
        assert_eq!(p.stage(), Stage::Playing);
        p.stop(1).unwrap();
        assert_eq!(p.stage(), Stage::Stopped);
        assert!(p.cleanup_confirmed());
        assert_eq!(
            &f.events.borrow()[4..],
            [
                "1e:Down",
                "audio:pause",
                "1e:Up",
                "audio:resume",
                "audio:stop",
                "42:Up"
            ]
        );
    }

    #[test]
    fn stop_during_e_hold_clears_owned_keys_and_invalidates_delayed_start() {
        let f = Fixture::new();
        let mut p = make(&f, true);
        p.start(true).unwrap();
        f.clock.set(1007);
        p.poll().unwrap();
        p.stop(1).unwrap();
        f.clock.set(5000);
        p.poll().unwrap();
        assert_eq!(
            *f.events.borrow(),
            ["42:Down", "12:Down", "audio:stop", "12:Up", "42:Up"]
        );
        assert!(p.start(true).is_err());
    }

    #[test]
    fn manual_ready_requires_explicit_ack_and_no_automatic_e() {
        let f = Fixture::new();
        let mut p = make(&f, false);
        p.start(true).unwrap();
        assert!(p.manual_ready(1).is_err());
        f.clock.set(1007);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::ManualReady);
        assert!(p.manual_ready(2).is_err());
        p.manual_ready(1).unwrap();
        f.clock.set(1257);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Playing);
        assert_eq!(*f.events.borrow(), ["42:Down", "audio:start"]);
        let t = p.start_timing();
        assert_eq!(t.voice_ms, Some(7));
        assert_eq!(t.manual_ready_ms, Some(1007));
        assert_eq!(t.transport_ms, Some(1257));
        assert_eq!(t.voice_lead_ms(), None);
        assert_eq!(t.interaction_up_ms, None);
    }

    #[test]
    fn lost_focus_or_disconnected_audio_during_delay_fails_closed() {
        for focus in [false, true] {
            let f = Fixture::new();
            let mut p = make(&f, true);
            p.start(true).unwrap();
            f.focus.set(focus);
            f.fail_health.set(focus);
            f.clock.set(1007);
            assert!(p.poll().is_err());
            assert_eq!(p.stage(), Stage::Error);
            assert!(p.cleanup_confirmed());
            assert_eq!(*f.events.borrow(), ["42:Down", "audio:stop", "42:Up"]);
        }
    }

    #[test]
    fn cleanup_failure_blocks_restart_but_attempts_keys_and_accepts_retry() {
        let f = Fixture::new();
        let mut p = playing(&f);
        f.fail_audio_stop.set(true);
        assert!(p.stop(1).is_err());
        assert_eq!(p.stage(), Stage::CleanupFailed);
        assert!(!p.cleanup_confirmed());
        assert_eq!(f.events.borrow().last().unwrap(), "42:Up");
        assert!(p.start(true).is_err());
        f.fail_audio_stop.set(false);
        p.stop(1).unwrap();
        assert_eq!(p.stage(), Stage::Error);
        assert!(p.cleanup_confirmed());
    }

    #[test]
    fn source_finalization_waits_for_audio_and_every_owned_key() {
        let f = Fixture::new();
        let mut p = playing(&f);
        p.music_down(1, A).unwrap();
        let before = f.events.borrow().clone();
        assert!(p.finish_source(1).is_err());
        assert_eq!(*f.events.borrow(), before);
        f.fail_voice_up.set(true);
        assert!(p.stop(1).is_err());
        assert!(!p.cleanup_confirmed());
        assert!(p.voice_held());
        assert!(p.finish_source(1).is_err());
        assert!(!f.events.borrow().iter().any(|event| event == "source:join"));
        f.fail_voice_up.set(false);
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
        p.finish_source(1).unwrap();
        assert_eq!(
            &f.events.borrow()[before.len()..],
            ["audio:stop", "1e:Up", "42:Up", "42:Up", "source:join"]
        );
    }

    #[test]
    fn late_source_fault_prevents_success_but_keeps_confirmed_cleanup() {
        for completed in [false, true] {
            let f = Fixture::new();
            let mut p = playing(&f);
            if completed {
                p.midi_finished(1).unwrap();
                f.finish_audio.set(true);
                p.poll().unwrap();
                assert_eq!(p.stage(), Stage::Completed);
            } else {
                p.stop(1).unwrap();
                assert_eq!(p.stage(), Stage::Stopped);
            }
            assert!(p.cleanup_confirmed());
            f.finish_failure.set(true);
            assert_eq!(p.finish_source(1), Err("fixture late decoder fault".into()));
            assert_eq!(p.stage(), Stage::Error);
            assert!(p.cleanup_confirmed());
            assert!(!p.voice_held());
            assert_eq!(p.last_error(), Some("fixture late decoder fault"));
            assert!(p.audio_faults().contains(Fault::Decoder));
            assert_eq!(
                &f.events.borrow()[4..],
                ["audio:stop", "42:Up", "source:join"]
            );
        }
    }

    #[test]
    fn first_fault_survives_distinct_cleanup_retries_and_late_decoder_fault() {
        let f = Fixture::new();
        let mut p = make(&f, true);
        p.start(true).unwrap();
        f.fail_health.set(true);
        f.reset_failure.set(Some("first Reset failure"));
        let initial = p.poll().unwrap_err();
        assert!(initial.starts_with("audio disconnected"));
        assert!(initial.contains("first Reset failure"));
        assert_eq!(p.last_error(), Some(initial.as_str()));
        assert!(!p.cleanup_confirmed());
        f.reset_failure.set(Some("second Reset failure"));
        assert_eq!(p.stop(1), Err("second Reset failure".into()));
        assert_eq!(p.last_error(), Some(initial.as_str()));
        f.reset_failure.set(None);
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
        f.finish_failure.set(true);
        assert_eq!(p.finish_source(1), Err("fixture late decoder fault".into()));
        assert_eq!(p.last_error(), Some(initial.as_str()));
        assert_eq!(p.stage(), Stage::Error);
        assert!(p.cleanup_confirmed());
    }

    #[test]
    fn audio_cleanup_unwind_does_not_skip_owned_key_release() {
        let f = Fixture::new();
        let mut p = playing(&f);
        p.music_down(1, A).unwrap();
        f.panic_audio_stop.set(true);
        assert!(p.stop(1).is_err());
        assert_eq!(p.stage(), Stage::CleanupFailed);
        assert!(!p.cleanup_confirmed());
        assert!(!p.voice_held());
        assert_eq!(&f.events.borrow()[5..], ["audio:stop", "1e:Up", "42:Up"]);
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
        assert_eq!(f.events.borrow().last().unwrap(), "audio:stop");
    }

    #[test]
    fn key_release_retry_does_not_reset_audio_again() {
        let f = Fixture::new();
        let mut p = playing(&f);
        p.music_down(1, A).unwrap();
        f.fail_voice_up.set(true);
        assert!(p.stop(1).is_err());
        assert_eq!(p.stage(), Stage::CleanupFailed);
        assert!(p.voice_held());
        assert!(!p.cleanup_confirmed());
        // The endpoint was already stopped. Its later failure must not
        // prevent retrying and confirming the one remaining owned key.
        f.fail_audio_stop.set(true);
        f.fail_voice_up.set(false);
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
        assert!(!p.voice_held());
        p.stop(1).unwrap();
        assert_eq!(
            &f.events.borrow()[5..],
            ["audio:stop", "1e:Up", "42:Up", "42:Up"]
        );
    }

    #[test]
    fn late_attack_after_drain_fails_without_new_key_down() {
        let f = Fixture::new();
        let mut p = playing(&f);
        f.finish_audio.set(true);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Playing);
        assert!(p.music_down(1, A).is_err());
        assert_eq!(p.stage(), Stage::Error);
        assert!(p.cleanup_confirmed());
        assert!(!f.events.borrow().iter().any(|e| e == "1e:Down"));
    }

    #[test]
    fn focus_loss_on_note_release_stops_all_owned_input() {
        let f = Fixture::new();
        let mut p = playing(&f);
        p.music_down(1, A).unwrap();
        f.focus.set(false);
        assert!(p.music_up(1, A).is_err());
        assert_eq!(p.stage(), Stage::Error);
        assert_eq!(&f.events.borrow()[5..], ["audio:stop", "1e:Up", "42:Up"]);
        assert!(p.cleanup_confirmed());
    }

    fn planned() -> super::super::scheduler::KeyPlan {
        use pianino_assist::majestic::{KeyDeadline, Timing};
        super::super::scheduler::KeyPlan::from_deadlines(
            &[
                KeyDeadline {
                    at_us: 0,
                    code: 0x1e,
                    down: true,
                },
                KeyDeadline {
                    at_us: 20_000,
                    code: 0x1e,
                    down: false,
                },
            ],
            4410,
            Timing {
                hold_ms: 20,
                key_gap_ms: 8,
                modifier_lead_ms: 2,
                max_notes_per_burst: 128,
                ..Timing::default()
            },
            8820,
            0,
            0,
        )
        .unwrap()
    }

    fn start_planned(p: &mut TestPerformance, f: &Fixture) {
        p.start(true).unwrap();
        f.clock.set(1007);
        p.poll().unwrap();
        f.clock.set(1044);
        p.poll().unwrap();
        f.clock.set(1301);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Playing);
    }

    #[test]
    fn automatic_driver_dispatches_only_from_shared_audio_frames() {
        let f = Fixture::new();
        let plan = planned();
        let mut p = make_with_timeline(&f, true, plan.timeline());
        p.install_driver(plan.driver(20).unwrap()).unwrap();
        start_planned(&mut p, &f);
        assert!(p.music_down(1, A).is_err());
        p.poll().unwrap();
        assert_eq!(f.events.borrow().last().unwrap(), "1e:Down");
        assert_eq!(p.start_timing().first_midi_ms, Some(1308));
        assert_eq!(p.start_timing().vocal_observed_ms, None);
        f.clock.set(1400);
        f.requested_frame.set(882);
        p.poll().unwrap();
        assert_eq!(f.events.borrow().last().unwrap(), "1e:Up");
        assert_eq!(p.start_timing().vocal_observed_ms, Some(1400));
        assert_eq!(p.stage(), Stage::Playing);
        f.finish_audio.set(true);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Completed);
        assert!(p.cleanup_confirmed());
    }

    fn chord_performance(f: &Fixture) -> TestPerformance {
        use pianino_assist::majestic::{KeyDeadline, Timing};
        let deadlines = [
            KeyDeadline {
                at_us: 0,
                code: 0x1e,
                down: true,
            },
            KeyDeadline {
                at_us: 0,
                code: 0x1f,
                down: true,
            },
            KeyDeadline {
                at_us: 60_000,
                code: 0x1e,
                down: false,
            },
            KeyDeadline {
                at_us: 60_000,
                code: 0x1f,
                down: false,
            },
        ];
        let plan = super::super::scheduler::KeyPlan::from_deadlines(
            &deadlines,
            4410,
            Timing {
                max_notes_per_burst: 128,
                ..Timing::default()
            },
            8820,
            0,
            0,
        )
        .unwrap();
        let mut layout = [None; 128];
        layout[60] = Some(Key {
            code: 0x1e,
            shift: false,
        });
        layout[62] = Some(Key {
            code: 0x1f,
            shift: false,
        });
        let mut performance = make_with_layout(f, true, plan.timeline(), &layout);
        performance
            .install_driver(plan.driver(20).unwrap())
            .unwrap();
        start_planned(&mut performance, f);
        performance
    }

    #[test]
    fn advancing_primary_clock_after_ack_blocks_late_chord_attack_and_releases_voice() {
        let f = Fixture::new();
        let mut p = chord_performance(&f);
        f.after_music_ack.set(Some((40, Ok(1764))));
        assert!(p.poll().is_err());
        assert_eq!(p.stage(), Stage::Error);
        assert!(p.cleanup_confirmed());
        assert!(!p.voice_held());
        assert_eq!(
            &f.events.borrow()[4..],
            ["1e:Down", "audio:stop", "1e:Up", "42:Up"]
        );
        let timing = p.timing_stats().unwrap();
        assert_eq!(timing.delivered, 1);
        assert_eq!(timing.max_due_lag_frames, 1764);
        assert!(timing.deadline_failed);
    }

    #[test]
    fn drained_primary_clock_after_ack_forbids_the_remaining_chord_attack() {
        let f = Fixture::new();
        let mut p = chord_performance(&f);
        let end = p.audio.timeline.duration();
        f.after_music_ack.set(Some((200, Ok(end))));
        assert!(p.poll().is_err());
        assert!(p.cleanup_confirmed());
        assert!(!f.events.borrow().iter().any(|event| event == "1f:Down"));
        assert!(!p.voice_held());
    }

    #[test]
    fn primary_clock_read_failure_after_ack_stops_without_another_chord_attack() {
        let f = Fixture::new();
        let mut p = chord_performance(&f);
        f.after_music_ack
            .set(Some((7, Err("fixture primary clock disconnected"))));
        let error = p.poll().unwrap_err();
        assert!(error.contains("fixture primary clock disconnected"));
        assert!(p.cleanup_confirmed());
        assert!(!f.events.borrow().iter().any(|event| event == "1f:Down"));
        assert!(!p.voice_held());
    }

    #[test]
    fn invalid_primary_clock_after_ack_preserves_last_valid_frame_and_fault_class() {
        for invalid in [9, 8821] {
            let f = Fixture::new();
            let mut p = chord_performance(&f);
            f.requested_frame.set(10);
            f.after_music_ack.set(Some((7, Ok(invalid))));
            assert!(p.poll().is_err());
            assert_eq!(p.frame(), 10);
            assert!(p.audio_faults().contains(Fault::ClockDiscontinuity));
            assert!(p.cleanup_confirmed());
            assert!(!p.voice_held());
            assert_eq!(
                &f.events.borrow()[4..],
                ["1e:Down", "audio:stop", "1e:Up", "42:Up"]
            );
        }
    }

    #[test]
    fn delayed_ack_uses_the_actual_primary_cursor_without_wall_clock_extrapolation() {
        for (delay, source_frame) in [(200, 0), (7, 308)] {
            let f = Fixture::new();
            let mut p = chord_performance(&f);
            f.after_music_ack.set(Some((delay, Ok(source_frame))));
            p.poll().unwrap();
            assert_eq!(p.stage(), Stage::Playing);
            assert_eq!(p.frame(), source_frame);
            assert!(p.voice_held());
            assert_eq!(&f.events.borrow()[4..], ["1e:Down", "1f:Down"]);
            assert_eq!(p.timing_stats().unwrap().max_due_lag_frames, source_frame);
            assert!(!p.timing_stats().unwrap().deadline_failed);
            p.stop(1).unwrap();
            assert!(p.cleanup_confirmed());
        }
    }

    #[test]
    fn revocation_after_ack_prevents_the_next_edge_and_releases_owned_keys() {
        for revocation in [Revocation::Focus, Revocation::Audio] {
            let f = Fixture::new();
            let mut p = chord_performance(&f);
            f.revoke_after_music_ack.set(Some(revocation));
            assert!(p.poll().is_err());
            assert_eq!(p.stage(), Stage::Error);
            assert!(p.cleanup_confirmed());
            assert!(!p.voice_held());
            assert_eq!(
                &f.events.borrow()[4..],
                ["1e:Down", "audio:stop", "1e:Up", "42:Up"]
            );
            // Count the actual accepted edge even when the post-ACK
            // admission fails before the driver commits its cursor.
            assert_eq!(p.timing_stats().unwrap().delivered, 1);
            assert!(!p.timing_stats().unwrap().deadline_failed);
            let count = f.events.borrow().len();
            p.poll().unwrap();
            assert_eq!(f.events.borrow().len(), count);
        }
    }

    #[test]
    fn pause_rejects_backward_or_out_of_range_primary_cursor() {
        for invalid in [19, 101] {
            let f = Fixture::new();
            let mut p = playing(&f);
            f.requested_frame.set(20);
            p.poll().unwrap();
            assert_eq!(p.frame(), 20);
            f.pause_frame.set(Some(invalid));
            assert!(p.toggle_pause(1).is_err());
            assert!(p.cleanup_confirmed());
            assert!(!p.voice_held());
            assert!(!f.events.borrow().iter().any(|e| e == "audio:resume"));
        }
    }

    #[test]
    fn resume_rejects_cursor_movement_without_restarting_output() {
        let f = Fixture::new();
        let mut p = playing(&f);
        f.requested_frame.set(20);
        p.poll().unwrap();
        p.toggle_pause(1).unwrap();
        assert_eq!(p.frame(), 20);
        p.audio.frame = 21;
        assert!(p.toggle_pause(1).is_err());
        assert!(p.cleanup_confirmed());
        assert!(!p.voice_held());
        assert!(!f.events.borrow().iter().any(|e| e == "audio:resume"));
    }

    #[test]
    fn pause_observes_vocal_onset_consumed_before_device_stop() {
        let f = Fixture::new();
        let timeline = Timeline::new(8820, 8820, 100).unwrap();
        let mut p = make_with_timeline(&f, true, timeline);
        p.install_manual_continuous().unwrap();
        start_planned(&mut p, &f);
        f.requested_frame.set(timeline.vocal_start());
        p.poll().unwrap();
        assert_eq!(p.start_timing().vocal_observed_ms, None);
        f.clock.set(1400);
        f.pause_frame.set(Some(timeline.vocal_start() + 1));
        p.toggle_pause(1).unwrap();
        assert_eq!(p.start_timing().vocal_observed_ms, Some(1400));
        assert!(p.voice_held());
        f.clock.set(5000);
        p.toggle_pause(1).unwrap();
        assert_eq!(p.start_timing().vocal_observed_ms, Some(1400));
        p.stop(1).unwrap();
    }

    #[test]
    fn observed_vocal_onset_respects_silence_and_is_not_overwritten_by_pause() {
        let f = Fixture::new();
        let timeline = Timeline::new(8820, 8820, 100).unwrap();
        let mut p = make_with_timeline(&f, true, timeline);
        p.install_manual_continuous().unwrap();
        start_planned(&mut p, &f);
        f.clock.set(1400);
        f.requested_frame.set(timeline.vocal_start());
        p.poll().unwrap();
        assert_eq!(p.start_timing().vocal_observed_ms, None);
        f.clock.set(1405);
        f.requested_frame.set(timeline.vocal_start() + 1);
        p.poll().unwrap();
        assert_eq!(p.start_timing().vocal_observed_ms, Some(1405));
        p.toggle_pause(1).unwrap();
        f.clock.set(5000);
        p.toggle_pause(1).unwrap();
        p.poll().unwrap();
        assert_eq!(p.start_timing().vocal_observed_ms, Some(1405));
        assert_eq!(p.start_timing().first_midi_ms, None);
        p.stop(1).unwrap();
        assert!(p.start_timing().cleaned_ms.is_some());
    }

    #[test]
    fn exact_timeline_mismatch_is_rejected_before_voice() {
        let f = Fixture::new();
        let mut p = make_with_timeline(&f, true, Timeline::new(8820, 8820, 0).unwrap());
        assert!(p.install_driver(planned().driver(20).unwrap()).is_err());
        assert!(f.events.borrow().is_empty());
    }

    #[test]
    fn manual_continuous_never_injects_music_and_waits_for_both_tracks() {
        let f = Fixture::new();
        let mut p = make_with_timeline(&f, true, Timeline::new(100, 200, 0).unwrap());
        p.install_manual_continuous().unwrap();
        assert!(p.install_manual_continuous().is_err());
        start_planned(&mut p, &f);
        assert!(p.music_down(1, A).is_err());
        assert!(p.midi_finished(1).is_err());
        f.requested_frame.set(100);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Playing);
        f.finish_audio.set(true);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Completed);
        assert_eq!(
            *f.events.borrow(),
            [
                "42:Down",
                "12:Down",
                "12:Up",
                "audio:start",
                "audio:stop",
                "42:Up"
            ]
        );
    }

    #[test]
    fn synchronized_manual_waits_at_exact_fence_and_never_injects_notes() {
        use crate::keys::Mapping;
        let project =
            pianino_midi::Project::open(include_bytes!("../../../../fixtures/t10-chords.mid"))
                .unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 44_100, 0).unwrap();
        let f = Fixture::new();
        let mut p = make_with_timeline(&f, true, timeline);
        p.install_manual_synchronized(
            ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap(),
        )
        .unwrap();
        start_planned(&mut p, &f);
        assert!(p.waiting_for_chord());
        assert_eq!(p.manual_progress(), Some((0, 3)));
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 3);
        assert!(p.music_down(1, A).is_err());
        assert!(p.midi_finished(1).is_err());
        assert!(p.manual_note(2, 60, true, false).is_err());
        p.manual_note(1, 60, true, false).unwrap();
        p.manual_note(1, 61, true, false).unwrap();
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 1);
        p.toggle_pause(1).unwrap();
        p.manual_note(1, 64, true, false).unwrap();
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 1);
        p.toggle_pause(1).unwrap();
        assert!(p.waiting_for_chord());
        p.manual_note(1, 64, true, true).unwrap();
        assert_eq!(p.manual_progress(), Some((0, 3)));
        p.manual_note(1, 64, false, false).unwrap();
        p.manual_note(1, 64, true, false).unwrap();
        assert_eq!(p.manual_progress(), Some((1, 3)));
        assert!(!p.waiting_for_chord());
        f.requested_frame.set(timeline.duration());
        p.poll().unwrap();
        assert!(p.waiting_for_chord());
        assert_eq!(p.frame(), 22_050);
        assert!(f.events.borrow().iter().all(|e| !e.starts_with("1e:")));
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
    }

    #[test]
    fn resumed_manual_sample_ignores_unsampled_paused_keys_and_keeps_shift_release() {
        use crate::{acapella::live_input::Notes, keys::Mapping};
        let project =
            pianino_midi::Project::open(include_bytes!("../../../../fixtures/t10-chords.mid"))
                .unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 44_100, 0).unwrap();
        let f = Fixture::new();
        let mut p = make_with_timeline(&f, true, timeline);
        p.install_manual_synchronized(
            ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap(),
        )
        .unwrap();
        start_planned(&mut p, &f);
        let mut notes = Notes::new(Mapping::Virtual);
        let mut physical = [false; 54];
        let layout = Mapping::Virtual.preparation();
        let plain = usize::from(layout[60].unwrap().code);
        let shifted = usize::from(layout[61].unwrap().code);
        let last = usize::from(layout[64].unwrap().code);
        assert_eq!(plain, shifted);
        p.manual_sample(1, &notes.observe(physical, false)).unwrap();
        physical[plain] = true;
        p.manual_sample(1, &notes.observe(physical, false)).unwrap();
        physical[plain] = false;
        p.manual_sample(1, &notes.observe(physical, false)).unwrap();
        assert_eq!(p.manual_step.as_ref().unwrap().counts(), (1, 6, 0));
        p.toggle_pause(1).unwrap();
        p.manual_sample(1, &notes.observe(physical, false)).unwrap();

        // This attack happened after the last paused poll, before Resume.
        // The real live owner processes Resume before its next note sample.
        physical[shifted] = true;
        p.toggle_pause(1).unwrap();
        let edges = notes.observe(physical, true);
        assert_eq!(edges, [(61, true)]);
        assert!(p.manual_sample(2, &edges).is_err());
        p.manual_sample(1, &edges).unwrap();
        assert_eq!(p.manual_step.as_ref().unwrap().counts(), (1, 6, 0));
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 2);
        assert!(p.waiting_for_chord());
        assert!(p.voice_held());

        // Releasing Shift first cannot turn the held attack into pitch 60
        // or lose the original pitch 61 Up. Only a fresh attack earns credit.
        p.manual_sample(1, &notes.observe(physical, false)).unwrap();
        physical[shifted] = false;
        let edges = notes.observe(physical, false);
        assert_eq!(edges, [(61, false)]);
        p.manual_sample(1, &edges).unwrap();
        physical[shifted] = true;
        p.manual_sample(1, &notes.observe(physical, true)).unwrap();
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 1);
        physical[last] = true;
        p.manual_sample(1, &notes.observe(physical, false)).unwrap();
        assert_eq!(p.manual_progress(), Some((1, 3)));
        assert_eq!(p.manual_step.as_ref().unwrap().counts(), (3, 6, 0));
        assert!(p.voice_held());
        assert_eq!(
            f.events
                .borrow()
                .iter()
                .filter(|event| *event == "audio:resume")
                .count(),
            1
        );
        assert!(
            f.events
                .borrow()
                .iter()
                .all(|event| event.starts_with("audio:")
                    || event.starts_with("42:")
                    || event.starts_with("12:"))
        );

        // The baseline must still deliver releases. Otherwise an already
        // accepted held pitch would remain stuck when it becomes needed.
        f.requested_frame.set(timeline.duration());
        p.poll().unwrap();
        assert!(p.waiting_for_chord());
        p.toggle_pause(1).unwrap();
        physical[shifted] = false;
        physical[last] = false;
        p.toggle_pause(1).unwrap();
        let edges = notes.observe(physical, false);
        assert_eq!(edges, [(61, false), (64, false)]);
        p.manual_sample(1, &edges).unwrap();
        assert_eq!(p.manual_step.as_ref().unwrap().counts(), (3, 6, 0));
        physical[plain] = true;
        p.manual_sample(1, &notes.observe(physical, false)).unwrap();
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 1);
        physical[last] = true;
        p.manual_sample(1, &notes.observe(physical, false)).unwrap();
        assert_eq!(p.manual_progress(), Some((2, 3)));
        assert!(p.voice_held());
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
    }

    #[test]
    fn one_manual_sample_cannot_skip_chords_that_share_a_pcm_frame() {
        use crate::keys::Mapping;
        // Three isolated synthetic attacks, one microsecond apart. They
        // are separate musical onsets but all round to PCM frame zero.
        let track = [
            0, 0xff, 0x51, 3, 0, 3, 0xe8, 0, 0x90, 60, 100, 1, 0x80, 60, 0, 0, 0x90, 62, 100, 1,
            0x80, 62, 0, 0, 0x90, 64, 100, 1, 0x80, 64, 0, 100, 0xff, 0x2f, 0,
        ];
        let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\x03\xe8MTrk".to_vec();
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        let project = pianino_midi::Project::open(&midi).unwrap();
        let song = project.song();
        assert_eq!(
            song.notes
                .iter()
                .map(|note| note.start_us)
                .collect::<Vec<_>>(),
            [0, 1, 2]
        );
        let timeline = Timeline::from_midi(song, 100, 0).unwrap();
        let fixture = Fixture::new();
        let mut performance = make_with_timeline(&fixture, true, timeline);
        performance
            .install_manual_synchronized(
                ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap(),
            )
            .unwrap();
        start_planned(&mut performance, &fixture);
        let sample = [(60, true), (62, true), (64, true)];
        assert!(performance.manual_sample(2, &sample).is_err());
        assert_eq!(performance.manual_progress(), Some((0, 3)));
        performance.manual_sample(1, &sample).unwrap();
        assert_eq!(performance.manual_progress(), Some((1, 3)));
        assert_eq!(
            performance.manual_step.as_ref().unwrap().counts(),
            (1, 3, 2)
        );
        assert!(performance.waiting_for_chord());
        assert!(performance.voice_held());
        performance.manual_sample(1, &sample).unwrap();
        assert_eq!(performance.manual_progress(), Some((1, 3)));
        for (index, pitch) in [62, 64].into_iter().enumerate() {
            performance.manual_sample(1, &[(pitch, false)]).unwrap();
            performance.manual_sample(1, &[(pitch, true)]).unwrap();
            assert_eq!(performance.manual_progress(), Some((index + 2, 3)));
        }
        assert!(!performance.waiting_for_chord());
        assert_eq!(
            fixture
                .events
                .borrow()
                .iter()
                .filter(|event| *event == "audio:resume")
                .count(),
            1
        );
        assert!(
            fixture
                .events
                .borrow()
                .iter()
                .all(|event| event.starts_with("audio:")
                    || event.starts_with("42:")
                    || event.starts_with("12:"))
        );
        performance.stop(1).unwrap();
        assert!(performance.cleanup_confirmed());
    }

    #[test]
    fn natural_completion_requires_both_tracks_and_keeps_saved_position() {
        let f = Fixture::new();
        let mut p = playing(&f);
        p.midi_finished(1).unwrap();
        assert_eq!(p.stage(), Stage::Playing);
        f.finish_audio.set(true);
        p.poll().unwrap();
        assert_eq!(p.stage(), Stage::Completed);
        assert_eq!(p.frame(), 100);
        assert!(p.cleanup_confirmed());
        assert_eq!(f.events.borrow().last().unwrap(), "42:Up");
    }

    #[test]
    fn seek_waits_on_pause_preserves_voice_and_requires_explicit_resume() {
        let f = Fixture::new();
        let timeline = Timeline::new(100, 200, 0).unwrap();
        let mut p = make_with_timeline(&f, true, timeline);
        p.install_manual_continuous().unwrap();
        assert!(p.seek(1, 0).is_err());
        p.start(true).unwrap();
        assert!(p.seek(1, 0).is_err());
        f.clock.set(1007);
        p.poll().unwrap();
        f.clock.set(1044);
        p.poll().unwrap();
        f.clock.set(1301);
        p.poll().unwrap();
        f.requested_frame.set(150);
        p.poll().unwrap();
        assert!(p.midi_done());
        assert!(p.seek(1, 20).is_err());
        p.toggle_pause(1).unwrap();
        assert!(p.seek(2, 20).is_err());
        assert!(p.seek(1, 201).is_err());
        f.seek_blocked.set(true);
        p.seek(1, 20).unwrap();
        assert!(p.seeking());
        assert_eq!(p.frame(), 150);
        assert!(p.toggle_pause(1).is_err());
        assert!(p.seek(1, 30).is_err());
        p.poll().unwrap();
        assert!(p.voice_held());
        assert_eq!(p.stage(), Stage::Paused);
        assert_eq!(p.frame(), 150);
        f.seek_blocked.set(false);
        p.poll().unwrap();
        assert!(!p.seeking());
        assert_eq!(p.frame(), 20);
        assert!(!p.midi_done());
        assert_eq!(p.stage(), Stage::Paused);
        assert!(p.voice_held());
        assert_eq!(&f.events.borrow()[4..], ["audio:pause", "audio:seek"]);
        p.toggle_pause(1).unwrap();
        assert_eq!(f.events.borrow().last().unwrap(), "audio:resume");
        assert_eq!(
            f.events
                .borrow()
                .iter()
                .filter(|event| *event == "42:Down")
                .count(),
            1
        );
        assert_eq!(
            f.events
                .borrow()
                .iter()
                .filter(|event| *event == "12:Down")
                .count(),
            1
        );
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
        assert!(p.seek(1, 0).is_err());
    }

    #[test]
    fn seek_stop_timeout_failure_and_stale_cursor_release_voice_without_resume() {
        for failure in 0..5 {
            let f = Fixture::new();
            let mut p = make(&f, true);
            p.install_manual_continuous().unwrap();
            start_planned(&mut p, &f);
            p.toggle_pause(1).unwrap();
            f.seek_blocked.set(true);
            if failure == 0 {
                f.fail_seek.set(true);
                assert!(p.seek(1, 50).is_err());
            } else {
                p.seek(1, 50).unwrap();
                match failure {
                    1 => p.stop(1).unwrap(),
                    2 => {
                        f.clock.set(f.clock.now_ms() + SEEK_TIMEOUT_MS);
                        assert!(p.poll().unwrap_err().contains("120 секунд"));
                        assert!(p.audio_faults().contains(Fault::SeekTimeout));
                    }
                    3 => {
                        f.focus.set(false);
                        assert!(p.poll().is_err());
                    }
                    _ => {
                        f.seek_blocked.set(false);
                        p.audio.frame = 49;
                        assert!(p.poll().is_err());
                        assert!(p.audio_faults().contains(Fault::SeekPosition));
                    }
                }
            }
            assert!(!p.seeking());
            assert!(p.cleanup_confirmed());
            assert!(!p.voice_held());
            assert!(
                !f.events
                    .borrow()
                    .iter()
                    .any(|event| event == "audio:resume")
            );
            let events = f.events.borrow();
            assert_eq!(&events[events.len() - 2..], ["audio:stop", "42:Up"]);
        }
    }

    #[test]
    fn seek_exact_end_stays_paused_and_backward_seek_reopens_both_tails() {
        for offset in [-100, 100] {
            let f = Fixture::new();
            let timeline = Timeline::new(100, 200, offset).unwrap();
            let mut p = make_with_timeline(&f, true, timeline);
            p.install_manual_continuous().unwrap();
            start_planned(&mut p, &f);
            p.toggle_pause(1).unwrap();
            p.seek(1, timeline.duration()).unwrap();
            p.poll().unwrap();
            assert!(p.midi_done());
            assert_eq!(p.stage(), Stage::Paused);
            assert!(p.voice_held());
            p.seek(1, 0).unwrap();
            p.poll().unwrap();
            assert!(!p.midi_done());
            assert_eq!(p.frame(), 0);
            p.seek(1, timeline.duration()).unwrap();
            p.poll().unwrap();
            p.toggle_pause(1).unwrap();
            p.poll().unwrap();
            assert_eq!(p.stage(), Stage::Completed);
            assert_eq!(p.frame(), timeline.duration());
            assert!(p.cleanup_confirmed());
        }
    }

    #[test]
    fn seek_chords_clears_credit_and_discards_pending_edges() {
        use crate::keys::Mapping;
        let project =
            pianino_midi::Project::open(include_bytes!("../../../../fixtures/t10-chords.mid"))
                .unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 44_100, 0).unwrap();
        let f = Fixture::new();
        let mut p = make_with_timeline(&f, true, timeline);
        p.install_manual_synchronized(
            ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap(),
        )
        .unwrap();
        start_planned(&mut p, &f);
        p.manual_note(1, 60, true, false).unwrap();
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 2);
        p.toggle_pause(1).unwrap();
        p.seek(1, 0).unwrap();
        p.manual_note(1, 60, true, false).unwrap();
        p.manual_note(1, 61, true, false).unwrap();
        p.poll().unwrap();
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 3);
        assert!(!p.waiting_for_chord());
        p.toggle_pause(1).unwrap();
        assert!(p.waiting_for_chord());
        p.manual_note(1, 60, true, true).unwrap();
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 3);
        p.manual_note(1, 60, true, false).unwrap();
        assert_eq!(p.manual_chord_keys().unwrap().remaining(), 2);
        p.toggle_pause(1).unwrap();
        p.seek(1, 1).unwrap();
        p.poll().unwrap();
        assert_eq!(p.manual_progress(), Some((1, 3)));
        assert_eq!(p.audio.fence, 22_050);
        assert!(
            f.events
                .borrow()
                .iter()
                .all(|event| !event.starts_with("1e:"))
        );
    }

    #[test]
    fn seek_automatic_keeps_music_up_until_explicit_resume_then_restores_sustain() {
        let f = Fixture::new();
        let plan = planned();
        let mut p = make_with_timeline(&f, true, plan.timeline());
        p.install_driver(plan.driver(20).unwrap()).unwrap();
        start_planned(&mut p, &f);
        p.poll().unwrap();
        f.requested_frame.set(441);
        f.clock.set(1320);
        p.poll().unwrap();
        p.toggle_pause(1).unwrap();
        let before = f.events.borrow().len();
        assert_eq!(f.events.borrow().last().unwrap(), "1e:Up");
        p.seek(1, 441).unwrap();
        p.poll().unwrap();
        assert_eq!(&f.events.borrow()[before..], ["audio:seek"]);
        assert!(p.voice_held());
        assert!(!p.midi_done());
        f.clock.set(1400);
        p.toggle_pause(1).unwrap();
        p.poll().unwrap();
        assert_eq!(
            &f.events.borrow()[before..],
            ["audio:seek", "audio:resume", "1e:Down"]
        );
        f.requested_frame.set(882);
        f.clock.set(1450);
        p.poll().unwrap();
        assert_eq!(f.events.borrow().last().unwrap(), "1e:Up");
        assert!(p.midi_done());
        assert!(p.voice_held());
        assert_eq!(p.timing_stats().unwrap().restored, 1);
        p.stop(1).unwrap();
        assert!(p.cleanup_confirmed());
    }
}
