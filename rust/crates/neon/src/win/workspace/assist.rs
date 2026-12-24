//! Native local Assist visit. Reuses the real training/lesson engine and
//! preserves the ordinary player. No foreground game, MIDI-out or vocal
//! route is armed by any of these commands.
use super::*;
use std::{
    sync::Arc,
    thread::{self, JoinHandle},
};

const TIMER: usize = 0x41535354;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Level {
    Beginner,
    Easy,
    Medium,
    Hard,
    Expert,
}
impl Level {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Beginner => "Новичок",
            Self::Easy => "Лёгкий",
            Self::Medium => "Средний",
            Self::Hard => "Сложный",
            Self::Expert => "Эксперт",
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Beginner => "workspace.assist.level.beginner",
            Self::Easy => "workspace.assist.level.easy",
            Self::Medium => "workspace.assist.level.medium",
            Self::Hard => "workspace.assist.level.hard",
            Self::Expert => "workspace.assist.level.expert",
        }
    }
    fn engine(self) -> &'static str {
        match self {
            Self::Beginner => "beginner",
            Self::Easy => "easy",
            Self::Medium => "medium",
            Self::Hard => "hard",
            Self::Expert => "expert",
        }
    }
}

struct Identity {
    project: pianino_midi::Project,
    title: String,
    link: Option<(crate::library::Id, [u8; 32])>,
    keyboard: keys::Mapping,
    tone: pianino_preview::Tone,
    play_version: bool,
}
impl Identity {
    fn capture(app: &App) -> Self {
        Self {
            project: app.book.project.clone(),
            title: app.title.clone(),
            link: app.music_link,
            keyboard: app.keyboard,
            tone: app.sound.applied,
            play_version: app.sound.play_version,
        }
    }
    fn matches(&self, app: &App) -> bool {
        self.title == app.title
            && self.link == app.music_link
            && self.keyboard == app.keyboard
            && self.tone == app.sound.applied
            && self.play_version == app.sound.play_version
            && self.project.bytes() == app.book.project.bytes()
    }
}
struct Pending {
    identity: Identity,
    cursor: (Phase, u64),
    cancelled: bool,
    job: JoinHandle<Result<source::PreparedDocument, &'static str>>,
}
struct Visit {
    identity: Identity,
    ordinary: source::Take,
    adapted: Option<Arc<pianino_assist::majestic::Review>>,
    overlay: canvas::overlay::Storage,
}

#[derive(Default)]
pub(crate) struct State {
    choosing: bool,
    pending: Option<Pending>,
    visit: Option<Visit>,
}
impl State {
    pub(crate) fn choosing(&self) -> bool {
        self.choosing
    }
    pub(crate) fn preparing(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn visiting(&self) -> bool {
        self.visit.is_some()
    }
    pub(crate) fn modal(&self) -> bool {
        self.choosing() || self.preparing()
    }
    pub(super) fn choose(&mut self) {
        if self.pending.is_none() && self.visit.is_none() {
            self.choosing = true;
        }
    }
    pub(super) fn cancel(&mut self) {
        self.choosing = false;
        if let Some(pending) = &mut self.pending {
            pending.cancelled = true;
        }
    }
}

pub(super) fn can_enter(app: &App) -> bool {
    super::base(app)
        && !app.book.is_home()
        && app.audition.is_none()
        && app.quick_music.can_open()
        && app.player.midi_output().is_none()
        && !app.workspace_assist.preparing()
        && !app.workspace_assist.visiting()
}

pub(super) fn strip_visible(app: &App) -> bool {
    app.workspace_assist.visiting()
        && app.practice.as_ref().is_some_and(|t| t.panel().is_none())
        && !app.book.open
        && app.book.text.is_none()
        && !app.game.open
        && !app.sound.open
        && !app.calibration.active()
        && app.midi.step == 0
        && app.manual.is_none()
        && app.catalog.is_none()
        && app.music.is_none()
        && app.history.panel.is_none()
        && app.data.is_none()
        && app.preferences.is_none()
        && app.appearance.panel.is_none()
        && app.piano_edit.is_none()
        && app.import.is_none()
        && !app.placement.editing()
}

pub(super) fn can_return(app: &App) -> bool {
    strip_visible(app)
        && !app.loading.active()
        && !app.state.busy()
        && !app.player.read().0.busy()
        && app.audition.is_none()
        && app.pending.is_none()
        && app.saved_review_visit.is_none()
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && app
            .practice
            .as_ref()
            .is_some_and(|t| !t.history_busy() && !t.is_saved_clip_active())
        && !notice_bridge::performing(app)
}

pub(super) fn prepare(hwnd: Handle, app: &mut App, level: Level) -> Result<(), &'static str> {
    if !can_enter(app) || !app.workspace_assist.choosing() {
        return Err("Завершите текущую операцию перед выбором сложности.");
    }
    let identity = Identity::capture(app);
    let project = identity.project.clone();
    let bank = Arc::clone(&app.bank);
    let tone = identity.tone;
    let keyboard = identity.keyboard;
    // Timer is installed before the pure worker; if starting fails no work
    // survives. The existing preparation engine opens no endpoint here.
    if unsafe { SetTimer(hwnd, TIMER, 35, 0) } == 0 {
        return Err("Не удалось запустить таймер подготовки Assist.");
    }
    let job = thread::Builder::new()
        .name("workspace-assist".into())
        .spawn(move || {
            source::PreparedDocument::with_training(
                &project,
                bank,
                tone,
                Some(source::StartupTraining {
                    level: level.engine().into(),
                    speed: 100,
                    hints: true,
                    fixed: keyboard == keys::Mapping::Virtual,
                    keyboard,
                    skill: None,
                }),
            )
        });
    let job = match job {
        Ok(job) => job,
        Err(_) => {
            unsafe { KillTimer(hwnd, TIMER) };
            return Err("Не удалось создать подготовку Assist.");
        }
    };
    app.workspace_assist.choosing = false;
    app.workspace_assist.pending = Some(Pending {
        identity,
        cursor: app.player.read(),
        cancelled: false,
        job,
    });
    app.hud_error = Some("Готовим Assist · воспроизведение не запущено.".into());
    invalidate(hwnd);
    Ok(())
}

fn poll(hwnd: Handle, app: &mut App) {
    if !app
        .workspace_assist
        .pending
        .as_ref()
        .is_some_and(|p| p.job.is_finished())
    {
        return;
    }
    unsafe { KillTimer(hwnd, TIMER) };
    let pending = app
        .workspace_assist
        .pending
        .take()
        .expect("finished preparation");
    let result = pending
        .job
        .join()
        .unwrap_or(Err("Подготовка Assist прервана."));
    if pending.cancelled {
        invalidate(hwnd);
        return;
    }
    if !can_enter(app) || !pending.identity.matches(app) || pending.cursor != app.player.read() {
        app.hud_error = Some("Студия изменилась. Повторно выберите Assist.".into());
        invalidate(hwnd);
        return;
    }
    match result.and_then(|prepared| prepared.finish_startup(app, &app.title)) {
        Ok(take) => {
            let overlay = std::mem::take(&mut app.overlay);
            let adapted = app.game.active.take();
            let ordinary = take.exchange(app);
            app.workspace_assist.visit = Some(Visit {
                identity: pending.identity,
                ordinary,
                adapted,
                overlay,
            });
            app.hud_error = None;
            app.shifts = 0;
            app.hover = None;
            app.focus = None;
            app.cache = canvas::Cache::default();
            refresh(hwnd, app);
            sync_layer(hwnd, app);
            invalidate(hwnd);
        }
        Err(error) => {
            app.hud_error = Some(error.into());
            invalidate(hwnd);
        }
    }
}

pub(super) fn leave(hwnd: Handle, app: &mut App) -> Result<(), &'static str> {
    if !can_return(app) {
        return Err("Остановите Assist, закройте упражнение и дождитесь записи истории.");
    }
    let saved = app
        .workspace_assist
        .visit
        .as_ref()
        .ok_or("Нет открытого Assist.")?;
    let unchanged = saved.identity.matches(app);
    // Prepare the replacement before touching the retained player or the
    // current training journal. On failure the user remains in Assist.
    let replacement = if unchanged {
        None
    } else {
        Some(source::Take::ordinary_after_assist(app)?)
    };
    if let Some(t) = &mut app.practice {
        t.close_history();
    }
    let saved = app.workspace_assist.visit.take().expect("checked visit");
    let ordinary = if let Some(replacement) = replacement {
        app.game.active = None;
        replacement
    } else {
        app.game.active = saved.adapted;
        saved.ordinary
    };
    drop(ordinary.exchange(app));
    if unchanged {
        app.overlay = saved.overlay;
    }
    app.hud_error = if unchanged {
        None
    } else {
        Some("Обычный режим подготовлен из текущей редакции. Позиция сброшена.".into())
    };
    app.shifts = 0;
    app.hover = None;
    app.focus = None;
    app.cache = canvas::Cache::default();
    refresh(hwnd, app);
    sync_layer(hwnd, app);
    invalidate(hwnd);
    Ok(())
}

pub(in crate::win) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize) -> bool {
    if msg == 0x113 && wp == TIMER {
        poll(hwnd, app);
        return true;
    }
    // Only the pending choice is cancelled. Never bypass a running lesson's
    // own Escape, Stop, save or window-close contract.
    if msg == 0x100
        && wp == 27
        && (app.workspace_assist.choosing() || app.workspace_assist.preparing())
    {
        accessibility::product_focus();
        app.focus = None;
        app.workspace_assist.cancel();
        app.hud_error = Some("Подготовка Assist отменена.".into());
        invalidate(hwnd);
        return true;
    }
    false
}

/// The choice/preparation strip temporarily owns ordinary keyboard and
/// pointer commands. UIA Wake, worker completion, close and focus loss keep
/// their established routes. Coordinates here already exclude the rail.
pub(in crate::win) fn modal_route(
    hwnd: Handle,
    app: &mut App,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if !app.workspace_assist.modal() {
        return false;
    }
    match msg {
        0x100 => {
            use super::StudioAction;
            let mut actions = StudioAction::actions(app)
                .iter()
                .copied()
                .filter(|&action| super::studio_action_enabled(app, action));
            if matches!(wp, 9 | 0x25 | 0x27) {
                let actions = actions.collect::<Vec<_>>();
                if !actions.is_empty() {
                    let backwards = wp == 0x25 || (wp == 9 && unsafe { GetKeyState(16) < 0 });
                    let current = actions.iter().position(|a| app.focus == Some(a.focus()));
                    let next = current.map_or(if backwards { actions.len() - 1 } else { 0 }, |i| {
                        (i + if backwards { actions.len() - 1 } else { 1 }) % actions.len()
                    });
                    accessibility::product_focus();
                    app.focus = Some(actions[next].focus());
                    invalidate(hwnd);
                }
            } else if matches!(wp, 13 | 32) && lp & (1 << 30) == 0 {
                let selected = app
                    .focus
                    .and_then(StudioAction::from_focus)
                    .filter(|&action| super::studio_action_enabled(app, action))
                    .or_else(|| actions.next());
                if let Some(action) = selected {
                    super::studio_action(hwnd, app, action);
                }
            }
            true
        }
        0x102 | 0x103 | 0x106 => true,
        0x200 => {
            let layout = app_layout(hwnd, app);
            motion::pointer(
                hwnd,
                app,
                &layout,
                lp as i16 as i32,
                (lp >> 16) as i16 as i32,
            );
            true
        }
        0x201 => {
            let layout = app_layout(hwnd, app);
            if let Some(action) =
                layout.studio_action_hit(app, lp as i16 as i32, (lp >> 16) as i16 as i32)
            {
                super::studio_action(hwnd, app, action);
            }
            true
        }
        0x202..=0x20e => true,
        0x233 => {
            document::discard_drop(wp);
            app.hud_error = Some("Сначала завершите или отмените подготовку Assist.".into());
            invalidate(hwnd);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels_are_exact_existing_engine_choices_and_unique_routes() {
        let levels = [
            Level::Beginner,
            Level::Easy,
            Level::Medium,
            Level::Hard,
            Level::Expert,
        ];
        assert_eq!(
            levels.map(Level::engine),
            ["beginner", "easy", "medium", "hard", "expert"]
        );
        assert_eq!(
            levels
                .map(Level::id)
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            5
        );
        let mut state = State::default();
        state.choose();
        assert!(state.choosing());
        state.cancel();
        assert!(!state.choosing());
        assert!(!state.preparing());
        assert!(!state.visiting());
    }
}
