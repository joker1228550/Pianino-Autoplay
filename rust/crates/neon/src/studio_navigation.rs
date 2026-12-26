//! Approved R2 navigation. Pure geometry is shared by painting, pointer
//! targets and UI Automation; selecting an action never implies playback.
use crate::appearance::reflow::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Studio,
    Learning,
    MidiCatalog,
    NotesCatalog,
    Import,
    Recognition,
    Settings,
    Help,
}
impl Section {
    pub const ALL: [Self; 8] = [
        Self::Studio,
        Self::Learning,
        Self::MidiCatalog,
        Self::NotesCatalog,
        Self::Import,
        Self::Recognition,
        Self::Settings,
        Self::Help,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Studio => "Студия",
            Self::Learning => "Обучение",
            Self::MidiCatalog => "Каталог MIDI",
            Self::NotesCatalog => "Каталог нот",
            Self::Import => "Импорт",
            Self::Recognition => "Аудио → MIDI",
            Self::Settings => "Настройки",
            Self::Help => "Помощь",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Learning => "learning",
            Self::MidiCatalog => "midi-catalog",
            Self::NotesCatalog => "notes-catalog",
            Self::Import => "import",
            Self::Recognition => "recognition",
            Self::Settings => "settings",
            Self::Help => "help",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Automatic,
    Assist,
    Manual,
}

/// Approved I01 destinations. Library operations keep the open Studio take;
/// replacement routes retain the existing document transaction and guards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportAction {
    OpenFile,
    New,
    AddFiles,
    AddFolder,
    Archive,
    MidiSettings,
    Catalog,
    Recognition,
    Legacy,
    SaveCurrent,
    Back,
}

impl ImportAction {
    pub const ALL: [Self; 11] = [
        Self::OpenFile,
        Self::New,
        Self::AddFiles,
        Self::AddFolder,
        Self::Archive,
        Self::MidiSettings,
        Self::Catalog,
        Self::Recognition,
        Self::Legacy,
        Self::SaveCurrent,
        Self::Back,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::OpenFile => "import.open-file",
            Self::New => "import.new",
            Self::AddFiles => "import.add-files",
            Self::AddFolder => "import.add-folder",
            Self::Archive => "import.archive",
            Self::MidiSettings => "import.midi-settings",
            Self::Catalog => "import.catalog",
            Self::Recognition => "import.recognition",
            Self::Legacy => "import.legacy",
            Self::SaveCurrent => "import.save-current",
            Self::Back => "import.back",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenFile => "Открыть файл…",
            Self::New => "Новая партия",
            Self::AddFiles => "Добавить файлы…",
            Self::AddFolder => "Добавить папку…",
            Self::Archive => "Библиотека через ZIP",
            Self::MidiSettings => "Следующий импорт MIDI",
            Self::Catalog => "Из каталога MIDI / нот",
            Self::Recognition => "Из аудиозаписи",
            Self::Legacy => "Из прежней программы…",
            Self::SaveCurrent => "Сохранить текущие правки",
            Self::Back => "Назад в Студию",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::OpenFile => "Одна композиция в Студии",
            Self::New => "Отдельный текстовый черновик",
            Self::AddFiles => "Группа файлов в «Мою музыку»",
            Self::AddFolder => "Проверить и добавить папку",
            Self::Archive => "План, импорт, отчёт и повтор",
            Self::MidiSettings => "Октава для следующего открытия",
            Self::Catalog => "Выбрать MIDI или текст нот",
            Self::Recognition => "Задача аудио → MIDI",
            Self::Legacy => "Проверить независимую копию",
            Self::SaveCurrent => "Открыть ноты и сохранение",
            Self::Back => "Оставить текущую работу",
        }
    }
}

/// Read-only admission shared by pointer, keyboard and accessibility routes.
/// Entering I01 does not imply replacing a document or leaving Assist.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImportState {
    pub has_document: bool,
    pub dirty: bool,
    pub assist: bool,
    pub source_ready: bool,
    pub pending: bool,
}

impl ImportState {
    pub fn unavailable(self, action: ImportAction) -> Option<&'static str> {
        use ImportAction::*;
        if action == Back {
            return None;
        }
        if self.pending {
            return Some("Дождитесь подготовки текущей партии.");
        }
        if matches!(
            action,
            OpenFile | New | AddFiles | AddFolder | Archive | Catalog
        ) {
            if self.assist {
                return Some(
                    "Текущая партия Assist сохранена. Вернитесь к автоматическому режиму перед выбором другого источника.",
                );
            }
            if !self.source_ready {
                return Some("Остановите исполнение и закройте текущую подготовку партии.");
            }
        }
        if matches!(action, OpenFile | New) && self.dirty {
            return Some(
                "Есть несохранённые правки. Откройте «Сохранить текущие правки» перед сменой композиции.",
            );
        }
        if action == SaveCurrent && (!self.has_document || !self.dirty || !self.source_ready) {
            return Some("Сохранение доступно для изменённой текущей партии.");
        }
        None
    }
}
impl Mode {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Assist, Self::Manual];
    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Автоматически",
            Self::Assist => "Полуавтоматически",
            Self::Manual => "Вручную",
        }
    }
}

/// Addresses in the approved Settings section. Opening an address selects
/// an existing editor; it never applies its draft or starts an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Sound,
    Shortcuts,
    Appearance,
    Execution,
    Data,
    Updates,
    Notifications,
    Preparation,
    MidiImport,
    KeyboardTiming,
    Playback,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Execution,
}

impl SettingsPage {
    pub const fn actions(self) -> &'static [Setting] {
        match self {
            Self::General => &[
                Setting::Sound,
                Setting::Shortcuts,
                Setting::Appearance,
                Setting::Execution,
                Setting::Data,
                Setting::Updates,
                Setting::Notifications,
            ],
            Self::Execution => &[
                Setting::Preparation,
                Setting::MidiImport,
                Setting::KeyboardTiming,
                Setting::Playback,
                Setting::Back,
            ],
        }
    }
    pub fn contains(self, setting: Setting) -> bool {
        self.actions().contains(&setting)
    }
}

impl Setting {
    pub fn id(self) -> &'static str {
        match self {
            Self::Sound => "settings.sound",
            Self::Shortcuts => "settings.shortcuts",
            Self::Appearance => "settings.appearance",
            Self::Execution => "settings.execution",
            Self::Data => "settings.data",
            Self::Updates => "settings.updates",
            Self::Notifications => "settings.notifications",
            Self::Preparation => "settings.preparation",
            Self::MidiImport => "settings.midi-import",
            Self::KeyboardTiming => "settings.keyboard-timing",
            Self::Playback => "settings.playback",
            Self::Back => "settings.back",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Sound => "Звук и MIDI-выход",
            Self::Shortcuts => "Клавиши и команды",
            Self::Appearance => "Внешний вид",
            Self::Execution => "Исполнение",
            Self::Data => "Библиотека и данные",
            Self::Updates => "Обновления",
            Self::Notifications => "Уведомления",
            Self::Preparation => "Подготовка к игре",
            Self::MidiImport => "Импорт MIDI",
            Self::KeyboardTiming => "Тайминги клавиш",
            Self::Playback => "Повтор прослушивания",
            Self::Back => "К разделам настроек",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Sound => "Звучание, устройства и громкость",
            Self::Shortcuts => "Назначения, профили и поиск",
            Self::Appearance => "Масштаб текста и доступность",
            Self::Execution => "Подготовка, импорт и интервалы",
            Self::Data => "Профиль, объём и обслуживание",
            Self::Updates => "Режим проверки и пакет версии",
            Self::Notifications => "Показ, история и тихий режим",
            Self::Preparation => "Ввод и допустимое замедление",
            Self::MidiImport => "Автооктава и ручной перенос",
            Self::KeyboardTiming => "Нажатие, Shift, группа и пауза",
            Self::Playback => "Повтор композиции или фрагмента",
            Self::Back => "Вернуться без изменения значений",
        }
    }
}

/// A section page owns new note/transport input, but releases still belong
/// to whichever physical key accepted the original down edge in Studio.
pub fn owns_workspace_input(message: u32) -> bool {
    matches!(message, 0x100 | 0x102..=0x104 | 0x106 | 0x107 | 0x200..=0x20e)
}

/// The visible owner of workspace navigation keys. A focused mode button
/// does not replace the manual player's Escape/return action, while an open
/// compact drawer takes precedence over the page beneath it.
#[derive(Clone, Copy, Debug, Default)]
pub struct WorkspaceKeys {
    pub drawer: bool,
    pub learning: bool,
    pub focused: bool,
    pub hub: bool,
    pub manual: bool,
}

impl WorkspaceKeys {
    pub fn navigation(self, key: usize) -> bool {
        matches!(key, 9 | 13 | 27 | 32)
            && (self.drawer
                || (!self.hub && (self.learning || self.focused) && !(self.manual && key == 27)))
    }

    pub fn blocks_content(self, message: u32) -> bool {
        self.drawer && owns_workspace_input(message)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Section(Section),
    Mode(Mode),
    Setting(Setting),
    Import(ImportAction),
    Computer,
    Game,
    LearningAssist,
    Assess,
    Review,
    Fragment,
    Calibration,
}
impl Action {
    pub fn id(self) -> String {
        match self {
            Self::Section(s) => format!("navigation.{}", s.id()),
            Self::Setting(s) => s.id().into(),
            Self::Import(action) => action.id().into(),
            Self::Mode(Mode::Automatic) => "studio.mode.automatic".into(),
            Self::Mode(Mode::Assist) => "studio.mode.assist".into(),
            Self::Mode(Mode::Manual) => "studio.mode.manual".into(),
            Self::Computer => "studio.destination.computer".into(),
            Self::Game => "studio.destination.game".into(),
            Self::LearningAssist => "learning.assist".into(),
            Self::Assess => "learning.assess".into(),
            Self::Review => "learning.review".into(),
            Self::Fragment => "learning.fragment".into(),
            Self::Calibration => "learning.calibration".into(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Section(s) => s.label(),
            Self::Mode(m) => m.label(),
            Self::Setting(s) => s.label(),
            Self::Import(action) => action.label(),
            Self::Computer => "На ПК",
            Self::Game => "В игре…",
            Self::LearningAssist => "Начать обучение с помощью",
            Self::Assess => "Оценить уровень",
            Self::Review => "Разбор игры",
            Self::Fragment => "Учить фрагмент",
            Self::Calibration => "Калибровка ритма",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub width: i32,
    pub height: i32,
    pub rail: i32,
}
impl Geometry {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            rail: if width < 1100 { 138 } else { 170 },
        }
    }
    /// Content coordinates after the workspace has already reserved its rail.
    pub fn embedded(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            rail: 0,
        }
    }
    pub fn left(self) -> i32 {
        self.rail + 18
    }
    pub fn sections(self) -> [(Action, Rect); 8] {
        let gap = if self.height < 600 { 40 } else { 46 };
        std::array::from_fn(|i| {
            let y = match i {
                6 => self.height - 104,
                7 => self.height - 57,
                _ => 78 + i as i32 * gap + if i >= 2 { 16 } else { 0 },
            };
            (
                Action::Section(Section::ALL[i]),
                Rect::new(10, y, self.rail - 18, 34),
            )
        })
    }
    pub fn modes(self) -> [(Action, Rect); 5] {
        let left = self.left() + 16;
        let top = if self.height < 680 { 132 } else { 153 };
        let available = self.width - left - 36 - 158;
        let widths = [
            available * 34 / 100,
            available * 42 / 100,
            available - available * 34 / 100 - available * 42 / 100 - 12,
        ];
        let x1 = left + widths[0] + 6;
        let x2 = x1 + widths[1] + 6;
        [
            (
                Action::Mode(Mode::Automatic),
                Rect::new(left, top, widths[0], 32),
            ),
            (
                Action::Mode(Mode::Assist),
                Rect::new(x1, top, widths[1], 32),
            ),
            (
                Action::Mode(Mode::Manual),
                Rect::new(x2, top, widths[2], 32),
            ),
            (Action::Computer, Rect::new(self.width - 184, top, 62, 32)),
            (Action::Game, Rect::new(self.width - 116, top, 80, 32)),
        ]
    }
    pub fn learning(self) -> [(Action, Rect); 5] {
        let left = self.left() + 26;
        let width = self.width - left - 38;
        let compact = self.height < 600;
        let top = if compact { 252 } else { 285 };
        // Five real actions share the existing overview. Short windows keep
        // each full label; taller windows retain the explanatory second line.
        let step = ((self.height - top - 52) / 5).min(if compact { 54 } else { 80 });
        let height = (step - if compact { 6 } else { 24 }).min(if compact { 44 } else { 52 });
        let actions = [
            Action::LearningAssist,
            Action::Assess,
            Action::Fragment,
            Action::Review,
            Action::Calibration,
        ];
        std::array::from_fn(|i| {
            (
                actions[i],
                Rect::new(left, top + i as i32 * step, width, height),
            )
        })
    }
    pub fn learning_profile(self) -> Rect {
        Rect::new(
            self.left() + 26,
            151,
            self.width - self.left() - 64,
            if self.height < 600 { 90 } else { 116 },
        )
    }
    pub fn learning_status(self) -> Rect {
        let left = self.left() + 26;
        Rect::new(left, self.height - 36, self.width - left - 38, 24)
    }
    pub fn settings(self, page: SettingsPage) -> Vec<(Action, Rect)> {
        let left = self.left() + 26;
        let width = (self.width - left - 38 - 14) / 2;
        let compact = self.height < 600;
        let step = if compact { 73 } else { 88 };
        let height = if compact { 60 } else { 72 };
        page.actions()
            .iter()
            .enumerate()
            .map(|(i, &setting)| {
                (
                    Action::Setting(setting),
                    Rect::new(
                        left + (i % 2) as i32 * (width + 14),
                        154 + (i / 2) as i32 * step,
                        width,
                        height,
                    ),
                )
            })
            .collect()
    }
    pub fn settings_status(self) -> Rect {
        let left = self.left() + 26;
        Rect::new(left, self.height - 43, self.width - left - 38, 24)
    }

    pub fn imports(self) -> [(Action, Rect); 11] {
        let left = self.left() + 26;
        let width = (self.width - left - 38 - 14) / 2;
        let compact = self.height < 680;
        std::array::from_fn(|i| {
            let rect = if i < 9 {
                Rect::new(
                    left + (i % 2) as i32 * (width + 14),
                    154 + (i / 2) as i32 * if compact { 58 } else { 76 },
                    width,
                    if compact { 52 } else { 66 },
                )
            } else {
                Rect::new(
                    left + (i - 9) as i32 * (width + 14),
                    self.height - 60,
                    width,
                    36,
                )
            };
            (Action::Import(ImportAction::ALL[i]), rect)
        })
    }

    pub fn import_status(self) -> Rect {
        let left = self.left() + 26;
        Rect::new(left, 119, self.width - left - 38, 26)
    }
    /// Direct learning entries share the second line of the existing title
    /// area. They do not consume another row of the compact piano roll.
    pub fn main_learning(self) -> [(Action, Rect); 3] {
        let compact = self.width < 1050;
        let widths = if compact {
            [124, 96, 114]
        } else {
            [164, 154, 162]
        };
        let mut x = self.width - 36 - widths.iter().sum::<i32>() - 16;
        let y = if self.height < 680 { 107 } else { 123 };
        let actions = [Action::Assess, Action::Review, Action::Fragment];
        std::array::from_fn(|i| {
            let r = Rect::new(x, y, widths[i], 24);
            x += widths[i] + 8;
            (actions[i], r)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn overlap(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.y + b.height && b.y < a.y + a.height
    }

    #[test]
    fn manual_escape_returns_to_its_take_even_after_focusing_a_mode_button() {
        let selected = WorkspaceKeys {
            focused: true,
            manual: true,
            ..WorkspaceKeys::default()
        };
        assert!(!selected.navigation(27));
        assert!(selected.navigation(9));
        assert!(selected.navigation(13));
        assert!(selected.navigation(32));
        assert!(!selected.blocks_content(0x100));

        let drawer = WorkspaceKeys {
            drawer: true,
            ..selected
        };
        assert!(drawer.navigation(27));
        // Closing the drawer returns Escape to the still-open manual owner;
        // its parked automatic/Assist take is not restored by drawer close.
        assert!(
            !WorkspaceKeys {
                drawer: false,
                ..drawer
            }
            .navigation(27)
        );
    }

    #[test]
    fn compact_drawer_owns_navigation_above_settings_and_import() {
        for focused in [false, true] {
            let hub = WorkspaceKeys {
                focused,
                hub: true,
                ..WorkspaceKeys::default()
            };
            for key in [9, 13, 27, 32] {
                assert!(!hub.navigation(key));
                assert!(
                    WorkspaceKeys {
                        drawer: true,
                        ..hub
                    }
                    .navigation(key)
                );
            }
        }
    }

    #[test]
    fn compact_drawer_blocks_new_attacks_but_preserves_original_key_releases() {
        let drawer = WorkspaceKeys {
            drawer: true,
            ..WorkspaceKeys::default()
        };
        for message in [0x100, 0x102, 0x104, 0x106, 0x201, 0x203, 0x20a] {
            assert!(drawer.blocks_content(message));
        }
        for message in [0x101, 0x105, 0x10, 0x113] {
            assert!(!drawer.blocks_content(message));
        }
        assert!(!drawer.navigation(0x41));
    }

    #[test]
    fn approved_sizes_keep_all_navigation_and_mode_targets_visible_and_disjoint() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 768),
            (1366, 768),
            (1920, 1080),
        ] {
            let g = Geometry::new(width, height);
            let controls: Vec<_> = g
                .sections()
                .into_iter()
                .chain(g.modes())
                .chain(g.main_learning())
                .collect();
            for (i, (_, r)) in controls.iter().enumerate() {
                assert!(r.x >= 0 && r.y >= 64 && r.right() <= width && r.y + r.height <= height);
                assert!(r.width >= 55 && r.height >= 24);
                for (_, next) in &controls[i + 1..] {
                    assert!(!overlap(*r, *next));
                }
            }
            for (_, rect) in g.learning() {
                assert!(rect.x > g.rail && rect.right() < width && rect.y + rect.height < height);
                assert!(rect.y > g.learning_profile().bottom());
            }
        }
    }
    #[test]
    fn every_visible_address_has_a_distinct_stable_action() {
        let g = Geometry::new(880, 520);
        let items: Vec<_> = g
            .sections()
            .into_iter()
            .chain(g.modes())
            .chain(g.learning())
            .collect();
        let ids: std::collections::BTreeSet<_> = items.iter().map(|(a, _)| a.id()).collect();
        assert_eq!(ids.len(), items.len());
        assert_eq!(Section::ALL[1], Section::Learning);
        assert_eq!(g.modes()[1].0, Action::Mode(Mode::Assist));
    }

    #[test]
    fn learning_assist_and_existing_actions_fit_each_scale_without_hidden_targets() {
        use crate::appearance::{TextScale, reflow::font};
        for (width, height) in [
            (850, 500),
            (880, 520),
            (880, 599),
            (880, 600),
            (1366, 620),
            (1366, 768),
            (1920, 1080),
        ] {
            let geometry = Geometry::new(width, height);
            let controls = geometry.learning();
            assert_eq!(controls[0].0, Action::LearningAssist);
            assert_eq!(controls[0].0.id(), "learning.assist");
            assert!(controls.iter().any(|(action, _)| *action == Action::Assess));
            for scale in TextScale::ALL {
                let label = font(scale, if width < 1050 { 12 } else { 14 });
                for (index, (_, rect)) in controls.iter().enumerate() {
                    assert!(rect.width >= 600 && rect.height >= label + 8);
                    assert!(rect.x > geometry.rail && rect.right() < width);
                    assert!(rect.y > geometry.learning_profile().bottom());
                    let last_text_pixel = if height < 600 {
                        rect.bottom()
                    } else {
                        rect.bottom() + 13 + (font(scale, 12) + 1) / 2
                    };
                    assert!(last_text_pixel < geometry.learning_status().y);
                    let focus = Rect::new(rect.x - 2, rect.y - 2, rect.width + 4, rect.height + 4);
                    assert!(!overlap(focus, geometry.learning_profile()));
                    assert!(!overlap(focus, geometry.learning_status()));
                    for (_, other) in &controls[index + 1..] {
                        let next =
                            Rect::new(other.x - 2, other.y - 2, other.width + 4, other.height + 4);
                        assert!(!overlap(focus, next));
                    }
                }
            }
        }
    }

    #[test]
    fn settings_categories_and_execution_fit_without_hidden_targets_or_status_overlap() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 768),
            (1366, 768),
            (1920, 1080),
        ] {
            let geometry = Geometry::new(width, height);
            for page in [SettingsPage::General, SettingsPage::Execution] {
                let items = geometry.settings(page);
                assert_eq!(items.len(), page.actions().len());
                for (index, &(action, rect)) in items.iter().enumerate() {
                    let Action::Setting(setting) = action else {
                        panic!("Settings contains a non-settings target");
                    };
                    assert!(page.contains(setting));
                    assert!(rect.x > geometry.rail && rect.right() < width);
                    assert!(rect.y >= 154 && rect.bottom() < geometry.settings_status().y);
                    assert!(rect.width >= 300 && rect.height >= 60);
                    assert!(!overlap(rect, geometry.settings_status()));
                    for &(_, other) in &items[index + 1..] {
                        assert!(!overlap(rect, other));
                    }
                    for (_, rail) in geometry.sections() {
                        assert!(!overlap(rect, rail));
                    }
                }
            }
        }
    }

    #[test]
    fn embedded_hubs_share_one_workspace_offset_and_keep_body_targets_disjoint() {
        for (window_width, height, rail) in [
            (880, 520, 0),
            (1024, 768, 0),
            (1366, 768, 184),
            (1920, 1080, 184),
        ] {
            let g = Geometry::embedded(window_width - rail, height);
            for controls in [
                g.settings(SettingsPage::General),
                g.settings(SettingsPage::Execution),
                g.imports().to_vec(),
            ] {
                for (i, (_, rect)) in controls.iter().enumerate() {
                    assert!(rect.x >= 36 && rect.right() + rail <= window_width - 36);
                    assert!(rect.y >= 154 && rect.bottom() <= height - 24);
                    for (_, other) in &controls[i + 1..] {
                        assert!(!overlap(*rect, *other));
                    }
                }
            }
        }
    }

    #[test]
    fn settings_addresses_keep_category_and_execution_actions_separate() {
        let general = SettingsPage::General;
        let execution = SettingsPage::Execution;
        assert_eq!(general.actions().len(), 7);
        assert_eq!(execution.actions().len(), 5);
        assert!(general.contains(Setting::Execution));
        assert!(!general.contains(Setting::Preparation));
        assert!(!execution.contains(Setting::Sound));
        assert!(execution.contains(Setting::Back));
        let ids = general
            .actions()
            .iter()
            .chain(execution.actions())
            .map(|&setting| Action::Setting(setting).id())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            ids.len(),
            general.actions().len() + execution.actions().len()
        );
    }

    #[test]
    fn import_dirty_source_keeps_library_operations_and_requires_explicit_save() {
        let source = ImportState {
            has_document: true,
            dirty: true,
            source_ready: true,
            ..ImportState::default()
        };
        for replacement in [ImportAction::OpenFile, ImportAction::New] {
            assert!(
                source
                    .unavailable(replacement)
                    .unwrap()
                    .contains("Сохранить")
            );
        }
        for preserved in [
            ImportAction::AddFiles,
            ImportAction::AddFolder,
            ImportAction::Archive,
            ImportAction::MidiSettings,
            ImportAction::SaveCurrent,
            ImportAction::Back,
        ] {
            assert_eq!(source.unavailable(preserved), None);
        }
        let saved = ImportState {
            dirty: false,
            ..source
        };
        assert_eq!(saved.unavailable(ImportAction::OpenFile), None);
        assert_eq!(saved.unavailable(ImportAction::New), None);
        assert!(saved.unavailable(ImportAction::SaveCurrent).is_some());
        // A successful save is the only state change here. The import route
        // must not silently remove a dirty flag to enable replacement.
        assert!(source.dirty);
    }

    #[test]
    fn import_prepared_assist_keeps_nonreplacing_routes_available() {
        let source = ImportState {
            has_document: true,
            assist: true,
            source_ready: true,
            ..ImportState::default()
        };
        for action in [
            ImportAction::OpenFile,
            ImportAction::New,
            ImportAction::AddFiles,
            ImportAction::AddFolder,
            ImportAction::Archive,
            ImportAction::Catalog,
        ] {
            assert!(source.unavailable(action).unwrap().contains("Assist"));
        }
        for action in [
            ImportAction::MidiSettings,
            ImportAction::Recognition,
            ImportAction::Legacy,
            ImportAction::Back,
        ] {
            assert_eq!(source.unavailable(action), None);
        }
        let pending = ImportState {
            pending: true,
            ..source
        };
        assert!(pending.unavailable(ImportAction::Recognition).is_some());
        assert_eq!(pending.unavailable(ImportAction::Back), None);
    }

    #[test]
    fn import_empty_studio_has_actual_create_and_load_routes() {
        let home = ImportState {
            source_ready: true,
            ..ImportState::default()
        };
        for action in ImportAction::ALL {
            assert_eq!(
                home.unavailable(action).is_none(),
                action != ImportAction::SaveCurrent,
                "{}",
                action.id(),
            );
        }
        let blocked = ImportState {
            source_ready: false,
            ..home
        };
        assert!(blocked.unavailable(ImportAction::OpenFile).is_some());
        assert_eq!(blocked.unavailable(ImportAction::MidiSettings), None);
        assert_eq!(blocked.unavailable(ImportAction::Back), None);
    }

    #[test]
    fn import_controls_share_one_nonoverlapping_geometry_and_unique_addresses() {
        for (width, height) in [(880, 520), (1024, 768), (1366, 768), (1920, 1080)] {
            let geometry = Geometry::new(width, height);
            let controls = geometry.imports();
            let ids: std::collections::BTreeSet<_> = controls.iter().map(|(a, _)| a.id()).collect();
            assert_eq!(ids.len(), ImportAction::ALL.len());
            for (index, (action, rect)) in controls.iter().enumerate() {
                assert_eq!(*action, Action::Import(ImportAction::ALL[index]));
                assert!(rect.x > geometry.rail && rect.right() < width);
                assert!(rect.width >= 300 && rect.height >= 36);
                assert!(rect.y >= geometry.import_status().bottom() && rect.bottom() < height);
                for &(_, other) in &controls[index + 1..] {
                    assert!(!overlap(*rect, other));
                }
                for (_, rail) in geometry.sections() {
                    assert!(!overlap(*rect, rail));
                }
            }
        }
    }

    #[test]
    fn section_blocks_new_attacks_but_preserves_original_shifted_release() {
        use crate::keys::{Held, Mapping};
        let mapping = Mapping::Virtual;
        let original = mapping.pitch(2 << 16, true).unwrap();
        let mut held = Held::default();
        assert!(held.edge(original, true, false));
        let mut shifts = 1u8;
        // The section opens while the physical note and Shift are still
        // held. A later attack/repeat must stay blocked, while either normal
        // or system key-up must release the original shifted identity.
        for release in [0x101, 0x105] {
            for (message, key, data) in [
                (0x100, 0x32, 3 << 16),
                (0x100, 0x31, (2 << 16) | (1 << 30)),
                (release, 16, 42 << 16),
                (release, 0x31, 2 << 16),
            ] {
                if owns_workspace_input(message) {
                    continue;
                }
                if key == 16 {
                    shifts = 0;
                }
                if let Some(note) = mapping.held(data, &held) {
                    held.edge(note, false, false);
                }
            }
            assert_eq!(shifts, 0);
            assert!(!held.contains(original));
            assert!(!held.contains(mapping.pitch(3 << 16, true).unwrap()));
            // The next Studio attempt must accept a fresh physical attack.
            assert!(held.edge(original, true, false));
            shifts = 1;
        }
    }
}
