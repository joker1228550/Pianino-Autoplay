//! Reviewed literal keyboard intervals for the next preparation.
//! No endpoint, HUD section, active result, or playback state is stored here.
use crate::desktop_settings::disk::{self, Errors};
use pianino_assist::majestic::{ManualTiming, TimingChoice};
use pianino_neon::legacy_settings;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const FIELDS: [&str; 4] = [
    "SingleKeyHoldMs",
    "ChordInternalDelayMs",
    "MaxNotesPerBurst",
    "BurstGapMs",
];

pub const NAME: &str = "keyboard-timing-settings.v1";
const MAGIC: &[u8; 8] = b"PNTIME1\0";
const LIMIT: usize = 512;
const BAD: &str =
    "Файл keyboard-timing-settings.v1 повреждён или неизвестной версии. Исходный файл сохранён.";
const IO: &str = "Не удалось прочитать или сохранить тайминги подготовки. Проверьте папку профиля.";
const CHANGED: &str =
    "Профиль или параметры уже изменились. Откройте панель снова; черновик не сохранён.";
const SOURCE_CHANGED: &str =
    "Прежние настройки изменились после просмотра. Откройте панель снова; черновик не сохранён.";
const BUSY: &str = "Параметры заняты: keyboard-timing-settings.v1.writing. Изменения остаются в окне; проверьте папку профиля.";
const LEGACY_BAD: &str =
    "Журнал прежних настроек повреждён или неизвестной версии. Перенос значений недоступен.";
const ERRORS: Errors = Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};
const LEGACY_ERRORS: Errors = Errors {
    bad: LEGACY_BAD,
    io: IO,
    changed: SOURCE_CHANGED,
    busy: BUSY,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub automatic: bool,
    /// Retained while automatic mode is selected, but never used by it.
    pub manual: ManualTiming,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            automatic: true,
            manual: ManualTiming::default(),
        }
    }
}
impl Settings {
    fn encode(self) -> Result<Vec<u8>, &'static str> {
        self.manual.validate()?;
        let mut bytes = MAGIC.to_vec();
        bytes.push(u8::from(self.automatic));
        for value in self.values() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        Ok(bytes)
    }
    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != 17 || &bytes[..8] != MAGIC || bytes[8] > 1 {
            return Err(BAD);
        }
        let read = |offset| u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        let value = Self {
            automatic: bytes[8] == 1,
            manual: ManualTiming {
                hold_ms: read(9),
                modifier_lead_ms: read(11),
                max_notes_per_burst: read(13),
                burst_gap_ms: read(15),
            },
        };
        value.manual.validate().map_err(|_| BAD)?;
        Ok(value)
    }
    pub fn choice(self) -> TimingChoice {
        if self.automatic {
            TimingChoice::Automatic
        } else {
            TimingChoice::Manual(self.manual)
        }
    }
    pub fn mode_label(self) -> &'static str {
        if self.automatic {
            "Автоматически"
        } else {
            "Вручную"
        }
    }
    pub fn values(self) -> [u16; 4] {
        [
            self.manual.hold_ms,
            self.manual.modifier_lead_ms,
            self.manual.max_notes_per_burst,
            self.manual.burst_gap_ms,
        ]
    }
    pub fn parse(automatic: bool, fields: [&str; 4]) -> Result<Self, &'static str> {
        let mut values = [0; 4];
        for (out, text) in values.iter_mut().zip(fields) {
            if text.is_empty() || text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(
                    "Введите целые значения: нажатие 1–10000, Shift и пауза 0–10000, группа 1–128.",
                );
            }
            *out = text
                .parse::<u16>()
                .map_err(|_| "Значение интервала слишком велико.")?;
        }
        let value = Self {
            automatic,
            manual: ManualTiming {
                hold_ms: values[0],
                modifier_lead_ms: values[1],
                max_notes_per_burst: values[2],
                burst_gap_ms: values[3],
            },
        };
        value.manual.validate()?;
        Ok(value)
    }
}

fn identity(path: &Path) -> Result<PathBuf, &'static str> {
    let mut at = path;
    let mut missing = Vec::new();
    loop {
        match fs::canonicalize(at) {
            Ok(mut resolved) => {
                for part in missing.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing.push(at.file_name().ok_or(IO)?.to_os_string());
                at = at.parent().ok_or(IO)?;
            }
            Err(_) => return Err(IO),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    path: PathBuf,
    parent: PathBuf,
    bytes: Option<Vec<u8>>,
    pub settings: Settings,
}
#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}
impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn load(&self) -> Result<Snapshot, &'static str> {
        if !self.path.is_absolute() {
            return Err(IO);
        }
        let parent = identity(self.path.parent().ok_or(IO)?)?;
        let bytes = disk::read(&self.path, LIMIT, ERRORS)?;
        let settings = bytes
            .as_deref()
            .map(Settings::decode)
            .transpose()?
            .unwrap_or_default();
        Ok(Snapshot {
            path: self.path.clone(),
            parent,
            bytes,
            settings,
        })
    }
    pub fn legacy(&self) -> Result<Option<Legacy>, &'static str> {
        let path = self.path.with_file_name(legacy_settings::NAME);
        let Some(bytes) = disk::read(&path, legacy_settings::LIMIT as usize, LEGACY_ERRORS)? else {
            return Ok(None);
        };
        let review = legacy_settings::Review::parse(&bytes).map_err(|_| LEGACY_BAD)?;
        Ok(Some(Legacy {
            path,
            bytes,
            review,
        }))
    }
    pub fn save(
        &self,
        settings: Settings,
        expected: &Snapshot,
        source: Option<&Legacy>,
    ) -> Result<Snapshot, &'static str> {
        if self.path != expected.path {
            return Err(CHANGED);
        }
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if before != expected.bytes.as_deref() {
                    return Err(CHANGED);
                }
                if let Some(bytes) = before {
                    Settings::decode(bytes)?;
                }
                let bytes = settings.encode()?;
                Ok((
                    bytes.clone(),
                    Snapshot {
                        path: self.path.clone(),
                        parent: expected.parent.clone(),
                        bytes: Some(bytes),
                        settings,
                    },
                ))
            },
            || {
                if identity(self.path.parent().ok_or(IO)?)? != expected.parent {
                    return Err(CHANGED);
                }
                if let Some(source) = source {
                    if source.path != self.path.with_file_name(legacy_settings::NAME) {
                        return Err(SOURCE_CHANGED);
                    }
                    source.check()?;
                }
                Ok(())
            },
        )
    }
}

#[derive(Debug)]
pub struct Legacy {
    path: PathBuf,
    bytes: Vec<u8>,
    review: legacy_settings::Review,
}
impl Legacy {
    pub fn release(&self) -> &str {
        self.review.release()
    }
    pub fn backup(&self) -> bool {
        self.review.backup()
    }
    fn automatic(&self) -> Option<bool> {
        match self.review.value("AutoTuneKeyboard")? {
            "review:true" => Some(true),
            "review:false" => Some(false),
            _ => None,
        }
    }
    fn number(&self, field: &str) -> Option<u16> {
        self.review
            .value(field)?
            .strip_prefix("review:")?
            .parse()
            .ok()
    }
    pub fn available(&self) -> bool {
        self.automatic().is_some() || FIELDS.iter().any(|name| self.number(name).is_some())
    }
    pub fn label(&self, field: &str) -> String {
        if field == "AutoTuneKeyboard" {
            if let Some(automatic) = self.automatic() {
                return Settings {
                    automatic,
                    ..Settings::default()
                }
                .mode_label()
                .into();
            }
        } else if let Some(value) = self.number(field) {
            return value.to_string();
        }
        if self.review.value(field) == Some("absent") {
            "Нет в прежнем профиле"
        } else {
            "Требует проверки"
        }
        .into()
    }
    fn check(&self) -> Result<(), &'static str> {
        if disk::read(&self.path, legacy_settings::LIMIT as usize, LEGACY_ERRORS)?.as_deref()
            != Some(self.bytes.as_slice())
        {
            return Err(SOURCE_CHANGED);
        }
        Ok(())
    }
    pub fn apply(&self, current: Settings) -> Result<Settings, &'static str> {
        self.check()?;
        if !self.available() {
            return Err("В прежнем профиле нет применимых параметров подготовки.");
        }
        let values = current.values();
        let next = Settings {
            automatic: self.automatic().unwrap_or(current.automatic),
            manual: ManualTiming {
                hold_ms: self.number(FIELDS[0]).unwrap_or(values[0]),
                modifier_lead_ms: self.number(FIELDS[1]).unwrap_or(values[1]),
                max_notes_per_burst: self.number(FIELDS[2]).unwrap_or(values[2]),
                burst_gap_ms: self.number(FIELDS[3]).unwrap_or(values[3]),
            },
        };
        next.manual.validate()?;
        Ok(next)
    }
}

pub struct Editor {
    pub store: Store,
    pub current: Snapshot,
    pub draft: Settings,
    pub legacy: Option<Legacy>,
    pub notice: String,
    pub from_legacy: bool,
}
impl Editor {
    pub fn new(store: Store) -> Result<Self, &'static str> {
        let current = store.load()?;
        let (legacy, notice) = match store.legacy() {
            Ok(value) => (value, String::new()),
            Err(error) => (None, error.into()),
        };
        Ok(Self {
            store,
            draft: current.settings,
            current,
            legacy,
            notice,
            from_legacy: false,
        })
    }
    pub fn import(&mut self) -> Result<(), &'static str> {
        self.draft = self
            .legacy
            .as_ref()
            .ok_or("В этом профиле нет прежних настроек.")?
            .apply(self.draft)?;
        self.from_legacy = true;
        self.notice =
            "Прежние значения перенесены в черновик. Для записи нажмите «Сохранить».".into();
        Ok(())
    }
    pub fn reset(&mut self) {
        self.draft = Settings::default();
        self.from_legacy = false;
        self.notice =
            "В черновике восстановлен автоматический режим. Для записи нажмите «Сохранить».".into();
    }
    pub fn save(&mut self, current_path: &Path) -> Result<(), &'static str> {
        if current_path != self.store.path() {
            return Err(CHANGED);
        }
        self.current = self.store.save(
            self.draft,
            &self.current,
            self.from_legacy.then_some(self.legacy.as_ref()).flatten(),
        )?;
        self.from_legacy = false;
        self.notice =
            "Сохранено. Параметры действуют только при новой подготовке; готовая партия сохранена."
                .into();
        Ok(())
    }
}

#[cfg(test)]
#[path = "keyboard_timing_settings/tests.rs"]
mod tests;
