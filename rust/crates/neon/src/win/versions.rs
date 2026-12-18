//! A restore always publishes to a user-selected, new .pianino. The studio
//! never adopts a version file as its working path or starts playback on load.
use super::*;
use crate::{
    notes::{Book, writing::Input},
    recovery::{Entry, Reason, Store},
};
use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};
pub(super) const TIMER: usize = 6;
pub(crate) const TEXT_ENTRY: usize = 0x1420;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Back,
    Name,
    Refresh,
    Restore,
    Row(usize),
}
pub struct Panel {
    pub rows: Vec<Entry>,
    pub selected: usize,
    pub focus: Action,
    pub name: Option<String>,
    pub error: bool,
    pub message: String,
    surrogate: Option<u16>,
    composing: bool,
}
impl Panel {
    pub fn first(&self, count: usize) -> usize {
        (self.selected / count) * count
    }
    fn notice(&mut self, s: impl Into<String>, error: bool) {
        self.message = s.into();
        self.error = error;
    }
    fn select(&mut self, i: usize) {
        self.selected = i.min(self.rows.len().saturating_sub(1));
        self.focus = Action::Row(self.selected);
        self.notice("", false);
    }
    fn character(&mut self, unit: u16) {
        let Some(s) = self.name.as_mut() else { return };
        let prev = self.surrogate.take();
        let c = match unit {
            0xd800..=0xdbff => {
                self.surrogate = Some(unit);
                return;
            }
            0xdc00..=0xdfff => prev.and_then(|high| char::decode_utf16([high, unit]).next()?.ok()),
            _ => char::from_u32(u32::from(unit)),
        };
        if let Some(c) = c.filter(|x| !x.is_control())
            && s.chars().count() < 64
        {
            s.push(c);
            self.notice("", false);
        }
    }
}
type Write = JoinHandle<Result<(), String>>;
pub struct History {
    store: Option<Store>,
    pub(super) session: Option<Result<crate::session::Store, String>>,
    pub panel: Option<Panel>,
    pub warning: Option<String>,
    worker: Option<Write>,
    idle: Option<(Instant, Instant)>,
    timer: bool,
    saved: usize,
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
            warning: None,
            worker: None,
            idle: None,
            timer: false,
            saved: 0,
        }
    }
    pub(super) fn reset(&mut self) {
        self.idle = None;
        self.warning = None;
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
            _ => -1,
        }
    }
    pub(super) fn store(&self) -> Result<&Store, String> {
        self.store
            .as_ref()
            .ok_or_else(|| "Папка версий недоступна. Проверьте профиль Windows.".into())
    }
    fn finish(&mut self) {
        if let Some(worker) = self.worker.take() {
            let result = worker
                .join()
                .unwrap_or_else(|_| Err("Не удалось завершить автосохранение".into()));
            if result.is_ok() {
                self.saved += 1;
            }
            self.warning = result.err();
        }
    }
}
fn title(app: &App) -> String {
    match &app.book.text {
        Some(e) if e.independent() => e.filename().unwrap_or("Новая партия").to_owned(),
        _ => app.title.clone(),
    }
}
fn supported(app: &App) -> bool {
    app.practice.is_none()
        && app.manual.is_none()
        && app.book.rack.is_none()
        && app.book.draft.is_none()
        && app.book.batch.is_none()
}
// Input handling only arms a timer. No file reads or serialization per key.
// Cap the interval during sustained typing without queuing additional writes.
pub(super) fn edited(hwnd: Handle, app: &mut App) {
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
        .is_some_and(|w| !w.is_finished())
    {
        return;
    }
    if app.history.worker.is_some() {
        app.history.finish();
        if app.history.warning.is_none() {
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
            std::thread::Builder::new()
                .name("studio-version".into())
                .spawn(move || store.put(&bytes, Reason::Idle, &name).map(|_| ()))
                .map_err(|_| "Не удалось запустить автосохранение.".into())
        };
        match launch() {
            Ok(w) => {
                app.history.worker = Some(w);
                return;
            }
            Err(e) => {
                app.history.warning = Some(e);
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
    app.history.finish();
    let data = app.book.recovery_bytes()?;
    let result = app.history.store()?.put(&data, reason, &title(app));
    match result {
        Ok(entry) => {
            app.history.reset();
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
        store.as_mut().map_err(|s| s.clone())?.save(opened, pin)?;
    }
    Ok(())
}
/// Return true to keep the window open. Even with a full disk an explicit
/// discard is possible. Cancel is the default in both dialogs.
pub(super) fn close(hwnd: Handle, app: &mut App) -> bool {
    app.history.finish();
    let dirty = app.book.dirty();
    if dirty && !app.ci {
        source::stop(app);
        pause_practice(hwnd, app);
        let message = wide(
            "Закрыть без сохранения в рабочий файл?\n\nЧтобы вернуться и сохранить изменения, нажмите «Отмена». Неприменённые правки нот и дорожек будут потеряны.",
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
    app.history.finish();
    let list = app.history.store().and_then(Store::list);
    let error = list
        .as_ref()
        .err()
        .or(app.history.warning.as_ref())
        .cloned();
    app.history.panel = Some(Panel {
        rows: list.unwrap_or_default(),
        selected: 0,
        focus: Action::Row(0),
        name: None,
        error: error.is_some(),
        message: error.unwrap_or_default(),
        surrogate: None,
        composing: false,
    });
    app.hover = None;
    app.shifts = 0;
    if let Some(e) = &mut app.book.text {
        e.confirm = 0;
    }
    sync_layer(hwnd, app);
    invalidate(hwnd);
}
fn dismiss(hwnd: Handle, app: &mut App) {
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
    Ok(true)
}
fn act(hwnd: Handle, app: &mut App, action: Action) -> Result<(), String> {
    let panel = app.history.panel.as_mut().unwrap();
    match action {
        Action::Back if panel.name.is_some() => {
            panel.name = None;
            panel.surrogate = None;
            panel.select(panel.selected);
        }
        Action::Back => dismiss(hwnd, app),
        Action::Name if panel.name.is_none() => {
            if app.book.is_home() && app.book.text.is_none() {
                return Err("Нет открытой композиции или черновика.".into());
            }
            panel.name = Some(String::new());
            panel.focus = Action::Name;
            panel.notice("", false);
        }
        Action::Name => {
            let name = panel.name.as_ref().unwrap().trim().to_owned();
            if name.is_empty() {
                return Err("Введите название версии".into());
            }
            app.history.finish();
            let bytes = app.book.recovery_bytes()?;
            let store = app.history.store()?;
            let entry = store.put(&bytes, Reason::Manual, &name)?;
            let rows = store.list()?;
            app.history.reset();
            let panel = app.history.panel.as_mut().unwrap();
            panel.name = None;
            panel.surrogate = None;
            panel.rows = rows;
            panel.select(panel.rows.iter().position(|x| x == &entry).unwrap_or(0));
            panel.notice(
                "Версия сохранена. Рабочий файл остался без изменений.",
                false,
            );
        }
        _ if panel.name.is_some() => {}
        Action::Row(i) => panel.select(i),
        Action::Refresh => {
            app.history.finish();
            let rows = app.history.store()?.list()?;
            let panel = app.history.panel.as_mut().unwrap();
            panel.rows = rows;
            panel.select(0);
        }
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
fn key(panel: &mut Panel, k: usize, page: usize) -> Option<Action> {
    if k == 27 {
        return Some(Action::Back);
    }
    if k == 9 {
        let actions: &[_] = if panel.name.is_some() {
            &[Action::Name, Action::Back]
        } else {
            &[
                Action::Row(panel.selected),
                Action::Restore,
                Action::Name,
                Action::Refresh,
                Action::Back,
            ]
        };
        let i = actions.iter().position(|x| *x == panel.focus).unwrap_or(0);
        // SAFETY: transient state in the window's keyboard queue.
        let step = if unsafe { GetKeyState(16) } < 0 {
            actions.len() - 1
        } else {
            1
        };
        panel.focus = actions[(i + step) % actions.len()];
        return None;
    }
    if let Some(name) = &mut panel.name {
        if k == 8 {
            name.pop();
            panel.surrogate = None;
        }
        return (k == 13).then_some(panel.focus);
    }
    let i = panel.selected;
    Some(match k {
        0x26 => Action::Row(i.saturating_sub(1)),
        0x28 => Action::Row(i + 1),
        0x24 => Action::Row(0),
        0x23 => Action::Row(panel.rows.len().saturating_sub(1)),
        0x21 => Action::Row(i.saturating_sub(page)),
        0x22 => Action::Row(i + page),
        13 if matches!(panel.focus, Action::Row(_)) => Action::Restore,
        13 => panel.focus,
        _ => return None,
    })
}
pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    l: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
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
            key(p, wp, l.version_count())
        }
        0x100 => return true,
        0x102 => {
            p.character(wp as u16);
            None
        }
        0x201 => l.version_hit(p, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x20a if p.name.is_none() => key(
            p,
            if (wp >> 16) as i16 > 0 { 0x26 } else { 0x28 },
            l.version_count(),
        ),
        0x200 | 0x202..=0x20e => return true,
        0x08 => {
            p.composing = false;
            p.surrogate = None;
            return false;
        }

        _ => return false,
    };
    if let Some(a) = action
        && let Err(error) = act(hwnd, app, a)
        && let Some(p) = &mut app.history.panel
    {
        p.notice(error, true)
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
