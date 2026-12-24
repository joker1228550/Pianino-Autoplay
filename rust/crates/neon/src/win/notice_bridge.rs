//! UI-owned event boundaries. This bridge observes confirmed states and
//! existing typed error flags; it never classifies an arbitrary error string.
use super::*;
use pianino_neon::notifications::{Action as Intent, Category, Event};
use std::hash::{Hash, Hasher};

pub(super) const ACTION_READY: u32 = 0x8161;
const CI_METRIC: u32 = 0x8162;
const CI_EVENT: u32 = 0x8163;

#[derive(Default)]
pub(super) struct Observer {
    errors: [Option<u64>; 8],
    phase: Option<Phase>,
    queue: Option<Phase>,
    performance: Option<pianino_neon::acapella::live::Phase>,
}

pub(super) fn performing(app: &App) -> bool {
    app.player.read().0.busy() || other_performing(app)
}

/// Competing performance owners, excluding only the current Studio player.
/// Ordinary listening can keep its own transport visible without opening
/// any second route. All original operation guards still use performing().
pub(super) fn other_performing(app: &App) -> bool {
    app.audition
        .as_ref()
        .is_some_and(|(_, p)| p.read().0.busy())
        || app.music.as_ref().is_some_and(|p| p.deck.phase.busy())
        || app.game.phase.busy()
        || app.sound.phase.busy()
        || app.midi.step == 3
        || app.midi.listening != 0
        || app
            .game
            .acapella
            .as_ref()
            .is_some_and(|p| p.live_active() || p.preview_active() || p.cable_test_active())
}

pub(super) fn emit(hwnd: Handle, app: &mut App, mut event: Event) {
    if event.category == Category::Errors && event.action.is_none() {
        event.action = Some(Intent::OpenDiagnostics);
    }
    let busy = performing(app);
    app.notifications.record(hwnd, event, busy);
}

pub(super) fn open(hwnd: Handle, app: &mut App, settings: bool) {
    let page = if settings {
        notifications::Page::Settings
    } else {
        notifications::Page::Center
    };
    let busy = performing(app);
    app.notifications.set_stop_binding(app.keys.0[2]);
    app.notifications.sync(hwnd, busy);
    if let Err(reason) = app.notifications.open_deferred(hwnd, page) {
        // The existing inline error remains available even if notifications
        // cannot allocate a native window or their display is disabled.
        app.hud_error = Some(reason);
        invalidate(hwnd);
    }
}

fn changed(slot: &mut Option<u64>, message: Option<&str>) -> bool {
    let next = message.filter(|m| !m.is_empty()).map(|message| {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        message.hash(&mut hash);
        hash.finish()
    });
    let result = next.is_some() && next != *slot;
    *slot = next;
    result
}

fn phase_event(phase: Phase, source: &'static str) -> Option<Event> {
    let (category, message) = match phase {
        Phase::Playing => (Category::Playback, "Воспроизведение началось"),
        Phase::Paused | Phase::CountPaused => (Category::Playback, "Воспроизведение на паузе"),
        Phase::Stopped => (Category::Playback, "Воспроизведение остановлено"),
        Phase::Finished => (Category::Results, "Воспроизведение завершено"),
        Phase::Error => (
            Category::Errors,
            "Воспроизведение прервано из-за ошибки выхода",
        ),
        _ => return None,
    };
    Some(Event::new(category, source, message))
}

pub(super) fn observe(hwnd: Handle, app: &mut App) {
    let mut pending = Vec::new();
    if let Some(error) = app.desktop.warning.take() {
        pending.push(Event::new(Category::Errors, "Настройки HUD и звука", error));
    }
    if let Some(error) = app.updates_warning.take() {
        pending.push(Event::new(Category::Warnings, "Обновления", error));
    }
    let music = app.music.as_ref();
    let p09 = app.game.acapella.as_ref();
    let candidates = [
        (Category::Errors, "Студия", app.hud_error.as_deref()),
        (
            Category::Warnings,
            "Управление",
            app.binding_error.as_deref(),
        ),
        (Category::Warnings, "Версии", app.history.warning.as_deref()),
        (
            Category::Errors,
            "Подготовка к игре",
            app.game.error.then_some(app.game.status.as_str()),
        ),
        (
            Category::Errors,
            "Звучание",
            app.sound.error.then_some(app.sound.status.as_str()),
        ),
        (
            Category::Errors,
            "Моя музыка",
            music.filter(|p| p.error).map(|p| p.message.as_str()),
        ),
        (
            Category::Errors,
            "Очередь",
            music
                .filter(|p| p.deck.error)
                .map(|p| p.deck.message.as_str()),
        ),
        (
            Category::Errors,
            "Акапелла",
            p09.filter(|p| p.error).map(|p| p.status.as_str()),
        ),
    ];
    for (slot, (category, source, message)) in app.notice_observer.errors.iter_mut().zip(candidates)
    {
        if changed(slot, message) {
            pending.push(Event::new(category, source, message.unwrap_or_default()));
        }
    }
    let phase = app.player.read().0;
    if app
        .notice_observer
        .phase
        .replace(phase)
        .is_some_and(|old| old != phase)
        && let Some(event) = phase_event(phase, "Студия")
    {
        pending.push(event);
    }
    let queue = music.map(|p| p.deck.phase);
    if queue != app.notice_observer.queue {
        if let Some(phase) = queue
            && app.notice_observer.queue.is_some()
            && !(phase == Phase::Error
                && music.is_some_and(|p| p.deck.error && !p.deck.message.is_empty()))
            && let Some(event) = phase_event(phase, "Очередь")
        {
            pending.push(event);
        }
        app.notice_observer.queue = queue;
    }
    let performance = p09.and_then(|p| p.live_status.as_ref()).map(|p| p.phase);
    if performance != app.notice_observer.performance {
        if performance == Some(pianino_neon::acapella::live::Phase::Closed)
            && let Some(snapshot) = p09.and_then(|p| p.live_status.as_ref())
            && snapshot.error.is_none()
            && snapshot.cleanup_confirmed
        {
            pending.push(Event::new(
                Category::Results,
                "Акапелла",
                "Сеанс закрыт. Остановка звука и клавиш подтверждена",
            ));
        }
        app.notice_observer.performance = performance;
    }
    for event in pending {
        emit(hwnd, app, event);
    }
    let busy = performing(app);
    app.notifications.set_stop_binding(app.keys.0[2]);
    app.notifications.sync(hwnd, busy);
}

pub(super) fn stop(hwnd: Handle, app: &mut App) {
    // Reuse each current owner's cancellation path. No Start/Resume, file
    // action, synthetic key, or shared playback cursor is introduced here.
    recognition::stop_audition(hwnd);
    if let Some(panel) = &mut app.game.acapella {
        panel.guard_close();
    }
    if app.game.open && app.game.acapella.is_none() {
        game::command(hwnd, app, sc::STOP);
    }
    if app.sound.open {
        sound::command(hwnd, app, sc::STOP);
    }
    if app.midi.step != 0 {
        rehearsal::command(hwnd, app, sc::STOP);
    }
    if app.music.is_some() {
        playlist::stop_from_notifications(hwnd, app);
    }
    if let Some((_, audition)) = &mut app.audition {
        audition.action(2);
    }
    if app.player.read().0.busy() {
        super::action(hwnd, app, 2);
    }
}

fn action(hwnd: Handle, app: &mut App, intent: Intent) {
    match intent {
        Intent::OpenSettings => open(hwnd, app, true),
        Intent::OpenLibrary if app.data.is_none() && !performing(app) => {
            if app.workspace_import.is_some() {
                if !workspace::navigate(hwnd, app, workspace::Page::Music) {
                    transition_refused(hwnd, app);
                }
            } else {
                music::open(hwnd, app);
            }
        }
        Intent::OpenPerformance if app.data.is_none() && !performing(app) => {
            if app.workspace_import.is_none()
                || workspace::navigate(hwnd, app, workspace::Page::Studio)
            {
                game::open(hwnd, app);
            } else {
                transition_refused(hwnd, app);
            }
        }
        Intent::OpenUpdates => {
            if let Err(reason) = super::open_updates(hwnd, app) {
                emit(
                    hwnd,
                    app,
                    Event::new(Category::Warnings, "Обновления", reason),
                );
            }
        }
        Intent::OpenDiagnostics if !performing(app) => {
            if let Err(reason) = diagnostic_export::open(hwnd, app.ci) {
                emit(
                    hwnd,
                    app,
                    Event::new(Category::Warnings, "Диагностика", reason),
                );
            }
        }
        _ => transition_refused(hwnd, app),
    }
}

fn transition_refused(hwnd: Handle, app: &mut App) {
    emit(
        hwnd,
        app,
        Event::new(
            Category::Warnings,
            "Уведомления",
            "Завершите текущую операцию перед переходом",
        ),
    );
}

pub(super) fn route(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    app: &mut App,
    layout: &canvas::Layout,
) -> Option<isize> {
    if msg == ACTION_READY {
        if app.notifications.take_stop() {
            stop(hwnd, app);
        }
        if let Some(intent) = app.notifications.take_action() {
            action(hwnd, app, intent);
        }
        return Some(0);
    }
    if msg == CI_METRIC && app.ci {
        if wp == 44 {
            return Some(isize::from(app.focused));
        }
        return Some(app.notifications.metric(wp));
    }
    if msg == CI_EVENT && app.ci {
        return Some(fixture(hwnd, app, wp, lp));
    }
    if matches!(msg, 0x201 | 0x204) {
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        if layout.notification_bell_hit(x, y, canvas::hud_toolbar_visible(app)) {
            app.focus = Some(10);
            open(hwnd, app, msg == 0x204);
            invalidate(hwnd);
            return Some(0);
        }
    }
    None
}

fn fixture(hwnd: Handle, app: &mut App, operation: usize, index: isize) -> isize {
    match operation {
        1 => {
            for i in 0..50 {
                emit(
                    hwnd,
                    app,
                    Event::new(
                        Category::LoadSelection,
                        "Студия",
                        format!("Загружена композиция {i}"),
                    ),
                );
                emit(
                    hwnd,
                    app,
                    Event::new(
                        Category::LoadSelection,
                        "Студия",
                        format!("Выбрана композиция {i}"),
                    ),
                );
            }
        }
        2 => {
            let mut event = Event::new(
                Category::Errors,
                "Проверка уведомлений",
                "Не удалось открыть тестовую композицию. Источник сохранён.",
            );
            event.action = Some(Intent::OpenSettings);
            emit(hwnd, app, event);
        }
        3 => {
            let mut event = Event::new(
                Category::Updates,
                "Проверка уведомлений",
                "Синтетическое действие обновления. Установка не выполняется.",
            );
            event.action = Some(Intent::OpenSettings);
            let busy = performing(app);
            app.notifications.set_update(hwnd, Some(event), busy);
        }
        4 => {
            // Exercise history eviction with bounded synthetic messages;
            // never queue input, a worker, an updater or audio playback.
            for i in 0..105 {
                emit(
                    hwnd,
                    app,
                    Event::new(
                        Category::Results,
                        "Проверка уведомлений",
                        format!("Результат {i}"),
                    ),
                );
            }
        }
        5 => {
            let Some(category) = usize::try_from(index)
                .ok()
                .and_then(|i| Category::ALL.get(i))
                .copied()
            else {
                return -1;
            };
            emit(
                hwnd,
                app,
                Event::new(
                    category,
                    "Проверка уведомлений",
                    "Повторное контрольное сообщение",
                ),
            );
        }
        6 => open(hwnd, app, false),
        7 => open(hwnd, app, true),
        8 => app.notifications.ci_foreground(Some(true)),
        9 => app.notifications.ci_foreground(Some(false)),
        10 => {
            #[link(name = "user32")]
            unsafe extern "system" {
                fn SetFocus(hwnd: Handle) -> Handle;
            }
            // CI seeds only this process's owned window; no physical key
            // or foreground override is used. The next loss of focus must
            // still run through the real owner message handler.
            unsafe { SetFocus(hwnd) };
            app.focused = true;
        }
        _ => return -1,
    }
    1
}
