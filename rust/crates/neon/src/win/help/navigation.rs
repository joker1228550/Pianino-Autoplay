//! H01 delegates to the normal Studio, G01 and Learning routes. A deferred
//! request retains the exact source that owned the Help visit.
use super::*;
use crate::help::StartRoute;
use workspace::{Action, Destination};

#[derive(Clone)]
pub(super) struct Context {
    project: pianino_midi::ProjectSnapshot,
    keyboard: keys::Mapping,
    mode: workspace::Mode,
    take: Option<u64>,
    reasons: [Option<&'static str>; 3],
}
impl Context {
    pub(super) fn new(app: &App) -> Self {
        Self {
            project: app.book.project.snapshot(),
            keyboard: app.keyboard,
            mode: workspace::mode(app),
            take: app.practice.as_ref().map(|t| t.reviews.owner),
            reasons: StartRoute::ALL.map(|route| requirement(app, route)),
        }
    }
    pub(super) fn reason(&self, route: StartRoute) -> Option<&'static str> {
        self.reasons[match route {
            StartRoute::Listening => 0,
            StartRoute::Performance => 1,
            StartRoute::Learning => 2,
        }]
    }
    fn current(&self, app: &App) -> bool {
        self.project.matches(&app.book.project)
            && self.keyboard == app.keyboard
            && self.mode == workspace::mode(app)
            && self.take == app.practice.as_ref().map(|t| t.reviews.owner)
    }
}

fn requirement(app: &App, route: StartRoute) -> Option<&'static str> {
    if app
        .preferences
        .as_ref()
        .is_some_and(|p| p.draft != app.keys)
    {
        return Some("Сначала сохраните или отмените изменения клавиш.");
    }
    if app.loading.active() || app.pending.is_some() {
        return Some("Дождитесь завершения подготовки композиции.");
    }
    if app.state.busy() || notice_bridge::performing(app) || app.audition_busy() {
        return Some("Сначала остановите исполнение и дождитесь освобождения выхода.");
    }
    if app.calibration.active()
        || app.midi.step != 0
        || app.midi.input_active()
        || app.pressed.is_some()
        || app.placement.editing()
        || app.book.open
        || app.piano_edit.is_some()
        || app.game.open
        || app.sound.open
        || app.music.is_some()
        || app.catalog.is_some()
        || app.data.is_some()
        || app.history.panel.is_some()
        || app.import.is_some()
        || app.appearance.panel.is_some()
        || app.quick_music.more
        || app.quick_music.edit_kind().is_some()
        || app.workspace.export.is_some()
        || workspace::clear::opened(app)
    {
        return Some("Вернитесь из текущей панели в Студию и снова откройте помощь.");
    }
    if app.practice.as_ref().is_some_and(|t| {
        t.active || t.is_saved_clip_active() || t.reviews.opened() || t.history_busy()
    }) {
        return Some("Вернитесь к текущему упражнению и завершите работу с сохранённым разбором.");
    }
    if route == StartRoute::Performance {
        if app.book.is_home() {
            return Some("Сначала откройте композицию в Студии.");
        }
        if app.book.dirty() {
            return Some("Сначала сохраните текущую редакцию композиции.");
        }
        if !game::setup_available(app) {
            return Some("Вернитесь к исходной композиции перед первым выступлением.");
        }
    }
    None
}

pub(super) fn activate(hwnd: Handle, app: &mut App, route: StartRoute, context: &Context) {
    let refusal = if !context.current(app) {
        Some("Композиция или режим изменились. Откройте помощь заново.")
    } else {
        context.reason(route).or_else(|| requirement(app, route))
    };
    if let Some(reason) = refusal {
        app.hud_error = Some(reason.into());
        if let Some(p) = app.preferences.as_mut() {
            p.notice = reason.into();
        }
        invalidate(hwnd);
        return;
    }
    let destination = if route == StartRoute::Learning {
        Destination::Learning
    } else {
        Destination::Studio
    };
    workspace::activate(hwnd, app, Action::Navigate(destination));
    // An existing owner may refuse Escape/Cancel. Never proceed through that
    // refusal, or force-close a draft just to reach a first-step destination.
    if app.hud_error.is_some() {
        return;
    }
    if route == StartRoute::Performance {
        if workspace::primary(app) && game::setup_available(app) {
            workspace::activate(hwnd, app, Action::Game);
        }
    } else if route == StartRoute::Learning && workspace::learning_visible(app) {
        workspace::activate(
            hwnd,
            app,
            Action::Learning(workspace::LearningControl::Tab(
                workspace::LearningTab::Profile,
            )),
        );
        app.workspace.focus = Some(Action::Assess);
        accessibility::product_focus();
    } else if route == StartRoute::Listening && workspace::primary(app) {
        if app.book.is_home() {
            app.focus = Some(0); // Existing Home/Open owner.
            app.workspace.focus = None;
        } else {
            app.workspace.focus = Some(Action::Mode(workspace::Mode::Automatic));
        }
        accessibility::product_focus();
    }
    invalidate(hwnd);
}
