//! Bounded readers for the existing maintenance companion's exact reports.
//! These values grant no filesystem authority. The UI retains the immutable
//! worker root/mode/selection/generation and checks it before parsing a reply.
//! In particular, the legacy result wire has no root or plan digest of its own.
mod manifest;
mod parse;
pub use manifest::{
    CacheFile, CacheManifest, MANIFEST_LIMIT, StorageReviewV2, portable_cache_scope,
};

#[cfg(test)]
mod tests;

pub const REPORT_LIMIT: usize = 8192;
const USAGE_ENTRIES: u64 = 100_000;
const CACHE_ENTRIES: u64 = 4096;
const CACHE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Native,
    LegacyPortable,
}

impl Mode {
    pub const fn argument(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::LegacyPortable => "legacy-app",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Native => "Рабочий профиль Studio",
            Self::LegacyPortable => "Прежняя переносимая установка",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageCategory {
    Music,
    Versions,
    Models,
    Recordings,
    Results,
    Exports,
    Diagnostics,
    Downloads,
    Temporary,
    Cache,
    Settings,
    UnknownProtected,
    OriginalMidi,
    Metadata,
    RecognitionProtected,
    WorkspaceProtected,
    UpdatesProtected,
    BrowserProtected,
    SettingsProtected,
    CatalogCache,
    CoverCache,
    RuntimeProtected,
    CacheProtected,
    OtherProfileProtected,
    ModelsRuntimeProtected,
    StockMusic,
    InstallationProtected,
}

impl StorageCategory {
    pub const ALL: [Self; 27] = [
        Self::Music,
        Self::Versions,
        Self::Models,
        Self::Recordings,
        Self::Results,
        Self::Exports,
        Self::Diagnostics,
        Self::Downloads,
        Self::Temporary,
        Self::Cache,
        Self::Settings,
        Self::UnknownProtected,
        Self::OriginalMidi,
        Self::Metadata,
        Self::RecognitionProtected,
        Self::WorkspaceProtected,
        Self::UpdatesProtected,
        Self::BrowserProtected,
        Self::SettingsProtected,
        Self::CatalogCache,
        Self::CoverCache,
        Self::RuntimeProtected,
        Self::CacheProtected,
        Self::OtherProfileProtected,
        Self::ModelsRuntimeProtected,
        Self::StockMusic,
        Self::InstallationProtected,
    ];

    // Third field: native=1, documented legacy installation=2. Classifying
    // a usage row never makes its files eligible for deletion.
    const fn info(self) -> (&'static str, &'static str, u8) {
        match self {
            Self::Music => ("music", "Композиции", 3),
            Self::Versions => ("versions", "Версии композиций", 3),
            Self::Models => ("models", "Модели", 1),
            Self::Recordings => ("recordings", "Записи", 3),
            Self::Results => ("results", "Результаты", 3),
            Self::Exports => ("exports", "Экспортированные файлы", 3),
            Self::Diagnostics => ("diagnostics", "Диагностика и журналы", 3),
            Self::Downloads => ("downloads", "Загрузки", 3),
            Self::Temporary => ("temporary", "Временные файлы", 3),
            Self::Cache => ("cache", "Кэш", 1),
            Self::Settings => ("settings", "Настройки", 1),
            Self::UnknownProtected => ("unknown-protected", "Прочие защищённые файлы", 1),
            Self::OriginalMidi => ("original-midi", "Исходные MIDI", 2),
            Self::Metadata => ("metadata", "Метаданные", 2),
            Self::RecognitionProtected => {
                ("recognition-protected", "Рабочие данные распознавания", 2)
            }
            Self::WorkspaceProtected => ("workspace-protected", "Прочие рабочие данные", 2),
            Self::UpdatesProtected => ("updates-protected", "Данные обновлений", 2),
            Self::BrowserProtected => ("browser-protected", "Данные браузера", 2),
            Self::SettingsProtected => ("settings-protected", "Настройки прежней установки", 2),
            Self::CatalogCache => ("catalog-cache", "Кэш страниц каталога", 2),
            Self::CoverCache => ("cover-cache", "Кэш автоматических обложек", 2),
            Self::RuntimeProtected => ("runtime-protected", "Рабочая среда", 2),
            Self::CacheProtected => ("cache-protected", "Прочий защищённый кэш", 2),
            Self::OtherProfileProtected => ("other-profile-protected", "Данные другого профиля", 2),
            Self::ModelsRuntimeProtected => {
                ("models-runtime-protected", "Модели и рабочие среды", 2)
            }
            Self::StockMusic => ("stock-music", "Комплект композиций", 2),
            Self::InstallationProtected => ("installation-protected", "Файлы установки", 2),
        }
    }

    pub const fn code(self) -> &'static str {
        self.info().0
    }
    pub const fn label(self) -> &'static str {
        self.info().1
    }

    fn accepts(self, mode: Mode) -> bool {
        self.info().2
            & match mode {
                Mode::Native => 1,
                Mode::LegacyPortable => 2,
            }
            != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheCategory {
    Pages,
    Covers,
}

impl CacheCategory {
    pub const ALL: [Self; 2] = [Self::Pages, Self::Covers];
    pub const fn code(self) -> &'static str {
        match self {
            Self::Pages => "pages",
            Self::Covers => "covers",
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pages => "Страницы каталога",
            Self::Covers => "Автоматические обложки",
        }
    }
    const fn file_limit(self) -> u64 {
        match self {
            Self::Pages => 1024 * 1024,
            Self::Covers => 2 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Pages,
    Covers,
    PagesAndCovers,
}

impl Selection {
    pub const fn argument(self) -> &'static str {
        match self {
            Self::Pages => "pages",
            Self::Covers => "covers",
            Self::PagesAndCovers => "pages,covers",
        }
    }
    pub const fn categories(self) -> &'static [CacheCategory] {
        match self {
            Self::Pages => &[CacheCategory::Pages],
            Self::Covers => &[CacheCategory::Covers],
            Self::PagesAndCovers => &CacheCategory::ALL,
        }
    }
    pub fn contains(self, category: CacheCategory) -> bool {
        self.categories().contains(&category)
    }
}

/// Logical file sizes. These are not measured allocated bytes or a claim
/// about the change in free space on a concurrently used volume.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub files: u64,
    pub logical_bytes: u64,
}

impl Counts {
    pub const ZERO: Self = Self {
        files: 0,
        logical_bytes: 0,
    };

    fn add(self, next: Self) -> Result<Self, ReportError> {
        Ok(Self {
            files: self
                .files
                .checked_add(next.files)
                .ok_or(ReportError::Inconsistent)?,
            logical_bytes: self
                .logical_bytes
                .checked_add(next.logical_bytes)
                .ok_or(ReportError::Inconsistent)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Digest([u8; 32]);

impl Digest {
    pub fn parse(value: &str) -> Result<Self, ReportError> {
        parse::digest(value)
    }

    pub fn hex(self) -> String {
        use std::fmt::Write;
        let mut text = String::with_capacity(64);
        for value in self.0 {
            write!(text, "{value:02x}").unwrap();
        }
        text
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageUsage {
    pub category: StorageCategory,
    pub counts: Counts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    pub mode: Mode,
    pub categories: Vec<StorageUsage>,
    pub total: Counts,
    pub skipped_links: u64,
    pub skipped_unavailable: u64,
    pub limited: bool,
    pub complete: bool,
}

impl Usage {
    pub fn parse(mode: Mode, text: &str) -> Result<Self, ReportError> {
        parse::usage(mode, text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheUsage {
    pub category: CacheCategory,
    pub counts: Counts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupPlan {
    pub selection: Selection,
    pub areas: Vec<CacheUsage>,
    pub candidates: Counts,
    pub skipped: u64,
    pub digest: Digest,
}

impl CleanupPlan {
    pub fn parse(selection: Selection, text: &str) -> Result<Self, ReportError> {
        parse::plan(selection, text)
    }
}

/// Read-only usage and a selected cleanup preview from one owned child.
/// Both nested V1 reports retain their original validation. This is not
/// an atomic filesystem snapshot and does not authorize removal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageReview {
    pub usage: Usage,
    pub plan: CleanupPlan,
}

impl StorageReview {
    pub fn parse(selection: Selection, text: &str) -> Result<Self, ReportError> {
        parse::review(selection, text)
    }

    /// Frame two complete legacy reports only after validating both.
    pub fn frame(selection: Selection, usage: &str, plan: &str) -> Result<String, ReportError> {
        let header = format!(
            "PIANINO-STORAGE-REVIEW-1\nusage.bytes={}\nplan.bytes={}\n",
            usage.len(),
            plan.len()
        );
        let total = header
            .len()
            .checked_add(usage.len())
            .and_then(|size| size.checked_add(plan.len()))
            .filter(|&size| size <= REPORT_LIMIT)
            .ok_or(ReportError::TooLarge)?;
        let mut out = String::with_capacity(total);
        out.push_str(&header);
        out.push_str(usage);
        out.push_str(plan);
        Self::parse(selection, &out)?;
        Ok(out)
    }
}

/// A complete preflight and a measured execution receipt, not necessarily
/// successful cleanup. Always inspect cancelled/interrupted/skips/failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Execution {
    pub removed: Counts,
    pub skipped_preflight: u64,
    pub skipped_changed_or_in_use: u64,
    pub failures: u64,
    pub remaining: u64,
    pub cancelled: bool,
    pub interrupted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanupOutcome {
    /// No candidate was touched. The interrupted inventory does not report
    /// current skip or remaining counts and must not acquire invented zeros.
    PreflightCancelled,
    Measured(Execution),
}

impl CleanupOutcome {
    /// The caller must first match its immutable worker context. The legacy
    /// wire binds neither root nor SHA; accounting alone cannot reject every
    /// late reply for a different plan with coincidentally equal totals.
    pub fn parse(plan: &CleanupPlan, text: &str) -> Result<Self, ReportError> {
        parse::outcome(plan, text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportError {
    TooLarge,
    Malformed,
    Unsupported,
    Inconsistent,
}

impl ReportError {
    pub const fn message(self) -> &'static str {
        match self {
            Self::TooLarge => "Отчёт превышает допустимый размер.",
            Self::Malformed => "Ответ модуля неполон или имеет неверный формат.",
            Self::Unsupported => "Ответ модуля содержит неизвестную область или формат.",
            Self::Inconsistent => "Числа отчёта не соответствуют выбранной области или плану.",
        }
    }
}

impl std::fmt::Display for ReportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ReportError {}
