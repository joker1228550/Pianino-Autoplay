//! Explicit application text scale, navigation and decorative motion. The OS
//! observations are never stored here. Reading and cancelling do not
//! create a profile or settings file.
use crate::desktop_settings::disk::{self, Errors};
use pianino_neon::appearance::{MotionPreference, TextScale};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const NAME: &str = "appearance-settings.v1";
const MAGIC: &[u8; 8] = b"PNAPPR1\0";
const NAVIGATION_MAGIC: &[u8; 8] = b"PNAPPR2\0";
const MOTION_MAGIC: &[u8; 8] = b"PNAPPR3\0";
const KEYBOARD_MAGIC: &[u8; 8] = b"PNAPPR4\0";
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
pub enum Navigation {
    #[default]
    Labelled,
    Compact,
}
impl Navigation {
    pub const ALL: [Self; 2] = [Self::Labelled, Self::Compact];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Labelled => "С подписями",
            Self::Compact => "Компактная",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyboardVisibility {
    #[default]
    Shown,
    Hidden,
}
impl KeyboardVisibility {
    pub const ALL: [Self; 2] = [Self::Shown, Self::Hidden];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Shown => "Показана",
            Self::Hidden => "Скрыта",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub text_scale: TextScale,
    pub navigation: Navigation,
    pub motion: MotionPreference,
    pub keyboard: KeyboardVisibility,
}
impl Settings {
    pub fn encode(self) -> Vec<u8> {
        // Existing profiles keep their exact v1/v2/v3 representation while
        // the keyboard is shown. Only an explicit hide needs the new format.
        if self.keyboard == KeyboardVisibility::Hidden {
            return [
                KEYBOARD_MAGIC.as_slice(),
                &[
                    self.text_scale.percent(),
                    u8::from(self.navigation == Navigation::Compact),
                    self.motion as u8,
                    1,
                ],
            ]
            .concat();
        }
        // System motion keeps the exact existing v1/v2 representation. Only
        // an explicit Reduced save needs v3; no observed OS value is stored.
        if self.motion == MotionPreference::Reduced {
            return [
                MOTION_MAGIC.as_slice(),
                &[
                    self.text_scale.percent(),
                    u8::from(self.navigation == Navigation::Compact),
                    self.motion as u8,
                ],
            ]
            .concat();
        }
        let mut bytes = match self.navigation {
            Navigation::Labelled => MAGIC.to_vec(),
            Navigation::Compact => NAVIGATION_MAGIC.to_vec(),
        };
        bytes.push(self.text_scale.percent());
        if self.navigation == Navigation::Compact {
            bytes.push(1);
        }
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        let (choice, motion, keyboard) = match bytes {
            [header @ .., _] if bytes.len() == 9 && header == MAGIC => {
                (0, MotionPreference::System, 0)
            }
            [header @ .., _, choice] if bytes.len() == 10 && header == NAVIGATION_MAGIC => {
                (*choice, MotionPreference::System, 0)
            }
            [header @ .., _, choice, motion] if bytes.len() == 11 && header == MOTION_MAGIC => {
                (*choice, MotionPreference::from_byte(*motion).ok_or(BAD)?, 0)
            }
            [header @ .., _, choice, motion, keyboard]
                if bytes.len() == 12 && header == KEYBOARD_MAGIC =>
            {
                (
                    *choice,
                    MotionPreference::from_byte(*motion).ok_or(BAD)?,
                    *keyboard,
                )
            }
            _ => return Err(BAD),
        };
        let navigation = match choice {
            0 => Navigation::Labelled,
            1 => Navigation::Compact,
            _ => return Err(BAD),
        };
        let keyboard = match keyboard {
            0 => KeyboardVisibility::Shown,
            1 => KeyboardVisibility::Hidden,
            _ => return Err(BAD),
        };
        Ok(Self {
            text_scale: TextScale::from_percent(bytes[8]).ok_or(BAD)?,
            navigation,
            motion,
            keyboard,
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
    Navigation(Navigation),
    Keyboard(KeyboardVisibility),
    Motion(MotionPreference),
    Reset,
    Cancel,
    Save,
}
impl Action {
    pub const ALL: [Self; 12] = [
        Self::Scale(TextScale::Normal),
        Self::Scale(TextScale::Large),
        Self::Scale(TextScale::Larger),
        Self::Navigation(Navigation::Labelled),
        Self::Navigation(Navigation::Compact),
        Self::Keyboard(KeyboardVisibility::Shown),
        Self::Keyboard(KeyboardVisibility::Hidden),
        Self::Motion(MotionPreference::System),
        Self::Motion(MotionPreference::Reduced),
        Self::Reset,
        Self::Cancel,
        Self::Save,
    ];
    pub const fn id(self) -> &'static str {
        match self {
            Self::Scale(TextScale::Normal) => "appearance.scale.100",
            Self::Scale(TextScale::Large) => "appearance.scale.110",
            Self::Scale(TextScale::Larger) => "appearance.scale.125",
            Self::Navigation(Navigation::Labelled) => "appearance.navigation.labelled",
            Self::Navigation(Navigation::Compact) => "appearance.navigation.compact",
            Self::Keyboard(KeyboardVisibility::Shown) => "appearance.keyboard.shown",
            Self::Keyboard(KeyboardVisibility::Hidden) => "appearance.keyboard.hidden",
            Self::Motion(MotionPreference::System) => "appearance.motion.system",
            Self::Motion(MotionPreference::Reduced) => "appearance.motion.reduced",
            Self::Reset => "appearance.reset",
            Self::Cancel => "appearance.cancel",
            Self::Save => "appearance.save",
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Scale(scale) => scale.label(),
            Self::Navigation(navigation) => navigation.label(),
            Self::Keyboard(keyboard) => keyboard.label(),
            Self::Motion(motion) => motion.label(),
            Self::Reset => "По умолчанию",
            Self::Cancel => "Отмена",
            Self::Save => "Сохранить",
        }
    }
    pub const fn group(self) -> Option<&'static str> {
        match self {
            Self::Scale(_) => Some("appearance.scales"),
            Self::Navigation(_) => Some("appearance.navigation"),
            Self::Keyboard(_) => Some("appearance.keyboard"),
            Self::Motion(_) => Some("appearance.motion"),
            _ => None,
        }
    }
    pub fn selected(self, settings: Settings) -> Option<bool> {
        match self {
            Self::Scale(scale) => Some(scale == settings.text_scale),
            Self::Navigation(navigation) => Some(navigation == settings.navigation),
            Self::Keyboard(keyboard) => Some(keyboard == settings.keyboard),
            Self::Motion(motion) => Some(motion == settings.motion),
            _ => None,
        }
    }
    pub fn adjacent(self, backwards: bool) -> Option<Self> {
        match self {
            Self::Scale(current) => {
                let i = TextScale::ALL.iter().position(|&scale| scale == current)?;
                Some(Self::Scale(
                    TextScale::ALL[(i + if backwards { 2 } else { 1 }) % 3],
                ))
            }
            Self::Navigation(current) => {
                let i = Navigation::ALL.iter().position(|&value| value == current)?;
                Some(Self::Navigation(
                    Navigation::ALL[(i + 1) % Navigation::ALL.len()],
                ))
            }
            Self::Keyboard(current) => {
                let i = KeyboardVisibility::ALL
                    .iter()
                    .position(|&value| value == current)?;
                Some(Self::Keyboard(
                    KeyboardVisibility::ALL[(i + 1) % KeyboardVisibility::ALL.len()],
                ))
            }
            Self::Motion(current) => {
                let i = MotionPreference::ALL
                    .iter()
                    .position(|&value| value == current)?;
                Some(Self::Motion(
                    MotionPreference::ALL[(i + 1) % MotionPreference::ALL.len()],
                ))
            }
            _ => None,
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
            Action::Navigation(navigation) => panel.editor.set_navigation(navigation),
            Action::Keyboard(keyboard) => panel.editor.set_keyboard(keyboard),
            Action::Motion(motion) => panel.editor.set_motion(motion),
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
    pub fn advance(&mut self, backwards: bool) {
        if let Some(panel) = &mut self.panel {
            let index = Action::ALL
                .iter()
                .position(|&a| a == panel.focus)
                .unwrap_or(0);
            let count = Action::ALL.len();
            panel.focus = Action::ALL[(index + if backwards { count - 1 } else { 1 }) % count];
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
    pub fn set_navigation(&mut self, value: Navigation) {
        self.draft.navigation = value;
    }
    pub fn set_motion(&mut self, value: MotionPreference) {
        self.draft.motion = value;
    }
    pub fn set_keyboard(&mut self, value: KeyboardVisibility) {
        self.draft.keyboard = value;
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
