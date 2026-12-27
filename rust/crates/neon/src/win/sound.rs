//! A/B settings are a draft. No edit is applied to the MIDI or to the
//! playing setup until Enter. Export uses a separate cancellable worker.
use super::*;
use crate::{
    diagnostics::faults::{Fault, Operation, Reason},
    runtime::MidiTarget,
};
use pianino_midi::{Project, Song};
use pianino_output::latency::BufferProfile;
use pianino_output::midi_output::{plan::Plan as MidiPlan, winmm};
use pianino_preview::{
    BankSelection, RATE, Tone,
    compare::{self, Levels},
    scaled_frame, wav,
};
use std::{
    collections::hash_map::RandomState,
    hash::BuildHasher,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const TIMER: usize = 4;
const AGAIN: &str = "Проверьте композицию и число одновременно звучащих нот";
const BUSY: &str = "Не удалось запустить обработку звука";

pub(crate) const OUTPUT: usize = 0x701;
pub(crate) const REMEMBER: usize = 0x702;
pub(crate) const BUFFER_PROFILE: usize = 0x705;
pub(crate) const LEGACY_PREVIEW: usize = 0x706;
pub(crate) const BUILTIN_BANK: usize = 0x707;

pub(crate) mod midi;
pub(crate) use midi::Picker;
mod output;
pub(in crate::win) mod work;

#[cfg(test)]
mod lifetime_tests;
#[cfg(test)]
mod output_tests;

struct Outputs {
    audio: Vec<(String, String)>,
    midi: Vec<winmm::Port>,
    sources: Vec<midi::SourcePort>,
    warning: String,
    failure: Option<String>,
}

enum Done {
    Outputs(Outputs),
    Measured(Levels),
    MidiReady { frames: u64, notes: usize },
    Saved,
}

fn midi_frames(plan: &MidiPlan) -> Result<u64, String> {
    u64::try_from((u128::from(plan.duration_us()) * u128::from(RATE)).div_ceil(1_000_000))
        .map(|frames| frames.max(1))
        .map_err(|_| "Слишком длинная композиция для MIDI-выхода".into())
}
#[derive(Debug, PartialEq, Eq)]
struct Detail {
    message: String,
    reason: Reason,
}
type Failure = work::Failure<Detail>;

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Fault(Detail {
            message,
            reason: Reason::Preparation,
        })
    }
}

fn preview_failure(message: String, reason: Reason) -> Failure {
    // These two preview APIs reserve this value for cooperative cancellation.
    // Backend errors and panic are never reclassified from a later flag.
    if message == wav::CANCELLED {
        Failure::Cancelled
    } else {
        Failure::Fault(Detail { message, reason })
    }
}

fn output_failure(message: impl Into<String>) -> Failure {
    Failure::Fault(Detail {
        message: message.into(),
        reason: Reason::OutputEnumeration,
    })
}

struct Pending {
    work: work::Job<Done, Detail>,
    operation: Operation,
}

struct Listen {
    song: Song,
    bank: Arc<Bank>,
    ci: bool,
    duration: u64,
    anchor: u64,
    tone: Tone,
    gain: f32,
    bank_selection: BankSelection,
    route: crate::runtime::Route,
}

struct ListenStamp {
    project: pianino_midi::ProjectSnapshot,
    bank: Arc<Bank>,
    game: Option<Arc<pianino_assist::majestic::Review>>,
}
impl ListenStamp {
    fn matches(&self, app: &App) -> bool {
        self.project.matches(&app.book.project)
            && Arc::ptr_eq(&self.bank, &app.bank)
            && match (&self.game, &app.sound.game) {
                (None, None) => true,
                (Some(old), Some(now)) => Arc::ptr_eq(old, now),
                _ => false,
            }
    }
}

struct SourceReturn {
    project: pianino_midi::ProjectSnapshot,
    root: pianino_midi::ProjectSnapshot,
    path: PathBuf,
    archive_generation: u64,
    exports: u32,
}
impl SourceReturn {
    fn capture(app: &App) -> Self {
        Self {
            project: app.book.project.snapshot(),
            root: app.book.root().snapshot(),
            path: app.book.document_path().to_owned(),
            archive_generation: app.book.archive.generation,
            exports: app.sound.exports,
        }
    }
    fn matches(&self, app: &App) -> bool {
        self.project.matches(&app.book.project)
            && self.root.matches(app.book.root())
            && self.path == app.book.document_path()
            && self.archive_generation == app.book.archive.generation
            && app.book.streams
    }
}

pub struct Panel {
    source_return: Option<SourceReturn>,
    pub open: bool,
    pub confirm: bool,
    pub exporting: bool,
    pub blind: bool,
    pub second: bool,
    pub matching: bool,
    pub status: String,
    pub error: bool,
    pub source: String,
    pub file: String,
    pub anchor: u64,
    pub duration: u64,
    pub frame: u64,
    pub phase: Phase,
    pub volume: u8,
    pub applied: Tone,
    pub(crate) bank_selection: BankSelection,
    bank_issue: Option<pianino_preview::BankIssue>,
    pub(crate) picker: Option<Picker>,
    pub(crate) endpoint: Option<String>,
    pub(crate) buffer_profile: BufferProfile,
    pub(crate) output_summary: Option<String>,
    pub(crate) remember: bool,
    pub(crate) midi_output: Option<MidiTarget>,
    pub(crate) midi_notes: usize,
    revision: u64,
    pub(crate) focus: usize,
    settings_snapshot: Option<crate::desktop_settings::Snapshot>,
    pub(crate) legacy_preview: Option<crate::desktop_settings::legacy::Review>,
    pub(crate) play_version: bool,
    game: Option<Arc<pianino_assist::majestic::Review>>,
    pub(super) base: PathBuf,
    path: PathBuf,
    swapped: bool,
    edited: bool,
    levels: Option<Levels>,
    player: Option<Player>,
    output: output::Owner<Listen>,
    output_generation: u64,
    output_error_generation: u64,
    output_stamp: Option<ListenStamp>,
    output_faults: Vec<Fault>,
    job: Option<Pending>,
    close_after_job: bool,
    close_window_after_job: bool,
    fault: Option<Fault>,
    exports: u32,
}
impl Panel {
    pub(super) fn new(base: PathBuf) -> Self {
        Self {
            source_return: None,
            picker: None,
            endpoint: None,
            buffer_profile: BufferProfile::Stable,
            output_summary: None,
            midi_output: None,
            midi_notes: 0,
            revision: 1,
            focus: 13,
            open: false,
            confirm: false,
            exporting: false,
            blind: false,
            second: false,
            matching: false,
            status: String::new(),
            error: false,
            source: String::new(),
            file: String::new(),
            anchor: 0,
            duration: 0,
            frame: 0,
            phase: Phase::Ready,
            volume: 65,
            remember: false,
            settings_snapshot: None,
            legacy_preview: None,
            applied: Tone::Classic,
            bank_selection: BankSelection::Requested,
            bank_issue: None,
            play_version: true,
            game: None,
            base,
            path: PathBuf::new(),
            swapped: false,
            edited: true,
            levels: None,
            player: None,
            output: output::Owner::default(),
            output_generation: 0,
            output_error_generation: 0,
            output_stamp: None,
            output_faults: Vec::new(),
            job: None,
            close_after_job: false,
            close_window_after_job: false,
            fault: None,
            exports: 0,
        }
    }
    fn tone(&self) -> Tone {
        if self.second ^ self.swapped {
            Tone::Expressive
        } else {
            Tone::Classic
        }
    }
    fn song<'a>(&'a self, project: &'a Project) -> std::borrow::Cow<'a, Song> {
        let song = if self.edited {
            self.game
                .as_ref()
                .map_or_else(|| project.song(), |v| &v.song)
        } else {
            project.original()
        };
        if self.edited && self.game.is_some() {
            game::piano(song)
        } else {
            std::borrow::Cow::Borrowed(song)
        }
    }
    fn restore(&mut self, volume: u8, midi: Option<MidiTarget>, anchor: u64, bank: BankSelection) {
        self.advance();
        self.open = true;
        self.picker = None;
        let route = crate::runtime::selected_route();
        self.endpoint = route.endpoint;
        self.buffer_profile = route.profile;
        self.output_summary = None;
        self.midi_output = midi;
        self.bank_selection = bank;
        self.bank_issue = None;
        self.midi_notes = 0;
        self.focus = 13;
        self.error = false;
        self.blind = false;
        self.swapped = false;
        self.confirm = false;
        self.second = self.applied == Tone::Expressive;
        self.edited = self.play_version;
        self.volume = volume;
        self.remember = false;
        self.settings_snapshot = None;
        self.legacy_preview = None;
        self.output_stamp = None;
        self.output_error_generation = 0;
        self.phase = Phase::Ready;
        self.anchor = anchor;
        self.frame = anchor;
        self.status.clear();
    }
    fn advance(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }
    pub(crate) fn accessibility_revision(&self) -> u64 {
        self.revision
    }
    pub(crate) fn visible(&self, key: usize) -> bool {
        (key != BUILTIN_BANK || self.bank_choice_visible())
            && (key == 27 || !self.exporting && (!self.confirm || key == 13))
    }
    pub(crate) fn bank_choice_visible(&self) -> bool {
        self.midi_output.is_none() && self.bank_issue.is_some()
    }
    pub(crate) fn bank_label(&self) -> &'static str {
        if self.bank_selection == BankSelection::Builtin {
            "Штатный банк выбран"
        } else if self.bank_choice_visible() {
            "Банк MIDI недоступен"
        } else {
            "Штатный банк · стерео"
        }
    }
    pub(crate) fn enabled(&self, key: usize) -> bool {
        if self.close_after_job || self.close_window_after_job {
            return key == 27;
        }
        if let Some(picker) = &self.picker {
            return picker.enabled(key);
        }
        if key == 27 {
            return true;
        }
        if !self.visible(key) || self.matching {
            return false;
        }
        let midi = self.midi_output.is_some();
        match key {
            OUTPUT => !self.blind && !self.phase.busy() && !self.output_busy(),
            BUILTIN_BANK => {
                self.bank_choice_visible()
                    && !self.blind
                    && !self.phase.busy()
                    && !self.output_busy()
            }
            0x53 => true,
            13 => {
                !self.blind
                    && !self.output_busy()
                    && (self.levels.is_some() || midi && self.duration > 0 && self.midi_notes > 0)
            }
            0x26 => self.volume < 100 && (self.levels.is_some() || midi),
            0x28 => self.volume > 0 && (self.levels.is_some() || midi),
            0x25 | 0x24 => self.anchor > 0,
            0x27 | 0x23 => self.anchor < self.last_anchor(),
            _ if midi || self.levels.is_none() => false,
            0x57 => !self.blind,
            0x72 => self.player.is_some() && matches!(self.phase, Phase::Playing | Phase::Paused),
            0x73 => self.player.is_some() || self.output.pending(),
            _ => true,
        }
    }
    fn fail(&mut self, msg: String) {
        self.error = true;
        self.status = msg;
    }
    fn stop(&mut self) {
        self.output.cancel();
        self.retire_player();
        self.phase = if self.output.retiring() {
            Phase::Stopping
        } else {
            Phase::Stopped
        };
        self.frame = self.anchor;
    }
    fn pause_for_focus(&mut self) {
        // A replacement waiting for the old device's terminal join has not
        // started. Losing focus revokes that request instead of allowing it
        // to start later in an unfocused window. An already active audition
        // keeps its explicit resume path and never resumes on focus return.
        if self.output.pending() {
            self.output.cancel();
            self.advance();
            if self.player.is_none() {
                self.phase = if self.output.retiring() {
                    Phase::Stopping
                } else {
                    Phase::Stopped
                };
            }
        }
        if let Some(player) = &mut self.player {
            player.pause_for_focus();
        }
    }
    fn retire_player(&mut self) {
        if let Some(player) = self.player.take() {
            self.output.retire(self.output_generation, player);
        }
    }
    fn output_busy(&self) -> bool {
        self.player.is_some() || self.output.busy()
    }
    fn owned(&self) -> bool {
        self.job.is_some() || self.output_busy()
    }
    pub fn last_anchor(&self) -> u64 {
        if self.midi_output.is_some() {
            return self.duration.saturating_sub(1);
        }
        self.levels
            .map_or(0, |l| l.frames[0].min(l.frames[1]).saturating_sub(1))
    }
    fn length(&mut self) {
        if let Some(levels) = self.levels {
            self.duration = if self.blind {
                levels.longest()
            } else {
                levels.frames[usize::from(self.second)]
            };
            self.anchor = self.anchor.min(self.last_anchor());
            self.frame = self.anchor;
        }
    }
    fn choose(&mut self, project: &Project, bank: &Arc<Bank>) -> Result<(), String> {
        self.ensure_job_idle()?;
        self.stop();
        self.output_stamp = None;
        self.output_error_generation = 0;
        self.source = if self.edited {
            "Для игры"
        } else {
            "Исходник"
        }
        .into();
        self.levels = None;
        self.midi_notes = 0;
        self.duration = 0;
        let song = self.song(project).into_owned();
        self.bank_issue = pianino_preview::bank_issue(&song);
        let midi = self.midi_output.clone();
        if midi.is_none()
            && self.bank_selection == BankSelection::Requested
            && let Some(issue) = self.bank_issue
        {
            self.fail(format!("{issue}. Выберите штатный банк."));
            self.focus = BUILTIN_BANK;
            return Ok(());
        }
        let selection = self.bank_selection;
        let bank = bank.clone();
        self.start(Operation::SoundPreparation, move |cancel| {
            if let Some(target) = midi {
                let plan = MidiPlan::prepare(&song, target.source_port, target.channels, 100)?;
                if cancel.load(Ordering::Acquire) {
                    return Err(Failure::Cancelled);
                }
                return Ok(Done::MidiReady {
                    frames: midi_frames(&plan)?,
                    notes: plan.note_count(),
                });
            }
            compare::analyze_stereo_selected_bank(&song, &bank, cancel, selection)
                .map(Done::Measured)
                .map_err(|error| preview_failure(error, Reason::Preparation))
        })?;
        self.matching = true;
        Ok(())
    }
    fn ensure_idle(&self) -> Result<(), String> {
        self.ensure_job_idle()?;
        if self.output_busy() {
            Err("Дождитесь завершения предыдущего прослушивания".into())
        } else {
            Ok(())
        }
    }
    fn ensure_job_idle(&self) -> Result<(), String> {
        if self.job.is_some() || self.close_window_after_job || self.close_after_job {
            Err("Дождитесь завершения обработки звука".into())
        } else {
            Ok(())
        }
    }
    fn start(
        &mut self,
        operation: Operation,
        task: impl FnOnce(&AtomicBool) -> Result<Done, Failure> + Send + 'static,
    ) -> Result<(), String> {
        self.ensure_job_idle()?;
        let work = work::Job::spawn(task).map_err(|_| BUSY.to_string())?;
        self.job = Some(Pending { work, operation });
        Ok(())
    }
    fn listen(&mut self, project: &Project, bank: &Arc<Bank>, ci: bool) -> Result<(), String> {
        self.ensure_job_idle()?;
        let levels = self.levels.ok_or(AGAIN)?;
        let tone = self.tone();
        self.length();
        self.stop();
        let request = Listen {
            song: self.song(project).into_owned(),
            bank: bank.clone(),
            ci,
            duration: self.duration,
            anchor: self.anchor,
            tone,
            gain: levels.gains[usize::from(tone == Tone::Expressive)],
            bank_selection: self.bank_selection,
            route: crate::runtime::Route {
                endpoint: self.endpoint.clone(),
                profile: self.buffer_profile,
            },
        };
        self.output_error_generation = self.output.request(request)?;
        self.output_stamp = Some(ListenStamp {
            project: project.snapshot(),
            bank: bank.clone(),
            game: self.game.clone(),
        });
        self.output_summary = None;
        self.phase = Phase::Opening;
        if self.output.retiring() {
            self.status = "Завершаем предыдущий выход перед выбранным вариантом…".into();
        }
        Ok(())
    }
    fn target(&mut self) -> Result<(), String> {
        for n in 1..=999 {
            let p = if n == 1 {
                self.base.with_extension("wav")
            } else {
                let mut name = self
                    .base
                    .file_stem()
                    .ok_or("Нет имени исходного файла")?
                    .to_owned();
                name.push(format!("-{n}.wav"));
                self.base.with_file_name(name)
            };
            let mut partial = p.as_os_str().to_owned();
            partial.push(".partial");
            if Path::new(&partial)
                .try_exists()
                .map_err(|_| "Нет доступа к папке композиции")?
            {
                continue;
            }
            if !p
                .try_exists()
                .map_err(|_| "Нет доступа к папке композиции")?
            {
                self.file = p
                    .file_name()
                    .ok_or("Нет имени WAV")?
                    .to_string_lossy()
                    .into_owned();
                self.path = p;
                self.confirm = true;
                return Ok(());
            }
        }
        Err("Заняты все имена WAV рядом с композицией".into())
    }
    fn export(&mut self, project: &Project, bank: &Arc<Bank>) -> Result<(), String> {
        let levels = self.levels.ok_or(AGAIN)?;
        let tone = self.tone();
        let song = self.song(project).into_owned();
        let bank = bank.clone();
        let path = self.path.clone();
        let selection = self.bank_selection;
        self.start(Operation::SoundExport, move |cancel| {
            let preview = compare::plan_selected_bank(&song, &bank, levels, tone, selection)?;
            wav::export_stereo(&path, preview, cancel)
                .map_err(|error| preview_failure(error, Reason::Publication))?;
            Ok(Done::Saved)
        })?;
        self.confirm = false;
        self.exporting = true;
        Ok(())
    }
    fn flip(&mut self, swap: bool) {
        self.stop();
        if self.blind {
            self.second ^= self.swapped;
            self.status = if self.swapped {
                "A — выразительное, B — прежнее"
            } else {
                "A — прежнее, B — выразительное"
            }
            .into();
            self.swapped = false;
        } else {
            // Always start on A. Highlighting the previously named tone
            // would immediately give away the blind assignment.
            self.second = false;
            self.swapped = swap;
        }
        self.blind = !self.blind;
        self.length();
    }
    fn settle(&mut self, result: Result<Done, Failure>, cancelled: bool, operation: Operation) {
        self.advance();
        let exporting = self.exporting;
        self.matching = false;
        self.exporting = false;
        // Cancellation revokes prepared state, but cannot erase an actual
        // writer publication or a backend fault that has already happened.
        let result = if cancelled {
            match result {
                Ok(Done::Saved) => Ok(Done::Saved),
                Ok(Done::Outputs(Outputs {
                    failure: Some(message),
                    ..
                })) => Err(Failure::Fault(Detail {
                    message,
                    reason: Reason::OutputEnumeration,
                })),
                Ok(_) => Err(Failure::Cancelled),
                error => error,
            }
        } else {
            result
        };
        match result {
            Ok(Done::Measured(levels)) => {
                self.status.clear();
                self.levels = Some(levels);
                self.length();
                self.phase = Phase::Ready;
                if self.legacy_preview.is_some() {
                    self.status = format!(
                        "Прежняя громкость {}% и выбранный аудиовыход подготовлены. Нажмите «Применить».",
                        self.volume
                    );
                } else if self.bank_selection == BankSelection::Builtin {
                    self.status = "Штатный банк подготовлен. Выберите A/B для прослушивания или «Применить»; исходный MIDI сохранён.".into();
                }
            }
            Ok(Done::MidiReady { frames, notes }) => {
                self.duration = frames;
                self.midi_notes = notes;
                self.anchor = self.anchor.min(frames.saturating_sub(1));
                self.frame = self.anchor;
                self.phase = Phase::Ready;
                self.status =
                    "Выход и позиция подготовлены. «Применить», затем «Слушать» в студии".into();
            }
            Ok(Done::Outputs(items)) => {
                if items.failure.is_some() {
                    self.fault = Some(Fault {
                        operation,
                        reason: Reason::OutputEnumeration,
                    });
                }
                let mut picker = Picker::new(
                    items.audio,
                    &self.endpoint,
                    items.midi,
                    self.midi_output.as_ref(),
                    items.sources,
                );
                picker.remember = self.remember;
                picker.buffer_profile = self.buffer_profile;
                picker.legacy = self.legacy_preview.clone();
                self.picker = Some(picker);
                self.status = items.warning;
            }
            Ok(Done::Saved) => {
                self.exports += 1;
                self.status = if self.error {
                    format!(
                        "{} WAV сохранён рядом с композицией: {}.",
                        self.status, self.file
                    )
                } else {
                    format!("Сохранено рядом с композицией   ·   {}", self.file)
                };
            }
            Err(Failure::Cancelled) if !self.error => {
                self.status = if exporting {
                    "Экспорт отменён. Существующие файлы сохранены"
                } else {
                    "Подготовка звучания отменена. Настройки сохранены"
                }
                .into();
            }
            Err(Failure::Cancelled) => {}
            Err(Failure::Fault(Detail { message, reason })) => {
                self.fault = Some(Fault { operation, reason });
                self.fail(message);
            }
            Err(Failure::Panicked) => {
                self.fault = Some(Fault {
                    operation,
                    reason: Reason::WorkerPanic,
                });
                self.fail("Фоновая обработка звука аварийно прервалась".into());
            }
        }
    }
    fn cancel(&mut self) {
        if let Some(job) = &self.job {
            job.work.stop();
            if !self.error {
                self.status = if self.exporting {
                    "Отменяем экспорт…"
                } else {
                    "Отменяем подготовку звучания…"
                }
                .into();
            }
        }
    }
    fn timer_failed(&mut self) {
        self.stop();
        if let Some(job) = &self.job {
            job.work.stop();
        }
        // Keep the handle. A later input retries polling/timer setup;
        // final shutdown drains outside the window callback.
        if !self.error {
            self.fail("Не удалось запустить таймер окна".into());
        }
    }
    fn request_window_close(&mut self, ordinary: bool) -> bool {
        if !ordinary {
            return self.owned();
        }
        self.stop();
        if !self.owned() {
            return false;
        }
        self.advance();
        self.close_window_after_job |= ordinary;
        self.cancel();
        true
    }
    fn take_window_close(&mut self, updating: bool) -> bool {
        if self.owned() || updating {
            return false;
        }
        std::mem::take(&mut self.close_window_after_job)
    }
    fn window_close_posted(&mut self, posted: bool) {
        if !posted {
            self.close_window_after_job = true;
            if !self.error {
                self.fail("Не удалось отправить запрос закрытия окна".into());
            }
        }
    }
    fn poll(&mut self) {
        if let Some(result) = self.job.as_mut().and_then(|job| job.work.poll()) {
            let job = self
                .job
                .take()
                .expect("finished sound worker is still owned");
            self.settle(result, job.work.cancelled(), job.operation);
        }
        if let Some(player) = &self.player {
            let (phase, frame) = player.read();
            let summary = if self.output_summary.is_none() {
                player.output_summary().map(str::to_owned)
            } else {
                None
            };
            if self.phase != phase {
                self.advance();
            }
            self.phase = phase;
            self.frame = (self.anchor + frame).min(self.duration);
            if let Some(summary) = summary {
                self.output_summary = Some(summary);
            }
            if !phase.busy() {
                self.retire_player();
            }
        }
        self.output.poll();
        self.output_failures();
        if !self.output_busy() && matches!(self.phase, Phase::Stopping | Phase::Opening) {
            self.phase = Phase::Stopped;
        }
    }
    fn output_failures(&mut self) {
        for failed in self.output.take_failures() {
            let (reason, message) = match failed.error {
                crate::runtime::ShutdownError::Output(message) => (Reason::OutputStream, message),
                crate::runtime::ShutdownError::WorkerPanic => (
                    Reason::WorkerPanic,
                    "Прослушивание звучания аварийно завершилось.".into(),
                ),
            };
            self.output_faults.push(Fault {
                operation: Operation::SoundAudition,
                reason,
            });
            if failed.generation == self.output_error_generation {
                self.fail(message);
            }
        }
    }
    fn drain(&mut self) {
        self.stop();
        if let Some(mut job) = self.job.take()
            && let Some(result) = job.work.cancel_and_join()
        {
            self.settle(result, true, job.operation);
        }
        self.output.drain();
        self.output_failures();
    }
    pub(super) fn metric(&self, key: usize, master: u8) -> isize {
        match key {
            80 => self.open as isize,
            81 => self.matching as isize,
            82 => self.second as isize,
            83 => self.blind as isize,
            84 => self.anchor as isize,
            85 => self.phase as isize,
            86 => self.volume.into(),
            87 => self.confirm as isize,
            88 => self.exporting as isize,
            89 => self.error as isize,
            90 => self.exports as isize,
            91 => self.edited as isize,
            92 => (self.applied == Tone::Expressive) as isize,
            93 => master.into(),
            94 => self.duration as isize,
            95 => self.picker.as_ref().map_or(-1, |p| p.cursor as isize),
            96 => self.endpoint.is_some() as isize,
            97 => crate::runtime::selected_output().is_some() as isize,
            98 => self
                .midi_output
                .as_ref()
                .map_or(0, |target| target.channels.mask() as isize),
            99 => self.midi_notes as isize,
            982 => (self.bank_selection == BankSelection::Builtin) as isize,
            983 => self.bank_choice_visible() as isize,
            _ => -1,
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.drain();
    }
}

fn schedule(hwnd: Handle, s: &mut Panel) {
    // SAFETY: owned window timer. It never supplies an audio timestamp.
    unsafe {
        if s.job.is_some()
            || s.output.busy()
            || s.close_window_after_job
            || s.player.as_ref().is_some_and(|p| p.needs_poll(s.phase))
        {
            if SetTimer(hwnd, TIMER, 16, 0) == 0 {
                s.timer_failed();
            }
        } else {
            KillTimer(hwnd, TIMER);
        }
    }
}

pub(super) fn busy(app: &App) -> bool {
    app.sound.owned()
}

pub(super) fn blocks_transport(app: &App, key: usize, phase: Phase) -> bool {
    busy(app) && (key == 0 || key == 1 && matches!(phase, Phase::Paused | Phase::CountPaused))
}

/// This publication boundary runs after the actual Stop/Escape/edit intent.
/// Polling before a message may reap owners but must never start its successor.
pub(super) fn watch(hwnd: Handle, app: &mut App) {
    let relevant = app.sound.open || busy(app) || app.sound.close_window_after_job;
    if !relevant {
        return;
    }
    let permitted = app.sound.open
        && !app.sound.close_after_job
        && !app.sound.close_window_after_job
        && !app.player.read().0.busy()
        && !app.state.busy()
        && !app.loading.active()
        && !app.calibration.busy()
        && !source::busy(app)
        && !app.game.open
        && app.midi.step == 0
        && app.manual.is_none();
    let current = app
        .sound
        .output_stamp
        .as_ref()
        .is_some_and(|stamp| stamp.matches(app));
    if !current && app.sound.output_stamp.is_some() {
        // The retired owner may outlive the source too: revoke only its
        // presentation authority, retaining the real terminal diagnostic.
        app.sound.output_stamp = None;
        app.sound.output_error_generation = 0;
    }
    if (app.sound.player.is_some() || app.sound.output.pending()) && (!permitted || !current) {
        app.sound.stop();
        app.sound.output_stamp = None;
    }
    app.sound.poll();
    report_fault(app);
    finish_close(hwnd, app);
    if permitted
        && app.sound.open
        && app.sound.job.is_none()
        && let Some((generation, request)) = app.sound.output.take_ready()
    {
        // The earlier owner has joined before even constructing this player.
        // Creation does not open a device; only the explicit retained request
        // may enqueue its first run below.
        match Player::new(
            request.song,
            request.bank,
            request.ci,
            request.duration,
            None,
        ) {
            Ok(mut player) => {
                if let Err(reason) = player.set_bank_selection(request.bank_selection) {
                    app.sound.output.retire(generation, player);
                    app.sound.fault = Some(Fault {
                        operation: Operation::SoundPreparation,
                        reason: Reason::Preparation,
                    });
                    app.sound.fail(reason.into());
                } else {
                    player.audition_output = Some(request.route);
                    player.set_sound(request.tone, request.gain, request.anchor, request.duration);
                    player.set_volume(app.sound.volume);
                    player.action(0);
                    app.sound.output_generation = generation;
                    app.sound.phase = Phase::Opening;
                    app.sound.player = Some(player);
                    app.sound.status.clear();
                }
            }
            Err(reason) => {
                app.sound.fault = Some(Fault {
                    operation: Operation::SoundPreparation,
                    reason: Reason::Preparation,
                });
                app.sound.fail(reason);
            }
        }
        app.sound.advance();
    }
    report_fault(app);
    if !app.sound.open && app.sound.error {
        app.hud_error = Some(app.sound.status.clone());
    }
    schedule(hwnd, &mut app.sound);
}

fn report_fault(app: &mut App) {
    if let Some(fault) = app.sound.fault.take()
        && let Some(logger) = app.diagnostic.as_mut()
    {
        logger.record_failure(fault);
    }
    for fault in std::mem::take(&mut app.sound.output_faults) {
        if let Some(logger) = app.diagnostic.as_mut() {
            logger.record_failure(fault);
        }
    }
}

fn finish_close(hwnd: Handle, app: &mut App) {
    if app.sound.owned() {
        return;
    }
    if app.sound.close_after_job {
        app.sound.close_after_job = false;
        hide(hwnd, app);
    }
    if app.sound.take_window_close(update_owner::closing()) {
        if app.sound.error {
            app.hud_error = Some(app.sound.status.clone());
        }
        notice_bridge::observe(hwnd, app);
        // Replay ordinary close only after ownership has been joined. An
        // updater cancellation never creates this ordinary-close intent.
        let posted = unsafe { PostMessageW(hwnd, 0x10, 0, 0) != 0 };
        app.sound.window_close_posted(posted);
    }
}

pub(super) fn tick(hwnd: Handle, app: &mut App) {
    if app.sound.open || busy(app) || app.sound.close_window_after_job {
        app.sound.poll();
        report_fault(app);
        finish_close(hwnd, app);
        schedule(hwnd, &mut app.sound);
        invalidate(hwnd);
    }
}

/// The message loop has ended: this is the only blocking sound join.
/// The second cleanup call is harmless because ownership is consumed once.
pub(super) fn drain_on_shutdown(app: &mut App) {
    app.sound.drain();
    report_fault(app);
    if app.sound.error {
        app.hud_error = Some(app.sound.status.clone());
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> i32;
}

pub(super) const RETURN_FOR_SOUND: &str =
    "Для изменения звучания сначала вернитесь к сохранённому разбору";

pub(super) fn review_allows_sound(training: Option<&Training>) -> bool {
    training.is_none_or(|t| !t.is_saved_clip_active())
}

pub(super) fn open(hwnd: Handle, app: &mut App) {
    if app.sound.ensure_idle().is_err()
        || !source::external_available(app)
        || app.book.open
        || app.pressed.is_some()
        || app.calibration.active()
    {
        return;
    }
    if !review_allows_sound(app.practice.as_ref()) {
        if let Some(training) = &mut app.practice {
            training.notice = Some(RETURN_FOR_SOUND);
            training.reviews.status = RETURN_FOR_SOUND.into();
        }
        invalidate(hwnd);
        return;
    }
    app.sound.source_return = None;
    app.layer.hide();
    app.hover = None;
    app.shifts = 0;
    let settings = app.desktop.snapshot();
    let midi = app.player.midi_output().cloned();
    let (phase, position) = app.player.read();
    let anchor = if midi.is_some() && phase == Phase::Ready {
        position
    } else {
        0
    };
    let s = &mut app.sound;
    s.game = app.game.active.clone();
    s.restore(
        app.player.volume(),
        midi,
        anchor,
        app.player.bank_selection(),
    );
    s.output_summary = app.player.output_summary().map(str::to_owned);
    if let Err(e) = s.choose(&app.book.project, &app.bank) {
        s.fail(e);
    }
    match settings {
        Ok(snapshot) => s.settings_snapshot = snapshot,
        Err(error) => s.fail(error),
    }
    schedule(hwnd, s);
    invalidate(hwnd);
}
/// P01 temporarily owns the surface while the exact E07 view remains in Book.
/// Its existing close/join path is the only place that may restore this token.
pub(super) fn open_from_source(hwnd: Handle, app: &mut App) -> Result<(), String> {
    if !app.book.open || !app.book.streams || app.sound.open || !source::external_available(app) {
        return Err("Завершите прослушивание перед переходом к звучанию.".into());
    }
    let source = SourceReturn::capture(app);
    app.book.open = false;
    open(hwnd, app);
    if app.sound.open {
        app.sound.source_return = Some(source);
        Ok(())
    } else {
        app.book.open = true;
        Err("Звучание сейчас недоступно. Текущий источник и выбранное событие сохранены.".into())
    }
}
pub(super) fn pause(hwnd: Handle, app: &mut App) {
    app.sound.pause_for_focus();
    schedule(hwnd, &mut app.sound);
}
pub(super) fn closing(hwnd: Handle, app: &mut App) -> bool {
    app.sound.poll();
    report_fault(app);
    if app.sound.request_window_close(!update_owner::closing()) {
        schedule(hwnd, &mut app.sound);
        return true;
    }
    false
}
fn close(hwnd: Handle, app: &mut App) {
    app.sound.poll();
    report_fault(app);
    app.sound.stop();
    if app.sound.owned() {
        app.sound.close_after_job = true;
        app.sound.cancel();
        schedule(hwnd, &mut app.sound);
        return;
    }
    hide(hwnd, app);
}
fn hide(hwnd: Handle, app: &mut App) {
    let source_return = app.sound.source_return.take();
    let notice = source_return
        .as_ref()
        .filter(|source| app.sound.error || app.sound.exports > source.exports)
        .map(|_| (app.sound.status.clone(), app.sound.error));
    let s = &mut app.sound;
    if s.error {
        app.hud_error = Some(s.status.clone());
    }
    s.advance();
    s.stop();
    s.levels = None;
    s.picker = None;
    s.legacy_preview = None;
    s.open = false;
    s.game = None;
    s.matching = false;
    schedule(hwnd, s);
    if source_return.is_some_and(|source| source.matches(app)) {
        app.book.open = true;
        if let Some((message, error)) = notice {
            app.book.export_note = Some(message);
            app.book.error = error;
        }
    }
    sync_layer(hwnd, app);
}

// The training chart and played score stay attached to the edited notes.
// Switching sound must not erase a review or silently accept a pending edit.
fn apply(app: &mut App) -> Result<(), String> {
    if app.sound.output_busy() {
        return Err(
            "Остановите прослушивание и дождитесь освобождения выхода перед применением.".into(),
        );
    }
    if !review_allows_sound(app.practice.as_ref()) {
        return Err(RETURN_FOR_SOUND.into());
    }
    if app.player.read().0.busy() {
        return Err("Остановите прослушивание перед применением звучания".into());
    }
    let s = &app.sound;
    if let Some(source) = &s.legacy_preview {
        source.verify()?;
    }
    if let Some(target) = &s.midi_output {
        if app.practice.is_some() || app.manual.is_some() || app.midi.input_active() {
            return Err("Завершите игру и приём MIDI перед выбором MIDI-выхода".into());
        }
        let song = s.song(&app.book.project);
        let plan = MidiPlan::prepare(&song, target.source_port, target.channels, 100)?;
        let frames = midi_frames(&plan)?;
        if s.anchor >= frames {
            return Err("Позиция за пределами выбранной MIDI-композиции".into());
        }
        let position_us = u64::try_from(u128::from(s.anchor) * 1_000_000 / u128::from(RATE))
            .map_err(|_| "Позиция MIDI слишком велика")?;
        let _prepared_state = plan.seed(position_us)?;
        let mut next = Player::new(
            song.clone().into_owned(),
            app.bank.clone(),
            app.ci,
            frames,
            None,
        )
        .map_err(|_| BUSY)?;
        next.set_sound(s.tone(), 1., 0, frames);
        next.rehearse = app.player.rehearse;
        next.set_midi_output(Some(target.clone()))?;
        if s.anchor != 0 {
            next.cue(s.anchor)?;
        }
        next.set_volume(s.volume);
        let chart = Chart::new(&song);
        // This commits a prepared route, not an opened device. The usual
        // Studio Start creates the only worker generation permitted to send.
        app.chart = chart;
        app.player = next;
        app.duration = frames;
        app.frame = s.anchor;
        app.state = Phase::Ready;
        app.overlay = canvas::overlay::Storage::default();
        let s = &mut app.sound;
        s.applied = s.tone();
        s.play_version = s.edited;
        if !s.edited {
            app.game.active = None;
        }
        return Ok(());
    }
    let levels = s.levels.ok_or(AGAIN)?;
    let tone = s.tone();
    let i = usize::from(tone == Tone::Expressive);
    // Complete every fallible preparation before committing settings or
    // mutating the active score/player. A refused save retains both drafts.
    enum Prepared {
        Training {
            frames: u64,
            pending_frames: Option<u64>,
            gain: f32,
        },
        Ordinary {
            next: Box<Player>,
            chart: Chart,
            frames: u64,
        },
    }
    let prepared = if let Some(t) = &app.practice {
        let length = |song: &Song| {
            Preview::prepare_selected_bank(song, &app.bank, 100, None, None, tone, s.bank_selection)
                .map(|p| p.status().duration)
                .map_err(|_| AGAIN)
        };
        let frames = length(&t.song)?;
        let pending_frames = app
            .pending
            .as_ref()
            .map(|_| length(app.book.project.song()))
            .transpose()?;
        let gain = if s.edited && app.pending.is_none() {
            levels.gains[i]
        } else {
            1.
        };
        Prepared::Training {
            frames,
            pending_frames,
            gain,
        }
    } else {
        let frames = levels.frames[i];
        let song = s.song(&app.book.project);
        let mut next = Player::new(
            song.clone().into_owned(),
            app.bank.clone(),
            app.ci,
            frames,
            None,
        )
        .map_err(|_| BUSY)?;
        next.rehearse = app.player.rehearse;
        next.set_bank_selection(s.bank_selection)?;
        next.set_sound(tone, levels.gains[i], 0, frames);
        Prepared::Ordinary {
            next: Box::new(next),
            chart: Chart::new(&song),
            frames,
        }
    };
    if let Some(source) = &s.legacy_preview {
        source.verify()?;
    }
    if s.remember {
        app.desktop.save_preview(
            crate::desktop_settings::Preview {
                endpoint: s.endpoint.clone(),
                volume: s.volume,
                buffer_profile: s.buffer_profile,
            },
            s.settings_snapshot.as_ref(),
            s.legacy_preview.as_ref(),
        )?;
    }
    match prepared {
        Prepared::Training {
            frames,
            pending_frames,
            gain,
        } => {
            if let Some(frames) = pending_frames
                && let Some(take) = &mut app.pending
            {
                take.retone(tone, frames);
            }
            let t = app
                .practice
                .as_mut()
                .expect("prepared training remains owned by this thread");
            t.length = frames;
            app.player.set_bank_selection(s.bank_selection)?;
            app.player.set_sound(tone, gain, 0, frames);
            app.duration = scaled_frame(frames, t.session.speed());
        }
        Prepared::Ordinary {
            next,
            chart,
            frames,
        } => {
            app.chart = chart;
            app.player = *next;
            app.duration = frames;
            app.frame = 0;
            app.state = Phase::Ready;
            app.overlay = canvas::overlay::Storage::default();
        }
    }
    let s = &mut app.sound;
    crate::runtime::select_route(crate::runtime::Route {
        endpoint: s.endpoint.clone(),
        profile: s.buffer_profile,
    });
    app.player.set_volume(s.volume);
    s.applied = tone;
    s.play_version = s.edited;
    if !s.edited {
        app.game.active = None;
    }
    Ok(())
}
fn key(hwnd: Handle, app: &mut App, key: usize) -> Result<(), String> {
    let s = &mut app.sound;
    if let Some(p) = &mut s.picker {
        if key == 9 {
            p.next_focus();
            return Ok(());
        }
        match key {
            27 => {
                s.picker = None;
                s.status.clear();
                s.error = false;
            }
            LEGACY_PREVIEW if p.midi().is_none() => {
                if let Some(path) = document::pick_legacy_preview(hwnd, app.ci)? {
                    let source = crate::desktop_settings::legacy::Review::load(&path)?;
                    p.legacy = Some(source);
                    p.remember = true;
                    s.error = false;
                    s.status = "Выберите текущий аудиовыход; прежнее имя не определяет устройство. Затем «Выбрать» и «Применить».".into();
                }
            }
            REMEMBER | 0x52 if p.midi().is_none() => p.remember = !p.remember,
            BUFFER_PROFILE | 0x4c if p.midi().is_none() => p.toggle_buffer_profile(),
            0x25 | 0x26 => p.select_row(p.cursor.saturating_sub(1)),
            0x27 | 0x28 => p.select_row(p.cursor + 1),
            midi::SOURCE_PREVIOUS => p.move_source(false),
            midi::SOURCE_NEXT => p.move_source(true),
            midi::CHANNEL..=0x71f => p.toggle_channel((key - midi::CHANNEL) as u8)?,
            13 => {
                let target = p.target()?;
                let legacy = if target.is_none() {
                    p.legacy.clone()
                } else {
                    None
                };
                if let Some(source) = &legacy {
                    source.verify()?;
                }
                let refresh = s.midi_output.is_some() || target.is_some();
                let label = &p.row().label;
                if let midi::Destination::Audio(endpoint) = &p.row().destination {
                    if s.endpoint != *endpoint || s.buffer_profile != p.buffer_profile {
                        s.output_summary = None;
                    }
                    s.endpoint = endpoint.clone();
                    s.buffer_profile = p.buffer_profile;
                }
                s.remember = target.is_none() && p.remember;
                if let Some(source) = &legacy {
                    s.volume = source.preferences().volume;
                }
                s.legacy_preview = legacy;
                s.status = if let Some(target) = &target {
                    format!(
                        "Черновик · {label} · порт {} · {} нот · «Применить», затем «Слушать»",
                        target.source_port,
                        p.note_count(),
                    )
                } else if s.legacy_preview.is_some() {
                    format!(
                        "Прежняя громкость {}% → {label}. «Применить» {} настройки; звук не запускается",
                        s.volume,
                        if s.remember {
                            "сохранит"
                        } else {
                            "изменит только временные"
                        }
                    )
                } else if s.remember {
                    format!(
                        "Черновик · {} · «Применить» сохранит выход, профиль и громкость",
                        s.buffer_profile.label()
                    )
                } else {
                    format!(
                        "Черновик · {label} · {} · для этого сеанса",
                        s.buffer_profile.label()
                    )
                };
                s.midi_output = target;
                s.picker = None;
                if refresh {
                    s.choose(&app.book.project, &app.bank)?;
                }
            }
            _ => {}
        }
        return Ok(());
    }
    if s.exporting {
        if key == 27 {
            s.cancel();
        }
        return Ok(());
    }
    if s.confirm {
        match key {
            27 => {
                s.confirm = false;
                s.status.clear();
            }
            13 => s.export(&app.book.project, &app.bank)?,
            _ => {}
        }
        return Ok(());
    }
    if key == 9 {
        let mut order = vec![
            0x53,
            BUILTIN_BANK,
            0x48,
            0x41,
            0x42,
            0x72,
            0x73,
            0x25,
            0x27,
            0x28,
            0x26,
            27,
            0x57,
            OUTPUT,
            13,
        ];
        order.retain(|&key| s.enabled(key));
        if !order.is_empty() {
            let next = order
                .iter()
                .position(|&key| key == s.focus)
                .map_or(0, |index| (index + 1) % order.len());
            s.focus = order[next];
        }
        return Ok(());
    }
    if key == 27 {
        close(hwnd, app);
        return Ok(());
    }
    if !s.enabled(key) {
        return Ok(());
    }
    s.error = false;
    s.status.clear();
    match key {
        OUTPUT if !s.phase.busy() => {
            let ci = app.ci;
            let sources = midi::sources(&s.song(&app.book.project));
            s.start(Operation::SoundOutputs, move |cancel| {
                if ci {
                    return Ok(Done::Outputs(Outputs {
                        audio: vec![
                            ("fixture-a".into(), "Наушники · USB".into()),
                            ("fixture-b".into(), "Мониторы · USB".into()),
                        ],
                        midi: vec![
                            winmm::Port::diagnostic(0, 0xffff).map_err(output_failure)?,
                            winmm::Port::diagnostic(1, 0x00ff).map_err(output_failure)?,
                        ],
                        sources,
                        warning: "CI: диагностические выходы. Физический MIDI-порт не открывается"
                            .into(),
                        failure: None,
                    }));
                }
                let audio = pianino_output::wasapi::Wasapi::active_endpoints();
                if cancel.load(Ordering::Acquire) {
                    return Err(match audio {
                        Err(message) => output_failure(message),
                        Ok(_) => Failure::Cancelled,
                    });
                }
                let midi = winmm::ports();
                let mut warning = [audio.as_ref().err(), midi.as_ref().err()]
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(". ");
                let failure = (!warning.is_empty()).then(|| warning.clone());
                if warning.is_empty() && midi.as_ref().is_ok_and(Vec::is_empty) {
                    warning =
                        "MIDI-выходы не найдены. Подключите устройство и заново откройте список"
                            .into();
                }
                Ok(Done::Outputs(Outputs {
                    audio: audio.unwrap_or_default(),
                    midi: midi.unwrap_or_default(),
                    sources,
                    warning,
                    failure,
                }))
            })?;
            s.matching = true;
            s.status = "Ищем доступные выходы Windows…".into();
        }
        0x41 | 0x42 => {
            s.stop();
            s.second = key == 0x42;
            s.listen(&app.book.project, &app.bank, app.ci)?;
        }
        0x53 => {
            s.edited = !s.edited;
            s.bank_selection = BankSelection::Requested;
            s.choose(&app.book.project, &app.bank)?;
        }
        BUILTIN_BANK => {
            s.bank_selection = if s.bank_selection == BankSelection::Requested {
                BankSelection::Builtin
            } else {
                BankSelection::Requested
            };
            s.choose(&app.book.project, &app.bank)?;
        }
        0x48 => s.flip(RandomState::new().hash_one(s.anchor) & 1 != 0),
        0x25 | 0x27 | 0x24 | 0x23 => {
            s.stop();
            let step = u64::from(RATE) * 5;
            let last = s.last_anchor();
            s.anchor = match key {
                0x25 => s.anchor.saturating_sub(step),
                0x27 => (s.anchor + step).min(last),
                0x24 => 0,
                _ => last.saturating_sub(step),
            };
            s.frame = s.anchor;
        }
        0x26 | 0x28 => {
            s.volume = if key == 0x26 {
                s.volume.saturating_add(5).min(100)
            } else {
                s.volume.saturating_sub(5)
            };
            if let Some(p) = &s.player {
                p.set_volume(s.volume);
            }
        }
        0x72 => {
            if let Some(p) = &mut s.player {
                p.action(1);
            }
        }
        0x73 => s.stop(),
        0x57 if !s.blind => {
            s.stop();
            s.target()?;
        }
        13 if !s.blind => {
            let previous_output = crate::runtime::selected_route();
            apply(app)?;
            close(hwnd, app);
            // Only the next training snapshot can use the newly selected
            // route. A saved profile for the previous endpoint stays on disk.
            if previous_output != crate::runtime::selected_route() {
                calibrate::reload(hwnd, app);
            }
            refresh(hwnd, app);
            caption(hwnd, app);
        }
        _ => {}
    }
    Ok(())
}
pub(super) fn command(hwnd: Handle, app: &mut App, k: usize) {
    app.sound.poll();
    report_fault(app);
    finish_close(hwnd, app);
    if !app.sound.open {
        return;
    }
    if k != 9 {
        app.sound.advance();
    }
    if let Err(e) = key(hwnd, app, k) {
        app.sound.fail(e);
    }
    report_fault(app);
    finish_close(hwnd, app);
    schedule(hwnd, &mut app.sound);
    invalidate(hwnd);
}

pub(super) fn keyboard(hwnd: Handle, app: &mut App, key: usize) {
    if let Some(picker) = &mut app.sound.picker
        && (midi::CHANNEL..midi::CHANNEL + 16).contains(&picker.focus)
        && matches!(key, 0x25..=0x28)
    {
        let channel = (picker.focus - midi::CHANNEL) as i32;
        let step = match key {
            0x25 => -1,
            0x26 => -8,
            0x27 => 1,
            _ => 8,
        };
        let next = channel + step;
        if (0..16).contains(&next) && picker.available_channel(next as u8) {
            picker.focus = midi::CHANNEL + next as usize;
        }
        invalidate(hwnd);
        return;
    }
    let key = if key == 13 && !app.sound.confirm && !app.sound.exporting {
        app.sound
            .picker
            .as_ref()
            .map_or(app.sound.focus, |p| p.focus)
    } else {
        key
    };
    command(hwnd, app, key);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_review_sound_changes_wait_for_return_even_before_start_or_after_finish() {
        let (mut training, project) = crate::training::saved_clip_fixture();
        assert!(review_allows_sound(Some(&training)));
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let mut chart = Chart::new(&training.song);
        let (visit, _) = training
            .commit_saved_clip(prepared, &project, &mut chart)
            .unwrap();
        assert!(!training.active);
        assert!(!review_allows_sound(Some(&training)));
        training.desk.as_mut().unwrap().page = crate::desk::Page::Playing;
        assert!(!review_allows_sound(Some(&training)));
        training.exit_saved_clip(visit, &project).unwrap();
        assert!(review_allows_sound(Some(&training)));
    }

    #[test]
    fn instantaneous_midi_still_has_a_startable_player_frame() {
        let bytes =
            b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x50\0\x80\x3c\0\0\xff\x2f\0";
        let song = pianino_midi::parse(bytes).unwrap();
        let plan = MidiPlan::prepare(
            &song,
            0,
            pianino_output::midi_output::Channels::new(1).unwrap(),
            100,
        )
        .unwrap();
        assert_eq!(plan.duration_us(), 0);
        assert_eq!(plan.note_count(), 1);
        assert_eq!(midi_frames(&plan).unwrap(), 1);
        assert!(plan.seed(0).is_ok());
    }

    #[test]
    fn blind_shuffle_never_gives_away_the_previous_choice_or_tail() {
        for swap in [false, true] {
            for previous in [false, true] {
                let mut s = Panel::new("dusk.mid".into());
                s.second = previous;
                s.levels = Some(Levels {
                    gains: [1., 0.81],
                    frames: [100, 200],
                });
                s.flip(swap);
                assert!(s.blind && !s.second);
                assert_eq!(s.duration, 200);
                let a = s.tone();
                s.second = true;
                let b = s.tone();
                assert_ne!(a, b);
                s.flip(false);
                assert!(!s.blind);
                assert_eq!(s.tone(), b);
                assert_eq!(s.duration, if b == Tone::Classic { 100 } else { 200 });
            }
        }
    }
}
