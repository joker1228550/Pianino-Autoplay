//! Accepted local Assist choices, independently scoped to each keyboard.
//! This file contains no Skill, document, score, draft or transport command.
use super::Choice;
use crate::{
    desktop_settings::disk::{self, Errors},
    keys::Mapping,
};
use pianino_preview::practice::Level;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub(crate) const NAME: &str = "assist-settings.v1";
const LEGACY_MAGIC: &[u8; 8] = b"PNASST1\0";
const MAGIC: &[u8; 8] = b"PNASST2\0";
const LIMIT: usize = 512;
pub(crate) const BAD: &str =
    "Сохранённый выбор Assist повреждён. Выберите параметры заново или восстановите базовый выбор.";
const IO: &str = "Выбор Assist не сохранён: проверьте доступ к папке профиля. Текущая попытка использует ваш выбор.";
const CHANGED: &str = "Сохранённый выбор Assist уже изменился. Текущая попытка использует ваш выбор без перезаписи файла.";
const BUSY: &str = "Выбор Assist не сохранён: другая запись ещё не завершена. Текущая попытка использует ваш выбор.";
pub(crate) const LEARNING_BAD: &str = "Средний, 100%: выбор повреждён";
pub(crate) const LEARNING_UNAVAILABLE: &str = "Средний, 100%: выбор недоступен";
const ERRORS: Errors = Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};

fn index(keyboard: Mapping) -> usize {
    match keyboard {
        Mapping::Studio => 0,
        Mapping::Virtual => 1,
    }
}

fn valid(choice: Choice) -> bool {
    crate::desk::SPEEDS.contains(&choice.speed)
}

/// One explicitly accepted local choice. Feedback visibility has no bearing
/// on the musical Choice, adaptation, physical inputs or scoring rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub choice: Choice,
    pub hints: bool,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            choice: Choice::default(),
            hints: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Settings {
    choices: [Option<Selection>; 2],
}
impl Settings {
    fn encode(self) -> Result<Vec<u8>, &'static str> {
        let mut bytes = MAGIC.to_vec();
        for choice in self.choices {
            match choice {
                Some(Selection { choice, hints }) if valid(choice) => bytes.extend([
                    1,
                    u8::from(choice.fixed),
                    choice.level as u8,
                    choice.speed,
                    u8::from(hints),
                ]),
                Some(_) => return Err(BAD),
                None => bytes.extend([0; 5]),
            }
        }
        Ok(bytes)
    }

    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        // The on-disk path stays stable. Merely opening an older profile
        // never migrates its bytes; only an accepted Start publishes v2.
        let width = match bytes {
            bytes if bytes.len() == 16 && &bytes[..8] == LEGACY_MAGIC => 4,
            bytes if bytes.len() == 18 && &bytes[..8] == MAGIC => 5,
            _ => return Err(BAD),
        };
        let mut settings = Self::default();
        for (slot, fields) in settings
            .choices
            .iter_mut()
            .zip(bytes[8..].chunks_exact(width))
        {
            if fields.iter().all(|&value| value == 0) {
                continue;
            }
            if fields[0] != 1 || fields[1] > 1 || fields.get(4).is_some_and(|&hints| hints > 1) {
                return Err(BAD);
            }
            let choice = Choice {
                fixed: fields[1] == 1,
                level: *Level::ALL.get(usize::from(fields[2])).ok_or(BAD)?,
                speed: fields[3],
            };
            if !valid(choice) {
                return Err(BAD);
            }
            *slot = Some(Selection {
                choice,
                hints: fields.get(4).is_none_or(|&hints| hints == 1),
            });
        }
        Ok(settings)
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

#[derive(Debug)]
struct Snapshot {
    path: PathBuf,
    parent: PathBuf,
    bytes: Option<Vec<u8>>,
    settings: Option<Settings>,
}

#[derive(Debug)]
pub(crate) struct Store {
    path: PathBuf,
}
impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn load(&self) -> Result<Snapshot, &'static str> {
        if !self.path.is_absolute() {
            return Err(IO);
        }
        let parent = identity(self.path.parent().ok_or(IO)?)?;
        let bytes = disk::read(&self.path, LIMIT, ERRORS)?;
        // A bounded unreadable format remains an exact recovery source.
        // Merely opening the panel cannot rewrite or rename that source.
        let settings = bytes.as_deref().map_or(Some(Settings::default()), |bytes| {
            Settings::decode(bytes).ok()
        });
        Ok(Snapshot {
            path: self.path.clone(),
            parent,
            bytes,
            settings,
        })
    }

    fn preserve_damaged(&self, bytes: &[u8]) -> Result<(), &'static str> {
        for suffix in 0..100 {
            let mut backup = self.path.as_os_str().to_owned();
            backup.push(if suffix == 0 {
                ".recovery".to_owned()
            } else {
                format!(".recovery.{suffix}")
            });
            let backup = PathBuf::from(backup);
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&backup)
            {
                Ok(mut file) => {
                    if file
                        .write_all(bytes)
                        .and_then(|()| file.sync_all())
                        .is_err()
                    {
                        drop(file);
                        let _ = fs::remove_file(backup);
                        return Err(IO);
                    }
                    return Ok(());
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    if disk::read(&backup, LIMIT, ERRORS).ok().flatten().as_deref() == Some(bytes) {
                        return Ok(());
                    }
                }
                Err(_) => return Err(IO),
            }
        }
        Err(IO)
    }

    fn save(
        &self,
        keyboard: Mapping,
        choice: Selection,
        expected: &Snapshot,
        recover: bool,
    ) -> Result<(), &'static str> {
        if self.path != expected.path {
            return Err(CHANGED);
        }
        if !valid(choice.choice) || expected.settings.is_none() && !recover {
            return Err(BAD);
        }
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if before != expected.bytes.as_deref() {
                    return Err(CHANGED);
                }
                let mut settings = expected.settings.unwrap_or_default();
                settings.choices[index(keyboard)] = Some(choice);
                let bytes = settings.encode()?;
                if expected.settings.is_none() {
                    self.preserve_damaged(before.ok_or(CHANGED)?)?;
                }
                Ok((bytes, ()))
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

/// The UI owns one read-only snapshot until an explicit accepted Start.
/// Recovery also remains a draft; closing the window leaves every byte intact.
#[derive(Debug)]
pub(crate) struct Editor {
    store: Store,
    current: Snapshot,
    recovery: bool,
}
impl Editor {
    pub fn new(store: Store) -> Result<Self, &'static str> {
        let current = store.load()?;
        Ok(Self {
            store,
            current,
            recovery: false,
        })
    }

    pub fn selected(&self, keyboard: Mapping) -> Option<Selection> {
        self.current.settings?.choices[index(keyboard)]
    }

    pub fn damaged(&self) -> bool {
        self.current.settings.is_none()
    }

    pub fn recovery(&self) -> bool {
        self.recovery
    }

    pub fn recover(&mut self) {
        self.recovery = self.damaged();
    }

    pub fn save(
        &self,
        current_path: &Path,
        keyboard: Mapping,
        choice: Selection,
    ) -> Result<(), &'static str> {
        if current_path != self.store.path {
            return Err(CHANGED);
        }
        self.store
            .save(keyboard, choice, &self.current, self.recovery)
    }
}

/// A new local Learning owner may borrow the last explicitly accepted choice
/// for this exact keyboard. Reading never recovers, saves or starts anything.
/// A failed read leaves the ordinary defaults available with a visible notice.
pub(crate) fn learning_choice(
    remembered: Result<Option<Editor>, &'static str>,
    keyboard: Mapping,
) -> (Selection, Option<&'static str>) {
    match remembered {
        Ok(Some(editor)) if editor.damaged() => (Selection::default(), Some(LEARNING_BAD)),
        Ok(Some(editor)) => (editor.selected(keyboard).unwrap_or_default(), None),
        Ok(None) => (Selection::default(), None),
        Err(BAD) => (Selection::default(), Some(LEARNING_BAD)),
        Err(_) => (Selection::default(), Some(LEARNING_UNAVAILABLE)),
    }
}

#[cfg(test)]
mod tests;
