//! Build a replacement completely before publishing it. An existing Assist
//! score remains attached to the played version until the next full start.
use super::*;
use crate::notes::{archive as archive_view, selection as sel, tracks as t};
use pianino_midi::{Project, project_file};
use pianino_preview::RATE;
use std::sync::Arc;
mod audition;
mod lifecycle;
use audition::range as batch_range;
pub(crate) use lifecycle::State as AuditionState;

#[cfg(test)]
mod preparation_tests;

pub(super) struct Take {
    player: Player,
    state: Box<PreparedState>,
}

// The same allocation moves from the document reader to the stopped player.
// In particular, finishing a replacement never moves Training through the
// nested window-message, library and document-publication stack frames.
struct PreparedState {
    practice: Option<Training>,
    chart: Chart,
    duration: u64,
}

/// Pure document preparation may run on a reader thread. Missing instrument
/// banks prevent local audition, not source editing. No endpoint is opened.
pub(super) struct PreparedDocument {
    song: pianino_midi::Song,
    state: Box<PreparedState>,
    bank: Arc<Bank>,
    tone: pianino_preview::Tone,
    training_layout: Option<keys::Mapping>,
    history_digest: Option<[u8; 32]>,
}

// A document crosses the reader, completion callback, library admission and
// player exchange by value. These transfer owners must not carry a full
// Training on each native stack frame, even when no Assist is selected.
const _: () = {
    assert!(
        size_of::<PreparedDocument>() <= 4 * 1024,
        "prepared document exceeds its native transfer storage budget"
    );
    assert!(
        size_of::<Take>() <= 4 * 1024,
        "replacement take exceeds its native transfer storage budget"
    );
};

/// Startup options are data only. Training assignment can be prepared with
/// the decoded score; its journal and player remain owned by the UI thread.
pub(super) use crate::training::setup::Options as StartupTraining;

/// The old stopped take remains the owner until a library reader publishes
/// a fully prepared replacement. View-only journal progress does not alter
/// this identity; a changed mode, profile, layout or owner always does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AssistStamp {
    owner: u64,
    layout: keys::Mapping,
    keyboard: keys::Mapping,
    choice: crate::training::setup::Choice,
    skill: Option<Vec<u8>>,
    hints: bool,
    normal_controls: bool,
}
impl AssistStamp {
    pub(super) fn capture(training: &Training, keyboard: keys::Mapping) -> Self {
        Self {
            owner: training.reviews.owner,
            layout: training.layout,
            keyboard,
            choice: crate::training::setup::Choice::current(training),
            skill: training.skill.as_ref().map(|skill| skill.identity_bytes()),
            hints: training.hints,
            normal_controls: training.normal_controls,
        }
    }
}
pub(super) fn assist_options(training: &Training, keyboard: keys::Mapping) -> StartupTraining {
    let choice = crate::training::setup::Choice::current(training);
    StartupTraining {
        level: choice.name().into(),
        speed: choice.speed,
        hints: training.hints,
        fixed: choice.fixed,
        keyboard,
        skill: training.skill.clone(),
    }
}
impl PreparedDocument {
    pub(super) fn assist_counts(&self) -> Option<(usize, usize)> {
        let assigned = self.state.practice.as_ref()?.session.assigned();
        let human = assigned.iter().filter(|&&human| human).count();
        Some((human, assigned.len() - human))
    }

    pub(super) fn new(
        project: &Project,
        bank: Arc<Bank>,
        tone: pianino_preview::Tone,
    ) -> Result<Self, &'static str> {
        Self::with_training(project, bank, tone, None)
    }

    pub(super) fn with_training(
        project: &Project,
        bank: Arc<Bank>,
        tone: pianino_preview::Tone,
        training: Option<StartupTraining>,
    ) -> Result<Self, &'static str> {
        let song = if training.is_some() {
            game::piano(project.song())
        } else {
            std::borrow::Cow::Borrowed(project.song())
        };
        let duration = pianino_preview::document_timing(&song, &bank, tone)
            .map_err(|_| "Проверьте диапазон, длительность и число звучащих нот")?
            .frames;
        let chart = Chart::new(&song);
        let training_layout = training.as_ref().map(|options| options.keyboard);
        let practice = training
            .map(|options| options.prepare(&song, &chart, duration, project))
            .transpose()?;
        let history_digest = practice
            .as_ref()
            .map(|_| project_file::sha256(project.bytes()));
        Ok(Self {
            song: song.into_owned(),
            state: Box::new(PreparedState {
                practice,
                chart,
                duration,
            }),
            bank,
            tone,
            training_layout,
            history_digest,
        })
    }

    pub(super) fn finish(self, app: &App) -> Result<Take, &'static str> {
        self.finish_for(app, None, false)
    }

    pub(super) fn finish_startup(self, app: &App, title: &str) -> Result<Take, &'static str> {
        self.finish_for(app, Some(title), false)
    }

    /// An explicit Assist setup or library request may replace an idle
    /// training. Its owner and project are checked before publication.
    pub(super) fn finish_assist(self, app: &App, title: &str) -> Result<Take, &'static str> {
        if self.state.practice.is_none() || app.player.read().0.busy() {
            return Err("Остановите исполнение перед изменением сложности.");
        }
        let timing = app
            .calibration
            .saved
            .as_ref()
            .map_or((0, 0), |saved| (saved.offset_us(), saved.identity()));
        self.finish_checked(app, Some(title), Some(timing))
    }

    pub(super) fn finish_library(self, app: &App, title: &str) -> Result<Take, &'static str> {
        if let Some(training) = &app.practice {
            let mut take = self.finish_assist(app, title)?;
            if training.normal_controls {
                take.ordinary_assist();
            }
            Ok(take)
        } else {
            self.finish(app)
        }
    }

    fn finish_for(
        self,
        app: &App,
        title: Option<&str>,
        leave_assist: bool,
    ) -> Result<Take, &'static str> {
        if (app.practice.is_some() != leave_assist)
            || (leave_assist && self.state.practice.is_some())
        {
            return Err("Настройки студии изменились. Откройте композицию ещё раз.");
        }
        self.finish_checked(app, title, None)
    }

    fn finish_checked(
        self,
        app: &App,
        title: Option<&str>,
        selected_timing: Option<(i64, u64)>,
    ) -> Result<Take, &'static str> {
        if app.sound.applied != self.tone
            || !Arc::ptr_eq(&app.bank, &self.bank)
            || self
                .training_layout
                .is_some_and(|layout| layout != app.keyboard)
            || self.state.practice.is_some() && title.is_none()
        {
            return Err("Настройки студии изменились. Откройте композицию ещё раз.");
        }
        self.finish_player(app.ci, title, selected_timing)
    }

    // Called only after the current document/layout/output checks above.
    // The payload stays in its original allocation through player creation.
    fn finish_player(
        mut self,
        ci: bool,
        title: Option<&str>,
        selected_timing: Option<(i64, u64)>,
    ) -> Result<Take, &'static str> {
        let state = self.state.as_mut();
        let mask = state
            .practice
            .as_ref()
            .map(|p| p.session.assigned().to_vec());
        let mut player = Player::new(self.song, self.bank, ci, state.duration, mask)
            .map_err(|_| "Не удалось открыть проигрыватель")?;
        player.set_sound(self.tone, 1., 0, state.duration);
        state.duration = match &mut state.practice {
            Some(practice) => {
                // history_waker captures GetCurrentThreadId. Attaching the
                // journal in the reader would notify a thread without a pump.
                practice.attach_history_digest(
                    title.ok_or("Нет названия тренировки")?,
                    ci,
                    self.history_digest.ok_or("Нет исходника тренировки")?,
                );
                match selected_timing {
                    Some(timing) => practice.apply_start(&mut state.chart, &mut player, timing)?,
                    None => practice.apply(&mut state.chart, &mut player)?,
                }
            }
            None => state.duration,
        };
        Ok(Take {
            player,
            state: self.state,
        })
    }
}
impl Take {
    pub(super) fn ordinary_assist(&mut self) {
        if let Some(training) = &mut self.state.practice {
            training.normal_controls = true;
        }
    }
    pub(super) fn cue(&mut self, frame: u64) -> Result<(), &'static str> {
        self.player.cue(frame)
    }

    pub(super) fn restore_cursor(&mut self, frame: u64) -> Result<(), &'static str> {
        self.player.restore_cursor(frame)
    }

    pub(super) fn retone(&mut self, tone: pianino_preview::Tone, frames: u64) {
        self.player.set_sound(tone, 1., 0, frames);
        if let Some(t) = &mut self.state.practice {
            t.length = frames;
            self.state.duration = pianino_preview::scaled_frame(frames, t.session.speed());
        } else {
            self.state.duration = frames;
        }
    }
    pub(super) fn prepare(app: &App, project: &Project) -> Result<Self, &'static str> {
        let song = if app.practice.is_none() && !app.sound.play_version {
            project.original()
        } else {
            project.song()
        };
        if let Some(target) = app.player.midi_output().cloned() {
            if app.player.read().0.busy() || app.practice.is_some() {
                return Err("Остановите MIDI-выход перед изменением партии");
            }
            let plan = pianino_output::midi_output::plan::Plan::prepare(
                song, target.source_port, target.channels, 100,
            ).map_err(|_| "Новая партия недоступна на выбранном порту и каналах MIDI. Выберите другой выход перед изменением.")?;
            let duration = u64::try_from(
                (u128::from(plan.duration_us()) * u128::from(RATE)).div_ceil(1_000_000),
            )
            .ok()
            .filter(|&frames| frames <= u64::MAX >> 8)
            .ok_or("Слишком длинная шкала MIDI-выхода")?
            .max(1);
            let mut player = Player::new(song.clone(), app.bank.clone(), app.ci, duration, None)
                .map_err(|_| "Не удалось открыть проигрыватель")?;
            player.set_sound(app.sound.applied, 1., 0, duration);
            player.set_midi_output(Some(target))?;
            let cue = app.player.read().1;
            if cue < duration {
                player.cue(cue)?;
            }
            return Ok(Self {
                player,
                state: Box::new(PreparedState {
                    practice: None,
                    chart: Chart::new(song),
                    duration,
                }),
            });
        }
        Self::from_song(app, song, project)
    }
    /// A newly installed sound panel starts on the edited version.
    /// Never carry the previous document's A/B selection across the switch.
    pub(super) fn for_document(app: &App, project: &Project) -> Result<Self, &'static str> {
        if app.practice.is_some() {
            Self::from_song(app, project.song(), project)
        } else {
            PreparedDocument::new(project, Arc::clone(&app.bank), app.sound.applied)?.finish(app)
        }
    }
    /// Explicit mode handoff from an already reviewed party keeps that exact
    /// source version. This is a stopped local player, without game arming.
    pub(super) fn for_game(app: &App, song: &pianino_midi::Song) -> Result<Self, &'static str> {
        let (player, duration) = game::make(app, song, 0)?;
        Ok(Self {
            player,
            state: Box::new(PreparedState {
                practice: None,
                chart: Chart::new(&game::piano(song)),
                duration,
            }),
        })
    }
    pub(super) fn for_original(app: &App) -> Result<Self, &'static str> {
        Self::from_song(app, app.book.project.original(), &app.book.project)
    }
    pub(super) fn leave_assist(app: &App) -> Result<Self, &'static str> {
        let project = &app.book.project;
        let bank = Arc::clone(&app.bank);
        let tone = app.sound.applied;
        PreparedDocument::new(project, bank, tone)?.finish_for(app, None, true)
    }
    pub(super) fn for_home(app: &App, project: &Project) -> Result<Self, &'static str> {
        let song = project.song();
        if !song.notes.is_empty() || song.duration_ticks != 0 || app.practice.is_some() {
            return Err("Недопустимое состояние пустой студии.");
        }
        let player = Player::new(song.clone(), Arc::clone(&app.bank), app.ci, 0, None)
            .map_err(|_| "Не удалось открыть проигрыватель")?;
        Ok(Self {
            player,
            state: Box::new(PreparedState {
                practice: None,
                chart: Chart::new(song),
                duration: 0,
            }),
        })
    }
    fn from_song(
        app: &App,
        song: &pianino_midi::Song,
        project: &Project,
    ) -> Result<Self, &'static str> {
        let playable = if app.practice.is_some() {
            game::piano(song)
        } else {
            std::borrow::Cow::Borrowed(song)
        };
        let song = &*playable;
        let duration = pianino_preview::document_timing(song, &app.bank, app.sound.applied)
            .map_err(|_| "Проверьте диапазон, длительность и число звучащих нот")?
            .frames;
        let mut chart = Chart::new(song);
        let mut practice = app
            .practice
            .as_ref()
            .map(|prev| {
                let choice = crate::training::setup::Choice::current(prev);
                let mut training = StartupTraining {
                    level: choice.name().into(),
                    speed: choice.speed,
                    hints: prev.hints,
                    fixed: choice.fixed,
                    keyboard: app.keyboard,
                    skill: prev.skill.clone(),
                }
                .prepare(song, &chart, duration, project)?;
                training.normal_controls = prev.normal_controls;
                Ok::<_, &'static str>(training)
            })
            .transpose()?;
        let mask = practice.as_ref().map(|t| t.session.assigned().to_vec());
        let mut player = Player::new(song.clone(), Arc::clone(&app.bank), app.ci, duration, mask)
            .map_err(|_| "Не удалось открыть проигрыватель")?;
        player.set_sound(app.sound.applied, 1., 0, duration);
        let duration = if let Some(t) = &mut practice {
            t.attach_history(&app.title, app.ci, project.bytes());
            t.apply(&mut chart, &mut player)?
        } else {
            duration
        };
        Ok(Self {
            player,
            state: Box::new(PreparedState {
                practice,
                chart,
                duration,
            }),
        })
    }

    pub(super) fn activate(self, app: &mut App) {
        let _ = self.exchange(app);
    }
    /// Swapping an idle take keeps its measured session and review available
    /// when the user returns to the same composition and sound configuration.
    pub(super) fn exchange(mut self, app: &mut App) -> Self {
        if let Some(t) = &mut self.state.practice {
            t.set_title(&app.title);
            t.focused = app.practice.as_ref().map_or(app.focused, |old| old.focused);
        }
        self.player.rehearse = app.player.rehearse;
        self.player.set_volume(app.player.volume());
        self.exchange_fields(
            &mut app.player,
            &mut app.practice,
            &mut app.chart,
            &mut app.duration,
        );
        app.frame = app.player.read().1;
        app.overlay = canvas::overlay::Storage::default();
        self
    }

    fn exchange_fields(
        &mut self,
        player: &mut Player,
        practice: &mut Option<Training>,
        chart: &mut Chart,
        duration: &mut u64,
    ) {
        std::mem::swap(player, &mut self.player);
        std::mem::swap(practice, &mut self.state.practice);
        std::mem::swap(chart, &mut self.state.chart);
        std::mem::swap(duration, &mut self.state.duration);
    }
}
pub(super) fn read(path: &Path) -> Result<crate::notes::writing::Input, String> {
    let bytes = read_file(path, project_file::writing::MAX_BYTES)?;
    crate::notes::writing::Input::read(path, &bytes)
}
fn idle_context(app: &App) -> bool {
    !app.loading.active()
        && !app.midi.input_active()
        && app.manual.is_none()
        && !app.state.busy()
        && !app.placement.editing()
        && app.practice.as_ref().is_none_or(|t| !t.reviews.busy())
}
fn idle_source(app: &App) -> bool {
    !app.calibration.busy() && !sound::busy(app) && idle_context(app)
}
pub(super) fn available(app: &App) -> bool {
    idle_source(app) && app.practice.as_ref().is_none_or(|t| t.desk.is_none())
}
/// Other output owners cannot reuse source editing's permissive Stop route.
pub(super) fn external_available(app: &App) -> bool {
    available(app) && !busy(app) && !playlist::busy(app)
}
pub(super) fn blocks_transport(app: &App, key: usize, phase: Phase) -> bool {
    busy(app) && (key == 0 || key == 1 && matches!(phase, Phase::Paused | Phase::CountPaused))
}

/// Assessment may retain the current R2 selection view and request a
/// handoff from calibration. The caller must wait for that output's join
/// before opening the assessment; every other source constraint remains.
pub(super) fn eligible_for_assessment(app: &App) -> bool {
    !busy(app)
        && !sound::busy(app)
        && !playlist::busy(app)
        && idle_context(app)
        && (app.practice.as_ref().is_none_or(|t| t.desk.is_none())
            || workspace::assessment_inline_selection(app))
}
pub(super) fn busy(app: &App) -> bool {
    app.audition.is_some() || app.source_audition.waiting()
}
pub(super) fn metric(app: &App, key: usize) -> isize {
    match key {
        750 => isize::from(busy(app)),
        751 => isize::from(app.source_audition.waiting()),
        752 => app.source_audition.starts() as isize,
        753 => app.source_audition.owner.generation() as isize,
        _ => -1,
    }
}
pub(super) fn stop(app: &mut App) {
    lifecycle::stop(app);
}
pub(super) fn abandon_context(app: &mut App) {
    lifecycle::abandon_context(app);
}
pub(super) fn watch(hwnd: Handle, app: &mut App) -> bool {
    lifecycle::watch(hwnd, app, true)
}
pub(super) fn poll_completed(hwnd: Handle, app: &mut App) -> bool {
    lifecycle::watch(hwnd, app, false)
}
pub(super) fn drain_on_shutdown(app: &mut App) {
    lifecycle::drain(app);
}

pub(super) fn audition_project(app: &mut App, project: Project, which: u8) -> Result<(), String> {
    let bank = app.bank.clone();
    let tone = app.sound.applied;
    let keyboard_only = app.practice.is_some();
    lifecycle::request(
        app,
        which,
        Box::new(move || {
            audition::Prepared::project(&project, false, &bank, tone, keyboard_only, |_| Ok(None))
        }),
    )
}

fn listen(app: &mut App, k: usize) -> Result<(), String> {
    let b = &app.book;
    let bank = app.bank.clone();
    let tone = app.sound.applied;
    let keyboard_only = app.practice.is_some();
    let which = if k == 0x41 { 1 } else { 2 };
    let task: audition::owner::Task = if let Some(r) = &b.rack {
        let mut project = r.base.clone();
        let plan = (k != t::A).then(|| r.plan.clone());
        let (anchor, until) = (r.anchor, r.until);
        Box::new(move || {
            if let Some(plan) = plan {
                project.set_mix(plan)?;
            }
            audition::Prepared::project(&project, false, &bank, tone, keyboard_only, |duration| {
                let end = until.unwrap_or(duration).min(duration);
                if anchor >= end {
                    return Err("Выберите более раннее начало фрагмента".into());
                }
                Ok(Some(anchor..end))
            })
        })
    } else if k == sel::HEAR {
        let selection = b.selection.as_ref().ok_or("Выделите ноты")?;
        if selection.rows.is_empty() {
            return Err("Для прослушивания отметьте хотя бы одну ноту".into());
        }
        let ids = selection
            .rows
            .iter()
            .map(|&i| b.project.ids()[i])
            .collect::<Vec<_>>();
        let project = b.project.clone();
        return lifecycle::request(
            app,
            5,
            Box::new(move || {
                audition::Prepared::project(
                    &project,
                    false,
                    &bank,
                    tone,
                    keyboard_only,
                    |duration| {
                        batch_range(&project, &project, &ids, duration, keyboard_only)
                            .map(Some)
                            .map_err(str::to_owned)
                    },
                )
            }),
        );
    } else if let Some(operation) = b.batch.clone() {
        let before = b.project.clone();
        let ids = b.selected_ids().to_vec();
        Box::new(move || {
            let after = operation.apply(&before, &ids)?;
            let chosen = if k == 0x41 { &before } else { &after };
            audition::Prepared::project(chosen, false, &bank, tone, keyboard_only, |duration| {
                batch_range(&before, &after, &ids, duration, keyboard_only)
                    .map(Some)
                    .map_err(str::to_owned)
            })
        })
    } else {
        let mut project = b.project.clone();
        let changes = if k == 0x42 && b.draft.is_some() {
            Some(b.draft_changes()?)
        } else {
            None
        };
        let original = b.original().start_tick;
        let edited = b.edit().position(original)?;
        let start = b.audition_start()?;
        Box::new(move || {
            if let Some(changes) = changes {
                project.set(&changes)?;
            }
            let source = if k == 0x41 {
                project.original()
            } else {
                project.song()
            };
            let end = source
                .tempo_map
                .tick_to_frame(original.max(edited), RATE)
                .ok_or("Слишком длинный фрагмент")?
                .saturating_add(3 * u64::from(RATE));
            audition::Prepared::project(
                &project,
                k == 0x41,
                &bank,
                tone,
                keyboard_only,
                |duration| {
                    let end = end.min(duration);
                    if start >= end {
                        return Err("Выберите более раннюю позицию".into());
                    }
                    Ok(Some(start..end))
                },
            )
        })
    };
    lifecycle::request(app, which, task)
}

fn export_from_source(
    hwnd: Handle,
    app: &mut App,
    format: crate::export_plan::Format,
) -> Result<(), String> {
    if !external_available(app) || app.workspace.export.is_some() {
        return Err("Остановите прослушивание и дождитесь его завершения перед экспортом.".into());
    }
    // The existing D02 owner performs all preparation and publication off the
    // UI thread. Keeping Book's view in place also makes Cancel return to E07.
    workspace::export::open(app);
    workspace::export::activate(hwnd, app, workspace::export::Control::Format(format));
    Ok(())
}

pub(super) fn archive_enabled(app: &App, key: usize) -> bool {
    available(app)
        && app.book.archive.enabled(key, &app.book)
        && (!matches!(
            key,
            archive_view::ORIGINAL
                | archive_view::EDITED
                | archive_view::PROJECT
                | archive_view::EXACT_SOURCE
                | archive_view::SOUND
                | archive_view::SAVE_STREAM
        ) || external_available(app))
}

fn stream(hwnd: Handle, app: &mut App, k: usize) -> Result<(), String> {
    use crate::export_plan::Format;
    use archive_view as a;
    use pianino_midi::legacy_stream::{self, Stream};
    match k {
        a::DOCUMENT | a::WORKSPACE => {
            app.book.archive.select(k - a::DOCUMENT);
            return Ok(());
        }
        a::PREVIOUS | 0x25 => {
            app.book.archive.step(false);
            return Ok(());
        }
        a::NEXT | 0x27 => {
            app.book.archive.step(true);
            return Ok(());
        }
        0x26 => {
            app.book.archive.select(0);
            return Ok(());
        }
        0x28 => {
            app.book.archive.select(1);
            return Ok(());
        }
        a::MATERIAL => {
            app.book.archive.menu = !app.book.archive.menu;
            app.book.archive.focus = if app.book.archive.menu {
                a::PROJECT
            } else {
                a::MATERIAL
            };
            app.book.archive.changed();
            return Ok(());
        }
        27 if app.book.archive.menu => {
            app.book.archive.menu = false;
            app.book.archive.focus = a::MATERIAL;
            app.book.archive.changed();
            return Ok(());
        }
        a::ORIGINAL => return export_from_source(hwnd, app, Format::OriginalMidi),
        a::EDITED => {
            let format = if app.book.project.sheet().is_none() {
                Format::EditedMidi
            } else {
                if app.book.text.is_some() {
                    return Err(
                        "Закройте текстовый черновик перед экспортом применённых правок.".into(),
                    );
                }
                Format::Text
            };
            return export_from_source(hwnd, app, format);
        }
        a::PROJECT => return export_from_source(hwnd, app, Format::Project),
        a::EXACT_SOURCE => {
            if !external_available(app) {
                return Err("Остановите прослушивание перед сохранением исходника.".into());
            }
            let kind = app
                .book
                .original_book()
                .archive
                .source_copy
                .ok_or("Проверенный исходный материал отсутствует. Сохраните проект.")?;
            workspace::export::open_source(app, kind);
            return Ok(());
        }
        a::SOUND => return sound::open_from_source(hwnd, app),
        _ => (),
    }
    let k = match k {
        a::LISTEN => 0x41 + app.book.archive.selected,
        a::SAVE_STREAM => sc::SAVE_A + app.book.archive.selected,
        other => other,
    };
    let which = match k {
        0x41 | sc::SAVE_A => Stream::MidiEvents,
        0x42 | sc::SAVE_B => Stream::SourceData,
        27 => {
            stop(app);
            app.book.streams = false;
            return Ok(());
        }
        sc::STOP => {
            stop(app);
            return Ok(());
        }
        sc::PAUSE => {
            if let Some((_, p)) = &mut app.audition {
                p.action(1)
            }
            return Ok(());
        }
        _ => return Ok(()),
    };
    if matches!(k, sc::SAVE_A | sc::SAVE_B) {
        if !external_available(app) || app.workspace.export.is_some() {
            return Err(
                "Остановите прослушивание и дождитесь его завершения перед экспортом.".into(),
            );
        }
        if app.book.archive.full_midi() && which == Stream::MidiEvents {
            if app.book.backup.is_some() {
                return Err("Исходный файл и выбранный поток различаются. Для текущей партии выберите рабочий MIDI с правками.".into());
            }
            return export_from_source(hwnd, app, Format::OriginalMidi);
        }
        if legacy_stream::count(app.book.root(), which) == 0 {
            return Err("В выбранном архивном потоке нет MIDI-событий.".into());
        }
        if app.book.archive.selected != usize::from(which == Stream::SourceData) {
            return Err(crate::export_plan::STALE.into());
        }
        workspace::export::open_stream(app, which);
        return Ok(());
    }
    let project = app.book.root().clone();
    let bank = app.bank.clone();
    let tone = app.sound.applied;
    let keyboard_only = app.practice.is_some();
    lifecycle::request(
        app,
        if which == Stream::MidiEvents { 3 } else { 4 },
        Box::new(move || {
            if project.sheet().is_none() && which == Stream::MidiEvents {
                audition::Prepared::project(&project, true, &bank, tone, keyboard_only, |_| {
                    Ok(None)
                })
            } else {
                let bytes = legacy_stream::encode(&project, which)?;
                let project = Project::new(&bytes)
                    .map_err(|_| "Не удалось прочитать MIDI для прослушивания")?;
                audition::Prepared::project(&project, false, &bank, tone, keyboard_only, |_| {
                    Ok(None)
                })
            }
        }),
    )?;
    Ok(())
}

fn command(hwnd: Handle, app: &mut App, k: usize) -> Result<(), String> {
    let layout = app_layout(hwnd, app);
    let b = &mut app.book;
    b.follow_cursor();
    b.message = None;
    b.export_note = None;
    b.error = false;
    if !b.open {
        if k >= crate::notes::SELECT {
            b.jump(k)
        }
        b.open = true;
        return Ok(());
    }
    if b.rack.is_some() {
        return match k {
            t::A | t::B => listen(app, k),
            t::APPLY => apply(app, k).map_err(str::to_string),
            sc::STOP => Ok(()),
            _ => b
                .rack_action(k, layout.track_page())
                .map_err(str::to_string),
        };
    }
    if b.streams {
        if let Err(err) = stream(hwnd, app, k) {
            app.book.export_note = Some(err);
            app.book.error = true;
        }
        return Ok(());
    }
    use crate::notes::selection::{FOCUS, NEXT_PAGE, PICK, PREV_PAGE};
    if b.selecting() {
        if k == sel::HEAR || k == sc::STOP {
            if let Some(s) = &mut b.selection {
                s.confirm = 0
            }
            return if k == sc::STOP {
                Ok(())
            } else {
                listen(app, k)
            };
        }
        let k = match k {
            PREV_PAGE | 0x21 | NEXT_PAGE | 0x22 => {
                layout.selection_page(b, matches!(k, PREV_PAGE | 0x21))
            }
            _ => k,
        };
        return b.select(k).map_err(str::to_string);
    }
    if b.draft.is_none() {
        if k == FOCUS || (k == 9 && b.links().len() < 2) {
            let tracks = b.has_tracks() && b.pick_focus;
            let text = b.track_focus || (!b.has_tracks() && b.pick_focus);
            b.pick_focus = !b.pick_focus && !b.track_focus && !b.text_focus;
            b.track_focus = tracks;
            b.text_focus = text;
            return Ok(());
        }
        let legacy_writing = k == crate::notes::writing::OPEN_LEGACY;
        let writing =
            legacy_writing || k == crate::notes::writing::OPEN || (b.text_focus && k == 13);
        b.text_focus = false;
        if writing {
            b.pick_focus = false;
            b.track_focus = false;
            let result = if legacy_writing {
                b.open_legacy_text()
            } else {
                b.open_text()
            };
            if let Err(e) = result {
                b.export_note = Some(e);
                b.error = true;
            } else if k == 13 {
                b.text.as_mut().unwrap().skip_enter = true;
            }
            return Ok(());
        }
        let pick = k == PICK || (b.pick_focus && k == 13);
        let tracks = k == t::OPEN || (b.track_focus && k == 13);
        b.pick_focus = false;
        b.track_focus = false;
        if tracks {
            return b.open_rack().map_err(str::to_string);
        }
        if pick {
            b.pick();
            return Ok(());
        }
    }
    if k == sc::STREAMS && b.draft.is_none() {
        b.streams = true;
        b.archive.menu = false;
        b.archive.changed();
        return Ok(());
    }
    if k == 27 {
        if b.draft.is_none() {
            b.open = false
        } else {
            b.discard_draft();
        }
        return Ok(());
    }
    if k == sc::STOP {
        return Ok(());
    }
    if matches!(k, 0x41 | 0x42) {
        return listen(app, k);
    }
    if b.draft.is_some() {
        if k != 13 {
            b.adjust(k);
            return Ok(());
        }
    } else {
        match k {
            13 | 0x45 => {
                b.begin();
                return Ok(());
            }
            sc::EXPORT => {
                return if b.project.sheet().is_none() {
                    export_from_source(hwnd, app, crate::export_plan::Format::EditedMidi)
                } else {
                    b.export_edits();
                    Ok(())
                };
            }
            0x53 => return b.save().map_err(str::to_string),
            0x49 => {
                return if b.original_book().archive.full_midi() {
                    export_from_source(hwnd, app, crate::export_plan::Format::OriginalMidi)
                } else if let Some(kind) = b.original_book().archive.source_copy {
                    if !external_available(app) {
                        return Err("Остановите прослушивание перед сохранением исходника.".into());
                    }
                    workspace::export::open_source(app, kind);
                    Ok(())
                } else {
                    Err("Встроенный исходный материал повреждён. Сохраните рабочий проект.".into())
                };
            }
            0x5a | 0x59 | 0x52 => (),
            _ => {
                b.jump(k);
                return Ok(());
            }
        }
    }
    apply(app, k).map_err(str::to_string)
}

fn apply(app: &mut App, k: usize) -> Result<(), &'static str> {
    if k == 0x52
        && let Some(original) = app.book.backup.as_deref()
    {
        let take = Take::prepare(app, &original.project)?;
        versions::protect(app, crate::recovery::Reason::Switch)
            .map_err(|_| "Не удалось сохранить версию. Проверьте папку восстановления.")?;
        app.book.return_source();
        app.game.active = None;
        super::writing::activate(app, take);
        return Ok(());
    }
    if let Some(update) = app.book.prepare_update(k)? {
        if app.book.same_audio(&update) {
            app.book.publish(update);
            app.book.finish_draft();
            app.book.message = Some("Проект изменён. Звучание осталось прежним");
            return Ok(());
        }
        if app.practice.is_some() && update.next.song().notes.iter().all(|n| n.channel == 9) {
            return Err("Оставьте в партии хотя бы одну мелодическую ноту");
        }
        let take = Take::prepare(app, &update.next)?;
        app.game.active = None;
        app.book.publish(update);
        if app.practice.is_some() && app.state == Phase::Finished {
            app.pending = Some(take);
            app.book.message =
                Some("Разбор сохранён. Новая партия вступит в силу при следующем запуске");
        } else {
            take.activate(app);
            app.book.message = Some(if k == 0x52 {
                "Восстановлена исходная партия. Выберите «Сохранить»"
            } else {
                "Изменения применены. Выберите «Сохранить»"
            });
        }
    }
    app.book.rack = None;
    app.book.finish_draft();
    Ok(())
}
pub(super) fn handle(hwnd: Handle, app: &mut App, k: usize) {
    if !available(app) || app.workspace.export.is_some() {
        return;
    }
    if app.book.streams && k == 9 {
        let controls: Vec<_> = app_layout(hwnd, app)
            .archive_keys(app)
            .into_iter()
            .filter(|&key| archive_enabled(app, key))
            .collect();
        if !controls.is_empty() {
            let next = controls
                .iter()
                .position(|&key| key == app.book.archive.focus)
                .map_or(0, |i| (i + 1) % controls.len());
            app.book.archive.focus = controls[next];
            invalidate(hwnd);
        }
        return;
    }
    let k = if app.book.streams && k == 13 {
        app.book.archive.focus
    } else {
        k
    };
    if app.book.streams && !archive_enabled(app, k) {
        return;
    }
    if k == crate::notes::roll_edit::OPEN {
        abandon_context(app);
        piano_edit::open(hwnd, app);
        return;
    }
    let k = if k == 13 && app.book.selecting() {
        app.book.selection.as_ref().unwrap().action()
    } else if k == 13 {
        app.book.rack.as_ref().map_or(k, |r| r.focus)
    } else {
        k
    };
    let keeps_audition = app.book.streams
        && matches!(k, archive_view::DOCUMENT..=archive_view::MATERIAL | archive_view::LISTEN | 0x25..=0x28);
    if !(keeps_audition
        || matches!(
            k,
            sc::PAUSE | sc::STOP | 0x41 | 0x42 | sel::HEAR | 9 | sel::FOCUS
        ))
    {
        // Editing or navigating a draft revokes its pending audio authority
        // even before a changed projection or revision is published.
        abandon_context(app);
    }
    if !app.book.streams {
        if k == sc::PAUSE {
            if let Some((_, player)) = &mut app.audition {
                player.action(1);
                refresh(hwnd, app);
                invalidate(hwnd);
            }
            return;
        }
        if !(matches!(k, 9 | sel::FOCUS) && (app.book.selecting() || app.book.rack.is_some())) {
            stop(app);
        }
    }
    let pending = app.book.pending_kind().is_some();
    if let Err(reason) = command(hwnd, app, k) {
        app.book.export_note = Some(reason);
        app.book.error = true;
    } else if k == 27 && pending && app.book.pending_kind().is_none() {
        versions::cancel_pending(app);
    }
    app.hover = None;
    app.focus = None;
    refresh(hwnd, app);
    invalidate(hwnd);
    sync_layer(hwnd, app);
}
