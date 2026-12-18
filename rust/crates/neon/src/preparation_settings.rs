//! Explicit defaults for a future Majestic preparation, separate from documents.
//! No endpoint, HUD section, active result, or playback state is stored here.
use crate::desktop_settings::disk::{self, Errors};
use pianino_neon::legacy_settings;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const NAME: &str = "preparation-settings.v1";
const MAGIC: &[u8; 8] = b"PNPREP1\0";
const LIMIT: usize = 512;
const BAD: &str =
    "Файл preparation-settings.v1 повреждён или неизвестной версии. Исходный файл сохранён.";
const IO: &str =
    "Не удалось прочитать или сохранить параметры подготовки. Проверьте папку профиля.";
const CHANGED: &str =
    "Профиль или параметры уже изменились. Откройте панель снова; черновик не сохранён.";
const SOURCE_CHANGED: &str =
    "Прежние настройки изменились после просмотра. Откройте панель снова; черновик не сохранён.";
const BUSY: &str = "Параметры заняты: preparation-settings.v1.writing. Изменения остаются в окне; проверьте папку профиля.";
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub reliable: bool,
    pub allow_slower: bool,
}
impl Settings {
    fn encode(self) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&[u8::from(self.reliable), u8::from(self.allow_slower)]);
        bytes
    }
    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != 10 || &bytes[..8] != MAGIC || bytes[8] > 1 || bytes[9] > 1 {
            return Err(BAD);
        }
        Ok(Self {
            reliable: bytes[8] == 1,
            allow_slower: bytes[9] == 1,
        })
    }
    pub fn mode_label(self) -> &'static str {
        if self.reliable {
            "Надёжный ввод"
        } else {
            "Сохранить темп"
        }
    }
    pub fn tempo_label(self) -> &'static str {
        if self.allow_slower {
            "Можно предложить замедление"
        } else {
            "Только исходный темп"
        }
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
                let bytes = settings.encode();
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
    fn reliable(&self) -> Option<bool> {
        match self.review.value("KeyboardMode")? {
            "review:ReliableInput" => Some(true),
            "review:PreserveTempo" => Some(false),
            _ => None,
        }
    }
    fn allow_slower(&self) -> Option<bool> {
        match self.review.value("TempoChangesExplicitlyAllowed")? {
            "review:true" => Some(true),
            "review:false" => Some(false),
            _ => None,
        }
    }
    pub fn available(&self) -> bool {
        self.reliable().is_some() || self.allow_slower().is_some()
    }
    fn unknown_label(&self, field: &str) -> &'static str {
        if self.review.value(field) == Some("absent") {
            "Нет в прежнем профиле"
        } else {
            "Прежнее значение требует проверки"
        }
    }
    pub fn mode_label(&self) -> &'static str {
        self.reliable().map_or_else(
            || self.unknown_label("KeyboardMode"),
            |value| {
                Settings {
                    reliable: value,
                    ..Settings::default()
                }
                .mode_label()
            },
        )
    }
    pub fn tempo_label(&self) -> &'static str {
        self.allow_slower().map_or_else(
            || self.unknown_label("TempoChangesExplicitlyAllowed"),
            |value| {
                Settings {
                    allow_slower: value,
                    ..Settings::default()
                }
                .tempo_label()
            },
        )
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
        Ok(Settings {
            reliable: self.reliable().unwrap_or(current.reliable),
            allow_slower: self.allow_slower().unwrap_or(current.allow_slower),
        })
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
#[path = "preparation_settings/tests.rs"]
mod tests;
