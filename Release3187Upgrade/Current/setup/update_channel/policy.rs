//! Exact persisted revision from the profile selected by this installation.
//! The short writer guard shares Neon's existing .writing exclusion boundary.
use super::{archive, bad};
use crate::{
    signed,
    update_owner::channel::{PREFERENCE_LIMIT, PREFERENCE_RELATIVE, PersistedPolicy},
};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    raw: Option<Vec<u8>>,
    value: PersistedPolicy,
}

impl Snapshot {
    pub(super) fn from_raw(raw: Option<Vec<u8>>) -> io::Result<Self> {
        let value = PersistedPolicy::decode(raw.as_deref())
            .map_err(|_| bad("Сохранённый режим обновлений повреждён или неизвестной версии."))?;
        Ok(Self { raw, value })
    }

    pub(super) fn read(profile: &Path) -> io::Result<Self> {
        let path = profile.join(PREFERENCE_RELATIVE);
        let mut parent = profile.to_path_buf();
        let mut pins = signed::pin_directory(profile)
            .ok_or_else(|| bad("Каталог режима обновлений содержит ссылку."))?;
        for name in ["PianinoStudio", "NeonPreview"] {
            parent.push(name);
            match fs::symlink_metadata(&parent) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Self::from_raw(None);
                }
                Err(error) => return Err(error),
                Ok(meta) if meta.is_dir() && meta.file_attributes() & 0x400 == 0 => {
                    pins.extend(
                        signed::pin_directory(&parent)
                            .ok_or_else(|| bad("Каталог режима обновлений содержит ссылку."))?,
                    );
                }
                Ok(_) => return Err(bad("Каталог режима обновлений содержит файл или ссылку.")),
            }
        }
        let raw = match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
            Ok(_) => {
                let _parents = signed::pin_directory(&parent)
                    .ok_or_else(|| bad("Каталог режима обновлений содержит ссылку."))?;
                Some(archive::read(&path, PREFERENCE_LIMIT as u64)?)
            }
        };
        Self::from_raw(raw)
    }

    pub(super) fn value(&self) -> PersistedPolicy {
        self.value
    }

    pub(super) fn raw(&self) -> Option<&[u8]> {
        self.raw.as_deref()
    }

    pub(super) fn fresh(&self, profile: &Path) -> io::Result<()> {
        if Self::read(profile)? == *self {
            Ok(())
        } else {
            Err(bad(
                "Режим обновлений изменился; прежнее получение отменено.",
            ))
        }
    }
}

pub(super) struct Guard {
    preference: Option<File>,
    file: Option<File>,
    path: PathBuf,
    _pins: Vec<File>,
}

impl Guard {
    pub(super) fn lock(profile: &Path, expected: &Snapshot) -> io::Result<Self> {
        let profile = archive::absolute(profile)?;
        let mut pins = signed::pin_directory(&profile)
            .ok_or_else(|| bad("Профиль обновлений содержит ссылку."))?;
        let mut parent = profile.clone();
        for name in ["PianinoStudio", "NeonPreview"] {
            parent.push(name);
            match fs::create_dir(&parent) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
            pins.extend(
                signed::pin_directory(&parent)
                    .ok_or_else(|| bad("Каталог режима обновлений содержит ссылку."))?,
            );
        }
        let path = parent.join("update-settings.v1.writing");
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(0x0020_0000)
            .open(&path)
            .map_err(|_| bad("Режим обновлений сейчас сохраняется. Повторите действие."))?;
        let mut guard = Self {
            preference: None,
            file: Some(file),
            path,
            _pins: pins,
        };
        let meta = guard.file.as_ref().unwrap().metadata()?;
        if !meta.is_file() || meta.len() != 0 || meta.file_attributes() & 0x400 != 0 {
            return Err(bad("Изменился собственный замок режима обновлений."));
        }
        if let Some(expected_raw) = expected.raw() {
            let mut preference = File::options()
                .read(true)
                .share_mode(1)
                .custom_flags(0x0020_0000)
                .open(profile.join(PREFERENCE_RELATIVE))?;
            let meta = preference.metadata()?;
            if !meta.is_file()
                || meta.file_attributes() & 0x400 != 0
                || meta.len() > PREFERENCE_LIMIT as u64
            {
                return Err(bad("Режим обновлений изменился перед подтверждением."));
            }
            let mut raw = Vec::new();
            (&mut preference)
                .take(PREFERENCE_LIMIT as u64 + 1)
                .read_to_end(&mut raw)?;
            if raw != expected_raw {
                return Err(bad("Режим обновлений изменился перед подтверждением."));
            }
            guard.preference = Some(preference);
        }
        expected.fresh(&profile)?;
        Ok(guard)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.preference.take();
        self.file.take();
        // Only the guard which created the writer sentinel removes it. The
        // pinned ancestors and no-sharing handle prevent replacement in use.
        let _ = fs::remove_file(&self.path);
    }
}
