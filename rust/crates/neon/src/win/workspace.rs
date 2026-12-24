//! Opt-in native navigation shell. Existing command owners remain authoritative.
//! The shell does not open an audio stream, inject game input or invent progress.
use super::*;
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
    fn ScreenToClient(hwnd: Handle, point: *mut [i32; 2]) -> i32;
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
    pub(crate) fn y(self) -> i32 {
        let i = Self::ALL.iter().position(|&p| p == self).unwrap() as i32;
        88 + i * 45 + if i >= 4 { 20 } else { 0 } + if i >= 9 { 20 } else { 0 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StudioAction {
    Automatic,
    Window,
    Vocal,
    Manual,
}
impl StudioAction {
    pub(crate) const ALL: [Self; 4] = [
        Self::Automatic,
        Self::Window,
        Self::Vocal,
        Self::Manual,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Автоматический",
            Self::Window => "Выбрать окно игры",
            Self::Vocal => "Акапелла и звук",
            Self::Manual => "Ручной",
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Automatic => "workspace.auto",
            Self::Window => "workspace.window",
            Self::Vocal => "workspace.vocal",
            Self::Manual => "workspace.manual",
        }
    }

    pub(crate) fn help(self) -> &'static str {
        match self {
            Self::Automatic => "Настроить автоматическое исполнение, без запуска",
            Self::Window => "Подготовить выбор игрового окна, без запуска",
            Self::Vocal => "Привязка вокала, выход, микрофон, проверка звука",
            Self::Manual => "Настроить ручное исполнение с непрерывным вокалом, без запуска",
        }
    }
}

pub(crate) fn studio_action_visible(app: &App) -> bool {
    music::quick::visible(app)
}

pub(crate) fn studio_action_enabled(app: &App) -> bool {
    base(app) && !app.book.is_home() && app.audition.is_none()
}

pub(super) fn studio_action(hwnd: Handle, app: &mut App, command: StudioAction) -> bool {
    if !enabled(hwnd) || !studio_action_visible(app) || !studio_action_enabled(app) {
        return false;
    }
    accessibility::product_focus();
    let result = game::open_workspace(hwnd, app, command);
    if let Err(error) = result {
        app.hud_error = Some(error.into());
        invalidate(hwnd);
        false
    } else {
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
}
impl Entry {
    pub(crate) fn description(&self) -> String {
        if self.enabled || self.selected {
            self.status.clone()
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
    } else if app.import.is_some() {
        Page::Import
    } else if app.placement.editing() {
        Page::Overlay
    } else if app.calibration.active() || app.practice.is_some() {
        Page::Training
    } else if app.sound.open || app.midi.step != 0 {
        Page::Preview
    } else {
        Page::Studio
    }
}

fn base(app: &App) -> bool {
    source::available(app)
        && !app.book.open
        && app.book.text.is_none()
        && !app.book.dirty()
        && !app.player.read().0.busy()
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
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && app.practice.is_none()
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && app.quick_music.edit_kind().is_none()
        && !app.quick_music.more
        && !app.staged()
        && !notice_bridge::performing(app)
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

fn can_route(app: &App, page: Page) -> bool {
    if page == current(app) {
        return false;
    }
    let can_leave = base(app) || catalog_idle(app) || settings_idle(app);
    if !can_leave {
        return false;
    }
    !app.book.is_home() || !matches!(page, Page::Preview | Page::Training | Page::Overlay)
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
    let owner = OWNER.get();
    let can_leave = base(app) || catalog_idle(app) || settings_idle(app);
    let home = app.book.is_home();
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
                    } else {
                        ("Звук и клавиши".into(), Tone::Neutral)
                    }
                }
                Page::Training => {
                    if app.calibration.active() {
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
                enabled: page != active
                    && can_leave
                    && (!home || !matches!(page, Page::Preview | Page::Training | Page::Overlay)),
            }
        })
        .collect()
}

pub(super) fn sync(hwnd: Handle) {
    if !enabled(hwnd) {
        return;
    }
    APP.with(|slot| {
        let Ok(slot) = slot.try_borrow() else {
            return;
        };
        let Some(app) = slot.as_ref() else {
            return;
        };
        let next = entries(app);
        LAST.with(|last| {
            let mut last = last.borrow_mut();
            if *last != next {
                *last = next;
                invalidate(hwnd);
            }
        });
    });
}

pub(crate) fn accessible(layout: &canvas::Layout, app: &App) -> Vec<(Entry, Bounds)> {
    let rail = layout.sidebar_layout();
    entries(app)
        .into_iter()
        .map(|entry| {
            let bounds = rail.accessible_rect(8, entry.page.y(), 172, 42);
            (entry, bounds)
        })
        .collect()
}

pub(super) fn navigate(hwnd: Handle, app: &mut App, page: Page) -> bool {
    if !enabled(hwnd) || !can_route(app, page) {
        return false;
    }
    if catalog_idle(app) {
        if matches!(page, Page::Midi | Page::Notes | Page::Help) {
            return catalog_page(hwnd, app, page);
        }
        catalog::close(hwnd, app);
    } else if settings_idle(app) {
        shortcuts::select(hwnd, app, sc::Control::Cancel);
    }
    if !base(app) {
        return false;
    }
    accessibility::product_focus();
    match page {
        Page::Studio => {}
        Page::Music => music::open(hwnd, app),
        Page::Midi | Page::Notes | Page::Help => return catalog_page(hwnd, app, page),
        Page::Import => document::request(hwnd, app, None),
        Page::Recognition => recognition::open(hwnd, app),
        Page::Preview => sound::open(hwnd, app),
        Page::Training => calibrate::command(hwnd, app, 0x75),
        Page::Overlay => {
            desktop_settings::hud_command(hwnd, app, 0x50, false);
            sync_layer(hwnd, app);
        }
        Page::Settings => shortcuts::editor(hwnd, app),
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
        if unsafe { ScreenToClient(hwnd, &mut local) } == 0 {
            return None;
        }
    }
    // SAFETY: a read-only query of the current thread's mouse capture.
    let captured = unsafe { GetCapture() } == hwnd;
    if local[0] >= 0 && local[0] < side && !captured {
        if msg == 0x201 {
            let rail = layout.sidebar_layout();
            let (x, y) = rail.logical_point(local[0], local[1]);
            if (8..180).contains(&x) {
                if let Some(page) = Page::ALL
                    .into_iter()
                    .find(|p| (p.y()..p.y() + 42).contains(&y))
                {
                    navigate(hwnd, app, page);
                }
            }
        }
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
    fn navigation_has_eleven_unique_targets_and_real_phase_labels() {
        let mut ids = std::collections::BTreeSet::new();
        for page in Page::ALL {
            assert!(ids.insert(page.id()));
            assert!(page.y() + 42 <= 640);
        }
        for pair in Page::ALL.windows(2) {
            assert!(pair[0].y() + 42 <= pair[1].y());
        }
        assert_eq!(phase(Phase::Playing), ("Воспроизведение", Tone::Active));
        assert_eq!(phase(Phase::Error), ("Ошибка", Tone::Error));
        assert_eq!(phase(Phase::Paused), ("Пауза", Tone::Warning));
    }
}
