//! P02's legend toggles are a view choice, never an audio or attempt command.
use super::*;
use crate::score_parts::{Bound, Part, Visibility};

pub const EMPTY: &str = "Ноты скрыты. Включите «Вы» или «Помощь» над партитурой.";

pub fn visible(app: &App) -> bool {
    primary(app)
        && !app.workspace.learning
        && !app.workspace.drawer
        && !app.workspace.more
        && app.manual.is_none()
        && !app.book.is_home()
        && app.practice.is_some()
}

pub fn available(app: &App) -> bool {
    visible(app)
        && !app.state.busy()
        && !app.player.read().0.busy()
        && app.pending.is_none()
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && app.game.active.is_none()
        && app
            .practice
            .as_ref()
            .is_some_and(|t| !t.active && t.session.assigned().len() == app.chart.notes.len())
}

pub fn view(app: &App) -> Visibility {
    app.workspace
        .score_parts
        .as_ref()
        .filter(|bound| {
            app.practice
                .as_ref()
                .is_some_and(|t| bound.matches(&app.book.project, &t.session))
        })
        .map_or_else(Visibility::default, |bound| bound.visibility)
}

pub(super) fn retire_replaced(app: &mut App) {
    if app.workspace.score_parts.as_ref().is_some_and(|bound| {
        app.practice
            .as_ref()
            .is_none_or(|t| !bound.matches(&app.book.project, &t.session))
    }) {
        app.workspace.score_parts = None;
    }
}

pub(super) fn toggle(app: &mut App, part: Part) {
    retire_replaced(app);
    let Some(training) = &app.practice else {
        return;
    };
    app.workspace
        .score_parts
        .get_or_insert_with(|| Bound::new(&app.book.project, &training.session))
        .visibility
        .toggle(part);
}

pub fn count(app: &App, part: Part) -> usize {
    app.practice
        .as_ref()
        .map_or(0, |t| part.count(t.session.assigned()))
}

pub fn label(app: &App, part: Part) -> String {
    let name = match part {
        Part::Human => "Вы",
        Part::Program => "Помощь",
    };
    format!("{name} · {}", count(app, part))
}

pub fn help(app: &App, part: Part) -> String {
    let total = app
        .practice
        .as_ref()
        .map_or(0, |t| t.session.assigned().len());
    let assigned = count(app, part);
    let name = match part {
        Part::Human => "Ваша партия",
        Part::Program => "Сопровождение программы",
    };
    let shown = if view(app).shown(part) {
        "показаны"
    } else {
        "скрыты"
    };
    format!(
        "{name}: {assigned} из {total} нот; на партитуре {shown}. Enter или пробел меняет только показ нот. Звучание, назначение нот и исходная попытка сохраняются."
    )
}
