//! First-level score actions delegate to existing document and editor owners.
//! Applied edits may be saved or inspected without relaxing the switch guard.
use super::*;

const FOCUS_BASE: usize = 0x6800;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Notes,
    Keys,
    Wave,
    Tracks,
    Roll,
    Save,
    New,
    Adapt,
    Library,
    Versions,
}

impl Action {
    pub(crate) const ALL: [Self; 10] = [
        Self::Notes,
        Self::Keys,
        Self::Wave,
        Self::Tracks,
        Self::Roll,
        Self::Save,
        Self::New,
        Self::Adapt,
        Self::Library,
        Self::Versions,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Notes => "studio.source",
            Self::Keys => "studio.keys",
            Self::Wave => "studio.wave",
            Self::Tracks => "studio.tracks",
            Self::Roll => "studio.editor",
            Self::Save => "studio.save",
            Self::New => "studio.new",
            Self::Adapt => "studio.game",
            Self::Library => "studio.music",
            Self::Versions => "studio.versions",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Notes => "Ноты",
            Self::Keys => "Клавиши",
            Self::Wave => "Волна",
            Self::Tracks => "Дорожки",
            Self::Roll => "Редактор",
            Self::Save => "Сохранить",
            Self::New => "+ Новая",
            Self::Adapt => "Majestic",
            Self::Library => "Музыка",
            Self::Versions => "Версии",
        }
    }

    pub(crate) fn compact_label(self) -> &'static str {
        match self {
            Self::Save => "Сохран.",
            Self::Roll => "Редакт.",
            _ => self.label(),
        }
    }

    pub(crate) fn help(self, app: &App) -> &'static str {
        if listening_view(app) {
            return match self {
                Self::Notes => "Показать ноты, не открывая редактор и не прерывая звук",
                Self::Keys => "Показать клавиши, не прерывая звук",
                Self::Wave if app.workspace_wave.cached_for(app) => {
                    "Показать уже измеренную PCM-волну без повторного анализа"
                }
                Self::Wave if app.workspace_wave.wave() => "Вернуться к нотам",
                Self::Wave => "Остановите прослушивание для первого измерения PCM",
                _ => "Остановите прослушивание, чтобы открыть инструмент.",
            };
        }
        if !available(app) {
            return "Завершите текущую операцию или остановите воспроизведение.";
        }
        match self {
            Self::Notes if app.workspace_wave.wave() || app.workspace_wave.keys() => {
                "Вернуться к обычной партитуре без открытия редактора"
            }
            Self::Notes => "Разбор нот текущей партии",
            Self::Keys if app.workspace_wave.keys() => {
                "Подписи клавиш включены; нажмите для обычной партитуры"
            }
            Self::Keys => "Показать соответствия нот и клавиш текущей раскладки",
            Self::Wave if app.workspace_wave.wave() => {
                "Вернуться к нотам; отменить незавершённый анализ"
            }
            Self::Wave if !app.player.waveform_available() => {
                "Нужна обычная локальная партия, без внешнего MIDI-выхода"
            }
            Self::Wave if app.workspace_wave.cached_for(app) => {
                "Показать измеренную PCM-волну текущей партии без повторного синтеза"
            }
            Self::Wave => {
                "Измерить реальную стерео PCM-волну текущего локального синтезатора, без воспроизведения"
            }
            Self::Tracks if !app.book.has_tracks() => "Нет доступных MIDI-дорожек",
            Self::Tracks => "Дорожки, перенос октавы и неразрушающее микширование",
            Self::Roll => "Открыть пианоролл текущей ноты; применить или отменить правки",
            Self::Save if app.book.saved && !app.book.dirty() => "Проект уже сохранён",
            Self::Save => "Сохранить проект .pianino, не заменяя исходный MIDI",
            Self::New if app.book.dirty() => "Сначала сохраните текущий проект",
            Self::New => "Создать новую буквенную партию",
            Self::Adapt => "Проверка и адаптация партии под Majestic без запуска игры",
            Self::Library => "Открыть Мою музыку; текущая композиция не заменяется автоматически",
            Self::Versions => "Открыть историю версий",
        }
    }

    /// The normal score button opens analysis only when it is an actual
    /// idle editor route. Retained UIA invokes must not cross that change
    /// of authority when playback starts/stops or a presentation changes.
    pub(crate) fn identity(self, app: &App) -> &'static str {
        match self {
            Self::Notes
                if listening_view(app)
                    || app.workspace_wave.wave()
                    || app.workspace_wave.keys() =>
            {
                "score-view-notes"
            }
            Self::Notes => "score-editor-notes",
            Self::Wave if app.workspace_wave.wave() => "score-wave-close",
            Self::Wave if app.workspace_wave.cached_for(app) => "score-wave-cached",
            Self::Wave => "score-wave-measure",
            _ => "",
        }
    }

    pub(crate) fn focus(self) -> usize {
        FOCUS_BASE + Self::ALL.iter().position(|&action| action == self).unwrap()
    }

    pub(crate) fn from_focus(focus: usize) -> Option<Self> {
        Self::ALL.get(focus.checked_sub(FOCUS_BASE)?).copied()
    }
}

pub(crate) fn visible(app: &App) -> bool {
    music::quick::visible(app)
}

fn available(app: &App) -> bool {
    visible(app)
        && source::available(app)
        && !app.player.read().0.busy()
        && !app.workspace_assist.preparing()
        && !app.workspace_assist.choosing()
        && !app.workspace_assist.visiting()
        && app.quick_music.can_open()
        && !app.quick_music.more
        && app.quick_music.edit_kind().is_none()
        && app.audition.is_none()
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && app.book.pending_kind().is_none()
        && !app.staged()
        && !notice_bridge::performing(app)
}

fn listening_view(app: &App) -> bool {
    visible(app)
        && super::listening_navigation(app)
        && app.book.pending_kind().is_none()
        && matches!(app.player.read().0, Phase::Playing | Phase::Paused)
}

pub(crate) fn enabled(app: &App, action: Action) -> bool {
    if listening_view(app) {
        return match action {
            Action::Notes | Action::Keys => true,
            Action::Wave => app.workspace_wave.wave() || app.workspace_wave.cached_for(app),
            _ => false,
        };
    }
    available(app)
        && match action {
            Action::Tracks => app.book.has_tracks(),
            Action::Wave => app.workspace_wave.wave() || app.player.waveform_available(),
            Action::New => !app.book.dirty(),
            Action::Save => !app.book.saved || app.book.dirty(),
            Action::Adapt => game::entry_available(app),
            _ => true,
        }
}

pub(in crate::win) fn activate(hwnd: Handle, app: &mut App, action: Action) -> bool {
    if !super::enabled(hwnd) || !client_layout(hwnd).score_bar(app) || !enabled(app, action) {
        return false;
    }
    accessibility::product_focus();
    app.focus = None;
    let view_only = listening_view(app);
    if !view_only {
        app.hud_error = None;
    }
    let success = match action {
        Action::Notes if view_only || app.workspace_wave.wave() || app.workspace_wave.keys() => {
            app.workspace_wave.show_notes(hwnd);
            true
        }
        Action::Notes => {
            source::handle(hwnd, app, 0x45);
            app.book.open
        }
        Action::Keys => {
            app.workspace_wave.toggle_keys(hwnd);
            true
        }
        Action::Wave => wave::toggle(hwnd, app),
        Action::Tracks => {
            source::handle(hwnd, app, 0x45);
            source::handle(hwnd, app, crate::notes::tracks::OPEN);
            app.book.rack.is_some()
        }
        Action::Roll => {
            source::handle(hwnd, app, 0x45);
            source::handle(hwnd, app, 0x45);
            piano_edit::open(hwnd, app);
            app.piano_edit.is_some()
        }
        Action::Save => match app.book.save() {
            Ok(()) => {
                notice_bridge::emit(
                    hwnd,
                    app,
                    pianino_neon::notifications::Event::new(
                        pianino_neon::notifications::Category::Results,
                        "Студия",
                        "Проект .pianino сохранён. Исходный файл не заменён.",
                    ),
                );
                true
            }
            Err(error) => {
                app.hud_error = Some(error.into());
                false
            }
        },
        Action::New => {
            document::create(hwnd, app);
            app.book.text.is_some()
        }
        Action::Adapt => {
            game::open(hwnd, app);
            app.game.open
        }
        Action::Library => {
            music::open(hwnd, app);
            app.music.is_some()
        }
        Action::Versions => {
            versions::open(hwnd, app);
            app.history.panel.is_some()
        }
    };
    invalidate(hwnd);
    success
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_actions_have_distinct_stable_id_and_focus() {
        for (i, action) in Action::ALL.into_iter().enumerate() {
            assert_eq!(Action::from_focus(action.focus()), Some(action));
            assert!(Action::ALL[i + 1..].iter().all(|a| a.id() != action.id()));
        }
        assert_eq!(Action::from_focus(FOCUS_BASE - 1), None);
        assert_eq!(Action::from_focus(FOCUS_BASE + Action::ALL.len()), None);
    }
}
