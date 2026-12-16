//! Contextual controls inside the existing window. A take remains untouched
//! until the selected clip, tempo and assigned keys have passed preflight.
use super::*;
use crate::desk::{Desk, Page};

pub(super) fn running(app: &App) -> bool {
    app.practice
        .as_ref()
        .and_then(|t| t.desk.as_ref())
        .is_some_and(|d| d.page == Page::Playing)
}
pub(super) fn start(app: &mut App) -> bool {
    super::calibrate::snapshot(app);
    let Some(t) = &mut app.practice else {
        return false;
    };
    match t.start_clip(&mut app.chart, &mut app.player) {
        Ok(duration) => {
            app.duration = duration;
            app.frame = 0;
            app.player.action(0);
            true
        }
        Err(reason) => {
            if let Some(d) = &mut t.desk {
                d.error = Some(reason);
                d.ladder.next = None;
            }
            t.notice = Some(reason);
            false
        }
    }
}
fn command(hwnd: Handle, app: &mut App, k: usize) {
    let Some(t) = app.practice.as_mut() else {
        return;
    };
    if t.desk.is_none() {
        if k == 0x42 && !app.state.busy() && app.state != Phase::Error {
            t.desk = Some(Desk::new(
                &t.song,
                &t.session,
                app.state == Phase::Finished,
                app.player.rehearse,
            ));
            t.notice = None;
        }
        return;
    }
    if k == 9 && !app.state.busy() {
        let default = if t.clear_token.is_some() { 27 } else { 13 };
        let current = t.history_focus.unwrap_or(default);
        // SAFETY: read Shift only on the window's owning thread.
        let back = unsafe { GetKeyState(16) } < 0;
        let next = match (current, back) {
            (0x703, true) if t.session.fixed_song() => 0x700,
            (0x700, false) if t.session.fixed_song() => 0x703,
            (27, _) => 0x702,
            (0x702, _) => 27,
            (13, true) | (0x701, false) => 0x703,
            (0x703, true) | (0x700, false) => 0x701,
            (13, false) | (0x701, true) => 0x700,
            _ => 13,
        };
        t.history_focus = Some(next);
        return;
    }
    let focus = t.history_focus.take();
    let k = if k == 13 { focus.unwrap_or(k) } else { k };
    if t.clear_token.is_some() {
        if k == 0x702 && !app.state.busy() {
            t.clear_history();
        } else {
            t.cancel_clear();
            t.history_status = None;
        }
        return;
    }
    if k == 0x701 && !t.session.fixed_song() && !app.state.busy() {
        if let Some(d) = &mut t.desk {
            d.error = None;
        }
        t.clear_history();
        return;
    }
    t.cancel_clear();
    if k == 0x703 && !app.state.busy() && app.pending.is_none() {
        t.history_status = None;
        if !running(app) {
            prepare(hwnd, app, Setup::SwitchMode);
        }
        return;
    }
    if k == 0x700 && !app.state.busy() {
        t.export_history();
        return;
    }
    t.history_status = None;
    let d = t.desk.as_mut().unwrap();
    d.error = None;
    t.notice = None;
    match d.page {
        Page::Playing => {
            if matches!(k, 27 | 0x42) && !app.state.busy() {
                match t.leave_clip(&mut app.chart, &mut app.player) {
                    Ok(duration) => app.duration = duration,
                    Err(e) => t.notice = Some(e),
                }
            }
        }
        Page::Review => {
            let len = d.events(&t.session).len();
            match k {
                27 | 0x42 => t.desk = None,
                13 => d.edit_selection(&t.session),
                0x30 => d.select(d.problems.len()),
                0x26 => d.select(d.selected.saturating_sub(1)),
                0x28 => d.select((d.selected + 1).min(d.problems.len().saturating_sub(1))),
                0x31..=0x33 if k - 0x31 < d.problems.len() => d.select(k - 0x31),
                0x25 => d.cursor = d.cursor.saturating_sub(1),
                0x27 => d.cursor = (d.cursor + 1).min(len.saturating_sub(1)),
                0x24 => d.cursor = 0,
                0x23 => d.cursor = len.saturating_sub(1),
                0x1000.. => d.cursor = (k - 0x1000).min(len.saturating_sub(1)),
                _ => {}
            }
        }
        Page::Setup => {
            let notes = d.indices(&t.original);
            match k {
                27 | 0x42 if d.finished => {
                    d.page = Page::Review;
                    d.cursor = d.review_cursor;
                }
                27 | 0x42 => t.desk = None,
                13 => {
                    start(app);
                }
                0x25 => d.adjust(-1, false),
                0x27 => d.adjust(1, false),
                0xbd => d.adjust(-1, true),
                0xbb => d.adjust(1, true),
                0x21 => d.change_speed(true),
                0x22 => d.change_speed(false),
                0x4d => d.count = !d.count,
                0x4c => d.cycle_hand(),
                0x54 => d.cycle_target(),
                0x26 => d.cursor = d.cursor.saturating_sub(1),
                0x28 => d.cursor = (d.cursor + 1).min(notes.len().saturating_sub(1)),
                0x20 if !notes.is_empty() => d.flip(&t.song, notes.start + d.cursor),
                0x1000.. => d.cursor = (k - 0x1000).min(notes.len().saturating_sub(1)),
                _ => {}
            }
        }
    }
}

pub(super) fn click(hwnd: Handle, app: &mut App, k: usize) {
    if let Some(t) = app.practice.as_mut() {
        t.history_focus = None;
    }
    handle(hwnd, app, k);
}

pub(super) fn handle(hwnd: Handle, app: &mut App, k: usize) {
    command(hwnd, app, k);
    app.hover = None;
    app.focus = None;
    refresh(hwnd, app);
    invalidate(hwnd);
    sync_layer(hwnd, app);
}
