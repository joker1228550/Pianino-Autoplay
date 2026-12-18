//! Deterministic P09 sub-state machine. The existing session owner supplies
//! monotonic timestamps, target/device preflight and acknowledged effects.
//! No sleeps, keyboard injection, window switching or independent transport.

use super::voice_key::{PhysicalKey, VoiceKey};

pub const VOICE_DELAY_MS: u64 = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub voice: VoiceKey,
    pub interaction: PhysicalKey,
    pub automatic_interaction: bool,
    pub seating_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            voice: VoiceKey::default(),
            interaction: PhysicalKey(0x12),
            automatic_interaction: true,
            // Provisional seating delay, configurable and separate from
            // the mandatory 1000 ms voice lead.
            seating_ms: 250,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransportKeys {
    pub start: Option<PhysicalKey>,
    pub pause: Option<PhysicalKey>,
    pub stop: Option<PhysicalKey>,
}

/// Shared by validation and the configuration picker. No text keys,
/// NumPad, Windows shortcuts or new global keyboard hooks.
pub const TRANSPORT_CHOICES: [u16; 16] = [
    0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0xe047, 0xe049, 0xe04f,
    0xe051, 0xe052,
];

impl TransportKeys {
    /// P09-specific defaults only. With left Alt held, F4 would invoke
    /// Alt+F4, so use F6. Ordinary Neon defaults are not changed.
    pub fn for_voice(voice: VoiceKey) -> Self {
        Self {
            start: Some(PhysicalKey(0x3c)),
            pause: Some(PhysicalKey(0x3d)),
            stop: Some(PhysicalKey(if voice.is_left_alt() { 0x40 } else { 0x3e })),
        }
    }

    pub fn keys(self) -> [Option<PhysicalKey>; 3] {
        [self.start, self.pause, self.stop]
    }

    pub fn active(self) -> impl Iterator<Item = PhysicalKey> {
        self.keys().into_iter().flatten()
    }

    pub fn validate(self, config: Config, occupied: &[PhysicalKey]) -> Result<(), &'static str> {
        let keys = self.keys();
        for (i, &key) in keys.iter().enumerate() {
            let Some(key) = key else {
                continue;
            };
            if !TRANSPORT_CHOICES.contains(&key.0)
                || key == config.voice.physical()
                || key == config.interaction
                || !config.voice.allows_action_key(key)
                || occupied.contains(&key)
                || keys[..i].contains(&Some(key))
            {
                return Err("Команда P09 конфликтует с удерживаемым голосом или другой клавишей.");
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    VoicePending,
    VoiceDelay,
    Interacting,
    ManualReady,
    SeatingDelay,
    Starting,
    Playing,
    Paused,
    Stopping,
    CleanupFailed,
    Completed,
    Stopped,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    HoldVoice(VoiceKey),
    Interact(PhysicalKey),
    StartTransport,
    PauseTransport,
    ResumeTransport,
    // Invalidate pending work, flush audio, release ONLY the session's own
    // keys from the existing ownership ledger. Never blindly send key-up.
    StopAndRelease,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Poll,
    VoiceHeld,
    InteractionDone,
    ManualReady,
    TransportStarted,
    TogglePause,
    Finished,
    Stop,
    Failed,
    Cleaned(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    Busy,
    Stale,
    NotPrepared,
}

#[derive(Default)]
pub struct Launch {
    stage: Stage,
    session: u64,
    config: Option<Config>,
    last_ms: u64,
    deadline_ms: u64,
    terminal: Option<Stage>,
}

impl Launch {
    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn session(&self) -> u64 {
        self.session
    }

    /// Call only after exact-window, current binding, device and track
    /// validation and prebuffering. No audio or E before VoiceHeld is acked.
    pub fn begin(
        &mut self,
        session: u64,
        config: Config,
        now_ms: u64,
        prepared: bool,
    ) -> Result<Effect, StartError> {
        if !matches!(
            self.stage,
            Stage::Idle | Stage::Stopped | Stage::Completed | Stage::Error
        ) {
            return Err(StartError::Busy);
        }
        if session == 0 || session <= self.session {
            return Err(StartError::Stale);
        }
        if !prepared
            || config.voice.physical() == config.interaction
            || !config.voice.allows_action_key(config.interaction)
        {
            return Err(StartError::NotPrepared);
        }
        self.session = session;
        self.config = Some(config);
        self.last_ms = now_ms;
        self.terminal = None;
        self.stage = Stage::VoicePending;
        Ok(Effect::HoldVoice(config.voice))
    }

    fn stop(&mut self, terminal: Stage) -> Option<Effect> {
        self.stage = Stage::Stopping;
        self.terminal = Some(terminal);
        Some(Effect::StopAndRelease)
    }

    fn delay(&mut self, now_ms: u64, length_ms: u64, stage: Stage) -> Option<Effect> {
        let Some(deadline) = now_ms.checked_add(length_ms) else {
            return self.stop(Stage::Error);
        };
        self.deadline_ms = deadline;
        self.stage = stage;
        None
    }

    /// Effects and acknowledgements must be serialized by the session owner.
    /// Recheck target, focus and generation immediately before each external
    /// effect; a partially delivered key press must enter the owner ledger.
    /// The timestamp for VoiceHeld is after successful key-down delivery.
    pub fn event(&mut self, session: u64, now_ms: u64, safe: bool, event: Event) -> Option<Effect> {
        if session != self.session || self.config.is_none() {
            return None;
        }
        if self.stage == Stage::Stopping {
            if let Event::Cleaned(ok) = event {
                if ok {
                    self.stage = self.terminal.take().unwrap_or(Stage::Error);
                    self.config = None;
                } else {
                    // The owner could still hold a key. Refuse all new
                    // sessions until a confirmed cleanup succeeds.
                    self.stage = Stage::CleanupFailed;
                    self.terminal = Some(Stage::Error);
                }
            }
            return None;
        }
        if self.stage == Stage::CleanupFailed {
            return if event == Event::Stop {
                self.stop(Stage::Error)
            } else {
                None
            };
        }
        if event == Event::Stop {
            return self.stop(Stage::Stopped);
        }
        if event == Event::Failed || !safe || now_ms < self.last_ms {
            return self.stop(Stage::Error);
        }
        self.last_ms = now_ms;
        let config = self.config.expect("active session");
        match (self.stage, event) {
            (Stage::VoicePending, Event::VoiceHeld) => {
                self.delay(now_ms, VOICE_DELAY_MS, Stage::VoiceDelay)
            }
            (Stage::VoiceDelay, Event::Poll) if now_ms >= self.deadline_ms => {
                if config.automatic_interaction {
                    self.stage = Stage::Interacting;
                    Some(Effect::Interact(config.interaction))
                } else {
                    self.stage = Stage::ManualReady;
                    None
                }
            }
            (Stage::Interacting, Event::InteractionDone)
            | (Stage::ManualReady, Event::ManualReady) => {
                self.delay(now_ms, config.seating_ms, Stage::SeatingDelay)
            }
            (Stage::SeatingDelay, Event::Poll) if now_ms >= self.deadline_ms => {
                self.stage = Stage::Starting;
                Some(Effect::StartTransport)
            }
            (Stage::Starting, Event::TransportStarted) => {
                self.stage = Stage::Playing;
                None
            }
            (Stage::Playing, Event::TogglePause) => {
                self.stage = Stage::Paused;
                Some(Effect::PauseTransport)
            }
            (Stage::Paused, Event::TogglePause) => {
                self.stage = Stage::Playing;
                Some(Effect::ResumeTransport)
            }
            // Caller reports completion only after both tracks and tails.
            (Stage::Playing, Event::Finished) => self.stop(Stage::Completed),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(automatic: bool) -> Config {
        let interaction = PhysicalKey(0x12);
        Config {
            voice: VoiceKey::validate(PhysicalKey(0x42), interaction, &[]).unwrap(),
            interaction,
            automatic_interaction: automatic,
            seating_ms: 250,
        }
    }

    fn playing() -> Launch {
        let mut launch = Launch::default();
        launch.begin(1, config(true), 0, true).unwrap();
        launch.event(1, 5, true, Event::VoiceHeld);
        launch.event(1, 1005, true, Event::Poll);
        launch.event(1, 1015, true, Event::InteractionDone);
        launch.event(1, 1265, true, Event::Poll);
        launch.event(1, 1266, true, Event::TransportStarted);
        assert_eq!(launch.stage(), Stage::Playing);
        launch
    }

    #[test]
    fn alt_default_uses_separate_safe_stop_without_changing_other_voice_profiles() {
        let config = Config::default();
        let commands = TransportKeys::for_voice(config.voice);
        assert_eq!(config.voice.physical(), PhysicalKey(0x38));
        assert_eq!(config.interaction, PhysicalKey(0x12));
        assert_eq!(commands.stop, Some(PhysicalKey(0x40)));
        assert!(commands.validate(config, &[]).is_ok());
        let bad = TransportKeys {
            stop: Some(PhysicalKey(0x3e)),
            ..commands
        };
        assert!(bad.validate(config, &[]).is_err());
        assert!(commands.validate(config, &[PhysicalKey(0x40)]).is_err());
        let other = self::config(true);
        assert_eq!(
            TransportKeys::for_voice(other.voice).stop,
            Some(PhysicalKey(0x3e))
        );
    }

    #[test]
    fn removing_commands_does_not_reserve_a_key_or_weaken_assigned_validation() {
        let config = Config::default();
        let none = TransportKeys {
            start: None,
            pause: None,
            stop: None,
        };
        assert_eq!(none.active().count(), 0);
        assert!(none.validate(config, &[PhysicalKey(0)]).is_ok());
        for code in [0, 0x38, 0x12, 0x3e, 0x58] {
            assert!(
                TransportKeys {
                    start: Some(PhysicalKey(code)),
                    ..none
                }
                .validate(config, &[])
                .is_err()
            );
        }
        let one = TransportKeys {
            pause: Some(PhysicalKey(0x3d)),
            ..none
        };
        assert_eq!(one.active().collect::<Vec<_>>(), [PhysicalKey(0x3d)]);
        assert!(one.validate(config, &[]).is_ok());
        assert!(one.validate(config, &[PhysicalKey(0x3d)]).is_err());
        assert!(
            TransportKeys {
                start: one.pause,
                ..one
            }
            .validate(config, &[])
            .is_err()
        );
    }

    #[test]
    fn starts_only_after_acknowledged_voice_and_full_delays() {
        let mut launch = Launch::default();
        let c = config(true);
        assert_eq!(launch.begin(1, c, 0, true), Ok(Effect::HoldVoice(c.voice)));
        assert_eq!(launch.event(1, 500, true, Event::Poll), None);
        assert_eq!(launch.event(1, 600, true, Event::VoiceHeld), None);
        assert_eq!(launch.event(1, 1599, true, Event::Poll), None);
        assert_eq!(
            launch.event(1, 1600, true, Event::Poll),
            Some(Effect::Interact(c.interaction))
        );
        assert_eq!(launch.event(1, 1601, true, Event::Poll), None);
        assert_eq!(launch.event(1, 1602, true, Event::InteractionDone), None);
        assert_eq!(launch.event(1, 1851, true, Event::Poll), None);
        assert_eq!(
            launch.event(1, 1852, true, Event::Poll),
            Some(Effect::StartTransport)
        );
        assert_eq!(launch.event(1, 1853, true, Event::Poll), None);
        assert_eq!(launch.event(1, 1854, true, Event::TransportStarted), None);
        assert_eq!(launch.stage(), Stage::Playing);
    }

    #[test]
    fn manual_interaction_requires_explicit_ready_after_voice_delay() {
        let mut launch = Launch::default();
        launch.begin(1, config(false), 0, true).unwrap();
        launch.event(1, 0, true, Event::VoiceHeld);
        launch.event(1, 999, true, Event::ManualReady);
        assert_eq!(launch.stage(), Stage::VoiceDelay);
        assert_eq!(launch.event(1, 1000, true, Event::Poll), None);
        assert_eq!(launch.stage(), Stage::ManualReady);
        assert_eq!(launch.event(1, 2000, true, Event::Poll), None);
        launch.event(1, 2001, true, Event::ManualReady);
        assert_eq!(launch.event(1, 2250, true, Event::Poll), None);
        assert_eq!(
            launch.event(1, 2251, true, Event::Poll),
            Some(Effect::StartTransport)
        );
    }

    #[test]
    fn pause_and_resume_do_not_touch_voice_or_e() {
        let mut launch = playing();
        assert_eq!(
            launch.event(1, 1300, true, Event::TogglePause),
            Some(Effect::PauseTransport)
        );
        assert_eq!(launch.stage(), Stage::Paused);
        assert_eq!(launch.event(1, 9999, true, Event::Poll), None);
        assert_eq!(
            launch.event(1, 10000, true, Event::TogglePause),
            Some(Effect::ResumeTransport)
        );
        assert_eq!(
            launch.event(1, 11000, true, Event::Finished),
            Some(Effect::StopAndRelease)
        );
        assert_eq!(launch.stage(), Stage::Stopping);
        launch.event(1, 11001, true, Event::Cleaned(true));
        assert_eq!(launch.stage(), Stage::Completed);
    }

    #[test]
    fn stop_before_interaction_cancels_delayed_events_and_rejects_replay() {
        let mut launch = Launch::default();
        launch.begin(1, config(true), 0, true).unwrap();
        launch.event(1, 10, true, Event::VoiceHeld);
        assert_eq!(
            launch.begin(2, config(true), 20, true),
            Err(StartError::Busy)
        );
        assert_eq!(
            launch.event(1, 500, true, Event::Stop),
            Some(Effect::StopAndRelease)
        );
        assert_eq!(launch.event(1, 1010, true, Event::Poll), None);
        assert_eq!(launch.event(1, 1011, true, Event::Stop), None);
        launch.event(1, 1012, false, Event::Cleaned(true));
        assert_eq!(launch.stage(), Stage::Stopped);
        assert_eq!(
            launch.begin(1, config(true), 1013, true),
            Err(StartError::Stale)
        );
        launch.begin(2, config(true), 1013, true).unwrap();
        assert_eq!(launch.event(1, 2000, true, Event::VoiceHeld), None);
        assert_eq!(launch.event(1, 2000, true, Event::Stop), None);
        assert_eq!(launch.stage(), Stage::VoicePending);
    }

    #[test]
    fn failure_during_pause_never_resumes_and_failed_cleanup_is_an_error() {
        let mut launch = playing();
        launch.event(1, 1300, true, Event::TogglePause);
        assert_eq!(
            launch.event(1, 1400, false, Event::Poll),
            Some(Effect::StopAndRelease)
        );
        assert_eq!(launch.event(1, 1500, true, Event::TogglePause), None);
        launch.event(1, 1501, true, Event::Cleaned(false));
        assert_eq!(launch.stage(), Stage::CleanupFailed);
        assert_eq!(
            launch.begin(2, config(true), 1502, true),
            Err(StartError::Busy)
        );
        assert_eq!(launch.event(1, 1503, true, Event::TogglePause), None);
        assert_eq!(
            launch.event(1, 1504, false, Event::Stop),
            Some(Effect::StopAndRelease)
        );
        launch.event(1, 1505, false, Event::Cleaned(true));
        assert_eq!(launch.stage(), Stage::Error);
        assert!(launch.begin(2, config(true), 1506, true).is_ok());
    }

    #[test]
    fn unprepared_start_overflow_and_clock_regression_fail_closed() {
        let mut launch = Launch::default();
        assert_eq!(
            launch.begin(1, config(true), 0, false),
            Err(StartError::NotPrepared)
        );
        assert_eq!(launch.stage(), Stage::Idle);
        launch.begin(1, config(true), u64::MAX - 1, true).unwrap();
        assert_eq!(
            launch.event(1, u64::MAX, true, Event::VoiceHeld),
            Some(Effect::StopAndRelease)
        );
        launch.event(1, u64::MAX, true, Event::Cleaned(true));
        assert_eq!(launch.stage(), Stage::Error);
        launch.begin(2, config(true), 10, true).unwrap();
        assert_eq!(
            launch.event(2, 9, true, Event::VoiceHeld),
            Some(Effect::StopAndRelease)
        );
    }

    #[test]
    fn stop_is_available_during_every_preparation_phase() {
        for steps in 0..=4 {
            let mut launch = Launch::default();
            launch.begin(1, config(true), 0, true).unwrap();
            for (time, event) in [
                (1, Event::VoiceHeld),
                (1001, Event::Poll),
                (1002, Event::InteractionDone),
                (1252, Event::Poll),
            ]
            .into_iter()
            .take(steps)
            {
                launch.event(1, time, true, event);
            }
            assert_eq!(
                launch.event(1, 1300, true, Event::Stop),
                Some(Effect::StopAndRelease)
            );
            assert_eq!(launch.event(1, 5000, true, Event::Poll), None);
            launch.event(1, 5001, true, Event::Cleaned(true));
            assert_eq!(launch.stage(), Stage::Stopped);
        }
    }
}
