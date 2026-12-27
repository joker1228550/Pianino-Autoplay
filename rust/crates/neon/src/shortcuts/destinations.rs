//! K01 addresses existing screens. No destination is an execution command.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Assist,
    Learning,
    Game,
    Versions,
    Sound,
    Notes,
    Tracks,
    Library,
    MidiCatalog,
    NoteCatalog,
    Import,
    LegacyImport,
    Recognition,
    Models,
    Settings,
    NotificationCenter,
    NotificationSettings,
    Data,
}

pub struct DestinationInfo {
    pub destination: Destination,
    pub id: &'static str,
    pub title: &'static str,
    pub path: &'static str,
    pub description: &'static str,
    pub aliases: &'static str,
}

pub const DESTINATIONS: &[DestinationInfo] = &[
    DestinationInfo {
        destination: Destination::Assist,
        id: "assist",
        title: "Полуавтоматическая помощь",
        path: "Студия → Полуавтоматически → Настроить помощь",
        description: "Профиль, сложность и партия. Подготовка применяется отдельной кнопкой.",
        aliases: "assist полуавтомат полуавтоматический полуавтоматически помощь сложность адаптивный профиль навыка",
    },
    DestinationInfo {
        destination: Destination::Learning,
        id: "learning",
        title: "Обучение",
        path: "Обучение → Упражнения и разбор",
        description: "Выбор упражнения и просмотр результата. Исполнение запускается отдельно.",
        aliases: "обучение учиться тренировка упражнение фрагмент повтор такта разбор история рекорды",
    },
    DestinationInfo {
        destination: Destination::Game,
        id: "game",
        title: "Подготовка игры и вокала",
        path: "Студия → Подготовка к игре → Окно и акапелла",
        description: "Выбор окна, вокала и выхода. Игра и голос здесь не запускаются.",
        aliases: "игра majestic окно игры mp3 мп3 вокал голос акапелла микрофон кабель выход вокала",
    },
    DestinationInfo {
        destination: Destination::Versions,
        id: "versions",
        title: "Версии и восстановление",
        path: "Студия → Версии и восстановление",
        description: "Список копий и продолжение работы. Восстановление подтверждается отдельно.",
        aliases: "версии версия восстановление восстановить продолжить работу защитная копия сеанс",
    },
    DestinationInfo {
        destination: Destination::Sound,
        id: "sound",
        title: "Звучание",
        path: "Настройки → Звук приложения и MIDI-выход",
        description: "Звучание, устройство и версия партии. Прослушивание и применение — отдельно.",
        aliases: "звук звучание аудиовыход midi выход миди выход громкость инструмент wav",
    },
    DestinationInfo {
        destination: Destination::Notes,
        id: "notes",
        title: "Ноты и источник",
        path: "Студия → Ноты и источник",
        description: "Исходные ноты, правки и текст. Открытие не изменяет и не проигрывает партию.",
        aliases: "ноты источник правки редактор текст исходник экспорт миди",
    },
    DestinationInfo {
        destination: Destination::Tracks,
        id: "tracks",
        title: "Дорожки и варианты",
        path: "Студия → Ноты → Дорожки",
        description: "Состав партии и варианты. Изменения применяются явной командой.",
        aliases: "дорожки каналы микшер варианты партия треки",
    },
    DestinationInfo {
        destination: Destination::Library,
        id: "library",
        title: "Моя музыка",
        path: "Студия → Моя музыка",
        description: "Библиотека и подборки. Выбор записи не запускает воспроизведение.",
        aliases: "моя музыка библиотека подборки избранное композиции плейлист",
    },
    DestinationInfo {
        destination: Destination::MidiCatalog,
        id: "midi-catalog",
        title: "Каталог MIDI",
        path: "Каталог MIDI",
        description: "Поиск и карточки MIDI. Загрузка и прослушивание требуют отдельной команды.",
        aliases: "каталог midi миди источники online sequencer",
    },
    DestinationInfo {
        destination: Destination::NoteCatalog,
        id: "note-catalog",
        title: "Каталог нот",
        path: "Каталог нот",
        description: "Каталог текстовых нот. Выбор карточки не заменяет текущую композицию.",
        aliases: "каталог нот текст virtual piano виртуальное пианино",
    },
    DestinationInfo {
        destination: Destination::Import,
        id: "import",
        title: "Импорт файлов и папок",
        path: "Импорт → Открыть и добавить файлы",
        description: "Выбор способа добавления. Файл, папка и ZIP открываются отдельной командой.",
        aliases: "импорт открыть добавить файл папка zip архив txt autoplay pianino новая партия",
    },
    DestinationInfo {
        destination: Destination::LegacyImport,
        id: "legacy-import",
        title: "Перенос прежней программы",
        path: "Импорт → Из прежней программы",
        description: "Выбор прежней установки и отдельной копии. Проверка и перенос запускаются отдельно.",
        aliases: "перенос миграция старая прежняя программа установка legacy старые данные резервные копии",
    },
    DestinationInfo {
        destination: Destination::Recognition,
        id: "recognition",
        title: "Аудио → MIDI",
        path: "Аудио → MIDI → Задачи и результаты",
        description: "Новая задача, очередь и результаты. Запись выбирается и распознаётся отдельно.",
        aliases: "аудио midi миди распознавание транскрипция очередь задачи запись wav mp3 flac ogg audio transcription",
    },
    DestinationInfo {
        destination: Destination::Models,
        id: "recognition-models",
        title: "Модели распознавания",
        path: "Аудио → MIDI → Модели распознавания",
        description: "Проверка и выбор модели. Загрузка, установка и применение требуют отдельной команды.",
        aliases: "модели модель распознавания движок basic pitch dettato weights model",
    },
    DestinationInfo {
        destination: Destination::Settings,
        id: "settings",
        title: "Настройки приложения",
        path: "Настройки → Разделы",
        description: "Выбор раздела настроек. Значения меняются только в соответствующем редакторе.",
        aliases: "настройки приложения параметры разделы settings",
    },
    DestinationInfo {
        destination: Destination::NotificationCenter,
        id: "notification-center",
        title: "Центр уведомлений",
        path: "Колокольчик → Центр уведомлений",
        description: "История событий и непрочитанные сообщения. Очистка подтверждается отдельно.",
        aliases: "уведомления события сообщения непрочитанные колокольчик notification center",
    },
    DestinationInfo {
        destination: Destination::NotificationSettings,
        id: "notification-settings",
        title: "Настройки уведомлений",
        path: "Настройки → Уведомления",
        description: "Категории, всплывающие сообщения и звуковой сигнал. Черновик применяется после сохранения.",
        aliases: "уведомления настройки всплывающие сообщения категории сигнал notification settings",
    },
    DestinationInfo {
        destination: Destination::Data,
        id: "data",
        title: "Данные и место",
        path: "Настройки → Библиотека и данные",
        description: "Обзор выбранного профиля и кэша. Расчёт и очистка запускаются отдельными командами.",
        aliases: "данные папки размер диск кэш кеш очистка хранение профиль место",
    },
];

impl Destination {
    pub fn info(self) -> &'static DestinationInfo {
        DESTINATIONS
            .iter()
            .find(|item| item.destination == self)
            .expect("closed search destination")
    }
}

/// A complete visible screen title wins the initial selection over an
/// incidental word in another tool's aliases. Keep every match available
/// for cycling and keep the saved command catalog order unchanged.
pub(super) fn exact_title(query: &str) -> Option<Destination> {
    fn words(value: &str) -> Vec<String> {
        let mut words: Vec<_> = value
            .to_lowercase()
            .replace('ё', "е")
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        words.sort();
        words
    }
    let query = words(query);
    (!query.is_empty())
        .then(|| {
            DESTINATIONS
                .iter()
                .find(|info| words(info.title) == query)
                .map(|info| info.destination)
        })
        .flatten()
}

/// A command result opens its containing screen. Its original shortcut
/// remains an independent secondary action in the same editor.
pub fn binding_destination(index: usize) -> Option<Destination> {
    let action = ACTIONS.get(index)?;
    if matches!(action.command, START | PAUSE | STOP) || action.scope == MIDI {
        return None;
    }
    if action.command == CATALOG {
        return Some(Destination::MidiCatalog);
    }
    // These global commands intentionally share scopes with game controls;
    // their concrete identity must win before any containing-scope match.
    match action.command {
        NOTIFICATIONS => return Some(Destination::NotificationCenter),
        NOTIFICATION_SETTINGS => return Some(Destination::NotificationSettings),
        DATA => return Some(Destination::Data),
        FILE | NEW => return Some(Destination::Import),
        _ => {}
    }
    if action.scope & ACAPELLA != 0 || action.scope == GAME {
        return Some(Destination::Game);
    }
    if action.scope == SOUND {
        return Some(Destination::Sound);
    }
    if action.scope & (NOTES | EDIT | TEXT | ARCHIVE) != 0 {
        return Some(Destination::Notes);
    }
    if action.scope & (LESSON | REVIEW) != 0 {
        return Some(Destination::Learning);
    }
    if action.scope == STUDIO {
        match action.command {
            0x45 => Some(Destination::Notes),
            0x78 => Some(Destination::Game),
            0x77 => Some(Destination::Sound),
            _ => None,
        }
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn results(query: &str) -> Vec<Destination> {
        let mut editor = Editor::new(Bindings::default());
        editor.find();
        assert!(editor.replace_query(query));
        let count = editor.match_count();
        (0..count)
            .filter_map(|_| {
                let selected = editor.selected_destination();
                editor.cycle(false);
                selected
            })
            .collect()
    }

    #[test]
    fn approved_russian_queries_find_existing_screens_without_changing_bindings() {
        for (query, destination) in [
            ("Assist", Destination::Assist),
            ("полуавтомат", Destination::Assist),
            ("помощь", Destination::Assist),
            ("обучение", Destination::Learning),
            ("окно игры", Destination::Game),
            ("вокал", Destination::Game),
            ("MP3", Destination::Game),
            ("версии", Destination::Versions),
            ("звук", Destination::Sound),
            ("ноты источник", Destination::Notes),
            ("дорожки", Destination::Tracks),
            ("моя музыка", Destination::Library),
            ("каталог MIDI", Destination::MidiCatalog),
            ("каталог нот", Destination::NoteCatalog),
            ("файл папка", Destination::Import),
            ("ZIP", Destination::Import),
            ("старые данные", Destination::LegacyImport),
            ("миграция", Destination::LegacyImport),
            ("очередь распознавание", Destination::Recognition),
            ("аудио MIDI", Destination::Recognition),
            ("модели", Destination::Models),
            ("Dettato", Destination::Models),
            ("настройки приложения", Destination::Settings),
            ("центр уведомлений", Destination::NotificationCenter),
            ("всплывающие сообщения", Destination::NotificationSettings),
        ] {
            assert!(results(query).contains(&destination), "{query}");
        }
        let mut editor = Editor::new(Bindings::extended());
        let bindings = editor.draft;
        editor.find();
        assert!(editor.replace_query("вокал"));
        for _ in 0..editor.match_count() {
            let _ = editor.selected_destination();
            editor.cycle(false);
        }
        assert_eq!(editor.draft, bindings);
        assert!(!editor.can_undo());
        assert!(editor.listening.is_none());
    }

    #[test]
    fn navigation_does_not_relabel_execution_or_calibration_as_a_quiet_destination() {
        for (index, action) in ACTIONS.iter().enumerate() {
            if matches!(action.command, START | PAUSE | STOP) || action.scope == CAL {
                assert_eq!(binding_destination(index), None, "{}", action.name);
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        for info in DESTINATIONS {
            assert!(ids.insert(info.id));
            assert!(!info.path.is_empty() && !info.description.is_empty());
            assert_eq!(info.destination.info().id, info.id);
        }
    }

    #[test]
    fn missing_tool_queries_select_the_actual_tool_instead_of_a_diagnostic_report() {
        for (query, destination) in [
            ("очередь распознавание", Destination::Recognition),
            ("аудио MIDI", Destination::Recognition),
            ("MIDI аудио", Destination::Recognition),
            ("модели распознавания", Destination::Models),
            ("миграция", Destination::LegacyImport),
            ("настройки приложения", Destination::Settings),
            ("центр уведомлений", Destination::NotificationCenter),
            ("настройки уведомлений", Destination::NotificationSettings),
            ("данные", Destination::Data),
            ("открыть файл", Destination::Import),
        ] {
            let mut editor = Editor::new(Bindings::default());
            editor.find();
            assert!(editor.replace_query(query));
            assert_eq!(editor.selected_destination(), Some(destination), "{query}");
            assert!(editor.selected_setting().is_none(), "{query}");
            assert!(editor.listening.is_none());
            assert!(!editor.can_undo());
            assert_eq!(editor.draft, Bindings::default());
        }
    }

    #[test]
    fn clearing_navigation_query_restores_categories_and_keeps_binding_draft() {
        let mut editor = Editor::new(Bindings::default());
        editor.replace(Bindings::extended());
        let bindings = editor.draft;
        editor.find();
        assert!(editor.replace_query("версии"));
        assert_eq!(editor.selected_destination(), Some(Destination::Versions));
        editor.clear_search();
        assert!(editor.query.is_empty());
        assert_eq!(editor.matches, (0..COUNT).collect::<Vec<_>>());
        assert_eq!(editor.destination_match_count(), 0);
        assert_eq!(editor.draft, bindings);
        assert!(editor.can_undo());
        assert_eq!(editor.focus, Control::Find);
    }

    #[test]
    fn leaving_find_restores_the_exact_binding_focus_and_group_view() {
        let mut editor = Editor::new(Bindings::extended());
        editor.select(GROUPS.len() - 1);
        let row = editor.rows().last().unwrap();
        editor.focus = Control::Bind(row);
        let before = (editor.group, editor.focus, editor.visible_groups());
        let bindings = editor.draft;
        editor.find();
        assert!(editor.replace_query("ноты источник"));
        for _ in 0..editor.match_count() {
            editor.cycle(false);
        }
        editor.leave_search();
        assert_eq!(
            (editor.group, editor.focus, editor.visible_groups()),
            before
        );
        assert_eq!(editor.draft, bindings);
        assert!(editor.listening.is_none() && !editor.can_undo());
    }

    #[test]
    fn search_hint_respects_a_saved_ctrl_k_owner_without_removing_mouse_entry() {
        let bindings = Bindings::default();
        assert!(search_hint(&bindings).contains("Ctrl+K"));
        let mut assigned = bindings;
        assigned.set(0, CTRL | 0x4b).unwrap();
        let restored = Bindings::decode(&assigned.bytes()).unwrap();
        assert_eq!(restored.resolve(STUDIO, CTRL | 0x4b), Some(START));
        assert!(!main_search(&restored, STUDIO, CTRL | 0x4b));
        assert_eq!(search_hint(&restored), "Команды и настройки");
        assert_eq!(restored, assigned);
    }
}
