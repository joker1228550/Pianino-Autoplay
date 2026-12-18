//! One reader owns a captured request. Cancellation keeps its task until it
//! drains, so repeated opens cannot create concurrent document decoders.
use super::*;
use crate::{library::Song, notes::loading as reader};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const TIMER: usize = 58;
const OPENING: &str = "Открываем композицию… Esc — отмена.";
const CHANGED: &str = "Студия изменилась. Откройте композицию ещё раз.";

struct Guard {
    source: usize,
    length: usize,
    revision: u64,
    link: Option<(crate::library::Id, [u8; 32])>,
}
impl Guard {
    fn capture(app: &App) -> Self {
        let project = &app.book.project;
        Self {
            // The immutable source allocation is only compared, never dereferenced.
            // Installation also invalidates the request epoch before replacing it.
            source: project.bytes().as_ptr() as usize,
            length: project.bytes().len(),
            revision: project.revision(),
            link: app.music_link,
        }
    }
    fn matches(&self, app: &App) -> bool {
        let now = Self::capture(app);
        self.source == now.source
            && self.length == now.length
            && self.revision == now.revision
            && self.link == now.link
    }
}
enum Destination {
    Document,
    Library(Song, Option<[u8; 32]>),
}
struct Pending {
    epoch: u64,
    before: Guard,
    path: PathBuf,
    destination: Destination,
}
struct Ready {
    loaded: reader::Loaded,
    prepared: Option<source::PreparedDocument>,
}
#[derive(Default)]
struct Hold {
    reached: AtomicBool,
    released: AtomicBool,
}

#[derive(Default)]
pub(crate) struct Loading {
    epoch: u64,
    task: Option<reader::Task<Ready>>,
    pending: Option<Pending>,
    installed: usize,
    cancelled: usize,
    failed: usize,
    hold: Option<Arc<Hold>>,
}
impl Loading {
    pub(crate) fn active(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.pending = None;
        if let Some(task) = &self.task {
            task.cancel();
        }
    }
}

pub(super) fn document(hwnd: Handle, app: &mut App, path: PathBuf) -> Result<(), String> {
    start(hwnd, app, path, Destination::Document)
}
pub(crate) fn library(
    hwnd: Handle,
    app: &mut App,
    song: Song,
    accepted: Option<[u8; 32]>,
) -> Result<(), String> {
    start(
        hwnd,
        app,
        song.path.clone(),
        Destination::Library(song, accepted),
    )
}
fn start(
    hwnd: Handle,
    app: &mut App,
    path: PathBuf,
    destination: Destination,
) -> Result<(), String> {
    if app.loading.task.is_some() {
        return Err("Предыдущее чтение ещё завершается. Попробуйте снова.".into());
    }
    ready_to_change(app)?;
    let before = Guard::capture(app);
    let library = matches!(destination, Destination::Library(..));
    let confirmed = match &destination {
        Destination::Library(song, accepted) => Some((song.digest, *accepted)),
        Destination::Document => None,
    };
    let file = path.clone();
    let bank = Arc::clone(&app.bank);
    let tone = app.sound.applied;
    // A private fixture can hold one bounded file after its real read/decode.
    // Only a name from this CI process is accepted, never a pointer or path
    // supplied by a window message. Normal launches cannot enable this gate.
    let hold = (app.ci
        && std::env::var_os("PIANINO_PAUSE_LOCAL_LOAD")
            .is_some_and(|name| file.file_name() == Some(name.as_os_str())))
    .then(|| Arc::new(Hold::default()));
    let worker_hold = hold.clone();
    // SAFETY: an owned timer with no callback or borrowed pointer.
    if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
        return Err("Не удалось начать открытие композиции.".into());
    }
    let task = match reader::Task::spawn(move |cancel| {
        let loaded = reader::read(&file, library, cancel)?;
        if let Some(hold) = worker_hold {
            hold.reached.store(true, Ordering::Release);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while !hold.released.load(Ordering::Acquire) {
                reader::check(cancel)?;
                if std::time::Instant::now() >= deadline {
                    return Err("Истекло ожидание тестового чтения композиции.".into());
                }
                std::thread::park_timeout(std::time::Duration::from_millis(2));
            }
        }
        let needs_confirmation = confirmed.is_some_and(|(original, accepted)| {
            loaded.digest != original && accepted != Some(loaded.digest)
        });
        let prepared = match &loaded.input {
            Input::Score(book) if !needs_confirmation => {
                Some(source::PreparedDocument::new(&book.project, bank, tone)?)
            }
            Input::Score(_) => None,
            Input::Draft(_) => None,
        };
        reader::check(cancel)?;
        Ok(Ready { loaded, prepared })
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
        path,
        destination,
    });
    app.loading.task = Some(task);
    app.loading.hold = hold;
    app.hud_error = None;
    if app.music.is_some() {
        music::load_notice(app, OPENING, false);
    } else {
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::LoadSelection,
                "Студия",
                OPENING,
            ),
        );
    }
    invalidate(hwnd);
    Ok(())
}
fn stop_timer(hwnd: Handle) {
    // SAFETY: only the local document loader owns this timer.
    unsafe {
        KillTimer(hwnd, TIMER);
    }
}
fn cancel(hwnd: Handle, app: &mut App) {
    if app.loading.active() {
        app.loading.cancelled += 1;
        app.loading.invalidate();
        if app.music.is_some() {
            music::load_notice(app, reader::CANCELLED, false);
        } else {
            notice_bridge::emit(
                hwnd,
                app,
                pianino_neon::notifications::Event::new(
                    pianino_neon::notifications::Category::LoadSelection,
                    "Студия",
                    reader::CANCELLED,
                ),
            );
        }
        invalidate(hwnd);
    }
}
fn publish(hwnd: Handle, app: &mut App, pending: Pending, ready: Ready) -> Result<(), String> {
    if pending.epoch != app.loading.epoch || !pending.before.matches(app) {
        return Err(CHANGED.into());
    }
    ready_to_change(app)?;
    match pending.destination {
        Destination::Library(song, accepted) => {
            music::finish_loaded(hwnd, app, song, ready.loaded, ready.prepared, accepted)
        }
        Destination::Document => {
            let take = ready.prepared.map(|p| p.finish(app)).transpose()?;
            versions::protect(app, crate::recovery::Reason::Switch)?;
            match (ready.loaded.input, take) {
                (Input::Score(book), Some(take)) => install(hwnd, app, pending.path, *book, take),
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
    }
}
fn tick(hwnd: Handle, app: &mut App) {
    let Some(result) = app.loading.task.as_mut().and_then(reader::Task::poll) else {
        if app.loading.task.is_none() {
            stop_timer(hwnd);
        }
        return;
    };
    app.loading.task = None;
    app.loading.hold = None;
    stop_timer(hwnd);
    let Some(pending) = app.loading.pending.take() else {
        // The cancelled task drained. It has no publication route.
        return;
    };
    let library = matches!(pending.destination, Destination::Library(..));
    match result.and_then(|ready| publish(hwnd, app, pending, ready)) {
        Ok(()) => app.loading.installed += 1,
        Err(error) => {
            app.loading.failed += 1;
            if library && app.music.is_some() {
                music::load_notice(app, error, true);
            } else {
                failed(hwnd, app, error);
            }
        }
    }
    invalidate(hwnd);
}

/// Call before routing panel input. Paint, resize, focus and other completion
/// pumps remain live; conflicting input cannot mutate the captured document.
pub(crate) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    if app.ci && msg == 0x8152 && (690..=694).contains(&wp) {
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
            _ => app.loading.failed as isize,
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
        cancel(hwnd, app);
        return None;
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
