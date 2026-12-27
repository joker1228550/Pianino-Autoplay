//! Inline navigation over the completed Session, with no transport action.
use super::*;
use crate::desk::review::{self as model, Exercise, Navigation};

pub fn desk(app: &App) -> Option<(&Desk, &Training)> {
    let t = app.practice.as_ref()?;
    let d = t.desk.as_ref()?;
    d.review_matches(&app.book.project, &t.session)
        .then_some((d, t))
}

pub fn has_parent(app: &App) -> bool {
    app.workspace
        .learning_return
        .as_ref()
        .is_some_and(|saved| saved.matches(app))
        && app
            .practice
            .as_ref()
            .and_then(|t| t.desk.as_ref())
            .is_some_and(|d| d.has_parent_review(&app.book.project))
}

pub fn return_original(hwnd: Handle, app: &mut App) {
    if !enabled(app, Control::ReturnReview) || !restore(hwnd, app) {
        return;
    }
    app.workspace.learning_tab = Tab::Review;
    prepare(app);
    app.workspace.focus = Some(Action::Learning(Control::ReviewSurface));
}

pub fn available(app: &App) -> bool {
    learning_visible(app)
        && app.workspace.learning_tab == Tab::Review
        && !app.state.busy()
        && !app.player.read().0.busy()
        && app.pending.is_none()
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && app.game.active.is_none()
        && app.saved_review_visit.is_none()
        && desk(app).is_some_and(|(d, t)| {
            !t.active
                && !t.is_saved_clip_active()
                && !d.review_events(&app.book.project, &t.session).is_empty()
        })
}

pub fn prepare(app: &mut App) {
    if app.state.busy() || app.player.read().0.busy() {
        return;
    }
    let Some(t) = &mut app.practice else { return };
    if t.active || t.is_saved_clip_active() {
        return;
    }
    let d = t.desk.get_or_insert_with(|| {
        Desk::new(
            &t.song,
            &t.session,
            app.state == Phase::Finished,
            app.player.rehearse,
        )
    });
    if let Err(reason) = d.prepare_review(&app.book.project, &t.song, &t.session)
        && !t.session.events().is_empty()
    {
        t.notice = Some(reason);
    }
}

pub fn selected(app: &App, action: Navigation) -> bool {
    desk(app).is_some_and(|(d, t)| d.review_selected(&app.book.project, &t.session, action))
}

pub fn navigate(app: &mut App, action: Navigation) {
    if !available(app) {
        return;
    }
    if let Some(t) = &mut app.practice
        && let Some(d) = &mut t.desk
    {
        d.navigate_review(&app.book.project, &t.session, action);
    }
}

pub fn help(app: &App) -> String {
    let selected = desk(app)
        .and_then(|(d, t)| {
            let event = d
                .review_events(&app.book.project, &t.session)
                .get(d.review_cursor)?;
            let range = d.review_range(&app.book.project, &t.session)?;
            let results = t.session.score().results;
            let fact = if results.miss == 0 && results.wrong == 0 {
                "Нет пропусков и лишних атак".into()
            } else {
                format!(
                    "Пропуски: {}; лишние атаки: {}",
                    results.miss, results.wrong
                )
            };
            Some(format!(
                "Нота {} из {}. {}. {}. Участок {:.3}–{:.3} с исходной партии; темп {} %. {fact}. ",
                d.review_cursor + 1,
                d.review_events(&app.book.project, &t.session).len(),
                model::event_detail(event),
                model::event_timing(event),
                range.start as f64 / f64::from(pianino_preview::RATE),
                range.end as f64 / f64::from(pianino_preview::RATE),
                t.session.speed()
            ))
        })
        .unwrap_or_else(|| "Подробные события завершённой попытки пока недоступны. ".into());
    format!(
        "{selected}Влево и вправо — ноты; вверх и вниз — проблемные места; Home и End — края; 0 — все, 1–3 — фрагменты. Enter на шкале открывает настройку упражнения. Просмотр не запускает исполнение и не меняет результат."
    )
}

pub fn exercise(hwnd: Handle, app: &mut App, choice: Exercise) {
    if !available(app) {
        return;
    }
    let Some((range, speed, assigned)) = desk(app).and_then(|(d, t)| {
        d.review_exercise(&app.book.project, &t.session, choice)
            .map(|range| (range, t.session.speed(), t.session.assigned().to_vec()))
    }) else {
        return;
    };
    // Returning from a fragment moves the original take and Player back.
    // The selected original-frame range is adopted only after that succeeds.
    let count = app.player.rehearse;
    if !restore(hwnd, app) {
        return;
    }
    let Some(t) = &mut app.practice else {
        return;
    };
    let Some(d) = &mut t.desk else {
        return;
    };
    if let Err(reason) = d.select_review_fragment(range, assigned, speed, count) {
        t.notice = Some(reason);
        return;
    }
    app.workspace.learning_tab = Tab::Exercises;
    remember_fragment(app);
    update_preview(app);
    app.workspace.focus = Some(Action::Learning(Control::Choose));
}

pub fn key(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    if msg != 0x100
        || !available(app)
        || !matches!(
            app.workspace.focus,
            Some(Action::Learning(
                Control::Review(_)
                    | Control::ReviewSurface
                    | Control::ReviewExercise
                    | Control::RepeatTake
                    | Control::Repeat
            ))
        )
        || unsafe { GetKeyState(16) < 0 || GetKeyState(17) < 0 || GetKeyState(18) < 0 }
    {
        return false;
    }
    let action = match wp {
        0x25 => Some(Navigation::PreviousNote),
        0x27 => Some(Navigation::NextNote),
        0x26 => Some(Navigation::PreviousProblem),
        0x28 => Some(Navigation::NextProblem),
        0x24 => Some(Navigation::FirstNote),
        0x23 => Some(Navigation::LastNote),
        0x30 => Some(Navigation::All),
        0x31..=0x33 => Some(Navigation::Problem(wp - 0x31)),
        13 | 32 if app.workspace.focus == Some(Action::Learning(Control::ReviewSurface)) => {
            if lp & (1 << 30) == 0 {
                exercise(hwnd, app, Exercise::Note);
                invalidate(hwnd);
            }
            return true;
        }
        _ => None,
    };
    let Some(action) = action else {
        return false;
    };
    if lp & (1 << 30) == 0 {
        accessibility::product_focus();
        navigate(app, action);
        app.workspace.focus = Some(Action::Learning(Control::ReviewSurface));
        invalidate(hwnd);
    }
    true
}

pub fn pointer(hwnd: Handle, app: &mut App, layout: &canvas::Layout, msg: u32, lp: isize) -> bool {
    if !matches!(msg, 0x200..=0x202) || !available(app) {
        return false;
    }
    let Some(surface) = layout.learning_review_surface(app) else {
        return false;
    };
    let (x, y) = layout.logical_point(lp as i16 as i32, (lp >> 16) as i16 as i32);
    if !surface.contains(x, y) {
        return false;
    }
    if msg == 0x201 {
        let frame = surface.start
            + ((u128::from(surface.stop - surface.start) * (x - surface.left) as u128
                / (surface.right - surface.left) as u128) as u64);
        if let Some(t) = &mut app.practice
            && let Some(d) = &mut t.desk
        {
            d.pick_review(&app.book.project, &t.session, frame);
        }
        accessibility::product_focus();
        app.workspace.focus = Some(Action::Learning(Control::ReviewSurface));
        invalidate(hwnd);
    }
    true
}
