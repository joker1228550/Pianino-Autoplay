//! One reader owns a captured request. Cancellation keeps its task until it
//! drains, so repeated opens cannot create concurrent document decoders.
use super::*;
use crate::{
    diagnostics::faults::{Fault, Operation, Reason},
    library::{Library, Song},
    notes::loading::{self as reader, selection},
    session::Choice,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
};

#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> i32;
}

#[cfg(test)]
#[path = "loading/lifetime_tests.rs"]
mod lifetime_tests;

const TIMER: usize = 58;
const OPENING: &str = "Открываем композицию… Esc — отмена.";
const CANCELLING: &str = "Отменяем открытие. Дожидаемся завершения чтения…";
const CHANGED: &str = "Студия изменилась. Откройте композицию ещё раз.";

pub(in crate::win) struct Startup {
    pub path: PathBuf,
    pub training: Option<source::StartupTraining>,
}

struct Guard {
    project: pianino_midi::ProjectSnapshot,
    editor: Option<crate::notes::writing::EditorRevision>,
    link: Option<(crate::library::Id, [u8; 32])>,
    assist: Option<source::AssistStamp>,
}
impl Guard {
    fn capture(app: &App) -> Self {
        let project = &app.book.project;
        Self {
            // Retain every immutable document owner, including edited views.
            // Equal revision numbers and archive addresses are not sufficient
            // to distinguish independently edited sibling documents.
            project: project.snapshot(),
            editor: app
                .book
                .text
                .as_ref()
                .map(|editor| editor.semantic_revision()),
            link: app.music_link,
            assist: app
                .practice
                .as_ref()
                .map(|training| source::AssistStamp::capture(training, app.keyboard)),
        }
    }
    fn matches(&self, app: &App) -> bool {
        self.matches_context(
            &app.book.project,
            app.book
                .text
                .as_ref()
                .map(|editor| editor.semantic_revision()),
            app.music_link,
            app.practice
                .as_ref()
                .map(|training| source::AssistStamp::capture(training, app.keyboard))
                .as_ref(),
        )
    }

    fn matches_context(
        &self,
        project: &pianino_midi::Project,
        editor: Option<crate::notes::writing::EditorRevision>,
        link: Option<(crate::library::Id, [u8; 32])>,
        assist: Option<&source::AssistStamp>,
    ) -> bool {
        self.project.matches(project)
            && self.editor == editor
            && self.link == link
            && self.assist.as_ref() == assist
    }
}
enum Destination {
    Document,
    Recovery {
        bytes: Arc<[u8]>,
    },
    Library {
        song: Song,
        accepted: Option<[u8; 32]>,
        performance: Option<workspace::Mode>,
    },
    Startup,
    Catalog {
        directory: PathBuf,
        song: Song,
    },
    Session {
        directory: PathBuf,
        choice: Choice,
        owner: music::resume::Access,
    },
}
impl Destination {
    fn kind(&self) -> usize {
        match self {
            Self::Document => 1,
            Self::Library { .. } => 2,
            Self::Startup => 3,
            Self::Catalog { .. } => 4,
            Self::Session { .. } => 5,
            Self::Recovery { .. } => 6,
        }
    }
}
struct Pending {
    epoch: u64,
    before: Guard,
    destination: Destination,
}
struct Ready {
    snapshot: selection::Snapshot,
    prepared: Option<source::PreparedDocument>,
    imported: Option<crate::midi_import_settings::Applied>,
}
#[derive(Default)]
struct Hold {
    reached: AtomicBool,
    released: AtomicBool,
}

#[derive(Default)]
pub(crate) struct Loading {
    epoch: u64,
    queued_startup: bool,
    task: Option<reader::Task<Ready>>,
    pending: Option<Pending>,
    installed: usize,
    cancelled: usize,
    failed: usize,
    kind: usize,
    terminal: usize,
    phase: Arc<AtomicUsize>,
    hold: Option<Arc<Hold>>,
    close_after_drain: bool,
    failure_checkpoint: Arc<AtomicU8>,
    failure_reason: Reason,
}
impl Loading {
    pub(in crate::win) fn for_startup() -> Self {
        Self {
            queued_startup: true,
            kind: 3,
            ..Self::default()
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.queued_startup || self.pending.is_some() || self.task.is_some()
    }
    pub(crate) fn status(&self) -> Option<&'static str> {
        if self.queued_startup || self.pending.is_some() {
            Some(OPENING)
        } else {
            self.task.as_ref().map(|_| CANCELLING)
        }
    }
    pub(crate) fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        let was_queued = std::mem::take(&mut self.queued_startup);
        if self.pending.take().is_some() || was_queued {
            self.terminal = 2;
        }
        if let Some(task) = &self.task {
            task.cancel();
        }
    }

    fn cancel(&mut self) -> bool {
        let requested = self.queued_startup || self.pending.is_some();
        self.invalidate();
        if requested {
            self.cancelled += 1;
        }
        requested
    }

    fn request_close(&mut self, ordinary: bool) -> bool {
        if self.task.is_none() {
            return false;
        }
        // An updater refusal is never transformed into a later ordinary
        // close. A separately received user close remains owned until join.
        self.close_after_drain |= ordinary;
        true
    }

    fn take_window_close(&mut self, updater_closing: bool) -> bool {
        !updater_closing && self.task.is_none() && std::mem::take(&mut self.close_after_drain)
    }

    fn poll(&mut self) -> Option<(Option<Pending>, Result<Ready, reader::OperationError>)> {
        let task = self.task.as_mut()?;
        let result = task.poll_typed()?;
        self.failure_reason = if task.panicked() {
            Reason::WorkerPanic
        } else {
            Reason::decode(self.failure_checkpoint.load(Ordering::Acquire)).unwrap_or_default()
        };
        self.task = None;
        self.hold = None;
        Some((self.pending.take(), result))
    }

    /// This owner outlives its HWND. AppOwner calls it only after the native
    /// callback and message pump have unwound, including unexpected destroy.
    fn drain(&mut self) -> Option<reader::OperationError> {
        self.invalidate();
        self.close_after_drain = false;
        let result = self.task.take().and_then(|mut task| {
            let result = task.cancel_and_join();
            self.failure_reason = if task.panicked() {
                Reason::WorkerPanic
            } else {
                Reason::decode(self.failure_checkpoint.load(Ordering::Acquire)).unwrap_or_default()
            };
            result
        });
        self.hold = None;
        result.and_then(Result::err)
    }

    fn fault(&self) -> Option<Fault> {
        Some(Fault {
            operation: Operation::decode(u8::try_from(self.kind).ok()?)?,
            reason: self.failure_reason,
        })
    }

    fn drain_logged(
        &mut self,
        logger: Option<&mut crate::diagnostics::Logger>,
    ) -> Option<reader::OperationError> {
        let result = self.drain();
        if matches!(result, Some(reader::OperationError::Fault(_)))
            && let Some(fault) = self.fault()
            && let Some(logger) = logger
        {
            logger.record_failure(fault);
        }
        result
    }
}

pub(in crate::win) fn drain_on_shutdown(app: &mut App) {
    if let Some(reader::OperationError::Fault(error)) =
        app.loading.drain_logged(app.diagnostic.as_mut())
    {
        app.loading.failed += 1;
        app.loading.terminal = 3;
        // No HWND/modal interaction during teardown. The ordinary close path
        // already reports failures before replay; a forced shutdown still
        // retains the actual outcome while all other App owners are drained.
        app.hud_error = Some(error);
    }
}

fn retain_failure(app: &mut App) {
    if let Some(fault) = app.loading.fault()
        && let Some(logger) = app.diagnostic.as_mut()
    {
        logger.record_failure(fault);
    }
}

pub(super) fn document(hwnd: Handle, app: &mut App, path: PathBuf) -> Result<(), String> {
    start(
        hwnd,
        app,
        selection::Request::File {
            path,
            library: false,
        },
        Destination::Document,
        None,
    )
}
pub(in crate::win) fn verified(
    hwnd: Handle,
    app: &mut App,
    path: PathBuf,
    digest: [u8; 32],
) -> Result<(), String> {
    start(
        hwnd,
        app,
        selection::Request::VerifiedFile { path, digest },
        Destination::Document,
        None,
    )
}
pub(in crate::win) fn recovered(
    hwnd: Handle,
    app: &mut App,
    path: PathBuf,
    bytes: Vec<u8>,
    digest: [u8; 32],
) -> Result<(), String> {
    let bytes: Arc<[u8]> = bytes.into();
    start(
        hwnd,
        app,
        selection::Request::VerifiedRecovery {
            path,
            bytes: bytes.clone(),
            digest,
        },
        Destination::Recovery { bytes },
        None,
    )
}
pub(in crate::win) fn startup(hwnd: Handle, app: &mut App, request: Startup) {
    // CreateWindow/ShowWindow can dispatch messages before the normal pump.
    // A close/cancel in that interval must not restart the queued request.
    if !std::mem::take(&mut app.loading.queued_startup) {
        return;
    }
    if let Err(error) = start(
        hwnd,
        app,
        selection::Request::File {
            path: request.path,
            library: false,
        },
        Destination::Startup,
        request.training,
    ) {
        app.loading.kind = 3;
        app.loading.terminal = 3;
        app.loading.failed += 1;
        failed(hwnd, app, error);
        invalidate(hwnd);
    }
}
pub(in crate::win) fn library(
    hwnd: Handle,
    app: &mut App,
    song: Song,
    accepted: Option<[u8; 32]>,
    performance: Option<workspace::Mode>,
) -> Result<(), String> {
    let training = app
        .practice
        .as_ref()
        .map(|current| source::assist_options(current, app.keyboard));
    start(
        hwnd,
        app,
        selection::Request::File {
            path: song.path.clone(),
            library: true,
        },
        Destination::Library {
            song,
            accepted,
            performance,
        },
        training,
    )
}
pub(in crate::win) fn catalog(
    hwnd: Handle,
    app: &mut App,
    library: Library,
    song: Song,
) -> Result<(), String> {
    let directory = library.directory().to_owned();
    start(
        hwnd,
        app,
        selection::Request::Saved {
            library,
            song: song.clone(),
        },
        Destination::Catalog { directory, song },
        None,
    )
}
pub(in crate::win) fn session(
    hwnd: Handle,
    app: &mut App,
    directory: PathBuf,
    choice: Choice,
    owner: music::resume::Access,
) -> Result<(), String> {
    if !music::resume::matches_session(app, owner, &directory, choice) {
        return Err("Показанный сеанс изменился. Откройте его ещё раз.".into());
    }
    start(
        hwnd,
        app,
        selection::Request::Session {
            directory: directory.clone(),
            choice,
        },
        Destination::Session {
            directory,
            choice,
            owner,
        },
        None,
    )
}
fn start(
    hwnd: Handle,
    app: &mut App,
    request: selection::Request,
    destination: Destination,
    training: Option<source::StartupTraining>,
) -> Result<(), String> {
    if app.loading.task.is_some() {
        return Err("Предыдущее чтение ещё завершается. Попробуйте снова.".into());
    }
    ready_for(app, &destination)?;
    let before = Guard::capture(app);
    let confirmed = match &destination {
        Destination::Library { song, accepted, .. } => Some((song.digest, *accepted)),
        _ => None,
    };
    let bank = Arc::clone(&app.bank);
    let tone = app.sound.applied;
    // Freeze defaults with the request, before a worker can read/decode it.
    // The reader applies them only to a raw local File request.
    let import_settings = midi_import_settings::defaults(app.ci);
    let kind = destination.kind();
    // Only this CI process can choose the small file held after real decode.
    // No window message provides a pointer or a filesystem path.
    let pause_name = app
        .ci
        .then(|| std::env::var_os("PIANINO_PAUSE_LOCAL_LOAD"))
        .flatten();
    let hold = pause_name.as_ref().map(|_| Arc::new(Hold::default()));
    let worker_hold = hold.clone();
    let phase = Arc::new(AtomicUsize::new(1));
    let worker_phase = phase.clone();
    let failure_checkpoint = Arc::new(AtomicU8::new(Reason::ReadOrDecode as u8));
    let worker_checkpoint = Arc::clone(&failure_checkpoint);
    // SAFETY: an owned timer with no callback or borrowed pointer.
    if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
        return Err("Не удалось начать открытие композиции.".into());
    }
    let task = match reader::Task::spawn_typed(move |cancel| {
        let (snapshot, imported) = request.read_with_import_typed(import_settings, cancel)?;
        worker_phase.store(2, Ordering::Release);
        worker_checkpoint.store(Reason::Preparation as u8, Ordering::Release);
        if let (Some(hold), Some(name)) = (worker_hold, pause_name)
            && snapshot.path.file_name() == Some(name.as_os_str())
        {
            hold.reached.store(true, Ordering::Release);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while !hold.released.load(Ordering::Acquire) {
                reader::check_typed(cancel)?;
                if std::time::Instant::now() >= deadline {
                    return Err("Истекло ожидание тестового чтения композиции.".into());
                }
                std::thread::park_timeout(std::time::Duration::from_millis(2));
            }
        }
        let needs_confirmation = confirmed.is_some_and(|(original, accepted)| {
            snapshot.loaded.digest != original && accepted != Some(snapshot.loaded.digest)
        });
        let prepared = match &snapshot.loaded.input {
            Input::Score(book) if !needs_confirmation => Some(
                source::PreparedDocument::with_training(&book.project, bank, tone, training)?,
            ),
            Input::Draft(_) if training.is_some() => {
                return Err(
                    "Сначала создайте партию из черновика, затем начните тренировку".into(),
                );
            }
            Input::Score(_) | Input::Draft(_) => None,
        };
        reader::check_typed(cancel)?;
        worker_checkpoint.store(Reason::SourceVerification as u8, Ordering::Release);
        snapshot.verify()?;
        reader::check_typed(cancel)?;
        worker_phase.store(3, Ordering::Release);
        Ok(Ready {
            snapshot,
            prepared,
            imported,
        })
    }) {
        Ok(task) => task,
        Err(error) => {
            stop_timer(hwnd);
            return Err(error);
        }
    };
    app.loading.epoch = app.loading.epoch.wrapping_add(1);
    app.loading.pending = Some(Pending {
        epoch: app.loading.epoch,
        before,
        destination,
    });
    app.loading.task = Some(task);
    app.loading.hold = hold;
    app.loading.phase = phase;
    app.loading.failure_checkpoint = failure_checkpoint;
    app.loading.failure_reason = Reason::ReadOrDecode;
    app.loading.kind = kind;
    app.loading.terminal = 0;
    app.hud_error = None;
    notice(hwnd, app, kind, OPENING, false);
    invalidate(hwnd);
    Ok(())
}

fn ready_for(app: &App, destination: &Destination) -> Result<(), String> {
    if matches!(
        destination,
        Destination::Library {
            performance: None,
            ..
        }
    ) && app.practice.is_some()
    {
        if game::assist_available(app)
            && !app.player.read().0.busy()
            && app.preferences.is_none()
            && !app.sound.open
            && app.midi.step == 0
            && app.appearance.panel.is_none()
            && app.history.panel.is_none()
            && app.data.is_none()
            && app.catalog.is_none()
            && app.music.is_none()
            && app.import.is_none()
        {
            return Ok(());
        }
        return Err(
            "Остановите Assist и закройте его панели перед выбором другой композиции.".into(),
        );
    }
    ready_to_change(app)
}

fn notice(hwnd: Handle, app: &mut App, kind: usize, text: impl Into<String>, error: bool) {
    let text = text.into();
    // Most destinations already have a normal fault observer. These three
    // inline surfaces do not: retain their actual loader error in the same
    // session journal before a close can remove the originating surface.
    let unobserved = kind == 6 && app.import.is_some()
        || kind == 4 && app.catalog.is_some()
        || kind == 5
            && music::resume::current(app).is_some()
            && app.music.as_ref().is_none_or(|p| p.resume.is_none());
    if error && unobserved {
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::Errors,
                "Открытие композиции",
                &text,
            ),
        );
    }
    if kind == 6 && app.import.is_some() {
        import::recovery_notice(app, text, error);
    } else if kind == 5 && music::resume::current(app).is_some() {
        music::resume::notice(app, text, error);
    } else if kind == 2 {
        music::load_notice(app, text, error);
    } else if kind == 4 && app.catalog.is_some() {
        app.catalog.as_mut().unwrap().material.message(text, error);
    } else if error {
        failed(hwnd, app, text);
    } else {
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::LoadSelection,
                "Студия",
                text,
            ),
        );
    }
}
fn stop_timer(hwnd: Handle) {
    // SAFETY: only the local document loader owns this timer.
    unsafe {
        KillTimer(hwnd, TIMER);
    }
}
fn cancel(hwnd: Handle, app: &mut App) {
    if app.loading.cancel() {
        notice(hwnd, app, app.loading.kind, reader::CANCELLED, false);
        invalidate(hwnd);
    }
}
fn publish(hwnd: Handle, app: &mut App, pending: Pending, ready: Ready) -> Result<(), String> {
    if pending.epoch != app.loading.epoch || !pending.before.matches(app) {
        return Err(CHANGED.into());
    }
    ready_for(app, &pending.destination)?;
    ready.snapshot.verify()?;
    let Ready {
        snapshot,
        prepared,
        imported,
    } = ready;
    match pending.destination {
        Destination::Recovery { bytes } => {
            let Input::Score(book) = snapshot.loaded.input else {
                return Err(CHANGED.into());
            };
            let take = prepared.ok_or(CHANGED)?.finish(app)?;
            versions::protect(app, crate::recovery::Reason::Restore)?;
            // Publish only after the owned request and audio preparation pass;
            // an occupied target is never replaced. The archive stays read-only.
            pianino_midi::project_file::writing::publish_recovery(&snapshot.path, &bytes)?;
            app.import = None;
            install(hwnd, app, snapshot.path, *book, take);
            Ok(())
        }
        Destination::Library {
            song,
            accepted,
            performance,
        } => music::finish_loaded(
            hwnd,
            app,
            song,
            snapshot.loaded,
            prepared,
            accepted,
            performance,
        ),
        Destination::Document | Destination::Startup => {
            let is_startup = matches!(pending.destination, Destination::Startup);
            let take = match (&snapshot.loaded.input, prepared) {
                (Input::Score(book), Some(prepared)) if is_startup => {
                    Some(prepared.finish_startup(app, &title(&snapshot.path, book))?)
                }
                (_, prepared) => prepared.map(|p| p.finish(app)).transpose()?,
            };
            versions::protect(app, crate::recovery::Reason::Switch)?;
            match (snapshot.loaded.input, take) {
                (Input::Score(book), Some(take)) => {
                    install(hwnd, app, snapshot.path, *book, take);
                    if is_startup {
                        calibrate::reload(hwnd, app);
                    }
                    if let Some(imported) = imported {
                        notice(
                            hwnd,
                            app,
                            if is_startup { 3 } else { 1 },
                            imported.notice(),
                            false,
                        );
                    }
                }
                (Input::Draft(editor), None) => {
                    app.loading.invalidate();
                    app.book.begin_composition(*editor)?;
                    app.hud_error = None;
                    app.hover = None;
                    app.focus = None;
                    sync_layer(hwnd, app);
                }
                _ => return Err(CHANGED.into()),
            }
            Ok(())
        }
        Destination::Catalog { directory, song } => {
            let panel = app.catalog.as_ref().ok_or("Панель каталога закрыта.")?;
            if panel.material.saved.as_ref() != Some(&song)
                || panel
                    .material
                    .library
                    .as_ref()
                    .is_none_or(|lib| lib.directory() != directory)
                || snapshot.song.as_ref() != Some(&song)
            {
                return Err("Сохранённая запись изменилась. Откройте её ещё раз.".into());
            }
            let Input::Score(book) = snapshot.loaded.input else {
                return Err(CHANGED.into());
            };
            let take = prepared.ok_or(CHANGED)?.finish(app)?;
            versions::protect(app, crate::recovery::Reason::Switch)?;
            app.catalog.as_mut().unwrap().material.stop();
            install_with_title(hwnd, app, song.path, *book, take, Some(&song.title));
            app.music_link = Some((song.id, song.digest));
            catalog::close(hwnd, app);
            Ok(())
        }
        Destination::Session {
            directory,
            choice,
            owner,
        } => {
            if !music::resume::matches_session(app, owner, &directory, choice) {
                return Err("Показанный сеанс изменился. Откройте его ещё раз.".into());
            }
            let song = snapshot.song.ok_or(CHANGED)?;
            if song.id != choice.id
                || song.digest != choice.digest
                || snapshot.frame != choice.frame
            {
                return Err(CHANGED.into());
            }
            let Input::Score(book) = snapshot.loaded.input else {
                return Err(CHANGED.into());
            };
            let mut take = prepared.ok_or(CHANGED)?.finish(app)?;
            take.cue(snapshot.frame)?;
            versions::protect(app, crate::recovery::Reason::Restore)?;
            install_with_title(hwnd, app, song.path, *book, take, Some(&song.title));
            app.music_link = Some((song.id, song.digest));
            music::resume::complete(hwnd, app, owner.origin);
            Ok(())
        }
    }
}
fn tick(hwnd: Handle, app: &mut App) {
    let Some((pending, result)) = app.loading.poll() else {
        complete_close(hwnd, app);
        return;
    };
    // Publication permission may have been revoked while the reader ran.
    // Its failure still belongs to this request, even without Pending.
    let completed = match result {
        Ok(ready) => pending.map(|pending| {
            app.loading.failure_reason = Reason::Publication;
            publish(hwnd, app, pending, ready)
        }),
        Err(reader::OperationError::Fault(error)) => Some(Err(error)),
        Err(reader::OperationError::Cancelled) => None,
    };
    match completed {
        Some(Ok(())) => {
            app.loading.installed += 1;
            app.loading.terminal = 1;
        }
        Some(Err(error)) => {
            app.loading.failed += 1;
            app.loading.terminal = 3;
            retain_failure(app);
            notice(hwnd, app, app.loading.kind, error, true);
        }
        None => app.loading.terminal = 2,
    }
    complete_close(hwnd, app);
    invalidate(hwnd);
}

fn complete_close(hwnd: Handle, app: &mut App) {
    if app.loading.task.is_some() {
        return;
    }
    let updater_closing = update_owner::closing();
    if app.loading.close_after_drain && updater_closing {
        // Keep this timer and the independently requested ordinary close.
        // A later tick may replay it after the updater's close route leaves;
        // shutdown instead clears the intent without posting another close.
        return;
    }
    stop_timer(hwnd);
    if app.loading.take_window_close(updater_closing) {
        // Retain the fault in the normal session journal before a modal
        // close/dirty-save path can remove its originating panel.
        notice_bridge::observe(hwnd, app);
        // SAFETY: scalar queued message, no borrowed App or provider pointer.
        // The normal close route runs again after this callback returns.
        unsafe { PostMessageW(hwnd, 0x10, 0, 0) };
    }
}

/// Call before routing panel input. Paint, resize, focus and other completion
/// pumps remain live; conflicting input cannot mutate the captured document.
pub(crate) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    if app.ci && msg == 0x8152 && (690..=697).contains(&wp) {
        if wp == 690
            && lp == 1
            && let Some(hold) = &app.loading.hold
        {
            hold.released.store(true, Ordering::Release);
        }
        if wp == 691 && lp == 1 {
            return Some(
                app.loading
                    .hold
                    .as_ref()
                    .is_some_and(|hold| hold.reached.load(Ordering::Acquire))
                    as isize,
            );
        }
        return Some(match wp {
            690 => app.loading.active() as isize,
            691 => app.loading.task.is_some() as isize,
            692 => app.loading.installed as isize,
            693 => app.loading.cancelled as isize,
            694 => app.loading.failed as isize,
            695 => app.loading.kind as isize,
            696 => {
                if app.loading.task.is_some() {
                    app.loading.phase.load(Ordering::Acquire) as isize
                } else {
                    0
                }
            }
            _ => app.loading.terminal as isize,
        });
    }
    if msg == 0x113 && wp == TIMER {
        tick(hwnd, app);
        return Some(0);
    }
    if !app.loading.active() {
        return None;
    }
    if msg == 0x10 {
        let deferred = app.loading.request_close(!update_owner::closing());
        cancel(hwnd, app);
        return deferred.then_some(0);
    }
    if msg == 0x100 && wp == 27 {
        cancel(hwnd, app);
        return Some(0);
    }
    if msg == 0x233 {
        discard_drop(wp);
        return Some(0);
    }
    if msg == 0x8157 && app.ci {
        return Some(0);
    }
    // Alt+F4 still reaches the normal close path.
    if msg == 0x104 && wp == 0x73 {
        return None;
    }
    matches!(msg, 0x100..=0x109 | 0x200..=0x20e | ime::CHARACTER | ime::UPDATE).then_some(0)
}

#[cfg(test)]
mod guard_tests {
    use super::*;
    use pianino_midi::{Edit, Project};

    fn guard(project: &Project) -> Guard {
        Guard {
            project: project.snapshot(),
            editor: None,
            link: None,
            assist: None,
        }
    }

    #[test]
    fn document_load_guard_keeps_clones_but_refuses_byte_identical_reopened_owner() {
        let bytes = include_bytes!("../../../../../fixtures/neon-etude.mid");
        let project = Project::new(bytes).unwrap();
        let captured = guard(&project);
        let retained = project.clone();
        assert!(captured.matches_context(&retained, None, None, None));
        let reopened = Project::new(bytes).unwrap();
        assert_eq!(project.bytes(), reopened.bytes());
        assert_eq!(project.revision(), reopened.revision());
        assert!(!captured.matches_context(&reopened, None, None, None));
        assert!(!captured.matches_context(&retained, None, Some((1, [0; 32])), None));
    }

    #[test]
    fn document_load_guard_refuses_sibling_edits_with_the_same_archive_and_revision() {
        let bytes = include_bytes!("../../../../../fixtures/neon-etude.mid");
        let mut first = Project::new(bytes).unwrap();
        let mut second = first.clone();
        let id = first.ids()[0];
        first
            .set(&[(
                id,
                Edit {
                    transpose: 1,
                    ..Edit::default()
                },
            )])
            .unwrap();
        second
            .set(&[(
                id,
                Edit {
                    transpose: 2,
                    ..Edit::default()
                },
            )])
            .unwrap();
        assert!(std::ptr::eq(first.bytes(), second.bytes()));
        assert_eq!(first.revision(), second.revision());
        let captured = guard(&first);
        assert!(captured.matches_context(&first.clone(), None, None, None));
        assert!(!captured.matches_context(&second, None, None, None));
    }
}
