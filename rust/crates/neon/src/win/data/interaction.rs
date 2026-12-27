use super::*;
use crate::win::{
    DefWindowProcW, GetKeyState, MessageBoxW, document, ime, notice_bridge, sync_layer, wide,
};
use crate::{canvas::Layout, shortcuts as sc};

#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
}

pub(crate) fn open(hwnd: Handle, app: &mut App) {
    // Opening the same command cannot replace an observed worker.
    app.data.get_or_insert_with(|| Panel {
        return_focus: app.focus,
        ..Panel::default()
    });
    invalidate(hwnd);
}

/// Called by the owner's WM_CLOSE path. A child is never abandoned by
/// normal Close, Back, or Escape; the timer posts Close again after join.
pub(crate) fn close_guard(hwnd: Handle, app: &mut App) -> bool {
    let Some(panel) = &mut app.data else {
        return true;
    };
    if !panel.busy() {
        return true;
    }
    panel.cancel(Exit::App);
    invalidate(hwnd);
    false
}

/// Final owner cleanup, after the message loop and outside any window
/// callback. Covers loop failure and direct WM_DESTROY as well as Close.
pub(crate) fn drain_on_shutdown(app: &mut App) {
    if let Some(panel) = &mut app.data
        && let Some(mut job) = panel.job.take()
    {
        job.cancel();
        if let Some(finished) = job.wait_finished() {
            panel.accept(finished);
        }
    }
}

fn close_panel(hwnd: Handle, app: &mut App) {
    let focus = app.data.take().and_then(|panel| panel.return_focus);
    app.hover = None;
    app.focus = focus;
    sync_layer(hwnd, app);
}

fn selected_root(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci {
        let path = std::env::var_os("PIANINO_DATA_LEGACY_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .ok_or("В CI не задана изолированная папка прежней установки.")?;
        if !path.is_absolute() {
            return Err("CI-папка прежней установки должна быть абсолютной.".into());
        }
        Ok(Some(path))
    } else {
        Ok(document::pick_folder(hwnd, false)?.pop())
    }
}

pub(super) fn activate(hwnd: Handle, app: &mut App, layout: &Layout, hit: Hit) {
    let visible = layout.data_visible_rows();
    let Some(panel) = &mut app.data else {
        return;
    };
    if !panel.enabled(hit, visible) {
        return;
    }
    if linked::handles(hit) || hit == Hit::Back && panel.menu != linked::Menu::None {
        linked::activate(hwnd, app, hit);
        return;
    }
    panel.focus = if matches!(hit, Hit::Row(_)) {
        Hit::List
    } else {
        hit
    };
    let result = match hit {
        Hit::Native => sc::location()
            .and_then(|path| path.parent().map(ToOwned::to_owned))
            .ok_or_else(|| "Рабочий профиль Studio не найден.".into())
            .and_then(|path| panel.choose(Mode::Native, path)),
        Hit::Legacy => selected_root(hwnd, app.ci).and_then(|path| {
            if let Some(path) = path {
                panel.choose(Mode::LegacyPortable, path)?;
            }
            Ok(())
        }),
        Hit::Path => {
            if let Some(path) = &panel.root {
                // SAFETY: this read-only modal dialog borrows its strings
                // synchronously. No Rust state is passed through Win32.
                unsafe {
                    MessageBoxW(
                        hwnd,
                        wide(&path.to_string_lossy()).as_ptr(),
                        wide("Полный путь выбранной области").as_ptr(),
                        0x40,
                    );
                }
            }
            Ok(())
        }
        Hit::Contents => {
            panel.show_files = !panel.show_files;
            panel.query.clear();
            panel.scroll = 0;
            panel.cursor = 0;
            Ok(())
        }
        Hit::Row(index) => {
            panel.cursor = index;
            if let Some(category) = panel.rows().get(index).and_then(|row| row.category) {
                panel.toggle(category)
            } else {
                if let Some(detail) = panel
                    .rows()
                    .get(index)
                    .and_then(|row| row.file)
                    .and_then(|file| panel.manifest_file_detail(file))
                {
                    // Synchronous read-only details use the already captured manifest;
                    // no new scan, path read or deletion occurs on the owner thread.
                    unsafe {
                        MessageBoxW(
                            hwnd,
                            wide(&detail).as_ptr(),
                            wide("Файл из плана очистки").as_ptr(),
                            0x40,
                        );
                    }
                }
                Ok(())
            }
        }
        Hit::List => {
            let row = panel.cursor;
            activate(hwnd, app, layout, Hit::Row(row));
            return;
        }
        Hit::Up => {
            panel.scroll_by(-1, visible);
            Ok(())
        }
        Hit::Down => {
            panel.scroll_by(1, visible);
            Ok(())
        }
        Hit::Back if panel.busy() => {
            panel.cancel(Exit::Panel);
            Ok(())
        }
        Hit::Back => {
            close_panel(hwnd, app);
            invalidate(hwnd);
            return;
        }
        Hit::Cancel if panel.busy() => {
            panel.cancel(Exit::None);
            Ok(())
        }
        Hit::Cancel if panel.stage == Stage::Confirm => {
            panel.cancel_confirmation();
            Ok(())
        }
        Hit::Confirm => panel
            .consume_confirmation()
            .and_then(|request| panel.submit(hwnd, request)),
        Hit::Primary if panel.stage == Stage::Review && panel.valid_review() => {
            panel.begin_confirmation()
        }
        Hit::Primary => panel.calculate(hwnd),
        _ => Ok(()),
    };
    if let Err(error) = result {
        panel.fail(error);
    }
    panel.clamp_view(visible);
    invalidate(hwnd);
}

fn poll(hwnd: Handle, app: &mut App, visible: usize) {
    let Some(panel) = &mut app.data else {
        return;
    };
    let Some(finished) = panel.job.as_mut().and_then(Job::take_finished) else {
        return;
    };
    stop_timer(hwnd);
    panel.job = None;
    let writes = finished.request.writes();
    panel.accept(finished);
    panel.clamp_view(visible);
    let event = panel.completion_event(writes);
    match std::mem::take(&mut panel.exit) {
        Exit::None => {}
        Exit::Panel => close_panel(hwnd, app),
        Exit::App => {
            // SAFETY: only the owner receives a queued close, after the
            // child and output readers have actually completed.
            unsafe {
                PostMessageW(hwnd, 0x10, 0, 0);
            }
        }
    }
    if let Some(event) = event {
        notice_bridge::emit(hwnd, app, event);
    }
    invalidate(hwnd);
}

pub(crate) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &Layout,
    message: u32,
    wp: usize,
    lp: isize,
) -> Option<isize> {
    if message == 0x8166 && app.ci {
        return Some(metric(app, wp));
    }
    if app.data.as_ref().is_some_and(|panel| panel.child.is_some()) {
        return linked::route(hwnd, app, layout, message, wp, lp);
    }
    let panel = app.data.as_mut()?;
    let visible = layout.data_visible_rows();
    match message {
        0x113 if wp == TIMER => poll(hwnd, app, visible),
        0x10 if panel.busy() => {
            close_guard(hwnd, app);
        }
        0x05 => {
            panel.clamp_view(visible);
            return None;
        }
        0x08 => {
            panel.surrogate = None;
            panel.composing = false;
            return None;
        }
        ime::START if panel.focus == Hit::Search => {
            panel.composing = true;
            panel.surrogate = None;
            // Route provisional IME UI directly to Windows, never into
            // the underlying document or shortcut editor.
            return Some(unsafe { DefWindowProcW(hwnd, message, wp, lp) });
        }
        ime::END | ime::LAYOUT_CHANGED => {
            panel.composing = false;
            panel.surrogate = None;
            return Some(unsafe { DefWindowProcW(hwnd, message, wp, lp) });
        }
        ime::UPDATE if panel.focus == Hit::Search && lp & ime::RESULT != 0 => {
            match ime::result(hwnd) {
                Ok(text) => {
                    for unit in text.encode_utf16().take(160) {
                        panel.edit_unit(unit);
                    }
                }
                Err(error) => panel.note = error.into(),
            }
            ime::remaining(hwnd, wp, lp);
            invalidate(hwnd);
        }
        ime::UPDATE if panel.focus == Hit::Search => {
            return Some(unsafe { DefWindowProcW(hwnd, message, wp, lp) });
        }
        0x100 | 0x102 | 0x201 if panel.composing => {}
        0x100 => {
            // SAFETY: query only modifiers on this window's UI thread.
            let (shift, ctrl, alt) = unsafe {
                (
                    GetKeyState(16) < 0,
                    GetKeyState(17) < 0,
                    GetKeyState(18) < 0,
                )
            };
            if ctrl || alt {
                if ctrl && !alt && wp == 0x46 && panel.enabled(Hit::Search, visible) {
                    panel.focus = Hit::Search;
                    invalidate(hwnd);
                }
                return Some(0);
            }
            let repeated = lp & (1 << 30) != 0;
            match wp {
                9 if !repeated => panel.tab(shift, visible),
                27 if !repeated => {
                    let hit = if panel.busy() {
                        Hit::Back
                    } else if panel.stage == Stage::Confirm {
                        Hit::Cancel
                    } else if panel.focus == Hit::Search && !panel.query.is_empty() {
                        panel.query.clear();
                        panel.scroll = 0;
                        panel.cursor = 0;
                        invalidate(hwnd);
                        return Some(0);
                    } else {
                        Hit::Back
                    };
                    activate(hwnd, app, layout, hit);
                    return Some(0);
                }
                13 | 32 if !repeated && panel.focus != Hit::Search => {
                    let hit = panel.focus;
                    activate(hwnd, app, layout, hit);
                    return Some(0);
                }
                13 if !repeated && panel.focus == Hit::Search => panel.focus = Hit::List,
                0x26 | 0x28 | 0x21 | 0x22 | 0x24 | 0x23 if panel.focus == Hit::List => {
                    let step = match wp {
                        0x26 => -1,
                        0x28 => 1,
                        0x21 => -(visible as isize),
                        0x22 => visible as isize,
                        0x24 => -(panel.rows().len() as isize),
                        _ => panel.rows().len() as isize,
                    };
                    panel.move_cursor(step, visible);
                }
                _ => {}
            }
            invalidate(hwnd);
        }
        0x102 | ime::CHARACTER if panel.focus == Hit::Search => {
            panel.edit_unit(wp as u16);
            invalidate(hwnd);
        }
        0x109 if wp == 0xffff => return Some(1),
        0x109 if panel.focus == Hit::Search => {
            if let Some(character) = char::from_u32(wp as u32) {
                for &unit in character.encode_utf16(&mut [0; 2]).iter() {
                    panel.edit_unit(unit);
                }
            }
            invalidate(hwnd);
        }
        0x281..=0x291 => {
            if panel.focus == Hit::Search {
                return Some(unsafe { DefWindowProcW(hwnd, message, wp, lp) });
            }
        }
        0x104 if wp == 0x73 && lp & (1 << 29) != 0 && lp & (1 << 30) == 0 => {
            // Preserve system Alt+F4 through the same guarded close path.
            unsafe {
                PostMessageW(hwnd, 0x10, 0, 0);
            }
        }
        0x201 => {
            if let Some(hit) = layout.data_hit(panel, lp as i16 as i32, (lp >> 16) as i16 as i32) {
                activate(hwnd, app, layout, hit);
            }
        }
        0x20a => {
            let delta = (wp >> 16) as i16;
            panel.scroll_by(
                if delta > 0 {
                    -3
                } else if delta < 0 {
                    3
                } else {
                    0
                },
                visible,
            );
            invalidate(hwnd);
        }
        0x233 => {
            let _ = document::dropped(wp);
        }
        0x100..=0x109 | ime::START | ime::UPDATE | 0x200..=0x20e => {}
        // Other timers, focus changes and paints remain the owner's work.
        _ => return None,
    }
    Some(0)
}

fn count(value: u64) -> isize {
    isize::try_from(value).unwrap_or(isize::MAX)
}

pub(crate) fn metric(app: &App, index: usize) -> isize {
    let Some(panel) = &app.data else {
        return if index == 0 { 0 } else { -1 };
    };
    panel_metric(panel, index)
}

pub(super) fn panel_metric(panel: &Panel, index: usize) -> isize {
    let usage = panel.usage.as_ref();
    let plan = panel.plan();
    let measured = match &panel.outcome {
        Some(CleanupOutcome::Measured(value)) => Some(value),
        _ => None,
    };
    let preflight = matches!(panel.outcome, Some(CleanupOutcome::PreflightCancelled));
    match index {
        0 => 1,
        1 => match panel.mode {
            None => 0,
            Some(Mode::Native) => 1,
            Some(Mode::LegacyPortable) => 2,
        },
        2 => panel.stage() as isize,
        3 => panel.busy() as isize,
        4 | 5 => panel.selected[index - 4] as isize,
        6 => plan.is_some() as isize,
        7 => (panel.stage == Stage::Confirm) as isize,
        8 => usage.map_or(-1, |usage| count(usage.total.files)),
        9 => usage.map_or(-1, |usage| count(usage.total.logical_bytes)),
        10 => usage.map_or(-1, |usage| count(usage.skipped_links)),
        11 => usage.map_or(-1, |usage| count(usage.skipped_unavailable)),
        12 => usage.map_or(-1, |usage| usage.limited as isize),
        13 => usage.map_or(-1, |usage| usage.complete as isize),
        14 => plan.map_or(-1, |plan| count(plan.candidates.files)),
        15 => plan.map_or(-1, |plan| count(plan.candidates.logical_bytes)),
        16 => plan.map_or(-1, |plan| count(plan.skipped)),
        17 => {
            if preflight {
                1
            } else if measured.is_some() {
                2
            } else if panel.before_apply_cancelled {
                3
            } else {
                0
            }
        }
        18 => measured.map_or(
            if preflight || panel.before_apply_cancelled {
                0
            } else {
                -1
            },
            |result| count(result.removed.files),
        ),
        19 => measured.map_or(
            if preflight || panel.before_apply_cancelled {
                0
            } else {
                -1
            },
            |result| count(result.removed.logical_bytes),
        ),
        20 => measured.map_or(-1, |result| count(result.skipped_preflight)),
        21 => measured.map_or(-1, |result| count(result.skipped_changed_or_in_use)),
        22 => measured.map_or(
            if preflight || panel.before_apply_cancelled {
                0
            } else {
                -1
            },
            |result| count(result.failures),
        ),
        23 => measured.map_or(-1, |result| count(result.remaining)),
        24 => measured.map_or(
            if preflight || panel.before_apply_cancelled {
                1
            } else {
                -1
            },
            |result| result.cancelled as isize,
        ),
        25 => measured.map_or(
            if preflight || panel.before_apply_cancelled {
                0
            } else {
                -1
            },
            |result| result.interrupted as isize,
        ),
        26 => panel.error.is_some() as isize,
        27 => panel.job.as_ref().is_some_and(Job::cancelling) as isize,
        28 => panel.exit as isize,
        29 => count(panel.generation),
        30 => panel.rows().len() as isize,
        31 => panel.scroll as isize,
        32 => panel.focus.metric(),
        33 => panel
            .job
            .as_ref()
            .map_or(0, |job| if job.request.writes() { 2 } else { 1 }),
        34 => panel.root.as_ref().map_or(0, |root| {
            root.as_os_str().to_string_lossy().encode_utf16().count() as isize
        }),
        35 => usage.is_some() as isize,
        36 => panel.enabled(Hit::Primary, 3) as isize,
        37 => panel.enabled(Hit::Confirm, 3) as isize,
        38 => panel.query.encode_utf16().count() as isize,
        39 => panel.menu as isize,
        40 => match panel.child {
            None => 0,
            Some(linked::Child::Backup) => 1,
            Some(linked::Child::Migration) => 2,
        },
        _ => -1,
    }
}
