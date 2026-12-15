//! Empty studio: only document selection, creation, library and settings.
//! No transport, note editor, HUD or export command can reach the empty book.
use super::*;

fn activate(hwnd: Handle, app: &mut App, action: usize) {
    app.hud_error = None;
    match action {
        0 => document::request(hwnd, app, None),
        1 => document::create(hwnd, app),
        2 => music::open(hwnd, app),
        3 => versions::open(hwnd, app),
        4 => shortcuts::editor(hwnd, app),
        5 => recognition::open(app),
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
            match app.keys.resolve(sc::STUDIO, key) {
                Some(sc::FILE) => activate(hwnd, app, 0),
                Some(sc::NEW) => activate(hwnd, app, 1),
                _ if !ctrl && wp == 9 => {
                    let at = app.focus.unwrap_or(if shift { 0 } else { 6 });
                    app.focus = Some((at + if shift { 6 } else { 1 }) % 7);
                }
                _ if !ctrl && !shift && matches!(wp, 13 | 32) => {
                    if let Some(action) = app.focus {
                        activate(hwnd, app, action);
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
            let hit = layout.home_hit(lp as i16 as i32, (lp >> 16) as i16 as i32);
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
