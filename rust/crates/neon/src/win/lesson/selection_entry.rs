//! Explicit source selection -> Learning -> the same selection. The view
//! remains separate from the owned Player and nested exercise return stack.
use super::*;
use crate::notes::selection::learning::LearningSelection;

pub(in crate::win) struct SelectionVisit {
    owner: u64,
    view: LearningSelection,
    restored: bool,
}

pub(in crate::win) fn selection_entry_available(app: &App) -> bool {
    app.selection_learning_visit.is_none()
        && app.book.learning_selection_available()
        && idle_entry_available(app)
}

pub(in crate::win) fn open_selection(hwnd: Handle, app: &mut App) {
    app.book.message = None;
    app.book.export_note = None;
    app.book.error = false;
    let result = if selection_entry_available(app) {
        app.book.suspend_learning_selection()
    } else {
        Err("Остановите исполнение, отметьте звучащие ноты и сохраните правки перед обучением")
    };
    match result {
        Ok(view) => {
            open_entry(hwnd, app, Entry::Fragment);
            if let Some(training) = &mut app.practice
                && !training.active
                && let Some(desk) = &mut training.desk
            {
                // This setup was opened from the marked source, even when
                // an earlier completed Assist take is still retained. Back
                // must return there directly instead of detouring through
                // that take's Review. Its Session and saved receipt stay in
                // place; a started clip uses the normal exact backup stack.
                desk.finished = false;
                app.selection_learning_visit = Some(SelectionVisit {
                    owner: training.reviews.owner,
                    view,
                    restored: training.restored,
                });
            } else {
                // Preflight failed before an exercise became visible. Put
                // the exact source view back and keep the failure readable.
                app.book.restore_learning_selection(view);
                app.book.export_note = app.hud_error.take();
                app.book.error = app.book.export_note.is_some();
            }
        }
        Err(reason) => {
            app.book.export_note = Some(reason.into());
            app.book.error = true;
        }
    }
    app.hover = None;
    app.focus = None;
    refresh(hwnd, app);
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub(super) fn discard_replaced(app: &mut App) {
    if app.selection_learning_visit.as_ref().is_some_and(|visit| {
        !visit.view.matches(&app.book)
            || app
                .practice
                .as_ref()
                .is_none_or(|training| training.reviews.owner != visit.owner)
    }) {
        app.selection_learning_visit = None;
    }
}

pub(super) fn finish(app: &mut App) {
    let ready = app.selection_learning_visit.as_ref().is_some_and(|visit| {
        visit.view.matches(&app.book)
            && app.practice.as_ref().is_some_and(|training| {
                training.reviews.owner == visit.owner
                    && !training.active
                    && training.desk.is_none()
                    && !training.reviews.opened()
                    && !training.reviews.busy()
            })
    });
    if ready && !app.player.read().0.busy() {
        let visit = app.selection_learning_visit.take().unwrap();
        // An ordinary source had a temporary Learning owner; an existing
        // idle Assist take keeps its original owner and result untouched.
        if let Some(training) = &mut app.practice {
            training.restored = visit.restored;
        }
        return_learning(app);
        app.book.restore_learning_selection(visit.view);
    }
}
