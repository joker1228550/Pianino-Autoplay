//! R2 learning owns navigation and an exercise visit. The source player is
//! moved, never restarted or reconstructed when the user returns to Studio.
use super::*;
use crate::desk::{Desk, FragmentSelection, Page};
use crate::training::reviews;

pub mod review;

const CHOOSE_FRAGMENT: &str =
    "Выберите участок стрелками или «Вся композиция», затем нажмите «Начать упражнение».";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    Profile,
    #[default]
    Exercises,
    Review,
    History,
}
impl Tab {
    pub const ALL: [Self; 4] = [Self::Profile, Self::Exercises, Self::Review, Self::History];
    pub fn label(self) -> &'static str {
        match self {
            Self::Profile => "Мой профиль",
            Self::Exercises => "Упражнения",
            Self::Review => "Разбор",
            Self::History => "История и рекорды",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Tab(Tab),
    Choose,
    Start,
    Pause,
    Stop,
    Hand,
    PreviousNote,
    NextNote,
    FlipNote,
    Speed,
    Target,
    Count,
    Earlier,
    Later,
    Shorter,
    Longer,
    Whole,
    Review(crate::desk::review::Navigation),
    ReviewSurface,
    ReviewExercise,
    ReturnReview,
    RepeatTake,
    Repeat,
    Offer,
    Saved,
    Save,
    Export,
    Quieter,
    Louder,
    Back,
}
impl Control {
    pub fn id(self) -> &'static str {
        match self {
            Self::Tab(Tab::Profile) => "learning.tab.profile",
            Self::Tab(Tab::Exercises) => "learning.tab.exercises",
            Self::Tab(Tab::Review) => "learning.tab.review",
            Self::Tab(Tab::History) => "learning.tab.history",
            Self::Choose => "learning.exercise.choose",
            Self::Start => "learning.exercise.start",
            Self::Pause => "learning.exercise.pause",
            Self::Stop => "learning.exercise.stop",
            Self::Hand => "learning.exercise.hand",
            Self::PreviousNote => "learning.exercise.note.previous",
            Self::NextNote => "learning.exercise.note.next",
            Self::FlipNote => "learning.exercise.note.hand",
            Self::Speed => "learning.exercise.speed",
            Self::Target => "learning.exercise.target",
            Self::Count => "learning.exercise.count",
            Self::Earlier => "learning.exercise.earlier",
            Self::Later => "learning.exercise.later",
            Self::Shorter => "learning.exercise.shorter",
            Self::Longer => "learning.exercise.longer",
            Self::Whole => "learning.exercise.whole",
            Self::Review(action) => action.id(),
            Self::ReviewSurface => "learning.review.timeline",
            Self::ReviewExercise => "learning.review.exercise",
            Self::ReturnReview => "learning.review.return",
            Self::RepeatTake => "learning.review.repeat-take",
            Self::Repeat => "learning.exercise.repeat",
            Self::Offer => "learning.assist.next-level",
            Self::Saved => "learning.history.open",
            Self::Save => "learning.review.save",
            Self::Export => "learning.history.export",
            Self::Quieter => "learning.volume.minus",
            Self::Louder => "learning.volume.plus",
            Self::Back => "learning.back",
        }
    }
}

pub fn note_help(app: &App) -> String {
    let selected = app
        .practice
        .as_ref()
        .and_then(|t| {
            let d = t.desk.as_ref()?;
            let index = d.selected_note(&t.original)?;
            let note = t.song.notes.get(index)?;
            let hand = if *d.right.get(index)? {
                "правая"
            } else {
                "левая"
            };
            Some(format!(
                "Нота {} из {}: {}, {:.3}–{:.3} с исходной партии; рука: {hand}. ",
                d.cursor + 1,
                d.indices(&t.original).len(),
                crate::desk::pitch(note.pitch),
                t.original[index].0 as f64 / f64::from(pianino_preview::RATE),
                t.original[index].1 as f64 / f64::from(pianino_preview::RATE)
            ))
        })
        .unwrap_or_else(|| "В выбранном фрагменте нет нот. ".into());
    format!(
        "{selected}Стрелки вверх и вниз выбирают ноту. Enter или пробел на кнопке смены руки меняет её только в упражнении. Исходная попытка сохраняется; запуск — отдельно."
    )
}

pub(super) struct ReturnView {
    owner: u64,
    project: pianino_midi::ProjectSnapshot,
    player: Player,
    chart: Chart,
    overlay: canvas::overlay::Storage,
    duration: u64,
    frame: u64,
    state: Phase,
    countdown: u8,
}
impl ReturnView {
    fn matches(&self, app: &App) -> bool {
        app.practice
            .as_ref()
            .is_some_and(|t| t.reviews.owner == self.owner)
            && self.project.matches(&app.book.project)
    }
}

/// Built on explicit selection changes, never by paint or UIA polling. The
/// source chart's prefix maxima preserve sustained notes at a moving edge.
pub struct Preview {
    owner: u64,
    pub chart: Chart,
    pub summary: String,
}

fn update_preview(app: &mut App) {
    app.workspace.learning_preview = app.practice.as_ref().and_then(|t| {
        let d = t.desk.as_ref()?;
        let range = d.range();
        let selected = d.indices(&t.original);
        let human = selected.clone().filter(|&i| d.human(&t.session, i)).count();
        let mut chart = Chart::new(&t.song);
        for (i, n) in chart.notes.iter_mut().enumerate() {
            n.voice = u8::from(!d.human(&t.session, i));
        }
        Some(Preview {
            owner: t.reviews.owner,
            chart,
            summary: format!(
                "{} · {}–{} · вы {human} / помощь {}",
                d.caption(),
                crate::desk::time(range.start),
                crate::desk::time(range.end),
                selected.len() - human
            ),
        })
    });
}

pub(super) fn selected_fragment(app: &App) -> Option<std::ops::Range<u64>> {
    let training = app.practice.as_ref()?;
    let source = training
        .desk
        .as_ref()
        .and_then(|desk| desk.backup.as_ref())
        .unwrap_or(&training.session);
    app.workspace
        .learning_fragment
        .as_ref()?
        .range(&app.book.project, source)
}

fn remember_fragment(app: &mut App) {
    if let Some(training) = &mut app.practice
        && let Some(desk) = &training.desk
    {
        app.workspace.learning_fragment = Some(FragmentSelection::capture(
            &app.book.project,
            &training.session,
            desk,
        ));
        if training.notice == Some(CHOOSE_FRAGMENT) {
            training.notice = None;
        }
    }
}

fn focus_context(app: &App) -> (Option<u64>, Option<Action>) {
    let owner = app
        .practice
        .as_ref()
        .filter(|_| learning_visible(app))
        .map(|training| training.reviews.owner);
    (owner, accessibility::focused_workspace_action())
}

fn remember_focus_for(state: &mut State, owner: Option<u64>, semantic: Option<Action>) {
    if let Some(owner) = owner
        && let Some(Action::Learning(control)) = semantic.or(state.focus)
        && control != Control::Back
    {
        // Back owns real keyboard focus while selected, but leaving the view
        // must return to its last content control rather than to that exit.
        state.learning_focus = Some((owner, state.learning_tab, control));
    }
}

pub(super) fn remember_focus(app: &mut App) {
    let (owner, semantic) = focus_context(app);
    remember_focus_for(&mut app.workspace, owner, semantic);
}

fn change_focus_for(state: &mut State, next: Action, owner: Option<u64>, semantic: Option<Action>) {
    remember_focus_for(state, owner, semantic);
    state.focus = Some(next);
}

pub(crate) fn change_focus(app: &mut App, next: Action) {
    // UIA may send SetFocus on a navigation control before Invoke. Capture
    // the current content at that first boundary, before either focus owner
    // changes; Invoke can safely pass through the same transition again.
    let (owner, semantic) = focus_context(app);
    change_focus_for(&mut app.workspace, next, owner, semantic);
}

/// Restore the original take before calling this. Moving its Desk out of the
/// visible panel preserves local choices without blocking Studio navigation.
pub(super) fn suspend_selection(app: &mut App) -> bool {
    remember_fragment(app);
    app.practice.as_mut().is_none_or(|training| {
        training.desk.is_none() || training.suspend_learning(&app.book.project)
    })
}

pub(super) fn retire_replaced(app: &mut App) {
    if !app.workspace.learning
        && let Some(training) = &mut app.practice
        && training.notice == Some(CHOOSE_FRAGMENT)
    {
        training.notice = None;
    }
    if app.workspace.learning_fragment.is_some() && selected_fragment(app).is_none() {
        app.workspace.learning_fragment = None;
    }
    if app
        .workspace
        .learning_return
        .as_ref()
        .is_some_and(|s| !s.matches(app))
    {
        app.workspace.learning_return = None;
    }
    if app.workspace.learning_preview.as_ref().is_some_and(|p| {
        app.practice
            .as_ref()
            .is_none_or(|t| t.reviews.owner != p.owner || t.desk.is_none())
    }) {
        app.workspace.learning_preview = None;
    }
}

fn external_visit(app: &App) -> bool {
    app.workspace.learning_return.is_none()
        && app.practice.as_ref().is_some_and(|t| {
            t.is_saved_clip_active() || t.desk.as_ref().is_some_and(|d| d.backup.is_some())
        })
}

/// The original completed take owns the recommendation. A fragment retry or
/// saved review must return to that owner before it can replace its setup.
pub fn offer(app: &App) -> Option<crate::training::setup::Offer> {
    if !learning_visible(app)
        || !matches!(app.workspace.learning_tab, Tab::Exercises | Tab::Review)
        || app.workspace.learning_return.is_some()
        || app.saved_review_visit.is_some()
        || app.scrub_frame.is_some()
        || !assist_settings::available(app)
    {
        return None;
    }
    super::offer(app)
}

/// Only the explicit native Apply reaches this handoff. The new level opens
/// as a fresh setup; the following Start remains a separate user command.
pub(in crate::win) fn offer_prepared(hwnd: Handle, app: &mut App) {
    app.state = app.player.read().0;
    // Desk must see the new Ready state instead of the completed old take.
    // Publish it to the owner at the same boundary: the following refresh
    // sees equal states and cannot repair a still-Finished window caption.
    caption(hwnd, app);
    app.workspace.learning_tab = Tab::Exercises;
    app.workspace.assess_after_setup = false;
    app.workspace.learning_fragment = None;
    app.workspace.learning_focus = None;
    app.workspace.learning_preview = None;
    app.workspace.focus = Some(Action::Learning(Control::Start));
}

/// A legacy/saved exercise already has an owner. Resolve its existing Return
/// before R2 may capture a new visit; never nest a new owner around a clip.
pub(super) fn enter(hwnd: Handle, app: &mut App) -> bool {
    !external_visit(app) || restore(hwnd, app)
}

pub fn enabled(app: &App, control: Control) -> bool {
    if !learning_visible(app) {
        return false;
    }
    let busy = app.state.busy() || app.player.read().0.busy();
    let prepared = app.practice.as_ref().is_some_and(|t| t.desk.is_some());
    match control {
        Control::Tab(tab) => !busy || tab == app.workspace.learning_tab,
        Control::Quieter | Control::Louder => true,
        Control::Offer => offer(app).is_some(),
        Control::Pause => {
            !app.calibration.blocks_transport(1, app.player.read().0)
                && !source::blocks_transport(app, 1, app.player.read().0)
                && !sound::blocks_transport(app, 1, app.player.read().0)
                && matches!(
                    app.state,
                    Phase::Playing | Phase::Paused | Phase::CountIn | Phase::CountPaused
                )
        }
        Control::Stop => busy && app.state != Phase::Stopping,
        Control::Back => !busy,
        Control::ReturnReview => {
            !busy && review::has_parent(app) && app.practice.as_ref().is_some_and(|t| !t.active)
        }
        Control::Choose => !busy && app.practice.is_some(),
        Control::Start => {
            !busy
                && !app.calibration.busy()
                && !source::busy(app)
                && !sound::busy(app)
                && prepared
                && app.state != Phase::Error
                && !external_visit(app)
        }
        Control::Review(action) => {
            review::available(app)
                && review::desk(app)
                    .is_some_and(|(d, t)| d.review_enabled(&app.book.project, &t.session, action))
        }
        Control::ReviewSurface => review::available(app),
        Control::ReviewExercise | Control::Repeat | Control::RepeatTake => {
            review::available(app)
                && review::desk(app).is_some_and(|(d, t)| {
                    d.review_exercise(
                        &app.book.project,
                        &t.session,
                        match control {
                            Control::RepeatTake => crate::desk::review::Exercise::WholeTake,
                            Control::Repeat => crate::desk::review::Exercise::Problem,
                            _ => crate::desk::review::Exercise::Note,
                        },
                    )
                    .is_some()
                })
        }
        Control::Saved => {
            !busy
                && app
                    .practice
                    .as_ref()
                    .is_some_and(|t| t.review_enabled(reviews::SAVED))
        }
        Control::Save => {
            !busy
                && app
                    .practice
                    .as_ref()
                    .is_some_and(|t| t.review_enabled(reviews::SAVE))
        }
        Control::Export => !busy && app.practice.is_some(),
        Control::PreviousNote | Control::NextNote | Control::FlipNote => {
            !busy
                && app.workspace.learning_tab == Tab::Exercises
                && app.workspace.learning_return.is_none()
                && app.practice.as_ref().is_some_and(|t| {
                    !t.active
                        && !t.is_saved_clip_active()
                        && t.desk.as_ref().is_some_and(|d| {
                            d.page == Page::Setup
                                && d.backup.is_none()
                                && d.selected_note(&t.original).is_some()
                                && match control {
                                    Control::PreviousNote => d.cursor > 0,
                                    Control::NextNote => {
                                        d.cursor + 1 < d.indices(&t.original).len()
                                    }
                                    _ => true,
                                }
                        })
                })
        }
        _ => {
            !busy
                && prepared
                && app.workspace.learning_return.is_none()
                && app.practice.as_ref().is_some_and(|t| {
                    !t.is_saved_clip_active() && t.desk.as_ref().is_some_and(|d| d.backup.is_none())
                })
        }
    }
}

pub(super) fn prepare_selection(app: &mut App) {
    if app.state.busy() || app.player.read().0.busy() {
        return;
    }
    super::fragment::bind_prepared(app);
    let selected = selected_fragment(app);
    let Some(t) = &mut app.practice else { return };
    let resumed = t.resume_learning(&app.book.project);
    let created = t.desk.is_none();
    if t.desk.is_none() {
        t.desk = Some(Desk::new(
            &t.song,
            &t.session,
            app.state == Phase::Finished,
            app.player.rehearse,
        ));
    }
    if app.workspace.learning_tab == Tab::Exercises
        && let Some(d) = &mut t.desk
        && d.page == Page::Review
    {
        d.edit_selection(&t.session);
    }
    if let (Some(desk), Some(range)) = (&mut t.desk, selected)
        && (created || resumed && desk.page == Page::Setup && desk.range() != range)
        && let Err(reason) = desk.select_fragment(range)
    {
        t.notice = Some(reason);
    }
    if resumed {
        if let Some((owner, tab, control)) = app.workspace.learning_focus
            && owner == t.reviews.owner
            && tab == app.workspace.learning_tab
            && enabled(app, control)
        {
            app.workspace.focus = Some(Action::Learning(control));
        }
    } else if created {
        app.workspace.learning_focus = None;
    }
    update_preview(app);
}

/// The main Studio shortcut opens the actual range editor. A previously
/// chosen interval is handed off only to its exact source take; without one,
/// the visible controls invite a choice and no transport action is issued.
pub(super) fn fragment(hwnd: Handle, app: &mut App) {
    if !super::enabled(app, Action::Learn) || !restore(hwnd, app) {
        return;
    }
    let selected = super::fragment::selected(app);
    app.workspace.learning = true;
    app.workspace.learning_tab = Tab::Exercises;
    app.learning_page = false;
    app.workspace.drawer = false;
    // An unprepared Automatic source has no range editor yet. Focus its
    // explicit setup action, without creating Training or starting input.
    app.workspace.focus = Some(if app.practice.is_some() {
        Action::Learning(Control::Choose)
    } else {
        Action::Setup
    });
    app.focus = None;
    prepare_selection(app);
    if let Some(training) = &mut app.practice {
        if let (Some(desk), Some(range)) = (&mut training.desk, selected.clone()) {
            if (desk.page != Page::Setup || desk.range() != range)
                && let Err(reason) = desk.select_fragment(range)
            {
                training.notice = Some(reason);
            } else if training.notice == Some(CHOOSE_FRAGMENT) {
                training.notice = None;
            }
        } else if selected.is_none() {
            training.notice = Some(CHOOSE_FRAGMENT);
        }
    }
    update_preview(app);
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

/// Ordinary entry owners reject a legacy modal lesson. The R2 inline editor
/// is only a selection view: temporarily remove it, then restore to the exact
/// same training owner after the normal picker/keyboard/device action.
pub(super) fn uncovered(app: &mut App, action: impl FnOnce(&mut App)) {
    let selected = if learning_visible(app) {
        app.practice
            .as_mut()
            .and_then(|t| t.desk.take().map(|d| (t.reviews.owner, d)))
    } else {
        None
    };
    action(app);
    if let Some((owner, desk)) = selected
        && let Some(t) = &mut app.practice
        && t.reviews.owner == owner
        && t.desk.is_none()
    {
        t.desk = Some(desk);
    }
}

/// Start is explicit. A fresh player keeps the source run's cursor, phase,
/// sound and count-in intact; a failed preparation does not consume it.
pub(crate) fn start(hwnd: Handle, app: &mut App) {
    if !enabled(app, Control::Start) {
        return;
    }
    remember_fragment(app);
    recognition::stop_audition(hwnd);
    calibrate::snapshot(app);
    if app.workspace.learning_return.is_some() {
        if !lesson::start(app) {
            invalidate(hwnd);
            return;
        }
    } else {
        let t = app.practice.as_ref().expect("prepared learning take");
        if t.is_saved_clip_active() || app.saved_review_visit.is_some() {
            error(
                hwnd,
                app,
                "Вернитесь к сохранённому разбору перед новым упражнением.",
            );
            return;
        }
        let mut player = match Player::new(
            t.song.clone(),
            app.bank.clone(),
            app.ci,
            t.length,
            Some(t.session.assigned().to_vec()),
        ) {
            Ok(player) => player,
            Err(_) => {
                error(hwnd, app, "Не удалось подготовить упражнение.");
                return;
            }
        };
        player.set_sound(app.sound.applied, 1., 0, t.length);
        player.set_volume(app.player.volume());
        player.rehearse = app.player.rehearse;
        let mut chart = Chart::new(&t.song);
        let t = app.practice.as_mut().expect("prepared learning take");
        let duration = match t.start_clip(&mut chart, &mut player) {
            Ok(duration) => duration,
            Err(reason) => {
                t.notice = Some(reason);
                error(hwnd, app, reason);
                return;
            }
        };
        app.workspace.learning_return = Some(ReturnView {
            owner: t.reviews.owner,
            project: app.book.project.snapshot(),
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
        app.countdown = 0;
        app.state = Phase::Ready;
        app.cache = canvas::Cache::default();
        app.player.action(0);
    }
    app.workspace.learning_tab = Tab::Exercises;
    update_preview(app);
    app.workspace.focus = None;
    app.focus = None;
    refresh(hwnd, app);
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub(super) fn restore(hwnd: Handle, app: &mut App) -> bool {
    let Some(saved) = &app.workspace.learning_return else {
        if external_visit(app) {
            if app.state.busy() || app.player.read().0.busy() {
                error(hwnd, app, "Остановите упражнение перед возвратом.");
                return false;
            }
            if app
                .practice
                .as_ref()
                .is_some_and(|t| t.is_saved_clip_active())
            {
                // This owner restores the live Player, original Desk and
                // historical detail together. Do not clear any of them here.
                lesson::handle(hwnd, app, reviews::RETURN_REVIEW);
                app.workspace.learning = false;
                if let Some(t) = &mut app.practice {
                    t.reviews.status = if t.is_saved_clip_active() {
                        "Вернитесь к сохранённому разбору перед сменой упражнения."
                    } else {
                        "Вы вернулись к сохранённому разбору. Для нового упражнения выберите «К текущему упражнению»."
                    }.into();
                }
                return false;
            }
            lesson::handle(hwnd, app, 0x42);
            return !external_visit(app);
        }
        return true;
    };
    if !saved.matches(app) {
        app.workspace.learning_return = None;
        return true;
    }
    if app.state.busy() || app.player.read().0.busy() {
        error(hwnd, app, "Остановите упражнение перед возвратом.");
        return false;
    }
    let t = app.practice.as_mut().expect("owned learning take");
    if let Err(reason) = t.leave_clip(&mut app.chart, &mut app.player) {
        error(hwnd, app, reason);
        return false;
    }
    let saved = app
        .workspace
        .learning_return
        .take()
        .expect("owned learning visit");
    saved.player.set_volume(app.player.volume());
    app.player = saved.player;
    app.chart = saved.chart;
    app.overlay = saved.overlay;
    app.duration = saved.duration;
    app.frame = saved.frame;
    app.state = saved.state;
    app.countdown = saved.countdown;
    app.cache = canvas::Cache::default();
    update_preview(app);
    caption(hwnd, app);
    sync_layer(hwnd, app);
    true
}

pub fn activate(hwnd: Handle, app: &mut App, control: Control) {
    match control {
        Control::Tab(tab) => {
            app.workspace.learning_tab = tab;
            if tab == Tab::Exercises {
                prepare_selection(app);
            } else if tab == Tab::Review {
                review::prepare(app);
            }
        }
        Control::Choose => {
            if !restore(hwnd, app) {
                return;
            }
            app.workspace.learning_tab = Tab::Exercises;
            prepare_selection(app);
            remember_fragment(app);
        }
        Control::Start => start(hwnd, app),
        Control::Offer => {
            if let Err(reason) = assist_settings::open_offer(hwnd, app) {
                error(hwnd, app, reason);
            }
        }
        Control::Review(action) => review::navigate(app, action),
        Control::ReviewSurface => {}
        Control::ReturnReview => review::return_original(hwnd, app),
        Control::ReviewExercise | Control::Repeat | Control::RepeatTake => review::exercise(
            hwnd,
            app,
            match control {
                Control::RepeatTake => crate::desk::review::Exercise::WholeTake,
                Control::Repeat => crate::desk::review::Exercise::Problem,
                _ => crate::desk::review::Exercise::Note,
            },
        ),
        Control::Pause => super::super::action(hwnd, app, 1),
        Control::Stop => super::super::action(hwnd, app, 2),
        Control::Back => {
            if restore(hwnd, app) && suspend_selection(app) {
                if let Some(t) = &mut app.practice {
                    if t.notice == Some(CHOOSE_FRAGMENT) {
                        t.notice = None;
                    }
                }
                app.workspace.learning = false;
                app.workspace.focus = None;
            }
        }
        Control::Saved => {
            if !restore(hwnd, app) {
                return;
            }
            prepare_selection(app);
            app.workspace.learning = false;
            lesson::handle(hwnd, app, reviews::SAVED);
        }
        Control::Save => {
            if let Some(t) = &mut app.practice {
                t.save_review();
            }
        }
        Control::Export => {
            if let Some(t) = &mut app.practice {
                t.export_history();
            }
        }
        Control::PreviousNote | Control::NextNote => {
            if let Some(t) = &mut app.practice
                && let Some(d) = &mut t.desk
            {
                d.move_note(&t.original, control == Control::NextNote);
            }
        }
        Control::FlipNote => {
            if let Some(t) = &mut app.practice
                && let Some(d) = &mut t.desk
                && let Err(reason) = d.flip_selected_note(&t.song, &t.original)
            {
                t.notice = Some(reason);
            }
            update_preview(app);
        }
        Control::Quieter => app.player.set_volume(app.player.volume().saturating_sub(5)),
        Control::Louder => app
            .player
            .set_volume(app.player.volume().saturating_add(5).min(100)),
        _ => {
            let Some(d) = app.practice.as_mut().and_then(|t| t.desk.as_mut()) else {
                return;
            };
            d.error = None;
            d.ladder = Default::default();
            match control {
                Control::Hand => d.cycle_hand(),
                Control::Speed => {
                    if d.speed == 100 {
                        d.speed = 50;
                    } else {
                        d.change_speed(true);
                    }
                }
                Control::Target => d.cycle_target(),
                Control::Count => d.count = !d.count,
                Control::Earlier => d.adjust(-1, false),
                Control::Later => d.adjust(1, false),
                Control::Shorter => d.adjust(-1, true),
                Control::Longer => d.adjust(1, true),
                Control::Whole => {
                    d.first = 0;
                    d.span = d.grid.len() - 1;
                    d.cursor = 0;
                }
                _ => {}
            }
            if matches!(
                control,
                Control::Earlier
                    | Control::Later
                    | Control::Shorter
                    | Control::Longer
                    | Control::Whole
            ) {
                remember_fragment(app);
            }
            update_preview(app);
        }
    }
    invalidate(hwnd);
}

pub(super) fn transport_key(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    if msg != 0x100 || wp > 255 {
        return false;
    }
    let down = |key| unsafe { GetKeyState(key) < 0 };
    if down(16) || down(18) || down(91) || down(92) {
        return false;
    }
    let key = wp as u16 | if down(17) { crate::shortcuts::CTRL } else { 0 };
    let Some(index) = app
        .keys
        .0
        .iter()
        .position(|&bound| bound != 0 && bound == key)
    else {
        return false;
    };
    if lp & (1 << 30) == 0 {
        match index {
            0 => start(hwnd, app),
            1 | 2 => super::super::action(hwnd, app, index),
            _ => {}
        }
    }
    true
}

/// Only the focused note controls own Up/Down. Other exercise controls and an
/// active performance keep their existing keyboard and transport routing.
pub(super) fn note_key(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    if msg != 0x100
        || !matches!(wp, 0x26 | 0x28)
        || app.state.busy()
        || app.player.read().0.busy()
        || app.workspace.learning_tab != Tab::Exercises
        || !matches!(
            app.workspace.focus,
            Some(Action::Learning(
                Control::PreviousNote | Control::NextNote | Control::FlipNote
            ))
        )
        || unsafe { GetKeyState(16) < 0 || GetKeyState(17) < 0 || GetKeyState(18) < 0 }
    {
        return false;
    }
    let control = if wp == 0x26 {
        Control::PreviousNote
    } else {
        Control::NextNote
    };
    if lp & (1 << 30) == 0 && enabled(app, control) {
        accessibility::product_focus();
        activate(hwnd, app, control);
        app.workspace.focus = Some(Action::Learning(Control::FlipNote));
    }
    true
}

#[cfg(test)]
mod focus_tests;
