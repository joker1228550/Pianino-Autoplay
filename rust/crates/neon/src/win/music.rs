//! Scan selected files on a reader thread. It never touches the index,
//! player, window or previous profile. Only the live panel can commit a batch.
use super::*;
use crate::{
    collection::View,
    library::{Id, Library, TagEdit},
    notes::writing::Input,
};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

mod audit;
pub(crate) mod codec;
pub(crate) mod covers;
mod import_feedback;
pub(crate) mod legacy;
pub(crate) mod quick;
mod resume;
mod scan;
pub use audit::Audit;
pub use resume::{Pane, ResumeAction};
pub(super) use scan::Scan;
mod sets;
mod storage;
mod transfer;
pub use sets::{Picker, SetAction};
pub use transfer::{Command, Stage, Transfer};
#[cfg(test)]
mod import_tests;

pub(super) const TIMER: usize = 7;
type Files = Vec<(PathBuf, [u8; 32])>;
const LIMIT: usize = 10_000;
const CANCELLED: &str = "Импорт отменён. Список не изменился.";
const DRAINING: &str = "Импорт отменён. Завершаем чтение. Esc — в студию.";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Back,
    Insert,
    Append,
    Queue,
    Archive,
    Duplicates,
    Locate,
    SaveStudio,
    Session,
    Preserved,
    Arrange,
    Up,
    Down,
    Clear,
    Restore,
    Add,
    Folder,
    Search,
    Sets,
    Starred,
    Sort,
    All,
    Reset,
    Details,
    Review,
    TagAdd,
    TagRemove,
    TagReplace,
    Number,
    Verified,
    Favorite,
    Name,
    Remove,
    Undo,
    Open,
    Cover(usize),
    Row(usize),
    Mark(usize),
}
use Action::*;
#[derive(PartialEq, Eq)]
enum Confirm {
    Studio(Option<(Id, [u8; 32])>, Option<Id>),
    Clear(Option<Id>, Vec<Id>),
    Remove(Vec<Id>),
    Changed(Id, [u8; 32]),
}

pub struct Card {
    pub ids: Vec<Id>,
    pub editing: Option<Action>,
    pub all_checked: bool,
    pub checked_count: usize,
    pub first: usize,
    pub last: usize,
    pub common_tags: Vec<String>,
    pub tag_page: usize,
}
pub struct Panel {
    pub art: covers::Art,
    pub resume: Option<Pane>,
    pub legacy: Option<legacy::Pane>,
    writer: Option<storage::Writer>,
    performance_after_save: bool,
    saves: usize,
    pub audit: Option<Audit>,
    audit_lane: pianino_neon::queue_work::Lane<Result<crate::audit::Report, String>>,
    pub arranging: bool,
    pub transfer: Option<Transfer>,
    pub picker: Option<Picker>,
    pub card: Option<Card>,
    pub lib: Library,
    pub deck: playlist::Deck,
    pub view: View,
    pub focus: Action,
    // Only an explicit Back restores the initiating Studio/Home control.
    // Installing another document closes without this old focus intent.
    return_focus: Option<usize>,
    pub name: Option<String>,
    pub message: String,
    pub error: bool,
    pub favorite_count: usize,
    confirm: Option<Confirm>,
    surrogate: Option<u16>,
    composing: bool,
    scan: Option<Scan>,
    scan_displayed: (usize, usize),
    import_feedback: Option<import_feedback::Feedback>,
}
impl Panel {
    fn new(lib: Library, deck: playlist::Deck, scan: Option<Scan>, selected: Option<Id>) -> Self {
        let mut panel = Self {
            art: covers::Art::default(),
            resume: None,
            legacy: None,
            writer: None,
            performance_after_save: false,
            saves: 0,
            audit: None,
            audit_lane: pianino_neon::queue_work::Lane::new("music-duplicates"),
            arranging: false,
            transfer: None,
            picker: None,
            card: None,
            lib,
            deck,
            view: View::default(),
            focus: Row(0),
            return_focus: None,
            name: None,
            message: String::new(),
            error: false,
            favorite_count: 0,
            confirm: None,
            surrogate: None,
            composing: false,
            scan,
            scan_displayed: (0, 0),
            import_feedback: None,
        };
        panel.rebuild(selected);
        if let Some(notice) = panel.lib.interrupted_notice() {
            panel.notice(notice, false);
        }
        panel.finish_cancelled_import();
        if panel.cancelling() {
            panel.notice(DRAINING, false);
        }
        panel
    }
    pub(super) fn accessibility_writing(&self) -> bool {
        self.writer.is_some()
    }
    pub fn saving(&self) -> bool {
        matches!(self.confirm, Some(Confirm::Studio(..)))
    }
    pub fn clearing(&self) -> bool {
        matches!(self.confirm, Some(Confirm::Clear(..)))
    }
    pub fn restorable(&self) -> bool {
        if self.view.set.is_some() {
            self.lib.can_undo_exclude()
        } else {
            self.lib.can_undo()
        }
    }
    pub(super) fn can_hover_drop(&self) -> bool {
        self.legacy.is_none()
            && self.art.editor.is_none()
            && self.resume.is_none()
            && self.writer.is_none()
            && self.audit.is_none()
            && self.transfer.is_none()
            && !self.deck.open
            && !self.busy()
            && self.name.is_none()
            && self.card.is_none()
            && self.picker.is_none()
    }
    pub fn busy(&self) -> bool {
        self.scan.is_some()
    }
    pub fn cancelling(&self) -> bool {
        self.scan.as_ref().is_some_and(Scan::cancelled)
    }
    pub fn progress(&self) -> Option<(usize, usize)> {
        self.scan.as_ref()?.progress()
    }
    fn cancel_import(&mut self) -> bool {
        if !self.scan.as_ref().is_some_and(Scan::cancel) {
            return false;
        }
        self.notice(DRAINING, false);
        true
    }
    fn finish_import(&mut self) -> bool {
        let Some(completed) = Scan::take_finished(&mut self.scan) else {
            return false;
        };
        self.import_feedback = None;
        let scan::Completed::Ready(result) = completed else {
            self.notice(CANCELLED, false);
            return true;
        };
        let keep = self.view.selected(&self.lib);
        // The reader's late success is discarded before this sole commit
        // point whenever the request has been cancelled or its view closed.
        let before = result.as_ref().ok().and_then(|_| {
            pianino_neon::appearance::system::motion_allowed()
                .then(|| import_feedback::snapshot(&self.lib))
        });
        match result.and_then(|files| self.lib.add(files)) {
            Ok(n) => {
                if n > 0 {
                    self.import_feedback = before.and_then(|old| {
                        import_feedback::Feedback::committed(
                            &old,
                            &self.lib,
                            std::time::Instant::now(),
                        )
                    });
                }
                let focus = self.focus;
                self.rebuild(keep);
                if focus == Search {
                    self.focus = Search;
                }
                self.notice(
                    format!("Добавлено или восстановлено  {n}. Повторы пропущены."),
                    false,
                );
            }
            Err(e) => self.notice(format!("Группа не добавлена. {e}"), true),
        }
        true
    }
    pub fn import_accent(&self, id: Id, now: std::time::Instant) -> Option<i32> {
        if !pianino_neon::appearance::system::motion_allowed() {
            return None;
        }
        self.import_feedback.as_ref()?.accent(id, now)
    }
    fn advance_import_feedback(&mut self, now: std::time::Instant) -> bool {
        if !pianino_neon::appearance::system::motion_allowed()
            || self
                .import_feedback
                .as_ref()
                .is_some_and(|effect| effect.expired(now))
        {
            self.import_feedback = None;
        }
        self.import_feedback.is_some()
    }
    fn finish_cancelled_import(&mut self) {
        if self.cancelling() {
            self.finish_import();
        }
    }
    pub fn removing(&self) -> bool {
        matches!(self.confirm, Some(Confirm::Remove(_)))
    }
    pub fn changed(&self) -> bool {
        matches!(self.confirm, Some(Confirm::Changed(..)))
    }
    fn rebuild(&mut self, keep: Option<Id>) {
        self.favorite_count = self.lib.songs().iter().filter(|s| s.favorite).count();
        self.view.rebuild(&self.lib, keep);
        self.focus = Row(self.view.current);
        self.confirm = None;
    }
    fn notice(&mut self, message: impl Into<String>, error: bool) {
        self.message = message.into();
        self.error = error;
    }
    fn focus_row(&mut self, i: usize, toggle: bool, range: bool) {
        self.view.select(&self.lib, i, toggle, range);
        self.focus = Row(self.view.current);
    }
    fn edit(&mut self, unit: u16) {
        let field = if let Some(s) = &mut self.name {
            s
        } else if self.focus == Search {
            &mut self.view.query
        } else {
            return;
        };
        if unit == 8 {
            field.pop();
            self.surrogate = None;
        } else {
            let prev = self.surrogate.take();
            let c = match unit {
                0xd800..=0xdbff => {
                    self.surrogate = Some(unit);
                    return;
                }
                0xdc00..=0xdfff => {
                    prev.and_then(|high| char::decode_utf16([high, unit]).next()?.ok())
                }
                _ => char::from_u32(u32::from(unit)),
            };
            let Some(c) = c.filter(|c| !c.is_control()) else {
                return;
            };
            let tags = self
                .card
                .as_ref()
                .is_some_and(|c| matches!(c.editing, Some(TagAdd | TagRemove | TagReplace)));
            if field.chars().count()
                >= if tags {
                    560
                } else if self.picker.is_some() {
                    64
                } else {
                    96
                }
            {
                return;
            }
            field.push(c);
        }
        self.confirm = None;
        self.notice("", false);
        if self.name.is_none() {
            self.view.filter(&self.lib, None);
        }
    }
}

pub(super) fn accessibility_snapshot(app: &App) -> bool {
    app.music
        .as_ref()
        .is_some_and(|p| p.view.snapshot_current(&p.lib))
}

/// UI Automation shares the actual command path, including the two explicit
/// confirmations, the live writer guard, and source digest checks in Open.
pub(super) fn accessibility_action(hwnd: Handle, app: &mut App, action: Action) {
    let Some(p) = app.music.as_ref() else {
        return;
    };
    if !p.view.snapshot_current(&p.lib)
        || p.writer.is_some()
        || p.resume.is_some()
        || p.legacy.is_some()
        || p.art.editor.is_some()
        || p.audit.is_some()
        || p.transfer.is_some()
        || p.deck.open
        || p.picker.is_some()
    {
        return;
    }
    if let Err(reason) = act(hwnd, app, action)
        && let Some(p) = app.music.as_mut()
    {
        p.notice(reason, true);
    }
    invalidate(hwnd);
}
pub(super) fn accessibility_select(app: &mut App, id: Id, operation: u8) -> bool {
    let Some(p) = app.music.as_mut() else {
        return false;
    };
    if !p.view.snapshot_current(&p.lib)
        || p.writer.is_some()
        || p.name.is_some()
        || p.card.is_some()
    {
        return false;
    }
    let Some(index) = p
        .view
        .rows()
        .iter()
        .position(|&i| p.lib.songs()[i].id == id)
    else {
        return false;
    };
    match operation {
        0 => p.focus_row(index, false, false),
        1 => {
            p.view.follow_cursor();
            p.view.set_mark(id, true);
            p.view.current = index;
            p.focus = Row(index);
        }
        2 => {
            p.view.set_mark(id, false);
        }
        _ => {
            p.view.follow_cursor();
            p.view.current = index;
            p.focus = Row(index);
        }
    }
    p.confirm = None;
    true
}
pub(super) fn accessibility_value(app: &mut App, value: &str) -> bool {
    if value.chars().count() > 96 || value.chars().any(char::is_control) {
        return false;
    }
    let Some(p) = app.music.as_mut() else {
        return false;
    };
    if !p.view.snapshot_current(&p.lib)
        || p.writer.is_some()
        || p.card.is_some()
        || p.picker.is_some()
    {
        return false;
    }
    if let Some(name) = p.name.as_mut() {
        *name = value.into();
    } else {
        p.view.query = value.into();
        p.view.filter(&p.lib, None);
        p.focus = Search;
    }
    p.confirm = None;
    p.surrogate = None;
    p.composing = false;
    p.notice("", false);
    true
}

pub(super) fn accessibility_set_stamp(app: &App, action: SetAction) -> Option<String> {
    app.music.as_ref()?.set_stamp(action)
}

pub(super) fn accessibility_set_enabled(app: &App, action: SetAction) -> bool {
    app.music.as_ref().is_some_and(|p| p.set_enabled(action))
}

pub(super) fn accessibility_set_action(hwnd: Handle, app: &mut App, action: SetAction) {
    if let Some(p) = &mut app.music
        && let Err(error) = p.set_action(action)
    {
        p.notice(error, true);
    }
    invalidate(hwnd);
}

pub(super) fn accessibility_set_focus(app: &mut App, action: SetAction) {
    if let Some(picker) = app.music.as_mut().and_then(|p| p.picker.as_mut()) {
        // UIA may SetFocus immediately before Invoke. Focus is not
        // selection: changing the destination here would retire the very
        // provider the client is about to invoke, and change delete scope.
        picker.focus = action;
    }
}

pub(super) fn accessibility_set_name(app: &mut App, value: &str) -> bool {
    if value.chars().count() > 64 || value.chars().any(char::is_control) {
        return false;
    }
    let Some(p) = app
        .music
        .as_mut()
        .filter(|p| p.set_enabled(SetAction::Name))
    else {
        return false;
    };
    let Some(name) = &mut p.name else {
        return false;
    };
    *name = value.into();
    p.surrogate = None;
    p.notice("", false);
    true
}

pub(super) fn accessibility_resume(hwnd: Handle, app: &mut App, action: ResumeAction) {
    resume::accessible_action(hwnd, app, action);
}
pub(super) fn metric(app: &App, k: usize) -> isize {
    if (600..=639).contains(&k) {
        return legacy::metric(app.music.as_ref(), k);
    }
    let Some(p) = &app.music else {
        return if k == 190 { 0 } else { -1 };
    };
    match k {
        295..=314 => p.art.metric(k, p.view.selected(&p.lib)),
        288 => p.progress().map_or(0, |v| v.0 as isize),
        289 => p.progress().map_or(0, |v| v.1 as isize),
        291 => isize::from(p.message.starts_with("Добавлено или восстановлено  0.")),
        292 => isize::from(p.message.starts_with("Импорт отменён")),
        293 => isize::from(p.focus == Folder),
        294 => isize::from(p.focus == Add),
        281 => p.resume.is_some() as isize,
        282 => p
            .resume
            .as_ref()
            .and_then(|r| r.song)
            .map_or(0, |s| s.id as isize),
        283 => p
            .resume
            .as_ref()
            .and_then(|r| r.song)
            .map_or(0, |s| s.frame as isize),
        284 => p.resume.as_ref().is_some_and(|r| r.pin.is_some()) as isize,
        285 => p.error as isize,
        277 => p.saving() as isize,
        278 => app.music_link.map_or(0, |s| s.0 as isize),
        279 => p
            .lib
            .songs()
            .iter()
            .filter(|s| {
                s.path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pianino"))
            })
            .count() as isize,
        280 => p.saves as isize,
        270..=276 => audit::metric(p, k),
        261 => p.arranging as isize,
        262 => p.clearing() as isize,
        263 => p.view.selected(&p.lib).unwrap_or(0) as isize,
        264..=266 => p.view.song(&p.lib, k - 264).map_or(0, |s| s.id as isize),
        267 => p.view.set.unwrap_or(0) as isize,
        268 => p.restorable() as isize,
        269 => match &p.confirm {
            Some(Confirm::Clear(_, ids)) => ids.len() as isize,
            _ => 0,
        },
        250..=260 | 287 => transfer::metric(app, p, k),
        240..=249 => p.set_metric(k),
        237 => p.card.as_ref().map_or(-1, |c| c.tag_page as isize),
        230 => p.card.is_some() as isize,
        231 => (p.card.is_some() && p.name.is_some()) as isize,
        232 => p.lib.songs().iter().filter(|s| p.lib.checked(s.id)).count() as isize,
        233 => p
            .view
            .selected(&p.lib)
            .map_or(-1, |id| p.lib.tags(id).len() as isize),
        234 => p.view.unchecked as isize,
        235 => p.card.as_ref().map_or(0, |c| c.ids.len() as isize),
        236 => (p.card.is_some() && p.error) as isize,
        190 => 1,
        191 => p.lib.songs().len() as isize,
        192 => p.view.rows().len() as isize,
        193 => p.view.marked().len() as isize,
        194 => p.view.current as isize,
        195 => p.favorite_count as isize,
        196 => p.lib.can_undo() as isize,
        197 => p.error as isize,
        198 => (p.busy() || p.writer.is_some()) as isize,
        199 => p.name.is_some() as isize,
        200 => isize::from(
            p.error
                && p.message.contains("Файл MIDI обрывается")
                && !p.message.contains("truncated")
                && !p.message.contains("chunk or event"),
        ),
        _ => -1,
    }
}
pub(super) fn directory(ci: bool) -> Option<PathBuf> {
    if ci {
        std::env::var_os("PIANINO_LIBRARY_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    } else {
        sc::location().map(|p| p.with_file_name("Music"))
    }
}
pub(super) fn open(hwnd: Handle, app: &mut App) {
    open_at(hwnd, app, None);
}

pub(super) fn open_at(hwnd: Handle, app: &mut App, selected: Option<Id>) {
    if !source::available(app)
        || app.book.open
        || app.practice.is_some()
        || app.music.is_some()
        || !app.quick_music.can_open()
        || app.player.read().0.busy()
    {
        return;
    }
    let dir = directory(app.ci);
    let deck = playlist::Deck::new(dir.clone());
    let load = dir
        .ok_or_else(|| "Папка музыки недоступна. Проверьте профиль Windows.".to_owned())
        .and_then(Library::open);
    let lib = match load {
        Ok(lib) => lib,
        Err(e) => {
            if app.ci {
                app.hud_error = Some(e);
            } else {
                // SAFETY: this modal call retains none of the UTF-16 buffers.
                unsafe {
                    MessageBoxW(hwnd, wide(&e).as_ptr(), wide("Моя музыка").as_ptr(), 0x30);
                }
            }
            return;
        }
    };
    let mut panel = Panel::new(lib, deck, app.retired_music_scan.take(), selected);
    panel.return_focus = app.focus;
    app.music = Some(panel);
    covers::sync(hwnd, app, &client_layout(hwnd));
    app.hover = None;
    app.shifts = 0;
    sync_layer(hwnd, app);
    invalidate(hwnd)
}
/// Called only after the main Studio's explicit snapshot confirmation.
pub(super) fn save_for_performance(hwnd: Handle, app: &mut App) -> Result<(), String> {
    if app.book.is_home() || app.book.dirty() || app.music_link.is_some() {
        return Err("Нужна открытая сохранённая композиция без привязки.".into());
    }
    let bytes = app.book.recovery_bytes()?;
    let title = app.title.clone();
    open(hwnd, app);
    let p = app.music.as_mut().ok_or("Библиотека недоступна.")?;
    storage::start_write(
        hwnd,
        p,
        storage::Task::Save {
            bytes,
            title,
            link: None,
            set: None,
        },
    )?;
    p.performance_after_save = true;
    Ok(())
}

pub(super) fn supported_file(path: &Path) -> bool {
    crate::notes::loading::supported(path)
}
pub(super) fn read(path: &Path) -> Result<(Input, [u8; 32]), String> {
    let loaded = crate::notes::loading::read(path, true, &AtomicBool::new(false))?;
    Ok((loaded.input, loaded.digest))
}
fn prepare(
    paths: Vec<PathBuf>,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, usize),
) -> Result<Files, String> {
    let mut files = Vec::new();
    for path in paths {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Импорт отменён".into());
        }
        if path.is_absolute() && fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            let start = files.len();
            for item in fs::read_dir(path).map_err(|_| "Нет доступа к выбранной папке")?
            {
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Импорт отменён".into());
                }
                let item = item.map_err(|_| "Не удалось прочитать список файлов")?;
                if item
                    .file_type()
                    .map_err(|_| "Не удалось проверить файл")?
                    .is_file()
                    && supported_file(&item.path())
                {
                    files.push(item.path());
                    if files.len() > LIMIT {
                        return Err("В одной группе можно добавить до 10 000 файлов".into());
                    }
                }
            }
            files[start..].sort();
        } else {
            files.push(path);
        }
        if files.len() > LIMIT {
            return Err("В одной группе можно добавить до 10 000 файлов".into());
        }
    }
    if files.is_empty() {
        return Err("В папке нет MIDI, TXT или проектов Pianino".into());
    }
    let total = files.len();
    progress(0, total);
    let mut valid = Vec::with_capacity(total);
    for path in files {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Импорт отменён".into());
        }
        let loaded = crate::notes::loading::read(&path, true, cancelled).map_err(|why| {
            format!(
                "{} — {why}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )
        })?;
        if cancelled.load(Ordering::Relaxed) {
            return Err("Импорт отменён".into());
        }
        valid.push((path, loaded.digest));
        progress(valid.len(), total);
    }
    Ok(valid)
}
fn start(hwnd: Handle, p: &mut Panel, paths: Vec<PathBuf>, ci: bool) -> Result<(), String> {
    p.finish_cancelled_import();
    if paths.is_empty() || p.busy() {
        return Ok(());
    }
    // Only the private test process can hold a batch at a known file boundary.
    let pause = ci
        && paths.len() == 1
        && std::env::var_os("PIANINO_PAUSE_SCAN")
            .is_some_and(|name| paths[0].file_name() == Some(name.as_os_str()));
    // Obtain the completion route before creating a reader. A failed timer
    // must never leave an unowned worker running behind a reusable panel.
    // SAFETY: owned timer, no callback, no data pointers.
    if unsafe { SetTimer(hwnd, TIMER, 80, 0) } == 0 {
        return Err("Импорт недоступен".into());
    }
    let scan = Scan::spawn(move |flag, worker| {
        prepare(paths, flag, |done, total| {
            worker.update(done, total);
            if pause && done == 1 {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                while !flag.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        })
    });
    match scan {
        Ok(scan) => {
            p.scan = Some(scan);
            p.import_feedback = None;
            p.scan_displayed = (0, 0);
        }
        Err(error) => {
            stop_timer(hwnd);
            return Err(error);
        }
    }
    p.notice(
        "Проверяем файлы. Esc отменит добавление всей группы.",
        false,
    );
    Ok(())
}
pub(super) fn drop_paths(hwnd: Handle, app: &mut App, paths: Vec<PathBuf>) {
    if let Some(p) = app.music.as_mut().filter(|p| p.can_hover_drop()) {
        p.confirm = None;
        if let Err(error) = start(hwnd, p, paths, app.ci) {
            p.notice(error, true);
        }
    }
}
fn stop_timer(hwnd: Handle) {
    // SAFETY: only the library's own timer is stopped.
    unsafe {
        KillTimer(hwnd, TIMER);
    }
}
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    let Some(p) = &mut app.music else {
        drain_retired_import(hwnd, app);
        return;
    };
    if p.legacy.is_some() {
        legacy::tick(hwnd, app);
        return;
    }
    if p.writer.is_some() {
        storage::finish(hwnd, app);
        return;
    }
    if let Some(a) = &mut p.audit {
        a.tick(hwnd);
        return;
    }
    if p.transfer.is_some() {
        transfer::tick(hwnd, app);
        return;
    }
    if p.scan.is_none() {
        let had_feedback = p.import_feedback.is_some();
        if !p.advance_import_feedback(std::time::Instant::now()) {
            stop_timer(hwnd);
        }
        if had_feedback {
            invalidate(hwnd);
        }
        return;
    }
    if !p.finish_import() {
        // Existing timer coalesces fast readers into one repaint per tick.
        if let Some(counts) = p.progress()
            && p.scan_displayed != counts
        {
            p.scan_displayed = counts;
            invalidate(hwnd);
        }
        return;
    }
    if p.import_feedback.is_none() {
        stop_timer(hwnd);
    }
    invalidate(hwnd)
}
/// A closed library owns no commit authority. App keeps the one cancelled
/// reader alive until terminal/join, including while another view is open.
pub(super) fn drain_retired_import(hwnd: Handle, app: &mut App) -> bool {
    let _ = Scan::take_finished(&mut app.retired_music_scan);
    if app.retired_music_scan.is_none() {
        if app.music.is_none() {
            stop_timer(hwnd);
        }
        false
    } else {
        true
    }
}
fn retire_scan(visible: &mut Option<Scan>, retired: &mut Option<Scan>) {
    debug_assert!(retired.is_none());
    if let Some(scan) = visible.as_ref() {
        scan.cancel();
    }
    *retired = visible.take();
    let _ = Scan::take_finished(retired);
}
pub(super) fn close(hwnd: Handle, app: &mut App) {
    covers::stop(hwnd);
    if let Some(mut panel) = app.music.take() {
        retire_scan(&mut panel.scan, &mut app.retired_music_scan);
    }
    drain_retired_import(hwnd, app);
    app.focus = None;
    app.hover = None;
    app.shifts = 0;
    app.quick_music.reload(app.ci);
    sync_layer(hwnd, app);
}
fn return_to_source(hwnd: Handle, app: &mut App) {
    let focus = app.music.as_ref().and_then(|panel| panel.return_focus);
    close(hwnd, app);
    // This is the user's Back action. The ordinary close path used by
    // asynchronous document/session replacement never restores this intent.
    app.focus = focus;
    accessibility::product_focus();
}
fn load_song(hwnd: Handle, app: &mut App, confirmed: Option<Confirm>) -> Result<(), String> {
    if app.book.dirty() {
        return Err("Сохраните правки текущей партии перед открытием другой.".into());
    }
    let p = app.music.as_ref().unwrap();
    let s = p.view.unique(&p.lib)?.clone();
    let accepted = match confirmed {
        Some(Confirm::Changed(id, digest)) if id == s.id => Some(digest),
        _ => None,
    };
    document::open_library(hwnd, app, s, accepted, false)
}

pub(super) fn load_notice(app: &mut App, text: impl Into<String>, error: bool) {
    // Only the pre-load intent may be held here. The actual one-shot
    // navigation is owned by Pending::destination and dropped on cancel.
    app.quick_music.performance_after_load = None;
    if let Some(p) = &mut app.music {
        p.notice(text, error);
    } else {
        app.quick_music.notice(text, error);
    }
}

pub(super) fn finish_loaded(
    hwnd: Handle,
    app: &mut App,
    s: crate::library::Song,
    loaded: crate::notes::loading::Loaded,
    prepared: Option<source::PreparedDocument>,
    accepted: Option<[u8; 32]>,
    performance: bool,
) -> Result<(), String> {
    let lib = if let Some(p) = &app.music {
        &p.lib
    } else {
        app.quick_music
            .library()
            .ok_or("Панель библиотеки закрыта.")?
    };
    if lib
        .songs()
        .binary_search_by_key(&s.id, |row| row.id)
        .ok()
        .is_none_or(|i| lib.songs()[i] != s)
    {
        return Err("Запись библиотеки изменилась. Откройте композицию ещё раз.".into());
    }
    lib.verify_current()?;
    let crate::notes::loading::Loaded { input, digest } = loaded;
    if digest != s.digest && accepted != Some(digest) {
        if let Some(p) = &mut app.music {
            p.confirm = Some(Confirm::Changed(s.id, digest));
        } else {
            app.quick_music.changed = Some((s.id, digest));
        }
        return Err(
            "Файл изменён. Нажмите «Обновить и открыть», чтобы принять новую версию.".into(),
        );
    }
    let take = prepared.map(|p| p.finish(app)).transpose()?;
    versions::protect(app, crate::recovery::Reason::Switch)?;
    if digest != s.digest {
        if let Some(p) = &mut app.music {
            p.lib.refresh(s.id, digest)?;
        } else {
            app.quick_music.library_mut()?.refresh(s.id, digest)?;
        }
    }
    match (input, take) {
        (Input::Score(book), Some(t)) => {
            document::install(hwnd, app, s.path, *book, t);
            app.title = s.title;
            app.music_link = Some((s.id, digest));
        }
        (Input::Draft(e), None) => {
            app.loading.invalidate();
            app.book.begin_composition(*e)?;
        }
        _ => unreachable!(),
    }
    if app.music.is_some() {
        close(hwnd, app);
    } else {
        app.quick_music.opened(s.id);
        if performance {
            if app.music_link != Some((s.id, digest)) || !game::entry_available(app) {
                app.quick_music
                    .notice("Партия не готова к игровому исполнению.", true);
            } else if let Err(error) = game::open_direct(hwnd, app) {
                app.quick_music.notice(error, true);
            }
        }
    }
    Ok(())
}

fn act(hwnd: Handle, app: &mut App, a: Action) -> Result<(), String> {
    let p = app.music.as_mut().unwrap();
    p.finish_cancelled_import();
    let confirmed = p.confirm.take();
    p.notice("", false);
    p.surrogate = None;
    if p.card.is_some() {
        return p.detail_action(a);
    }
    if let Some(text) = &p.name {
        match a {
            Back => {
                p.name = None;
                p.focus = Row(p.view.current);
            }
            Name => {
                let id = p.view.unique(&p.lib)?.id;
                p.lib.rename(id, text.trim())?;
                p.name = None;
                p.rebuild(Some(id));
                p.notice("Название в списке изменено. Имя файла сохранено.", false)
            }
            _ => {}
        }
        return Ok(());
    }
    if p.busy()
        && !matches!(
            a,
            Back | Row(_) | Mark(_) | Search | Sort | Starred | All | Reset
        )
    {
        p.notice(
            if p.cancelling() {
                DRAINING
            } else {
                "Идёт проверка файлов. Esc отменяет импорт."
            },
            false,
        );
        return Ok(());
    }
    let selected = p.view.selected(&p.lib);
    match a {
        Preserved => legacy::show(hwnd, p)?,
        Back if p.busy() => {
            if !p.cancel_import() {
                return_to_source(hwnd, app);
            }
        }
        Arrange | Back if p.arranging => {
            p.arranging = false;
            p.focus = Arrange;
        }
        Arrange => {
            p.arranging = true;
            p.focus = Row(p.view.current);
        }
        Up | Down => {
            p.view.reorder(&mut p.lib, a == Down)?;
            p.focus = Row(p.view.current);
            let scope = if p.view.set.is_some() {
                "В подборке"
            } else {
                "В библиотеке"
            };
            p.notice(
                format!(
                    "{scope} позиция {} из {}.",
                    p.view.current + 1,
                    p.view.rows().len()
                ),
                false,
            );
        }
        Clear => {
            let set = p.view.set;
            let ids = if set.is_some() {
                p.lib.ordered_ids(set)
            } else {
                p.view.visible_ids(&p.lib)
            };
            if ids.is_empty() {
                return Err("Список уже пуст.".into());
            }
            let count = ids.len();
            if !matches!(&confirmed,Some(Confirm::Clear(scope,previous)) if *scope==set && previous==&ids)
            {
                let scope = if set.is_some() {
                    format!(
                        "Очистить всю подборку, включая скрытые записи ({count})? Музыка останется в библиотеке."
                    )
                } else if count == p.lib.songs().len() {
                    format!(
                        "Очистить всю библиотеку ({count})? Файлы останутся на диске. Доступна отмена."
                    )
                } else {
                    format!(
                        "Убрать из библиотеки все показанные записи ({count})? Остальные записи и файлы сохранятся."
                    )
                };
                p.confirm = Some(Confirm::Clear(set, ids));
                p.focus = Clear;
                p.notice(scope, false);
                return Ok(());
            }
            if let Some(id) = set {
                p.lib.exclude(id, &ids)?
            } else {
                p.lib.remove(&ids)?
            }
            p.rebuild(None);
            p.notice(
                format!("Убрано записей  {count}. Файлы сохранены. Нажмите «Вернуть» для отмены."),
                false,
            );
        }
        Restore => {
            if p.view.set.is_some() {
                p.lib.undo_exclude()?
            } else {
                p.lib.undo()?
            }
            p.rebuild(selected);
            p.notice("Последняя удалённая группа восстановлена.", false);
        }
        Back => return_to_source(hwnd, app),
        Insert | Append => {
            let songs = p.view.marked_songs(&p.lib);
            if songs.is_empty() {
                return Err("Сначала выберите композиции".into());
            }
            let count = p.deck.add(&songs, a == Insert)?;
            let total = p.deck.queue.items.len();
            p.notice(
                if count == 0 {
                    "Все выбранные композиции уже в очереди.".into()
                } else {
                    format!("Очередь обновлена. Всего композиций в очереди  {total}")
                },
                false,
            );
        }
        Queue => playlist::open(hwnd, app)?,
        Locate => {
            let id = p.view.unique(&p.lib)?.id;
            if let Some(path) = document::locate(hwnd, app.ci)? {
                storage::start_write(hwnd, p, storage::Task::Locate(id, path))?;
            }
        }
        Session => resume::show(app)?,
        SaveStudio => {
            if app.book.is_home() {
                return Err("Сначала откройте или создайте композицию в студии.".into());
            }
            let link = app
                .music_link
                .filter(|(id, _)| p.lib.songs().iter().any(|s| s.id == *id));
            let set = p.view.set;
            let expected = Confirm::Studio(link, set);
            if confirmed != Some(expected) {
                let scope = if set.is_some() {
                    " и включить в подборку"
                } else {
                    ""
                };
                let verb = if link.is_some() {
                    "Обновить связанную запись"
                } else {
                    "Сохранить партию из студии"
                };
                p.confirm = Some(Confirm::Studio(link, set));
                p.focus = SaveStudio;
                p.notice(
                    format!("{verb}{scope}? Исходные файлы останутся без изменений."),
                    false,
                );
                return Ok(());
            }
            let bytes = app.book.recovery_bytes()?;
            let title = if app.title.trim().is_empty() {
                "Композиция".to_string()
            } else {
                app.title.clone()
            };
            storage::start_write(
                hwnd,
                p,
                storage::Task::Save {
                    bytes,
                    title,
                    link,
                    set,
                },
            )?;
        }
        Duplicates => audit::start_audit(hwnd, p)?,
        Archive => {
            p.transfer = Some(Transfer::new(app.last_import.is_some()));
            p.focus = Archive;
        }
        Add | Folder => {
            p.focus = a;
            let paths = if a == Folder {
                document::pick_folder(hwnd, app.ci)?
            } else {
                document::pick_music(hwnd, app.ci)?
            };
            start(hwnd, p, paths, app.ci)?;
        }
        Search => p.focus = Search,
        Sets => p.open_sets(),
        All => {
            p.view.toggle_all(&p.lib);
            p.focus = Row(p.view.current);
        }
        Details => p.open_card()?,
        TagAdd | TagRemove | TagReplace | Number | Verified => {}
        Review => {
            p.view.unchecked = !p.view.unchecked;
            p.view.filter(&p.lib, selected);
            p.focus = Row(p.view.current);
        }
        Reset
            if p.view.set.is_none()
                && p.view.query.is_empty()
                && !p.view.favorites
                && !p.view.unchecked => {}
        Reset | Starred | Sort => {
            match a {
                Reset => p.view.reset_filters(&p.lib),
                Sort => p.view.resort(&p.lib),
                _ => {
                    p.view.favorites = !p.view.favorites;
                    p.view.filter(&p.lib, selected);
                }
            }
            p.focus = Row(p.view.current);
        }
        Cover(i) => {
            covers::open(p, i)?;
        }
        Row(i) | Mark(i) => {
            // SAFETY: modifier query for a click or key in the foreground client.
            let (ctrl, shift) = unsafe { (GetKeyState(17) < 0, GetKeyState(16) < 0) };
            p.focus_row(i, ctrl || matches!(a, Mark(_)), shift);
        }
        Name => {
            p.view.unique(&p.lib)?;
            p.name = Some(String::new());
            p.focus = Name;
        }
        Favorite => {
            let ids = p.view.ids();
            if ids.is_empty() {
                return Err("Выберите композиции".into());
            }
            let yes = p
                .lib
                .songs()
                .iter()
                .any(|s| p.view.marked().contains(&s.id) && !s.favorite);
            p.lib.favorite(&ids, yes)?;
            p.rebuild(selected);
        }
        Remove => {
            let ids = p.view.ids();
            if ids.is_empty() {
                return Err("Выберите записи для удаления из списка".into());
            }
            if confirmed != Some(Confirm::Remove(ids.clone())) {
                p.notice(format!("Убрать из списка {}? Файлы останутся на диске. Повторите нажатие для подтверждения.",ids.len()),false);
                p.confirm = Some(Confirm::Remove(ids));
                return Ok(());
            }
            let index = p.view.current;
            p.lib.remove(&ids)?;
            p.rebuild(None);
            p.focus_row(index, false, false);
            p.notice(
                "Записи убраны из списка. «Вернуть» отменяет последнее удаление.",
                false,
            )
        }
        Undo => {
            p.lib.undo()?;
            p.rebuild(selected);
            p.notice("Записи вернулись на прежние места.", false)
        }
        Open => load_song(hwnd, app, confirmed)?,
    }
    Ok(())
}
fn key(p: &mut Panel, wp: usize, page: usize) -> Option<Action> {
    if wp == 27 {
        if !p.busy() && p.name.is_none() && p.focus == Search {
            p.view.query.clear();
            p.view.filter(&p.lib, None);
            p.focus = Row(p.view.current);
            p.notice("", false);
            return None;
        }
        if p.confirm.is_some() {
            p.confirm = None;
            p.notice("", false);
            return None;
        }
        return Some(Back);
    }
    if wp == 9 {
        p.confirm = None;
        p.notice("", false);
        let buttons: &[_] = if let Some(c) = &p.card {
            if let Some(a) = c.editing {
                &[a, Back]
            } else {
                &[Back, TagAdd, TagRemove, TagReplace, Number, Verified]
            }
        } else if p.name.is_some() {
            &[Name, Back]
        } else if p.arranging && !p.busy() {
            &[
                Add,
                Folder,
                Search,
                Sets,
                Starred,
                Sort,
                All,
                Reset,
                Details,
                Preserved,
                Arrange,
                Row(p.view.current),
                Session,
                Duplicates,
                Locate,
                SaveStudio,
                Up,
                Down,
                Clear,
                Restore,
                Back,
            ]
        } else {
            &[
                Add,
                Folder,
                Search,
                Sets,
                Starred,
                Sort,
                All,
                Reset,
                Details,
                Review,
                Arrange,
                Row(p.view.current),
                Cover(p.view.current),
                Insert,
                Append,
                Queue,
                Archive,
                Session,
                Favorite,
                Name,
                Remove,
                Undo,
                Open,
                Back,
            ]
        };
        let i = buttons.iter().position(|x| *x == p.focus).unwrap_or(0);
        // SAFETY: modifier state for this key, on the UI thread.
        let step = if unsafe { GetKeyState(16) } < 0 {
            buttons.len() - 1
        } else {
            1
        };
        p.focus = buttons[(i + step) % buttons.len()];
        return None;
    }
    if wp == 8 {
        p.edit(8);
        return None;
    }
    if p.name.is_some() {
        return (wp == 13).then_some(p.focus);
    }
    if let Some(c) = &mut p.card {
        let last = c.common_tags.len().saturating_sub(1) / 4;
        match wp {
            0x21 | 0x26 => c.tag_page = c.tag_page.saturating_sub(1),
            0x22 | 0x28 => c.tag_page = (c.tag_page + 1).min(last),
            _ => {}
        }
        return (wp == 13).then_some(p.focus);
    }
    let i = p.view.current;
    if p.focus == Search && wp == 13 {
        return Some(Row(i));
    }
    Some(match wp {
        13 if matches!(p.focus, Row(_)) => Open,
        13 => p.focus,
        32 if matches!(p.focus, Row(_)) => Mark(i),
        0x24 => Row(0),
        0x23 => Row(p.view.rows().len().saturating_sub(1)),
        0x26 => Row(i.saturating_sub(1)),
        0x28 => Row(i + 1),
        0x21 => Row(i.saturating_sub(page)),
        0x22 => Row(i + page),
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
    if app.music.as_ref().is_some_and(|p| p.legacy.is_some()) {
        return legacy::route(hwnd, app, l, msg, wp, lp);
    }
    if let Some(p) = app.music.as_mut()
        && p.art.editor.is_some()
    {
        return covers::route(hwnd, p, app.ci, l, msg, wp, lp);
    }
    if app.music.as_ref().is_some_and(|p| p.resume.is_some()) {
        return resume::route(hwnd, app, l, msg, wp, lp);
    }
    if app.music.as_ref().is_some_and(|p| p.writer.is_some()) {
        if msg == 0x233 {
            let _ = document::music_drop(wp);
            return true;
        }
        return matches!(msg,0x10|0x100..=0x105|0x200..=0x20e|ime::CHARACTER);
    }
    if let Some(p) = &mut app.music
        && p.audit.is_some()
    {
        return audit::route(hwnd, p, l, msg, wp, lp);
    }

    if app.music.as_ref().is_some_and(|p| p.transfer.is_some()) {
        return transfer::route(hwnd, app, l, msg, wp, lp);
    }
    if app.music.as_ref().is_some_and(|p| p.deck.open) {
        return playlist::route(hwnd, app, l, msg, wp, lp);
    }
    let p = app.music.as_mut().unwrap();
    p.finish_cancelled_import();
    let mut set_action = None;
    let a = match msg {
        0x233 => {
            let files = document::music_drop(wp);
            if !p.busy() && p.name.is_none() && p.card.is_none() && p.picker.is_none() {
                p.confirm = None;
                if let Err(e) = files.and_then(|paths| start(hwnd, p, paths, app.ci)) {
                    p.notice(e, true)
                }
            }
            None
        }
        ime::START => {
            p.composing = true;
            p.surrogate = None;
            return false;
        }
        ime::END | ime::LAYOUT_CHANGED => {
            p.composing = false;
            p.surrogate = None;
            return false;
        }
        ime::UPDATE if lp & ime::RESULT != 0 => {
            match ime::result(hwnd) {
                Ok(text) => {
                    for unit in text.encode_utf16().take(1120) {
                        p.edit(unit)
                    }
                }
                Err(e) => p.notice(e, true),
            }
            ime::remaining(hwnd, wp, lp);
            None
        }
        ime::CHARACTER => {
            p.edit(wp as u16);
            None
        }
        0x100 | 0x102 | 0x201 if p.composing => return true,
        0x100 if lp & (1 << 30) == 0 || matches!(wp, 8 | 0x26 | 0x28) => {
            if p.picker.is_some() {
                set_action = p.set_key(wp, l.sets_count());
                None
            } else {
                key(p, wp, l.music_count())
            }
        }
        0x100 => return true,
        0x102 => {
            if wp >= 32 {
                p.edit(wp as u16);
            }
            None
        }
        0x104 if wp == 0x79 && lp & (1 << 29) == 0 => return true,
        0x201 if p.picker.is_some() => {
            set_action = l.sets_hit(
                p,
                p.picker.as_ref().unwrap(),
                lp as i16 as i32,
                (lp >> 16) as i16 as i32,
            );
            None
        }
        0x20a if p.picker.is_some() && p.name.is_none() => {
            set_action = p.set_key(
                if (wp >> 16) as i16 > 0 { 0x26 } else { 0x28 },
                l.sets_count(),
            );
            None
        }
        0x201 if p.card.is_some() => l.detail_hit(
            p.card.as_ref().unwrap(),
            lp as i16 as i32,
            (lp >> 16) as i16 as i32,
        ),
        0x201 => l.music_hit(p, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x203 if p.picker.is_none() && p.card.is_none() && p.name.is_none() => {
            if let Some(Row(i)) = l.music_hit(p, lp as i16 as i32, (lp >> 16) as i16 as i32) {
                // The first click already selected the same row. Preserve any
                // digest-change confirmation attached to exactly that row.
                if p.view.current != i || p.view.marked().len() != 1 {
                    p.confirm = None;
                    p.focus_row(i, false, false);
                }
                Some(Open)
            } else {
                None
            }
        }
        0x20a if p.name.is_none() => key(
            p,
            if (wp >> 16) as i16 > 0 { 0x26 } else { 0x28 },
            l.music_count(),
        ),
        0x200 | 0x202..=0x20e => return true,
        0x08 => {
            p.surrogate = None;
            p.composing = false;
            if let Some(sets) = &mut p.picker {
                sets.deleting = false;
            }
            p.confirm = None;
            p.notice("", false);
            return false;
        }
        _ => return false,
    };
    if let Some(cmd) = set_action
        && let Err(err) = p.set_action(cmd)
    {
        p.notice(err, true);
    }
    if let Some(a) = a
        && let Err(e) = act(hwnd, app, a)
        && let Some(p) = &mut app.music
    {
        p.notice(e, true)
    }
    if msg == 0x100
        && wp == 13
        && app.music.is_none()
        && let Some(e) = &mut app.book.text
    {
        e.skip_enter = true;
    }
    invalidate(hwnd);
    true
}

impl Panel {
    fn open_card(&mut self) -> Result<(), String> {
        let songs = self.view.marked_songs(&self.lib);
        let Some(first) = songs.first() else {
            return Err("Сначала выберите композиции.".into());
        };
        let ids: Vec<_> = songs.iter().map(|s| s.id).collect();
        let checked_count = ids.iter().filter(|&&id| self.lib.checked(id)).count();
        // Compute the common tags once when the selection is frozen.
        let mut common_tags = self.lib.tags(first.id).to_vec();
        for &id in &ids[1..] {
            if common_tags.is_empty() {
                break;
            }
            let tags: std::collections::HashSet<_> =
                self.lib.tags(id).iter().map(|s| s.to_lowercase()).collect();
            common_tags.retain(|s| tags.contains(&s.to_lowercase()));
        }
        let index = |id| {
            self.lib
                .songs()
                .binary_search_by_key(&id, |s| s.id)
                .unwrap()
        };
        self.card = Some(Card {
            first: index(first.id),
            last: index(*ids.last().unwrap()),
            all_checked: checked_count == ids.len(),
            checked_count,
            common_tags,
            tag_page: 0,
            ids,
            editing: None,
        });
        self.focus = TagAdd;
        Ok(())
    }
    fn detail_action(&mut self, a: Action) -> Result<(), String> {
        let c = self.card.as_mut().unwrap();
        if a == Back {
            self.name = None;
            if let Some(op) = c.editing.take() {
                self.focus = op;
            } else {
                self.card = None;
                self.focus = Row(self.view.current);
            }
            return Ok(());
        }
        let ids = &c.ids;
        let note = if let Some(op) = c.editing {
            if a != op {
                return Ok(());
            }
            let text = self.name.as_deref().unwrap_or_default().trim();
            match op {
                Number => {
                    if ids.len() == 1 {
                        self.lib.rename(ids[0], text)?;
                    } else {
                        self.lib.rename_group(ids, text)?;
                    }
                    "Названия в списке обновлены. Имена файлов сохранены."
                }
                TagAdd | TagRemove | TagReplace => {
                    self.lib.edit_tags(
                        ids,
                        text,
                        match op {
                            TagAdd => TagEdit::Add,
                            TagRemove => TagEdit::Remove,
                            _ => TagEdit::Replace,
                        },
                    )?;
                    "Теги обновлены. Их можно найти через поиск."
                }
                _ => return Ok(()),
            }
        } else if a == Verified {
            self.lib.verify(ids, !c.all_checked)?;
            if c.all_checked {
                "Отметка проверки снята."
            } else {
                "Композиции отмечены как проверенные."
            }
        } else {
            if matches!(a, TagAdd | TagRemove | TagReplace | Number) {
                c.editing = Some(a);
                self.focus = a;
                self.name = Some(String::new());
            }
            return Ok(());
        };
        let keep = ids[0];
        self.card = None;
        self.name = None;
        self.rebuild(Some(keep));
        self.notice(note, false);
        Ok(())
    }
}
