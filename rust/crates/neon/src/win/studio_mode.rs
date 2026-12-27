//! Explicit Studio navigation. Every entry prepares or opens a product route;
//! only the existing transport handlers can start audio or game input.
use super::*;
pub(crate) use pianino_neon::studio_navigation::{ACTIONS, Action, Mode, Place};

pub const FOCUS: usize = 0x1400;
pub const NAV_FOCUS: usize = 0x1420;
pub const LEARN_FOCUS: usize = 0x1440;
pub const LEARNING: [&str; 8] = [
    "Оценить уровень",
    "Настроить полуавтомат",
    "Учить фрагмент",
    "Разбор игры",
    "История и прогресс",
    "MIDI-вход и запись",
    "Назад в студию",
    "Раскладка",
];

#[derive(Default)]
pub struct State {
    pub place: Place,
    pub game_mode: Mode,
    pending_game: Option<Mode>,
    pub learning: bool,
}

pub fn mode(app: &App) -> Mode {
    if app.practice.is_some() {
        Mode::Assisted
    } else if app.manual.is_some() {
        Mode::Manual
    } else if app.studio.place == Place::Game {
        app.studio.game_mode
    } else {
        Mode::Automatic
    }
}

pub fn visible(app: &App) -> bool {
    !app.book.is_home()
        && !app.book.open
        && !app.studio.learning
        && app.catalog.is_none()
        && app.import.is_none()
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
        && !app.placement.editing()
        && app.practice.as_ref().is_none_or(|t| t.panel().is_none())
}

pub fn enabled(app: &App, action: Action) -> bool {
    if !visible(app) || !source::available(app) || app.pending.is_some() || app.pressed.is_some() {
        return false;
    }
    match action {
        Action::Mode(Mode::Assisted) => {
            if app.studio.place == Place::Game {
                assist_settings::available(app)
            } else {
                game::assist_available(app)
            }
        }
        Action::Mode(Mode::Automatic | Mode::Manual) => {
            !app.book.dirty() && app.game.active.is_none()
        }
        Action::Place(Place::Game) => {
            !app.book.dirty() && (mode(app) != Mode::Assisted || assist_settings::available(app))
        }
        Action::Sound => sound::review_allows_sound(app.practice.as_ref()),
        _ => true,
    }
}

pub fn chosen(app: &App, action: Action) -> bool {
    match action {
        Action::Mode(value) => mode(app) == value,
        Action::Place(value) => app.studio.place == value,
        _ => false,
    }
}

pub fn focus_action(focus: Option<usize>) -> Option<Action> {
    focus
        .and_then(|value| value.checked_sub(FOCUS))
        .and_then(|i| ACTIONS.get(i).copied())
}

fn game_setup(hwnd: Handle, app: &mut App, mode: Mode) {
    if mode == Mode::Assisted {
        let before = (app.studio.place, app.studio.game_mode);
        app.studio.place = Place::Game;
        app.studio.game_mode = Mode::Assisted;
        app.studio.pending_game = None;
        if let Err(error) = assist_settings::open(hwnd, app) {
            (app.studio.place, app.studio.game_mode) = before;
            app.hud_error = Some(error);
        }
        return;
    }
    if app.practice.is_some() {
        game::toggle_assist(hwnd, app);
        if app.practice.is_some() {
            return;
        }
    }
    app.studio.place = Place::Game;
    app.studio.game_mode = mode;
    app.studio.pending_game = Some(mode);
    game::open_setup(hwnd, app);
}

/// Called only when the actual game setup has finished opening. Mode choice
/// uses the normal settings command; no Arm/Start command is dispatched.
pub(super) fn apply_game_mode(hwnd: Handle, app: &mut App) {
    if app.game.acapella.is_some()
        && let Some(mode) = app.studio.pending_game.take()
    {
        let key = match mode {
            Mode::Automatic => game::acapella::MODE,
            Mode::Manual => game::acapella::MODE_MANUAL,
            Mode::Assisted => return,
        };
        game::command(hwnd, app, key);
    }
}

pub fn command(hwnd: Handle, app: &mut App, action: Action) {
    if !enabled(app, action) {
        return;
    }
    app.hud_error = None;
    match action {
        Action::Mode(value) if app.studio.place == Place::Game => game_setup(hwnd, app, value),
        Action::Mode(Mode::Automatic) => {
            if app.practice.is_some() {
                game::toggle_assist(hwnd, app);
            }
        }
        Action::Mode(Mode::Assisted) => {
            if app.practice.is_none() {
                game::toggle_assist(hwnd, app);
            }
        }
        Action::Mode(Mode::Manual) => {
            if let Err(error) = manual::enter_source(hwnd, app) {
                app.hud_error = Some(error.into());
            }
        }
        Action::Place(Place::Computer) => {
            let requested = mode(app);
            let previous = app.studio.place;
            app.studio.place = Place::Computer;
            app.studio.pending_game = None;
            if requested == Mode::Manual
                && let Err(error) = manual::enter_source(hwnd, app)
            {
                app.studio.place = previous;
                app.hud_error = Some(error.into());
            }
            if requested == Mode::Assisted
                && app.practice.is_none()
                && let Err(error) = assist_settings::open(hwnd, app)
            {
                app.hud_error = Some(error);
            }
        }
        Action::Place(Place::Game) => game_setup(hwnd, app, mode(app)),
        Action::Learning => open_learning(hwnd, app),
        Action::Sound => sound::open(hwnd, app),
        Action::Mapping => switch_keyboard(hwnd, app),
    }
    invalidate(hwnd);
}

pub(super) fn before_start(hwnd: Handle, app: &mut App) -> bool {
    if visible(app) && app.studio.place == Place::Game {
        game_setup(hwnd, app, app.studio.game_mode);
        invalidate(hwnd);
        return true;
    }
    false
}

fn reset_focus(app: &mut App) {
    app.focus = None;
    app.hover = None;
    app.pressed = None;
}

pub fn open_learning(hwnd: Handle, app: &mut App) {
    if !source::available(app) || app.pending.is_some() || app.book.open {
        return;
    }
    app.studio.learning = true;
    reset_focus(app);
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub fn learn_enabled(app: &App, index: usize) -> bool {
    if !app.studio.learning || app.loading.active() || app.state.busy() {
        return false;
    }
    match index {
        0 => calibrate::exercise::available(app),
        1 => !app.book.is_home() && (app.practice.is_some() || game::assist_available(app)),
        2 => lesson::entry_available(app),
        4 => practice_history::available(app),
        3 => {
            lesson::entry_available(app)
                && app
                    .practice
                    .as_ref()
                    .is_some_and(Training::completed_review_available)
        }
        5 => rehearsal::available(app),
        6 | 7 => true,
        _ => false,
    }
}

pub fn learn(hwnd: Handle, app: &mut App, index: usize) {
    if !learn_enabled(app, index) {
        return;
    }
    if index == 7 {
        switch_keyboard(hwnd, app);
        invalidate(hwnd);
        return;
    }
    app.studio.learning = false;
    reset_focus(app);
    match index {
        0 => calibrate::exercise::open(hwnd, app),
        1 if app.practice.is_none() => game::toggle_assist(hwnd, app),
        1 => {
            if let Err(error) = assist_settings::open(hwnd, app) {
                app.hud_error = Some(error);
            }
        }
        2 => lesson::open_entry(hwnd, app, lesson::Entry::Fragment),
        3 => lesson::open_entry(hwnd, app, lesson::Entry::Completed),
        4 => {
            if let Err(error) = practice_history::open(hwnd, app) {
                app.hud_error = Some(error);
            }
        }
        5 => rehearsal::open(hwnd, app),
        _ => {}
    }
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub fn navigate(hwnd: Handle, app: &mut App, index: usize) {
    if index >= 8 || !navigation_enabled(app) {
        return;
    }
    app.studio.learning = false;
    reset_focus(app);
    match index {
        0 => {}
        1 => open_learning(hwnd, app),
        2 | 3 => catalog::open_section(hwnd, app, index == 3),
        4 => import::open(app),
        5 => recognition::open(hwnd, app),
        6 => shortcuts::editor(hwnd, app),
        7 => {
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
        _ => {}
    }
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub fn navigation_enabled(app: &App) -> bool {
    !app.loading.active() && !app.state.busy() && app.pending.is_none() && app.pressed.is_none()
}

pub(super) fn learning_route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if !app.studio.learning {
        return false;
    }
    match msg {
        0x200..=0x202 => {
            let hit = layout.learning_hit(lp as i16 as i32, (lp >> 16) as i16 as i32);
            app.hover = hit.map(|i| LEARN_FOCUS + i);
            if msg == 0x201 {
                if let Some(index) =
                    layout.navigation_hit(lp as i16 as i32, (lp >> 16) as i16 as i32)
                {
                    navigate(hwnd, app, index);
                } else if let Some(index) = hit {
                    learn(hwnd, app, index);
                }
            }
        }
        0x100 if lp & (1 << 30) == 0 => {
            if unsafe { GetKeyState(17) < 0 || GetKeyState(18) < 0 } {
                return true;
            }
            match wp {
                27 => learn(hwnd, app, 6),
                9 => {
                    let mut order: Vec<_> = (0..8).map(|i| NAV_FOCUS + i).collect();
                    order.extend(
                        (0..LEARNING.len())
                            .filter(|&i| learn_enabled(app, i))
                            .map(|i| LEARN_FOCUS + i),
                    );
                    let reverse = unsafe { GetKeyState(16) < 0 };
                    let at = app.focus.and_then(|i| order.iter().position(|&v| v == i));
                    let index = at.map_or(if reverse { order.len() - 1 } else { 0 }, |i| {
                        (i + if reverse { order.len() - 1 } else { 1 }) % order.len()
                    });
                    app.focus = Some(order[index]);
                }
                13 | 32 => {
                    if let Some(focus) = app.focus {
                        if (NAV_FOCUS..NAV_FOCUS + 8).contains(&focus) {
                            navigate(hwnd, app, focus - NAV_FOCUS);
                        } else if (LEARN_FOCUS..LEARN_FOCUS + LEARNING.len()).contains(&focus) {
                            learn(hwnd, app, focus - LEARN_FOCUS);
                        }
                    }
                }
                _ => {}
            }
        }
        0x100..=0x109 | 0x20a => {}
        _ => return false,
    }
    invalidate(hwnd);
    true
}
