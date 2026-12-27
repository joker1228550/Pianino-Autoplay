//! Contextual controls inside the existing window. A take remains untouched
//! until the selected clip, tempo and assigned keys have passed preflight.
use super::*;
use crate::desk::{Desk, Page};
use crate::training::reviews::{self, View};
use std::sync::Arc;

/// The live take is suspended as owned objects, including its transport cursor.
/// Reconfiguring that player would destroy the state that Return must preserve.
pub(super) struct ReturnView {
    owner: u64,
    visit: u64,
    player: Player,
    chart: Chart,
    overlay: canvas::overlay::Storage,
    duration: u64,
    frame: u64,
    state: Phase,
    countdown: u8,
}

impl ReturnView {
    fn matches(&self, training: &Training) -> bool {
        self.owner == training.reviews.owner && training.saved_clip_id() == Some(self.visit)
    }
}

pub(super) fn discard_replaced_visit(app: &mut App) {
    if app.saved_review_visit.as_ref().is_some_and(|saved| {
        app.practice
            .as_ref()
            .is_none_or(|training| !saved.matches(training))
    }) {
        // Opening or editing another document retires the old owner. It must
        // never acquire a Return command that restores the preceding document.
        app.saved_review_visit = None;
    }
}

fn prepare_saved(app: &mut App) -> Result<(), &'static str> {
    let phase = app.player.read().0;
    if app.saved_review_visit.is_some() || phase.busy() {
        return Err("Завершите текущее упражнение перед новым повтором");
    }
    if phase == Phase::Error || app.state == Phase::Error {
        return Err("Сначала восстановите вывод звука перед новым повтором");
    }
    let training = app.practice.as_ref().ok_or("Нет текущей тренировки")?;
    let prepared = training.prepare_saved_clip(&app.book.project, app.player.rehearse)?;
    let expected_duration = prepared.duration();
    let mut player = Player::new(
        training.song.clone(),
        Arc::clone(&app.bank),
        app.ci,
        training.length,
        Some(prepared.assigned().to_vec()),
    )
    .map_err(|_| "Не удалось подготовить проигрыватель упражнения")?;
    player.set_sound(app.sound.applied, 1., 0, training.length);
    player.set_volume(app.player.volume());
    player.rehearse = app.player.rehearse;
    player.configure_range(
        prepared.speed(),
        prepared.assigned().to_vec(),
        Some(prepared.range()),
    )?;
    let mut chart = Chart::new(&training.song);
    let training = app.practice.as_mut().unwrap();
    let (visit, duration) = training.commit_saved_clip(prepared, &app.book.project, &mut chart)?;
    debug_assert_eq!(duration, expected_duration);
    app.saved_review_visit = Some(ReturnView {
        owner: training.reviews.owner,
        visit,
        player: std::mem::replace(&mut app.player, player),
        chart: std::mem::replace(&mut app.chart, chart),
        overlay: std::mem::take(&mut app.overlay),
        duration: app.duration,
        frame: app.frame,
        state: app.state,
        countdown: app.countdown,
    });
    app.duration = duration;
    app.frame = 0;
    app.state = Phase::Ready;
    app.countdown = 0;
    app.cache = canvas::Cache::default();
    Ok(())
}

fn return_saved(app: &mut App) -> Result<(), &'static str> {
    if app.player.read().0.busy() {
        return Err("Остановите упражнение перед возвратом к разбору");
    }
    let training = app.practice.as_mut().ok_or("Нет текущей тренировки")?;
    let saved = app
        .saved_review_visit
        .as_ref()
        .ok_or("Нет сохранённого состояния")?;
    if !saved.matches(training) {
        return Err("Текущая партия уже изменилась");
    }
    training.exit_saved_clip(saved.visit, &app.book.project)?;
    let saved = app.saved_review_visit.take().unwrap();
    app.player = returned_player(saved.player, &app.player);
    app.chart = saved.chart;
    app.overlay = saved.overlay;
    app.duration = saved.duration;
    app.frame = saved.frame;
    app.state = saved.state;
    app.countdown = saved.countdown;
    app.cache = canvas::Cache::default();
    Ok(())
}

fn returned_player(saved: Player, current: &Player) -> Player {
    // Volume is an explicit shared listening preference. Its atomic setter
    // leaves the retained run, source cursor, sound and count-in untouched.
    saved.set_volume(current.volume());
    saved
}

pub(super) fn enabled(app: &App, key: usize) -> bool {
    let Some(t) = &app.practice else { return false };
    if app.state.busy()
        || app.placement.editing()
        || app.loading.active()
        || app.pending.is_some()
        || app.book.open
        || app.data.is_some()
        || app.catalog.is_some()
        || app.music.is_some()
        || app.preferences.is_some()
        || app.appearance.panel.is_some()
        || app.history.panel.is_some()
        || app.manual.is_some()
        || app.game.open
        || app.sound.open
        || app.midi.step != 0
        || app.calibration.active()
        || app.calibration.busy()
        || source::busy(app)
        || sound::busy(app)
    {
        return false;
    }
    if key == reviews::RETURN_REVIEW {
        return !app.player.read().0.busy()
            && app
                .saved_review_visit
                .as_ref()
                .is_some_and(|saved| saved.matches(t))
            && t.review_enabled(key);
    }
    if app.state == Phase::Error {
        return false;
    }
    if t.reviews.opened() {
        return t.review_enabled(key);
    }
    if t.desk.is_none() {
        return key == 0x42;
    }
    t.review_enabled(key)
}

pub(super) fn running(app: &App) -> bool {
    app.practice
        .as_ref()
        .and_then(|t| t.desk.as_ref())
        .is_some_and(|d| d.page == Page::Playing)
}
pub(super) fn start(app: &mut App) -> bool {
    if app.calibration.busy() || source::busy(app) || sound::busy(app) {
        return false;
    }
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
    if matches!(k, 0x42 | reviews::SAVED | reviews::REPEAT) {
        super::calibrate::snapshot(app);
    }
    let tab_order = if k == 9 {
        app_layout(hwnd, app)
            .accessible_lesson(app)
            .into_iter()
            .map(|(key, _, _)| key)
            .filter(|&key| enabled(app, key))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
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
        // SAFETY: read Shift only on the window's owning thread.
        let back = unsafe { GetKeyState(16) } < 0;
        let at = t
            .history_focus
            .and_then(|key| tab_order.iter().position(|&k| k == key));
        if !tab_order.is_empty() {
            let next = at.map_or(if back { tab_order.len() - 1 } else { 0 }, |at| {
                if back {
                    (at + tab_order.len() - 1) % tab_order.len()
                } else {
                    (at + 1) % tab_order.len()
                }
            });
            t.history_focus = Some(tab_order[next]);
        }
        return;
    }
    let focus = t.history_focus.take();
    let k = if k == 13 { focus.unwrap_or(k) } else { k };
    if t.is_saved_clip_active() && matches!(k, 27 | 0x42 | reviews::RETURN_REVIEW) {
        if let Err(reason) = return_saved(app)
            && let Some(t) = app.practice.as_mut()
        {
            t.notice = Some(reason);
            t.reviews.status = reason.into();
        }
        return;
    }
    if t.reviews.opened() {
        let key = match (t.reviews.view, k) {
            (View::List, 13) => reviews::OPEN,
            (View::List, 0x26) => reviews::PREVIOUS,
            (View::List, 0x28) => reviews::NEXT,
            (View::Detail, 0x25) => reviews::EVENT_PREVIOUS,
            (View::Detail, 0x27) => reviews::EVENT_NEXT,
            (View::Detail, 0x26) => reviews::PROBLEM_PREVIOUS,
            (View::Detail, 0x28) => reviews::PROBLEM_NEXT,
            (View::Detail, 13) => reviews::REPEAT,
            _ => k,
        };
        if key == reviews::REPEAT {
            if let Err(reason) = prepare_saved(app)
                && let Some(t) = app.practice.as_mut()
            {
                t.reviews.status = reason.into();
            }
        } else {
            t.reviews.action(key);
        }
        return;
    }
    if t.is_saved_clip_active() && !t.review_enabled(k) {
        return;
    }
    if matches!(k, reviews::SAVE | reviews::SAVED) && !app.state.busy() {
        if k == reviews::SAVE && t.review_enabled(k) {
            t.save_review();
        } else if k == reviews::SAVED && t.reviews.enabled(k) {
            t.cancel_clear();
            t.reviews.list();
        }
        return;
    }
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
        if t.normal_controls {
            if let Err(error) = super::assist_settings::open(hwnd, app) {
                app.hud_error = Some(error);
            }
            return;
        }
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
    let previous_state = app.state;
    command(hwnd, app, k);
    if app.state != previous_state {
        // Preparing or returning a saved exercise moves an already idle
        // Player and its published state together. Refresh sees no later
        // transition, so publish the corresponding caption at this boundary.
        caption(hwnd, app);
    }
    if k != 9
        && let Some(t) = &mut app.practice
    {
        t.reviews.advance();
    }
    app.hover = None;
    app.focus = None;
    refresh(hwnd, app);
    invalidate(hwnd);
    sync_layer(hwnd, app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returning_a_saved_player_keeps_cursor_and_count_with_the_latest_volume() {
        let mut saved = crate::runtime::idle_player_fixture();
        saved.cue(123_456).unwrap();
        saved.set_volume(20);
        saved.rehearse = true;
        let current = crate::runtime::idle_player_fixture();
        current.set_volume(87);
        let restored = returned_player(saved, &current);
        assert_eq!(restored.read(), (Phase::Ready, 123_456));
        assert_eq!(restored.volume(), 87);
        assert!(restored.rehearse);
        assert_eq!(restored.repeat_snapshot().run_id, 0);
        assert!(!restored.needs_poll(Phase::Ready));
    }
}
