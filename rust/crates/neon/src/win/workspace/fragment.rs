//! The main score owns one reversible range gesture. Musical source frames
//! cross into Learning only after the same project and attempt are rechecked.
use super::*;
use crate::score_fragment::{self, Gesture, Pending, Scope};
use pianino_preview::RATE;
use std::ops::Range;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetCapture() -> Handle;
}

pub const HELP: &str = "Тяните по партитуре для выбора фрагмента. Стрелки сдвигают его; Shift со стрелками меняет конец. Ctrl+A — вся партия, Escape — снять, Enter — учить. Воспроизведение не запускается.";

fn song(app: &App) -> &pianino_midi::Song {
    app.practice.as_ref().map_or_else(
        || {
            if app.sound.play_version {
                app.book.project.song()
            } else {
                app.book.project.original()
            }
        },
        |training| &training.song,
    )
}
pub fn speed(app: &App) -> u8 {
    app.practice.as_ref().map_or(100, |t| t.session.speed())
}
fn end(app: &App) -> Option<u64> {
    score_fragment::musical_end(song(app))
}
fn scope(app: &App) -> Option<Scope> {
    Scope::new(
        &app.book.project,
        app.practice.as_ref().map(|t| t.session.take_identity()),
        app.sound.play_version,
        speed(app),
        end(app)?,
    )
}
fn current(app: &App, scope: &Scope) -> bool {
    end(app).is_some_and(|end| {
        scope.matches(
            &app.book.project,
            app.practice.as_ref().map(|t| t.session.take_identity()),
            app.sound.play_version,
            speed(app),
            end,
        )
    })
}

pub fn visible(app: &App) -> bool {
    primary(app)
        && !app.workspace.learning
        && !app.workspace.drawer
        && !app.workspace.more
        && !app.book.is_home()
        && app.manual.is_none()
}
pub fn available(app: &App) -> bool {
    visible(app)
        && !app.state.busy()
        && !app.player.read().0.busy()
        && !app.book.dirty()
        && app.pending.is_none()
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && app.game.active.is_none()
        && app.saved_review_visit.is_none()
        && app.workspace.learning_return.is_none()
        && app
            .practice
            .as_ref()
            .is_none_or(|t| !t.active && !t.is_saved_clip_active() && t.desk.is_none())
        && end(app).is_some()
}
pub fn captured(app: &App) -> bool {
    app.workspace.fragment_gesture.is_some()
}

/// Last committed choice, never a moving pointer preview.
pub fn selected(app: &App) -> Option<Range<u64>> {
    learning::selected_fragment(app).or_else(|| {
        app.practice.is_none().then(|| {
            app.workspace
                .pending_fragment
                .as_ref()?
                .range(&app.book.project, app.sound.play_version)
        })?
    })
}
pub fn preview(app: &App) -> Option<Range<u64>> {
    app.workspace
        .fragment_gesture
        .as_ref()
        .filter(|gesture| current(app, &gesture.scope))
        .and_then(Gesture::range)
        .or_else(|| selected(app))
}
pub fn caption(app: &App) -> String {
    if let Some(range) = preview(app) {
        format!(
            "Фрагмент {}–{} · Enter — учить · Esc — снять",
            crate::desk::time(range.start),
            crate::desk::time(range.end)
        )
    } else {
        "Выделите фрагмент мышью или стрелками · Ctrl+A — вся партия".into()
    }
}

pub fn help(app: &App) -> String {
    let range = preview(app).map_or_else(String::new, |range| {
        format!(
            "Начало {:.3} с, конец {:.3} с исходной партии. ",
            range.start as f64 / f64::from(RATE),
            range.end as f64 / f64::from(RATE)
        )
    });
    format!("{range}Скорость отображения {} %. {HELP}", speed(app))
}

fn commit(app: &mut App, range: Range<u64>) -> Result<(), &'static str> {
    if !available(app) || range.start >= range.end || end(app).is_none_or(|end| range.end > end) {
        return Err("Остановите исполнение и выберите фрагмент текущей партии");
    }
    if let Some(training) = &app.practice {
        app.workspace.learning_fragment = Some(crate::desk::FragmentSelection::from_range(
            &app.book.project,
            &training.session,
            range,
        ));
        app.workspace.pending_fragment = None;
    } else {
        let source = game::piano(song(app));
        let pending = Pending::new(&app.book.project, &source, app.sound.play_version, range)?;
        app.workspace.pending_fragment = Some(pending);
        app.workspace.learning_fragment = None;
    }
    Ok(())
}

/// Consume the automatic choice at the explicit Learning setup boundary.
/// This does not attach old choices to a later arbitrary practice restart.
pub(super) fn bind_prepared(app: &mut App) {
    if !app.workspace.learning || app.practice.is_none() {
        return;
    }
    let Some(pending) = app.workspace.pending_fragment.take() else {
        return;
    };
    let training = app.practice.as_ref().unwrap();
    if let Some(range) = pending.prepared_range(&app.book.project, &training.song) {
        app.workspace.learning_fragment = Some(crate::desk::FragmentSelection::from_range(
            &app.book.project,
            &training.session,
            range,
        ));
    } else {
        app.hud_error = Some("Партия изменилась. Выберите учебный фрагмент снова.".into());
    }
}
pub(super) fn retire_replaced(app: &mut App) {
    if app
        .workspace
        .pending_fragment
        .as_ref()
        .is_some_and(|pending| {
            pending
                .range(&app.book.project, app.sound.play_version)
                .is_none()
                || app.practice.is_some() && !app.workspace.learning
        })
    {
        app.workspace.pending_fragment = None;
    }
}

fn release(hwnd: Handle) {
    // Release only our actual capture. A new native owner may have taken it.
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
}
fn cancel(hwnd: Handle, app: &mut App) {
    if app.workspace.fragment_gesture.take().is_some() {
        release(hwnd);
        invalidate(hwnd);
    }
}

/// Captured input reaches this owner before shell buttons, editors or seek.
pub(crate) fn captured_route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    let Some(gesture) = &app.workspace.fragment_gesture else {
        return false;
    };
    let valid = available(app)
        && current(app, &gesture.scope)
        && app_layout(hwnd, app).fragment_surface(app) == gesture.surface;
    if !valid || matches!(msg, 0x05 | 0x08 | 0x10 | 0x1f | 0x215 | 0x233 | 0x2e0) {
        cancel(hwnd, app);
        return matches!(msg, 0x200..=0x202 | 0x215);
    }
    if msg == 0x100 && wp == 27 {
        cancel(hwnd, app);
        return true;
    }
    if msg == 0x104 && wp == 0x73 && lp & (1 << 29) != 0 {
        cancel(hwnd, app);
        return false;
    }
    if matches!(msg, 0x200..=0x202) {
        if unsafe { GetCapture() } != hwnd {
            cancel(hwnd, app);
            return true;
        }
        let layout = app_layout(hwnd, app);
        let (x, _) = layout.logical_point(lp as i16 as i32, (lp >> 16) as i16 as i32);
        app.workspace.fragment_gesture.as_mut().unwrap().update(x);
        if msg == 0x202 {
            let gesture = app.workspace.fragment_gesture.take().unwrap();
            release(hwnd);
            if let Some(range) = gesture.range()
                && let Err(reason) = commit(app, range)
            {
                app.hud_error = Some(reason.into());
            }
        }
        invalidate(hwnd);
        return true;
    }
    matches!(msg, 0x100..=0x109 | 0x20a | 0x20e)
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if msg == 0x201 && available(app) {
        let physical = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        if layout.workspace_hit(app, physical.0, physical.1) != Some(Action::Fragment) {
            return false;
        }
        let (x, y) = layout.logical_point(physical.0, physical.1);
        let Some(gesture) =
            scope(app).and_then(|scope| Gesture::begin(scope, layout.fragment_surface(app), x, y))
        else {
            return false;
        };
        accessibility::product_focus();
        app.workspace.focus = Some(Action::Fragment);
        app.focus = None;
        app.hud_error = None;
        unsafe {
            SetCapture(hwnd);
        }
        if unsafe { GetCapture() } == hwnd {
            app.workspace.fragment_gesture = Some(gesture);
        }
        invalidate(hwnd);
        return true;
    }
    if msg != 0x100 || app.workspace.focus != Some(Action::Fragment) || !available(app) {
        return false;
    }
    let ctrl = unsafe { GetKeyState(17) < 0 };
    let shift = unsafe { GetKeyState(16) < 0 };
    let end = end(app).unwrap();
    let next = match wp {
        27 => {
            app.workspace.learning_fragment = None;
            app.workspace.pending_fragment = None;
            app.hud_error = None;
            invalidate(hwnd);
            return true;
        }
        13 if lp & (1 << 30) == 0 => {
            learning::fragment(hwnd, app);
            return true;
        }
        65 if ctrl => 0..end,
        0x25 | 0x27 if !ctrl => {
            let step = u64::from(RATE);
            let range = selected(app).unwrap_or_else(|| {
                let start = ((u128::from(app.frame) * u128::from(speed(app)) + 50) / 100)
                    .min(u128::from(end - 1)) as u64;
                start..start.saturating_add(step).min(end)
            });
            score_fragment::nudge(range, wp == 0x27, shift, step, end)
        }
        _ => return false,
    };
    accessibility::product_focus();
    if let Err(reason) = commit(app, next) {
        app.hud_error = Some(reason.into());
    }
    invalidate(hwnd);
    true
}
