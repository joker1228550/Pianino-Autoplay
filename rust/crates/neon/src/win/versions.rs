//! A restore always publishes to a user-selected, new .pianino. The studio
//! never adopts a version file as its working path or starts playback on load.
use super::*;
pub use crate::recovery::view::{Action, Panel};
use crate::{
    diagnostics::faults::{Fault, Operation, Reason as FaultReason},
    notes::{Book, writing::Input},
    recovery::{Entry, Reason, Store, checkpoint},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
pub(super) const TIMER: usize = 6;
pub(super) const CI_CONTROL: u32 = 0x8167;
pub(crate) const TEXT_ENTRY: usize = 0x1420;
const WRITING: &str = "Автосохранение ещё выполняется. Дождитесь завершения и повторите действие.";
const CLOSING: &str = "Завершаем автосохранение перед закрытием…";

struct Checkpoint {
    entry: Entry,
    session: Option<Result<crate::session::Store, String>>,
    link: Option<(crate::library::Id, [u8; 32])>,
    pending: bool,
}
struct Write {
    stamp: checkpoint::Stamp,
    thread: JoinHandle<Result<Checkpoint, String>>,
}

/// A bounded CI fault-injection point after the actual version write. There
/// is no hold in ordinary sessions, and no fabricated payload or success.
#[derive(Default)]
struct Hold {
    requested: AtomicBool,
    arrived: AtomicBool,
}
impl Hold {
    fn release(&self) {
        self.requested.store(false, Ordering::Release);
    }
    fn wait(&self) {
        if !self.requested.load(Ordering::Acquire) {
            return;
        }
        self.arrived.store(true, Ordering::Release);
        let start = Instant::now();
        while self.requested.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(20) {
            std::thread::park_timeout(Duration::from_millis(10));
        }
        self.release();
        self.arrived.store(false, Ordering::Release);
    }
}
pub struct History {
    store: Option<Store>,
    pub(super) session: Option<Result<crate::session::Store, String>>,
    pub panel: Option<Panel>,
    // A nested recovery visit keeps the exact version-browser owner intact.
    // The optional payload stays off App's already bounded Windows stack.
    pub resume: Option<Box<music::resume::Pane>>,
    pub warning: Option<String>,
    worker: Option<Write>,
    idle: Option<(Instant, Instant)>,
    timer: bool,
    saved: usize,
    guard: checkpoint::Guard,
    hold: Option<Arc<Hold>>,
    failure: Option<Fault>,
    close_after_drain: bool,
}
impl History {
    pub(super) fn new(ci: bool) -> Self {
        let path = if ci {
            std::env::var_os("PIANINO_RECOVERY_DIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        } else {
            sc::location().map(|p| p.with_file_name("Versions"))
        };
        Self {
            session: path
                .as_ref()
                .and_then(|_| music::directory(ci))
                .map(crate::session::Store::open),
            store: path.map(Store::new),
            panel: None,
            resume: None,
            warning: None,
            worker: None,
            idle: None,
            timer: false,
            saved: 0,
            guard: checkpoint::Guard::default(),
            hold: ci.then(|| Arc::new(Hold::default())),
            failure: None,
            close_after_drain: false,
        }
    }
    pub(super) fn reset(&mut self) {
        self.resume = None;
        self.guard.reset();
        self.settled();
    }
    pub(super) fn enter_resume(&mut self, pane: music::resume::Pane) -> Result<(), String> {
        if pane.origin != music::resume::Origin::Versions
            || self.panel.as_ref().is_none_or(|panel| panel.name.is_some())
        {
            return Err("Завершите ввод названия версии перед возвратом к работе.".into());
        }
        self.resume = Some(Box::new(pane));
        Ok(())
    }
    pub(super) fn return_resume(&mut self, request: music::resume::Access) -> bool {
        if request.action != music::ResumeAction::Leave
            || self.panel.as_ref().is_none_or(|panel| panel.name.is_some())
            || self
                .resume
                .as_ref()
                .is_none_or(|pane| !pane.accepts(request))
        {
            return false;
        }
        self.resume = None;
        true
    }
    fn settled(&mut self) {
        self.idle = None;
        self.warning = None;
    }
    pub(super) fn busy(&self) -> bool {
        self.worker.is_some() || self.idle.is_some()
    }
    fn poll(&mut self) -> bool {
        // A callback may observe completion, but may never wait for a live
        // disk owner. Explicit writes and close use the same admission rule.
        if self.worker.as_ref().is_some_and(|w| w.thread.is_finished()) {
            self.finish()
        } else {
            false
        }
    }
    fn request_window_close(&mut self, ordinary: bool) -> bool {
        if ordinary {
            self.close_after_drain = self.worker.is_some();
        }
        self.worker.is_some()
    }
    pub(super) fn take_window_close(&mut self) -> bool {
        self.worker.is_none() && std::mem::take(&mut self.close_after_drain)
    }
    fn failed(&mut self, reason: FaultReason, message: String) {
        self.failure = Some(Fault {
            operation: Operation::Autosave,
            reason,
        });
        self.warning = Some(message);
    }
    pub(super) fn metric(&self, k: usize) -> isize {
        let p = self.panel.as_ref();
        match k {
            180 => p.is_some() as isize,
            181 => p.map_or(-1, |p| p.rows.len() as isize),
            182 => p.map_or(-1, |p| p.selected as isize),
            183 => p.is_some_and(|p| p.name.is_some()) as isize,
            184 => p.is_some_and(|p| p.error) as isize,
            185 => self.saved as isize,
            186 => self.warning.is_some() as isize,
            187 => {
                if self
                    .hold
                    .as_ref()
                    .is_some_and(|hold| hold.arrived.load(Ordering::Acquire))
                {
                    2
                } else {
                    self.worker.is_some() as isize
                }
            }
            188 => self.guard.revision(),
            189 => self.guard.rejected() as isize,
            _ => -1,
        }
    }
    pub(super) fn store(&self) -> Result<&Store, String> {
        self.store
            .as_ref()
            .ok_or_else(|| "Папка версий недоступна. Проверьте профиль Windows.".into())
    }
    fn finish(&mut self) -> bool {
        if let Some(worker) = self.worker.take() {
            if let Some(hold) = &self.hold {
                hold.release();
            }
            let result = worker.thread.join();
            let current = self.guard.accepts(worker.stamp);
            match result {
                Ok(Ok(checkpoint)) if current => {
                    self.saved += 1;
                    match self.pin_checkpoint(checkpoint) {
                        Ok(()) => self.warning = None,
                        Err(error) => self.failed(FaultReason::SessionPublication, error),
                    }
                }
                Ok(Ok(_)) => return false,
                Ok(Err(error)) => self.failed(FaultReason::VersionWrite, error),
                Err(_) => self.failed(
                    FaultReason::WorkerPanic,
                    "Не удалось завершить автосохранение".into(),
                ),
            }
            // A changed document revokes publication, never the actual
            // failure of the old operation. Do not lose its durable cause.
            return current && self.warning.is_none();
        }
        false
    }

    fn pin_checkpoint(&mut self, checkpoint: Checkpoint) -> Result<(), String> {
        let Some(expected) = checkpoint.session else {
            return Ok(());
        };
        let expected = expected?;
        let store = self
            .session
            .as_mut()
            .ok_or("Сеанс изменился. Автосохранение доступно в разделе «Версии».")?
            .as_mut()
            .map_err(|error| error.clone())?;
        let pin = crate::session::Pin {
            digest: checkpoint.entry.digest,
            link: checkpoint.link,
        };
        store.save_checkpoint(&expected, pin)?;
        if checkpoint.pending {
            self.guard.remember(store, pin);
        } else {
            self.guard.forget();
        }
        Ok(())
    }
}

impl Drop for History {
    fn drop(&mut self) {
        // Normal App shutdown drains and logs first, outside the message
        // pump. This fallback still retains the sole write owner if startup
        // or a future caller drops History without that outer path.
        self.finish();
    }
}

fn retain_failure(app: &mut App) {
    if let Some(fault) = app.history.failure.take()
        && let Some(logger) = app.diagnostic.as_mut()
    {
        logger.record_failure(fault);
    }
}

fn poll(app: &mut App) -> bool {
    let saved = app.history.poll();
    retain_failure(app);
    saved
}

fn ready(app: &mut App) -> Result<(), String> {
    poll(app);
    if app.history.worker.is_some() {
        Err(WRITING.into())
    } else {
        Ok(())
    }
}

pub(super) fn drain_on_shutdown(app: &mut App) {
    // Only the post-pump owner calls this potentially blocking boundary.
    // The writer has no GUI dependency and owns its captured immutable bytes.
    app.history.finish();
    retain_failure(app);
}

#[cfg(test)]
#[path = "versions/tests.rs"]
mod tests;

pub(super) fn ci_control(app: &mut App, command: usize, parameter: isize) -> isize {
    if !app.ci || parameter != 0 {
        return 0;
    }
    let Some(hold) = &app.history.hold else {
        return 0;
    };
    match command {
        0 => hold.release(),
        1 if app.history.worker.is_none() => {
            hold.arrived.store(false, Ordering::Release);
            hold.requested.store(true, Ordering::Release);
        }
        _ => return 0,
    }
    1
}

pub(super) fn cancel_pending(app: &mut App) {
    let h = &mut app.history;
    if let Err(error) = h.guard.retire(h.session.as_mut()) {
        h.warning = Some(error);
    }
    h.idle = None;
}
fn title(app: &App) -> String {
    match &app.book.text {
        Some(e) if e.independent() => e.filename().unwrap_or("Новая партия").to_owned(),
        _ => app.title.clone(),
    }
}
fn supported(app: &App) -> bool {
    app.practice.is_none() && app.manual.is_none() && app.book.recovery_supported()
}
// Input handling only arms a timer. No file reads or serialization per key.
// Cap the interval during sustained typing without queuing additional writes.
pub(super) fn edited(hwnd: Handle, app: &mut App) {
    // Input/UIA mutations invalidate an in-flight snapshot even after Cancel
    // made the book clean or closed its previous pending panel.
    app.history.guard.changed();
    if app.history.store.is_none() || !supported(app) || app.history.panel.is_some() {
        return;
    }
    let h = &mut app.history;
    if !app.book.dirty() {
        h.idle = None;
        return;
    }
    let now = Instant::now();
    h.idle.get_or_insert((now, now)).1 = now;
    if !h.timer {
        // SAFETY: private timer on the current studio HWND, no callback.
        h.timer = unsafe { SetTimer(hwnd, TIMER, 250, 0) != 0 };
        if !h.timer {
            h.warning = Some("Автосохранение недоступно. Сохраните версию вручную.".into());
        }
    }
}
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    if app
        .history
        .worker
        .as_ref()
        .is_some_and(|w| !w.thread.is_finished())
    {
        return;
    }
    if app.history.worker.is_some() {
        if poll(app) {
            notice_bridge::emit(
                hwnd,
                app,
                pianino_neon::notifications::Event::new(
                    pianino_neon::notifications::Category::SettingsSaved,
                    "Версии",
                    "Автоматическая версия композиции сохранена",
                ),
            );
        }
        invalidate(hwnd);
    }
    // The outer window proc replays the whole ordinary WM_CLOSE outside
    // every App/UIA borrow, including the dirty-document confirmation.
    if app.history.close_after_drain {
        return;
    }
    if !app.book.dirty() {
        app.history.idle = None;
    }
    if let Some((first, last)) = app.history.idle {
        if (last.elapsed() < Duration::from_millis(1250)
            && first.elapsed() < Duration::from_secs(15))
            || !supported(app)
            || app.history.panel.is_some()
            || app.state.busy()
            || app.audition.is_some()
            || app
                .book
                .text
                .as_ref()
                .is_some_and(|e| e.dragging || e.composing || e.surrogate.is_some())
        {
            return;
        }
        app.history.idle = None;
        let launch = || -> Result<Write, String> {
            let store = app.history.store()?.clone();
            let bytes = app.book.recovery_bytes()?;
            let name = title(app);
            let session = app.history.session.clone();
            let independent = app.book.text.as_ref().is_some_and(|e| e.independent());
            let link = app.music_link.filter(|_| !independent);
            let pending = app.book.pending_kind().is_some();
            let stamp = app.history.guard.stamp();
            let hold = app.history.hold.clone();
            let thread = std::thread::Builder::new()
                .name("studio-version".into())
                .spawn(move || {
                    let written = store
                        .put(&bytes, Reason::Idle, &name)
                        .map(|entry| Checkpoint {
                            entry,
                            session,
                            link,
                            pending,
                        });
                    if written.is_ok()
                        && let Some(hold) = hold
                    {
                        hold.wait();
                    }
                    written
                })
                .map_err(|_| "Не удалось запустить автосохранение.")?;
            Ok(Write { stamp, thread })
        };
        match launch() {
            Ok(w) => {
                app.history.worker = Some(w);
                return;
            }
            Err(e) => {
                app.history.failed(FaultReason::Preparation, e);
                retain_failure(app);
                invalidate(hwnd);
            }
        }
    }
    // SAFETY: kill only our idle timer, on the owner UI thread.
    unsafe {
        KillTimer(hwnd, TIMER);
    }
    app.history.timer = false;
}
pub(super) fn protect(app: &mut App, reason: Reason) -> Result<(), String> {
    if (app.book.is_home() && !app.book.dirty())
        || app.ci && app.history.store.is_none()
        || app.practice.is_some()
    {
        return Ok(());
    }
    ready(app)?;
    let data = app.book.recovery_bytes()?;
    let result = app.history.store()?.put(&data, reason, &title(app));
    match result {
        Ok(entry) => {
            app.history.settled();
            if let Err(e) = mark_session(app, reason, &entry) {
                // The actual project is already safe. A stale or damaged
                // session pointer must not block manual file operations.
                app.history.warning = Some(e);
            }
            Ok(())
        }
        Err(e) => {
            app.history.warning = Some(e.clone());
            Err(e)
        }
    }
}
fn mark_session(app: &mut App, reason: Reason, entry: &Entry) -> Result<(), String> {
    use crate::session::{Choice, Pin};
    if app.manual.is_some() || !matches!(reason, Reason::Switch | Reason::Close) {
        return Ok(());
    }
    let independent = app.book.text.as_ref().is_some_and(|e| e.independent());
    let link = app.music_link.filter(|_| !independent);
    let opened = link.map(|(id, digest)| {
        let (phase, frame) = app.player.read();
        let duration = app.book.project.song().duration_us;
        let inside = u128::from(frame) * 1_000_000
            < u128::from(duration) * u128::from(pianino_preview::RATE);
        let frame = if inside && matches!(phase, Phase::Ready | Phase::Playing | Phase::Paused) {
            frame
        } else {
            0
        };
        Choice { id, digest, frame }
    });
    // A plain Close(B) must not conceal a previous Switch(A). Unsaved
    // text on close is itself a newer draft, including standalone drafts.
    let pin = (reason == Reason::Switch || app.book.dirty() || independent).then_some(Pin {
        digest: entry.digest,
        link,
    });
    if (opened.is_some() || pin.is_some())
        && let Some(store) = &mut app.history.session
    {
        let store = store.as_mut().map_err(|s| s.clone())?;
        store.save(opened, pin)?;
        if let Some(pin) = pin {
            if app.book.pending_kind().is_some() {
                app.history.guard.remember(store, pin);
            } else {
                app.history.guard.forget();
            }
        }
    }
    Ok(())
}
/// Return true to keep the window open. Even with a full disk an explicit
/// discard is possible. Cancel is the default in both dialogs.
pub(super) fn close(hwnd: Handle, app: &mut App) -> bool {
    poll(app);
    if app.history.request_window_close(!update_owner::closing()) {
        let h = &mut app.history;
        if !h.timer {
            // SAFETY: the timer belongs to this UI-thread HWND and has no
            // callback. A timer failure keeps the owner and window intact.
            h.timer = unsafe { SetTimer(hwnd, TIMER, 250, 0) != 0 };
        }
        let message = if h.timer {
            CLOSING
        } else {
            "Автосохранение ещё выполняется. Повторите закрытие после его завершения."
        };
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::Warnings,
                "Версии",
                message,
            ),
        );
        return true;
    }
    let dirty = app.book.dirty();
    if dirty && !app.ci {
        source::stop(app);
        pause_practice(hwnd, app);
        let message = wide(
            "Закрыть без сохранения в рабочий файл?\n\nЧтобы вернуться и сохранить изменения, нажмите «Отмена». Перед закрытием студия создаст защитную копию, включая неприменённые правки нот и дорожек.",
        );
        // SAFETY: the buffers live until this synchronous dialog returns.
        if unsafe {
            MessageBoxW(
                hwnd,
                message.as_ptr(),
                wide("Pianino Studio").as_ptr(),
                0x131,
            )
        } != 1
        {
            return true;
        }
    }
    if app.practice.is_some()
        || app.manual.is_some()
        || (app.book.is_home() && !dirty)
        || (!dirty
            && app.music_link.is_none()
            && app.book.text.is_none()
            && app.book.project.bytes() == include_bytes!("../../../../fixtures/neon-etude.mid")
            && !app.book.saved
            && app.book.backup.is_none())
    {
        return false;
    }
    if let Err(e) = protect(app, Reason::Close)
        && dirty
        && !app.ci
    {
        let message = wide(&format!(
            "{e}\n\nЗакрыть без защитной копии и потерять изменения?"
        ));
        // SAFETY: this UI thread owns the window and both temporary strings.
        return unsafe {
            MessageBoxW(
                hwnd,
                message.as_ptr(),
                wide("Копия не создана").as_ptr(),
                0x131,
            )
        } != 1;
    }
    false
}
pub(super) fn open(hwnd: Handle, app: &mut App) {
    if !source::available(app)
        || app.practice.is_some()
        || app.pressed.is_some()
        || app.audition.is_some()
        || app.player.read().0.busy()
        || app.history.panel.is_some()
        || app
            .book
            .text
            .as_ref()
            .is_some_and(|e| e.composing || e.dragging)
    {
        return;
    }
    if let Err(message) = ready(app) {
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::Warnings,
                "Версии",
                message,
            ),
        );
        return;
    }
    let list = app.history.store().and_then(Store::list);
    let error = list
        .as_ref()
        .err()
        .or(app.history.warning.as_ref())
        .cloned();
    app.history.panel = Some(Panel::new(list.unwrap_or_default(), error));
    app.hover = None;
    app.shifts = 0;
    if let Some(e) = &mut app.book.text {
        e.confirm = 0;
    }
    sync_layer(hwnd, app);
    invalidate(hwnd);
}
fn dismiss(hwnd: Handle, app: &mut App) {
    app.history.resume = None;
    app.history.panel = None;
    app.hover = None;
    app.shifts = 0;
    sync_layer(hwnd, app);
    invalidate(hwnd);
}
pub(super) fn restore(hwnd: Handle, app: &mut App, entry: &Entry) -> Result<bool, String> {
    let bytes = app.history.store()?.load(entry)?;
    let Some(path) = document::restore_target(hwnd, app.ci)? else {
        return Ok(false);
    };
    if path
        .try_exists()
        .map_err(|_| "Проверьте доступ к папке восстановления")?
    {
        return Err("Имя занято. Выберите свободное имя для восстановленного проекта.".into());
    }
    let (base, book) = match Book::recover_copy(&path, &bytes)? {
        Input::Score(book) => (path.clone(), book),
        Input::Draft(editor) => {
            // Recover an independent draft without resurrecting the demo.
            let home = std::env::current_exe()
                .map_err(|_| "Не найден каталог студии")?
                .with_file_name("untitled.mid");
            let mut book = Box::new(Book::empty_home(&home)?);
            book.begin_composition(*editor)?;
            (home, book)
        }
    };
    let take = if book.is_home() {
        source::Take::for_home(app, &book.project)?
    } else {
        source::Take::for_document(app, &book.project)?
    };
    protect(app, Reason::Restore)?;
    pianino_midi::project_file::writing::publish_recovery(&path, &bytes)?;
    app.history.panel = None;
    document::install(hwnd, app, base, *book, take);
    if app.book.pending_kind().is_some() {
        // An explicit restoration adopts only this exact displayed pin. A
        // subsequent Cancel must not offer the same pending edit on restart,
        // and must not retire a newer or unrelated recovery choice.
        if let Some(Ok(session)) = &app.history.session
            && let Some(pin) = session.draft().filter(|pin| pin.digest == entry.digest)
        {
            app.history.guard.remember(session, pin);
        }
        app.book.message = Some(
            "Неприменённые правки восстановлены. Проверьте их и выберите «Применить» или «Отмена».",
        );
    }
    Ok(true)
}
fn act(hwnd: Handle, app: &mut App, action: Action) -> Result<(), String> {
    let panel = app.history.panel.as_mut().unwrap();
    match action {
        Action::Back if panel.name.is_some() => {
            panel.cancel_name();
        }
        Action::Back => dismiss(hwnd, app),
        Action::Name if panel.name.is_none() => {
            if app.book.is_home() && app.book.text.is_none() {
                return Err("Нет открытой композиции или черновика.".into());
            }
            panel.begin_name();
        }
        Action::Name => {
            let name = panel.name.as_ref().unwrap().trim().to_owned();
            if name.is_empty() {
                return Err("Введите название версии".into());
            }
            ready(app)?;
            let bytes = app.book.recovery_bytes()?;
            let store = app.history.store()?;
            let entry = store.put(&bytes, Reason::Manual, &name)?;
            let rows = store.list()?;
            app.history.settled();
            let panel = app.history.panel.as_mut().unwrap();
            panel.name = None;
            panel.surrogate = None;
            panel.replace_rows(rows, Some(&entry));
            panel.notice(
                "Версия сохранена. Рабочий файл остался без изменений.",
                false,
            );
        }
        _ if panel.name.is_some() => {}
        Action::NameField => {}
        Action::Row(i) => panel.select(i),
        Action::Refresh => {
            ready(app)?;
            let rows = app.history.store()?.list()?;
            let panel = app.history.panel.as_mut().unwrap();
            panel.replace_rows(rows, None);
        }
        Action::Resume => music::resume::show_versions(app)?,
        Action::Restore => {
            let entry = panel
                .rows
                .get(panel.selected)
                .ok_or("Нет версии для восстановления")?
                .clone();
            restore(hwnd, app, &entry)?;
        }
    }
    Ok(())
}
pub(crate) fn can_name(app: &App) -> bool {
    !app.book.is_home() || app.book.text.is_some()
}

pub(super) fn accessibility_action(hwnd: Handle, app: &mut App, action: Action) {
    let allowed = app.history.resume.is_none()
        && app
            .history
            .panel
            .as_ref()
            .is_some_and(|panel| panel.enabled(action, can_name(app)));
    if !allowed {
        return;
    }
    accessibility::product_focus();
    if action == Action::NameField {
        app.history.panel.as_mut().unwrap().focus = Action::NameField;
    } else if let Err(error) = act(hwnd, app, action)
        && let Some(panel) = &mut app.history.panel
    {
        panel.notice(error, true);
    }
}

pub(super) fn accessibility_select(app: &mut App, entry: &Entry) -> bool {
    if app.history.resume.is_some() {
        return false;
    }
    let Some(panel) = app
        .history
        .panel
        .as_mut()
        .filter(|panel| panel.name.is_none())
    else {
        return false;
    };
    let Some(index) = panel.index_of(entry) else {
        return false;
    };
    panel.select(index);
    accessibility::product_focus();
    true
}

pub(super) fn accessibility_focus(app: &mut App, entry: &Entry) -> bool {
    if app.history.resume.is_some() {
        return false;
    }
    let Some(panel) = app.history.panel.as_mut() else {
        return false;
    };
    let Some(index) = panel.index_of(entry) else {
        return false;
    };
    panel.focus_row(index)
}

pub(super) fn accessibility_name(app: &mut App, value: &str) -> bool {
    if app.history.resume.is_some() {
        return false;
    }
    let changed = app
        .history
        .panel
        .as_mut()
        .is_some_and(|panel| panel.set_name(value));
    if changed {
        accessibility::product_focus();
    }
    changed
}

fn key(panel: &mut Panel, key: usize, page: usize, can_name: bool) -> Option<Action> {
    // SAFETY: transient modifier state in this window's keyboard queue.
    let backwards = unsafe { GetKeyState(16) } < 0;
    panel.key(key, page, backwards, can_name)
}
pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    l: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if app.history.resume.is_some() {
        return music::resume::route(hwnd, app, l, msg, wp, lp);
    }
    let can_name = can_name(app);
    let p = app.history.panel.as_mut().unwrap();
    let action = match msg {
        0x233 => {
            let _ = document::dropped(wp);
            return true;
        }
        ime::CHARACTER => {
            p.character(wp as u16);
            None
        }
        ime::START => {
            p.surrogate = None;
            p.composing = true;
            return false;
        }
        ime::END | ime::LAYOUT_CHANGED => {
            p.surrogate = None;
            p.composing = false;
            return false;
        }
        ime::UPDATE if lp & ime::RESULT != 0 => {
            match ime::result(hwnd) {
                Ok(text) => {
                    for unit in text.encode_utf16() {
                        p.character(unit)
                    }
                }
                Err(e) => p.notice(e, true),
            }
            ime::remaining(hwnd, wp, lp);
            None
        }
        0x104 if wp == 0x79 && lp & (1 << 29) == 0 => return true,
        0x100 | 0x102 | 0x201 if p.composing => return true,
        0x100 if lp & (1 << 30) == 0 || matches!(wp, 8 | 0x26 | 0x28) => {
            accessibility::product_focus();
            key(p, wp, l.version_count(), can_name)
        }
        0x100 => return true,
        0x102 => {
            p.character(wp as u16);
            None
        }
        0x201 => l.version_hit(p, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x20a if p.name.is_none() => {
            accessibility::product_focus();
            key(
                p,
                if (wp >> 16) as i16 > 0 { 0x26 } else { 0x28 },
                l.version_count(),
                can_name,
            )
        }
        0x200 | 0x202..=0x20e => return true,
        0x08 => {
            p.composing = false;
            p.surrogate = None;
            return false;
        }

        _ => return false,
    };
    if let Some(action) = action {
        accessibility_action(hwnd, app, action);
    }
    if msg == 0x100
        && wp == 13
        && app.history.panel.is_none()
        && let Some(e) = &mut app.book.text
    {
        e.skip_enter = true;
    }
    invalidate(hwnd);
    true
}
