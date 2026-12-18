//! T21 notification policy and the preserving legacy preference adapter.
//! Time and presentation authority come from the UI; this module never
//! creates a window, plays sound, starts work or performs an event action.

mod policy;
mod preferences;

pub use policy::{Center, Entry, Presentation};
pub use preferences::{
    LEGACY_UI_FILE, LEGACY_UI_LIMIT, PreferenceSnapshot, Store, validate_legacy_preferences,
};

pub const HISTORY_LIMIT: usize = 100;
pub const DEDUP_MS: u64 = 15_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Category {
    Errors = 1,
    Updates = 2,
    Warnings = 4,
    LoadSelection = 8,
    Playback = 16,
    CoversMetadata = 32,
    SettingsSaved = 64,
    Results = 128,
}

impl Category {
    pub const ALL: [Self; 8] = [
        Self::Errors,
        Self::Updates,
        Self::Warnings,
        Self::LoadSelection,
        Self::Playback,
        Self::CoversMetadata,
        Self::SettingsSaved,
        Self::Results,
    ];

    pub const fn bit(self) -> u8 {
        self as u8
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Errors => "Ошибки",
            Self::Updates => "Обновления",
            Self::Warnings => "Предупреждения",
            Self::LoadSelection => "Загрузка и выбор",
            Self::Playback => "Игра и пауза",
            Self::CoversMetadata => "Обложки и метаданные",
            Self::SettingsSaved => "Сохранение настроек",
            Self::Results => "Результаты",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Corner {
    #[default]
    TopRight = 0,
    TopLeft = 1,
    BottomRight = 2,
    BottomLeft = 3,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::TopRight,
        Self::TopLeft,
        Self::BottomRight,
        Self::BottomLeft,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::TopRight => "Справа сверху",
            Self::TopLeft => "Слева сверху",
            Self::BottomRight => "Справа снизу",
            Self::BottomLeft => "Слева снизу",
        }
    }

    fn legacy(value: i32) -> Self {
        Self::ALL[value.clamp(0, 3) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub popup_mask: u8,
    pub history_mask: u8,
    pub corner: Corner,
    pub seconds: u8,
    pub sound: bool,
    pub quiet_during_playback: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            popup_mask: 7,
            history_mask: 135,
            corner: Corner::TopRight,
            seconds: 5,
            sound: false,
            quiet_during_playback: true,
        }
    }
}

impl Preferences {
    pub fn normalized(mut self) -> Self {
        self.history_mask |= Category::Updates.bit();
        self.seconds = self.seconds.clamp(2, 15);
        self
    }

    pub fn retains(self, category: Category) -> bool {
        self.history_mask & category.bit() != 0
    }

    pub fn permits_popup(self, category: Category, performing: bool) -> bool {
        self.popup_mask & category.bit() != 0
            && (!self.quiet_during_playback || category == Category::Errors || !performing)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Success,
    Warning,
    Error,
    Progress,
    Update,
}

impl Kind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Info => "Сообщение",
            Self::Success => "Готово",
            Self::Warning => "Внимание",
            Self::Error => "Ошибка",
            Self::Progress => "Выполняется",
            Self::Update => "Обновление",
        }
    }
}

/// A UI intent, not a callback, path, URL or permission to start work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenUpdates,
    OpenSettings,
    OpenLibrary,
    OpenDiagnostics,
    OpenPerformance,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub category: Category,
    pub kind: Kind,
    pub source: String,
    pub message: String,
    /// Optional stable identity supplied by the actual producer. Without
    /// one, the full bounded message identifies repeated ordinary events.
    pub key: Option<String>,
    pub action: Option<Action>,
}

impl Event {
    pub fn new(category: Category, source: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            category,
            kind: match category {
                Category::Errors => Kind::Error,
                Category::Updates => Kind::Update,
                Category::Warnings => Kind::Warning,
                Category::Results => Kind::Success,
                _ => Kind::Info,
            },
            source: source.into(),
            message: message.into(),
            key: None,
            action: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// Monotonic milliseconds from one UI-owned epoch, not wall time.
    pub now_ms: u64,
    pub foreground: bool,
    /// True for an owned session, including its ordinary pause.
    pub performing: bool,
}

#[cfg(test)]
mod tests;
