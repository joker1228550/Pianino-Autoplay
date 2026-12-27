//! Compact library state shared by native handlers and portable regression tests.
//! The background import worker validates files; only this owner commits them.
use crate::{
    collection::CompactTitleIndex,
    library::{Id, Library, Song},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Instant,
};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Navigation {
    Row(usize),
    Relative(isize),
    First,
    Last,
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
    pub(crate) fn next(self, backward: bool) -> Self {
        let index = Self::ORDER.iter().position(|&a| a == self).unwrap_or(0);
        Self::ORDER[(index + if backward { 2 } else { 1 }) % Self::ORDER.len()]
    }
}

pub(crate) fn valid_edit(kind: EditKind, text: &str) -> bool {
    !text.chars().any(char::is_control)
        && match kind {
            EditKind::Search => text.chars().count() <= 96,
            EditKind::Rename => text.len() <= 1024,
        }
}

type Files = Vec<(PathBuf, [u8; 32])>;

type ImportTask = (Arc<AtomicBool>, JoinHandle<Result<Files, String>>);

pub struct State {
    pub(crate) library: Option<Library>,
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
    pub(crate) search_before: Option<(String, Option<Id>, usize)>,
    pub(crate) rename_pin: Option<(Id, [u8; 32], String)>,
    pub(crate) block_release: bool,
    surrogate: Option<u16>,
    pub(crate) remove: Option<Id>,
    pub(crate) changed: Option<(Id, [u8; 32])>,
    pub(crate) pending: Option<(Id, Instant)>,
    pub(crate) performance_after_load: Option<Id>,
    pub(crate) import: Option<ImportTask>,
    close_after_import: bool,
}
impl State {
    pub(crate) fn from_directory(directory: Option<PathBuf>) -> Self {
        let mut panel = Self {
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
            close_after_import: false,
        };
        panel.reload_directory(directory);
        panel
    }
    pub(crate) fn reload_directory(&mut self, directory: Option<PathBuf>) {
        self.cancel_edit();
        self.dismiss_menu();
        self.performance_after_load = None;
        self.library = match directory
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
    pub(crate) fn library(&self) -> Option<&Library> {
        self.library.as_ref()
    }
    pub(crate) fn library_mut(&mut self) -> Result<&mut Library, String> {
        self.library
            .as_mut()
            .ok_or_else(|| "Библиотека недоступна".into())
    }
    pub(crate) fn opened(&mut self, id: Id) {
        self.changed = None;
        self.selected = Some(id);
        self.notice("", false);
    }
    pub(crate) fn notice(&mut self, text: impl Into<String>, error: bool) {
        self.message = text.into();
        self.error = error;
    }
    pub(crate) fn rebuild(&mut self) {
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
    }

    pub(crate) fn filter_rows(&mut self) {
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

    pub(crate) fn open_editor(&mut self) {
        self.dismiss_menu();
        self.editor_epoch = self.editor_epoch.wrapping_add(1);
        self.edit_focus = EditAction::Value;
        self.surrogate = None;
        self.notice("", false);
    }

    pub(crate) fn finish_editor(&mut self) {
        self.searching = false;
        self.rename = None;
        self.rename_pin = None;
        self.search_before = None;
        self.surrogate = None;
        self.edit_focus = EditAction::Value;
        self.editor_epoch = self.editor_epoch.wrapping_add(1);
    }

    pub(crate) fn cancel_edit(&mut self) {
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

    pub(crate) fn set_edit_value(&mut self, kind: EditKind, text: &str) -> bool {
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
    pub(crate) fn filter_description(&self) -> String {
        if self.query.is_empty() {
            String::new()
        } else {
            format!("Фильтр по названию: {}", self.query)
        }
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
    /// Mouse, UIA and keyboard navigation share this admission check. A
    /// pending open owns its selected ID until it completes or is cancelled.
    pub(crate) fn navigate(&mut self, navigation: Navigation, page: usize, loading: bool) -> bool {
        let row = match navigation {
            Navigation::Row(row) => row,
            Navigation::Relative(delta) => self
                .selected
                .and_then(|id| self.row_index(id))
                .unwrap_or(0)
                .saturating_add_signed(delta)
                .min(self.len().saturating_sub(1)),
            Navigation::First => 0,
            Navigation::Last => self.len().saturating_sub(1),
        };
        if page == 0 || !self.enabled(Command::Row(row), loading) {
            return false;
        }
        self.select(row, page);
        true
    }

    pub(crate) fn finish_pending(&mut self, cancelled: bool) -> Option<Id> {
        let (id, _) = self.pending.take()?;
        if cancelled {
            self.performance_after_load = None;
        }
        Some(id)
    }

    pub(crate) fn escape_operation_or_filter(&mut self) -> bool {
        if self.more {
            self.dismiss_menu();
            return true;
        }
        if self.pending.is_some() || self.import.is_some() {
            self.pending = None;
            self.performance_after_load = None;
            if let Some((cancel, _)) = &self.import {
                cancel.store(true, Ordering::Release);
                self.notice("Отменяем добавление…", false);
            } else {
                self.notice("Переключение отменено", false);
            }
            return true;
        }
        if self.query.is_empty() {
            return false;
        }
        // Clearing an applied filter is a separate explicit command. An
        // Escape consumed by an operation must leave the current view alone.
        self.dismiss_menu();
        self.query.clear();
        self.filter_rows();
        true
    }

    /// Ordinary close waits for the owned reader. An updater's refused
    /// close cancels work but never authorizes a later application exit.
    pub(crate) fn request_import_close(&mut self, ordinary: bool) -> bool {
        let Some((cancel, _)) = &self.import else {
            return false;
        };
        self.close_after_import |= ordinary;
        cancel.store(true, Ordering::Release);
        self.notice("Отменяем добавление…", false);
        true
    }

    pub(crate) fn take_import_close(&mut self) -> bool {
        self.import.is_none() && std::mem::take(&mut self.close_after_import)
    }

    pub(crate) fn has_pending_import_close(&self) -> bool {
        self.close_after_import
    }

    pub(crate) fn poll_import(&mut self) {
        if !self
            .import
            .as_ref()
            .is_some_and(|(_, task)| task.is_finished())
        {
            return;
        }
        let (cancel, task) = self.import.take().unwrap();
        let result = task
            .join()
            .map_err(|_| "Не удалось проверить файлы".to_string())
            .and_then(|r| r);
        let result = match result {
            // Late cancellation still prevents publication of a successful
            // group. A real read/decode failure must survive that request.
            Ok(_) if cancel.load(Ordering::Acquire) => Err(crate::library_import::CANCELLED.into()),
            result => result,
        };
        match result.and_then(|files| self.library_mut()?.add(files)) {
            Ok(n) => {
                self.rebuild();
                self.notice(format!("Добавлено: {n}"), false);
            }
            Err(error) if error == crate::library_import::CANCELLED => {
                self.notice("Добавление отменено", false);
            }
            Err(error) => self.notice(error, true),
        }
    }

    pub(crate) fn edit_char(&mut self, unit: u16) {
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
        if let Some((cancel, worker)) = self.import.take() {
            cancel.store(true, Ordering::Release);
            // State is retained for the application lifetime. Normal Cancel
            // is polled; the outer App teardown performs this final join.
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests;
