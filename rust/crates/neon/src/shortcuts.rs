//! All optional shortcuts belong to a view. Mouse and accessibility commands
//! use the same action IDs, without simulating a user's physical keystrokes.
#[cfg(test)]
use crate::notes::writing;
pub use crate::shortcut_bindings::*;
pub const VISIBLE_GROUPS: usize = 10;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub fn location() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    root.is_absolute()
        .then(|| root.join("PianinoStudio/NeonPreview/shortcuts.v1"))
}
const IO: &str = "Проверьте доступ к папке настроек. Назначения не изменены";
fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    match fs::File::open(path) {
        Ok(f) => {
            let mut buf = Vec::new();
            f.take(4097).read_to_end(&mut buf).map_err(|_| IO)?;
            Ok(Some(buf))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(IO),
    }
}
pub fn load(path: &Path) -> Result<Bindings, &'static str> {
    match read(path)? {
        None => Ok(Bindings::default()),
        Some(b) => Bindings::decode(&b).ok_or("Файл клавиш повреждён. Включены только F2, F3 и F4"),
    }
}
// Publish a complete file in its destination folder, never truncate the active one.
pub fn save(path: &Path, bindings: &Bindings) -> Result<(), &'static str> {
    let parent = path.parent().ok_or(IO)?;
    fs::create_dir_all(parent).map_err(|_| IO)?;
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut output = fs::File::create_new(&temp).map_err(|_| IO)?;
    let result = (|| {
        if let Some(b) = read(path)?
            && Bindings::decode(&b).is_none()
        {
            if b.len() > 4096 {
                return Err(IO);
            }
            let backup = path.with_extension("damaged");
            if read(&backup)?.as_ref() != Some(&b) {
                let mut f = fs::File::create_new(backup).map_err(|_| IO)?;
                f.write_all(&b).and_then(|_| f.sync_all()).map_err(|_| IO)?;
            }
        }
        output
            .write_all(&bindings.bytes())
            .and_then(|_| output.sync_all())
            .map_err(|_| IO)?;
        drop(output);
        fs::rename(&temp, path).map_err(|_| IO)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Group(usize),
    Bind(usize),
    Clear(usize),
    Swap,
    Keep,
    Find,
    ClearQuery,
    Undo,
    Reset,
    Extended,
    Empty,
    Cancel,
    Save,
    OpenData,
    OpenPreparation,
    OpenMidiImport,
    OpenKeyboardTiming,
    OpenPlayback,
    OpenAppearance,
    OpenUpdates,
    OpenDiagnostics,
    OpenAudioDiagnostics,
    OpenHelp,
    Navigate(Destination),
}

/// R2 command search opens a surface. Transport, recording, profile application
/// and destructive commands deliberately have no destination here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Studio,
    Learning,
    Assist,
    Skill,
    Fragment,
    Review,
    Acapella,
    Library,
    Catalog,
    Recognition,
    Import,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavigationContext {
    pub document: bool,
    pub training: bool,
    pub virtual_keyboard: bool,
    pub library_link: bool,
    pub dirty_document: bool,
    pub busy: bool,
    pub retained_exercise: bool,
    pub review_available: bool,
}

impl Destination {
    pub fn automation_id(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Learning => "learning",
            Self::Assist => "assist",
            Self::Skill => "skill",
            Self::Fragment => "fragment",
            Self::Review => "review",
            Self::Acapella => "acapella",
            Self::Library => "library",
            Self::Catalog => "catalog",
            Self::Recognition => "recognition",
            Self::Import => "migration",
        }
    }

    pub fn path(self) -> &'static str {
        match self {
            Self::Studio => "Студия → текущая композиция",
            Self::Learning => "Обучение → оценка, упражнение и разбор",
            Self::Assist => "Студия → Полуавтоматически → настройка помощи",
            Self::Skill => "Обучение → Оценить уровень",
            Self::Fragment => "Обучение → Учить фрагмент",
            Self::Review => "Обучение → Сохранённые разборы",
            Self::Acapella => "Подготовка к игре → Акапелла",
            Self::Library => "Библиотека → Моя музыка",
            Self::Catalog => "Каталоги → Источники нот",
            Self::Recognition => "Распознавание → Audio → MIDI",
            Self::Import => "Библиотека → Перенести старые данные",
        }
    }

    pub fn diagnostic_id(self) -> isize {
        match self {
            Self::Studio => 11,
            Self::Learning => 12,
            Self::Assist => 13,
            Self::Skill => 14,
            Self::Fragment => 15,
            Self::Review => 16,
            Self::Acapella => 17,
            Self::Library => 18,
            Self::Catalog => 19,
            Self::Recognition => 20,
            Self::Import => 21,
        }
    }

    pub fn group(self) -> usize {
        match self {
            Self::Studio => 1,
            Self::Learning | Self::Assist | Self::Skill | Self::Fragment => 6,
            Self::Review => 7,
            Self::Acapella => ACAPELLA_GROUP,
            Self::Catalog => CATALOG_GROUP,
            Self::Library | Self::Recognition | Self::Import => DATA_GROUP,
        }
    }

    /// This view-only snapshot makes the missing prerequisite visible before
    /// Enter. Native activation checks a fresh snapshot and the target's guard.
    pub fn blocked(self, state: NavigationContext) -> Option<&'static str> {
        if state.busy {
            return Some("Сначала остановите исполнение и дождитесь текущей операции.");
        }
        if matches!(
            self,
            Self::Assist | Self::Fragment | Self::Review | Self::Acapella
        ) && !state.document
        {
            return Some("Сначала откройте композицию в Студии.");
        }
        if matches!(self, Self::Assist | Self::Acapella) && state.dirty_document {
            return Some("Сначала сохраните правки текущей композиции.");
        }
        if matches!(
            self,
            Self::Assist | Self::Skill | Self::Fragment | Self::Review
        ) && state.retained_exercise
        {
            return Some("Сначала вернитесь из упражнения к сохранённому разбору.");
        }
        if matches!(self, Self::Fragment | Self::Review) && !state.training {
            return Some("Сначала подготовьте полуавтоматическую партию в настройке Assist.");
        }
        if self == Self::Skill && !state.virtual_keyboard {
            return Some("Оценка навыка доступна с раскладкой Virtual Piano.");
        }
        if self == Self::Review && !state.review_available {
            return Some("История разборов пока недоступна; завершите текущую операцию.");
        }
        if matches!(self, Self::Acapella | Self::Library | Self::Catalog) && state.training {
            return Some("Сначала вернитесь к обычной композиции из полуавтоматической партии.");
        }
        if self == Self::Acapella && !state.library_link {
            return Some("Сначала откройте композицию из библиотеки для привязки MP3.");
        }
        None
    }
}

/// Explicit destinations already exposed by the Data section. A search match
/// does not apply settings, assign a key or start a background operation.
pub struct SettingDestination {
    pub control: Control,
    pub title: &'static str,
    pub description: &'static str,
    aliases: &'static str,
}
impl SettingDestination {
    pub fn path(&self) -> &'static str {
        match self.control {
            Control::Navigate(destination) => destination.path(),
            Control::OpenPreparation => "Настройки → Подготовка к игре",
            Control::OpenMidiImport => "Настройки → Импорт MIDI",
            Control::OpenKeyboardTiming => "Настройки → Тайминги клавиш",
            Control::OpenData => "Настройки → Данные и место",
            Control::OpenPlayback => "Настройки → Повтор прослушивания",
            Control::OpenAppearance => "Настройки → Оформление и масштаб",
            Control::OpenUpdates => "Настройки → Обновления",
            Control::OpenDiagnostics => "Помощь → Диагностика и отчёт",
            Control::OpenAudioDiagnostics => "Помощь → Проверка звучания",
            Control::OpenHelp => "Помощь → Справка и первые шаги",
            _ => "Настройки",
        }
    }

    pub fn blocked(&self, state: NavigationContext) -> Option<&'static str> {
        match self.control {
            Control::Navigate(destination) => destination.blocked(state),
            _ => None,
        }
    }

    /// Stable read-only CI identity, independent of the visible search order.
    pub fn diagnostic_id(&self) -> isize {
        match self.control {
            Control::OpenPreparation => 1,
            Control::OpenMidiImport => 2,
            Control::OpenKeyboardTiming => 3,
            Control::OpenData => 4,
            Control::OpenPlayback => 5,
            Control::OpenAppearance => 6,
            Control::OpenUpdates => 7,
            Control::OpenDiagnostics => 8,
            Control::OpenAudioDiagnostics => 9,
            Control::OpenHelp => 10,
            Control::Navigate(destination) => destination.diagnostic_id(),
            _ => 0,
        }
    }
}
pub const SETTING_DESTINATIONS: &[SettingDestination] = &[
    SettingDestination {
        control: Control::OpenAppearance,
        title: "Масштаб текста…",
        description: "100, 110 или 125% для основных экранов; применяется после сохранения.",
        aliases: "настройки оформление масштаб текст шрифт крупный размер 100 110 125 доступность",
    },
    SettingDestination {
        control: Control::OpenPreparation,
        title: "Параметры подготовки…",
        description: "Режим ввода и разрешение замедления для новой подготовки.",
        aliases: "подготовка настройки исполнение режим надежный ввод исходный темп замедление прежние параметры",
    },
    SettingDestination {
        control: Control::OpenMidiImport,
        title: "Импорт MIDI…",
        description: "Автооктава и смещение октавы для следующего импорта MIDI.",
        aliases: "настройки midi миди импорт автооктава октава смещение перенос прежние параметры",
    },
    SettingDestination {
        control: Control::OpenKeyboardTiming,
        title: "Тайминги клавиш…",
        description: "Автоматические или ручные интервалы следующей подготовки.",
        aliases: "настройки тайминги клавиши клавиатура интервалы задержки нажатие shift шифт группа пауза автоматические ручные",
    },
    SettingDestination {
        control: Control::OpenData,
        title: "Открыть данные",
        description: "Объём профиля и явный выбор кэша для обслуживания.",
        aliases: "настройки данные профиль обслуживание очистка кеш кэш место размер хранилище",
    },
    SettingDestination {
        control: Control::OpenPlayback,
        title: "Повтор прослушивания…",
        description: "Повтор композиции или выбранного фрагмента в студии.",
        aliases: "настройки повтор прослушивание композиция фрагмент воспроизведение loopenabled",
    },
    SettingDestination {
        control: Control::OpenUpdates,
        title: "Обновления…",
        description: "Режим проверки и получения новых версий приложения.",
        aliases: "настройки обновления обновление версия загрузка автоматически уведомлять проверять updates",
    },
    SettingDestination {
        control: Control::OpenDiagnostics,
        title: "Диагностика и отчёт…",
        description: "Просмотр состава и сохранение локального отчёта без отправки данных.",
        aliases: "настройки диагностика отчет журнал ошибки поддержка экспорт очередь распознавание diagnostics",
    },
    SettingDestination {
        control: Control::OpenAudioDiagnostics,
        title: "Проверка звучания…",
        description: "Проверка устройства вывода и явная запись выбранного звучания.",
        aliases: "звук запись диагностика loopback wasapi слышимость",
    },
    SettingDestination {
        control: Control::OpenHelp,
        title: "Справка и первые шаги…",
        description: "Три первых шага, действующие клавиши, подсказки и документы.",
        aliases: "первые шаги начало справка инструкция документы ограничения восстановить скрыть подсказки help",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Studio),
        title: "Открыть Студию",
        description: "Вернуться к текущей композиции без запуска воспроизведения.",
        aliases: "главная студия партитура клавиатура studio",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Learning),
        title: "Открыть Обучение",
        description: "Выбрать оценку навыка, упражнение или разбор исполнения.",
        aliases: "обучение учиться уроки тренировка learning practice",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Assist),
        title: "Полуавтоматическая помощь · Assist",
        description: "Открыть выбор фиксированной или адаптивной сложности и посмотреть доли партии.",
        aliases: "assist полуавтомат полуавтоматически помощь сопровождение потолок сложность",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Skill),
        title: "Оценить уровень",
        description: "Оценить навык Virtual Piano без готовой партии. Тест и применение профиля запускаются отдельно.",
        aliases: "оценить уровень измерить навык профиль навыка skill",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Fragment),
        title: "Учить фрагмент",
        description: "Открыть границы упражнения и выбор партии без автоматического исполнения.",
        aliases: "учить фрагмент отрезок упражнение репетиция участка",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Review),
        title: "Сохранённые разборы",
        description: "Открыть историю попыток, выбрать результат и изучить ошибки.",
        aliases: "разбор игры история попыток результаты ошибки review",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Acapella),
        title: "Настроить акапеллу и микрофон",
        description: "Открыть подготовку и привязку MP3. Голос и игровой ввод включаются только явным стартом.",
        aliases: "акапелла вокал микрофон mp3 мп3 голос кабель acapella soundpad",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Library),
        title: "Моя музыка · библиотека",
        description: "Открыть сохранённые композиции, обложки и подборки без автозапуска.",
        aliases: "библиотека моя музыка композиции обложки подборки теги library",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Catalog),
        title: "Открыть каталоги",
        description: "Выбрать источник нот и найти композицию. Поиск не начинает импорт.",
        aliases: "каталоги источники нот сайты поиск композиции catalog",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Recognition),
        title: "Распознать аудио",
        description: "Подготовить Audio → MIDI; источник и запуск задачи выбираются отдельно.",
        aliases: "распознать аудио распознавание audio midi dettato basic pitch модели",
    },
    SettingDestination {
        control: Control::Navigate(Destination::Import),
        title: "Перенести старый профиль",
        description: "Открыть подготовку независимого переноса. Копирование требует отдельного подтверждения.",
        aliases: "перенести старый профиль импорт прежней установки миграция migration",
    },
];

/// Ctrl+K is a navigation entry only while it is free in the Studio scope.
/// Existing saved commands, including Start/Stop, keep their exact precedence.
pub fn main_search(bindings: &Bindings, scope: Scope, key: u16) -> bool {
    scope == STUDIO && key == (CTRL | 0x4b) && bindings.resolve(scope, key).is_none()
}
pub struct Editor {
    pub draft: Bindings,
    pub group: usize,
    pub focus: Control,
    pub hover: Option<Control>,
    pub listening: Option<usize>,
    pub swap: Option<usize>,
    pub notice: String,
    undo: std::collections::VecDeque<Bindings>,
    pub query: String,
    pub matches: Vec<usize>,
    setting_matches: Vec<usize>,
    pub cursor: usize,
    pub navigation: NavigationContext,
}
impl Editor {
    pub fn new(draft: Bindings) -> Self {
        Self {
            draft,
            group: 0,
            focus: Control::Bind(0),
            hover: None,
            listening: None,
            swap: None,
            notice: String::new(),
            undo: Default::default(),
            query: String::new(),
            matches: Vec::new(),
            setting_matches: Vec::new(),
            cursor: 0,
            navigation: NavigationContext::default(),
        }
    }
    pub fn replace(&mut self, next: Bindings) {
        if next != self.draft {
            if self.undo.len() == 32 {
                self.undo.pop_front();
            }
            self.undo.push_back(self.draft);
            self.draft = next;
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn undo(&mut self) {
        self.cancel_capture();
        if let Some(previous) = self.undo.pop_back() {
            self.draft = previous;
        }
    }
    pub fn find(&mut self) {
        // Returning from a named settings result must not jump through
        // unrelated performance controls before the user enters a query.
        // Preserve the current visible section on that return only; the
        // empty-query catalog itself still has exactly the same order.
        let section = self
            .selected_setting()
            .filter(|item| item.control == self.focus && self.group == DATA_GROUP)
            .map(|_| self.group);
        self.cancel_capture();
        self.focus = Control::Find;
        self.query.clear();
        self.filter();
        if let Some(section) = section
            && let Some(cursor) = self
                .matches
                .iter()
                .position(|&i| ACTIONS[i].group == section)
        {
            self.cursor = cursor;
            self.reveal();
        }
    }

    /// Replace the whole accessible edit value as one transaction.
    /// Do not filter and reveal speculative prefixes one character at a
    /// time. Keyboard WM_CHAR still uses the ordinary input path.
    #[cfg(any(windows, test))]
    pub fn replace_query(&mut self, value: &str) -> bool {
        if self.focus != Control::Find
            || value.chars().count() > 64
            || value.chars().any(char::is_control)
        {
            return false;
        }
        self.query.clear();
        self.query.push_str(value);
        self.filter();
        true
    }
    pub fn clear_query(&mut self) -> bool {
        if self.focus != Control::Find {
            return false;
        }
        self.query.clear();
        self.notice.clear();
        self.filter();
        true
    }
    /// The focused shortcut editor's existing Ctrl commands. Searching
    /// selects a catalog row; it never executes it or changes a binding.
    pub fn control_key(&mut self, key: usize) -> bool {
        match key {
            0x4b => self.find(),
            0x5a => self.undo(),
            _ => return false,
        }
        true
    }
    pub fn input(&mut self, c: char) {
        if self.focus != Control::Find {
            return;
        }
        if c == '\u{8}' {
            self.query.pop();
        } else if !c.is_control() && self.query.chars().count() < 64 {
            self.query.push(c);
        } else {
            return;
        }
        self.filter();
    }
    fn filter(&mut self) {
        let fold = |s: &str| s.to_lowercase().replace('ё', "е");
        let query = fold(&self.query);
        self.matches.clear();
        for (i, a) in ACTIONS.iter().enumerate() {
            let key = name(self.draft.0[i]);
            let group = GROUPS[a.group];
            let text = fold(&format!("{group} {} {} {key}", a.name, a.aliases));
            if query.split_whitespace().all(|word| text.contains(word)) {
                self.matches.push(i);
            }
        }
        self.setting_matches.clear();
        // Keep the established empty-query command catalog and its order.
        // Named settings join nonempty queries; their rows are never bindings.
        if !query.trim().is_empty() {
            for (i, item) in SETTING_DESTINATIONS.iter().enumerate() {
                // Data already has a searchable shortcut row and an explicit
                // Open action after Enter. Do not duplicate that same result.
                if item.control == Control::OpenData
                    && self.matches.iter().any(|&i| ACTIONS[i].command == DATA)
                {
                    continue;
                }
                let text = fold(&format!(
                    "{} {} {}",
                    item.title, item.description, item.aliases
                ));
                if query.split_whitespace().all(|word| text.contains(word)) {
                    self.setting_matches.push(i);
                }
            }
        }
        // A command-search result opens its screen first. The matching
        // shortcut rows remain discoverable afterwards, with their wire order
        // unchanged; Enter must not unexpectedly start rebinding a voice key.
        self.setting_matches
            .sort_by_key(|&i| !matches!(SETTING_DESTINATIONS[i].control, Control::Navigate(_)));
        self.cursor = 0;
        self.reveal();
    }
    pub fn setting_match_count(&self) -> usize {
        self.setting_matches.len()
    }
    pub fn match_count(&self) -> usize {
        self.matches.len() + self.setting_matches.len()
    }
    fn navigation_match_count(&self) -> usize {
        self.setting_matches
            .iter()
            .take_while(|&&i| matches!(SETTING_DESTINATIONS[i].control, Control::Navigate(_)))
            .count()
    }
    pub fn selected_action(&self) -> Option<usize> {
        self.cursor
            .checked_sub(self.navigation_match_count())
            .and_then(|i| self.matches.get(i))
            .copied()
    }
    pub fn selected_setting(&self) -> Option<&'static SettingDestination> {
        let leading = self.navigation_match_count();
        let index = if self.cursor < leading {
            Some(self.cursor)
        } else {
            self.cursor
                .checked_sub(leading + self.matches.len())
                .map(|i| leading + i)
        };
        index
            .and_then(|i| self.setting_matches.get(i))
            .map(|&i| &SETTING_DESTINATIONS[i])
    }
    fn reveal(&mut self) {
        if let Some(i) = self.selected_action() {
            self.group = ACTIONS[i].group;
        } else if let Some(item) = self.selected_setting() {
            self.group = match item.control {
                Control::Navigate(destination) => destination.group(),
                _ => DATA_GROUP,
            };
        }
    }
    pub fn cycle(&mut self, reverse: bool) {
        let n = self.match_count();
        if n > 0 {
            self.cursor = (self.cursor + if reverse { n - 1 } else { 1 }) % n;
            self.reveal();
        }
    }
    pub fn accept_match(&mut self) {
        if let Some(i) = self.selected_action() {
            self.focus = Control::Bind(i);
        } else if let Some(item) = self.selected_setting() {
            self.focus = item.control;
        }
    }
    pub fn rows(&self) -> impl Iterator<Item = usize> + use<'_> {
        (0..COUNT).filter(|&i| ACTIONS[i].group == self.group)
    }
    /// Preserve the established ten-row geometry. Search and selection
    /// reveal appended groups instead of shrinking every existing row.
    pub fn visible_groups(&self) -> std::ops::Range<usize> {
        let first = self.group.saturating_sub(VISIBLE_GROUPS - 1);
        first..(first + VISIBLE_GROUPS).min(GROUPS.len())
    }
    pub fn cycle_group(&mut self, reverse: bool) {
        self.select((self.group + if reverse { GROUPS.len() - 1 } else { 1 }) % GROUPS.len());
    }
    pub fn cancel_capture(&mut self) {
        self.listening = None;
        self.swap = None;
        self.notice.clear();
    }
    pub fn select(&mut self, g: usize) {
        self.cancel_capture();
        self.group = g;
        let first = self.rows().next().unwrap();
        self.focus = Control::Bind(first);
    }
    pub fn bind(&mut self, i: usize, k: u16) {
        self.focus = Control::Bind(i);
        self.swap = None;
        let mut next = self.draft;
        match next.set(i, k) {
            Ok(()) => {
                self.replace(next);
                self.cancel_capture();
            }
            Err(e) => {
                self.notice = e;
                if self.listening == Some(i)
                    && let Some(j) = self.draft.conflict(i, k)
                    && self.draft.exchanged(i, j).is_some()
                {
                    self.swap = Some(j);
                    self.notice = format!(
                        "Клавиша занята. Обменять?    «{}» → {}     ·     «{}» → {}",
                        ACTIONS[i].name,
                        name(k),
                        ACTIONS[j].name,
                        name(self.draft.0[i])
                    );
                }
            }
        }
    }
    pub fn confirm_swap(&mut self) {
        if let (Some(i), Some(j)) = (self.listening, self.swap) {
            if let Some(next) = self.draft.exchanged(i, j) {
                self.replace(next);
            }
            self.cancel_capture();
        }
    }
    pub fn lost_focus(&mut self) {
        if self.listening.is_some() {
            self.cancel_capture();
            self.notice = "Назначение отменено при смене окна".into()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn settings_query(editor: &mut Editor, query: &str) {
        editor.find();
        for c in query.chars() {
            editor.input(c);
        }
    }

    #[test]
    fn r2_command_search_opens_practical_destinations_without_rebinding() {
        for (query, expected) in [
            ("ASSIST", Destination::Assist),
            ("полуавтомат", Destination::Assist),
            ("помощь", Destination::Assist),
            ("обучение", Destination::Learning),
            ("оценить уровень", Destination::Skill),
            ("учить фрагмент", Destination::Fragment),
            ("сохранённые разборы", Destination::Review),
            ("вокал", Destination::Acapella),
            ("микрофон", Destination::Acapella),
            ("моя музыка", Destination::Library),
            ("открыть каталоги", Destination::Catalog),
            ("распознать аудио", Destination::Recognition),
            ("перенести старый профиль", Destination::Import),
            ("главная", Destination::Studio),
        ] {
            let mut editor = Editor::new(Bindings::extended());
            editor.replace(Bindings::default());
            let saved = editor.draft.bytes();
            settings_query(&mut editor, query);
            let target = editor
                .selected_setting()
                .unwrap_or_else(|| panic!("{query}"));
            assert_eq!(target.control, Control::Navigate(expected), "{query}");
            assert_eq!(target.path(), expected.path());
            assert_eq!(target.diagnostic_id(), expected.diagnostic_id());
            assert_eq!(editor.selected_action(), None);
            editor.accept_match();
            assert_eq!(editor.focus, Control::Navigate(expected));
            assert_eq!(editor.draft.bytes(), saved);
            assert!(editor.can_undo());
            assert_eq!(editor.listening, None);
            assert_eq!(editor.swap, None);
        }
    }

    #[test]
    fn r2_navigation_keeps_shortcut_matches_reachable_in_both_directions() {
        let mut editor = Editor::new(Bindings::extended());
        settings_query(&mut editor, "микрофон");
        assert!(
            editor
                .matches
                .iter()
                .any(|&i| ACTIONS[i].command == P09_SETTINGS)
        );
        let count = editor.match_count();
        let mut selected = Vec::new();
        for _ in 0..count {
            let entry = match (editor.selected_setting(), editor.selected_action()) {
                (Some(item), None) => item.control,
                (None, Some(action)) => Control::Bind(action),
                _ => panic!("a result must have one identity"),
            };
            assert!(!selected.contains(&entry));
            selected.push(entry);
            editor.cycle(false);
        }
        assert_eq!(editor.cursor, 0);
        assert_eq!(selected[0], Control::Navigate(Destination::Acapella));
        editor.cycle(true);
        assert_eq!(editor.cursor, count - 1);
        editor.cycle(false);
        assert_eq!(editor.cursor, 0);
        assert!(editor.replace_query("несуществующая команда"));
        assert_eq!(editor.match_count(), 0);
        assert_eq!(editor.selected_action(), None);
        assert!(editor.selected_setting().is_none());
        editor.accept_match();
        assert_eq!(editor.focus, Control::Find);
    }

    #[test]
    fn r2_clear_query_keeps_unsaved_bindings_and_returns_the_category_catalog() {
        let mut editor = Editor::new(Bindings::extended());
        editor.replace(Bindings::default());
        assert!(!editor.clear_query());
        settings_query(&mut editor, "микрофон");
        editor.notice = "Сначала откройте композицию".into();
        assert!(editor.clear_query());
        assert!(editor.query.is_empty() && editor.notice.is_empty());
        assert_eq!(editor.matches, (0..COUNT).collect::<Vec<_>>());
        assert_eq!(editor.setting_match_count(), 0);
        assert_eq!(editor.selected_action(), Some(0));
        assert_eq!(editor.draft, Bindings::default());
        assert_eq!(editor.focus, Control::Find);
        assert!(editor.can_undo());
        editor.undo();
        assert_eq!(editor.draft, Bindings::extended());
    }

    #[test]
    fn r2_destinations_show_the_actual_missing_prerequisite() {
        let empty = NavigationContext::default();
        for destination in [
            Destination::Studio,
            Destination::Learning,
            Destination::Library,
            Destination::Catalog,
            Destination::Recognition,
            Destination::Import,
        ] {
            assert_eq!(destination.blocked(empty), None);
        }
        assert!(
            Destination::Assist
                .blocked(empty)
                .unwrap()
                .contains("композицию")
        );
        let loaded = NavigationContext {
            document: true,
            ..empty
        };
        assert_eq!(Destination::Assist.blocked(loaded), None);
        assert!(
            Destination::Skill
                .blocked(loaded)
                .unwrap()
                .contains("Virtual Piano")
        );
        assert!(
            Destination::Acapella
                .blocked(loaded)
                .unwrap()
                .contains("библиотеки")
        );
        let ordinary = NavigationContext {
            library_link: true,
            ..loaded
        };
        assert_eq!(Destination::Acapella.blocked(ordinary), None);
        assert!(
            Destination::Acapella
                .blocked(NavigationContext {
                    dirty_document: true,
                    ..ordinary
                })
                .unwrap()
                .contains("сохраните")
        );
        let practice = NavigationContext {
            training: true,
            review_available: true,
            ..loaded
        };
        assert!(
            Destination::Skill
                .blocked(practice)
                .unwrap()
                .contains("Virtual Piano")
        );
        assert_eq!(
            Destination::Skill.blocked(NavigationContext {
                virtual_keyboard: true,
                ..practice
            }),
            None
        );
        assert_eq!(Destination::Fragment.blocked(practice), None);
        assert_eq!(Destination::Review.blocked(practice), None);
        assert!(
            Destination::Review
                .blocked(NavigationContext {
                    retained_exercise: true,
                    ..practice
                })
                .unwrap()
                .contains("сохранённому разбору")
        );
        for item in SETTING_DESTINATIONS {
            if let Control::Navigate(destination) = item.control {
                assert!(
                    destination
                        .blocked(NavigationContext {
                            busy: true,
                            ..practice
                        })
                        .is_some()
                );
            }
        }
    }

    #[test]
    fn r2_first_skill_is_available_before_any_song_or_assist_and_preserves_the_source() {
        let fresh = NavigationContext {
            virtual_keyboard: true,
            ..Default::default()
        };
        assert_eq!(Destination::Skill.blocked(fresh), None);
        assert!(Destination::Assist.blocked(fresh).is_some());
        assert!(Destination::Fragment.blocked(fresh).is_some());
        let dirty = NavigationContext {
            document: true,
            dirty_document: true,
            ..fresh
        };
        assert_eq!(Destination::Skill.blocked(dirty), None);
        assert!(
            Destination::Assist
                .blocked(dirty)
                .unwrap()
                .contains("сохраните")
        );
        let mut editor = Editor::new(Bindings::default());
        editor.navigation = fresh;
        let bindings = editor.draft.bytes();
        settings_query(&mut editor, "оценить уровень");
        let result = editor.selected_setting().unwrap();
        assert_eq!(result.control, Control::Navigate(Destination::Skill));
        assert_eq!(result.blocked(editor.navigation), None);
        assert_eq!(editor.draft.bytes(), bindings);
        assert!(!editor.can_undo());
        for unavailable in [
            NavigationContext {
                busy: true,
                ..fresh
            },
            NavigationContext {
                retained_exercise: true,
                ..fresh
            },
            NavigationContext {
                virtual_keyboard: false,
                ..fresh
            },
        ] {
            assert!(Destination::Skill.blocked(unavailable).is_some());
        }
    }

    #[test]
    fn r2_destination_ids_remain_unique_and_do_not_enter_the_shortcut_wire_format() {
        let mut ids = std::collections::BTreeSet::new();
        let mut automation = std::collections::BTreeSet::new();
        for item in SETTING_DESTINATIONS {
            assert!(ids.insert(item.diagnostic_id()));
            if let Control::Navigate(destination) = item.control {
                assert!(automation.insert(destination.automation_id()));
                assert!(item.path().contains('→'));
            }
        }
        let keys = Bindings::extended();
        assert_eq!(Bindings::decode(&keys.bytes()), Some(keys));
        assert_eq!(COUNT, 73);
    }
    #[test]
    fn named_settings_search_is_multilingual_order_independent_and_side_effect_free() {
        for (query, expected, identity) in [
            ("ИМПОРТ   октава", Control::OpenMidiImport, 2),
            ("октава MIDI", Control::OpenMidiImport, 2),
            ("наДёЖНЫЙ темп", Control::OpenPreparation, 1),
            ("ручные интервалы", Control::OpenKeyboardTiming, 3),
            ("явный выбор кэша", Control::OpenData, 4),
            ("повтор фрагмент", Control::OpenPlayback, 5),
            ("LoopEnabled", Control::OpenPlayback, 5),
            ("масштаб текст", Control::OpenAppearance, 6),
            ("125 шрифт", Control::OpenAppearance, 6),
            ("обновления", Control::OpenUpdates, 7),
            ("UPDATES", Control::OpenUpdates, 7),
            ("автоматически уведомлять", Control::OpenUpdates, 7),
            ("диагностика отчёт", Control::OpenDiagnostics, 8),
            ("очередь распознавание", Control::OpenDiagnostics, 8),
            ("проверка звучания", Control::OpenAudioDiagnostics, 9),
            ("loopback wasapi", Control::OpenAudioDiagnostics, 9),
            ("справка", Control::OpenHelp, 10),
            ("HELP", Control::OpenHelp, 10),
            ("восстановить подсказки", Control::OpenHelp, 10),
            ("первые шаги", Control::OpenHelp, 10),
        ] {
            let mut editor = Editor::new(Bindings::extended());
            let before = editor.draft;
            settings_query(&mut editor, query);
            assert_eq!(editor.matches, [], "{query}");
            assert_eq!(editor.setting_match_count(), 1, "{query}");
            assert_eq!(editor.match_count(), 1, "{query}");
            assert_eq!(editor.selected_setting().unwrap().control, expected);
            assert_eq!(editor.selected_setting().unwrap().diagnostic_id(), identity);
            assert_eq!(editor.group, DATA_GROUP);
            assert_eq!(editor.focus, Control::Find);
            editor.accept_match();
            assert_eq!(editor.focus, expected);
            assert_eq!(editor.draft, before);
            assert_eq!(editor.listening, None);
            assert!(!editor.can_undo());
        }
    }
    #[test]
    fn named_setting_return_keeps_the_visible_section_without_changing_catalog() {
        let mut editor = Editor::new(Bindings::default());
        settings_query(&mut editor, "диагностика отчёт");
        editor.accept_match();
        assert_eq!(editor.focus, Control::OpenDiagnostics);
        assert_eq!(editor.group, DATA_GROUP);
        let before = editor.draft;
        editor.find();
        assert_eq!(editor.focus, Control::Find);
        assert!(editor.query.is_empty());
        assert_eq!(editor.group, DATA_GROUP);
        assert_eq!(editor.matches, (0..COUNT).collect::<Vec<_>>());
        assert_eq!(editor.setting_match_count(), 0);
        assert_eq!(ACTIONS[editor.matches[editor.cursor]].group, DATA_GROUP);
        assert!(editor.replace_query("диагностика отчёт"));
        assert_eq!(editor.match_count(), 1);
        assert_eq!(
            editor.selected_setting().unwrap().control,
            Control::OpenDiagnostics
        );
        assert_eq!(editor.draft, before);
        assert!(!editor.can_undo());
    }

    #[test]
    fn whole_query_matches_keyboard_results_and_rejects_partial_or_hidden_changes() {
        for query in [
            "",
            "ИМПОРТ   октава",
            "диагностика отчёт",
            "прежние параметры",
            "акапелла микрофон",
            "f3",
            "данные",
        ] {
            let mut reference = Editor::new(Bindings::extended());
            settings_query(&mut reference, query);
            let mut candidate = Editor::new(Bindings::extended());
            assert!(!candidate.replace_query(query));
            candidate.find();
            assert!(candidate.replace_query(query));
            assert_eq!(candidate.query, reference.query);
            assert_eq!(candidate.matches, reference.matches);
            assert_eq!(candidate.setting_matches, reference.setting_matches);
            assert_eq!(candidate.cursor, reference.cursor);
            assert_eq!(candidate.group, reference.group);
            assert_eq!(candidate.draft, reference.draft);
            assert_eq!(candidate.focus, Control::Find);
            assert!(!candidate.can_undo());
            assert!(!candidate.replace_query("bad\nquery"));
            assert!(!candidate.replace_query(&"я".repeat(65)));
            assert_eq!(candidate.query, query);
        }
        let mut editor = Editor::new(Bindings::default());
        settings_query(&mut editor, "диагностика отчёт");
        assert_eq!(editor.group, DATA_GROUP);
        assert!(editor.replace_query("f3 несовпадающий"));
        assert_eq!(editor.match_count(), 0);
        assert_eq!(editor.group, DATA_GROUP);
        assert_eq!(editor.focus, Control::Find);
        editor.accept_match();
        assert_eq!(editor.focus, Control::Find);
        assert_eq!(editor.draft, Bindings::default());
    }

    #[test]
    fn settings_search_cycles_only_current_matches_and_empty_query_preserves_catalog() {
        let mut editor = Editor::new(Bindings::default());
        settings_query(&mut editor, "прежние параметры");
        assert_eq!(editor.match_count(), 2);
        assert_eq!(
            editor.selected_setting().unwrap().control,
            Control::OpenPreparation
        );
        editor.cycle(true);
        assert_eq!(
            editor.selected_setting().unwrap().control,
            Control::OpenMidiImport
        );
        editor.cycle(false);
        assert_eq!(
            editor.selected_setting().unwrap().control,
            Control::OpenPreparation
        );
        editor.input('ж');
        assert_eq!(editor.match_count(), 0);
        assert_eq!(editor.cursor, 0);
        editor.cycle(true);
        editor.accept_match();
        assert_eq!(editor.focus, Control::Find);
        assert!(editor.selected_setting().is_none());
        settings_query(&mut editor, " ");
        assert_eq!(editor.matches.len(), COUNT);
        assert_eq!(editor.setting_match_count(), 0);
        editor.cycle(true);
        assert_eq!(editor.cursor, COUNT - 1);
        assert!(editor.selected_setting().is_none());
    }
    #[test]
    fn data_search_keeps_one_existing_command_and_does_not_start_maintenance() {
        let mut editor = Editor::new(Bindings::default());
        settings_query(&mut editor, "данные");
        assert_eq!(editor.matches, [72]);
        assert_eq!(editor.match_count(), 1);
        assert_eq!(editor.setting_match_count(), 0);
        editor.accept_match();
        assert_eq!(editor.focus, Control::Bind(72));
        assert_eq!(editor.listening, None);
        assert_eq!(editor.draft.0[72], 0);
    }
    #[test]
    fn settings_search_preserves_dirty_shortcut_draft_and_undo_history() {
        let mut editor = Editor::new(Bindings::default());
        editor.replace(Bindings::empty());
        settings_query(&mut editor, "импорт октава");
        assert_eq!(editor.draft, Bindings::empty());
        assert!(editor.can_undo());
        editor.accept_match();
        assert_eq!(editor.focus, Control::OpenMidiImport);
        assert_eq!(editor.draft, Bindings::empty());
        assert!(editor.can_undo());
        editor.undo();
        assert_eq!(editor.draft, Bindings::default());
    }
    #[test]
    fn studio_search_fallback_never_overrides_saved_commands_or_other_scopes() {
        let key = CTRL | 0x4b;
        for bindings in [Bindings::default(), Bindings::empty(), Bindings::extended()] {
            let before = bindings;
            assert!(main_search(&bindings, STUDIO, key));
            for scope in [
                NOTES, EDIT, GAME, MIDI, SOUND, LESSON, HUD, CAL, REVIEW, ARCHIVE, TEXT, ACAPELLA,
            ] {
                assert!(!main_search(&bindings, scope, key));
            }
            for key in [0x4b, CTRL | 0x4c, 0x70, 0x71] {
                assert!(!main_search(&bindings, STUDIO, key));
            }
            assert_eq!(bindings, before);
        }
        for action in [0, 2, 6] {
            let mut saved = Bindings::empty();
            saved.set(action, key).unwrap();
            let restored = Bindings::decode(&saved.bytes()).unwrap();
            assert_eq!(restored.resolve(STUDIO, key), Some(ACTIONS[action].command));
            assert!(!main_search(&restored, STUDIO, key));
            saved.set(action, 0).unwrap();
            assert!(main_search(&saved, STUDIO, key));
        }
    }
    #[test]
    fn help_discovery_preserves_dirty_draft_and_navigation() {
        let mut editor = Editor::new(Bindings::default());
        editor.replace(Bindings::empty());
        settings_query(&mut editor, "первые шаги");
        editor.accept_match();
        assert_eq!(editor.focus, Control::OpenHelp);
        assert_eq!(editor.draft, Bindings::empty());
        assert!(editor.can_undo());
        assert_eq!(editor.listening, None);
        assert_eq!(editor.swap, None);
        editor.undo();
        assert_eq!(editor.draft, Bindings::default());
    }
    #[test]
    fn find_across_groups_with_multiple_words_and_no_implicit_binding() {
        let mut p = Editor::new(Bindings::default());
        p.find();
        for c in "СТУДИЯ   откр".chars() {
            p.input(c);
        }
        assert_eq!(p.matches, [6]);
        assert_eq!(p.group, 1);
        p.input('ж');
        p.cycle(true);
        p.accept_match();
        assert_eq!(p.focus, Control::Find);
        p.input('\u{8}');
        assert_eq!(
            p.selected_setting().unwrap().control,
            Control::Navigate(Destination::Studio)
        );
        p.cycle(false);
        assert_eq!(p.selected_action(), Some(6));
        p.accept_match();
        assert_eq!(p.focus, Control::Bind(6));
        assert_eq!(p.listening, None);
        assert_eq!(p.draft, Bindings::default());
        p.find();
        p.cycle(true);
        assert_eq!(p.cursor, COUNT - 1);
        p.cycle(false);
        assert_eq!(p.cursor, 0);
        for c in "отсчет".chars() {
            p.input(c);
        }
        assert!(p.matches.contains(&3));
        p.find();
        p.input('f');
        p.input('3');
        assert_eq!(p.matches, [1]);
        for _ in 0..100 {
            p.input('я');
        }
        assert_eq!(p.query.chars().count(), 64);
    }

    #[test]
    fn bounded_undo_restores_preset_swap_and_clear_without_saving() {
        let original = Bindings::default();
        let mut p = Editor::new(original);
        p.listening = Some(0);
        p.bind(0, 0x72);
        assert!(!p.can_undo());
        p.confirm_swap();
        let swapped = p.draft;
        assert_ne!(swapped, original);
        p.bind(0, 0);
        let cleared = p.draft;
        p.replace(Bindings::extended());
        p.replace(Bindings::extended());
        p.undo();
        assert_eq!(p.draft, cleared);
        p.undo();
        assert_eq!(p.draft, swapped);
        p.undo();
        assert_eq!(p.draft, original);
        assert!(!p.can_undo());
        for _ in 0..64 {
            p.replace(Bindings::empty());
            p.replace(original);
        }
        assert_eq!(p.undo.len(), 32);
        assert_ne!(Control::Undo, p.focus);
    }

    #[test]
    fn only_three_active_and_no_implicit_accelerators() {
        let b = Bindings::default();
        assert_eq!(b.count(), 3);
        for scope in [
            STUDIO, HUD, MIDI, CAL, SOUND, LESSON, REVIEW, GAME, NOTES, EDIT, ARCHIVE, TEXT,
            ACAPELLA,
        ] {
            for k in 0..512 {
                let x = b.resolve(scope, k);
                if !(113..=115).contains(&k) {
                    assert!(x.is_none())
                } else if let Some(v) = x {
                    assert_eq!(v, k as usize)
                }
            }
            assert!(b.label(scope, FILE).is_empty());
        }
        assert_eq!(b.caption(STUDIO, START, "Старт"), "Старт  F2");
        assert_eq!(b.caption(STUDIO, FILE, "Открыть"), "Открыть");
        assert_eq!(name(CTRL + 135), "Ctrl+F24");
        assert!(location().is_none_or(|p| p.is_absolute()));
    }

    #[test]
    fn p09_search_reveals_the_appended_group_without_binding_or_running() {
        let original = Bindings::default();
        let mut editor = Editor::new(original);
        assert_eq!(editor.visible_groups(), 0..10);
        for (query, command) in [
            ("акапелла микрофон", P09_SETTINGS),
            ("дорожка mp3", P09_SETTINGS),
            ("автоматический режим", P09_PERFORMANCE),
            ("окно процесс", P09_PERFORMANCE),
            ("акапелла отстаю", P09_CALIBRATION),
            ("акапелла исполнение", P09_PERFORMANCE),
        ] {
            // The same Ctrl+K handler used by the focused native editor.
            assert!(editor.control_key(0x4b));
            assert_eq!(editor.focus, Control::Find);
            for character in query.chars() {
                editor.input(character);
            }
            assert_eq!(editor.matches.len(), 1, "{query}");
            let row = editor.matches[0];
            assert_eq!(ACTIONS[row].command, command);
            assert_eq!(editor.group, ACAPELLA_GROUP);
            assert_eq!(editor.visible_groups(), 1..11);
            if let Some(item) = editor.selected_setting() {
                assert_eq!(item.control, Control::Navigate(Destination::Acapella));
                editor.cycle(false);
            }
            assert_eq!(editor.selected_action(), Some(row));
            editor.accept_match();
            assert_eq!(editor.focus, Control::Bind(row));
            assert_eq!(editor.listening, None);
            assert_eq!(editor.draft, original);
        }
        editor.select(0);
        for _ in 0..ACAPELLA_GROUP {
            editor.cycle_group(false);
        }
        assert_eq!(editor.group, ACAPELLA_GROUP);
        assert_eq!(editor.visible_groups(), 1..11);
        editor.select(GROUPS.len() - 1);
        editor.cycle_group(false);
        assert_eq!(editor.group, 0);
        assert_eq!(editor.visible_groups(), 0..10);
        assert_eq!(editor.draft, original);
    }

    #[test]
    fn p09_keys_are_opt_in_scoped_and_respect_existing_conflicts() {
        let mut bindings = Bindings::default();
        let mut rows = Vec::new();
        for (command, key) in [
            (P09_SETTINGS, CTRL + 0x78),
            (P09_CALIBRATION, CTRL + 0x79),
            (P09_PERFORMANCE, CTRL + 0x7a),
        ] {
            let row = ACTIONS
                .iter()
                .position(|action| action.command == command)
                .unwrap();
            rows.push(row);
            assert!(row >= SAVE_AS_COUNT);
            assert_eq!(bindings.0[row], 0);
            assert_eq!(bindings.resolve(GAME, key), None);
            assert_eq!(bindings.resolve(ACAPELLA, key), None);
            bindings.set(row, key).unwrap();
            for scope in [GAME, ACAPELLA] {
                assert_eq!(bindings.resolve(scope, key), Some(command));
            }
            for scope in [
                STUDIO, HUD, TEXT, NOTES, EDIT, SOUND, MIDI, CAL, LESSON, REVIEW, ARCHIVE,
            ] {
                assert_eq!(bindings.resolve(scope, key), None);
            }
        }
        let before = bindings;
        // Existing GAME Pause/Stop and the other new navigation command
        // still own their bindings; no automatic reassignment occurs.
        for key in [0x72, 0x73, CTRL + 0x79] {
            assert!(bindings.set(rows[0], key).is_err());
            assert_eq!(bindings, before);
        }
        for key in [13, 16, 18, 27, 32, 46, 0x5b, CTRL + 13, 512] {
            assert!(bindings.set(rows[0], key).is_err());
            assert_eq!(bindings, before);
        }
        for row in rows {
            bindings.set(row, 0).unwrap();
        }
        assert_eq!(bindings, Bindings::default());
        assert!(bindings.bytes().starts_with(b"PNSHORT1"));
    }

    #[test]
    fn p09_append_preserves_exact_v1_v2_v3_v4_bytes_until_explicit_assignment() {
        // Fixed pre-B35 extended assignments, independent of ACTIONS and
        // of the new preset. Each earlier version keeps its exact digest.
        let old_keys: [u16; 66] = [
            113, 114, 115, 77, 45, 36, 335, 69, 120, 119, 118, 117, 8, 65, 66, 84, 76, 83, 82, 82,
            83, 73, 85, 90, 89, 82, 71, 81, 86, 76, 68, 79, 88, 70, 116, 68, 80, 82, 83, 72, 87,
            66, 33, 34, 78, 76, 84, 48, 49, 50, 51, 83, 82, 340, 116, 339, 269, 326, 346, 345, 344,
            323, 342, 321, 334, 123,
        ];
        for (version, count) in [(1, 53), (2, 64), (3, 65), (4, 66)] {
            let mut previous = format!("PNSHORT{version}").into_bytes();
            previous.extend(old_keys[..count].iter().flat_map(|key| key.to_le_bytes()));
            previous.extend_from_slice(&pianino_midi::project_file::sha256(&previous));
            let mut loaded = Bindings::decode(&previous).unwrap();
            assert_eq!(&loaded.0[..count], &old_keys[..count]);
            assert!(loaded.0[count..].iter().all(|&key| key == 0));
            assert_eq!(loaded.bytes(), previous);
            for (row, key) in [(66, CTRL + 0x78), (67, CTRL + 0x79), (68, CTRL + 0x7a)] {
                loaded.set(row, key).unwrap();
            }
            let upgraded = loaded.bytes();
            assert!(upgraded.starts_with(b"PNSHORT5"));
            assert_eq!(upgraded.len(), 8 + 2 * 69 + 32);
            assert_eq!(Bindings::decode(&upgraded), Some(loaded));
            for row in 66..69 {
                loaded.set(row, 0).unwrap();
            }
            assert_eq!(loaded.bytes(), previous);
            // A valid checksum cannot disguise a new-width body as v4.
            let mut mislabeled = upgraded[..upgraded.len() - 32].to_vec();
            mislabeled[7] = b'4';
            mislabeled.extend_from_slice(&pianino_midi::project_file::sha256(&mislabeled));
            assert!(Bindings::decode(&mislabeled).is_none());
        }
    }

    #[test]
    fn notifications_are_optional_scoped_and_keep_reserved_conflicts() {
        assert_eq!(NOTIFICATION_COUNT, 71);
        assert_eq!(COUNT, 73);
        assert_eq!(NOTIFICATION_SCOPE, 0x17fb);
        assert_eq!(Bindings::default().count(), 3);
        assert_eq!(Bindings::extended().count(), 69);
        for (row, command) in [(69, NOTIFICATIONS), (70, NOTIFICATION_SETTINGS)] {
            assert_eq!(ACTIONS[row].command, command);
            for initial in [Bindings::default(), Bindings::extended()] {
                assert_eq!(initial.0[row], 0);
                assert!(initial.label(STUDIO, command).is_empty());
            }
            let mut bindings = Bindings::default();
            bindings.set(row, CTRL + 0x7b).unwrap();
            for scope in [
                STUDIO, NOTES, GAME, MIDI, SOUND, LESSON, HUD, CAL, REVIEW, ARCHIVE, ACAPELLA,
            ] {
                assert_eq!(bindings.resolve(scope, CTRL + 0x7b), Some(command));
            }
            for scope in [TEXT, EDIT] {
                assert_eq!(bindings.resolve(scope, CTRL + 0x7b), None);
            }
            let before = bindings;
            for key in [0x71, 0x72, 0x73, 33, 34, 35, 36, CTRL + 13, 27, 32] {
                assert!(bindings.set(row, key).is_err(), "row {row}, key {key}");
                assert_eq!(bindings, before);
            }
            assert!(
                bindings
                    .set(if row == 69 { 70 } else { 69 }, CTRL + 0x7b)
                    .is_err()
            );
            assert_eq!(bindings, before);
        }
        // The excluded text/note-edit views may keep the same key. An
        // overlapping P09 view must still reject its existing binding.
        let mut bindings = Bindings::extended();
        bindings.set(65, CTRL + 0x7b).unwrap();
        bindings.set(28, CTRL + 0x7b).unwrap();
        bindings.set(69, CTRL + 0x7b).unwrap();
        assert_eq!(bindings.resolve(TEXT, CTRL + 0x7b), Some(writing::SAVE_AS));
        assert_eq!(bindings.resolve(EDIT, CTRL + 0x7b), Some(0x56));
        assert_eq!(bindings.resolve(STUDIO, CTRL + 0x7b), Some(NOTIFICATIONS));
        let before = bindings;
        assert!(bindings.set(69, CTRL + 0x78).is_err());
        assert_eq!(bindings, before);
    }

    #[test]
    fn notification_search_reveals_group_without_assigning_or_running() {
        let original = Bindings::default();
        let mut editor = Editor::new(original);
        assert_eq!(VISIBLE_GROUPS, 10);
        assert_eq!(GROUPS[NOTIFICATION_GROUP], "Уведомления");
        for (query, command) in [
            ("уведомления непрочитанные", NOTIFICATIONS),
            ("УВЕДОМЛЕНИЯ ТИХИЙ", NOTIFICATION_SETTINGS),
        ] {
            assert!(editor.control_key(0x4b));
            for character in query.chars() {
                editor.input(character);
            }
            assert_eq!(editor.matches.len(), 1, "{query}");
            let row = editor.matches[0];
            assert_eq!(ACTIONS[row].command, command);
            assert_eq!(editor.group, NOTIFICATION_GROUP);
            assert_eq!(editor.visible_groups(), 2..12);
            editor.accept_match();
            assert_eq!(editor.focus, Control::Bind(row));
            assert_eq!(editor.listening, None);
            assert_eq!(editor.draft, original);
        }
        editor.select(0);
        editor.cycle_group(true);
        assert_eq!(editor.group, DATA_GROUP);
        assert_eq!(editor.visible_groups(), 4..14);
        editor.cycle_group(false);
        assert_eq!(editor.group, 0);
        assert_eq!(editor.visible_groups(), 0..10);
        assert_eq!(editor.draft, original);
    }

    #[test]
    fn catalog_binding_appends_v7_and_preserves_notification_v6_bytes() {
        let mut old = Bindings::default();
        old.set(69, CTRL + 0x7b).unwrap();
        let bytes = old.bytes();
        assert_eq!(&bytes[..8], b"PNSHORT6");
        let mut restored = Bindings::decode(&bytes).unwrap();
        assert_eq!(restored.0[NOTIFICATION_COUNT], 0);
        restored.set(NOTIFICATION_COUNT, CTRL + 0x7a).unwrap();
        assert_eq!(restored.resolve(STUDIO, CTRL + 0x7a), Some(CATALOG));
        assert_eq!(restored.resolve(GAME, CTRL + 0x7a), None);
        let newer = restored.bytes();
        assert_eq!(&newer[..8], b"PNSHORT7");
        assert_eq!(Bindings::decode(&newer).unwrap(), restored);
        restored.set(NOTIFICATION_COUNT, 0).unwrap();
        assert_eq!(restored.bytes(), bytes);
    }

    #[test]
    fn notification_assignments_preserve_v1_to_v5_and_clear_back_from_v6() {
        // Fixed pre-T21 keys. In particular PNSHORT5 stays 69 entries;
        // merely adding optional actions cannot change any old digest.
        let old_keys: [u16; 69] = [
            113, 114, 115, 77, 45, 36, 335, 69, 120, 119, 118, 117, 8, 65, 66, 84, 76, 83, 82, 82,
            83, 73, 85, 90, 89, 82, 71, 81, 86, 76, 68, 79, 88, 70, 116, 68, 80, 82, 83, 72, 87,
            66, 33, 34, 78, 76, 84, 48, 49, 50, 51, 83, 82, 340, 116, 339, 269, 326, 346, 345, 344,
            323, 342, 321, 334, 123, 376, 377, 378,
        ];
        for (version, count) in [(1, 53), (2, 64), (3, 65), (4, 66), (5, 69)] {
            let mut previous = format!("PNSHORT{version}").into_bytes();
            previous.extend(old_keys[..count].iter().flat_map(|key| key.to_le_bytes()));
            previous.extend_from_slice(&pianino_midi::project_file::sha256(&previous));
            let mut loaded = Bindings::decode(&previous).unwrap();
            assert_eq!(&loaded.0[..count], &old_keys[..count]);
            assert!(loaded.0[count..].iter().all(|&key| key == 0));
            assert_eq!(loaded.bytes(), previous);
            if version == 5 {
                assert_eq!(Bindings::extended().bytes(), previous);
            }
            loaded.set(69, CTRL + 0x7b).unwrap();
            loaded.set(70, CTRL + 0x77).unwrap();
            let upgraded = loaded.bytes();
            assert!(upgraded.starts_with(b"PNSHORT6"));
            assert_eq!(upgraded.len(), 8 + 2 * 71 + 32);
            assert_eq!(Bindings::decode(&upgraded), Some(loaded));
            assert_eq!(&loaded.0[..count], &old_keys[..count]);
            let mut duplicate = loaded;
            duplicate.0[70] = duplicate.0[69];
            assert!(Bindings::decode(&duplicate.bytes()).is_none());
            // A correct checksum cannot conceal a wider profile as v5.
            let mut mislabeled = upgraded[..upgraded.len() - 32].to_vec();
            mislabeled[7] = b'5';
            mislabeled.extend_from_slice(&pianino_midi::project_file::sha256(&mislabeled));
            assert!(Bindings::decode(&mislabeled).is_none());
            loaded.set(69, 0).unwrap();
            assert!(loaded.bytes().starts_with(b"PNSHORT6"));
            loaded.set(70, 0).unwrap();
            assert_eq!(loaded.bytes(), previous);
        }
    }

    #[test]
    fn data_command_is_optional_scoped_and_respects_existing_bindings() {
        assert_eq!(COUNT, 73);
        assert_eq!(ACTIONS[72].command, DATA);
        assert_eq!(DATA_SCOPE, 0x17fb);
        for (initial, assigned) in [(Bindings::default(), 3), (Bindings::extended(), 69)] {
            assert_eq!(initial.count(), assigned);
            assert_eq!(initial.0[72], 0);
            assert!(initial.label(STUDIO, DATA).is_empty());
            assert_eq!(initial.resolve(STUDIO, CTRL + 0x76), None);
        }
        let mut bindings = Bindings::default();
        bindings.set(72, CTRL + 0x76).unwrap();
        for scope in [
            STUDIO, NOTES, GAME, MIDI, SOUND, LESSON, HUD, CAL, REVIEW, ARCHIVE, ACAPELLA,
        ] {
            assert_eq!(bindings.resolve(scope, CTRL + 0x76), Some(DATA));
        }
        for scope in [TEXT, EDIT] {
            assert_eq!(bindings.resolve(scope, CTRL + 0x76), None);
        }
        let before = bindings;
        for key in [0x71, 0x72, 0x73, 33, 34, 35, 36, CTRL + 13, 27, 32] {
            assert!(bindings.set(72, key).is_err(), "key {key}");
            assert_eq!(bindings, before);
        }
        bindings.set(65, CTRL + 0x76).unwrap();
        bindings.set(28, CTRL + 0x76).unwrap();
        assert_eq!(bindings.resolve(TEXT, CTRL + 0x76), Some(writing::SAVE_AS));
        assert_eq!(bindings.resolve(EDIT, CTRL + 0x76), Some(0x56));
        let before = bindings;
        for row in [66, 69, 70, 71] {
            assert!(bindings.set(row, CTRL + 0x76).is_err());
            assert_eq!(bindings, before);
        }
    }

    #[test]
    fn data_search_reveals_its_group_without_assigning_or_starting_cleanup() {
        let original = Bindings::default();
        let mut editor = Editor::new(original);
        assert_eq!(GROUPS[DATA_GROUP], "Данные");
        assert_eq!(VISIBLE_GROUPS, 10);
        for query in ["кэш диск", "ДАННЫЕ ОЧИСТКА", "кеш хранение"] {
            assert!(editor.control_key(0x4b));
            for character in query.chars() {
                editor.input(character);
            }
            assert_eq!(editor.matches, vec![72]);
            assert_eq!(editor.group, DATA_GROUP);
            assert_eq!(editor.visible_groups(), 4..14);
            editor.accept_match();
            assert_eq!(editor.focus, Control::Bind(72));
            assert_eq!(editor.listening, None);
            assert_eq!(editor.draft, original);
        }
        editor.select(0);
        editor.cycle_group(true);
        assert_eq!(editor.group, DATA_GROUP);
        assert_eq!(editor.visible_groups(), 4..14);
        editor.cycle_group(false);
        assert_eq!(editor.group, 0);
        assert_eq!(editor.visible_groups(), 0..10);
        assert_eq!(editor.draft, original);
    }

    #[test]
    fn data_assignment_preserves_v1_to_v7_and_clears_back_from_v8() {
        // Fixed pre-T22 presets, with explicit notification assignments
        // in v6 and the catalog assignment in v7. Appending Data must not widen or rewrite any old profile.
        let old_keys: [u16; 72] = [
            113, 114, 115, 77, 45, 36, 335, 69, 120, 119, 118, 117, 8, 65, 66, 84, 76, 83, 82, 82,
            83, 73, 85, 90, 89, 82, 71, 81, 86, 76, 68, 79, 88, 70, 116, 68, 80, 82, 83, 72, 87,
            66, 33, 34, 78, 76, 84, 48, 49, 50, 51, 83, 82, 340, 116, 339, 269, 326, 346, 345, 344,
            323, 342, 321, 334, 123, 376, 377, 378, 379, 375, 380,
        ];
        for (version, count) in [
            (1, 53),
            (2, 64),
            (3, 65),
            (4, 66),
            (5, 69),
            (6, 71),
            (7, 72),
        ] {
            let mut previous = format!("PNSHORT{version}").into_bytes();
            previous.extend(old_keys[..count].iter().flat_map(|key| key.to_le_bytes()));
            previous.extend_from_slice(&pianino_midi::project_file::sha256(&previous));
            let mut loaded = Bindings::decode(&previous).unwrap();
            assert_eq!(&loaded.0[..count], &old_keys[..count]);
            assert!(loaded.0[count..].iter().all(|&key| key == 0));
            assert_eq!(loaded.bytes(), previous);
            loaded.set(72, CTRL + 0x76).unwrap();
            let upgraded = loaded.bytes();
            assert!(upgraded.starts_with(b"PNSHORT8"));
            assert_eq!(upgraded.len(), 8 + 2 * 73 + 32);
            assert_eq!(Bindings::decode(&upgraded), Some(loaded));
            assert_eq!(&loaded.0[..count], &old_keys[..count]);
            for wrong_version in [b'6', b'7', b'9'] {
                let mut mislabeled = upgraded[..upgraded.len() - 32].to_vec();
                mislabeled[7] = wrong_version;
                mislabeled.extend_from_slice(&pianino_midi::project_file::sha256(&mislabeled));
                assert!(Bindings::decode(&mislabeled).is_none());
            }
            loaded.set(72, 0).unwrap();
            assert_eq!(loaded.bytes(), previous);
        }
    }

    #[test]
    fn extended_text_commands_are_scoped_and_opt_in() {
        let defaults = Bindings::default();
        let mut expanded = Bindings::extended();
        assert_eq!(&GROUPS[8..10], &["Текст нот", "Правка текста"]);
        assert_eq!(expanded.count(), P09_COUNT);
        assert_eq!(expanded.resolve(STUDIO, CTRL + 0x4e), Some(NEW));
        assert_eq!(expanded.resolve(TEXT, CTRL + 0x4e), None);
        assert_eq!(defaults.resolve(STUDIO, CTRL + 0x4e), None);
        assert_eq!(name(CTRL + 13), "Ctrl+Enter");
        assert!(name(13).is_empty());
        assert_eq!(expanded.resolve(NOTES, CTRL + 0x54), Some(writing::OPEN));
        assert_eq!(defaults.resolve(NOTES, CTRL + 0x54), None);
        assert_eq!(expanded.resolve(TEXT, CTRL + 0x54), None);
        for (key, command) in [
            (0x74, writing::PLAY),
            (CTRL + 0x53, writing::SAVE),
            (0x7b, writing::SAVE_AS),
            (CTRL + 13, writing::APPLY),
            (CTRL + 0x46, writing::FIND),
            (CTRL + 0x5a, writing::UNDO),
            (CTRL + 0x59, writing::REDO),
            (CTRL + 0x58, writing::CUT),
            (CTRL + 0x43, writing::COPY),
            (CTRL + 0x56, writing::PASTE),
            (CTRL + 0x41, writing::SELECT_ALL),
        ] {
            assert_eq!(expanded.resolve(TEXT, key), Some(command));
            assert_eq!(expanded.label(TEXT, command), name(key));
            assert_eq!(defaults.resolve(TEXT, key), None);
            assert_eq!(expanded.resolve(NOTES, key), None);
        }
        assert_eq!(expanded.resolve(MIDI, 0x74), Some(0x74));
        expanded.override_transport([5, 3, 4]);
        assert_eq!(expanded.resolve(STUDIO, 0x74), Some(START));
        assert_eq!(expanded.resolve(TEXT, 0x74), Some(writing::PLAY));
    }

    #[test]
    fn text_bindings_keep_typing_and_navigation_free() {
        let empty = Bindings::empty();
        for (i, action) in ACTIONS.iter().enumerate() {
            let mut b = empty;
            if action.scope != TEXT {
                assert!(b.set(i, CTRL + 13).is_err());
                assert_eq!(b, empty);
                continue;
            }
            let mut accepted = 0;
            for k in (1..512).chain([512, 0x270, u16::MAX]) {
                let allowed = matches!(k, 0x70..=0x87 | 0x170..=0x187 | 0x10d |
                                          0x130..=0x139 | 0x141..=0x15a);
                assert_eq!(b.set(i, k).is_ok(), allowed, "row {i}, key {k}");
                if allowed {
                    accepted += 1;
                    assert_eq!(b.resolve(TEXT, k), Some(action.command));
                    b.set(i, 0).unwrap();
                }
                assert_eq!(b, empty);
            }
            assert_eq!(accepted, 85);
        }
    }

    #[test]
    fn text_exchange_between_groups_requires_confirmation() {
        let initial = Bindings::extended();
        let mut e = Editor::new(initial);
        let edit = ACTIONS
            .iter()
            .position(|a| a.command == writing::COPY)
            .unwrap();
        let apply = ACTIONS
            .iter()
            .position(|a| a.command == writing::APPLY)
            .unwrap();
        e.select(9);
        assert!(e.rows().any(|i| i == edit));
        e.listening = Some(edit);
        e.bind(edit, CTRL + 13);
        assert_eq!(e.swap, Some(apply));
        assert_eq!(e.draft, initial);
        e.confirm_swap();
        assert_eq!(e.draft.resolve(TEXT, CTRL + 13), Some(writing::COPY));
        assert_eq!(e.draft.resolve(TEXT, CTRL + 0x43), Some(writing::APPLY));
        assert_eq!(e.draft.count(), P09_COUNT);
        assert_eq!(Bindings::decode(&e.draft.bytes()), Some(e.draft));
    }

    #[test]
    fn legacy_profile_keeps_hash_and_never_enables_text_implicitly() {
        // M1.28 extended profile, independent of the current ACTIONS list.
        let keys: [u16; 53] = [
            113, 114, 115, 77, 45, 36, 335, 69, 120, 119, 118, 117, 8, 65, 66, 84, 76, 83, 82, 82,
            83, 73, 85, 90, 89, 82, 71, 81, 86, 76, 68, 79, 88, 70, 116, 68, 80, 82, 83, 72, 87,
            66, 33, 34, 78, 76, 84, 48, 49, 50, 51, 83, 82,
        ];
        let mut old = b"PNSHORT1".to_vec();
        old.extend(keys.into_iter().flat_map(u16::to_le_bytes));
        old.extend([
            6, 140, 130, 178, 10, 62, 191, 247, 18, 177, 20, 247, 144, 133, 242, 95, 159, 116, 224,
            181, 151, 51, 33, 39, 85, 98, 230, 86, 16, 94, 137, 22,
        ]);
        let legacy = Bindings::decode(&old).unwrap();
        assert_eq!(&legacy.0[..53], &keys);
        assert_eq!(legacy.count(), 53);
        assert_eq!(legacy.bytes(), old);
        assert_eq!(legacy.resolve(NOTES, CTRL + 0x54), None);
        assert!((0..512).all(|k| legacy.resolve(TEXT, k).is_none()));
        for (i, action) in ACTIONS.iter().enumerate().skip(53) {
            let mut changed = legacy;
            let key = if action.key == 0 {
                CTRL + 0x7b
            } else {
                action.key
            };
            changed.set(i, key).unwrap();
            let upgraded = changed.bytes();
            let (magic, count) = if i < TEXT_COUNT {
                (b"PNSHORT2", TEXT_COUNT)
            } else if i < COMPOSITION_COUNT {
                (b"PNSHORT3", COMPOSITION_COUNT)
            } else if i < SAVE_AS_COUNT {
                (b"PNSHORT4", SAVE_AS_COUNT)
            } else if i < P09_COUNT {
                (b"PNSHORT5", P09_COUNT)
            } else if i < NOTIFICATION_COUNT {
                (b"PNSHORT6", NOTIFICATION_COUNT)
            } else if i < CATALOG_COUNT {
                (b"PNSHORT7", CATALOG_COUNT)
            } else {
                (b"PNSHORT8", COUNT)
            };
            assert!(upgraded.starts_with(magic));
            assert_eq!(upgraded.len(), 8 + count * 2 + 32);
            assert_eq!(Bindings::decode(&upgraded), Some(changed));
            changed.set(i, 0).unwrap();
            assert_eq!(changed.bytes(), old);
        }
        let mut version_two = Bindings::extended();
        version_two.0[SAVE_AS_COUNT..].fill(0);
        version_two.set(COMPOSITION_COUNT, 0).unwrap();
        version_two.set(TEXT_COUNT, 0).unwrap();
        let prior = version_two.bytes();
        let mut loaded = Bindings::decode(&prior).unwrap();
        assert!(prior.starts_with(b"PNSHORT2"));
        assert_eq!(loaded.resolve(STUDIO, CTRL + 0x4e), None);
        loaded.set(TEXT_COUNT, CTRL + 0x4e).unwrap();
        assert!(loaded.bytes().starts_with(b"PNSHORT3"));
        let version_three = loaded.bytes();
        loaded.set(TEXT_COUNT, 0).unwrap();
        assert_eq!(loaded.bytes(), prior);
        for mut data in [old, prior, version_three, Bindings::extended().bytes()] {
            // Valid checksum paired with the wrong version's length.
            data[7] = if data[7] == b'5' { b'4' } else { data[7] + 1 };
            data.truncate(data.len() - 32);
            data.extend_from_slice(&pianino_midi::project_file::sha256(&data));
            assert!(Bindings::decode(&data).is_none());
        }
        let mut invalid = legacy;
        invalid.0[53] = CTRL + 13;
        assert!(Bindings::decode(&invalid.bytes()).is_none());
        invalid.0[53] = 0;
        invalid.0[54] = 0x41;
        assert!(Bindings::decode(&invalid.bytes()).is_none());
    }
    #[test]
    fn save_as_round_trip_preserves_the_previous_composition_profile() {
        // Fixed M1.31 extended profile. A new action must not change any
        // existing assignment or start listening merely because it exists.
        let mut v3 = Bindings::extended();
        v3.0[SAVE_AS_COUNT..].fill(0);
        v3.set(COMPOSITION_COUNT, 0).unwrap();
        let previous = v3.bytes();
        assert_eq!(&previous[..8], b"PNSHORT3");
        assert_eq!(
            &previous[8 + 65 * 2..],
            &[
                78, 1, 20, 111, 16, 63, 191, 198, 223, 254, 111, 122, 218, 93, 47, 207, 84, 253,
                153, 3, 225, 206, 41, 34, 45, 160, 150, 0, 22, 88, 40, 134,
            ]
        );
        let mut editor = Editor::new(Bindings::decode(&previous).unwrap());
        assert_eq!(editor.draft.resolve(TEXT, 0x7b), None);
        assert_eq!(editor.draft.resolve(STUDIO, CTRL + 0x4e), Some(NEW));
        editor.select(8);
        let row = editor
            .rows()
            .find(|&i| ACTIONS[i].command == writing::SAVE_AS)
            .unwrap();
        assert_eq!(row, COMPOSITION_COUNT);
        for forbidden in [0x53, CTRL + 0x53] {
            editor.bind(row, forbidden);
            assert!(!editor.notice.is_empty());
            assert_eq!(editor.draft.bytes(), previous);
        }
        editor.bind(row, CTRL + 0x7b);
        let upgraded = editor.draft.bytes();
        assert_eq!(&upgraded[..8], b"PNSHORT4");
        let mut reopened = Bindings::decode(&upgraded).unwrap();
        assert_eq!(reopened.resolve(TEXT, CTRL + 0x7b), Some(writing::SAVE_AS));
        assert_eq!(
            reopened.caption(TEXT, writing::SAVE_AS, "Сохранить как…"),
            "Сохранить как…  Ctrl+F12"
        );
        assert_eq!(reopened.resolve(TEXT, CTRL + 0x53), Some(writing::SAVE));
        reopened.set(row, 0).unwrap();
        assert_eq!(reopened.bytes(), previous);
    }

    #[test]
    fn keyboard_navigation_capture_and_scope_conflicts() {
        let mut e = Editor::new(Bindings::default());
        assert!(e.hover.is_none());
        for g in 0..GROUPS.len() {
            e.select(g);
            assert!((1..=7).contains(&e.rows().count()));
        }
        e.select(0);
        e.listening = Some(0);
        e.bind(0, 0x72);
        assert!(e.notice.contains("Пауза"));
        assert_eq!(e.listening, Some(0));
        e.lost_focus();
        assert_eq!(e.listening, None);
        assert_eq!(e.draft, Bindings::default());
        e.bind(0, 0x41);
        assert_eq!(e.draft, Bindings::default());
        e.bind(0, CTRL + 0x41);
        assert_eq!(e.draft.resolve(STUDIO, CTRL + 0x41), Some(START));
        e.bind(0, 0);
        assert_eq!(e.draft.resolve(STUDIO, CTRL + 0x41), None);
        for key in [13, 16, 18, 27, 32, 46, 0x5b, 256, 512, 65535] {
            assert!(e.draft.set(0, key).is_err());
        }
        let mut b = Bindings::extended();
        assert_eq!(b.count(), P09_COUNT);
        for (i, a) in ACTIONS.iter().enumerate() {
            for scope in [
                STUDIO, HUD, MIDI, CAL, SOUND, LESSON, REVIEW, GAME, NOTES, EDIT, ARCHIVE, TEXT,
                ACAPELLA,
            ] {
                if a.scope & scope != 0 {
                    assert_eq!(b.resolve(scope, b.0[i]), (b.0[i] != 0).then_some(a.command));
                }
            }
        }
        b.override_transport([6, 4, 3]);
        assert_eq!(b.resolve(STUDIO, 0x75), Some(START));
        assert!(b.label(STUDIO, 0x75).is_empty());
        b.override_transport([0, 0, 0]);
        assert_eq!(b.resolve(STUDIO, 0x73), None);
        for ctrl in [
            Control::Cancel,
            Control::Save,
            Control::Swap,
            Control::Keep,
            Control::Group(0),
            Control::Clear(0),
            Control::Reset,
            Control::Extended,
            Control::Empty,
        ] {
            assert_ne!(e.focus, ctrl);
        }
    }
    #[test]
    fn swapping_transport_needs_confirmation_and_keeps_the_original_until_save() {
        let active = Bindings::default();
        let mut e = Editor::new(active);
        for cancel in [Editor::cancel_capture, Editor::lost_focus] {
            e.listening = Some(1);
            e.bind(1, 0x73);
            assert_eq!(e.swap, Some(2));
            assert!(e.notice.contains("Стоп") && e.notice.contains("Пауза"));
            assert_eq!(e.draft, active);
            cancel(&mut e);
            e.confirm_swap();
            assert_eq!((e.listening, e.swap), (None, None));
            assert_eq!(e.draft, active);
        }
        e.listening = Some(1);
        e.bind(1, 0x73);
        e.confirm_swap();
        assert_eq!(e.draft.count(), 3);
        assert_eq!(&e.draft.0[..3], &[0x71, 0x73, 0x72]);
        assert_eq!(e.focus, Control::Bind(1));
        for scope in [STUDIO, HUD, GAME, SOUND, NOTES, EDIT, ARCHIVE, MIDI] {
            assert_eq!(e.draft.resolve(scope, 0x73), Some(PAUSE));
        }
        for scope in [CAL, LESSON, REVIEW] {
            assert_eq!(e.draft.resolve(scope, 0x73), None);
        }
        assert_eq!(e.draft.resolve(CAL, 0x72), Some(STOP));
        assert_eq!(active.resolve(STUDIO, 0x72), Some(PAUSE));
        assert_eq!(Bindings::decode(&e.draft.bytes()), Some(e.draft));
        // Capturing a different key invalidates the proposed exchange.
        e.listening = Some(1);
        e.bind(1, 0x72);
        e.bind(1, CTRL + 0x41);
        e.confirm_swap();
        assert_eq!(&e.draft.0[..3], &[0x71, CTRL + 0x41, 0x72]);
    }
    #[test]
    fn exchange_checks_both_scopes_and_never_unassigns_another_action() {
        let mut multi = Bindings::extended();
        multi.set(15, 0x78).unwrap(); // F9 in both Studio and Majestic
        for (draft, row, key) in [
            (Bindings::default(), 8, 0x72),  // no old key to exchange
            (Bindings::extended(), 3, 0x72), // Pause cannot take M
            (Bindings::extended(), 1, 0x4d), // nor receive M directly
            (multi, 1, 0x78),                // two owners in the incoming direction
            (multi, 8, 0x72),                // third owner in the return direction
        ] {
            let mut e = Editor::new(draft);
            e.listening = Some(row);
            e.bind(row, key);
            assert!(e.swap.is_none() && !e.notice.is_empty());
            e.confirm_swap();
            assert_eq!(e.draft, draft);
        }
        let mut e = Editor::new(multi);
        e.listening = Some(8);
        e.bind(8, 0x77); // F8 and F9 in Studio only
        assert_eq!(e.swap, Some(9));
        e.confirm_swap();
        assert_eq!(e.draft.resolve(GAME, 0x78), Some(0x54));
        assert_eq!(e.draft.resolve(STUDIO, 0x78), Some(0x77));
    }
    #[test]
    fn stable_profile_restarts_corruption_and_failed_save() {
        let dir = std::env::temp_dir().join(format!("pianino-shortcuts-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("клавиши.v1");
        assert_eq!(load(&path).unwrap(), Bindings::default());
        for v in [Bindings::extended(), Bindings::empty(), Bindings::default()] {
            save(&path, &v).unwrap();
            assert_eq!(load(&path).unwrap(), v);
            let mut bytes = v.bytes();
            for i in 0..bytes.len() {
                bytes[i] ^= 1;
                assert_eq!(Bindings::decode(&bytes), None);
                bytes[i] ^= 1;
            }
        }
        let mut duplicate = Bindings::default();
        duplicate.0[0] = duplicate.0[1];
        assert!(Bindings::decode(&duplicate.bytes()).is_none());
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        fs::write(&tmp, b"not ours").unwrap();
        assert!(save(&path, &Bindings::empty()).is_err());
        assert_eq!(fs::read(&tmp).unwrap(), b"not ours");
        assert_eq!(load(&path).unwrap(), Bindings::default());
        fs::remove_file(tmp).unwrap();
        fs::write(&path, b"broken").unwrap();
        assert!(load(&path).is_err());
        save(&path, &Bindings::empty()).unwrap();
        assert_eq!(fs::read(path.with_extension("damaged")).unwrap(), b"broken");
        fs::remove_dir_all(dir).unwrap();
    }
}
