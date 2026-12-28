//! Contextual controls inside the existing window. A take remains untouched
//! until the selected clip, tempo and assigned keys have passed preflight.
use super::*;
use crate::desk::{Desk, Page};
use crate::training::reviews::{self, View};
use std::sync::Arc;

mod selection_entry;
pub(super) use selection_entry::{SelectionVisit, open_selection, selection_entry_available};

#[derive(Clone, Copy)]
enum VisitKind {
    Saved(u64),
    Learning,
    Local,
}

/// The live take is suspended as owned objects, including its transport cursor.
/// Reconfiguring that player would destroy the state that Return must preserve.
pub(super) struct ReturnView {
    owner: u64,
    visit: VisitKind,
    parent: Option<Box<ReturnView>>,
    place: studio_mode::Place,
    selected_skill: Option<pianino_assist::fixed::Skill>,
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
        self.owner == training.reviews.owner
            && match self.visit {
                VisitKind::Saved(visit) => training.saved_clip_id() == Some(visit),
                VisitKind::Learning => !training.is_saved_clip_active(),
                VisitKind::Local => {
                    !training.is_saved_clip_active()
                        && training
                            .desk
                            .as_ref()
                            .is_some_and(|desk| desk.backup.is_some())
                }
            }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Entry {
    Fragment,
    Saved,
    Completed,
}

/// Every direct Learning route is available from an idle opened document.
/// Preparing a read-only review or a fragment must not require an earlier
/// full Assist performance, nor silently replace an active take or draft.
pub(super) fn entry_available(app: &App) -> bool {
    !app.book.open && idle_entry_available(app)
}

fn idle_entry_available(app: &App) -> bool {
    !app.book.is_home()
        && !app.book.dirty()
        && !app.state.busy()
        && app.state != Phase::Error
        && !app.player.read().0.busy()
        && app.player.read().0 != Phase::Error
        && !app.loading.active()
        && app.pending.is_none()
        && app.pressed.is_none()
        && !app.placement.editing()
        && app.manual.is_none()
        && !app.game.open
        && app.game.active.is_none()
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && app.data.is_none()
        && app.catalog.is_none()
        && app.import.is_none()
        && app.music.is_none()
        && app.preferences.is_none()
        && app.appearance.panel.is_none()
        && app.history.panel.is_none()
        && app.practice.as_ref().is_none_or(|training| {
            !training.active
                && !training.is_saved_clip_active()
                && !training.reviews.busy()
                && !training.reviews.opened()
                && training.desk.is_none()
        })
}

fn restore_view(app: &mut App, saved: ReturnView) {
    app.player = returned_player(saved.player, &app.player);
    app.chart = saved.chart;
    app.overlay = saved.overlay;
    app.duration = saved.duration;
    app.frame = saved.frame;
    app.state = saved.state;
    app.countdown = saved.countdown;
    app.studio.place = saved.place;
    app.selected_skill = saved.selected_skill;
    app.saved_review_visit = saved.parent.map(|parent| *parent);
    app.cache = canvas::Cache::default();
}

/// Create the idle practice plan in a separate owner. The old transport and
/// viewport remain owned until Back; no Start, note or output command occurs.
fn prepare_learning(app: &mut App) -> Result<Option<&'static str>, &'static str> {
    if app.practice.is_some() {
        return Ok(None);
    }
    if app.saved_review_visit.is_some() {
        return Err("Сначала вернитесь из текущего упражнения");
    }
    let (selected, notice) = assist_settings::learning_choice(app.ci, app.keyboard);
    let choice = selected.choice;
    let prepared = source::PreparedDocument::for_learning(
        &app.book.project,
        app.bank.clone(),
        &app.player,
        source::StartupTraining {
            level: choice.name().into(),
            speed: choice.speed,
            hints: selected.hints,
            fixed: choice.fixed,
            keyboard: app.keyboard,
            skill: calibrate::exercise::selected(app).cloned(),
        },
    )?;
    let mut take = prepared.finish_assist(app, &app.title)?;
    take.ordinary_assist();
    // Swap the app's owned transport into a return value. The temporary
    // placeholder is idle; activate consumes the fully prepared candidate.
    let placeholder = Player::new(
        app.book.project.song().clone(),
        app.bank.clone(),
        app.ci,
        app.duration,
        None,
    )
    .map_err(|_| "Не удалось сохранить исходное состояние композиции")?;
    placeholder.set_volume(app.player.volume());
    let count = app.player.rehearse;
    let saved = ReturnView {
        owner: 0,
        visit: VisitKind::Learning,
        parent: None,
        place: app.studio.place,
        selected_skill: app.selected_skill.clone(),
        player: std::mem::replace(&mut app.player, placeholder),
        chart: std::mem::replace(&mut app.chart, Chart::new(app.book.project.song())),
        overlay: std::mem::take(&mut app.overlay),
        duration: app.duration,
        frame: app.frame,
        state: app.state,
        countdown: app.countdown,
    };
    app.player.rehearse = count;
    take.activate(app);
    let mut saved = saved;
    saved.owner = app.practice.as_ref().unwrap().reviews.owner;
    app.saved_review_visit = Some(saved);
    app.studio.place = studio_mode::Place::Computer;
    app.state = Phase::Ready;
    app.countdown = 0;
    app.cache = canvas::Cache::default();
    Ok(notice)
}

fn return_learning(app: &mut App) -> bool {
    let restore = app.saved_review_visit.as_ref().is_some_and(|saved| {
        matches!(saved.visit, VisitKind::Learning)
            && app.practice.as_ref().is_some_and(|training| {
                saved.matches(training) && !training.active && training.desk.is_none()
            })
    });
    if !restore || app.player.read().0.busy() {
        return false;
    }
    if let Some(mut training) = app.practice.take() {
        training.close_history();
    }
    let saved = app.saved_review_visit.take().unwrap();
    restore_view(app, saved);
    true
}

pub(super) fn open_entry(hwnd: Handle, app: &mut App, entry: Entry) {
    if !entry_available(app) {
        app.hud_error = Some("Остановите исполнение и сохраните изменения перед обучением".into());
        return;
    }
    let result = (|| {
        if matches!(entry, Entry::Completed) {
            return app
                .practice
                .as_mut()
                .ok_or("Завершённого разбора пока нет. Откройте сохранённые разборы")?
                .open_completed_review(app.player.rehearse)
                .map(|()| None);
        }
        let selected =
            if matches!(entry, Entry::Fragment) {
                if let Some(selection) = &app.book.selection {
                    // Rows are the current marks. selected_ids is the editing
                    // cache filled when applying them, so it can still be stale.
                    let ids =
                        selection
                            .rows
                            .iter()
                            .map(|&row| {
                                app.book.project.ids().get(row).copied().ok_or(
                                    "Выделенная нота больше не принадлежит открытой композиции",
                                )
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                    Training::selected_fragment_range(&app.book.project, &ids)?
                } else {
                    None
                }
            } else {
                None
            };
        let notice = prepare_learning(app)?;
        calibrate::snapshot(app);
        let training = app.practice.as_mut().ok_or("Нет подготовленной партии")?;
        training.open_learning_fragment(app.player.rehearse, selected)?;
        if matches!(entry, Entry::Saved) {
            training.reviews.list();
        }
        Ok(notice)
    })();
    match result {
        Err(error) => {
            return_learning(app);
            app.hud_error = Some(error.into());
        }
        Ok(notice) => {
            // This is a usable prepared exercise. A preference warning must
            // stay on its setup, not masquerade as failed history navigation.
            app.hud_error = None;
            if let Some(training) = &mut app.practice {
                training.notice = notice;
            }
        }
    }
    app.focus = None;
    app.hover = None;
    refresh(hwnd, app);
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub(super) fn discard_replaced_visit(app: &mut App) {
    selection_entry::discard_replaced(app);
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
    if app
        .saved_review_visit
        .as_ref()
        .is_some_and(|saved| matches!(saved.visit, VisitKind::Saved(_)))
        || phase.busy()
    {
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
    player.inherit_listening(&app.player)?;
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
        visit: VisitKind::Saved(visit),
        parent: app.saved_review_visit.take().map(Box::new),
        place: app.studio.place,
        selected_skill: app.selected_skill.clone(),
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
    let VisitKind::Saved(visit) = saved.visit else {
        return Err("Нет сохранённого разбора для возврата");
    };
    training.exit_saved_clip(visit, &app.book.project)?;
    let saved = app.saved_review_visit.take().unwrap();
    restore_view(app, saved);
    Ok(())
}

/// A local retry owns a separate player just like a saved-review visit.
/// Reconfiguring the source player would erase the completed run, its exact
/// position and output receipt even when the UI later drew "Finished" again.
fn prepare_local(app: &mut App) -> Result<u64, &'static str> {
    if app.state.busy() || app.player.read().0.busy() {
        return Err("Остановите исполнение перед тренировкой фрагмента");
    }
    let training = app.practice.as_ref().ok_or("Нет текущей тренировки")?;
    if training.active
        || training.is_saved_clip_active()
        || training
            .desk
            .as_ref()
            .is_none_or(|desk| desk.backup.is_some())
    {
        return Err("Сначала вернитесь к настройке текущего упражнения");
    }
    let mut player = Player::new(
        training.song.clone(),
        Arc::clone(&app.bank),
        app.ci,
        training.length,
        Some(training.session.assigned().to_vec()),
    )
    .map_err(|_| "Не удалось подготовить проигрыватель упражнения")?;
    player.inherit_listening(&app.player)?;
    player.rehearse = app.player.rehearse;
    let mut chart = Chart::new(&training.song);
    let training = app.practice.as_mut().unwrap();
    let duration = training.start_clip(&mut chart, &mut player)?;
    app.saved_review_visit = Some(ReturnView {
        owner: training.reviews.owner,
        visit: VisitKind::Local,
        parent: app.saved_review_visit.take().map(Box::new),
        place: app.studio.place,
        selected_skill: app.selected_skill.clone(),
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
    Ok(duration)
}

fn local_return_available(app: &App) -> bool {
    app.saved_review_visit.as_ref().is_some_and(|saved| {
        matches!(saved.visit, VisitKind::Local)
            && app
                .practice
                .as_ref()
                .is_some_and(|training| saved.matches(training) && !training.active)
    }) && !app.player.read().0.busy()
}

fn return_local(app: &mut App) -> Result<(), &'static str> {
    if !local_return_available(app) {
        return Err("Остановите упражнение перед возвратом к исходной попытке");
    }
    // Restore the original scoring owner first. Any refused reconfiguration
    // leaves the retained view owned and available for another Return.
    app.practice
        .as_mut()
        .ok_or("Нет текущей тренировки")?
        .leave_clip(&mut app.chart, &mut app.player)?;
    let saved = app.saved_review_visit.take().unwrap();
    restore_view(app, saved);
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
        return matches!(key, 27 | 0x42) && local_return_available(app);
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
    super::calibrate::snapshot(app);
    let Some(training) = app.practice.as_ref() else {
        return false;
    };
    let first_local = !training.is_saved_clip_active()
        && training
            .desk
            .as_ref()
            .is_some_and(|desk| desk.backup.is_none());
    let result = if first_local {
        prepare_local(app)
    } else {
        app.practice
            .as_mut()
            .unwrap()
            .start_clip(&mut app.chart, &mut app.player)
    };
    match result {
        Ok(duration) => {
            app.duration = duration;
            app.frame = 0;
            app.player.action(0);
            true
        }
        Err(reason) => {
            if let Some(t) = &mut app.practice {
                if let Some(d) = &mut t.desk {
                    d.error = Some(reason);
                    d.ladder.next = None;
                }
                t.notice = Some(reason);
            }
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
                if app
                    .saved_review_visit
                    .as_ref()
                    .is_some_and(|saved| matches!(saved.visit, VisitKind::Local))
                {
                    if let Err(error) = return_local(app)
                        && let Some(training) = &mut app.practice
                    {
                        training.notice = Some(error);
                    }
                } else {
                    match t.leave_clip(&mut app.chart, &mut app.player) {
                        Ok(duration) => app.duration = duration,
                        Err(e) => t.notice = Some(e),
                    }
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
    selection_entry::finish(app);
    return_learning(app);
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
        saved.set_sound(pianino_preview::Tone::Expressive, 0.73, 0, 1_000_000);
        saved.cue(123_456).unwrap();
        saved.set_volume(20);
        saved.rehearse = true;
        saved
            .set_bank_selection(pianino_preview::BankSelection::Builtin)
            .unwrap();
        let current = crate::runtime::idle_player_fixture();
        current.set_volume(87);
        let restored = returned_player(saved, &current);
        assert_eq!(restored.read(), (Phase::Ready, 123_456));
        assert_eq!(restored.volume(), 87);
        assert!(restored.rehearse);
        assert_eq!(
            restored.sound_settings(),
            (pianino_preview::Tone::Expressive, 0.73)
        );
        assert_eq!(
            restored.bank_selection(),
            pianino_preview::BankSelection::Builtin
        );
        assert_eq!(restored.repeat_snapshot().run_id, 0);
        assert!(!restored.needs_poll(Phase::Ready));
    }

    #[test]
    fn nested_learning_returns_each_owners_sound_and_only_shares_the_volume_choice() {
        use pianino_preview::{BankSelection, Tone};
        let mut original = crate::runtime::idle_player_fixture();
        original.set_sound(Tone::Expressive, 0.73, 0, 1_000_000);
        original.set_bank_selection(BankSelection::Builtin).unwrap();
        original.cue(123_456).unwrap();
        original.rehearse = true;
        original.set_volume(28);

        let mut learning = crate::runtime::training_player_fixture(900_000, vec![true, false]);
        learning.inherit_listening(&original).unwrap();
        learning
            .configure_range(70, vec![true, false], Some(44_100..88_200))
            .unwrap();
        assert_eq!(learning.sound_settings(), (Tone::Expressive, 0.73));
        assert_eq!(learning.bank_selection(), BankSelection::Builtin);
        assert_eq!(learning.diagnostic_speed(), 70);
        assert_eq!(learning.selection_start(), Some(44_100));
        assert_eq!(original.read(), (Phase::Ready, 123_456));

        // An explicit choice made inside this owner belongs to its saved
        // exercise. The original document's choice stays in the return stack.
        learning.set_sound(Tone::Classic, 0.61, 0, 900_000);
        learning
            .set_bank_selection(BankSelection::Requested)
            .unwrap();
        learning.set_volume(61);
        let mut saved = crate::runtime::training_player_fixture(900_000, vec![false, true]);
        saved
            .configure_range(50, vec![false, true], Some(88_200..176_400))
            .unwrap();
        saved.inherit_listening(&learning).unwrap();
        assert_eq!(saved.sound_settings(), (Tone::Classic, 0.61));
        assert_eq!(saved.bank_selection(), BankSelection::Requested);
        assert_eq!(saved.diagnostic_speed(), 50);
        assert_eq!(saved.selection_start(), Some(88_200));
        saved.set_volume(87);

        let learning = returned_player(learning, &saved);
        assert_eq!(learning.sound_settings(), (Tone::Classic, 0.61));
        assert_eq!(learning.bank_selection(), BankSelection::Requested);
        assert_eq!(learning.diagnostic_speed(), 70);
        assert_eq!(learning.selection_start(), Some(44_100));
        assert_eq!(learning.volume(), 87);
        let original = returned_player(original, &learning);
        assert_eq!(original.sound_settings(), (Tone::Expressive, 0.73));
        assert_eq!(original.bank_selection(), BankSelection::Builtin);
        assert_eq!(original.read(), (Phase::Ready, 123_456));
        assert_eq!(original.volume(), 87);
        assert!(original.rehearse);
        for player in [&original, &learning, &saved] {
            assert_eq!(player.repeat_snapshot().run_id, 0);
            assert!(!player.read().0.busy());
        }
    }
}
