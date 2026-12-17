//! Persistent P09 controls, separate from ordinary Neon shortcuts and the
//! per-composition audio bindings. Opening a profile never starts playback.

use super::{
    audio::{MonitorRoute, Route},
    launch::{Config, TRANSPORT_CHOICES, TransportKeys},
    voice_key::{INTERACTION_CHOICES, PhysicalKey, VoiceKey, interaction_allowed},
};
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAGIC: &[u8; 8] = b"PNACAP01";
const LIMIT: usize = 32 * 1024;
const BAD: &str = "Повреждён или несовместим профиль акапеллы.";
const IO: &str = "Не удалось прочитать или сохранить профиль акапеллы.";
const CONFLICT: &str = "Профиль изменён. Откройте настройки заново.";
const BUSY: &str = "Существует незавершённая запись профиля акапеллы.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Automatic,
    Continuous,
    Chords,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Автоматически",
            Self::Continuous => "Ручное · непрерывно",
            Self::Chords => "Ручное · по аккордам",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Automatic => Self::Continuous,
            Self::Continuous => Self::Chords,
            Self::Chords => Self::Automatic,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub config: Config,
    pub commands: TransportKeys,
    pub mode: Mode,
    pub vocal: Option<String>,
    pub monitor: Option<String>,
    pub correction_ms: i64,
    pub max_late_ms: u16,
}

impl Default for Profile {
    fn default() -> Self {
        let config = Config::default();
        Self {
            config,
            commands: TransportKeys::for_voice(config.voice),
            mode: Mode::default(),
            vocal: None,
            monitor: None,
            correction_ms: 0,
            max_late_ms: 20,
        }
    }
}

pub fn key_label(key: PhysicalKey) -> String {
    match key.0 {
        0x38 => "Левый Alt".into(),
        0x02..=0x0b => char::from(b"1234567890"[(key.0 - 0x02) as usize]).to_string(),
        0x10..=0x19 => char::from(b"QWERTYUIOP"[(key.0 - 0x10) as usize]).to_string(),
        0x1e..=0x26 => char::from(b"ASDFGHJKL"[(key.0 - 0x1e) as usize]).to_string(),
        0x2c..=0x32 => char::from(b"ZXCVBNM"[(key.0 - 0x2c) as usize]).to_string(),
        0x3b..=0x44 => format!("F{}", key.0 - 0x3a),
        0x57 => "F11".into(),
        0xe047 => "Home".into(),
        0xe049 => "Page Up".into(),
        0xe04f => "End".into(),
        0xe051 => "Page Down".into(),
        0xe052 => "Insert".into(),
        code => format!("Scan {code:04X}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimingAdjustment {
    Correction(i64),
    Seating(i64),
    Late(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportAction {
    Start,
    Pause,
    Stop,
}

impl Profile {
    /// Keep every other assignment and the fixed voice lead unchanged.
    pub fn set_interaction(
        &mut self,
        key: PhysicalKey,
        occupied: &[PhysicalKey],
    ) -> Result<(), &'static str> {
        let mut draft = self.clone();
        draft.config.interaction = key;
        draft.validate(occupied)?;
        *self = draft;
        Ok(())
    }

    pub fn cycle_interaction(&mut self, occupied: &[PhysicalKey]) -> Result<(), &'static str> {
        let start = INTERACTION_CHOICES
            .iter()
            .position(|&code| code == self.config.interaction.0)
            .ok_or("Текущая клавиша взаимодействия не поддерживается.")?;
        for i in 1..INTERACTION_CHOICES.len() {
            let key = PhysicalKey(INTERACTION_CHOICES[(start + i) % INTERACTION_CHOICES.len()]);
            if self.set_interaction(key, occupied).is_ok() {
                return Ok(());
            }
        }
        Err("Нет свободной клавиши взаимодействия.")
    }

    /// Change only the requested action. The existing voice, interaction
    /// and the remaining commands are part of the same atomic validation.
    pub fn set_command(
        &mut self,
        action: TransportAction,
        key: PhysicalKey,
        occupied: &[PhysicalKey],
    ) -> Result<(), &'static str> {
        let mut draft = self.clone();
        match action {
            TransportAction::Start => draft.commands.start = key,
            TransportAction::Pause => draft.commands.pause = key,
            TransportAction::Stop => draft.commands.stop = key,
        }
        draft.validate(occupied)?;
        *self = draft;
        Ok(())
    }

    /// Cycle only through the same narrow whitelist used by preflight.
    /// Skip conflicts; if no alternative exists, preserve the profile.
    pub fn cycle_command(
        &mut self,
        action: TransportAction,
        occupied: &[PhysicalKey],
    ) -> Result<(), &'static str> {
        let current = match action {
            TransportAction::Start => self.commands.start,
            TransportAction::Pause => self.commands.pause,
            TransportAction::Stop => self.commands.stop,
        };
        let start = TRANSPORT_CHOICES
            .iter()
            .position(|&code| code == current.0)
            .ok_or("Текущая команда не поддерживается.")?;
        for i in 1..TRANSPORT_CHOICES.len() {
            let key = PhysicalKey(TRANSPORT_CHOICES[(start + i) % TRANSPORT_CHOICES.len()]);
            if self.set_command(action, key, occupied).is_ok() {
                return Ok(());
            }
        }
        Err("Нет свободной клавиши для этой команды.")
    }

    /// These adjustments are independent of the fixed voice lead.
    /// Positive correction delays MIDI relative to the vocal clock.
    pub fn adjust_timing(&mut self, adjustment: TimingAdjustment) {
        match adjustment {
            TimingAdjustment::Correction(delta) => {
                self.correction_ms = self.correction_ms.saturating_add(delta).clamp(-5000, 5000);
            }
            TimingAdjustment::Seating(delta) => {
                self.config.seating_ms = self
                    .config
                    .seating_ms
                    .saturating_add_signed(delta)
                    .min(10_000);
            }
            TimingAdjustment::Late(delta) => {
                self.max_late_ms = i64::from(self.max_late_ms)
                    .saturating_add(delta)
                    .clamp(1, 90) as u16;
            }
        }
    }

    /// A correction belongs to the selected primary output, not its
    /// friendly name. Never carry it to a different output implicitly.
    /// The monitor does not drive the performance clock.
    pub fn set_vocal(&mut self, next: Option<String>) -> Result<bool, &'static str> {
        let mut draft = self.clone();
        let reset = draft.vocal != next && draft.correction_ms != 0;
        if draft.vocal != next {
            draft.correction_ms = 0;
        }
        draft.vocal = next;
        draft.validate(&[])?;
        *self = draft;
        Ok(reset)
    }

    /// occupied contains other actions active in P09, not inactive
    /// shortcuts of the ordinary preview. Validate again before Start.
    pub fn validate(&self, occupied: &[PhysicalKey]) -> Result<(), &'static str> {
        if self.config.seating_ms > 10_000
            || !(-5000..=5000).contains(&self.correction_ms)
            || !(1..=90).contains(&self.max_late_ms)
            || !interaction_allowed(self.config.interaction)
            || occupied.contains(&self.config.interaction)
            || occupied
                .iter()
                .any(|&k| !self.config.voice.allows_action_key(k))
        {
            return Err("Проверьте задержки, взаимодействие и активные сочетания.");
        }
        VoiceKey::validate(
            self.config.voice.physical(),
            self.config.interaction,
            occupied,
        )
        .map_err(|_| "Голосовая клавиша запрещена или конфликтует.")?;
        self.commands.validate(self.config, occupied)?;
        match (&self.vocal, &self.monitor) {
            (None, None) => Ok(()),
            (None, Some(monitor)) => MonitorRoute::new(Some(monitor), None).map(|_| ()),
            (Some(vocal), monitor) => Route::new(vocal.clone(), monitor.clone()).map(|_| ()),
        }
    }

    pub fn route(&self) -> Result<Route, &'static str> {
        self.validate(&[])?;
        Route::new(
            self.vocal
                .clone()
                .ok_or("Выберите виртуальный аудиовыход.")?,
            self.monitor.clone(),
        )
    }

    /// Local audition has no game-input or primary-route prerequisite.
    pub fn monitor_route(&self) -> Result<MonitorRoute, &'static str> {
        MonitorRoute::new(self.monitor.as_deref(), self.vocal.as_deref())
    }

    /// Keep existing command assignments unless they conflict. Do not
    /// silently replace a user's saved command when changing the voice.
    pub fn set_voice(
        &mut self,
        key: PhysicalKey,
        occupied: &[PhysicalKey],
    ) -> Result<(), &'static str> {
        let mut next = self.clone();
        next.config.voice = VoiceKey::validate(key, next.config.interaction, occupied)
            .map_err(|_| "Голосовая клавиша запрещена или конфликтует.")?;
        next.validate(occupied)?;
        *self = next;
        Ok(())
    }

    fn encode(&self) -> Result<Vec<u8>, &'static str> {
        self.validate(&[])?;
        let mut bytes = MAGIC.to_vec();
        for key in [
            self.config.voice.physical(),
            self.config.interaction,
            self.commands.start,
            self.commands.pause,
            self.commands.stop,
        ] {
            bytes.extend(key.0.to_le_bytes());
        }
        bytes.push(u8::from(self.config.automatic_interaction));
        bytes.extend(self.config.seating_ms.to_le_bytes());
        bytes.push(match self.mode {
            Mode::Automatic => 0,
            Mode::Continuous => 1,
            Mode::Chords => 2,
        });
        bytes.extend(self.correction_ms.to_le_bytes());
        bytes.extend(self.max_late_ms.to_le_bytes());
        for id in [&self.vocal, &self.monitor] {
            match id {
                None => bytes.extend(0u32.to_le_bytes()),
                Some(id) => {
                    bytes.extend(u32::try_from(id.len()).map_err(|_| BAD)?.to_le_bytes());
                    bytes.extend(id.as_bytes());
                }
            }
        }
        if bytes.len() + 32 > LIMIT {
            return Err(BAD);
        }
        bytes.extend(sha256(&bytes));
        Ok(bytes)
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        fn take<const N: usize>(raw: &mut &[u8]) -> Option<[u8; N]> {
            let (field, tail) = raw.split_first_chunk()?;
            *raw = tail;
            Some(*field)
        }
        fn key(raw: &mut &[u8]) -> Option<PhysicalKey> {
            Some(PhysicalKey(u16::from_le_bytes(take(raw)?)))
        }
        fn id(raw: &mut &[u8]) -> Option<Option<String>> {
            let count = u32::from_le_bytes(take(raw)?) as usize;
            if count == 0 {
                return Some(None);
            }
            let (text, tail) = raw.split_at_checked(count)?;
            *raw = tail;
            Some(Some(std::str::from_utf8(text).ok()?.to_owned()))
        }
        if bytes.len() > LIMIT {
            return None;
        }
        let (body, checksum) = bytes.split_last_chunk::<32>()?;
        if sha256(body) != *checksum {
            return None;
        }
        let mut raw = body.strip_prefix(MAGIC)?;
        let voice = key(&mut raw)?;
        let interaction = key(&mut raw)?;
        let commands = TransportKeys {
            start: key(&mut raw)?,
            pause: key(&mut raw)?,
            stop: key(&mut raw)?,
        };
        let automatic_interaction = match take::<1>(&mut raw)?[0] {
            0 => false,
            1 => true,
            _ => return None,
        };
        let seating_ms = u64::from_le_bytes(take(&mut raw)?);
        let mode = match take::<1>(&mut raw)?[0] {
            0 => Mode::Automatic,
            1 => Mode::Continuous,
            2 => Mode::Chords,
            _ => return None,
        };
        let correction_ms = i64::from_le_bytes(take(&mut raw)?);
        let max_late_ms = u16::from_le_bytes(take(&mut raw)?);
        let vocal = id(&mut raw)?;
        let monitor = id(&mut raw)?;
        if !raw.is_empty() {
            return None;
        }
        let profile = Self {
            config: Config {
                voice: VoiceKey::validate(voice, interaction, &[]).ok()?,
                interaction,
                automatic_interaction,
                seating_ms,
            },
            commands,
            mode,
            vocal,
            monitor,
            correction_ms,
            max_late_ms,
        };
        profile.validate(&[]).ok()?;
        Some(profile)
    }
}

/// A missing profile means fresh defaults, not an enabled performance.
/// Invalid records remain on disk and cannot be silently overwritten.
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(root: &Path) -> Self {
        Self {
            path: root.join("acapella.v1"),
        }
    }

    pub fn load(&self) -> Result<Option<Profile>, &'static str> {
        if !self.path.is_absolute() {
            return Err(IO);
        }
        match File::open(&self.path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(LIMIT as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| IO)?;
                Profile::decode(&bytes).map(Some).ok_or(BAD)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(IO),
        }
    }

    pub fn save(&self, next: &Profile, expected: Option<&Profile>) -> Result<(), &'static str> {
        let bytes = next.encode()?;
        let parent = self
            .path
            .parent()
            .filter(|_| self.path.is_absolute())
            .ok_or(IO)?;
        fs::create_dir_all(parent).map_err(|_| IO)?;
        let stage = self.path.with_extension("writing");
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .open(&stage)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    BUSY
                } else {
                    IO
                }
            })?;
        let result = (|| {
            if self.load()?.as_ref() != expected {
                return Err(CONFLICT);
            }
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|_| IO)
        })();
        drop(file);
        let result = result.and_then(|()| fs::rename(&stage, &self.path).map_err(|_| IO));
        if result.is_err() {
            let _ = fs::remove_file(stage);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_fs::TestDir;
    use super::*;

    #[test]
    fn fresh_profile_has_alt_and_f6_without_choosing_any_device() {
        let profile = Profile::default();
        assert_eq!(profile.config.voice.physical(), PhysicalKey(0x38));
        assert_eq!(profile.commands.stop, PhysicalKey(0x40));
        assert_eq!(profile.correction_ms, 0);
        assert!(profile.validate(&[]).is_ok());
        assert!(profile.route().is_err());
        assert_eq!(key_label(profile.config.voice.physical()), "Левый Alt");
        assert_eq!(key_label(profile.commands.stop), "F6");
    }

    #[test]
    fn persisted_profile_retains_explicit_voice_and_device_choices() {
        let fixture = TestDir::new("profile");
        let store = Store::new(&fixture.0);
        assert_eq!(store.load().unwrap(), None);
        let mut profile = Profile {
            vocal: Some("кабель-A".into()),
            monitor: Some("monitor-B".into()),
            mode: Mode::Chords,
            correction_ms: -42,
            ..Profile::default()
        };
        profile.set_voice(PhysicalKey(0x42), &[]).unwrap();
        profile.commands.stop = PhysicalKey(0x3e);
        store.save(&profile, None).unwrap();
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(loaded, profile);
        assert_eq!(loaded.route().unwrap().vocal(), "кабель-A");
        assert_eq!(loaded.route().unwrap().monitor(), Some("monitor-B"));
        let mut updated = profile.clone();
        updated.mode = Mode::Continuous;
        store.save(&updated, Some(&profile)).unwrap();
        assert_eq!(store.load().unwrap(), Some(updated));
        assert_eq!(store.save(&profile, Some(&profile)), Err(CONFLICT));
    }

    #[test]
    fn key_conflicts_and_system_combinations_do_not_silently_change_profile() {
        let mut profile = Profile::default();
        let initial = profile.clone();
        for code in [0x32, 0x02, 0xe038, 0x3d, 0x40] {
            assert!(profile.set_voice(PhysicalKey(code), &[]).is_err());
            assert_eq!(profile, initial);
        }
        profile.set_voice(PhysicalKey(0x42), &[]).unwrap();
        profile.commands.stop = PhysicalKey(0x3e);
        let before = profile.clone();
        assert!(profile.set_voice(PhysicalKey(0x38), &[]).is_err());
        assert_eq!(profile, before);
        assert!(profile.validate(&[PhysicalKey(0x42)]).is_err());
    }

    #[test]
    fn corrupt_and_busy_profiles_are_preserved() {
        let fixture = TestDir::new("profile");
        let store = Store::new(&fixture.0);
        fs::write(&store.path, b"corrupt").unwrap();
        assert_eq!(store.load(), Err(BAD));
        assert_eq!(store.save(&Profile::default(), None), Err(BAD));
        assert_eq!(fs::read(&store.path).unwrap(), b"corrupt");
        let stage = store.path.with_extension("writing");
        fs::write(&stage, b"other writer").unwrap();
        assert_eq!(store.save(&Profile::default(), None), Err(BUSY));
        assert_eq!(fs::read(stage).unwrap(), b"other writer");
    }

    #[test]
    fn interaction_picker_is_atomic_and_keeps_voice_and_commands() {
        let mut p = Profile::default();
        let initial = p.clone();
        for key in [0x38, 0x3c, 0x3d, 0x40, 0x3e, 0x2a, 0x58, 0x01, 0xe038] {
            assert!(p.set_interaction(PhysicalKey(key), &[]).is_err());
            assert_eq!(p, initial);
        }
        assert!(
            p.set_interaction(PhysicalKey(0x13), &[PhysicalKey(0x13)])
                .is_err()
        );
        p.cycle_interaction(&[]).unwrap();
        assert_eq!(p.config.interaction, PhysicalKey(0x13));
        assert_eq!(key_label(p.config.interaction), "R");
        assert_eq!(p.config.voice, initial.config.voice);
        assert_eq!(p.commands, initial.commands);
        assert_eq!(p.config.seating_ms, initial.config.seating_ms);
        assert_eq!(Profile::decode(&p.encode().unwrap()), Some(p.clone()));
        // Letters are allowed only for the interaction role, never PTT.
        assert!(p.set_voice(PhysicalKey(0x13), &[]).is_err());
        let before = p.clone();
        let occupied: Vec<_> = INTERACTION_CHOICES
            .iter()
            .copied()
            .map(PhysicalKey)
            .filter(|key| {
                ![
                    p.config.interaction,
                    p.commands.start,
                    p.commands.pause,
                    p.commands.stop,
                ]
                .contains(key)
                    && p.config.voice.allows_action_key(*key)
            })
            .collect();
        assert!(p.cycle_interaction(&occupied).is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn command_picker_skips_conflicts_and_preserves_other_assignments() {
        let mut profile = Profile::default();
        let initial = profile.clone();
        for key in [0x32, 0x02, 0x3d, 0x3e, 0x40, 0x38, 0x12, 0x58] {
            assert!(
                profile
                    .set_command(TransportAction::Start, PhysicalKey(key), &[])
                    .is_err()
            );
            assert_eq!(profile, initial);
        }
        // F3 is Pause, Alt+F4 is forbidden, so the next Start is F5.
        profile.cycle_command(TransportAction::Start, &[]).unwrap();
        assert_eq!(profile.commands.start, PhysicalKey(0x3f));
        assert_eq!(profile.commands.pause, initial.commands.pause);
        assert_eq!(profile.commands.stop, initial.commands.stop);
        assert_eq!(profile.config, initial.config);
        assert_eq!(
            Profile::decode(&profile.encode().unwrap()),
            Some(profile.clone())
        );

        let occupied: Vec<_> = TRANSPORT_CHOICES
            .iter()
            .copied()
            .map(PhysicalKey)
            .filter(|key| {
                ![
                    profile.commands.start,
                    profile.commands.pause,
                    profile.commands.stop,
                ]
                .contains(key)
            })
            .collect();
        let before = profile.clone();
        assert!(
            profile
                .cycle_command(TransportAction::Start, &occupied)
                .is_err()
        );
        assert_eq!(profile, before);
    }

    #[test]
    fn manual_timing_adjustments_are_bounded_and_persist_without_changing_voice_lead() {
        let mut profile = Profile::default();
        let voice = profile.config.voice;
        profile.adjust_timing(TimingAdjustment::Correction(123));
        profile.adjust_timing(TimingAdjustment::Seating(-50));
        profile.adjust_timing(TimingAdjustment::Late(5));
        assert_eq!(profile.correction_ms, 123);
        assert_eq!(profile.config.seating_ms, 200);
        assert_eq!(profile.max_late_ms, 25);
        assert_eq!(
            Profile::decode(&profile.encode().unwrap()),
            Some(profile.clone())
        );
        profile.adjust_timing(TimingAdjustment::Correction(i64::MIN));
        profile.adjust_timing(TimingAdjustment::Seating(i64::MIN));
        profile.adjust_timing(TimingAdjustment::Late(i64::MIN));
        assert_eq!(
            (
                profile.correction_ms,
                profile.config.seating_ms,
                profile.max_late_ms
            ),
            (-5000, 0, 1)
        );
        profile.adjust_timing(TimingAdjustment::Correction(i64::MAX));
        profile.adjust_timing(TimingAdjustment::Seating(i64::MAX));
        profile.adjust_timing(TimingAdjustment::Late(i64::MAX));
        assert_eq!(
            (
                profile.correction_ms,
                profile.config.seating_ms,
                profile.max_late_ms
            ),
            (5000, 10_000, 90)
        );
        assert_eq!(profile.config.voice, voice);
        assert_eq!(super::super::launch::VOICE_DELAY_MS, 1000);
        assert!(profile.validate(&[]).is_ok());
    }

    #[test]
    fn primary_route_change_resets_correction_but_rejected_change_is_atomic() {
        let mut profile = Profile {
            vocal: Some("cable-A".into()),
            monitor: Some("monitor".into()),
            correction_ms: 42,
            ..Profile::default()
        };
        assert!(!profile.set_vocal(Some("cable-A".into())).unwrap());
        assert_eq!(profile.correction_ms, 42);
        let before = profile.clone();
        assert!(profile.set_vocal(Some("monitor".into())).is_err());
        assert_eq!(profile, before);
        assert!(profile.set_vocal(Some("cable-B".into())).unwrap());
        assert_eq!(profile.correction_ms, 0);
        assert_eq!(profile.monitor, before.monitor);
        assert_eq!(profile.config, before.config);
    }

    #[test]
    fn local_monitor_persists_without_cable_and_never_enables_game_route() {
        let fixture = TestDir::new("monitor-only");
        let store = Store::new(&fixture.0);
        let mut profile = Profile {
            monitor: Some("local".into()),
            ..Profile::default()
        };
        store.save(&profile, None).unwrap();
        assert_eq!(store.load().unwrap(), Some(profile.clone()));
        assert!(profile.route().is_err());
        assert_eq!(profile.monitor_route().unwrap().endpoint(), "local");
        let before = profile.clone();
        assert!(profile.set_vocal(Some("local".into())).is_err());
        assert_eq!(profile, before);
        assert!(!profile.set_vocal(Some("cable".into())).unwrap());
        assert_eq!(profile.route().unwrap().vocal(), "cable");
        assert_eq!(profile.monitor_route().unwrap().endpoint(), "local");
        profile.correction_ms = 42;
        assert!(profile.set_vocal(None).unwrap());
        assert_eq!(profile.correction_ms, 0);
        assert!(profile.route().is_err());
        assert_eq!(profile.monitor_route().unwrap().endpoint(), "local");
        for invalid in ["", " ", "bad\0id"] {
            assert!(MonitorRoute::new(Some(invalid), None).is_err());
        }
        assert!(MonitorRoute::new(None, Some("cable")).is_err());
    }

    #[test]
    fn route_and_delay_validation_fail_closed() {
        let mut profile = Profile {
            monitor: Some("local".into()),
            ..Profile::default()
        };
        assert!(profile.validate(&[]).is_ok());
        assert!(profile.route().is_err());
        assert_eq!(profile.monitor_route().unwrap().endpoint(), "local");
        profile.vocal = Some("local".into());
        assert!(profile.validate(&[]).is_err());
        profile.vocal = Some("cable".into());
        assert!(profile.validate(&[]).is_ok());
        profile.config.seating_ms = 10_001;
        assert!(profile.validate(&[]).is_err());
        profile.config.seating_ms = 250;
        profile.max_late_ms = 91;
        assert!(profile.validate(&[]).is_err());
    }
}
