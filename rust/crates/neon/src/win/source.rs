//! Build a replacement completely before publishing it. An existing Assist
//! score remains attached to the played version until the next full start.
use super::*;
use crate::notes::{selection as sel, tracks as t};
use pianino_midi::{Project, project_file};
use pianino_preview::RATE;
use std::sync::Arc;
mod audition;
use audition::range as batch_range;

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
    !app.calibration.busy() && idle_context(app)
}
pub(super) fn available(app: &App) -> bool {
    idle_source(app) && app.practice.as_ref().is_none_or(|t| t.desk.is_none())
}

/// Assessment may retain the current R2 selection view and request a
/// handoff from calibration. The caller must wait for that output's join
/// before opening the assessment; every other source constraint remains.
pub(super) fn eligible_for_assessment(app: &App) -> bool {
    idle_context(app)
        && (app.practice.as_ref().is_none_or(|t| t.desk.is_none())
            || workspace::assessment_inline_selection(app))
}
pub(super) fn stop(app: &mut App) {
    if let Some((_, mut player)) = app.audition.take() {
        player.action(2)
    }
}
/// Private source audition uses the full arrangement outside training. It
/// never inherits an external MIDI target or opens an endpoint during setup.
pub(super) fn audition(
    app: &App,
    song: &pianino_midi::Song,
    from: u64,
) -> Result<(Player, u64), String> {
    let (song, duration) =
        audition::prepare(song, &app.bank, app.sound.applied, app.practice.is_some())?;
    let start = song
        .tempo_map
        .tick_to_frame(from, RATE)
        .ok_or("Слишком длинный фрагмент")?;
    if start >= duration {
        return Err("Выберите более раннюю позицию".into());
    }
    let mut player = Player::new(song.into_owned(), app.bank.clone(), app.ci, duration, None)?;
    player.set_sound(app.sound.applied, 1., start, duration);
    player.set_volume(app.player.volume());
    Ok((player, duration))
}

fn listen(app: &mut App, k: usize) -> Result<(), String> {
    let b = &app.book;
    if let Some(r) = &b.rack {
        let p = if k == t::A {
            r.base.clone()
        } else {
            r.draft()?
        };
        let (mut player, duration) = audition(app, p.song(), 0)?;
        let end = r.until.unwrap_or(duration).min(duration);
        if r.anchor >= end {
            return Err("Выберите более раннее начало фрагмента".into());
        }
        player.audition(r.anchor..end)?;
        playback::configure(app.ci, &mut player)?;
        player.action(0);
        app.audition = Some((if k == t::A { 1 } else { 2 }, player));
        return Ok(());
    }
    if k == sel::HEAR {
        let s = b.selection.as_ref().ok_or("Выделите ноты")?;
        if s.rows.is_empty() {
            return Err("Для прослушивания отметьте хотя бы одну ноту".into());
        }
        let ids = s
            .rows
            .iter()
            .map(|&i| b.project.ids()[i])
            .collect::<Vec<_>>();
        let (mut player, duration) = audition(app, b.project.song(), 0)?;
        // Listen to the passage in context. Unchecked notes between the
        // first and last sounding attacks are not edited or silenced.
        player.audition(batch_range(
            &b.project,
            &b.project,
            &ids,
            duration,
            app.practice.is_some(),
        )?)?;
        playback::configure(app.ci, &mut player)?;
        player.action(0);
        app.audition = Some((5, player));
        return Ok(());
    }
    let batch = b.batch.is_some();
    let p = if batch || (k == 0x42 && b.draft.is_some()) {
        b.candidate(13)?
    } else {
        b.project.clone()
    };
    let song = match k {
        0x41 if batch => b.project.song(),
        0x41 => p.original(),
        _ => p.song(),
    };
    let (mut player, duration) = audition(app, song, 0)?;
    let range = if batch {
        batch_range(
            &b.project,
            &p,
            b.selected_ids(),
            duration,
            app.practice.is_some(),
        )?
    } else {
        let original = b.original().start_tick;
        let edited = b.edit().position(original)?;
        let end = song
            .tempo_map
            .tick_to_frame(original.max(edited), RATE)
            .ok_or("Слишком длинный фрагмент")?
            .saturating_add(3 * u64::from(RATE))
            .min(duration);
        b.audition_start()?..end
    };
    // This is a fixed passage audition, not an assigned training session.
    player.audition(range)?;
    player.set_volume(app.player.volume());
    playback::configure(app.ci, &mut player)?;
    player.action(0);
    app.audition = Some((if k == 0x41 { 1 } else { 2 }, player));
    Ok(())
}
pub(super) fn watch(hwnd: Handle, app: &mut App) -> bool {
    let Some((_, player)) = &app.audition else {
        return false;
    };
    let phase = player.read().0;
    if app.book.stream_phase != phase as usize {
        app.book.stream_phase = phase as usize;
        invalidate(hwnd);
    }
    if phase.busy() {
        return true;
    }
    if let Some(t) = &mut app.book.text {
        t.playing = false;
        t.status = if phase == Phase::Error {
            "Вывод звука прерван"
        } else {
            "Прослушивание завершено"
        }
        .into();
    }
    if phase == Phase::Error {
        app.book.export_note = Some(
            player
                .error()
                .unwrap_or("Прослушивание прервано. Проверьте устройство Windows.")
                .to_string(),
        );
        app.book.error = true;
    }
    stop(app);
    invalidate(hwnd);
    false
}

fn stream(app: &mut App, k: usize) -> Result<(), String> {
    use pianino_midi::legacy_stream::{self, Stream};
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
        let path = app
            .book
            .stream_path(which)
            .ok_or("Слишком много копий в папке")?;
        legacy_stream::save(&path, app.book.root(), which)?;
        app.book.export_note = Some(format!(
            "Сохранено рядом с проектом   ·   {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        return Ok(());
    }
    let bytes = legacy_stream::encode(app.book.root(), which)?;
    let project =
        Project::new(&bytes).map_err(|_| "Не удалось прочитать MIDI для прослушивания")?;
    let (mut player, _) = audition(app, project.song(), 0)?;
    playback::configure(app.ci, &mut player)?;
    stop(app);
    player.action(0);
    app.audition = Some((if which == Stream::MidiEvents { 3 } else { 4 }, player));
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
        if let Err(err) = stream(app, k) {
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
                b.export_edits();
                return Ok(());
            }
            0x53 => return b.save().map_err(str::to_string),
            0x49 => return b.export().map_err(str::to_string),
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
    if !available(app) {
        return;
    }
    if k == crate::notes::roll_edit::OPEN {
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
