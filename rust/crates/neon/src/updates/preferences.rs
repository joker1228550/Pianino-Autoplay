//! The update mode and its monotonic saved revision are persisted. Channel
//! trust and executable paths cannot be represented by this bounded file.

use super::Mode;
use crate::desktop_settings::disk;
use crate::update_owner::channel::{self, PersistedPolicy, Policy};
use std::path::PathBuf;

pub const SETTINGS_FILE: &str = channel::PREFERENCE_FILE;
const LIMIT: usize = channel::PREFERENCE_LIMIT;
const INVALID: &str = "Файл update-settings.v1 повреждён или неизвестной версии. Исходный файл сохранён; выбор режима не перезаписан.";
const IO: &str =
    "Не удалось прочитать или сохранить режим обновлений. Проверьте доступ к папке профиля.";
const CHANGED: &str =
    "Режим обновлений изменён в другом окне. Откройте настройки снова; ваш выбор не записан.";
const BUSY: &str = "Настройки обновлений заняты: update-settings.v1.writing. Изменения остаются в окне; проверьте папку профиля.";
const ERRORS: disk::Errors = disk::Errors {
    bad: INVALID,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreError {
    Invalid,
    Io,
    Changed,
    Busy,
}

impl StoreError {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Invalid => INVALID,
            Self::Io => IO,
            Self::Changed => CHANGED,
            Self::Busy => BUSY,
        }
    }

    fn from_disk(reason: &'static str) -> Self {
        match reason {
            INVALID => Self::Invalid,
            CHANGED => Self::Changed,
            BUSY => Self::Busy,
            _ => Self::Io,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    path: PathBuf,
    mode: Mode,
    policy: PersistedPolicy,
    raw: Option<Vec<u8>>,
}

impl Snapshot {
    pub const fn mode(&self) -> Mode {
        self.mode
    }

    pub const fn exists(&self) -> bool {
        self.raw.is_some()
    }

    pub const fn policy(&self) -> PersistedPolicy {
        self.policy
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Missing preferences select NotifyOnly without creating a file. An
    /// unknown or corrupt file returns a blocked result and remains untouched.
    pub fn load(&self) -> Result<Snapshot, StoreError> {
        let raw = disk::read(&self.path, LIMIT, ERRORS).map_err(StoreError::from_disk)?;
        let policy = PersistedPolicy::decode(raw.as_deref()).map_err(|_| StoreError::Invalid)?;
        let mode = Mode::from_byte(policy.policy() as u8).ok_or(StoreError::Invalid)?;
        Ok(Snapshot {
            path: self.path.clone(),
            mode,
            policy,
            raw,
        })
    }

    /// Compare the exact opened bytes, including absence, under the existing
    /// exclusive writer. A snapshot from another profile cannot authorize a save.
    pub fn save(&self, mode: Mode, expected: &Snapshot) -> Result<Snapshot, StoreError> {
        if expected.path != self.path {
            return Err(StoreError::Changed);
        }
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if before != expected.raw.as_deref() {
                    return Err(CHANGED);
                }
                let policy = expected
                    .policy
                    .next(Policy::from_byte(mode as u8).map_err(|_| INVALID)?)
                    .map_err(|_| INVALID)?;
                let raw = policy.encode().map_err(|_| INVALID)?.to_vec();
                Ok((
                    raw.clone(),
                    Snapshot {
                        path: self.path.clone(),
                        mode,
                        policy,
                        raw: Some(raw),
                    },
                ))
            },
            || Ok(()),
        )
        .map_err(StoreError::from_disk)
    }
}
