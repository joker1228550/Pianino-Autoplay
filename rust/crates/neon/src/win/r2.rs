//! R2 root routes use the existing owners. Navigation and mode selection never
//! start audio, send game input or silently discard an open document.
use super::*;
use crate::studio_shell::{Action, Destination, Mode, Page};

pub(crate) fn title(app: &App) -> &str {
    if app.shell.page == Page::Learning {
        "Обучение"
    } else if app.book.is_home() {
        "Ваша студия"
    } else {
        &app.title
    }
}

pub(crate) fn subtitle(app: &App) -> String {
    if app.shell.page == Page::Learning {
        "Оценка → упражнение → разбор → повтор".into()
    } else if app.book.is_home() {
        "Откройте MIDI, проект или текст нот. Режим выбирается после открытия.".into()
    } else {
        let seconds = app.duration / u64::from(pianino_preview::RATE);
        format!(
            "{:02}:{:02} · {} нот · {}",
            seconds / 60,
            seconds % 60,
            app.chart.notes.len(),
            match app.keyboard {
                keys::Mapping::Virtual => "Virtual Piano",
                keys::Mapping::Studio => "Studio · 37",
            }
        )
    }
}

pub(crate) fn context(app: &App) -> String {
    if let Some(message) = app.hud_error.as_deref().or_else(|| app.loading.status()) {
        return message.into();
    }
    match effective_mode(app) {
        Mode::Assisted => {
            if let Some(training) = &app.practice {
                let own = training
                    .session
                    .assigned()
                    .iter()
                    .filter(|&&own| own)
                    .count();
                format!(
                    "Ваша партия: {own} · Сопровождение: {} · Бирюзовый — вы, фиолетовый — программа",
                    training.session.assigned().len() - own
                )
            } else {
                "Выберите измеренный профиль и помощь. Старт откроет подготовку партии.".into()
            }
        }
        Mode::Manual => {
            "Вы играете сами. Начать — открыть подсказки без автоматического исполнения.".into()
        }
        Mode::Automatic => match app.shell.destination {
            Destination::Computer => {
                "Явный старт воспроизводит подготовленную партию на выбранном выходе.".into()
            }
            Destination::Game => {
                "Начать — подготовка окна и режима. Игровой ввод запускается отдельной командой."
                    .into()
            }
        },
    }
}

pub(crate) fn landing_help(app: &App) -> &str {
    if app.shell.page == Page::Learning {
        if app.book.is_home() {
            "Начните с оценки навыков. Затем откройте композицию и выберите профиль для своей партии."
        } else {
            "Выберите «Профиль и помощь», подготовьте партию, затем оцените уровень или учите фрагмент."
        }
    } else {
        "Двойной щелчок в библиотеке открывает композицию. Исполнение начинается только по команде «Начать»."
    }
}

pub(crate) fn landing_status(app: &App) -> &str {
    app.hud_error
        .as_deref()
        .or_else(|| app.loading.status())
        .unwrap_or(if app.shell.page == Page::Learning {
            "Открытие раздела сохраняет композицию, позицию и текущую попытку."
        } else {
            "Перетащите файл в окно или выберите «Открыть композицию»."
        })
}

pub(crate) fn landing_bottom(geometry: &crate::studio_shell::Geometry) -> i32 {
    geometry
        .controls
        .iter()
        .filter(|(_, rect)| rect.x > geometry.rail.width && rect.y > 64)
        .map(|(_, rect)| rect.bottom())
        .max()
        .unwrap_or(280)
}

pub(crate) fn visible(app: &App) -> bool {
    app.catalog.is_none()
        && app.music.is_none()
        && app.data.is_none()
        && app.history.panel.is_none()
        && app.preferences.is_none()
        && app.appearance.panel.is_none()
        && app.piano_edit.is_none()
        && app.manual.is_none()
        && !app.game.open
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && !app.book.open
        && app.book.text.is_none()
        && !app.placement.editing()
        && app.import.is_none()
        && app.practice.as_ref().is_none_or(|t| t.panel().is_none())
}

pub(crate) fn effective_mode(app: &App) -> Mode {
    if app.practice.is_some() {
        Mode::Assisted
    } else {
        app.shell.mode
    }
}

pub(crate) fn reason(app: &App, action: Action) -> Option<&'static str> {
    if !visible(app) {
        return Some("Закройте текущую панель, чтобы вернуться в Студию.");
    }
    if app.loading.active() {
        return Some("Дождитесь открытия композиции.");
    }
    if app.quick_music.edit_kind().is_some() || app.quick_music.more {
        return Some("Завершите действие в списке композиций.");
    }
    if matches!(
        action,
        Action::Studio | Action::Learning | Action::Help | Action::Notifications
    ) {
        return None;
    }
    if app.state.busy() || app.player.read().0.busy() || app.pressed.is_some() {
        return Some("Остановите исполнение перед изменением подготовки.");
    }
    if matches!(
        action,
        Action::Open
            | Action::New
            | Action::Import
            | Action::Recognition
            | Action::Settings
            | Action::Commands
            | Action::MidiCatalog
            | Action::NotesCatalog
            | Action::Library
    ) {
        if app.practice.is_some()
            && matches!(
                action,
                Action::MidiCatalog | Action::NotesCatalog | Action::Library
            )
        {
            return Some("Вернитесь в автоматический режим, чтобы открыть каталог или библиотеку.");
        }
        return None;
    }
    if action == Action::Assess {
        return (!calibrate::exercise::available(app))
            .then_some("Для оценки выберите Virtual Piano и завершите текущую подготовку.");
    }
    if app.book.is_home() {
        return Some("Сначала откройте композицию в разделе «Импорт».");
    }
    if matches!(action, Action::Mode(_) | Action::AssistSetup) && app.book.dirty() {
        return Some("Сохраните текущую редакцию перед изменением режима.");
    }
    match action {
        Action::AssistSetup if !assist_settings::available(app) => {
            Some("Завершите текущую подготовку и сохраните исходную партию.")
        }
        Action::Review | Action::Fragment if app.practice.is_none() => {
            Some("Сначала подготовьте полуавтоматическую партию в «Профиль и помощь».")
        }
        Action::GameSetup | Action::Adapt if app.practice.is_some() => {
            Some("Переключитесь в автоматический или ручной режим перед подготовкой игры.")
        }
        Action::Source | Action::Tracks | Action::Editor if !source::available(app) => {
            Some("Завершите упражнение или разбор перед открытием исходной партитуры.")
        }
        _ => None,
    }
}

pub(crate) fn enabled(app: &App, action: Action) -> bool {
    reason(app, action).is_none()
}

pub(crate) fn open_studio(hwnd: Handle, app: &mut App) {
    if !visible(app) {
        return;
    }
    app.shell.page = Page::Studio;
    app.shell.changed();
    app.focus = None;
    invalidate(hwnd);
}

pub(crate) fn open_learning(hwnd: Handle, app: &mut App) {
    if !visible(app) {
        return;
    }
    app.shell.page = Page::Learning;
    app.shell.changed();
    app.focus = None;
    invalidate(hwnd);
}

fn show_setup(hwnd: Handle, app: &mut App) {
    if let Err(error) = assist_settings::open_personal(hwnd, app) {
        app.hud_error = Some(error);
    }
}

pub(crate) fn activate(hwnd: Handle, app: &mut App, selected: Action) {
    if let Some(why) = reason(app, selected) {
        app.hud_error = Some(why.into());
        invalidate(hwnd);
        return;
    }
    app.hud_error = None;
    app.shell.changed();
    app.focus = None;
    app.hover = None;
    match selected {
        Action::Studio => open_studio(hwnd, app),
        Action::Learning => open_learning(hwnd, app),
        Action::Mode(mode) => {
            if mode != Mode::Assisted && app.practice.is_some() {
                game::toggle_assist(hwnd, app);
                if app.practice.is_some() {
                    return;
                }
            }
            app.shell.mode = mode;
        }
        Action::Destination(destination) => app.shell.destination = destination,
        Action::AssistSetup => show_setup(hwnd, app),
        Action::Assess => calibrate::exercise::open(hwnd, app),
        Action::Review => {
            if app.practice.as_ref().is_some_and(|t| t.desk.is_none()) {
                lesson::handle(hwnd, app, 0x42);
            }
            lesson::handle(hwnd, app, crate::training::reviews::SAVED);
        }
        Action::Fragment => lesson::handle(hwnd, app, 0x42),
        Action::GameSetup => game::open_setup_for_mode(
            hwnd,
            app,
            if app.shell.mode == Mode::Manual {
                pianino_neon::acapella::profile::Mode::Continuous
            } else {
                pianino_neon::acapella::profile::Mode::Automatic
            },
        ),
        Action::Adapt => game::open(hwnd, app),
        Action::Source => source::handle(hwnd, app, 0x4e),
        Action::Tracks => {
            source::handle(hwnd, app, 0x4e);
            if app.book.open {
                source::handle(hwnd, app, crate::notes::tracks::OPEN);
            }
        }
        Action::Editor => {
            // The roll editor edits the current source note/selection through
            // its existing draft owner. Opening it creates no musical edit.
            source::handle(hwnd, app, 0x45);
            if app.book.open && app.book.draft.is_none() {
                source::handle(hwnd, app, 0x45);
            }
            if app.book.open {
                piano_edit::open(hwnd, app);
            }
        }
        Action::Open => document::request(hwnd, app, None),
        Action::Import => import::open(app),
        Action::New => document::create(hwnd, app),
        Action::Library => music::open(hwnd, app),
        Action::Recognition => recognition::open(hwnd, app),
        Action::MidiCatalog | Action::NotesCatalog => {
            if selected == Action::NotesCatalog {
                catalog::open_source(hwnd, app, crate::catalog::SourceId::VirtualPiano);
            } else {
                catalog::open(hwnd, app);
            }
        }
        Action::Settings => shortcuts::editor(hwnd, app),
        Action::Commands => shortcuts::search(hwnd, app),
        Action::Notifications => notice_bridge::open(hwnd, app, false),
        Action::Help => {
            if let Err(error) = help::open(
                hwnd,
                app.ci,
                app.keys,
                app.appearance.applied.text_scale.percent(),
                !notice_bridge::performing(app),
            ) {
                app.hud_error = Some(error);
            }
        }
        Action::Sound => sound::open(hwnd, app),
        Action::Overlay => {
            desktop_settings::hud_command(hwnd, app, 0x50, false);
        }
    }
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

/// Return true only when Start has been consumed by an explicit preparation
/// route. Existing lesson/manual/P09 transports continue through their owners.
pub(super) fn prepare_start(hwnd: Handle, app: &mut App) -> bool {
    if !visible(app) || app.book.is_home() || app.state.busy() {
        return false;
    }
    if app.shell.destination == Destination::Game {
        if effective_mode(app) == Mode::Assisted {
            app.hud_error = Some("Персональный полуавтомат подготовьте на компьютере. Игровая связка с профилем навыка ещё недоступна.".into());
        } else {
            game::open_setup_for_mode(
                hwnd,
                app,
                if app.shell.mode == Mode::Manual {
                    pianino_neon::acapella::profile::Mode::Continuous
                } else {
                    pianino_neon::acapella::profile::Mode::Automatic
                },
            );
        }
        invalidate(hwnd);
        return true;
    }
    match effective_mode(app) {
        Mode::Assisted if app.practice.is_none() => {
            show_setup(hwnd, app);
            true
        }
        Mode::Manual => {
            if let Err(error) = manual::enter_source(hwnd, app) {
                app.hud_error = Some(error.into());
            }
            invalidate(hwnd);
            true
        }
        _ => false,
    }
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if !visible(app) {
        return false;
    }
    // Keep the compact editor and menu as the sole owner of their input.
    if app.quick_music.edit_kind().is_some() || app.quick_music.more {
        return false;
    }
    let g = layout.r2_geometry(app);
    // Only unmodified root navigation belongs here. Configured shortcuts and
    // the actual piano keyboard keep their existing modifier semantics.
    let modified = unsafe {
        GetKeyState(17) < 0 || GetKeyState(18) < 0 || GetKeyState(91) < 0 || GetKeyState(92) < 0
    };
    match msg {
        0x100 if wp == 9 && !modified => {
            let back = unsafe { GetKeyState(16) < 0 };
            let mut order = g
                .controls
                .iter()
                .filter_map(|(a, _)| enabled(app, *a).then_some((Some(*a), None)))
                .collect::<Vec<_>>();
            // A loaded document keeps its actual enabled transport on the
            // Learning page as well as in the Studio.
            if !app.book.is_home() {
                order.extend(
                    (0..=3)
                        .filter(|&slot| playback::transport_enabled(app, slot))
                        .map(|slot| (None, Some(slot))),
                );
                if playback::seek_visible(app) {
                    order.push((None, Some(playback::SEEK_FOCUS)));
                }
                if app.shell.page == Page::Studio && music::quick::visible(app) {
                    order.push((None, Some(music::quick::FOCUS)));
                }
            }
            if !order.is_empty() {
                let current = if app.focus == Some(10) {
                    (Some(Action::Notifications), None)
                } else {
                    (app.shell.focus, app.focus)
                };
                let at = order.iter().position(|&entry| entry == current);
                let next = at.map_or(if back { order.len() - 1 } else { 0 }, |i| {
                    (i + if back { order.len() - 1 } else { 1 }) % order.len()
                });
                (app.shell.focus, app.focus) = order[next];
            }
            invalidate(hwnd);
            true
        }
        0x100 if matches!(wp, 13 | 32) && !modified && app.shell.focus.is_some() => {
            if lp & (1 << 30) == 0 {
                activate(hwnd, app, app.shell.focus.unwrap());
            }
            true
        }
        0x100 if matches!(wp, 13 | 32) && !modified && app.focus == Some(10) => {
            if lp & (1 << 30) == 0 {
                notice_bridge::open(hwnd, app, false);
            }
            true
        }
        0x100 if wp == 27 && app.shell.page == Page::Learning => {
            open_studio(hwnd, app);
            true
        }
        0x200..=0x202 => {
            let (x, y) = layout.logical_point(lp as i16 as i32, (lp >> 16) as i16 as i32);
            let hit = g.hit(x, y);
            if hit != app.shell.hover {
                app.shell.hover = hit;
                invalidate(hwnd);
            }
            if let Some(action) = hit {
                if msg == 0x201 {
                    app.shell.focus = Some(action);
                    activate(hwnd, app, action);
                }
                return true;
            }
            if msg == 0x201 {
                app.shell.focus = None;
            }
            // Legacy pointer targets must not survive under the new score.
            // The compact list and transport retain their own shared geometry.
            if app.book.is_home() {
                return true;
            }
            let bottom = g.keyboard.bottom();
            y < bottom + 5 && (app.shell.page == Page::Learning || !g.library.contains(x, y))
        }
        _ => false,
    }
}
