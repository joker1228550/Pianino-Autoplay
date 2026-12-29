//! Explicit application text scale. The OS high-contrast preference is never
//! stored here. Reading and cancelling do not create a profile or settings file.
use crate::desktop_settings::disk::{self, Errors};
use pianino_neon::appearance::TextScale;
use std::{
    fs,
    path::{Path, PathBuf},
};

mod motion;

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

pub fn location() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    root.is_absolute()
        .then(|| root.join("PianinoStudio/NeonPreview").join(NAME))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Scale(TextScale),
    Reset,
    Cancel,
    Save,
    Motion,
}
impl Action {
    pub const ALL: [Self; 7] = [
        Self::Scale(TextScale::Normal),
        Self::Scale(TextScale::Large),
        Self::Scale(TextScale::Larger),
        Self::Reset,
        Self::Cancel,
        Self::Save,
        Self::Motion,
    ];
    pub const fn id(self) -> &'static str {
        match self {
            Self::Scale(TextScale::Normal) => "appearance.scale.100",
            Self::Scale(TextScale::Large) => "appearance.scale.110",
            Self::Scale(TextScale::Larger) => "appearance.scale.125",
            Self::Reset => "appearance.reset",
            Self::Cancel => "appearance.cancel",
            Self::Save => "appearance.save",
            Self::Motion => "appearance.motion",
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Scale(scale) => scale.label(),
            Self::Reset => "По умолчанию",
            Self::Cancel => "Отмена",
            Self::Save => "Сохранить",
            Self::Motion => "Меньше движения",
        }
    }
}

pub struct Panel {
    pub editor: Editor,
    pub focus: Action,
    pub notice: String,
    pub revision: u64,
    motion: Result<motion::Snapshot, &'static str>,
}
impl Panel {
    pub fn motion_label(&self) -> &'static str {
        match &self.motion {
            Ok(s) if s.reduced => "Меньше движения: вкл.",
            Ok(_) => "Меньше движения: выкл.",
            Err(_) => "Движение: недоступно",
        }
    }
    pub fn motion_reduced(&self) -> bool {
        self.motion.as_ref().map_or(true, |s| s.reduced)
    }
}

/// A draft changes the sample only. The live layout changes after an explicit
/// successful save, and every ordinary restart reads the same validated file.
pub struct State {
    pub applied: Settings,
    pub reduced_motion: bool,
    pub panel: Option<Panel>,
    revision: u64,
}
impl State {
    pub fn new() -> Self {
        let applied = location()
            .and_then(|path| Store::new(path).load().ok())
            .map(|snapshot| snapshot.settings)
            .unwrap_or_default();
        let reduced_motion = motion::location()
            .and_then(|path| motion::Snapshot::load(path).ok())
            .map_or(true, |s| s.reduced);
        apply_motion(reduced_motion);
        Self {
            applied,
            reduced_motion,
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
            motion: motion::location()
                .ok_or(IO)
                .and_then(motion::Snapshot::load),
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
            Action::Reset => panel.editor.reset(),
            Action::Cancel => self.panel = None,
            Action::Motion => {
                let current = panel.motion.as_ref().map_err(|&error| error)?;
                let saved = current.toggle(&motion::location().ok_or(IO)?)?;
                self.reduced_motion = saved.reduced;
                apply_motion(self.reduced_motion);
                panel.motion = Ok(saved);
                panel.notice =
                    "Движение сохранено сразу. Отмена относится только к масштабу.".into();
            }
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
            let len = Action::ALL.len();
            panel.focus = Action::ALL[(index + if backwards { len - 1 } else { 1 }) % len];
        }
    }
}
fn apply_motion(reduced: bool) {
    #[cfg(windows)]
    pianino_neon::appearance::system::set_application_reduced_motion(reduced);
    #[cfg(not(windows))]
    let _ = reduced;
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
