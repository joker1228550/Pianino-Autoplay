//! Empty studio: only document selection, creation, library and settings.
//! No transport, note editor, HUD or export command can reach the empty book.
use super::*;

// Only a successful command on the loaded profile may acknowledge a
// trial. A timer, focus change or a newly created HWND cannot do it.
fn acknowledge(hwnd: Handle, app: &mut App) {
    use std::io::Write;
    if app.trial.is_none() || app.binding_error.is_some() || app.state != Phase::Ready {
        return;
    }
    let (Some(panel), Some(path)) = (&app.music, sc::location()) else {
        return;
    };
    // SAFETY: the current thread owns this top-level window.
    if unsafe { IsWindowVisible(hwnd) } == 0
        || panel.lib.directory() != path.with_file_name("Music")
        || !sc::load(&path).is_ok_and(|current| current.0 == app.keys.0)
        || panel.lib.verify_current().is_err()
    {
        return;
    }
    if let Some(challenge) = app.trial.take() {
        let frame = challenge.reply(std::process::id());
        let mut pipe = std::io::stdout().lock();
        let _ = pipe.write_all(&frame).and_then(|_| pipe.flush());
    }
}

pub(super) fn activate(hwnd: Handle, app: &mut App, action: usize) {
    app.hud_error = None;
    match action {
        0 => document::request(hwnd, app, None),
        1 => document::create(hwnd, app),
        2 => {
            music::open(hwnd, app);
            acknowledge(hwnd, app);
        }
        3 => versions::open(hwnd, app),
        4 => shortcuts::editor(hwnd, app),
        5 => recognition::open(hwnd, app),
        6 => import::open(app),
        _ => {}
    }
    invalidate(hwnd);
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    match msg {
        0x100 | 0x104 => {
            if lp & (1 << 30) != 0 || wp > 255 {
                return true;
            }
            // SAFETY: query only the modifiers delivered to this window.
            let down = |k| unsafe { GetKeyState(k) < 0 };
            if down(18) || down(91) || down(92) {
                return false;
            }
            let ctrl = down(17);
            let shift = down(16);
            let key = wp as u16 | if ctrl { sc::CTRL } else { 0 };
            if !shift && sc::main_search(&app.keys, sc::STUDIO, key) {
                shortcuts::search(hwnd, app);
                return true;
            }
            match app.keys.resolve(sc::STUDIO, key) {
                Some(sc::STOP) if !shift => notice_bridge::stop(hwnd, app),
                Some(sc::FILE) => activate(hwnd, app, 0),
                Some(sc::NEW) => activate(hwnd, app, 1),
                Some(sc::CATALOG) => catalog::open(hwnd, app),
                Some(sc::DATA) if !shift => shortcuts::open_data(hwnd, app),
                Some(command @ (sc::NOTIFICATIONS | sc::NOTIFICATION_SETTINGS)) if !shift => {
                    notice_bridge::open(hwnd, app, command == sc::NOTIFICATION_SETTINGS);
                }
                _ if !ctrl && wp == 9 => {
                    let order: Vec<_> = (0..8)
                        .map(|i| studio_mode::NAV_FOCUS + i)
                        .chain(0..7)
                        .collect();
                    let at = app.focus.and_then(|v| order.iter().position(|&i| i == v));
                    let next = at.map_or(if shift { order.len() - 1 } else { 0 }, |i| {
                        (i + if shift { order.len() - 1 } else { 1 }) % order.len()
                    });
                    app.focus = Some(order[next]);
                }
                _ if !ctrl && !shift && matches!(wp, 13 | 32) => {
                    if let Some(action) = app.focus {
                        if (studio_mode::NAV_FOCUS..studio_mode::NAV_FOCUS + 8).contains(&action) {
                            studio_mode::navigate(hwnd, app, action - studio_mode::NAV_FOCUS);
                        } else {
                            activate(hwnd, app, action);
                        }
                    }
                }
                _ => {}
            }
            if let Some(e) = &mut app.book.text
                && matches!(wp, 0x30..=0x39 | 0x41..=0x5a | 8 | 32)
            {
                e.suppress_scan = Some((lp >> 16) & 255);
            }
            invalidate(hwnd);
        }
        0x200..=0x202 => {
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            if let Some(index) = layout.navigation_hit(x, y) {
                app.hover = Some(studio_mode::NAV_FOCUS + index);
                if msg == 0x201 {
                    studio_mode::navigate(hwnd, app, index);
                }
                invalidate(hwnd);
                return true;
            }
            let hit = layout.home_hit(x, y);
            app.hover = hit;
            if msg == 0x201 {
                app.focus = hit;
                if let Some(action) = hit {
                    activate(hwnd, app, action);
                }
            }
            invalidate(hwnd);
        }
        0x102 | 0x20a => {}
        _ => return false,
    }
    true
}
