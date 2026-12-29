//! Compact Studio controls for the same live library as «Моя музыка».
//! The background worker validates imports; the owner alone commits them.
use super::*;
use crate::{
    collection::{CompactBrowseAnchor, CompactTitleIndex},
    library::Song,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(crate) const FOCUS: usize = 12;
pub(in crate::win) const TIMER: usize = 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Command {
    Open,
    Import,
    Favorite,
    More,
    Search,
    Rename,
    Remove,
    Undo,
    Library,
    Performance,
    Row(usize),
    Scroll,
    Dismiss,
}

pub(crate) const MENU: [Command; 6] = [
    Command::Search,
    Command::Rename,
    Command::Remove,
    Command::Undo,
    Command::Library,
    Command::Performance,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditKind {
    Search,
    Rename,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditAction {
    Value,
    Accept,
    Cancel,
}

impl EditAction {
    const ORDER: [Self; 3] = [Self::Value, Self::Accept, Self::Cancel];
    fn next(self, backward: bool) -> Self {
        let index = Self::ORDER.iter().position(|&a| a == self).unwrap_or(0);
        Self::ORDER[(index + if backward { 2 } else { 1 }) % Self::ORDER.len()]
    }
}

fn valid_edit(kind: EditKind, text: &str) -> bool {
    !text.chars().any(char::is_control)
        && match kind {
            EditKind::Search => text.chars().count() <= 96,
            EditKind::Rename => text.len() <= 1024,
        }
}

type ImportTask = (Arc<AtomicBool>, JoinHandle<Result<Files, String>>);

pub struct State {
    library: Option<Library>,
    rows: Vec<Id>,
    // Cache normalized titles only when the live library changes. The
    // per-character filter never sorts or lowercases every song again.
    titles: CompactTitleIndex,
    positions: HashMap<Id, usize>,
    pub selected: Option<Id>,
    pub first: usize,
    pub more: bool,
    pub menu_cursor: usize,
    pub message: String,
    pub error: bool,
    pub rename: Option<String>,
    pub query: String,
    pub searching: bool,
    pub(crate) edit_focus: EditAction,
    editor_epoch: u64,
    search_before: Option<(String, Option<Id>, usize)>,
    rename_pin: Option<(Id, [u8; 32], String)>,
    block_release: bool,
    surrogate: Option<u16>,
    remove: Option<Id>,
    pub(super) changed: Option<(Id, [u8; 32])>,
    pending: Option<(Id, Instant)>,
    pub(super) performance_after_load: Option<Id>,
    import: Option<ImportTask>,
    import_feedback: Option<super::import_feedback::Feedback>,
}
impl State {
    pub(in crate::win) fn new(ci: bool) -> Self {
        let mut panel = Self::empty();
        panel.reload(ci);
        panel
    }

    fn empty() -> Self {
        Self {
            library: None,
            rows: Vec::new(),
            titles: CompactTitleIndex::default(),
            positions: HashMap::new(),
            selected: None,
            first: 0,
            more: false,
            menu_cursor: 0,
            message: String::new(),
            error: false,
            rename: None,
            query: String::new(),
            searching: false,
            edit_focus: EditAction::Value,
            editor_epoch: 0,
            search_before: None,
            rename_pin: None,
            block_release: false,
            surrogate: None,
            remove: None,
            changed: None,
            pending: None,
            performance_after_load: None,
            import: None,
            import_feedback: None,
        }
    }
    pub(in crate::win) fn reload(&mut self, ci: bool) {
        self.import_feedback = None;
        self.cancel_edit();
        self.dismiss_menu();
        self.performance_after_load = None;
        self.library = match directory(ci)
            .ok_or_else(|| "Папка музыки недоступна".to_string())
            .and_then(Library::open)
        {
            Ok(library) => {
                if let Some(notice) = library.interrupted_notice() {
                    self.notice(notice, false);
                }
                Some(library)
            }
            Err(error) => {
                self.notice(error, true);
                None
            }
        };
        self.rebuild();
    }
    pub fn import_accent(&self, id: Id, now: Instant) -> Option<i32> {
        if !pianino_neon::appearance::system::motion_allowed() {
            return None;
        }
        self.import_feedback.as_ref()?.accent(id, now)
    }
    pub(super) fn library(&self) -> Option<&Library> {
        self.library.as_ref()
    }
    pub(super) fn library_mut(&mut self) -> Result<&mut Library, String> {
        self.library
            .as_mut()
            .ok_or_else(|| "Библиотека недоступна".into())
    }
    pub(super) fn opened(&mut self, id: Id) {
        self.changed = None;
        self.selected = Some(id);
        self.notice("", false);
    }
    pub(super) fn notice(&mut self, text: impl Into<String>, error: bool) {
        self.message = text.into();
        self.error = error;
    }
    fn rebuild(&mut self) {
        let anchor = CompactBrowseAnchor::capture(&self.rows, self.selected, self.first);
        let mut titles = Vec::new();
        if let Some(library) = &self.library {
            let songs = library.songs();
            titles.reserve(songs.len());
            library.for_each_ordered_row(None, |i| {
                let song = &songs[i];
                titles.push((song.id, song.title.to_lowercase()));
            });
        }
        self.titles.reset(titles);
        self.filter_rows();
        (self.selected, self.first) = anchor.restore(&self.rows, &self.positions);
    }

    fn filter_rows(&mut self) {
        if self.titles.filter(&self.query, &mut self.rows) {
            self.positions.clear();
            self.positions
                .extend(self.rows.iter().enumerate().map(|(i, &id)| (id, i)));
        }
        let previous = self.selected;
        self.selected = previous
            .filter(|id| self.positions.contains_key(id))
            .or(self.rows.first().copied());
        if previous != self.selected {
            self.changed = None;
            self.remove = None;
        }
        self.first = self.first.min(self.rows.len().saturating_sub(1));
    }

    /// Only visible items plus the selected offscreen item enter UIA.
    /// This also keeps a 10,000-song library out of every capture loop.
    pub(crate) fn viewport_indices(&self, page: usize) -> Vec<usize> {
        let first = self.page_start(page);
        let end = (first + page).min(self.len());
        let mut rows = (first..end).collect::<Vec<_>>();
        if let Some(index) = self.selected.and_then(|id| self.row_index(id))
            && !(first..end).contains(&index)
        {
            rows.push(index);
        }
        rows
    }

    pub(crate) fn edit_kind(&self) -> Option<EditKind> {
        if self.searching {
            Some(EditKind::Search)
        } else {
            self.rename.as_ref().map(|_| EditKind::Rename)
        }
    }

    pub(crate) fn edit_revision(&self) -> u64 {
        self.editor_epoch
    }

    pub(crate) fn edit_value(&self) -> Option<&str> {
        match self.edit_kind()? {
            EditKind::Search => Some(&self.query),
            EditKind::Rename => self.rename.as_deref(),
        }
    }

    fn open_editor(&mut self) {
        self.dismiss_menu();
        self.editor_epoch = self.editor_epoch.wrapping_add(1);
        self.edit_focus = EditAction::Value;
        self.surrogate = None;
        self.notice("", false);
    }

    fn finish_editor(&mut self) {
        self.searching = false;
        self.rename = None;
        self.rename_pin = None;
        self.search_before = None;
        self.surrogate = None;
        self.edit_focus = EditAction::Value;
        self.editor_epoch = self.editor_epoch.wrapping_add(1);
    }

    fn cancel_edit(&mut self) {
        if let Some((query, selected, first)) = self.search_before.take() {
            self.query = query;
            self.selected = selected;
            self.first = first;
            self.filter_rows();
        }
        if self.edit_kind().is_some() {
            self.finish_editor();
            self.notice("", false);
        }
    }

    fn set_edit_value(&mut self, kind: EditKind, text: &str) -> bool {
        if self.edit_kind() != Some(kind) || !valid_edit(kind, text) {
            return false;
        }
        self.surrogate = None;
        self.edit_focus = EditAction::Value;
        match kind {
            EditKind::Search => {
                self.query = text.to_owned();
                self.first = 0;
                self.filter_rows();
            }
            EditKind::Rename => self.rename = Some(text.to_owned()),
        }
        self.notice("", false);
        true
    }

    pub fn item(&self, row: usize) -> Option<&Song> {
        self.library()?.live_song(*self.rows.get(row)?)
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn selected_song(&self) -> Option<&Song> {
        self.library()?.live_song(self.selected?)
    }
    pub(crate) fn row_index(&self, id: Id) -> Option<usize> {
        self.positions.get(&id).copied()
    }
    pub(crate) fn dismiss_menu(&mut self) {
        self.more = false;
        self.menu_cursor = 0;
        self.remove = None;
    }
    pub(crate) fn label(&self, cmd: Command) -> &'static str {
        match cmd {
            Command::Open if self.needs_update() => "Обновить",
            Command::Open => "Открыть",
            Command::Import => "Добавить MIDI",
            Command::Favorite if self.selected_song().is_some_and(|s| s.favorite) => {
                "Убрать из избранного"
            }
            Command::Favorite => "В избранное",
            Command::More => "Действия с композицией",
            Command::Search => "Найти композицию",
            Command::Rename => "Переименовать",
            Command::Remove if self.wants_remove() => "Подтвердить удаление",
            Command::Remove => "Убрать из списка",
            Command::Undo => "Вернуть удалённое",
            Command::Library => "Вся библиотека",
            Command::Performance => "Игра и акапелла",
            _ => "",
        }
    }
    // Paint and interaction labels have one explicit definition.
    // The icon targets keep descriptive UIA names from label().
    pub(crate) fn painted_label(&self, cmd: Command) -> &'static str {
        match cmd {
            Command::Import => "+",
            Command::Favorite if self.selected_song().is_some_and(|s| s.favorite) => "★",
            Command::Favorite => "☆",
            Command::More => "···",
            Command::Dismiss => "×",
            _ => self.label(cmd),
        }
    }

    pub(crate) fn enabled(&self, cmd: Command, loading: bool) -> bool {
        let ready = self.can_open() && !loading && self.edit_kind().is_none();
        match cmd {
            Command::Open | Command::Favorite | Command::Rename | Command::Remove => {
                ready && self.selected_song().is_some()
            }
            Command::Import | Command::Undo => ready && self.library.is_some(),
            Command::Search | Command::Library => ready,
            Command::Performance => ready && self.selected_song().is_some(),
            Command::Row(row) => ready && self.item(row).is_some(),
            _ => true,
        }
    }
    pub fn wants_remove(&self) -> bool {
        self.selected.is_some() && self.selected == self.remove
    }
    pub fn needs_update(&self) -> bool {
        self.changed
            .is_some_and(|(id, _)| Some(id) == self.selected)
    }
    pub fn can_open(&self) -> bool {
        self.pending.is_none() && self.import.is_none()
    }

    fn cancel_operation(&mut self) -> bool {
        let switching = self.pending.take().is_some();
        let importing = self.import.is_some();
        if switching || importing {
            self.performance_after_load = None;
            if let Some((cancel, _)) = &self.import {
                cancel.store(true, Ordering::Relaxed);
            }
            self.notice(
                if importing {
                    "Отменяем добавление…"
                } else {
                    "Переключение отменено"
                },
                false,
            );
        }
        switching || importing
    }

    fn escape(&mut self) {
        self.dismiss_menu();
        // Escape first cancels the owned operation. A second, idle Escape
        // may clear a search; cancellation never changes its rows or cursor.
        if !self.cancel_operation() {
            self.query.clear();
            self.filter_rows();
        }
    }

    fn ready_switch(&mut self, visible: bool, busy: bool, now: Instant) -> Option<Id> {
        let (id, started) = self.pending?;
        if !visible || now.saturating_duration_since(started) > Duration::from_secs(10) {
            self.pending = None;
            self.performance_after_load = None;
            self.notice("Переключение отменено", true);
            None
        } else if !busy {
            self.pending = None;
            // Keep the query, selected identity and viewport when the
            // asynchronous loader accepts or later rejects this exact song.
            Some(id)
        } else {
            None
        }
    }
    pub fn page_start(&self, page: usize) -> usize {
        self.first.min(self.rows.len().saturating_sub(page))
    }
    fn select(&mut self, row: usize, page: usize) {
        if let Some(id) = self.rows.get(row).copied() {
            if self.selected != Some(id) {
                self.changed = None;
                self.remove = None;
                self.notice("", false);
            }
            self.selected = Some(id);
            let first = self.page_start(page);
            self.first = if row < first {
                row
            } else if row >= first + page {
                row - page.saturating_sub(1)
            } else {
                first
            };
        }
    }
    fn move_row(&mut self, delta: isize, page: usize) {
        let at = self.selected.and_then(|id| self.row_index(id)).unwrap_or(0);
        let index = at
            .saturating_add_signed(delta)
            .min(self.rows.len().saturating_sub(1));
        self.select(index, page);
    }

    fn navigate(&mut self, key: usize, page: usize, loading: bool) {
        // The keyboard follows the same disabled state as mouse and UIA.
        // Selection cannot race the exact identity of a pending switch.
        if !self.can_open() || loading || self.edit_kind().is_some() {
            return;
        }
        match key {
            0x26 | 0x28 | 0x21 | 0x22 => {
                let distance = if matches!(key, 0x21 | 0x22) {
                    page as isize
                } else {
                    1
                };
                self.move_row(
                    if matches!(key, 0x26 | 0x21) {
                        -distance
                    } else {
                        distance
                    },
                    page,
                );
            }
            0x24 => self.select(0, page),
            0x23 => self.select(self.len().saturating_sub(1), page),
            _ => {}
        }
    }
    fn edit_char(&mut self, unit: u16) {
        let Some(kind) = self.edit_kind() else {
            return;
        };
        let text = match kind {
            EditKind::Search => &mut self.query,
            EditKind::Rename => self.rename.as_mut().unwrap(),
        };
        let prev = self.surrogate.take();
        if unit == 8 {
            text.pop();
        } else {
            let scalar = match unit {
                0xd800..=0xdbff => {
                    self.surrogate = Some(unit);
                    return;
                }
                0xdc00..=0xdfff => prev.and_then(|hi| char::decode_utf16([hi, unit]).next()?.ok()),
                _ => char::from_u32(u32::from(unit)),
            };
            if let Some(ch) = scalar.filter(|c| !c.is_control()) {
                let allowed = match kind {
                    EditKind::Search => text.chars().count() < 96,
                    EditKind::Rename => text.len() + ch.len_utf8() <= 1024,
                };
                if allowed {
                    text.push(ch);
                }
            }
        }
        self.notice("", false);
        if kind == EditKind::Search {
            self.first = 0;
            self.filter_rows();
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        if let Some((cancel, _)) = &self.import {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

pub(crate) fn visible(app: &App) -> bool {
    !app.book.is_home()
        && !app.book.open
        && app.book.text.is_none()
        && app.manual.is_none()
        && app.practice.is_none()
        && !app.game.open
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && !app.placement.editing()
        && app.catalog.is_none()
        && app.music.is_none()
        && app.data.is_none()
        && app.history.panel.is_none()
        && app.preferences.is_none()
        && app.appearance.panel.is_none()
        && app.piano_edit.is_none()
        && app.import.is_none()
}

fn run_watch(hwnd: Handle) -> Result<(), String> {
    // Owned HWND and independent timer, no callback pointers.
    (unsafe { SetTimer(hwnd, TIMER, 45, 0) } != 0)
        .then_some(())
        .ok_or_else(|| "Нет таймера списка".into())
}

fn open_selected(hwnd: Handle, app: &mut App, id: Id) -> Result<(), String> {
    let p = &app.quick_music;
    let song = p
        .library()
        .and_then(|library| library.live_song(id))
        .ok_or("Композиция больше не в списке")?
        .clone();
    let accepted = p
        .changed
        .filter(|(row, _)| *row == id)
        .map(|(_, digest)| digest);
    // Move the navigation request into the exact asynchronous load. A
    // loading notice, cancellation or later same-song retry cannot replay it.
    let performance = app.quick_music.performance_after_load.take() == Some(id);
    document::open_library(hwnd, app, song, accepted, performance)
}

fn open(hwnd: Handle, app: &mut App) -> Result<(), String> {
    let id = app.quick_music.selected.ok_or("Выберите композицию")?;
    if app.music_link.is_some_and(|(current, _)| current == id) && !app.quick_music.needs_update() {
        return Ok(());
    }
    if app.book.dirty() {
        return Err("Сначала сохраните правки текущей композиции".into());
    }
    if app.loading.active() || app.quick_music.import.is_some() {
        return Err("Дождитесь текущей операции".into());
    }
    if app.player.read().0.busy() || app.state.busy() {
        run_watch(hwnd)?;
        app.quick_music.pending = Some((id, Instant::now()));
        super::super::action(hwnd, app, 2);
        app.quick_music.notice("Переключаем композицию…", false);
        return Ok(());
    }
    open_selected(hwnd, app, id)
}

pub(in crate::win) fn can_hover_drop(app: &App) -> bool {
    visible(app)
        && !app.quick_music.more
        && app
            .quick_music
            .enabled(Command::Import, app.loading.active())
        && app.retired_music_scan.is_none()
}
pub(in crate::win) fn drop_paths(hwnd: Handle, app: &mut App, paths: Vec<PathBuf>) {
    if can_hover_drop(app)
        && let Err(error) = begin_import(hwnd, app, paths)
    {
        app.quick_music.notice(error, true);
    }
}
fn start_import(hwnd: Handle, app: &mut App) -> Result<(), String> {
    if super::drain_retired_import(hwnd, app) {
        return Err("Предыдущее чтение завершается. Через мгновение повторите добавление.".into());
    }
    if app.quick_music.library.is_none() {
        return Err("Библиотека недоступна".into());
    }
    let paths = document::pick_music(hwnd, app.ci)?;
    begin_import(hwnd, app, paths)
}
fn begin_import(hwnd: Handle, app: &mut App, paths: Vec<PathBuf>) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    run_watch(hwnd)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let child = cancel.clone();
    let task = std::thread::Builder::new()
        .name("quick-music-import".into())
        .spawn(move || prepare(paths, &child, |_, _| {}))
        .map_err(|_| "Не удалось запустить проверку файлов")?;
    app.quick_music.import_feedback = None;
    app.quick_music.import = Some((cancel, task));
    app.quick_music
        .notice("Проверяем файлы…  Esc — отменить", false);
    Ok(())
}

fn command(hwnd: Handle, app: &mut App, cmd: Command, page: usize) -> Result<(), String> {
    use self::Command::*;
    if matches!(cmd, More | Dismiss) {
        let show = cmd == More && !app.quick_music.more;
        app.quick_music.dismiss_menu();
        app.quick_music.more = show;
        return Ok(());
    }
    if !app.quick_music.enabled(cmd, app.loading.active()) {
        return Err("Действие сейчас недоступно".into());
    }
    if cmd == Search {
        let p = &mut app.quick_music;
        p.open_editor();
        p.search_before = Some((p.query.clone(), p.selected, p.first));
        p.searching = true;
        return Ok(());
    }
    if cmd == Performance {
        app.quick_music.dismiss_menu();
        let id = app.quick_music.selected.ok_or("Выберите композицию")?;
        if app.music_link.is_some_and(|(current, _)| current == id)
            && !app.quick_music.needs_update()
        {
            return game::open_direct(hwnd, app).map_err(str::to_owned);
        }
        // Hold this intent until the selected load is actually submitted.
        // Its Pending destination owns publication; never arm input here.
        app.quick_music.performance_after_load = Some(id);
        if let Err(error) = open(hwnd, app) {
            app.quick_music.performance_after_load = None;
            return Err(error);
        }
        return Ok(());
    }
    if cmd == Library {
        // Reuse the full manager for batches, folders, sets and export.
        // The selected ID determines the entry row, not the ordinal in a
        // filtered compact view. Each view keeps its own search afterwards.
        let selected = app.quick_music.selected;
        app.quick_music.dismiss_menu();
        super::open_at(hwnd, app, selected);
        return if app.music.is_some() {
            Ok(())
        } else {
            Err("Остановите воспроизведение, чтобы открыть библиотеку".into())
        };
    }
    if let Row(index) = cmd {
        app.quick_music.dismiss_menu();
        app.quick_music.select(index, page);
        return Ok(());
    }
    if app.quick_music.pending.is_some() || app.quick_music.import.is_some() || app.loading.active()
    {
        return Err("Дождитесь текущей операции".into());
    }
    if cmd != Remove {
        app.quick_music.remove = None;
    }
    match cmd {
        Open => {
            app.quick_music.performance_after_load = None;
            open(hwnd, app)
        }
        Import => start_import(hwnd, app),
        Favorite | Remove | Rename => {
            let p = &mut app.quick_music;
            let id = p.selected.ok_or("Выберите композицию")?;
            match cmd {
                Favorite => {
                    let yes = !p.selected_song().ok_or("Композиция не найдена")?.favorite;
                    p.library_mut()?.favorite(&[id], yes)?;
                    p.notice(
                        if yes {
                            "В избранном"
                        } else {
                            "Убрано из избранного"
                        },
                        false,
                    );
                }
                Remove if p.remove == Some(id) => {
                    p.library_mut()?.remove(&[id])?;
                    p.remove = None;
                    p.more = false;
                    p.rebuild();
                    p.notice("Убрано из списка; файл сохранён", false);
                }
                Remove => {
                    p.remove = Some(id);
                    p.menu_cursor = 2;
                    p.notice("Подтвердите удаление; файл сохранится", false);
                }
                Rename => {
                    let song = p.selected_song().ok_or("Композиция не найдена")?;
                    let pin = (song.id, song.digest, song.title.clone());
                    p.open_editor();
                    p.rename = Some(pin.2.clone());
                    p.rename_pin = Some(pin);
                }
                _ => unreachable!(),
            }
            Ok(())
        }
        Undo => {
            let p = &mut app.quick_music;
            p.library_mut()?.undo()?;
            p.rebuild();
            p.more = false;
            p.notice("Последнее удаление отменено", false);
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(in crate::win) fn tick(hwnd: Handle, app: &mut App) {
    let p = &mut app.quick_music;
    if p.import
        .as_ref()
        .is_some_and(|(_, task)| task.is_finished())
    {
        let (cancel, task) = p.import.take().unwrap();
        p.import_feedback = None;
        if cancel.load(Ordering::Relaxed) {
            p.notice("Добавление отменено", false);
        } else {
            let result = task
                .join()
                .map_err(|_| "Не удалось проверить файлы".to_string())
                .and_then(|r| r)
                .and_then(|files| {
                    let lib = p.library_mut()?;
                    let before = pianino_neon::appearance::system::motion_allowed()
                        .then(|| super::import_feedback::snapshot(lib));
                    let n = lib.add(files)?;
                    if n > 0 {
                        let feedback = before.and_then(|old| {
                            super::import_feedback::Feedback::committed(&old, lib, Instant::now())
                        });
                        p.import_feedback = feedback;
                    }
                    Ok(n)
                });
            match result {
                Ok(n) => {
                    p.rebuild();
                    p.notice(format!("Добавлено: {n}"), false);
                }
                Err(error) => p.notice(error, true),
            }
        }
    }
    let visible = visible(app);
    let busy = app.player.read().0.busy();
    if let Some(id) = app.quick_music.ready_switch(visible, busy, Instant::now()) {
        refresh(hwnd, app);
        if let Err(error) = open_selected(hwnd, app, id) {
            app.quick_music.performance_after_load = None;
            app.quick_music.notice(error, true);
        }
    }
    if !pianino_neon::appearance::system::motion_allowed()
        || app
            .quick_music
            .import_feedback
            .as_ref()
            .is_some_and(|effect| effect.expired(Instant::now()))
    {
        app.quick_music.import_feedback = None;
    }
    if app.quick_music.pending.is_none()
        && app.quick_music.import.is_none()
        && app.quick_music.import_feedback.is_none()
    {
        unsafe {
            KillTimer(hwnd, TIMER);
        }
    }
    invalidate(hwnd);
}

fn complete_edit(hwnd: Handle, app: &mut App) -> Result<(), String> {
    let p = &mut app.quick_music;
    match p.edit_kind().ok_or("Редактор закрыт")? {
        EditKind::Search => {
            p.finish_editor();
            p.notice(format!("Найдено: {}", p.len()), false);
        }
        EditKind::Rename => {
            let (id, digest, original) = p.rename_pin.clone().ok_or("Композиция изменилась")?;
            let text = p.rename.as_deref().unwrap_or("").trim().to_owned();
            if !valid_edit(EditKind::Rename, &text) || text.is_empty() {
                return Err("Введите название композиции.".into());
            }
            if p.selected != Some(id)
                || p.selected_song()
                    .is_none_or(|s| s.digest != digest || s.title != original)
            {
                return Err("Композиция изменилась. Отмените и откройте редактор снова.".into());
            }
            if text != original {
                p.library_mut()?.rename(id, &text)?;
                if app.music_link.is_some_and(|(current, _)| current == id) {
                    app.title = text;
                    caption(hwnd, app);
                }
            } else {
                p.library()
                    .ok_or("Библиотека недоступна")?
                    .verify_current()?;
            }
            app.quick_music.finish_editor();
            app.quick_music.rebuild();
            app.quick_music
                .notice("Название сохранено; файл не переименован", false);
        }
    }
    Ok(())
}

fn run_edit(hwnd: Handle, app: &mut App, action: EditAction) -> Result<(), String> {
    let result = match action {
        EditAction::Value => {
            app.quick_music.edit_focus = EditAction::Value;
            Ok(())
        }
        EditAction::Accept => complete_edit(hwnd, app),
        EditAction::Cancel => {
            app.quick_music.cancel_edit();
            Ok(())
        }
    };
    if let Err(error) = &result {
        app.quick_music.notice(error.clone(), true);
    }
    invalidate(hwnd);
    result
}

fn current_editor(app: &App, kind: EditKind, revision: u64) -> bool {
    visible(app)
        && !app.loading.active()
        && app.quick_music.can_open()
        && app.quick_music.edit_kind() == Some(kind)
        && app.quick_music.edit_revision() == revision
}

pub(in crate::win) fn accessibility_edit_focus(
    app: &mut App,
    kind: EditKind,
    revision: u64,
    action: EditAction,
) -> bool {
    if !current_editor(app, kind, revision) {
        return false;
    }
    app.focus = Some(FOCUS);
    app.quick_music.edit_focus = action;
    true
}

pub(in crate::win) fn accessibility_edit_value(
    app: &mut App,
    kind: EditKind,
    revision: u64,
    value: &str,
) -> bool {
    current_editor(app, kind, revision) && app.quick_music.set_edit_value(kind, value)
}

pub(in crate::win) fn accessibility_edit_action(
    hwnd: Handle,
    app: &mut App,
    kind: EditKind,
    revision: u64,
    action: EditAction,
) -> Result<(), String> {
    if !current_editor(app, kind, revision) {
        return Err("Редактор уже закрыт".into());
    }
    app.focus = Some(FOCUS);
    run_edit(hwnd, app, action)
}

pub(in crate::win) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if msg == 0x202 && std::mem::take(&mut app.quick_music.block_release) {
        return true;
    }
    if !visible(app) {
        app.quick_music.cancel_edit();
        app.quick_music.dismiss_menu();
        return false;
    }
    let page = layout.quick_count(app);
    if page == 0 {
        return false;
    }
    let focused = app.focus == Some(FOCUS);
    let p = &mut app.quick_music;
    if p.edit_kind().is_some() {
        match msg {
            0x100 if wp == 27 => {
                let _ = run_edit(hwnd, app, EditAction::Cancel);
            }
            0x100 if wp == 9 => {
                p.edit_focus = p.edit_focus.next(unsafe { GetKeyState(16) < 0 });
                invalidate(hwnd);
            }
            0x100 if matches!(wp, 13 | 32) && (wp == 13 || p.edit_focus != EditAction::Value) => {
                if lp & (1 << 30) == 0 {
                    let action = if p.edit_focus == EditAction::Value {
                        EditAction::Accept
                    } else {
                        p.edit_focus
                    };
                    let _ = run_edit(hwnd, app, action);
                }
            }
            0x100 | 0x104 | ime::START | ime::END | ime::UPDATE => {}
            0x102 | ime::CHARACTER => {
                if p.edit_focus == EditAction::Value {
                    p.edit_char(wp as u16);
                    invalidate(hwnd);
                }
            }
            0x08 => {
                p.cancel_edit();
                p.block_release = false;
                invalidate(hwnd);
                return false;
            }
            0x201 => {
                p.block_release = true;
                let point = (lp as i16 as i32, (lp >> 16) as i16 as i32);
                if let Some(action) = layout.compact_edit_hit(point.0, point.1) {
                    let _ = run_edit(hwnd, app, action);
                }
            }
            0x202..=0x20a => {}
            _ => return false,
        }
        return true;
    }
    // The menu is modal within the compact panel. No underlying transport
    // or row receives a click while the menu is being dismissed.
    if p.more && msg == 0x100 {
        let cmd = match wp {
            27 | 0x5d | 9 => Some(Command::Dismiss),
            0x26 => {
                p.menu_cursor = (p.menu_cursor + MENU.len() - 1) % MENU.len();
                None
            }
            0x28 => {
                p.menu_cursor = (p.menu_cursor + 1) % MENU.len();
                None
            }
            13 | 32 if lp & (1 << 30) == 0 => Some(MENU[p.menu_cursor]),
            _ => return true,
        };
        if let Some(cmd) = cmd
            && let Err(error) = command(hwnd, app, cmd, page)
        {
            app.quick_music.notice(error, true);
        }
        invalidate(hwnd);
        return true;
    }
    if p.more && msg == 0x08 {
        p.dismiss_menu();
        invalidate(hwnd);
        return false;
    }
    if p.more && matches!(msg, 0x202..=0x20a | 0x102 | 0x104) {
        return true;
    }
    let hit = || {
        let mut pt = [lp as i16 as i32, (lp >> 16) as i16 as i32];
        if msg == 0x20a {
            // WM_MOUSEWHEEL coordinates are screen-relative.
            unsafe {
                ScreenToClient(hwnd, pt.as_mut_ptr());
            }
        }
        layout.compact_music_hit(app, pt[0], pt[1])
    };
    let cmd = match msg {
        0x201 | 0x203 if app.scrub_frame.is_none() && app.pressed.is_none() => {
            let target = hit();
            if app.quick_music.more {
                app.quick_music.block_release = true;
            }
            let Some(hit) = target else {
                if app.quick_music.more {
                    app.quick_music.dismiss_menu();
                    invalidate(hwnd);
                    return true;
                }
                return false;
            };
            accessibility::product_focus();
            app.focus = Some(FOCUS);
            if msg == 0x203 {
                if let Command::Row(row) = hit {
                    if !app
                        .quick_music
                        .enabled(Command::Row(row), app.loading.active())
                    {
                        return true;
                    }
                    app.quick_music.select(row, page);
                    Some(Command::Open)
                } else {
                    return true;
                }
            } else {
                Some(hit)
            }
        }
        0x20a if hit().is_some() => {
            let delta = ((wp >> 16) as i16 / 120).clamp(-6, 6);
            app.quick_music.first = app
                .quick_music
                .page_start(page)
                .saturating_add_signed(-isize::from(delta) * 2)
                .min(app.quick_music.len().saturating_sub(page));
            None
        }
        0x100 if focused && matches!(wp, 0x21..=0x24 | 0x26 | 0x28) => {
            app.quick_music.navigate(wp, page, app.loading.active());
            None
        }
        0x100 if focused && wp == 0x5d => Some(Command::More),
        0x100 if focused && wp == 13 && lp & (1 << 30) == 0 => Some(Command::Open),
        0x100
            if wp == 27
                && (app.quick_music.more
                    || app.quick_music.pending.is_some()
                    || app.quick_music.import.is_some()
                    || !app.quick_music.query.is_empty()) =>
        {
            app.quick_music.escape();
            None
        }
        _ => return false,
    };
    if let Some(cmd) = cmd
        && let Err(error) = command(hwnd, app, cmd, page)
    {
        app.quick_music.notice(error, true);
    }
    invalidate(hwnd);
    true
}

pub(in crate::win) fn accessibility_action(
    hwnd: Handle,
    app: &mut App,
    cmd: Command,
) -> Result<(), String> {
    let page = client_layout(hwnd).quick_count(app);
    if page == 0 || app.quick_music.searching || app.quick_music.rename.is_some() {
        return Err("Список сейчас недоступен".into());
    }
    if app.quick_music.more != MENU.contains(&cmd) && cmd != Command::Dismiss {
        return Err("Действие больше не показано".into());
    }
    app.focus = Some(FOCUS);
    let result = command(hwnd, app, cmd, page);
    if let Err(error) = &result {
        app.quick_music.notice(error.clone(), true);
    }
    invalidate(hwnd);
    result
}

pub(in crate::win) fn accessibility_select(app: &mut App, id: Id, page: usize) -> bool {
    if page == 0
        || !visible(app)
        || app.quick_music.more
        || app.quick_music.searching
        || app.quick_music.rename.is_some()
    {
        return false;
    }
    let Some(row) = app.quick_music.row_index(id) else {
        return false;
    };
    if !app
        .quick_music
        .enabled(Command::Row(row), app.loading.active())
    {
        return false;
    }
    app.focus = Some(FOCUS);
    app.quick_music.select(row, page);
    true
}

pub(in crate::win) fn metric(app: &App, key: usize, lp: isize) -> isize {
    let p = &app.quick_music;
    match key {
        790 => isize::from(visible(app)),
        791 => p.len() as isize,
        792 => p.selected.unwrap_or(0) as isize,
        793 => isize::from(p.pending.is_some() || p.import.is_some()),
        794 => usize::try_from(lp)
            .ok()
            .and_then(|i| p.item(i))
            .map_or(0, |s| s.id as isize),
        // Read-only native acceptance barriers. Invoke is asynchronous;
        // observe the completed owner transition, not just a posted wake.
        795 => match p.edit_kind() {
            None => 0,
            Some(EditKind::Search) => 1,
            Some(EditKind::Rename) => 2,
        },
        796 => isize::try_from(p.edit_revision()).unwrap_or(-1),
        797 => isize::from(p.more),
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filtered() -> State {
        let mut state = State::empty();
        state.titles.reset(
            (1..=20)
                .map(|id| {
                    (
                        id,
                        format!("song {id} {}", if id % 2 == 0 { "group" } else { "other" }),
                    )
                })
                .collect(),
        );
        state.query = "group".into();
        state.filter_rows();
        state.select(5, 3);
        state
    }

    fn view(state: &State) -> (String, Vec<Id>, Option<Id>, usize) {
        (
            state.query.clone(),
            state.rows.clone(),
            state.selected,
            state.first,
        )
    }

    #[test]
    fn deferred_song_switch_keeps_filter_selection_and_viewport_until_the_loader() {
        let mut state = filtered();
        let before = view(&state);
        let started = Instant::now();
        state.pending = Some((12, started));
        state.performance_after_load = Some(12);
        assert_eq!(state.ready_switch(true, true, started), None);
        assert_eq!(view(&state), before);
        assert!(state.pending.is_some());
        assert_eq!(
            state.ready_switch(true, false, started + Duration::from_millis(45)),
            Some(12)
        );
        assert!(state.pending.is_none());
        assert_eq!(state.performance_after_load, Some(12));
        assert_eq!(view(&state), before);
        // Neither a delayed timer nor a rejected subsequent document decode
        // may submit the same navigation again or reveal unfiltered rows.
        assert_eq!(state.ready_switch(true, false, started), None);
        state.notice("Исходный файл отсутствует", true);
        assert_eq!(view(&state), before);
    }

    #[test]
    fn abandoned_or_expired_song_switch_keeps_browsing_context_and_drops_intent() {
        for visible in [true, false] {
            let mut state = filtered();
            let before = view(&state);
            let started = Instant::now();
            state.pending = Some((12, started));
            state.performance_after_load = Some(12);
            let elapsed = if visible { 10_001 } else { 1 };
            assert_eq!(
                state.ready_switch(visible, true, started + Duration::from_millis(elapsed)),
                None
            );
            assert!(state.pending.is_none());
            assert!(state.performance_after_load.is_none());
            assert!(state.error);
            assert_eq!(view(&state), before);
            assert_eq!(state.ready_switch(true, false, started), None);
        }
    }

    #[test]
    fn escape_cancels_the_song_switch_before_an_idle_escape_clears_search() {
        let mut state = filtered();
        let before = view(&state);
        state.pending = Some((12, Instant::now()));
        state.performance_after_load = Some(12);
        state.escape();
        assert!(state.pending.is_none());
        assert!(state.performance_after_load.is_none());
        assert_eq!(view(&state), before);
        state.escape();
        assert!(state.query.is_empty());
        assert_eq!(state.rows.len(), 20);
        assert_eq!(state.selected, before.2);
    }

    #[test]
    fn cancelled_import_keeps_search_and_owns_its_reader_until_drained() {
        let mut state = filtered();
        let before = view(&state);
        let cancel = Arc::new(AtomicBool::new(false));
        state.import = Some((cancel.clone(), std::thread::spawn(|| Ok(Vec::new()))));
        state.escape();
        assert!(cancel.load(Ordering::Relaxed));
        assert!(state.import.is_some());
        assert!(!state.can_open());
        assert_eq!(view(&state), before);
        // Repeated Escape while the same reader drains is still cancellation,
        // never a second action against the user's current search.
        state.escape();
        assert_eq!(view(&state), before);
        state.import.take().unwrap().1.join().unwrap().unwrap();
        assert!(state.can_open());
        assert_eq!(view(&state), before);
    }

    #[test]
    fn keyboard_selection_obeys_the_same_pending_and_loading_admission() {
        let mut state = filtered();
        let before = view(&state);
        state.pending = Some((12, Instant::now()));
        for key in [0x21, 0x22, 0x23, 0x24, 0x26, 0x28] {
            state.navigate(key, 3, false);
            assert_eq!(view(&state), before);
        }
        state.pending = None;
        state.navigate(0x23, 3, true);
        assert_eq!(view(&state), before);
        state.navigate(0x28, 3, false);
        assert_eq!(state.selected, Some(14));
        assert_eq!(state.query, before.0);
        assert_eq!(state.rows, before.1);
    }

    #[test]
    fn cached_title_filter_preserves_order_and_unicode_at_library_limit() {
        let index: Vec<_> = (1..=10_000)
            .map(|id| {
                (
                    id,
                    format!(
                        "Песня {id:05} {}",
                        if id % 10 == 0 {
                            "🎹 Альфа"
                        } else {
                            "Бета"
                        }
                    )
                    .to_lowercase(),
                )
            })
            .collect();
        let mut search = CompactTitleIndex::default();
        search.reset(index);
        let mut rows = Vec::new();
        search.filter("", &mut rows);
        assert_eq!(rows.len(), 10_000);
        search.filter("АЛЬФА 🎹", &mut rows);
        assert_eq!(rows.len(), 1_000);
        search.filter("песня 00010", &mut rows);
        assert_eq!(rows, [10]);
        search.filter("нет такой", &mut rows);
        assert!(rows.is_empty());
        search.filter("🎹", &mut rows);
        assert!(rows.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(valid_edit(EditKind::Rename, &"🎹".repeat(256)));
        assert!(!valid_edit(EditKind::Rename, &"🎹".repeat(257)));
        assert!(!valid_edit(EditKind::Search, &"a".repeat(97)));
        assert!(!valid_edit(EditKind::Rename, "bad\nline"));
        assert_eq!(EditAction::Value.next(false), EditAction::Accept);
        assert_eq!(EditAction::Value.next(true), EditAction::Cancel);
    }

    #[test]
    fn refreshed_library_keeps_top_identity_and_nearest_selection_after_removal() {
        let dir =
            std::env::temp_dir().join(format!("pianino-compact-refresh-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add(
            (1..=9)
                .map(|id| (dir.join(format!("song-{id}.mid")), [id as u8; 32]))
                .collect(),
        )
        .unwrap();
        let mut state = State::empty();
        state.library = Some(lib);
        state.query = "song".into();
        state.rebuild();
        state.select(5, 3);
        assert_eq!(
            (state.selected, state.item(state.first).unwrap().id),
            (Some(6), 4)
        );
        state.library_mut().unwrap().remove(&[2]).unwrap();
        state.rebuild();
        assert_eq!(
            (state.selected, state.item(state.first).unwrap().id),
            (Some(6), 4)
        );
        assert_eq!(state.first, 2);
        state.library_mut().unwrap().remove(&[6]).unwrap();
        state.rebuild();
        assert_eq!(
            (state.selected, state.item(state.first).unwrap().id),
            (Some(7), 4)
        );
        assert_eq!(state.query, "song");
        state.library_mut().unwrap().undo().unwrap();
        state.rebuild();
        assert_eq!(
            (state.selected, state.item(state.first).unwrap().id),
            (Some(7), 4)
        );
        assert!(state.rows.contains(&6));
        drop(state);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn ScreenToClient(hwnd: Handle, pt: *mut i32) -> i32;
}
