//! Explicit application text scale. The OS high-contrast preference is never
//! stored here. Reading and cancelling do not create a profile or settings file.
use crate::desktop_settings::disk::{self, Errors};
use pianino_neon::appearance::TextScale;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const NAME: &str = "appearance-settings.v1";
const MAGIC: &[u8; 8] = b"PNAPPR1\0";
const LIMIT: usize = 512;
const BAD: &str =
    "Файл appearance-settings.v1 повреждён или неизвестной версии. Исходный файл сохранён.";
const IO: &str = "Не удалось прочитать или сохранить оформление. Проверьте папку профиля.";
const CHANGED: &str =
    "Профиль или оформление уже изменились. Откройте настройки снова; черновик сохранён в окне.";
const BUSY: &str = "Оформление занято: appearance-settings.v1.writing. Изменения остаются в окне.";
const ERRORS: Errors = Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub text_scale: TextScale,
}
impl Settings {
    pub fn encode(self) -> [u8; 9] {
        let mut bytes = [0; 9];
        bytes[..8].copy_from_slice(MAGIC);
        bytes[8] = self.text_scale.percent();
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != 9 || &bytes[..8] != MAGIC {
            return Err(BAD);
        }
        Ok(Self {
            text_scale: TextScale::from_percent(bytes[8]).ok_or(BAD)?,
        })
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

    pub fn save(&self, settings: Settings, expected: &Snapshot) -> Result<Snapshot, &'static str> {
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
                let bytes = settings.encode().to_vec();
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
                Ok(())
            },
        )
    }
}

pub struct Editor {
    store: Store,
    pub current: Snapshot,
    pub draft: Settings,
}
impl Editor {
    pub fn new(store: Store) -> Result<Self, &'static str> {
        let current = store.load()?;
        let draft = current.settings;
        Ok(Self {
            store,
            current,
            draft,
        })
    }
    pub fn dirty(&self) -> bool {
        self.draft != self.current.settings
    }
    pub fn set_text_scale(&mut self, value: TextScale) {
        self.draft.text_scale = value;
    }
    pub fn reset(&mut self) {
        self.draft = Settings::default();
    }
    pub fn save(&mut self, selected_profile_path: &Path) -> Result<Settings, &'static str> {
        if selected_profile_path != self.store.path() {
            return Err(CHANGED);
        }
        let saved = self.store.save(self.draft, &self.current)?;
        self.current = saved;
        Ok(self.current.settings)
    }
}

#[cfg(test)]
mod tests;
