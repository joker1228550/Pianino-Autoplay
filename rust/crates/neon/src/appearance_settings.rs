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
const MOTION_MAGIC: &[u8; 8] = b"PNAPPR2\0";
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
pub enum MotionPolicy {
    Off,
    Minimal,
    #[default]
    Standard,
}
impl MotionPolicy {
    pub const fn duration_ms(self) -> u64 {
        match self {
            Self::Off => 0,
            Self::Minimal => 90,
            Self::Standard => 180,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub text_scale: TextScale,
    pub motion: MotionPolicy,
}
impl Settings {
    pub fn encode(self) -> Vec<u8> {
        if self.motion == MotionPolicy::Standard {
            let mut bytes = MAGIC.to_vec();
            bytes.push(self.text_scale.percent());
            bytes
        } else {
            let mut bytes = MOTION_MAGIC.to_vec();
            bytes.push(self.text_scale.percent());
            bytes.push(u8::from(self.motion == MotionPolicy::Minimal));
            bytes
        }
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        let motion = if bytes.len() == 9 && &bytes[..8] == MAGIC {
            MotionPolicy::Standard
        } else if bytes.len() == 10 && &bytes[..8] == MOTION_MAGIC {
            match bytes[9] {
                0 => MotionPolicy::Off,
                1 => MotionPolicy::Minimal,
                _ => return Err(BAD),
            }
        } else {
            return Err(BAD);
        };
        Ok(Self {
            text_scale: TextScale::from_percent(bytes[8]).ok_or(BAD)?,
            motion,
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

pub fn location() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    root.is_absolute()
        .then(|| root.join("PianinoStudio/NeonPreview").join(NAME))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Scale(TextScale),
    Motion(MotionPolicy),
    Reset,
    Cancel,
    Save,
}
impl Action {
    pub const ALL: [Self; 6] = [
        Self::Scale(TextScale::Normal),
        Self::Scale(TextScale::Large),
        Self::Scale(TextScale::Larger),
        Self::Reset,
        Self::Cancel,
        Self::Save,
    ];
    pub const MOTION: [Self; 3] = [
        Self::Motion(MotionPolicy::Off),
        Self::Motion(MotionPolicy::Minimal),
        Self::Motion(MotionPolicy::Standard),
    ];
    pub fn ordered(modern: bool) -> Vec<Self> {
        let mut actions = Self::ALL[..3].to_vec();
        if modern {
            actions.extend(Self::MOTION);
        }
        actions.extend_from_slice(&Self::ALL[3..]);
        actions
    }
    pub const fn id(self) -> &'static str {
        match self {
            Self::Scale(TextScale::Normal) => "appearance.scale.100",
            Self::Scale(TextScale::Large) => "appearance.scale.110",
            Self::Scale(TextScale::Larger) => "appearance.scale.125",
            Self::Motion(MotionPolicy::Off) => "appearance.motion.off",
            Self::Motion(MotionPolicy::Minimal) => "appearance.motion.minimal",
            Self::Motion(MotionPolicy::Standard) => "appearance.motion.standard",
            Self::Reset => "appearance.reset",
            Self::Cancel => "appearance.cancel",
            Self::Save => "appearance.save",
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Scale(scale) => scale.label(),
            Self::Motion(MotionPolicy::Off) => "Без анимаций",
            Self::Motion(MotionPolicy::Minimal) => "Минимальные",
            Self::Motion(MotionPolicy::Standard) => "Стандартные",
            Self::Reset => "По умолчанию",
            Self::Cancel => "Отмена",
            Self::Save => "Сохранить",
        }
    }
}

pub struct Panel {
    pub editor: Editor,
    pub focus: Action,
    pub notice: String,
    pub revision: u64,
}

/// A draft changes the sample only. The live layout changes after an explicit
/// successful save, and every ordinary restart reads the same validated file.
pub struct State {
    pub applied: Settings,
    pub panel: Option<Panel>,
    revision: u64,
}
impl State {
    pub fn new() -> Self {
        let applied = location()
            .and_then(|path| Store::new(path).load().ok())
            .map(|snapshot| snapshot.settings)
            .unwrap_or_default();
        Self {
            applied,
            panel: None,
            revision: 0,
        }
    }
    pub fn open(&mut self) -> Result<(), &'static str> {
        let editor = Editor::new(Store::new(location().ok_or(IO)?))?;
        let focus = Action::Scale(editor.draft.text_scale);
        self.revision = self.revision.wrapping_add(1).max(1);
        self.panel = Some(Panel {
            editor,
            focus,
            notice: String::new(),
            revision: self.revision,
        });
        Ok(())
    }
    pub fn choose(&mut self, action: Action) -> Result<bool, &'static str> {
        let Some(panel) = self.panel.as_mut() else {
            return Ok(false);
        };
        panel.focus = action;
        match action {
            Action::Scale(scale) => panel.editor.set_text_scale(scale),
            Action::Motion(policy) => panel.editor.draft.motion = policy,
            Action::Reset => panel.editor.reset(),
            Action::Cancel => self.panel = None,
            Action::Save => {
                self.applied = panel.editor.save(&location().ok_or(IO)?)?;
                self.panel = None;
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn advance(&mut self, backwards: bool, modern: bool) {
        if let Some(panel) = &mut self.panel {
            let actions = Action::ordered(modern);
            let index = actions.iter().position(|&a| a == panel.focus).unwrap_or(0);
            let step = if backwards { actions.len() - 1 } else { 1 };
            panel.focus = actions[(index + step) % actions.len()];
        }
    }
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
