//! S03.A012 closes only the explicitly confirmed document. The confirmation
//! owns its source revisions; stale input cannot target a replacement book.
use super::*;

pub(crate) struct Confirmation {
    serial: u64,
    project: pianino_midi::ProjectSnapshot,
    root: pianino_midi::ProjectSnapshot,
    title: String,
    dirty: bool,
    link: Option<(u64, [u8; 32])>,
}
impl Confirmation {
    fn matches(&self, app: &App) -> bool {
        self.project.matches(&app.book.project)
            && self.root.matches(app.book.root())
            && self.title == app.title
            && self.dirty == app.book.dirty()
            && self.link == app.music_link
    }
}

pub(crate) fn opened(app: &App) -> bool {
    app.workspace.clear_document.is_some()
}
pub(crate) fn serial(app: &App) -> Option<u64> {
    app.workspace.clear_document.as_ref().map(|p| p.serial)
}
pub(crate) fn available(app: &App) -> bool {
    primary_without_lesson(app)
        && modal_owner::close_guard()
        && !app.book.is_home()
        && source::external_available(app)
        && !sound::busy(app)
        && !app.player.read().0.busy()
        && app.practice.is_none()
        && app.manual.is_none()
        && app.pending.is_none()
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && !app.book.open
        && app.book.text.is_none()
        && app.book.draft.is_none()
        && app.book.rack.is_none()
        && app.book.batch.is_none()
        && !app.game.open
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && app.history.metric(187) == 0
        && app.preferences.is_none()
        && app.music.is_none()
        && app.catalog.is_none()
        && app.data.is_none()
        && app.piano_edit.is_none()
        && app.import.is_none()
}
pub(crate) fn enabled(app: &App, action: Action) -> bool {
    let Some(pending) = &app.workspace.clear_document else {
        return false;
    };
    match action {
        Action::ClearCancel(serial) => pending.serial == serial,
        Action::ClearConfirm(serial) => {
            pending.serial == serial && pending.matches(app) && available(app)
        }
        _ => false,
    }
}
pub(crate) fn description(app: &App) -> String {
    let detail = if app.book.dirty() {
        "Несохранённые правки будут сохранены в восстановимой версии перед очисткой."
    } else {
        "Откроется пустая студия без запуска звука."
    };
    let failure = app.hud_error.as_deref().unwrap_or("");
    format!(
        "Очистить открытую партию «{}»? Файлы библиотеки сохранятся. {detail} {failure}",
        app.title
    )
}

pub(crate) fn open(hwnd: Handle, app: &mut App) {
    if !available(app) || opened(app) {
        return;
    }
    let Some(serial) = app.workspace.clear_serial.checked_add(1) else {
        error(hwnd, app, "Перезапустите студию перед следующей очисткой.");
        return;
    };
    app.workspace.clear_serial = serial;
    app.workspace.clear_document = Some(Box::new(Confirmation {
        serial,
        project: app.book.project.snapshot(),
        root: app.book.root().snapshot(),
        title: app.title.clone(),
        dirty: app.book.dirty(),
        link: app.music_link,
    }));
    app.workspace.more = false;
    app.workspace.drawer = false;
    app.workspace.hover = None;
    // Enter initially cancels. Confirm needs an explicit selection.
    app.workspace.focus = Some(Action::ClearCancel(serial));
    app.focus = None;
    app.hud_error = None;
    invalidate(hwnd);
}
pub(crate) fn cancel(hwnd: Handle, app: &mut App, serial: u64) {
    if !enabled(app, Action::ClearCancel(serial)) {
        return;
    }
    app.workspace.clear_document = None;
    app.workspace.more = false;
    app.workspace.focus = Some(Action::More);
    app.workspace.hover = None;
    app.hud_error = None;
    invalidate(hwnd);
}
pub(crate) fn confirm(hwnd: Handle, app: &mut App, serial: u64) {
    if !enabled(app, Action::ClearConfirm(serial)) {
        return;
    }
    let result = (|| -> Result<_, String> {
        let base = app.sound.base.parent().unwrap_or_else(|| Path::new("."));
        let (path, book) = document::empty(base)?;
        let take = source::Take::for_home(app, &book.project)?;
        // The old source is still the owner until both preparation and the
        // existing recovery transaction succeed. A failed write keeps it open.
        versions::protect(app, crate::recovery::Reason::Switch)?;
        Ok((path, book, take))
    })();
    let (path, book, take) = match result {
        Ok(prepared) => prepared,
        Err(reason) => {
            error(hwnd, app, reason);
            return;
        }
    };
    let serial = app.workspace.clear_serial;
    let export_serial = app.workspace.export_serial;
    app.workspace = State {
        clear_serial: serial,
        export_serial,
        ..State::default()
    };
    shortcuts::navigation::depart(app);
    document::install(hwnd, app, path, book, take);
}

pub(crate) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let Some(pending) = &app.workspace.clear_document else {
        return false;
    };
    let serial = pending.serial;
    if !pending.matches(app) {
        cancel(hwnd, app, serial);
        error(
            hwnd,
            app,
            "Партия изменилась. Откройте подтверждение очистки ещё раз.",
        );
        return matches!(msg, 0x100..=0x109 | 0x200..=0x20e);
    }
    if msg == 0x10 {
        cancel(hwnd, app, serial);
        return false;
    }
    if msg == 0x233 {
        document::discard_drop(wp);
        return true;
    }
    if msg == 0x100 {
        if lp & (1 << 30) != 0 {
            return true;
        }
        match wp {
            27 => cancel(hwnd, app, serial),
            9 => {
                let next = if app.workspace.focus == Some(Action::ClearCancel(serial)) {
                    Action::ClearConfirm(serial)
                } else {
                    Action::ClearCancel(serial)
                };
                app.workspace.focus = Some(next);
                invalidate(hwnd);
            }
            13 | 32 => {
                if let Some(action) = app.workspace.focus {
                    activate(hwnd, app, action);
                }
            }
            _ => {}
        }
        return true;
    }
    if matches!(msg, 0x200..=0x20e) {
        let hit = layout.workspace_hit(app, lp as i16 as i32, (lp >> 16) as i16 as i32);
        if app.workspace.hover != hit {
            app.workspace.hover = hit;
            invalidate(hwnd);
        }
        if msg == 0x201
            && let Some(action) = hit
        {
            accessibility::product_focus();
            activate(hwnd, app, action);
        }
        return true;
    }
    // Let the ordinary native Alt+F4 path close the window; other character,
    // IME and system-key input must not reach the covered score or shortcuts.
    if msg == 0x104 && wp == 0x73 && lp & (1 << 29) != 0 {
        return false;
    }
    matches!(msg, 0x102..=0x109 | 0x10d..=0x10f | 0x281..=0x291)
}

#[cfg(test)]
mod tests;
