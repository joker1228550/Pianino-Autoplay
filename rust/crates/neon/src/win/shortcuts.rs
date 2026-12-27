use super::*;
use crate::shortcuts::{self as sc, ACTIONS, Control as C, Editor, Navigation};

pub(super) fn scope(app: &App) -> sc::Scope {
    if app.game.acapella.is_some() {
        sc::ACAPELLA
    } else if app.game.open {
        sc::GAME
    } else if app.sound.open {
        sc::SOUND
    } else if app.midi.step != 0 {
        sc::MIDI
    } else if app.calibration.active() {
        sc::CAL
    } else if app.book.open {
        if app.book.streams {
            sc::ARCHIVE
        } else if app.book.draft.is_some() {
            sc::EDIT
        } else {
            sc::NOTES
        }
    } else if let Some(panel) = app.practice.as_ref().and_then(|t| t.panel()) {
        if panel.page == crate::desk::Page::Review {
            sc::REVIEW
        } else {
            sc::LESSON
        }
    } else if app.placement.editing() {
        sc::HUD
    } else {
        sc::STUDIO
    }
}

pub(super) fn editor(hwnd: Handle, app: &mut App) {
    if app.state.busy() || app.pressed.is_some() || scope(app) != sc::STUDIO {
        return;
    }
    let mut p = Editor::new(app.keys);
    p.notice = app.binding_error.clone().unwrap_or_default();
    p.return_focus = app.focus;
    app.preferences = Some(p);
    app.hover = None;
    app.focus = None;
    sync_layer(hwnd, app);
    invalidate(hwnd)
}

pub(super) fn search(hwnd: Handle, app: &mut App) {
    let direct = app.preferences.is_none();
    if direct {
        editor(hwnd, app);
    }
    if let Some(panel) = app.preferences.as_mut() {
        panel.direct_search |= direct;
        panel.find();
        invalidate(hwnd);
    }
}

pub(super) fn open_data(hwnd: Handle, app: &mut App) {
    if app.data.is_some() {
        return;
    }
    let running = |phase| {
        matches!(
            phase,
            Phase::Opening | Phase::Playing | Phase::Stopping | Phase::CountIn
        )
    };
    if app.catalog.is_some()
        || running(app.player.read().0)
        || running(app.game.phase)
        || running(app.sound.phase)
        || app.midi.step == 3
        || app.midi.listening != 0
        || app.game.acapella.as_ref().is_some_and(|p| p.busy())
        || app.import.as_ref().is_some_and(|p| p.busy())
        || app
            .music
            .as_ref()
            .is_some_and(|p| p.busy() || running(p.deck.phase))
        || app.sound.exporting
        || app.staged()
        || app.pressed.is_some()
    {
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::Warnings,
                "Данные и место",
                "Закройте каталог, приостановите воспроизведение и дождитесь завершения текущей операции",
            ),
        );
        return;
    }
    // The document and its current mode remain the return destination.
    // Release only the preview/held notes before modal input takes over.
    source::stop(app);
    pause_practice(hwnd, app);
    app.shifts = 0;
    app.hover = None;
    data::open(hwnd, app);
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

/// An overlay must not turn its owner's assigned Stop into a text key.
/// Keep the same exact modifiers and no-repeat semantics as the dispatcher.
pub(super) fn modal_stop(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    if !(msg == 0x100 || (msg == 0x104 && wp == 0x79 && lp & (1 << 29) == 0)) || wp > 255 {
        return false;
    }
    // SAFETY: only the modifiers accompanying the focused window event.
    let down = |key| unsafe { GetKeyState(key) < 0 };
    if down(16) || down(18) || down(91) || down(92) {
        return false;
    }
    let key = wp as u16 | if down(17) { sc::CTRL } else { 0 };
    if app.keys.0[2] == 0 || key != app.keys.0[2] {
        return false;
    }
    if lp & (1 << 30) == 0 {
        notice_bridge::stop(hwnd, app);
    }
    true
}

fn close(hwnd: Handle, app: &mut App) {
    app.focus = app.preferences.take().and_then(|panel| panel.return_focus);
    app.hover = None;
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

/// The owned search draft is temporarily removed only for a read-only check
/// of the existing route guards. No window message or publication occurs
/// before the guard returns. Refusal restores that same draft and query.
fn navigation_available(app: &App, route: Navigation) -> Result<(), &'static str> {
    if app.book.is_home() && route != Navigation::PracticeHistory {
        return Err("Сначала откройте композицию");
    }
    if app.state.busy() || app.player.read().0.busy() {
        return Err("Остановите исполнение перед переходом к другому экрану");
    }
    let allowed = match route {
        Navigation::Automatic => {
            studio_mode::enabled(app, studio_mode::Action::Mode(studio_mode::Mode::Automatic))
        }
        Navigation::Manual => {
            studio_mode::enabled(app, studio_mode::Action::Mode(studio_mode::Mode::Manual))
        }
        Navigation::Assisted => assist_settings::available(app),
        Navigation::Learning => studio_mode::enabled(app, studio_mode::Action::Learning),
        Navigation::PracticeHistory => practice_history::available(app),
        Navigation::Rehearsal => rehearsal::available(app),
        Navigation::Fragment | Navigation::SavedReviews => lesson::entry_available(app),
        Navigation::CompletedReview => {
            if !app
                .practice
                .as_ref()
                .is_some_and(Training::completed_review_available)
            {
                return Err("Завершённого разбора пока нет. Откройте сохранённые разборы");
            }
            lesson::entry_available(app)
        }
    };
    if allowed {
        Ok(())
    } else {
        Err("Остановите исполнение, сохраните изменения и закройте текущую панель")
    }
}

fn navigate(hwnd: Handle, app: &mut App, route: Navigation) {
    let Some(mut panel) = app.preferences.take() else {
        return;
    };
    let guard = if panel.draft != app.keys {
        Err("Сначала сохраните или отмените изменения клавиш")
    } else {
        navigation_available(app, route)
    };
    if let Err(error) = guard {
        panel.notice = error.into();
        app.preferences = Some(panel);
        invalidate(hwnd);
        return;
    }
    let focus = app.focus;
    app.focus = panel.return_focus;
    app.hover = None;
    app.hud_error = None;
    let result = match route {
        Navigation::Assisted => assist_settings::open(hwnd, app),
        Navigation::PracticeHistory => practice_history::open(hwnd, app),
        Navigation::Rehearsal => {
            rehearsal::open(hwnd, app);
            if app.midi.step == 0 {
                Err(app.hud_error.take().unwrap_or_else(|| {
                    "Не удалось открыть MIDI-вход. Проверьте текущую композицию и состояние исполнения.".into()
                }))
            } else {
                Ok(())
            }
        }
        Navigation::Automatic | Navigation::Manual => {
            studio_mode::command(
                hwnd,
                app,
                studio_mode::Action::Mode(if route == Navigation::Automatic {
                    studio_mode::Mode::Automatic
                } else {
                    studio_mode::Mode::Manual
                }),
            );
            Ok(())
        }
        Navigation::Learning => {
            studio_mode::open_learning(hwnd, app);
            Ok(())
        }
        Navigation::Fragment | Navigation::CompletedReview | Navigation::SavedReviews => {
            let entry = match route {
                Navigation::Fragment => lesson::Entry::Fragment,
                Navigation::CompletedReview => lesson::Entry::Completed,
                _ => lesson::Entry::Saved,
            };
            lesson::open_entry(hwnd, app, entry);
            Ok(())
        }
    };
    if let Some(error) = result.err().or_else(|| app.hud_error.take()) {
        panel.notice = error;
        app.preferences = Some(panel);
        app.focus = focus;
    }
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub(super) fn select(hwnd: Handle, app: &mut App, c: C) {
    if let C::Navigate(route) = c {
        navigate(hwnd, app, route);
        return;
    }
    let Some(p) = app.preferences.as_mut() else {
        return;
    };
    if p.focus == C::Find && c == C::Cancel && !p.direct_search {
        p.select(p.group);
        invalidate(hwnd);
        return;
    }
    if !matches!(c, C::Swap | C::Keep) {
        p.focus = c;
        p.cancel_capture();
    }
    match c {
        C::Swap => p.confirm_swap(),
        C::Keep => p.cancel_capture(),
        C::Cancel => close(hwnd, app),
        C::Save => {
            let res = sc::location()
                .ok_or("Папка настроек Windows недоступна")
                .and_then(|path| sc::save(&path, &p.draft));
            if let Err(e) = res {
                p.notice = e.into();
                notice_bridge::emit(
                    hwnd,
                    app,
                    pianino_neon::notifications::Event::new(
                        pianino_neon::notifications::Category::Errors,
                        "Управление",
                        e,
                    ),
                );
            } else {
                app.keys = p.draft;
                app.binding_error = None;
                close(hwnd, app);
                notice_bridge::emit(
                    hwnd,
                    app,
                    pianino_neon::notifications::Event::new(
                        pianino_neon::notifications::Category::SettingsSaved,
                        "Управление",
                        "Сочетания клавиш сохранены",
                    ),
                );
            }
        }
        C::Group(g) => p.select(g),
        C::Bind(i) => p.listening = Some(i),
        C::Clear(i) => p.bind(i, 0),
        C::Find => p.find(),
        C::Undo => p.undo(),
        C::Reset => p.replace(sc::Bindings::default()),
        C::Empty => p.replace(sc::Bindings::empty()),
        C::Extended => p.replace(sc::Bindings::extended()),
        C::OpenData => {
            if p.draft != app.keys {
                p.notice = "Сначала сохраните или отмените изменения клавиш".into();
            } else {
                open_data(hwnd, app);
            }
        }
        C::OpenMidiImport => {
            if p.draft != app.keys {
                p.notice = "Сначала сохраните или отмените изменения клавиш".into();
            } else if let Err(error) = midi_import_settings::open(hwnd, app.ci) {
                p.notice = error;
            }
        }
        C::OpenKeyboardTiming => {
            if p.draft != app.keys {
                p.notice = "Сначала сохраните или отмените изменения клавиш".into();
            } else if let Err(error) = keyboard_timing_settings::open(hwnd, app.ci) {
                p.notice = error;
            }
        }
        C::OpenAppearance => {
            if p.draft != app.keys {
                p.notice = "Сначала сохраните или отмените изменения клавиш".into();
            } else if let Err(error) = app.appearance.open() {
                p.notice = error.into();
            }
        }
        C::OpenUpdates => {
            if let Err(error) = super::open_updates(hwnd, app)
                && let Some(panel) = app.preferences.as_mut()
            {
                panel.notice = error;
            }
        }
        C::OpenDiagnostics => {
            if p.draft != app.keys {
                p.notice = "Сначала сохраните или отмените изменения клавиш".into();
            } else if app.player.read().0.busy()
                || app
                    .audition
                    .as_ref()
                    .is_some_and(|(_, player)| player.read().0.busy())
            {
                p.notice = "Сначала остановите прослушивание".into();
            } else if let Err(error) = diagnostic_export::open(hwnd, app.ci) {
                p.notice = error;
            }
        }
        C::OpenAudioDiagnostics => {
            if p.draft != app.keys {
                p.notice = "Сначала сохраните или отмените изменения клавиш".into();
            } else if let Err(error) = audio_diagnostics::open(hwnd, app)
                && let Some(panel) = app.preferences.as_mut()
            {
                panel.notice = error;
            }
        }
        C::OpenHelp => {
            let diagnostics = p.draft == app.keys && !notice_bridge::performing(app);
            if let Err(error) = help::open(
                hwnd,
                app.ci,
                app.keys,
                app.appearance.applied.text_scale.percent(),
                diagnostics,
            ) && let Some(panel) = app.preferences.as_mut()
            {
                panel.notice = error;
            }
        }
        C::OpenPlayback => {
            if p.draft != app.keys {
                p.notice = "Сначала сохраните или отмените изменения клавиш".into();
            } else if app.player.read().0.busy()
                || app
                    .audition
                    .as_ref()
                    .is_some_and(|(_, player)| player.read().0.busy())
            {
                p.notice = "Сначала остановите прослушивание".into();
            } else if let Err(error) = playback_settings::open(hwnd, app.ci) {
                p.notice = error;
            }
        }
        C::OpenPreparation => {
            if p.draft != app.keys {
                p.notice = "Сначала сохраните или отмените изменения клавиш".into();
            } else if let Err(error) = preparation_settings::open(hwnd, app.ci) {
                p.notice = error;
            }
        }
        C::Navigate(_) => unreachable!("navigation is handled before editor focus changes"),
    }
    invalidate(hwnd);
}
pub(super) fn quick_action(hwnd: Handle, app: &mut App, k: usize) {
    if matches!(k, 0x50 | sc::CATALOG) {
        let Some(panel) = app.preferences.as_mut() else {
            return;
        };
        if panel.draft != app.keys {
            panel.notice = "Сначала сохраните или отмените изменения клавиш".into();
            invalidate(hwnd);
            return;
        }
        close(hwnd, app);
    }
    tool(hwnd, app, k)
}
pub(super) fn tool(hwnd: Handle, app: &mut App, k: usize) {
    match k {
        sc::CATALOG => catalog::open(hwnd, app),
        0x804 => editor(hwnd, app),
        sc::DATA => open_data(hwnd, app),
        sc::FILE => document::request(hwnd, app, None),
        sc::NEW => document::create(hwnd, app),
        0x4d if !app.state.busy() => {
            app.player.rehearse = !app.player.rehearse;
            sync_layer(hwnd, app);
            invalidate(hwnd);
        }
        0x21 | 0x22 | 0x4e
            if !app.state.busy() && !lesson::running(app) && app.pending.is_none() =>
        {
            if let Some(t) = &app.practice {
                let speed = t.session.speed();
                let setup = match k {
                    0x21 if speed < 100 => Setup::Speed(match speed {
                        50 => 70,
                        70 => 85,
                        _ => 100,
                    }),
                    0x22 if speed > 50 => Setup::Speed(match speed {
                        100 => 85,
                        85 => 70,
                        _ => 50,
                    }),
                    0x4e if t.hints
                        && t.session.offer().is_some()
                        && app.state == Phase::Finished =>
                    {
                        Setup::Accept
                    }
                    _ => return,
                };
                if prepare(hwnd, app, setup) {
                    refresh(hwnd, app);
                }
            }
        }
        _ => {
            if desktop_settings::hud_command(hwnd, app, k, false) {
                if app.placement.editing() {
                    pause_practice(hwnd, app);
                }
                sync_layer(hwnd, app);
                invalidate(hwnd);
            }
        }
    }
}
fn panel_key(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    wp: usize,
    ctrl: bool,
    shift: bool,
) {
    let p = app.preferences.as_mut().unwrap();
    if matches!(wp, 16..=18 | 0x5b | 0x5c) {
        return;
    }
    let selected = match p.focus {
        C::Find => p.selected_binding(),
        C::Bind(i) | C::Clear(i) => Some(i),
        _ => None,
    };
    if ctrl
        && !shift
        && wp == 13
        && p.listening.is_none()
        && selected.is_some_and(|i| ACTIONS[i].command == sc::CATALOG)
    {
        if p.draft != app.keys {
            p.notice = "Сначала сохраните или отмените изменения клавиш".into();
        } else {
            close(hwnd, app);
            catalog::open(hwnd, app);
        }
        return;
    }
    if p.focus == C::Find {
        match wp {
            27 => select(hwnd, app, C::Cancel),
            13 => {
                if let Some(item) = p.selected_setting() {
                    let target = item.control;
                    select(hwnd, app, target);
                } else {
                    p.accept_match();
                }
            }
            0x26 | 0x28 => p.cycle(wp == 0x26),
            9 => p.select(p.group),
            _ => {}
        }
        return;
    }
    if wp == 27 {
        if p.listening.is_some() {
            p.cancel_capture()
        } else {
            close(hwnd, app)
        }
        return;
    }
    if let Some(i) = p.listening {
        if wp == 13 && !ctrl && !shift && p.swap.is_some() {
            p.confirm_swap();
            return;
        }
        if shift || wp > 255 {
            p.swap = None;
            p.notice = "Используйте клавишу без Shift".into();
            return;
        }
        p.bind(
            i,
            if wp == 46 {
                0
            } else {
                wp as u16 | if ctrl { sc::CTRL } else { 0 }
            },
        );
        return;
    }
    if ctrl {
        p.control_key(wp);
        return;
    }
    match wp {
        9 => {
            let v = layout.shortcut_controls(p);
            let j = v.iter().position(|a| a.0 == p.focus).unwrap_or(0);
            p.focus = v[(j + if shift { v.len() - 1 } else { 1 }) % v.len()].0;
            if p.focus == C::Find {
                p.find();
            }
        }
        0x25 | 0x27 => p.cycle_group(wp == 0x25),
        0x26 | 0x28 => {
            let rows: Vec<_> = p.rows().collect();
            let i = match p.focus {
                C::Bind(i) | C::Clear(i) => rows.iter().position(|x| *x == i).unwrap_or(0),
                _ => 0,
            };
            p.focus = C::Bind(rows[(i + if wp == 0x26 { rows.len() - 1 } else { 1 }) % rows.len()]);
        }
        46 => {
            if let C::Bind(i) | C::Clear(i) = p.focus {
                p.bind(i, 0)
            }
        }
        13 | 32 => {
            let c = p.focus;
            select(hwnd, app, c)
        }
        _ => {}
    }
}
pub(super) fn panel(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let Some(p) = app.preferences.as_mut() else {
        return false;
    };
    match msg {
        0x102 => {
            // Consume WM_CHAR even after Escape or Enter. A modal panel must
            // never forward a character to the underlying music document.
            if p.focus == C::Find
                && let Ok(code) = u32::try_from(wp)
                && let Some(c) = char::from_u32(code)
            {
                p.input(c);
                invalidate(hwnd);
            }
        }
        0x08 => {
            p.lost_focus();
            invalidate(hwnd);
            return false;
        }
        0x100 | 0x104 if msg == 0x100 || (wp == 0x79 && lp & (1 << 29) == 0) => {
            if lp & (1 << 30) == 0 {
                // SAFETY: no hook, only modifiers delivered with the focused window event.
                let (ctrl, shift, alt) = unsafe {
                    (
                        GetKeyState(17) < 0,
                        GetKeyState(16) < 0,
                        GetKeyState(18) < 0 || GetKeyState(91) < 0 || GetKeyState(92) < 0,
                    )
                };
                if !alt {
                    panel_key(hwnd, app, layout, wp, ctrl, shift);
                }
                invalidate(hwnd);
            }
        }
        0x200..=0x202 => {
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            let hit = layout.shortcut_hit(p, x, y);
            if msg == 0x201 {
                if let Some(c) = hit {
                    select(hwnd, app, c)
                } else if p.focus != C::Find
                    && p.swap.is_none()
                    && p.group == 0
                    && let Some(k) = layout.quick_hit(app, x, y)
                {
                    quick_action(hwnd, app, k)
                }
            } else if p.hover != hit {
                p.hover = hit;
                invalidate(hwnd)
            }
        }
        0x20a => {
            let delta = (wp >> 16) as i16;
            if delta != 0 && p.listening.is_none() && p.swap.is_none() {
                if p.focus == C::Find {
                    p.cycle(delta > 0);
                } else {
                    p.cycle_group(delta > 0);
                }
                invalidate(hwnd);
            }
        }
        _ => return false,
    }
    true
}
pub(super) fn metric(app: &App, i: usize, n: usize) -> isize {
    let p = app.preferences.as_ref();
    match i {
        120 => p.is_some() as isize,
        121 => app.keys.count() as isize,
        122 => app.keys.0.get(n).map_or(-1, |x| *x as isize),
        123 => p.map_or(-1, |p| p.draft.count() as isize),
        124 => p.and_then(|p| p.listening).map_or(-1, |x| x as isize),
        125 => p.is_some_and(|p| !p.notice.is_empty()) as isize,
        126 => p.and_then(|p| p.draft.0.get(n)).map_or(-1, |x| *x as isize),
        127 => ACTIONS.len() as isize,
        128 => app.player.rehearse as isize,
        129 => app.binding_error.is_some() as isize,
        130 => app
            .placement
            .settings()
            .percentages()
            .get(n)
            .map_or(-1, |v| *v as isize),
        131 => app.placement.editing() as isize,
        132 => p.map_or(-1, |p| p.matches.len() as isize),
        133 => p.is_some_and(|p| p.focus == C::Find) as isize,
        134 => p.map_or(-1, |p| p.group as isize),
        135 => p.map_or(-1, |p| p.setting_match_count() as isize),
        136 => p.map_or(-1, |p| p.match_count() as isize),
        137 => p.map_or(-1, |p| {
            p.selected_setting()
                .map_or(0, sc::SettingDestination::diagnostic_id)
        }),
        138 => p.map_or(-1, |p| p.cursor as isize),
        139 => p.is_some_and(|p| p.draft != app.keys) as isize,
        _ => -1,
    }
}

/// Convert keyboard events once, before any view sees the logical command.
/// Pitch owns printable keys throughout a live practice. Mouse IDs bypass this.
pub(super) fn key(hwnd: Handle, app: &mut App, wp: usize, lp: isize) -> Option<isize> {
    if wp > 255 {
        return None;
    }
    let repeat = lp & (1 << 30) != 0;
    // SAFETY: the queue is private to the foreground window's thread.
    let down = |k| unsafe { GetKeyState(k) < 0 };
    if down(18) || down(91) || down(92) {
        return None;
    }
    if wp == 16 {
        app.shifts |= shift_mask(lp);
        return Some(0);
    }
    let shift = app.shifts != 0 || down(16);
    let ctrl = down(17);
    let view = scope(app);
    if view == sc::CAL && !ctrl && calibrate::exercise::edge(app, lp, shift, true) {
        return Some(0);
    }
    let live =
        view == sc::STUDIO && app.state.busy() && (app.practice.is_some() || app.manual.is_some());
    if live && !ctrl && app.manual.is_some() && app.keyboard.pitch(lp, shift).is_some() {
        manual::down(hwnd, app, lp, shift, repeat);
        return Some(0);
    }
    if live && !ctrl {
        if app.state != Phase::Paused
            && app.state != Phase::CountPaused
            && let Some(note) = app.keyboard.pitch(lp, shift)
        {
            if app
                .practice
                .as_ref()
                .is_none_or(|t| app.keyboard.held(lp, &t.held).is_none())
            {
                note_down(hwnd, app, note, repeat);
            }
            return Some(0);
        }
        if matches!(wp,0x30..=0x39|0x41..=0x5a) {
            return Some(0);
        }
    }
    // The lesson and note editors expect the main keyboard's plus/minus
    // commands. Keep the same modifier, repeat and scope restrictions.
    let wp = match wp {
        0x6b => 0xbb,
        0x6d => 0xbd,
        _ => wp,
    };
    // Home is also the default global HUD shortcut. The focused timeline
    // owns unmodified navigation before configurable global dispatch.
    if !ctrl
        && !shift
        && view == sc::STUDIO
        && app.focus == Some(playback::SEEK_FOCUS)
        && playback::seek_visible(app)
        && matches!(wp, 0x23 | 0x24 | 0x25 | 0x27)
    {
        let at = app.player.read().1;
        let end = app.duration.saturating_sub(1);
        let delta = 5 * u64::from(pianino_preview::RATE);
        let next = match wp {
            0x24 => 0,
            0x23 => end,
            0x25 => at.saturating_sub(delta),
            _ => at.saturating_add(delta).min(end),
        };
        playback::seek_to(hwnd, app, next);
        return Some(0);
    }
    let k = wp as u16 | if ctrl { sc::CTRL } else { 0 };
    let resolved = app.keys.resolve(view, k);
    if !shift && !repeat && sc::main_search(&app.keys, view, k) {
        search(hwnd, app);
        return Some(0);
    }
    let chord = live
        && app.keyboard == keys::Mapping::Virtual
        && matches!(resolved, Some(sc::START | sc::PAUSE | sc::STOP))
        && !ctrl;
    if repeat && view == sc::CAL && matches!(wp, 0x25 | 0x27) {
        return Some(0);
    }
    let navigation = matches!(wp, 9 | 0xbb) || (view == sc::CAL && wp == 27);
    if shift && !chord && !navigation {
        return Some(0);
    }
    let command = if let Some(c) = resolved {
        if repeat {
            return Some(0);
        }
        c
    } else {
        // Reserved navigation has no letter or function-key fallbacks.
        if ctrl || repeat && !matches!(wp, 0x25..=0x28 | 0xbb | 0xbd) {
            return Some(0);
        }
        match wp {
            9 if shift && view == sc::NOTES => crate::notes::selection::FOCUS,
            32 if view == sc::NOTES && (app.book.selecting() || app.book.rack.is_some()) => wp,
            9 | 13 | 27 | 0x25..=0x28 => wp,
            32 if matches!(
                view,
                sc::CAL | sc::LESSON | sc::STUDIO | sc::ACAPELLA | sc::HUD
            ) =>
            {
                wp
            }
            0x21..=0x24
                if matches!(
                    view,
                    sc::NOTES | sc::SOUND | sc::GAME | sc::HUD | sc::REVIEW
                ) =>
            {
                wp
            }
            0xbb | 0xbd if matches!(view, sc::HUD | sc::LESSON | sc::EDIT) => wp,
            _ => return Some(0),
        }
    };
    if command == sc::DATA {
        open_data(hwnd, app);
        return Some(0);
    }
    if matches!(command, sc::NOTIFICATIONS | sc::NOTIFICATION_SETTINGS) {
        notice_bridge::open(hwnd, app, command == sc::NOTIFICATION_SETTINGS);
        return Some(0);
    }
    if command == sc::CATALOG {
        catalog::open(hwnd, app);
        return Some(0);
    }
    if view == sc::HUD && matches!(command, 9 | 13 | 32) {
        if command == 9 {
            desktop_settings::hud_tab(app, shift);
        } else {
            desktop_settings::hud_activate(hwnd, app);
        }
        sync_layer(hwnd, app);
        invalidate(hwnd);
        return Some(0);
    }
    if view == sc::ACAPELLA {
        if command == 9 && shift {
            game::acapella_tab(hwnd, app, true);
        } else {
            game::command(hwnd, app, if command == 32 { 13 } else { command });
        }
        return Some(0);
    }
    if app.manual.is_some() {
        manual::key(hwnd, app, command, shift);
        return Some(0);
    }
    match view {
        sc::GAME => game::keyboard(hwnd, app, command, shift),
        sc::SOUND => sound::keyboard(hwnd, app, command),
        sc::MIDI => rehearsal::keyboard(hwnd, app, command, shift),
        sc::CAL => calibrate::command(hwnd, app, command),
        sc::NOTES | sc::EDIT | sc::ARCHIVE => {
            source::handle(hwnd, app, command);
            // TranslateMessage already queued the character of the key
            // that opened the editor. Never let it edit the new document.
            if command == crate::notes::writing::OPEN
                && matches!(wp, 0x30..=0x39 | 0x41..=0x5a | 8)
                && let Some(e) = &mut app.book.text
            {
                e.suppress_scan = Some((lp >> 16) & 255);
            }
        }
        sc::LESSON | sc::REVIEW => {
            lesson::handle(hwnd, app, if command == sc::START { 13 } else { command })
        }
        _ => match command {
            sc::START..=sc::STOP => {
                if app.practice.is_some() && app.placement.editing() && command != sc::STOP {
                    app.placement.cancel();
                }
                action(hwnd, app, command - sc::START)
            }
            _ if view == sc::HUD => {
                desktop_settings::hud_command(hwnd, app, command, repeat);
                sync_layer(hwnd, app);
                invalidate(hwnd);
            }
            sc::FILE | sc::NEW => {
                tool(hwnd, app, command);
                if matches!(wp, 0x30..=0x39 | 0x41..=0x5a | 8)
                    && let Some(e) = &mut app.book.text
                {
                    e.suppress_scan = Some((lp >> 16) & 255);
                }
            }
            0x4d | 0x48 | 0x50 => tool(hwnd, app, command),
            0x78 => game::open(hwnd, app),
            0x77 => sound::open(hwnd, app),
            0x76 => rehearsal::open(hwnd, app),
            0x75 => calibrate::command(hwnd, app, command),
            0x45 if source::available(app) => source::handle(hwnd, app, command),
            8 => switch_keyboard(hwnd, app),
            0x42 | 27 if !app.state.busy() && (command == 0x42 || lesson::running(app)) => {
                lesson::handle(hwnd, app, command)
            }
            0x21 | 0x22 | 0x4e => tool(hwnd, app, command),
            9 => {
                let mut slots = Vec::new();
                if studio_mode::visible(app) {
                    if studio_mode::navigation_enabled(app) {
                        slots.extend((0..8).map(|i| studio_mode::NAV_FOCUS + i));
                    }
                    slots.extend(
                        studio_mode::ACTIONS
                            .iter()
                            .enumerate()
                            .filter(|(_, action)| studio_mode::enabled(app, **action))
                            .map(|(i, _)| studio_mode::FOCUS + i),
                    );
                }
                slots.extend([0, 1, 2, 3]);
                let return_review = crate::training::reviews::RETURN_REVIEW;
                if lesson::enabled(app, return_review) {
                    slots.push(return_review);
                }
                if !app.state.busy() {
                    slots.push(4);
                    if app.practice.is_none() {
                        slots.push(5);
                    }
                }
                slots.push(6);
                if !app.state.busy() && app.practice.is_none() {
                    slots.extend([7, 8, 9]);
                    if source::available(app) {
                        slots.push(11);
                        if game::entry_available(app) {
                            slots.extend([game::SETUP_FOCUS, game::ENTRY_FOCUS]);
                        }
                    }
                }
                if game::assist_available(app) {
                    slots.push(game::ASSIST_FOCUS);
                }
                if app.practice.is_some() && source::available(app) {
                    slots.push(11);
                }
                slots.push(10);
                if playback::seek_visible(app) {
                    slots.push(playback::SEEK_FOCUS);
                }
                if music::quick::visible(app) {
                    slots.push(music::quick::FOCUS);
                }
                let focused = app.focus.or_else(|| {
                    app.practice
                        .as_ref()
                        .and_then(|t| t.history_focus.filter(|&key| key == return_review))
                });
                let at = focused.and_then(|v| slots.iter().position(|&x| x == v));
                let pos = at.map_or(if shift { slots.len() - 1 } else { 0 }, |i| {
                    (i + if shift { slots.len() - 1 } else { 1 }) % slots.len()
                });
                app.focus = Some(slots[pos]);
                if let Some(t) = app.practice.as_mut().filter(|t| t.is_saved_clip_active()) {
                    t.history_focus = (slots[pos] == return_review).then_some(return_review);
                }
                invalidate(hwnd);
            }
            13 | 32 => {
                if studio_mode::visible(app)
                    && let Some(index) = app
                        .focus
                        .and_then(|focus| focus.checked_sub(studio_mode::NAV_FOCUS))
                        .filter(|&index| index < 8)
                {
                    studio_mode::navigate(hwnd, app, index);
                    return Some(0);
                }
                if let Some(control) = studio_mode::focus_action(app.focus) {
                    studio_mode::command(hwnd, app, control);
                    return Some(0);
                }
                let return_review = crate::training::reviews::RETURN_REVIEW;
                let return_focused = app.focus == Some(return_review)
                    || (app.focus.is_none()
                        && app
                            .practice
                            .as_ref()
                            .is_some_and(|t| t.history_focus == Some(return_review)));
                if return_focused && lesson::enabled(app, return_review) {
                    lesson::handle(hwnd, app, return_review);
                    return Some(0);
                }
                if let Some(i) = app.focus {
                    match i {
                        4 => editor(hwnd, app),
                        5 => tool(hwnd, app, sc::FILE),
                        6 => tool(hwnd, app, 0x48),
                        8 => versions::open(hwnd, app),
                        9 => music::open(hwnd, app),
                        10 => notice_bridge::open(hwnd, app, false),
                        11 => source::handle(hwnd, app, 0x45),
                        game::ENTRY_FOCUS if game::entry_available(app) => game::open(hwnd, app),
                        game::SETUP_FOCUS => game::open_setup(hwnd, app),
                        game::ASSIST_FOCUS => game::toggle_assist(hwnd, app),
                        game::ENTRY_FOCUS => {}
                        playback::SEEK_FOCUS | music::quick::FOCUS => {}
                        7 => {
                            tool(hwnd, app, sc::NEW);
                            if let Some(e) = &mut app.book.text {
                                e.suppress_scan = Some((lp >> 16) & 255);
                            }
                        }
                        _ => action(hwnd, app, i),
                    }
                }
            }
            0x25..=0x28 if app.focus == Some(3) => {
                let v = app.player.volume();
                app.player
                    .set_volume(if command == 0x25 || command == 0x28 {
                        v.saturating_sub(5)
                    } else {
                        v.saturating_add(5)
                    });
                invalidate(hwnd)
            }
            _ => {}
        },
    }
    Some(0)
}
