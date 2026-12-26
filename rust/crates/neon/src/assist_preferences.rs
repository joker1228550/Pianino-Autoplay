//! The next local Assist preparation, independent from an immutable take.
//! Loading never opens a document, chooses an input device or starts playback.
use crate::{
    desktop_settings::disk,
    keys,
    training::setup::{Choice, Options},
};
use pianino_assist::fixed::Skill;
use pianino_preview::practice::Level;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

const NAME: &str = "assist-settings.v1";
const MAGIC: &[u8; 8] = b"PNASST1\0";
const LIMIT: usize = Skill::LIMIT + 16;
const BAD: &str =
    "Файл настроек полуавтомата повреждён или неизвестной версии. Исходный файл сохранён.";
const IO: &str = "Не удалось сохранить настройки полуавтомата. Проверьте доступ к папке профиля.";
const CHANGED: &str = "Настройки полуавтомата изменились. Откройте подготовку снова.";
const BUSY: &str = "Настройки полуавтомата заняты. Прежняя партия и профиль сохранены.";
const ERRORS: disk::Errors = disk::Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};

#[derive(Clone, Debug)]
pub(crate) struct Profile {
    raw: Vec<u8>,
    skill: Skill,
}

impl Profile {
    pub fn read(raw: Vec<u8>) -> Result<Self, &'static str> {
        let skill = Skill::decode(&raw)?;
        Ok(Self { raw, skill })
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.raw
    }

    pub fn skill(&self) -> &Skill {
        &self.skill
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Settings {
    pub choice: Choice,
    pub hints: bool,
    pub profile: Option<Profile>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            choice: Choice::default(),
            hints: true,
            profile: None,
        }
    }
}

impl Settings {
    pub fn skill(&self) -> Option<Skill> {
        self.profile.as_ref().map(|profile| profile.skill().clone())
    }

    pub fn options(&self, keyboard: keys::Mapping) -> Options {
        Options {
            level: self.choice.name().into(),
            speed: self.choice.speed,
            fixed: self.choice.fixed,
            hints: self.hints,
            keyboard,
            skill: self.skill(),
        }
    }

    pub(crate) fn encode(&self) -> Result<Vec<u8>, &'static str> {
        if !crate::desk::SPEEDS.contains(&self.choice.speed) {
            return Err(BAD);
        }
        let raw = self
            .profile
            .as_ref()
            .map_or(&[][..], |profile| profile.raw.as_slice());
        if raw.len() > Skill::LIMIT {
            return Err(BAD);
        }
        let mut out = MAGIC.to_vec();
        out.extend([
            self.choice.level as u8,
            u8::from(self.choice.fixed),
            self.choice.speed,
            u8::from(self.hints),
        ]);
        out.extend((raw.len() as u32).to_le_bytes());
        out.extend(raw);
        Ok(out)
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        // C8 persisted only the explicit difficulty and tempo. Import those
        // exact values; absence of a profile never becomes a measurement.
        // A read remains read-only. The next deliberate save uses this codec.
        if bytes.len() == 11 && &bytes[..8] == MAGIC && bytes[9] <= 1 {
            let choice = Choice {
                level: *Level::ALL.get(usize::from(bytes[8])).ok_or(BAD)?,
                fixed: bytes[9] == 1,
                speed: bytes[10],
            };
            if !crate::desk::SPEEDS.contains(&choice.speed) {
                return Err(BAD);
            }
            return Ok(Self {
                choice,
                ..Self::default()
            });
        }
        if bytes.len() < 16
            || bytes.len() > LIMIT
            || &bytes[..8] != MAGIC
            || bytes[9] > 1
            || bytes[11] > 1
        {
            return Err(BAD);
        }
        let len = u32::from_le_bytes(bytes[12..16].try_into().map_err(|_| BAD)?) as usize;
        if len != bytes.len() - 16 {
            return Err(BAD);
        }
        let result = Self {
            choice: Choice {
                level: *Level::ALL.get(usize::from(bytes[8])).ok_or(BAD)?,
                fixed: bytes[9] == 1,
                speed: bytes[10],
            },
            hints: bytes[11] == 1,
            profile: (!bytes[16..].is_empty())
                .then(|| Profile::read(bytes[16..].to_vec()))
                .transpose()
                .map_err(|_| BAD)?,
        };
        if result.encode()? != bytes {
            return Err(BAD);
        }
        Ok(result)
    }
}

#[derive(Clone)]
struct Snapshot {
    path: PathBuf,
    raw: Option<Vec<u8>>,
    settings: Settings,
}

#[derive(Clone)]
struct Store {
    path: PathBuf,
}

fn checked_path(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute()
        || path.file_name().is_none()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err(IO);
    }
    for parent in path.ancestors().skip(1) {
        match fs::symlink_metadata(parent) {
            Ok(metadata) => {
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err(IO);
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if metadata.file_attributes() & 0x400 != 0 {
                        return Err(IO);
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(IO),
        }
    }
    Ok(())
}

impl Store {
    fn load(&self) -> Result<Snapshot, &'static str> {
        checked_path(&self.path)?;
        let raw = disk::read(&self.path, LIMIT, ERRORS)?;
        let settings = raw
            .as_deref()
            .map(Settings::decode)
            .transpose()?
            .unwrap_or_default();
        Ok(Snapshot {
            path: self.path.clone(),
            raw,
            settings,
        })
    }

    fn save(&self, next: Settings, expected: &Snapshot) -> Result<Snapshot, &'static str> {
        if self.path != expected.path || !self.path.is_absolute() {
            return Err(CHANGED);
        }
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if before != expected.raw.as_deref() {
                    return Err(CHANGED);
                }
                if let Some(raw) = before {
                    Settings::decode(raw)?;
                }
                let raw = next.encode()?;
                Ok((
                    raw.clone(),
                    Snapshot {
                        path: self.path.clone(),
                        raw: Some(raw),
                        settings: next,
                    },
                ))
            },
            || checked_path(&self.path),
        )
    }
}

pub(crate) struct State {
    store: Option<Store>,
    snapshot: Option<Snapshot>,
    temporary: bool,
    settings: Settings,
    generation: u64,
    pub warning: Option<String>,
}

impl State {
    pub fn new(ci: bool) -> Self {
        let override_path = ci
            .then(|| {
                std::env::var_os("PIANINO_ASSIST_PROFILE")
                    .or_else(|| std::env::var_os("PIANINO_ASSIST_PREFERENCES"))
            })
            .flatten();
        let temporary = ci && override_path.is_none();
        let path = if ci {
            override_path.map(PathBuf::from)
        } else {
            crate::shortcuts::location().map(|path| path.with_file_name(NAME))
        };
        Self::open(path, temporary)
    }

    fn open(path: Option<PathBuf>, temporary: bool) -> Self {
        let mut state = Self {
            store: path.map(|path| Store { path }),
            snapshot: None,
            temporary,
            settings: Settings::default(),
            generation: 0,
            warning: None,
        };
        if let Err(error) = state.reload() {
            state.warning = Some(error.into());
        }
        state
    }

    fn reload(&mut self) -> Result<(), &'static str> {
        if self.temporary {
            return Ok(());
        }
        let snapshot = self.store.as_ref().ok_or(IO)?.load()?;
        self.settings = snapshot.settings.clone();
        self.snapshot = Some(snapshot);
        self.generation = self.generation.wrapping_add(1);
        self.warning = None;
        Ok(())
    }

    /// A failed writer keeps the current value. Reopening re-reads the
    /// external choice before another deliberate Apply/Start can replace it.
    pub fn retry_read(&mut self) -> Result<(), &'static str> {
        if (self.warning.is_some() || self.verify_current().is_err())
            && let Err(error) = self.reload()
        {
            self.warning = Some(error.into());
            return Err(error);
        }
        Ok(())
    }

    pub fn verify_current(&self) -> Result<(), &'static str> {
        if self.temporary {
            return Ok(());
        }
        let snapshot = self.snapshot.as_ref().ok_or(IO)?;
        let current = self.store.as_ref().ok_or(IO)?.load()?;
        if snapshot.path != current.path || snapshot.raw != current.raw {
            return Err(CHANGED);
        }
        Ok(())
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Explicit startup input remains a session-only choice until accepted
    /// through ordinary preparation. It does not overwrite the profile.
    pub fn stage_profile(&mut self, profile: Profile) {
        self.settings.profile = Some(profile);
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn save(&mut self, next: Settings) -> Result<(), &'static str> {
        let result = if self.temporary {
            next.encode().map(|_| None)
        } else {
            self.store.as_ref().ok_or(IO).and_then(|store| {
                store
                    .save(next.clone(), self.snapshot.as_ref().ok_or(IO)?)
                    .map(Some)
            })
        };
        match result {
            Ok(snapshot) => {
                self.snapshot = snapshot;
                self.settings = next;
                self.generation = self.generation.wrapping_add(1);
                self.warning = None;
                Ok(())
            }
            Err(error) => {
                self.warning = Some(error.into());
                Err(error)
            }
        }
    }

    pub fn select_profile(&mut self, profile: Option<Profile>) -> Result<(), &'static str> {
        let mut next = self.settings.clone();
        next.profile = profile;
        self.save(next)
    }
}

#[cfg(test)]
mod tests;
