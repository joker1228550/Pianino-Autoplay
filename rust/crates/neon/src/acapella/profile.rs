//! Persistent P09 controls, separate from ordinary Neon shortcuts and the
//! per-composition audio bindings. Opening a profile never starts playback.

use super::{
    audio::{MonitorRoute, Route},
    launch::{Config, TRANSPORT_CHOICES, TransportKeys},
    metadata_writer,
    voice_key::{INTERACTION_CHOICES, PhysicalKey, VOICE_CHOICES, VoiceKey, interaction_allowed},
};
use pianino_midi::project_file::sha256;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const MAGIC: &[u8; 8] = b"PNACAP01";
const OPTIONAL_MAGIC: &[u8; 8] = b"PNACAP02";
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

pub fn command_label(key: Option<PhysicalKey>) -> String {
    key.map_or_else(|| "Нет".into(), key_label)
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
    /// The picker is a read-only projection of the same transactional
    /// validation used for publication. No invalid choice can mutate the draft.
    pub fn voice_choices(&self, occupied: &[PhysicalKey]) -> Vec<PhysicalKey> {
        VOICE_CHOICES
            .iter()
            .copied()
            .map(PhysicalKey)
            .filter(|&key| self.clone().set_voice(key, occupied).is_ok())
            .collect()
    }

    pub fn interaction_choices(&self, occupied: &[PhysicalKey]) -> Vec<PhysicalKey> {
        INTERACTION_CHOICES
            .iter()
            .copied()
            .map(PhysicalKey)
            .filter(|&key| self.clone().set_interaction(key, occupied).is_ok())
            .collect()
    }

    pub fn command_choices(
        &self,
        action: TransportAction,
        occupied: &[PhysicalKey],
    ) -> Vec<Option<PhysicalKey>> {
        TRANSPORT_CHOICES
            .iter()
            .copied()
            .map(|code| Some(PhysicalKey(code)))
            .chain(std::iter::once(None))
            .filter(|&key| self.clone().set_command(action, key, occupied).is_ok())
            .collect()
    }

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
        key: Option<PhysicalKey>,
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

    /// Cycle through the same narrow whitelist and an explicit disabled
    /// binding. Removing a shortcut does not remove the UI action.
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
        let count = TRANSPORT_CHOICES.len() + 1;
        let start = match current {
            None => TRANSPORT_CHOICES.len(),
            Some(key) => TRANSPORT_CHOICES
                .iter()
                .position(|&code| code == key.0)
                .ok_or("Текущая команда не поддерживается.")?,
        };
        for i in 1..count {
            let key = TRANSPORT_CHOICES
                .get((start + i) % count)
                .copied()
                .map(PhysicalKey);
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
        // Keep fully assigned profiles byte-compatible with v1. Disabled
        // commands use an explicit version: old readers must not mistake
        // a removed shortcut for a physical scan code or a fresh default.
        let mut bytes = if self.commands.keys().iter().any(Option::is_none) {
            OPTIONAL_MAGIC
        } else {
            MAGIC
        }
        .to_vec();
        for key in [self.config.voice.physical(), self.config.interaction] {
            bytes.extend(key.0.to_le_bytes());
        }
        for key in self.commands.keys() {
            bytes.extend(key.map_or(0, |key| key.0).to_le_bytes());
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
        fn command(raw: &mut &[u8], optional: bool) -> Option<Option<PhysicalKey>> {
            let key = key(raw)?;
            if key.0 == 0 {
                optional.then_some(None)
            } else {
                Some(Some(key))
            }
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
        let (mut raw, optional) = if let Some(raw) = body.strip_prefix(MAGIC) {
            (raw, false)
        } else {
            (body.strip_prefix(OPTIONAL_MAGIC)?, true)
        };
        let voice = key(&mut raw)?;
        let interaction = key(&mut raw)?;
        let commands = TransportKeys {
            start: command(&mut raw, optional)?,
            pause: command(&mut raw, optional)?,
            stop: command(&mut raw, optional)?,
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
        let mut writer = metadata_writer::Writer::begin(&self.path, LIMIT).map_err(write_error)?;
        let current = writer.current().map_err(write_error)?;
        let stored = current
            .as_deref()
            .map(|raw| Profile::decode(raw).ok_or(BAD))
            .transpose()?;
        if stored.as_ref() != expected {
            return Err(CONFLICT);
        }
        writer
            .publish(&bytes, current.as_deref())
            .map_err(write_error)
    }
}

fn write_error(error: metadata_writer::Fault) -> &'static str {
    match error {
        metadata_writer::Fault::Busy => BUSY,
        metadata_writer::Fault::Conflict => CONFLICT,
        metadata_writer::Fault::Unknown => {
            "Неизвестная незавершённая запись профиля. Файлы сохранены."
        }
        metadata_writer::Fault::Full => {
            "Достигнут предел сохранённых незавершённых профилей акапеллы."
        }
        metadata_writer::Fault::Io => IO,
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_fs::TestDir;
    use super::*;
    use std::fs;

    #[test]
    fn fresh_profile_has_alt_and_f6_without_choosing_any_device() {
        let profile = Profile::default();
        assert_eq!(profile.config.voice.physical(), PhysicalKey(0x38));
        assert_eq!(profile.commands.stop, Some(PhysicalKey(0x40)));
        assert_eq!(profile.correction_ms, 0);
        assert!(profile.validate(&[]).is_ok());
        assert!(profile.route().is_err());
        assert_eq!(key_label(profile.config.voice.physical()), "Левый Alt");
        assert_eq!(command_label(profile.commands.stop), "F6");
        assert_eq!(command_label(None), "Нет");
    }

    #[test]
    fn legacy_profile_bytes_remain_compatible_and_do_not_accept_disabled_sentinel() {
        // Existing PNACAP01 default, including its persisted checksum.
        const LEGACY: &[u8] = &[
            0x50, 0x4e, 0x41, 0x43, 0x41, 0x50, 0x30, 0x31, 0x38, 0x00, 0x12, 0x00, 0x3c, 0x00,
            0x3d, 0x00, 0x40, 0x00, 0x01, 0xfa, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x1c, 0xeb, 0xd4, 0x03, 0x6f, 0x96, 0x36, 0xbd, 0xfb, 0x3f,
            0x88, 0x1d, 0xd7, 0x8a, 0xd4, 0x02, 0x20, 0xe3, 0x97, 0x22, 0xa3, 0x25, 0x90, 0x66,
            0x68, 0xc6, 0x38, 0x29, 0xee, 0xa1, 0xc4, 0x7f,
        ];
        assert_eq!(Profile::decode(LEGACY), Some(Profile::default()));
        assert_eq!(Profile::default().encode().unwrap(), LEGACY);
        for command_offset in [12, 14, 16] {
            let mut body = LEGACY[..LEGACY.len() - 32].to_vec();
            body[command_offset..command_offset + 2].fill(0);
            body.extend(sha256(&body));
            assert_eq!(Profile::decode(&body), None);
        }
    }

    #[test]
    fn every_disabled_combination_persists_without_changing_unrelated_settings() {
        let fixture = TestDir::new("optional-profile");
        let store = Store::new(&fixture.0);
        let mut previous = None;
        let initial = Profile::default();
        for disabled in 0u8..8 {
            let mut profile = initial.clone();
            for (bit, action) in [
                TransportAction::Start,
                TransportAction::Pause,
                TransportAction::Stop,
            ]
            .into_iter()
            .enumerate()
            {
                if disabled & (1 << bit) != 0 {
                    profile.set_command(action, None, &[]).unwrap();
                }
            }
            assert_eq!(profile.config, initial.config);
            assert_eq!(profile.mode, initial.mode);
            assert_eq!(
                profile.commands.active().count(),
                3 - disabled.count_ones() as usize
            );
            let encoded = profile.encode().unwrap();
            assert!(encoded.starts_with(if disabled == 0 { MAGIC } else { OPTIONAL_MAGIC }));
            assert_eq!(Profile::decode(&encoded), Some(profile.clone()));
            store.save(&profile, previous.as_ref()).unwrap();
            assert_eq!(store.load().unwrap(), Some(profile.clone()));
            previous = Some(profile);
        }
        let mut profile = previous.unwrap();
        profile.set_voice(PhysicalKey(0x42), &[]).unwrap();
        profile.adjust_timing(TimingAdjustment::Correction(23));
        assert_eq!(profile.commands.keys(), [None; 3]);
        assert_eq!(Profile::decode(&profile.encode().unwrap()), Some(profile));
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
        profile.commands.stop = Some(PhysicalKey(0x3e));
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
        profile.commands.stop = Some(PhysicalKey(0x3e));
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
                *key != p.config.interaction
                    && !p.commands.active().any(|assigned| assigned == *key)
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
        for key in [0, 0x32, 0x02, 0x3d, 0x3e, 0x40, 0x38, 0x12, 0x58] {
            assert!(
                profile
                    .set_command(TransportAction::Start, Some(PhysicalKey(key)), &[])
                    .is_err()
            );
            assert_eq!(profile, initial);
        }
        // F3 is Pause, Alt+F4 is forbidden, so the next Start is F5.
        profile.cycle_command(TransportAction::Start, &[]).unwrap();
        assert_eq!(profile.commands.start, Some(PhysicalKey(0x3f)));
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
                !profile.commands.active().any(|assigned| assigned == *key)
                    && profile.config.voice.allows_action_key(*key)
            })
            .collect();
        let before = profile.clone();
        profile
            .cycle_command(TransportAction::Start, &occupied)
            .unwrap();
        assert_eq!(profile.commands.start, None);
        assert_eq!(profile.commands.pause, before.commands.pause);
        assert_eq!(profile.commands.stop, before.commands.stop);
        assert_eq!(profile.config, before.config);
        let disabled = profile.clone();
        let mut all_occupied = occupied;
        all_occupied.extend(before.commands.start);
        assert!(
            profile
                .cycle_command(TransportAction::Start, &all_occupied)
                .is_err()
        );
        assert_eq!(profile, disabled);
        profile.cycle_command(TransportAction::Start, &[]).unwrap();
        assert_eq!(profile.commands.start, Some(PhysicalKey(0x3b)));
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
    fn chooser_options_are_valid_and_do_not_modify_the_profile() {
        let profile = Profile::default();
        let before = profile.clone();
        let occupied = [PhysicalKey(0xe052)];
        let voices = profile.voice_choices(&occupied);
        assert!(voices.contains(&profile.config.voice.physical()));
        assert!(!voices.contains(&PhysicalKey(0x32))); // M
        assert!(!voices.contains(&PhysicalKey(0x02))); // 1
        assert!(!voices.contains(&occupied[0]));
        for key in voices {
            let mut draft = profile.clone();
            draft.set_voice(key, &occupied).unwrap();
            assert_eq!(draft.config.voice.physical(), key);
            assert_eq!(draft.commands, profile.commands);
        }
        let interactions = profile.interaction_choices(&occupied);
        assert!(interactions.contains(&profile.config.interaction));
        assert!(!interactions.contains(&profile.config.voice.physical()));
        for key in interactions {
            let mut draft = profile.clone();
            draft.set_interaction(key, &occupied).unwrap();
            assert_eq!(draft.config.interaction, key);
            assert_eq!(draft.commands, profile.commands);
        }
        let starts = profile.command_choices(TransportAction::Start, &occupied);
        assert!(starts.contains(&None));
        assert!(!starts.contains(&profile.commands.pause));
        assert!(!starts.contains(&profile.commands.stop));
        for key in starts {
            let mut draft = profile.clone();
            draft
                .set_command(TransportAction::Start, key, &occupied)
                .unwrap();
            assert_eq!(draft.commands.start, key);
            assert_eq!(draft.commands.pause, profile.commands.pause);
            assert_eq!(draft.commands.stop, profile.commands.stop);
            assert_eq!(draft.config, profile.config);
        }
        assert_eq!(profile, before);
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
