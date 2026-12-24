//! Opt-in native navigation shell. Existing command owners remain authoritative.
//! The shell does not open an audio stream, inject game input or invent progress.
use super::*;
pub(crate) mod assist;
pub(crate) mod import_page;
pub(crate) mod readiness;
pub(crate) mod score;
pub(crate) mod target;
pub(crate) mod wave;
use crate::accessibility::Bounds;
use crate::catalog::SourceId;
use std::cell::Cell;

thread_local! {
    static OWNER: Cell<Handle> = const { Cell::new(0) };
    static LAST: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetCapture() -> Handle;
    fn ScreenToClient(hwnd: Handle, point: *mut i32) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Studio,
    Music,
    Midi,
    Notes,
    Import,
    Recognition,
    Preview,
    Training,
    Overlay,
    Settings,
    Help,
}
impl Page {
    pub(crate) const ALL: [Self; 11] = [
        Self::Studio,
        Self::Music,
        Self::Midi,
        Self::Notes,
        Self::Import,
        Self::Recognition,
        Self::Preview,
        Self::Training,
        Self::Overlay,
        Self::Settings,
        Self::Help,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Studio => "Студия",
            Self::Music => "Моя музыка",
            Self::Midi => "Каталог MIDI",
            Self::Notes => "Каталог нот",
            Self::Import => "Импорт",
            Self::Recognition => "YouTube → MIDI",
            Self::Preview => "Предпросмотр",
            Self::Training => "Обучение",
            Self::Overlay => "Оверлей",
            Self::Settings => "Настройки",
            Self::Help => "Помощь",
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Studio => "workspace.studio",
            Self::Music => "workspace.music",
            Self::Midi => "workspace.midi",
            Self::Notes => "workspace.notes",
            Self::Import => "workspace.import",
            Self::Recognition => "workspace.recognition",
            Self::Preview => "workspace.preview",
            Self::Training => "workspace.training",
            Self::Overlay => "workspace.overlay",
            Self::Settings => "workspace.settings",
            Self::Help => "workspace.help",
        }
    }
    fn landing(self) -> Option<import_page::Action> {
        use import_page::Action;
        Some(match self {
            Self::Import => Action::MidiFile,
            Self::Recognition => Action::RecognitionQueue,
            Self::Preview => Action::Sound,
            Self::Training => Action::Assist,
            Self::Overlay => Action::OverlayEdit,
            Self::Help => Action::Instructions,
            _ => return None,
        })
    }

    pub(crate) fn index(self) -> usize {
        Self::ALL.iter().position(|&p| p == self).unwrap()
    }
    pub(crate) fn y(self, compact: bool) -> i32 {
        let i = self.index() as i32;
        let (start, step, gap) = if compact { (74, 38, 16) } else { (88, 45, 20) };
        start + i * step + if i >= 4 { gap } else { 0 } + if i >= 9 { gap } else { 0 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StudioAction {
    Automatic,
    Assist,
    Manual,
    Chords,
    Window,
    Vocal,
    VocalFile,
    Register,
    Output,
    Voice,
    CableTest,
    GamePlay,
    Level(assist::Level),
    CancelAssist,
    Lesson,
    SkillTest,
    ExitAssist,
}
impl StudioAction {
    const FOCUS_BASE: usize = 0x6900;
    pub(crate) const HOVER_COUNT: usize =
        Self::MAIN.len() + Self::LEVELS.len() + Self::TRAINING.len() + 1;

    pub(crate) fn hover_index(self) -> usize {
        self.focus() - Self::FOCUS_BASE
    }

    pub(crate) fn from_hover_index(index: usize) -> Option<Self> {
        (index < Self::HOVER_COUNT)
            .then(|| Self::from_focus(Self::FOCUS_BASE + index))
            .flatten()
    }
    pub(crate) const MODE_COUNT: usize = 6;
    pub(crate) const MAIN: [Self; 11] = [
        Self::Automatic,
        Self::Assist,
        Self::Manual,
        Self::Chords,
        Self::Window,
        Self::GamePlay,
        Self::VocalFile,
        Self::Vocal,
        Self::Output,
        Self::Voice,
        Self::CableTest,
    ];
    pub(crate) const UNLINKED: [Self; 11] = {
        let mut actions = Self::MAIN;
        actions[Self::MODE_COUNT] = Self::Register;
        actions
    };
    pub(crate) fn is_main(actions: &[Self]) -> bool {
        actions == Self::MAIN.as_slice() || actions == Self::UNLINKED.as_slice()
    }
    const LEVELS: [Self; 6] = [
        Self::Level(assist::Level::Beginner),
        Self::Level(assist::Level::Easy),
        Self::Level(assist::Level::Medium),
        Self::Level(assist::Level::Hard),
        Self::Level(assist::Level::Expert),
        Self::CancelAssist,
    ];
    const WAITING: [Self; 1] = [Self::CancelAssist];
    const TRAINING: [Self; 3] = [Self::Lesson, Self::SkillTest, Self::ExitAssist];

    pub(crate) fn actions(app: &App) -> &'static [Self] {
        if app.workspace_assist.visiting() {
            &Self::TRAINING
        } else if app.workspace_assist.preparing() {
            &Self::WAITING
        } else if app.workspace_assist.choosing() {
            &Self::LEVELS
        } else if app.music_link.is_none() {
            &Self::UNLINKED
        } else {
            &Self::MAIN
        }
    }

    fn focus_actions() -> impl Iterator<Item = Self> {
        Self::MAIN
            .into_iter()
            .filter(|&action| action != Self::Chords)
            .chain(Self::LEVELS)
            .chain(Self::TRAINING)
            .chain([Self::Chords, Self::Register])
    }

    pub(crate) fn focus(self) -> usize {
        Self::FOCUS_BASE
            + Self::focus_actions()
                .position(|action| action == self)
                .unwrap()
    }

    pub(crate) fn from_focus(focus: usize) -> Option<Self> {
        Self::focus_actions().nth(focus.checked_sub(Self::FOCUS_BASE)?)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Автоматический",
            Self::Assist => "Полуавто · Assist",
            Self::Manual => "Ручной",
            Self::Chords => "По аккордам",
            Self::Window => "Выбрать окно игры",
            Self::Vocal => "Акапелла и звук",
            Self::VocalFile => "Добавить или заменить вокал",
            Self::Register => "Добавить текущую композицию в библиотеку",
            Self::Output => "Аудиовыход",
            Self::Voice => "Клавиша микрофона",
            Self::CableTest => "Тест звука",
            Self::GamePlay => "Играть в игре",
            Self::Level(level) => level.label(),
            Self::CancelAssist => "Отмена",
            Self::Lesson => "Обучение и разбор",
            Self::SkillTest => "Проверка навыков",
            Self::ExitAssist => "Выйти из Assist",
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Automatic => "workspace.auto",
            Self::Assist => "workspace.assist",
            Self::Manual => "workspace.manual",
            Self::Chords => "workspace.chords",
            Self::Window => "workspace.window",
            Self::Vocal => "workspace.vocal",
            Self::VocalFile => "workspace.vocal-file",
            Self::Register => "workspace.register-current",
            Self::Output => "workspace.output",
            Self::Voice => "workspace.voice",
            Self::CableTest => "workspace.cable-test",
            Self::GamePlay => "workspace.play-game",
            Self::Level(level) => level.id(),
            Self::CancelAssist => "workspace.assist.cancel",
            Self::Lesson => "workspace.assist.lesson",
            Self::SkillTest => "workspace.assist.test",
            Self::ExitAssist => "workspace.assist.exit",
        }
    }

    pub(crate) fn help(self) -> &'static str {
        match self {
            Self::Automatic => "Настроить автоматическое исполнение, без запуска",
            Self::Assist => "Локальный полуавтомат Assist: обучение, без игрового ввода",
            Self::Manual => {
                "Открыть ручное исполнение; сохранённый режим по аккордам не заменяется"
            }
            Self::Chords => "Настроить ручную синхронизацию по аккордам в игре, без запуска",
            Self::Window => "Выбрать или сбросить игровое окно без подготовки и запуска",
            Self::Vocal => "Привязка вокала, выход, микрофон, проверка звука",
            Self::VocalFile => {
                "Выбрать MP3, WAV, FLAC или OGG для открытой редакции; затем явно сохранить привязку"
            }
            Self::Register => {
                "Добавить открытую редакцию в библиотеку без копирования или перезаписи файла; затем выбрать вокал"
            }
            Self::Output => {
                "Обновить список выходов, затем явно выбрать основной выход и сохранить профиль"
            }
            Self::Voice => "Выбрать допустимую физическую голосовую клавишу и сохранить профиль",
            Self::CableTest => {
                "Отдельный тест основного выхода после подтверждения, без игрового ввода"
            }
            Self::GamePlay => "Открыть проверку готовности и явное подтверждение игрового запуска",
            Self::Level(_) => "Верхняя граница сложности. Подготовка без запуска музыки",
            Self::CancelAssist => "Отменить выбор или подготовку, сохранить композицию",
            Self::Lesson => "Открыть существующий стол обучения и разбора Assist",
            Self::SkillTest => "Открыть проверку навыков Virtual Piano, без игрового ввода",
            Self::ExitAssist => "Вернуться к обычной студии, сохранив композицию",
        }
    }
}

pub(crate) fn studio_action_visible(app: &App) -> bool {
    app.workspace_import.is_none() && (music::quick::visible(app) || assist::strip_visible(app))
}

pub(crate) fn studio_action_enabled(app: &App, action: StudioAction) -> bool {
    if !StudioAction::actions(app).contains(&action) {
        return false;
    }
    match action {
        StudioAction::CancelAssist => {
            app.workspace_assist.choosing() || app.workspace_assist.preparing()
        }
        StudioAction::Lesson => assist::can_return(app) && lesson::enabled(app, 0x42),
        StudioAction::SkillTest => assist::can_return(app) && calibrate::exercise::available(app),
        StudioAction::ExitAssist => assist::can_return(app),
        StudioAction::Assist | StudioAction::Level(_) => assist::can_enter(app),
        StudioAction::Register => base(app) && music::quick::registration_available(app),
        StudioAction::VocalFile if app.music_link.is_none() => false,
        _ => {
            base(app) && !app.book.is_home() && app.audition.is_none() && app.quick_music.can_open()
        }
    }
}

pub(super) fn studio_action(hwnd: Handle, app: &mut App, command: StudioAction) -> bool {
    if !enabled(hwnd) || !studio_action_visible(app) || !studio_action_enabled(app, command) {
        return false;
    }
    accessibility::product_focus();
    app.focus = None;
    let result = match command {
        StudioAction::Assist => {
            app.workspace_assist.choose();
            app.focus = Some(StudioAction::Level(assist::Level::Beginner).focus());
            Ok(())
        }
        StudioAction::Level(level) => assist::prepare(hwnd, app, level),
        StudioAction::CancelAssist => {
            app.workspace_assist.cancel();
            app.hud_error = Some("Выбор или подготовка Assist отменены.".into());
            Ok(())
        }
        StudioAction::Lesson => {
            lesson::handle(hwnd, app, 0x42);
            Ok(())
        }
        StudioAction::SkillTest => {
            calibrate::exercise::open(hwnd, app);
            Ok(())
        }
        StudioAction::ExitAssist => assist::leave(hwnd, app),
        StudioAction::Register => {
            let result = music::quick::register_current(hwnd, app);
            app.hud_error = result.as_ref().err().cloned();
            invalidate(hwnd);
            return result.is_ok();
        }
        StudioAction::Window => {
            let result = target::choose(hwnd, app);
            app.hud_error = result.as_ref().err().cloned();
            invalidate(hwnd);
            return result.is_ok();
        }
        other => {
            let key = match other {
                StudioAction::Automatic => game::acapella::MODE_AUTO,
                StudioAction::Manual => game::acapella::MODE_CONTINUOUS,
                StudioAction::Chords => game::acapella::MODE_CHORDS,
                StudioAction::GamePlay => game::acapella::SHOW_LIVE,
                StudioAction::Vocal => game::acapella::ENTRY,
                StudioAction::VocalFile => game::acapella::ATTACH,
                StudioAction::Output => game::acapella::VOCAL,
                StudioAction::Voice => game::acapella::VOICE,
                StudioAction::CableTest => game::acapella::CABLE_TEST,
                _ => unreachable!("Assist commands handled above"),
            };
            game::open_workspace(hwnd, app, key)
        }
    };
    if let Err(error) = result {
        app.hud_error = Some(error.into());
        invalidate(hwnd);
        false
    } else {
        invalidate(hwnd);
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Neutral,
    Active,
    Warning,
    Error,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub page: Page,
    pub status: String,
    pub tone: Tone,
    pub selected: bool,
    pub enabled: bool,
    pub listening: bool,
}
impl Entry {
    pub(crate) fn description(&self) -> String {
        if self.enabled || self.selected {
            self.status.clone()
        } else if self.listening {
            format!("{}. Остановите прослушивание перед открытием.", self.status)
        } else {
            format!("{}. Завершите текущий экран или операцию.", self.status)
        }
    }
}

pub(super) fn requested() -> bool {
    std::env::var_os("PIANINO_WORKSPACE_PREVIEW").is_some_and(|value| value == "1")
}
pub(super) fn attach(hwnd: Handle) {
    if requested() {
        OWNER.set(hwnd);
    }
}
pub(super) fn enabled(hwnd: Handle) -> bool {
    hwnd != 0 && OWNER.get() == hwnd
}

fn current(app: &App) -> Page {
    if app.data.is_some() || app.preferences.is_some() || app.appearance.panel.is_some() {
        Page::Settings
    } else if let Some(p) = &app.catalog {
        if p.tab == 0 {
            Page::Help
        } else if p.query.source == SourceId::VirtualPiano {
            Page::Notes
        } else {
            Page::Midi
        }
    } else if app.music.is_some() || app.history.panel.is_some() {
        Page::Music
    } else if let Some(action) = app.workspace_import {
        action.page()
    } else if app.import.is_some() {
        Page::Import
    } else if app.placement.editing() {
        Page::Overlay
    } else if app.calibration.active() || app.practice.is_some() {
        Page::Training
    } else if app.sound.open
        || app.midi.step != 0
        || app.manual.as_ref().is_some_and(manual::Visit::preview)
    {
        Page::Preview
    } else {
        Page::Studio
    }
}

fn shell_clear(app: &App) -> bool {
    !app.book.open
        && app.book.text.is_none()
        && !app.book.dirty()
        && !app.game.open
        && app.music.is_none()
        && app.catalog.is_none()
        && app.import.is_none()
        && app.data.is_none()
        && app.preferences.is_none()
        && app.appearance.panel.is_none()
        && app.piano_edit.is_none()
        && app.history.panel.is_none()
        && app.manual.is_none()
        && !app.manual_prepare.busy()
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && app.practice.is_none()
        && app.quick_music.can_open()
        && app.quick_music.edit_kind().is_none()
        && !app.quick_music.more
        && !app.staged()
        && !notice_bridge::other_performing(app)
}

fn base(app: &App) -> bool {
    shell_clear(app)
        && source::available(app)
        && !notice_bridge::performing(app)
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
}

pub(super) fn manual_preview_available(app: &App) -> bool {
    app.workspace_import
        .is_some_and(|action| action.page() == Page::Preview)
        && base(app)
        && !app.book.is_home()
        && app.audition.is_none()
        && app.player.midi_output().is_none()
        && !app.workspace_assist.modal()
        && !app.workspace_assist.visiting()
}

/// A landing is only navigation, not an editor, a game or a new owner.
/// The same ordinary local player may continue while its tools are shown.
fn local_transport(app: &App) -> bool {
    shell_clear(app)
        && !app.book.is_home()
        && !app.loading.active()
        && !app.placement.editing()
        && app.audition.is_none()
        && !app.workspace_assist.modal()
        && !app.workspace_assist.visiting()
        && app.player.ordinary_local_transport()
}

pub(super) fn transport_owner(app: &App) -> Option<u64> {
    (local_transport(app) && app.player.accessibility_owner() != 0)
        .then(|| app.player.accessibility_owner())
}

pub(crate) fn landing_transport(app: &App) -> bool {
    app.workspace_import.is_some() && local_transport(app)
}

fn listening_navigation(app: &App) -> bool {
    local_transport(app)
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && (app.state.busy() || app.player.read().0.busy())
}

fn catalog_idle(app: &App) -> bool {
    app.catalog.as_ref().is_some_and(|p| {
        !p.transfer_target
            && !p.busy()
            && !p.writing()
            && p.queue_idle()
            && !p.material.open
            && p.queue_draft.is_none()
    }) && !app.loading.active()
        && !app.player.read().0.busy()
        && !app.book.dirty()
        && app.audition.is_none()
}

fn settings_idle(app: &App) -> bool {
    app.preferences
        .as_ref()
        .is_some_and(|p| p.draft == app.keys)
        && app.appearance.panel.is_none()
        && app.data.is_none()
        && !app.loading.active()
        && !app.player.read().0.busy()
        && !app.book.dirty()
        && !notice_bridge::performing(app)
}

fn passive_page_idle(app: &App) -> bool {
    (app.music.as_ref().is_some_and(music::Panel::workspace_idle) || app.sound.workspace_idle())
        && !app.loading.active()
        && !app.player.read().0.busy()
        && !app.book.dirty()
        && app.audition.is_none()
        && !app.staged()
        && !notice_bridge::performing(app)
}

#[derive(Clone, Copy)]
enum RoutePolicy {
    Blocked,
    AssistReturn,
    Listening { active: Page },
    Ordinary { active: Page, home: bool },
}

impl RoutePolicy {
    fn allows(self, page: Page) -> bool {
        match self {
            Self::Blocked => false,
            Self::AssistReturn => page == Page::Studio,
            Self::Listening { active } => {
                page != active && (page == Page::Studio || page.landing().is_some())
            }
            Self::Ordinary { active, home } => {
                page != active
                    && (!home || !matches!(page, Page::Preview | Page::Training | Page::Overlay))
            }
        }
    }
}

fn route_policy(app: &App, active: Page) -> RoutePolicy {
    if app.workspace_assist.visiting() {
        return if assist::can_return(app) {
            RoutePolicy::AssistReturn
        } else {
            RoutePolicy::Blocked
        };
    }
    if app.workspace_assist.preparing() || app.workspace_assist.choosing() {
        return RoutePolicy::Blocked;
    }
    if listening_navigation(app) {
        return RoutePolicy::Listening { active };
    }
    if !(base(app) || catalog_idle(app) || settings_idle(app) || passive_page_idle(app)) {
        return RoutePolicy::Blocked;
    }
    RoutePolicy::Ordinary {
        active,
        home: app.book.is_home(),
    }
}

fn can_route(app: &App, page: Page) -> bool {
    route_policy(app, current(app)).allows(page)
}

fn phase(phase: Phase) -> (&'static str, Tone) {
    match phase {
        Phase::Playing => ("Воспроизведение", Tone::Active),
        Phase::Paused | Phase::CountPaused => ("Пауза", Tone::Warning),
        Phase::Opening | Phase::CountIn | Phase::Stopping => ("В работе", Tone::Active),
        Phase::Error => ("Ошибка", Tone::Error),
        Phase::Finished => ("Завершено", Tone::Neutral),
        _ => ("Готово", Tone::Neutral),
    }
}

pub(crate) fn entries(app: &App) -> Vec<Entry> {
    let active = current(app);
    let policy = route_policy(app, active);
    let owner = OWNER.get();
    let catalog_status = |source| {
        app.catalog
            .as_ref()
            .filter(|p| p.query.source == source && p.tab != 0)
            .map(|p| {
                if p.error {
                    ("Ошибка".into(), Tone::Error)
                } else if p.busy() || !p.queue_idle() {
                    ("Загрузка…".into(), Tone::Active)
                } else {
                    ("Готово".into(), Tone::Neutral)
                }
            })
            .unwrap_or_else(|| ("Поиск композиций".into(), Tone::Neutral))
    };
    Page::ALL
        .into_iter()
        .map(|page| {
            let (status, tone) = match page {
                Page::Studio => {
                    if app.loading.active() {
                        ("Открытие…".into(), Tone::Active)
                    } else if app.game.acapella.as_ref().is_some_and(|p| p.live_active()) {
                        ("Игровой сеанс".into(), Tone::Active)
                    } else if app.book.is_home() {
                        ("Нет композиции".into(), Tone::Warning)
                    } else {
                        let (label, tone) = phase(app.state);
                        (label.into(), tone)
                    }
                }
                Page::Music => {
                    if app.music.as_ref().is_some_and(|p| p.error) || app.quick_music.error {
                        ("Ошибка библиотеки".into(), Tone::Error)
                    } else if app.music.as_ref().is_some_and(|p| p.busy())
                        || !app.quick_music.can_open()
                    {
                        ("Обработка…".into(), Tone::Active)
                    } else {
                        app.music
                            .as_ref()
                            .map(|p| p.lib.songs().len())
                            .or_else(|| app.quick_music.total())
                            .map_or_else(
                                || ("Недоступна".into(), Tone::Warning),
                                |n| (format!("Композиций: {n}"), Tone::Neutral),
                            )
                    }
                }
                Page::Midi => catalog_status(SourceId::OnlineSequencer),
                Page::Notes => catalog_status(SourceId::VirtualPiano),
                Page::Import => {
                    if app.import.as_ref().is_some_and(|p| p.busy()) || app.loading.active() {
                        ("Обработка…".into(), Tone::Active)
                    } else {
                        ("Файлы и записи".into(), Tone::Neutral)
                    }
                }
                Page::Recognition => {
                    if owner != 0 && recognition::busy(owner) {
                        ("В работе…".into(), Tone::Active)
                    } else if owner != 0 && recognition::opened(owner) {
                        ("Окно открыто".into(), Tone::Active)
                    } else {
                        ("Распознавание".into(), Tone::Neutral)
                    }
                }
                Page::Preview => {
                    if app.sound.open {
                        let (label, tone) = phase(app.sound.phase);
                        (label.into(), tone)
                    } else if app.midi.step != 0 {
                        ("MIDI-вход".into(), Tone::Active)
                    } else if app.manual_prepare.busy() {
                        ("Подготовка…".into(), Tone::Active)
                    } else if app.manual.as_ref().is_some_and(manual::Visit::preview) {
                        ("Ручная репетиция".into(), Tone::Active)
                    } else {
                        ("Звук и клавиши".into(), Tone::Neutral)
                    }
                }
                Page::Training => {
                    if app.workspace_assist.preparing() {
                        ("Подготовка Assist…".into(), Tone::Active)
                    } else if app.workspace_assist.choosing() {
                        ("Выбор сложности".into(), Tone::Warning)
                    } else if app.calibration.active() {
                        ("Калибровка".into(), Tone::Active)
                    } else if app.practice.is_some() {
                        ("Тренировка".into(), Tone::Active)
                    } else {
                        ("Уроки и проверка".into(), Tone::Neutral)
                    }
                }
                Page::Overlay => {
                    if app.placement.editing() {
                        ("Редактирование".into(), Tone::Warning)
                    } else if app.placement.visible() {
                        ("Отображается".into(), Tone::Active)
                    } else {
                        ("Выключен".into(), Tone::Neutral)
                    }
                }
                Page::Settings => {
                    if app
                        .preferences
                        .as_ref()
                        .is_some_and(|p| p.draft != app.keys)
                    {
                        ("Есть изменения".into(), Tone::Warning)
                    } else {
                        ("Параметры".into(), Tone::Neutral)
                    }
                }
                Page::Help => ("Источники и помощь".into(), Tone::Neutral),
            };
            Entry {
                page,
                status,
                tone,
                selected: page == active,
                enabled: policy.allows(page),
                listening: matches!(policy, RoutePolicy::Listening { .. }),
            }
        })
        .collect()
}

pub(super) fn sync(hwnd: Handle) {
    if !enabled(hwnd) {
        return;
    }
    let frame = APP.with(|slot| {
        let slot = slot.try_borrow().ok()?;
        let app = slot.as_ref()?;
        let next = entries(app);
        let changed = LAST.with(|last| {
            let mut last = last.borrow_mut();
            if *last == next {
                false
            } else {
                *last = next;
                true
            }
        });
        // Child-window messages (e.g. recognition) can change the sidebar
        // without passing through the Studio owner route. Publish the same
        // state to UIA, not just the painted pixels, on actual changes.
        changed.then(|| accessibility::capture_after_mutation(hwnd, app))
    });
    if let Some(frame) = frame {
        accessibility::publish(hwnd, frame);
        invalidate(hwnd);
    }
}

/// Diagnostic-build read-only geometry; the probe must still send the real
/// pointer messages and reach the actual navigation handler.
#[cfg(feature = "allocation-diagnostics")]
pub(super) fn allocation_probe(hwnd: Handle, app: &App, key: usize, part: isize) -> isize {
    if !enabled(hwnd) {
        return -1;
    }
    if key == 1060 {
        return current(app).index() as isize;
    }
    let Some(page) = usize::try_from(part).ok().and_then(|i| Page::ALL.get(i)) else {
        return -1;
    };
    let layout = client_layout(hwnd);
    if layout.sidebar_px() == 0 || !can_route(app, *page) {
        return -1;
    }
    let rail = layout.sidebar_layout();
    let rect = rail.navigation_rect(*page);
    let bounds = rail.accessible_rect(rect.x, rect.y, rect.width, rect.height);
    if key == 1061 {
        (bounds.x + bounds.width / 2.) as isize
    } else {
        (bounds.y + bounds.height / 2.) as isize
    }
}

pub(crate) fn accessible(layout: &canvas::Layout, app: &App) -> Vec<(Entry, Bounds)> {
    let rail = layout.sidebar_layout();
    entries(app)
        .into_iter()
        .map(|entry| {
            let r = rail.navigation_rect(entry.page);
            let bounds = rail.accessible_rect(r.x, r.y, r.width, r.height);
            (entry, bounds)
        })
        .collect()
}

pub(super) fn navigate(hwnd: Handle, app: &mut App, page: Page) -> bool {
    if !enabled(hwnd) || !can_route(app, page) {
        return false;
    }
    if app.workspace_assist.visiting() {
        return studio_action(hwnd, app, StudioAction::ExitAssist);
    }
    if listening_navigation(app) {
        accessibility::product_focus();
        app.workspace_import = page.landing();
        app.focus = None;
        app.hover = None;
        invalidate(hwnd);
        return true;
    }
    if catalog_idle(app) {
        if matches!(page, Page::Midi | Page::Notes) {
            return catalog_page(hwnd, app, page);
        }
        catalog::close(hwnd, app);
    } else if settings_idle(app) {
        shortcuts::select(hwnd, app, sc::Control::Cancel);
    } else if passive_page_idle(app) {
        if app.music.is_some() {
            music::close(hwnd, app);
        } else if app.sound.open {
            sound::command(hwnd, app, 27);
        }
    }
    if !base(app) {
        return false;
    }
    accessibility::product_focus();
    app.workspace_import = None;
    app.focus = None;
    app.hover = None;
    match page {
        Page::Studio => {}
        Page::Music => music::open(hwnd, app),
        Page::Midi | Page::Notes => return catalog_page(hwnd, app, page),
        Page::Help => {
            app.workspace_import = Some(import_page::Action::Instructions);
            app.hud_error = None;
        }
        Page::Import => {
            app.workspace_import = Some(import_page::Action::MidiFile);
            app.hud_error = None;
        }
        Page::Recognition => {
            app.workspace_import = Some(import_page::Action::RecognitionQueue);
            app.hud_error = None;
        }
        Page::Preview => {
            app.workspace_import = Some(import_page::Action::Sound);
            app.hud_error = None;
        }
        Page::Training => {
            app.workspace_import = Some(import_page::Action::Assist);
            app.hud_error = None;
        }
        Page::Overlay => {
            app.workspace_import = Some(import_page::Action::OverlayEdit);
            app.hud_error = None;
        }
        Page::Settings => {
            shortcuts::editor(hwnd, app);
            if let Some(panel) = app.preferences.as_mut() {
                panel.select(sc::DATA_GROUP);
            }
        }
    }
    invalidate(hwnd);
    true
}

fn catalog_page(hwnd: Handle, app: &mut App, page: Page) -> bool {
    catalog::open_workspace(
        hwnd,
        app,
        match page {
            Page::Midi => Some(SourceId::OnlineSequencer),
            Page::Notes => Some(SourceId::VirtualPiano),
            _ => None,
        },
    )
}

/// Translate only coordinates belonging to the owner client. Existing hit
/// tests keep their original local workspace geometry. Captured drags continue
/// receiving negative coordinates and release through their original handler.
pub(super) fn pointer(hwnd: Handle, app: &mut App, msg: u32, lp: isize) -> Option<isize> {
    if !enabled(hwnd) || !matches!(msg, 0x200..=0x209 | 0x20a | 0x20e) {
        return Some(lp);
    }
    let layout = client_layout(hwnd);
    let side = layout.sidebar_px();
    if side == 0 {
        return Some(lp);
    }
    let x = lp as i16 as i32;
    let y = (lp >> 16) as i16 as i32;
    let mut local = [x, y];
    if matches!(msg, 0x20a | 0x20e) {
        // SAFETY: one initialized POINT, synchronously translated.
        if unsafe { ScreenToClient(hwnd, local.as_mut_ptr()) } == 0 {
            return None;
        }
    }
    // SAFETY: a read-only query of the current thread's mouse capture.
    let captured = unsafe { GetCapture() } == hwnd;
    let in_rail = local[0] >= 0 && local[0] < side && !captured;
    if msg == 0x200 || in_rail && msg == 0x201 {
        let page = in_rail
            .then(|| {
                let rail = layout.sidebar_layout();
                rail.navigation_hit(local[0], local[1])
            })
            .flatten();
        if msg == 0x200 {
            let target = page.filter(|&p| can_route(app, p));
            motion::rail_pointer(hwnd, app, target, in_rail);
        } else if let Some(page) = page {
            accessibility::product_focus();
            navigate(hwnd, app, page);
        }
    }
    if in_rail {
        return None;
    }
    let x = (x - side).clamp(i16::MIN as i32, i16::MAX as i32);
    Some(pack_x(lp, x))
}

fn pack_x(lp: isize, x: i32) -> isize {
    (lp & !0xffff) | ((x as i16 as isize) & 0xffff)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_studio_action_has_a_distinct_focus_and_identity() {
        let actions: Vec<_> = StudioAction::focus_actions().collect();
        for (index, action) in actions.iter().copied().enumerate() {
            assert_eq!(StudioAction::from_focus(action.focus()), Some(action));
            assert!(
                actions[index + 1..]
                    .iter()
                    .all(|other| other.id() != action.id())
            );
        }
        assert_eq!(StudioAction::from_focus(StudioAction::FOCUS_BASE - 1), None);
        assert_eq!(
            StudioAction::from_focus(StudioAction::FOCUS_BASE + actions.len()),
            None
        );
    }

    #[test]
    fn client_and_screen_offsets_preserve_signed_message_coordinates() {
        for y in [-32768i16, -1024, 0, 720, 32767] {
            for x in [-32768i32, -188, -1, 0, 850, 32767] {
                let lp = (isize::from(y) & 0xffff) << 16;
                let packed = pack_x(lp, x);
                assert_eq!(packed as i16 as i32, x);
                assert_eq!((packed >> 16) as i16, y);
            }
        }
    }

    #[test]
    fn route_snapshot_preserves_home_and_assist_guards() {
        let home = RoutePolicy::Ordinary {
            active: Page::Studio,
            home: true,
        };
        let document = RoutePolicy::Ordinary {
            active: Page::Studio,
            home: false,
        };
        for page in Page::ALL {
            assert_eq!(document.allows(page), page != Page::Studio);
            assert_eq!(
                home.allows(page),
                !matches!(
                    page,
                    Page::Studio | Page::Preview | Page::Training | Page::Overlay
                )
            );
            assert_eq!(RoutePolicy::AssistReturn.allows(page), page == Page::Studio);
            assert_eq!(
                (RoutePolicy::Listening { active: Page::Help }).allows(page),
                page != Page::Help && (page == Page::Studio || page.landing().is_some())
            );
            assert!(!RoutePolicy::Blocked.allows(page));
        }
    }

    #[test]
    fn navigation_has_eleven_unique_targets_and_real_phase_labels() {
        let mut ids = std::collections::BTreeSet::new();
        for page in Page::ALL {
            assert!(ids.insert(page.id()));
            assert!(page.y(false) + 42 <= 640);
            assert!(page.y(true) + 36 <= 580);
        }
        for pair in Page::ALL.windows(2) {
            assert!(pair[0].y(false) + 42 <= pair[1].y(false));
            assert!(pair[0].y(true) + 36 <= pair[1].y(true));
        }
        assert_eq!(phase(Phase::Playing), ("Воспроизведение", Tone::Active));
        assert_eq!(phase(Phase::Error), ("Ошибка", Tone::Error));
        assert_eq!(phase(Phase::Paused), ("Пауза", Tone::Warning));
    }
}
