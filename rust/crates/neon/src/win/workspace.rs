//! Approved R2 navigation. Every entry delegates to an existing product owner;
//! opening a page or selecting a mode never starts playback.
use super::*;
pub(crate) mod clear;
pub(crate) mod export;
pub(crate) mod fragment;
pub(crate) mod learning;
pub(crate) mod parts;
pub(crate) mod performance;
pub use learning::{Control as LearningControl, Tab as LearningTab};
pub use pianino_neon::performance_mode::Mode;

#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Studio,
    Learning,
    MidiCatalog,
    NoteCatalog,
    Import,
    Recognition,
    Settings,
    Help,
}
impl Destination {
    pub const ALL: [Self; 8] = [
        Self::Studio,
        Self::Learning,
        Self::MidiCatalog,
        Self::NoteCatalog,
        Self::Import,
        Self::Recognition,
        Self::Settings,
        Self::Help,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Studio => "Студия",
            Self::Learning => "Обучение",
            Self::MidiCatalog => "Каталог MIDI",
            Self::NoteCatalog => "Каталог нот",
            Self::Import => "Импорт",
            Self::Recognition => "Аудио → MIDI",
            Self::Settings => "Настройки",
            Self::Help => "Помощь",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Learning => "learning",
            Self::MidiCatalog => "midi_catalog",
            Self::NoteCatalog => "note_catalog",
            Self::Import => "import",
            Self::Recognition => "recognition",
            Self::Settings => "settings",
            Self::Help => "help",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Navigate(Destination),
    Mode(Mode),
    Assess,
    Setup,
    Offer,
    Review,
    Learn,
    Fragment,
    ScorePart(crate::score_parts::Part),
    Input,
    Song,
    Keyboard,
    Game,
    Notes,
    Tracks,
    Adapt,
    Versions,
    Library,
    More,
    New,
    Clear,
    ClearConfirm(u64),
    ClearCancel(u64),
    Export,
    ExportControl(export::Control),
    Menu,
    Sound,
    Controls,
    Notifications,
    Learning(LearningControl),
}
impl Action {
    pub fn id(self, learning: bool) -> String {
        match self {
            Self::Export => "studio.export".into(),
            Self::ExportControl(control) => control.id(),
            Self::Learning(control) => control.id().into(),
            Self::Sound => "workspace.sound".into(),
            Self::Controls => "workspace.controls".into(),
            Self::Notifications => "workspace.notifications".into(),
            Self::Navigate(d) => format!("navigation.{}", d.id()),
            Self::Mode(m) => format!("studio.mode.{}", m.id()),
            Self::Assess => if learning {
                "learning.assess"
            } else {
                "studio.skill.assess"
            }
            .into(),
            Self::Setup => if learning {
                "learning.assist"
            } else {
                "studio.skill.setup"
            }
            .into(),
            Self::Offer => "studio.assist.next-level".into(),
            Self::Review => if learning {
                "learning.review"
            } else {
                "studio.skill.review"
            }
            .into(),
            Self::Learn => "studio.learn.fragment".into(),
            Self::Fragment => "studio.fragment.surface".into(),
            Self::ScorePart(part) => part.id().into(),
            Self::Input => "learning.input".into(),
            Self::Song => "learning.song".into(),
            Self::Keyboard => "learning.keyboard".into(),
            Self::Menu => "navigation.menu".into(),
            Self::More => "workspace.more".into(),
            Self::New => "studio.new".into(),
            Self::Clear => "studio.clear".into(),
            Self::ClearConfirm(_) => "studio.clear.confirm".into(),
            Self::ClearCancel(_) => "studio.clear.cancel".into(),
            Self::Game => "studio.performance".into(),
            Self::Notes => "studio.source".into(),
            Self::Tracks => "workspace.tracks".into(),
            Self::Adapt => "studio.game".into(),
            Self::Versions => "studio.versions".into(),
            Self::Library => "studio.music".into(),
        }
    }
}
#[derive(Default)]
pub struct State {
    clear_document: Option<Box<clear::Confirmation>>,
    clear_serial: u64,
    pub export: Option<export::Panel>,
    export_serial: u64,
    pub learning: bool,
    pub learning_tab: LearningTab,
    pub focus: Option<Action>,
    pub hover: Option<Action>,
    assess_after_setup: bool,
    pub prepare_only: bool,
    pub more: bool,
    pub drawer: bool,
    navigation_return: bool,
    game_assist_preparing: bool,
    accepted_game_assist: Option<std::sync::Arc<pianino_assist::majestic::Review>>,
    retained: Option<Retained>,
    learning_return: Option<learning::ReturnView>,
    learning_fragment: Option<crate::desk::FragmentSelection>,
    learning_focus: Option<(u64, LearningTab, learning::Control)>,
    pending_fragment: Option<crate::score_fragment::Pending>,
    fragment_gesture: Option<crate::score_fragment::Gesture>,
    score_parts: Option<crate::score_parts::Bound>,
    pub learning_preview: Option<learning::Preview>,
}

struct Retained {
    take: source::Take,
    project: pianino_midi::ProjectSnapshot,
    keyboard: keys::Mapping,
    tone: pianino_preview::Tone,
    bank: std::sync::Arc<Bank>,
}
impl Retained {
    fn matches(&self, app: &App) -> bool {
        self.project.matches(&app.book.project)
            && self.keyboard == app.keyboard
            && self.tone == app.sound.applied
            && std::sync::Arc::ptr_eq(&self.bank, &app.bank)
    }
}

/// Only an explicit Apply in the existing game review owner can publish this
/// proof. Keep it separate from the local player's selected source version.
pub(super) fn accepted_game_assist(
    app: &App,
) -> Option<&std::sync::Arc<pianino_assist::majestic::Review>> {
    app.workspace
        .accepted_game_assist
        .as_ref()
        .filter(|review| {
            review.matches_prepared_project(&app.book.project, &app.keyboard.preparation())
        })
}

pub fn mode(app: &App) -> Mode {
    if let Some(mode) = performance::selected(app) {
        mode
    } else if app.manual.is_some() {
        Mode::Manual
    } else if app.practice.is_some() {
        Mode::Semi
    } else {
        Mode::Automatic
    }
}
pub(crate) fn offer(app: &App) -> Option<crate::training::setup::Offer> {
    assist_settings::earned_offer(app)
}
pub fn primary(app: &App) -> bool {
    !clear::opened(app)
        && primary_without_lesson(app)
        && app.practice.as_ref().is_none_or(|t| t.panel().is_none())
}
fn primary_without_lesson(app: &App) -> bool {
    app.workspace.export.is_none()
        && !app.loading.active()
        && app.settings_page.is_none()
        && !app.import_page
        && app.catalog.is_none()
        && app.music.is_none()
        && app.data.is_none()
        && app.history.panel.is_none()
        && app.preferences.is_none()
        && app.appearance.panel.is_none()
        && app.piano_edit.is_none()
        && !app.game.open
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && !app.book.open
        && app.import.is_none()
        && !app.quick_music.more
        && app.quick_music.edit_kind().is_none()
        && !app.placement.editing()
}
pub fn learning_visible(app: &App) -> bool {
    app.workspace.learning
        && primary_without_lesson(app)
        && app.manual.is_none()
        && app.practice.as_ref().is_none_or(|t| !t.reviews.opened())
}

/// A Skill page may cover an idle R2 fragment selection without consuming
/// its Desk. Keep this exception separate from ordinary source readiness.
pub(super) fn assessment_inline_selection(app: &App) -> bool {
    app.workspace.learning
        && app.workspace.learning_return.is_none()
        && app.saved_review_visit.is_none()
        && (learning_visible(app) || app.calibration.step == calibrate::Step::Skill)
        && app.settings_page.is_none()
        && !app.import_page
        && app.catalog.is_none()
        && app.music.is_none()
        && app.data.is_none()
        && app.history.panel.is_none()
        && app.preferences.is_none()
        && app.appearance.panel.is_none()
        && app.piano_edit.is_none()
        && app.import.is_none()
        && !app.quick_music.more
        && app.quick_music.edit_kind().is_none()
        && app.practice.as_ref().is_some_and(|training| {
            !training.active
                && !training.is_saved_clip_active()
                && !training.reviews.opened()
                && !training.history_busy()
                && training.desk.as_ref().is_some_and(|desk| {
                    desk.page == crate::desk::Page::Setup && desk.backup.is_none()
                })
        })
}

pub fn selected(app: &App) -> Destination {
    if app.catalog.is_some() {
        if app
            .catalog
            .as_ref()
            .is_some_and(|p| p.format == crate::catalog::Format::TextNotes)
        {
            Destination::NoteCatalog
        } else {
            Destination::MidiCatalog
        }
    } else if app.import.is_some() || app.import_page {
        Destination::Import
    } else if app.settings_page.is_some()
        || app.preferences.is_some()
        || app.appearance.panel.is_some()
        || app.data.is_some()
    {
        Destination::Settings
    } else if app.workspace.learning
        || app.calibration.active()
        || app.midi.step != 0
        || app.practice.as_ref().is_some_and(|t| t.panel().is_some())
    {
        Destination::Learning
    } else {
        Destination::Studio
    }
}
pub fn enabled(app: &App, a: Action) -> bool {
    if clear::opened(app) {
        return clear::enabled(app, a);
    }
    if app.workspace.export.is_some() {
        return matches!(a, Action::ExportControl(control) if export::enabled(app, control));
    }
    if app.loading.active() {
        return false;
    }
    if fragment::captured(app) {
        return false;
    }
    if matches!(a, Action::Menu | Action::Navigate(_))
        && app
            .piano_edit
            .as_ref()
            .is_some_and(|panel| panel.captured())
    {
        // Keep the roll's pointer owner until release/capture loss. Opening a
        // drawer over that gesture would hide the owner before its final Up.
        return false;
    }
    match a {
        Action::Export => {
            !app.book.is_home()
                && source::external_available(app)
                && primary(app)
                && !app.state.busy()
                && !app.player.read().0.busy()
                && app.manual.is_none()
                && app.pressed.is_none()
        }
        Action::ExportControl(_) => false,
        Action::Fragment => fragment::available(app),
        Action::ScorePart(_) => parts::available(app),
        Action::Learning(control) => learning::enabled(app, control),
        Action::Notifications => true,
        Action::Sound | Action::Controls => {
            !app.state.busy()
                && !app.player.read().0.busy()
                && app.manual.is_none()
                && app.pressed.is_none()
                && (primary(app) || learning_visible(app))
        }
        Action::Navigate(Destination::Studio) => !app.placement.editing(),
        Action::Navigate(_) => {
            !app.state.busy() && !app.player.read().0.busy() && !app.placement.editing()
        }
        Action::Menu => !app.placement.editing(),
        Action::More => !app.state.busy() && primary(app),
        Action::New => {
            source::available(app) && primary(app) && app.practice.is_none() && app.manual.is_none()
        }
        Action::Clear => primary(app) && clear::available(app),
        Action::ClearConfirm(_) | Action::ClearCancel(_) => false,
        Action::Song => !app.state.busy(),
        Action::Input => !app.state.busy() && (primary(app) || learning_visible(app)),
        Action::Keyboard => !app.state.busy() && (primary(app) || learning_visible(app)),
        Action::Assess => {
            !app.state.busy()
                && (primary(app) || learning_visible(app))
                && calibrate::exercise::available(app)
        }
        Action::Setup => assist_settings::available(app),
        Action::Offer => primary(app) && assist_settings::available(app) && offer(app).is_some(),
        Action::Review => {
            !app.state.busy() && app.practice.is_some() && (primary(app) || learning_visible(app))
        }
        Action::Learn => {
            !app.book.is_home()
                && !app.state.busy()
                && !app.player.read().0.busy()
                && app.manual.is_none()
                && app.pending.is_none()
                && app.pressed.is_none()
                && app.game.active.is_none()
                && (primary(app) || learning_visible(app))
                && (app.practice.is_some()
                    || mode(app) == Mode::Automatic && assist_settings::available(app))
        }
        Action::Mode(m) => {
            !app.book.is_home()
                && !app.state.busy()
                && primary(app)
                && (m == mode(app) || !app.book.dirty())
                && app.game.active.is_none()
        }
        Action::Game => {
            game::assist::available(app)
                || game::setup_available(app)
                || app.practice.is_some() && assist_settings::available(app)
        }
        Action::Adapt => game::entry_available(app),
        Action::Notes | Action::Tracks | Action::Versions => {
            source::available(app) && primary(app) && app.practice.is_none() && app.manual.is_none()
        }
        Action::Library => !app.state.busy() && primary(app) && app.manual.is_none(),
    }
}
fn error(hwnd: Handle, app: &mut App, reason: impl Into<String>) {
    app.hud_error = Some(reason.into());
    invalidate(hwnd);
}
fn clear_overlay(hwnd: Handle, app: &mut App) -> bool {
    if navigation::hub_visible(app) {
        app.settings_page = None;
        app.import_page = false;
    }
    if primary(app) {
        return true;
    }
    app.workspace.focus = None;
    // A saved detail's Escape goes back to its list. Use the existing
    // "current exercise" owner before dismissing that exercise's desk.
    // This also cancels pending reads without changing the retained take.
    let current = crate::training::reviews::CURRENT;
    if app.practice.as_ref().is_some_and(|t| t.reviews.opened()) && lesson::enabled(app, current) {
        lesson::handle(hwnd, app, current);
    }
    // Reuse the current page's Escape/Cancel path, including its dirty guards.
    if !primary(app) {
        let _ = super::route(hwnd, 0x100, 27, 0, app);
        if navigation::hub_visible(app) {
            app.settings_page = None;
            app.import_page = false;
        }
    }
    if !primary(app) {
        error(
            hwnd,
            app,
            "Завершите текущую операцию или вернитесь кнопкой «Назад».",
        );
        false
    } else {
        true
    }
}
fn configure(hwnd: Handle, app: &mut App) {
    app.workspace.prepare_only = true;
    match assist_settings::open(hwnd, app) {
        Ok(()) => {}
        Err(e) => {
            app.workspace.prepare_only = false;
            app.workspace.assess_after_setup = false;
            error(hwnd, app, e);
        }
    }
}
pub fn prepared(hwnd: Handle, app: &mut App) {
    app.workspace.prepare_only = false;
    if app.workspace.assess_after_setup {
        app.workspace.assess_after_setup = false;
        app.workspace.learning = false;
        calibrate::exercise::open(hwnd, app);
    } else if app.workspace.learning {
        learning::prepare_selection(app);
    }
}
fn select_mode(hwnd: Handle, app: &mut App, next: Mode) {
    if next == mode(app) {
        return;
    }
    if next == Mode::Manual {
        if let Err(reason) = manual::enter_local(hwnd, app) {
            error(hwnd, app, reason);
        }
        return;
    }
    if next == Mode::Semi {
        if manual::returns_to_semi(app) {
            manual::leave(hwnd, app);
            return;
        }
        if app
            .workspace
            .retained
            .as_ref()
            .is_some_and(|retained| retained.matches(app))
        {
            let retained = app
                .workspace
                .retained
                .take()
                .expect("compatible retained take");
            if app.manual.is_some() {
                manual::leave(hwnd, app);
            }
            retained.take.activate(app);
            refresh_view(hwnd, app, true);
            return;
        }
        configure(hwnd, app);
        return;
    }
    if app.manual.is_some() {
        manual::leave(hwnd, app);
    }
    if app.practice.is_some() {
        match source::Take::leave_assist(app) {
            Ok(take) => {
                let old = take.exchange(app);
                app.workspace.retained = Some(Retained {
                    take: old,
                    project: app.book.project.snapshot(),
                    keyboard: app.keyboard,
                    tone: app.sound.applied,
                    bank: app.bank.clone(),
                });
                refresh_view(hwnd, app, true);
            }
            Err(reason) => error(hwnd, app, reason),
        }
    }
    app.workspace.learning = false;
}
pub(super) fn leave_for_navigation(hwnd: Handle, app: &mut App) -> bool {
    if app.state.busy() || app.player.read().0.busy() || app.book.dirty() {
        error(
            hwnd,
            app,
            "Остановите исполнение и сохраните правки перед сменой композиции.",
        );
        return false;
    }
    if app.manual.is_some() {
        manual::leave(hwnd, app);
    }
    if app.practice.is_some() {
        select_mode(hwnd, app, Mode::Automatic);
        if app.practice.is_some() {
            return false;
        }
        app.workspace.navigation_return = true;
    }
    true
}
fn return_from_navigation(hwnd: Handle, app: &mut App) {
    if !std::mem::take(&mut app.workspace.navigation_return) {
        return;
    }
    // Direct navigation can also cancel the review. Do not carry its intent
    // into a later unrelated library/catalog visit.
    app.workspace.game_assist_preparing = false;
    if app
        .workspace
        .retained
        .as_ref()
        .is_some_and(|retained| retained.matches(app))
    {
        let retained = app
            .workspace
            .retained
            .take()
            .expect("compatible navigation return");
        retained.take.activate(app);
        refresh_view(hwnd, app, true);
    }
}
pub fn activate(hwnd: Handle, app: &mut App, a: Action) {
    if !enabled(app, a) {
        error(
            hwnd,
            app,
            "Остановите исполнение и завершите текущую операцию.",
        );
        return;
    }
    learning::change_focus(app, a);
    app.hud_error = None;
    if a != Action::More {
        app.workspace.more = false;
    }
    match a {
        Action::Export => export::open(app),
        Action::ExportControl(control) => export::activate(hwnd, app, control),
        Action::Fragment => app.focus = None,
        Action::ScorePart(part) => parts::toggle(app, part),
        Action::Learning(control) => learning::activate(hwnd, app, control),
        Action::Notifications => notice_bridge::open(hwnd, app, false),
        Action::Sound | Action::Controls => {
            app.workspace.drawer = false;
            if !learning::restore(hwnd, app) {
                return;
            }
            learning::uncovered(app, |app| {
                if a == Action::Sound {
                    sound::open(hwnd, app);
                } else {
                    shortcuts::editor(hwnd, app);
                }
            });
        }
        Action::Menu => app.workspace.drawer = !app.workspace.drawer,
        Action::More => app.workspace.more = !app.workspace.more,
        Action::New => document::create(hwnd, app),
        Action::Clear => clear::open(hwnd, app),
        Action::ClearConfirm(serial) => clear::confirm(hwnd, app, serial),
        Action::ClearCancel(serial) => clear::cancel(hwnd, app, serial),
        Action::Navigate(d) => {
            app.workspace.drawer = false;
            if d == Destination::Learning && !learning::enter(hwnd, app) {
                return;
            }
            if d != Destination::Learning && !learning::restore(hwnd, app) {
                return;
            }
            if d != Destination::Learning
                && learning_visible(app)
                && !learning::suspend_selection(app)
            {
                return;
            }
            if !matches!(
                d,
                Destination::Studio | Destination::Recognition | Destination::Help
            ) && app.manual.is_some()
            {
                manual::leave(hwnd, app);
            }
            if !learning_visible(app) && !clear_overlay(hwnd, app) {
                return;
            }
            if matches!(d, Destination::Studio | Destination::Learning) {
                return_from_navigation(hwnd, app);
            } else if matches!(d, Destination::MidiCatalog | Destination::NoteCatalog)
                && !leave_for_navigation(hwnd, app)
            {
                return;
            }
            app.workspace.learning = d == Destination::Learning;
            if d == Destination::Learning {
                learning::prepare_selection(app);
            }
            match d {
                Destination::Studio | Destination::Learning => {}
                Destination::MidiCatalog | Destination::NoteCatalog => {
                    catalog::open(hwnd, app);
                    if d == Destination::MidiCatalog {
                        if let Some(p) = &mut app.catalog {
                            p.format = crate::catalog::Format::Midi;
                        }
                    }
                    if d == Destination::NoteCatalog {
                        if let Some(p) = &mut app.catalog {
                            p.format = crate::catalog::Format::TextNotes;
                        }
                    }
                }
                Destination::Import => app.import_page = true,
                Destination::Recognition => recognition::open(hwnd, app),
                Destination::Settings => {
                    app.settings_page = Some(pianino_neon::studio_navigation::SettingsPage::General)
                }
                Destination::Help => {
                    if let Err(e) = help::open(
                        hwnd,
                        app.ci,
                        app.keys,
                        app.appearance.applied.text_scale.percent(),
                        false,
                    ) {
                        error(hwnd, app, e);
                    }
                }
            }
            shortcuts::navigation::depart(app);
        }
        Action::Mode(m) => {
            app.workspace.navigation_return = false;
            select_mode(hwnd, app, m)
        }
        Action::Assess => {
            if !learning::restore(hwnd, app) {
                return;
            }
            calibrate::exercise::open(hwnd, app);
        }
        Action::Setup => {
            if !learning::restore(hwnd, app) {
                return;
            }
            configure(hwnd, app)
        }
        Action::Offer => {
            if let Err(reason) = assist_settings::open_offer(hwnd, app) {
                error(hwnd, app, reason);
            }
        }
        Action::Learn => learning::fragment(hwnd, app),
        Action::Review => {
            if learning_visible(app) {
                app.workspace.learning_tab = LearningTab::Review;
                learning::review::prepare(app);
                invalidate(hwnd);
                return;
            }
            app.workspace.learning = false;
            lesson::handle(hwnd, app, 0x42);
        }
        Action::Input => {
            if !learning::restore(hwnd, app) {
                return;
            }
            learning::uncovered(app, |app| rehearsal::open(hwnd, app))
        }
        Action::Song => {
            if !learning::restore(hwnd, app) {
                return;
            }
            learning::uncovered(app, |app| document::request(hwnd, app, None))
        }
        Action::Keyboard => {
            if !learning::restore(hwnd, app) {
                return;
            }
            learning::uncovered(app, |app| switch_keyboard(hwnd, app))
        }
        Action::Game => {
            if app.practice.is_some() {
                if game::assist::available(app) {
                    if let Err(reason) = game::assist::open(hwnd, app) {
                        error(hwnd, app, reason);
                    }
                } else if leave_for_navigation(hwnd, app) {
                    // The checked adaptation must be accepted in its actual
                    // review UI before an input worker can capture it.
                    game::open(hwnd, app);
                    app.workspace.game_assist_preparing = app.game.open;
                    if !app.game.open {
                        return_from_navigation(hwnd, app);
                    }
                }
            } else {
                game::open_setup(hwnd, app)
            }
        }
        Action::Adapt => game::open(hwnd, app),
        Action::Notes => source::handle(hwnd, app, 0x45),
        Action::Tracks => {
            source::handle(hwnd, app, 0x45);
            source::handle(hwnd, app, crate::notes::tracks::OPEN);
        }
        Action::Versions => versions::open(hwnd, app),
        Action::Library => {
            if leave_for_navigation(hwnd, app) {
                music::open(hwnd, app)
            }
        }
    }
    if !primary(app)
        && !learning_visible(app)
        && !clear::opened(app)
        && app.workspace.export.is_none()
    {
        app.workspace.focus = None;
    }
    invalidate(hwnd);
}
pub fn route(
    hwnd: Handle,
    app: &mut App,
    l: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if clear::route(hwnd, app, l, msg, wp, lp) {
        return true;
    }
    if export::route(hwnd, app, l, msg, wp, lp) {
        return true;
    }
    fragment::retire_replaced(app);
    parts::retire_replaced(app);
    learning::retire_replaced(app);
    if learning_visible(app) && app.workspace.learning_preview.is_none() {
        learning::prepare_selection(app);
    }
    if app.workspace.navigation_return && primary(app) {
        let game_preparation = std::mem::take(&mut app.workspace.game_assist_preparing);
        let accepted = if game_preparation {
            app.game.active.take().filter(|review| {
                review.matches_prepared_project(&app.book.project, &app.keyboard.preparation())
            })
        } else {
            None
        };
        // Restore the exact local Take before capture; its owner identity,
        // score and history must be the baseline for the separate game job.
        return_from_navigation(hwnd, app);
        if let Some(review) = accepted {
            if app.practice.is_none() {
                error(
                    hwnd,
                    app,
                    "Источник или настройки изменились. Подготовьте игровой Assist снова.",
                );
                return true;
            }
            app.workspace.accepted_game_assist = Some(review);
            if let Err(reason) = game::assist::open(hwnd, app) {
                error(hwnd, app, reason);
            } else {
                return true;
            }
        }
    }
    if !assist_settings::opened() {
        app.workspace.assess_after_setup = false;
        app.workspace.prepare_only = false;
    }
    if !l.compact_navigation() {
        // A wide rail replaces the temporary compact drawer. Shrinking
        // later must not reopen an earlier overlay behind the user's back.
        app.workspace.drawer = false;
    }
    if fragment::route(hwnd, app, l, msg, wp, lp) {
        return true;
    }
    if app.workspace.focus.is_some() || app.workspace.hover.is_some() {
        let visible = l.workspace_actions(app);
        app.workspace.focus = app
            .workspace
            .focus
            .filter(|focused| visible.iter().any(|(action, _, _)| action == focused));
        app.workspace.hover = app
            .workspace
            .hover
            .filter(|hovered| visible.iter().any(|(action, _, _)| action == hovered));
    }
    let drawer = l.workspace_drawer_open(app);
    if drawer && shortcuts::modal_stop(hwnd, app, msg, wp, lp) {
        return true;
    }
    if (drawer || learning_visible(app)) && msg == 0x104 && wp == 0x73 && lp & (1 << 29) != 0 {
        // Keep Alt+F4 on the normal owner-close path, including its dirty
        // project and running-operation guards, on both R2 section owners.
        if lp & (1 << 30) == 0 {
            unsafe { PostMessageW(hwnd, 0x10, 0, 0) };
        }
        return true;
    }
    if !drawer && learning_visible(app) && learning::note_key(hwnd, app, msg, wp, lp) {
        return true;
    }
    if !drawer
        && learning_visible(app)
        && (learning::review::key(hwnd, app, msg, wp, lp)
            || learning::review::pointer(hwnd, app, l, msg, lp))
    {
        return true;
    }
    if !drawer && learning_visible(app) && learning::transport_key(hwnd, app, msg, wp, lp) {
        return true;
    }
    if learning_visible(app) && matches!(msg, 0x20a | 0x20e) {
        return true;
    }
    if matches!(msg, 0x200..=0x202) {
        let hit = l.workspace_hit(app, lp as i16 as i32, (lp >> 16) as i16 as i32);
        if hit.is_some() || app.workspace.hover.is_some() {
            app.workspace.hover = hit;
            invalidate(hwnd);
        }
        if let Some(a) = hit {
            if msg == 0x201 {
                accessibility::product_focus();
                activate(hwnd, app, a);
            }
            return true;
        }
        if msg == 0x201 {
            if drawer {
                app.workspace.drawer = false;
                app.workspace.focus = None;
                app.workspace.hover = None;
                accessibility::product_focus();
                invalidate(hwnd);
                return true;
            }
            app.workspace.more = false;
            app.workspace.focus = None;
        }
        if !l.legacy_workspace() && l.logical_point(0, (lp >> 16) as i16 as i32).1 < 64 {
            // The shared R2 header owns empty space as well as its buttons.
            // Former mapping/calibration/library hit targets are not visible.
            return true;
        }
        if learning_visible(app) {
            // The visible learning surface owns its entire content rectangle.
            // Never activate a hidden Studio or legacy lesson pointer target.
            return true;
        }
    }
    if msg == 0x100
        && wp == 9
        && lp & (1 << 30) == 0
        && (primary(app) || drawer)
        && app.workspace.focus.is_none()
    {
        let back = unsafe { GetKeyState(16) < 0 };
        if app.focus.is_none() || back && app.focus == Some(0) {
            let items = l
                .workspace_actions(app)
                .into_iter()
                .map(|v| v.0)
                .filter(|&a| enabled(app, a))
                .collect::<Vec<_>>();
            app.workspace.focus = if back {
                items.last().copied()
            } else {
                items.first().copied()
            };
            if app.workspace.focus.is_some() {
                app.focus = None;
                invalidate(hwnd);
                return true;
            }
        }
    }
    let keyboard = pianino_neon::studio_navigation::WorkspaceKeys {
        drawer,
        learning: learning_visible(app),
        focused: app.workspace.focus.is_some(),
        hub: navigation::hub_visible(app),
        manual: app.manual.is_some(),
    };
    if msg == 0x100 && lp & (1 << 30) == 0 && keyboard.navigation(wp) {
        if wp == 27 {
            if drawer {
                app.workspace.drawer = false;
            } else {
                if app.state.busy() || app.player.read().0.busy() {
                    super::action(hwnd, app, 2);
                    return true;
                }
                learning::remember_focus(app);
                if !learning::restore(hwnd, app) {
                    return true;
                }
                if learning_visible(app) && !learning::suspend_selection(app) {
                    return true;
                }
                app.workspace.learning = false;
            }
            app.workspace.more = false;
            app.workspace.focus = None;
            invalidate(hwnd);
            return true;
        }
        if wp == 9 {
            learning::remember_focus(app);
            let list = l
                .workspace_actions(app)
                .into_iter()
                .map(|v| v.0)
                .filter(|&a| enabled(app, a))
                .collect::<Vec<_>>();
            let back = unsafe { GetKeyState(16) < 0 };
            let at = app
                .workspace
                .focus
                .and_then(|a| list.iter().position(|x| *x == a));
            if !list.is_empty() {
                if !learning_visible(app)
                    && !drawer
                    && at.is_some_and(|i| !back && i + 1 == list.len())
                {
                    app.workspace.focus = None;
                    app.focus = Some(0);
                    invalidate(hwnd);
                    return true;
                }
                let next = at.map_or(if back { list.len() - 1 } else { 0 }, |i| {
                    (i + if back { list.len() - 1 } else { 1 }) % list.len()
                });
                app.workspace.focus = Some(list[next]);
                invalidate(hwnd);
            }
            return true;
        }
        if matches!(wp, 13 | 32) {
            if let Some(a) = app.workspace.focus {
                activate(hwnd, app, a);
                return true;
            }
        }
    }
    keyboard.blocks_content(msg)
}
