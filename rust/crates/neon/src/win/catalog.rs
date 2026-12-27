//! Catalog browsing owns no musical document, transport or input target.
//! Results are accepted only by the request generation that created them.
pub(crate) mod downloads;
#[cfg(test)]
mod lifetime_tests;
pub(crate) mod material;
#[cfg(test)]
mod tests;
pub(crate) mod transfer;
mod worker;

use super::*;
use crate::catalog::{self as domain, Format, Query, Session, SourceId};
use crate::catalog_download::{Stage, View};
use crate::catalog_queue::Job;
use crate::diagnostics::faults::{Fault, Operation, Reason as FaultReason};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::Instant,
};

pub(super) const TIMER: usize = 41;
const CI_ACTION: u32 = 0x8164;
const CI_METRIC: u32 = 0x8165;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(u8),
    Search,
    Format,
    Source,
    Sort,
    Period,
    Filter,
    Go,
    RestoreQuery,
    Cancel,
    Reset,
    Previous,
    Next,
    Row(usize),
    Up,
    Down,
    Site,
    Catalog,
    Import,
    Back,
    QueueImport,
    QueueCancel,
    QueueRetry,
    QueueClear,
    QueueStart,
    QueuePause,
    QueueReload,
    QueueEnqueue,
    QueueDestination,
    QueueConfirm,
    QueueDraftCancel,
    Stop,
    Prepare,
    MaterialBack,
    MaterialCancel,
    MaterialPreview,
    MaterialStop,
    MaterialDestination,
    MaterialSave,
    MaterialOpen,
    MaterialOriginal,
    MaterialSite,
    MaterialResume,
    MaterialUp,
    MaterialDown,
    MaterialTransfer,
}

pub struct Panel {
    owner: u64,
    pub tab: u8,
    pub find: String,
    pub format: Format,
    pub query: Query,
    drafts: [Query; 8],
    pub session: Session,
    pub focus: Hit,
    pub row: usize,
    pub top: usize,
    pub note: String,
    pub error: bool,
    pub downloads: Arc<View>,
    pub queue_draft: Option<downloads::Draft>,
    pub material: material::State,
    /// This catalog was explicitly opened over an existing legacy text editor.
    pub transfer_target: bool,
    root: Option<PathBuf>,
    history_store: Option<domain::Store>,
    epoch: Instant,
    ci: bool,
    select_all: bool,
    surrogate: Option<u16>,
    composing: bool,
    pressed: Option<Hit>,
    job: Option<worker::Search>,
    pending: Option<domain::Request>,
    prefetch_due: Option<u64>,
    search_started: usize,
    prefetch_started: usize,
    prefetch_admitted: usize,
    prefetch_promoted: usize,
    link: Option<Link>,
    closing: bool,
    close_panel: bool,
    open_local_after_close: bool,
    close_after_drain: bool,
    failures: Vec<Fault>,
}

impl Panel {
    pub(super) fn new(ci: bool, root: Option<PathBuf>) -> Self {
        static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
        let loaded = root
            .as_ref()
            .map(|root| domain::Store::load(root.join("catalog-history.bin")));
        let (history_store, mut history, warning) = match loaded {
            Some(Ok((store, history))) => (Some(store), history, String::new()),
            Some(Err(error)) => (None, domain::History::default(), error.to_owned()),
            None => (
                None,
                domain::History::default(),
                "История доступна только до закрытия окна.".into(),
            ),
        };
        if history.view(SourceId::OnlineSequencer).is_none() {
            history
                .set_view(
                    Query {
                        period: 4,
                        filter: 3,
                        ..Query::default()
                    },
                    None,
                    None,
                )
                .expect("fixed Online Sequencer UI defaults");
        }
        let session = Session::with_history(history);
        let drafts = std::array::from_fn(|i| session.source_view(SourceId::ALL[i]).query.clone());
        let query = session.view().query.clone();
        Self {
            owner: NEXT_OWNER
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                    old.checked_add(1)
                })
                .expect("catalog owner exhausted"),
            tab: 0,
            find: String::new(),
            format: Format::All,
            query,
            drafts,
            session,
            focus: Hit::Search,
            row: 0,
            top: 0,
            note: warning.clone(),
            error: !warning.is_empty(),
            downloads: Arc::new(View::default()),
            queue_draft: None,
            material: material::State::default(),
            transfer_target: false,
            root,
            history_store,
            epoch: Instant::now(),
            ci,
            select_all: false,
            surrogate: None,
            composing: false,
            pressed: None,
            job: None,
            pending: None,
            prefetch_due: None,
            search_started: 0,
            prefetch_started: 0,
            prefetch_admitted: 0,
            prefetch_promoted: 0,
            link: None,
            closing: false,
            close_panel: false,
            open_local_after_close: false,
            close_after_drain: false,
            failures: Vec::new(),
        }
    }

    pub fn busy(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.prefetch) || self.pending.is_some()
    }
    pub fn queue_busy(&self) -> bool {
        self.downloads.loading || self.downloads.commands_pending
    }
    pub fn queue_idle(&self) -> bool {
        !self.queue_busy() && !self.downloads.running && self.downloads.active.is_none()
    }
    pub fn writing(&self) -> bool {
        self.material.writing()
            || self
                .downloads
                .active
                .as_ref()
                .is_some_and(|active| active.stage == Stage::Publishing)
    }
    pub fn polls(&self) -> bool {
        self.job.is_some()
            || self.pending.is_some()
            || self.prefetch_due.is_some()
            || self.material.polls()
            || (self.closing && self.writing())
    }
    pub(crate) fn closing(&self) -> bool {
        self.closing
    }
    fn draining(&self) -> bool {
        self.job.is_some() || self.material.polls() || self.writing()
    }
    fn retire(&mut self) {
        self.closing = true;
        self.cancel();
        self.link = None;
        self.material.retire_for_close();
        self.pressed = None;
        self.surrogate = None;
        self.composing = false;
    }
    fn request_window_close(&mut self, ordinary: bool) -> bool {
        if !self.draining() {
            if ordinary {
                // A later explicit WM_CLOSE may arrive after the last join
                // and already fulfills the stored intent. Do not replay it
                // again and show a second unsaved-document prompt.
                self.close_after_drain = false;
                self.close_panel = false;
                self.open_local_after_close = false;
                self.closing = false;
                self.material.resume_after_drain();
            }
            return false;
        }
        // Refusal of an updater close creates no later user close. An
        // already owned user close survives a temporary updater visit.
        self.close_after_drain |= ordinary;
        if ordinary {
            self.close_panel = false;
            self.open_local_after_close = false;
            self.retire();
        }
        true
    }
    fn take_window_close(&mut self) -> bool {
        if self.draining() || !std::mem::take(&mut self.close_after_drain) {
            return false;
        }
        // The replay may be refused by another guard (for example a dirty
        // document). Restore an idle catalog rather than trapping its UI.
        self.closing = false;
        self.material.resume_after_drain();
        true
    }
    fn drain(&mut self) {
        self.retire();
        self.finish_search(true);
        self.material.drain();
        self.close_after_drain = false;
    }
    fn poll_owned_work(&mut self, allow_panel_close: bool) -> Option<bool> {
        self.tick();
        self.material.tick();
        if !allow_panel_close || !self.close_panel || self.close_after_drain || self.draining() {
            return None;
        }
        self.close_panel = false;
        Some(std::mem::take(&mut self.open_local_after_close))
    }
    pub fn can_prepare(&self) -> bool {
        !self.closing
            && self.tab == 1
            && matches!(
                self.session.view().query.source,
                SourceId::OnlineSequencer | SourceId::VirtualPiano
            )
            && self.session.view().selected_item().is_some()
            && !self.material.writing()
            && self.queue_idle()
    }
    pub fn queue_item(&self) -> Option<domain::Item> {
        if self.material.open {
            self.material
                .item
                .clone()
                .filter(|item| material::item_provider(item).is_some())
        } else if self.tab == 3 {
            self.jobs().get(self.row).and_then(|job| {
                let source = crate::catalog_download::provider(&job.url).ok()?;
                domain::Item::new(source, &job.url, job.title()).ok()
            })
        } else if self.tab == 1
            && matches!(
                self.session.view().query.source,
                SourceId::OnlineSequencer | SourceId::VirtualPiano
            )
        {
            self.session.view().selected_item().cloned()
        } else {
            None
        }
    }
    pub fn can_queue(&self) -> bool {
        !self.closing
            && self.downloads.available
            && self.downloads.library_available
            && !self.queue_busy()
            && !self.material.writing()
            && self.queue_item().is_some()
    }
    fn now(&self) -> u64 {
        self.epoch.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
    }
    pub fn sources(&self) -> Vec<&'static domain::Source> {
        domain::sources::find(&self.find, self.format)
    }
    pub fn jobs(&self) -> Arc<[Job]> {
        self.downloads.jobs.clone()
    }
    pub fn rows(&self) -> usize {
        match self.tab {
            0 => self.sources().len(),
            1 => self
                .session
                .view()
                .page
                .as_ref()
                .map_or(0, |page| page.items.len()),
            2 => self.session.history().entries().len(),
            _ => self.jobs().len(),
        }
    }
    pub fn selected_source(&self) -> Option<SourceId> {
        if self.tab == 0 {
            self.sources().get(self.row).map(|source| source.id)
        } else if self.tab == 1 {
            Some(self.query.source)
        } else if self.tab == 2 {
            self.session
                .history()
                .get(self.row)
                .map(|query| query.source)
        } else {
            None
        }
    }
    pub fn input(&self) -> &str {
        if self.tab == 0 {
            &self.find
        } else {
            &self.query.search
        }
    }
    pub fn can_search(&self) -> bool {
        !self.closing && self.query.source.supports_search()
    }
    pub fn input_label(&self, width: i32) -> String {
        let text = self.input();
        if self.focus != Hit::Search {
            return text.into();
        }
        let capacity = ((width - 32) / 8).max(1) as usize;
        let skip = text.chars().count().saturating_sub(capacity);
        let tail: String = text.chars().skip(skip).collect();
        format!(
            "{}{}{}",
            if skip > 0 { "…" } else { "" },
            tail,
            if self.select_all { " ▣" } else { "│" }
        )
    }

    fn message(&mut self, text: impl Into<String>, error: bool) {
        self.note = text.into();
        self.error = error;
    }
    fn stop_prefetch(&mut self) {
        self.prefetch_due = None;
        self.session.cancel_prefetch();
        if let Some(job) = self.job.as_ref().filter(|job| job.prefetch) {
            job.cancel.store(true, Ordering::Release);
        }
    }
    fn cancel(&mut self) {
        self.stop_prefetch();
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release);
        }
        self.pending = None;
        self.session.cancel();
    }
    fn save_history(&mut self) {
        if let Some(store) = &mut self.history_store
            && let Err(error) = store.save(self.session.history())
        {
            self.note = error.into();
            self.error = true;
        }
    }
    fn search(&mut self) {
        if !self.can_search() {
            self.message(
                "У этого источника поиск выполняется на сайте. Нажмите «Открыть сайт».",
                false,
            );
            return;
        }
        self.stop_prefetch();
        let request = match self.session.begin(self.query.clone(), self.now()) {
            Ok(request) => request,
            Err(error) => {
                self.message(error, true);
                return;
            }
        };
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release);
        }
        self.query = request.query.clone();
        self.pending = Some(request);
        self.restore_position();
        self.message("Поиск… Можно отменить или открыть сайт.", false);
    }
    pub(crate) fn history_action_identity(&self) -> String {
        format!("{}:{:?}", self.owner, self.session.history().get(self.row))
    }
    fn restore_history(&mut self) -> bool {
        if self.closing || self.tab != 2 || self.material.open || self.queue_draft.is_some() {
            return false;
        }
        let Some(query) = self.session.history().get(self.row).cloned() else {
            return false;
        };
        if let Err(error) = query.validate() {
            self.message(error, true);
            return false;
        }
        self.change_tab(1);
        self.switch_source(query.source);
        if let Err(error) = self.session.restore_draft(query.clone()) {
            self.message(error, true);
            return false;
        }
        self.query = query;
        self.drafts[self.query.source.index()] = self.query.clone();
        self.restore_position();
        self.focus = Hit::Search;
        self.message(
            "Запрос восстановлен. Проверьте параметры и нажмите «Найти»; поиск ещё не запускался.",
            false,
        );
        true
    }
    fn restore_position(&mut self) {
        let view = self.session.view();
        let index = |id: &Option<String>| {
            view.page
                .as_ref()
                .and_then(|p| p.items.iter().position(|i| Some(&i.id) == id.as_ref()))
                .unwrap_or(0)
        };
        self.row = index(&view.selected);
        self.top = index(&view.top);
    }
    fn navigate(&mut self) {
        let now = self.now();
        if let Some(job) = self
            .job
            .as_mut()
            .filter(|job| job.prefetch && !job.cancel.load(Ordering::Acquire))
        {
            match self
                .session
                .promote_prefetch(&job.request, &self.query, now)
            {
                Ok(Some(request)) => {
                    self.prefetch_due = None;
                    job.request = request;
                    job.prefetch = false;
                    self.prefetch_promoted = self.prefetch_promoted.saturating_add(1);
                    self.restore_position();
                    self.message("Получаем следующую страницу…", false);
                    return;
                }
                Ok(None) => {}
                Err(error) => {
                    self.message(error, true);
                    return;
                }
            }
        }
        self.stop_prefetch();
        match self.session.restore_cached(self.query.clone(), self.now()) {
            Ok(true) => {
                if let Some(job) = &self.job {
                    job.cancel.store(true, Ordering::Release);
                }
                self.pending = None;
                self.query = self.session.view().query.clone();
                self.restore_position();
                self.message("Страница из памяти. «Найти» обновит результаты.", false);
                self.save_history();
                self.schedule_prefetch();
            }
            Ok(false) => self.search(),
            Err(error) => self.message(error, true),
        }
    }
    fn switch_source(&mut self, source: SourceId) {
        self.drafts[self.query.source.index()] = self.query.clone();
        self.cancel();
        self.session.switch_source(source);
        self.query = self.drafts[source.index()].clone();
        self.restore_position();
    }
    fn position(&mut self, at: usize, visible: usize) {
        self.row = at.min(self.rows().saturating_sub(1));
        self.top = self.top.min(self.rows().saturating_sub(visible));
        if self.row < self.top {
            self.top = self.row;
        }
        if self.row >= self.top + visible {
            self.top = self.row + 1 - visible;
        }
        if self.tab == 1 {
            let page = self.session.view().page.as_ref();
            let id = page
                .and_then(|p| p.items.get(self.row))
                .map(|i| i.id.clone());
            let top = page
                .and_then(|p| p.items.get(self.top))
                .map(|i| i.id.clone());
            self.session.select(id.as_deref());
            self.session.set_top(top.as_deref());
        }
    }
    fn change_tab(&mut self, tab: u8) {
        if tab > 3 || tab == self.tab {
            return;
        }
        self.cancel();
        self.tab = tab;
        self.row = 0;
        self.top = 0;
        self.focus = if tab < 2 { Hit::Search } else { Hit::Tab(tab) };
        self.surrogate = None;
        self.select_all = false;
        self.pressed = None;
        self.note.clear();
        self.error = false;
        if tab == 1 {
            self.restore_position();
        }
        if tab == 3 {
            self.message(self.downloads.message.clone(), self.downloads.error);
        }
    }
    fn type_text(&mut self, text: &str) {
        if self.material.open || self.queue_draft.is_some() {
            return;
        }
        if self.focus != Hit::Search
            || self.tab > 1
            || text.is_empty()
            || text.chars().any(char::is_control)
        {
            return;
        }
        let target = if self.tab == 0 {
            &mut self.find
        } else {
            &mut self.query.search
        };
        let mut next = if self.select_all {
            String::new()
        } else {
            target.clone()
        };
        next.push_str(text);
        if next.encode_utf16().count() > 200 {
            return;
        }
        *target = next;
        self.select_all = false;
        if self.tab == 1 {
            self.cancel();
            self.query.page = 1;
            self.restore_position();
        } else {
            self.row = 0;
            self.top = 0;
        }
    }
    fn char_unit(&mut self, unit: u16) {
        if self.material.open
            || self.queue_draft.is_some()
            || self.focus != Hit::Search
            || self.tab > 1
        {
            return;
        }
        let previous = self.surrogate.take();
        let character = match unit {
            0xd800..=0xdbff => {
                self.surrogate = Some(unit);
                return;
            }
            0xdc00..=0xdfff => previous.and_then(|p| char::decode_utf16([p, unit]).next()?.ok()),
            _ => char::from_u32(u32::from(unit)),
        };
        if character == Some('\u{8}') {
            let target = if self.tab == 0 {
                &mut self.find
            } else {
                &mut self.query.search
            };
            if self.select_all {
                target.clear();
            } else {
                target.pop();
            }
            self.select_all = false;
            if self.tab == 1 {
                self.cancel();
                self.query.page = 1;
                self.restore_position();
            } else {
                self.row = 0;
                self.top = 0;
            }
        } else if let Some(c) = character {
            self.type_text(&c.to_string());
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // Normal panel closure has already polled every join. The post-pump
        // application drain captures faults before Logger finishes. This
        // fallback also retains workers if an early teardown bypasses it.
        self.drain();
    }
}

pub(super) fn open(hwnd: Handle, app: &mut App) {
    open_mode(hwnd, app, false);
}

pub(super) fn open_for_text(hwnd: Handle, app: &mut App) -> Result<(), String> {
    if !source::available(app)
        || app.audition_busy()
        || app.player.read().0.busy()
        || !app
            .book
            .text
            .as_ref()
            .is_some_and(|editor| editor.is_legacy() && !editor.composing && !editor.dragging)
    {
        return Err(
            "Остановите прослушивание и откройте старый текст для переноса карточки.".into(),
        );
    }
    open_mode(hwnd, app, true);
    if app
        .catalog
        .as_ref()
        .is_none_or(|panel| !panel.transfer_target)
    {
        return Err("Закройте другую панель перед открытием каталога.".into());
    }
    Ok(())
}

fn open_mode(hwnd: Handle, app: &mut App, from_text: bool) {
    if app.catalog.is_some() {
        return;
    }
    if app.preferences.is_some()
        || app.data.is_some()
        || app.music.is_some()
        || app.history.panel.is_some()
        || app.import.is_some()
        || app.game.open
        || app.sound.open
        || app.midi.step != 0
        || app.calibration.active()
        || app.calibration.busy()
        || (app.book.open && !from_text)
        || app.pending.is_some()
        || app.practice.is_some()
        || app.manual.is_some()
        || app.placement.editing()
    {
        app.hud_error = Some("Закройте текущую панель перед открытием каталога.".into());
        invalidate(hwnd);
        return;
    }
    let root = if app.ci {
        std::env::var_os("PIANINO_CATALOG_PROFILE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    } else {
        sc::location().and_then(|p| p.parent().map(Path::to_owned))
    };
    app.catalog = Some(Panel::new(app.ci, root));
    app.catalog.as_mut().unwrap().transfer_target = from_text;
    downloads::attach(hwnd, app);
    app.hover = None;
    app.focus = None;
    app.pressed = None;
    invalidate(hwnd);
}

pub(super) fn close(hwnd: Handle, app: &mut App) -> bool {
    if let Some(panel) = &mut app.catalog {
        panel.retire();
        panel.close_panel = true;
        panel.tick();
        panel.material.tick();
        if panel.draining() {
            if !panel.error {
                panel.message("Завершаем действия каталога…", false);
            }
            arm(hwnd, app);
            invalidate(hwnd);
            return false;
        }
        panel.save_history();
        if panel.error && panel.history_store.is_some() {
            // The error remains visible while the user decides whether to
            // leave; Escape may always leave without overwriting a conflict.
            app.hud_error = Some(panel.note.clone());
        }
        if panel.material.error {
            app.hud_error = Some(panel.material.note.clone());
        }
    }
    retain_failures(app);
    app.catalog = None;
    unsafe {
        KillTimer(hwnd, TIMER);
        ReleaseCapture();
    }
    app.focus = None;
    app.hover = None;
    invalidate(hwnd);
    true
}

fn finish_panel_close(hwnd: Handle, app: &mut App, request: Option<bool>) -> bool {
    let Some(open_local) = request else {
        return false;
    };
    if close(hwnd, app) {
        if open_local {
            document::request(hwnd, app, None);
        }
    } else if let Some(panel) = app.catalog.as_mut() {
        panel.open_local_after_close |= open_local;
    }
    true
}

fn retain_failures(app: &mut App) {
    let Some(panel) = app.catalog.as_mut() else {
        return;
    };
    panel.failures.append(&mut panel.material.failures);
    for fault in panel.failures.drain(..) {
        if let Some(logger) = app.diagnostic.as_mut() {
            logger.record_failure(fault);
        }
    }
}

/// Called only outside all message and UIA borrows, before replaying the
/// complete ordinary WM_CLOSE route and its dirty-document guards.
pub(super) fn window_close_ready(app: &mut App) -> bool {
    app.catalog.as_mut().is_some_and(Panel::take_window_close)
}

/// The final application owner calls this after the native pump has ended.
pub(super) fn drain_on_shutdown(app: &mut App) {
    if let Some(panel) = app.catalog.as_mut() {
        panel.drain();
    }
    retain_failures(app);
}

pub(super) fn accept_browser(
    hwnd: Handle,
    app: &mut App,
    material: crate::catalog_browser::Material,
) -> Result<(), String> {
    if app.catalog.is_none() {
        open(hwnd, app);
    }
    let directory = music::directory(app.ci);
    let panel = app
        .catalog
        .as_mut()
        .ok_or("Закройте текущую панель и откройте каталог для передачи страницы.")?;
    if panel.closing || panel.material.writing() || !panel.queue_idle() {
        return Err(
            "Дождитесь завершения записи или действия очереди перед передачей страницы.".into(),
        );
    }
    panel.stop_prefetch();
    panel.material.captured(material, directory, app.ci)?;
    panel.focus = Hit::MaterialBack;
    arm(hwnd, app);
    invalidate(hwnd);
    Ok(())
}

pub(super) fn accessibility_action(hwnd: Handle, app: &mut App, hit: Hit) {
    accessibility::product_focus();
    activate(hwnd, app, &app_layout(hwnd, app), hit);
}

pub(super) fn accessibility_value(hwnd: Handle, app: &mut App, value: &str) -> bool {
    let Some(panel) = app.catalog.as_mut() else {
        return false;
    };
    if panel.closing
        || panel.material.open
        || panel.queue_draft.is_some()
        || panel.tab > 1
        || value.encode_utf16().count() > 200
        || value.chars().any(char::is_control)
    {
        return false;
    }
    panel.focus = Hit::Search;
    panel.select_all = false;
    if panel.tab == 0 {
        panel.find = value.into();
        panel.row = 0;
        panel.top = 0;
    } else {
        panel.cancel();
        panel.query.search = value.into();
        panel.query.page = 1;
        panel.restore_position();
    }
    arm(hwnd, app);
    invalidate(hwnd);
    true
}

fn activate(hwnd: Handle, app: &mut App, layout: &canvas::Layout, hit: Hit) {
    if hit != Hit::Stop && app.catalog.as_ref().is_some_and(|panel| panel.closing) {
        return;
    }
    if app.catalog.as_ref().is_none_or(|panel| {
        !layout
            .catalog_controls(panel)
            .iter()
            .any(|c| c.hit == hit && c.enabled)
    }) {
        return;
    }
    if hit == Hit::Stop {
        app.catalog.as_mut().unwrap().material.stop();
        action(hwnd, app, 2);
        arm(hwnd, app);
        invalidate(hwnd);
        return;
    }
    if matches!(
        hit,
        Hit::QueueImport
            | Hit::QueueCancel
            | Hit::QueueRetry
            | Hit::QueueClear
            | Hit::QueueStart
            | Hit::QueuePause
            | Hit::QueueReload
            | Hit::QueueEnqueue
            | Hit::QueueDestination
            | Hit::QueueConfirm
            | Hit::QueueDraftCancel
    ) {
        if let Some(panel) = app.catalog.as_mut() {
            panel.stop_prefetch();
        }
        downloads::activate(hwnd, app, hit);
        return;
    }
    if matches!(
        hit,
        Hit::Prepare
            | Hit::MaterialBack
            | Hit::MaterialCancel
            | Hit::MaterialPreview
            | Hit::MaterialStop
            | Hit::MaterialDestination
            | Hit::MaterialSave
            | Hit::MaterialOpen
            | Hit::MaterialOriginal
            | Hit::MaterialSite
            | Hit::MaterialResume
            | Hit::MaterialUp
            | Hit::MaterialDown
            | Hit::MaterialTransfer
    ) {
        material::activate(hwnd, app, hit);
        return;
    }
    if hit == Hit::Back {
        close(hwnd, app);
        return;
    }
    if hit == Hit::Import {
        if app.catalog.as_ref().is_some_and(Panel::writing) {
            return;
        }
        if let Some(panel) = app.catalog.as_mut() {
            panel.open_local_after_close = true;
        }
        if close(hwnd, app) {
            document::request(hwnd, app, None);
        }
        return;
    }
    let Some(panel) = app.catalog.as_mut() else {
        return;
    };
    panel.focus = hit;
    panel.select_all = false;
    panel.surrogate = None;
    match hit {
        Hit::Tab(tab) => panel.change_tab(tab),
        Hit::Search => {}
        Hit::Format => {
            panel.format = panel.format.next();
            panel.row = 0;
            panel.top = 0;
        }
        Hit::Source => {
            let next = if panel.query.source == SourceId::OnlineSequencer {
                SourceId::VirtualPiano
            } else {
                SourceId::OnlineSequencer
            };
            panel.switch_source(next);
        }
        Hit::Sort | Hit::Period | Hit::Filter => {
            panel.cancel();
            let (value, max) = match hit {
                Hit::Sort => (&mut panel.query.sort, 5),
                Hit::Period => (&mut panel.query.period, 4),
                _ => (&mut panel.query.filter, 3),
            };
            *value = *value % max + 1;
            panel.query.page = 1;
        }
        Hit::Reset => {
            panel.cancel();
            if panel.tab == 0 {
                panel.format = Format::All;
                panel.row = 0;
                panel.top = 0;
            } else {
                panel.query.reset_filters();
                panel.restore_position();
            }
        }
        Hit::Go => {
            if panel.tab == 2 {
                if panel.restore_history() {
                    panel.search();
                }
            } else {
                panel.search();
            }
        }
        Hit::RestoreQuery => {
            panel.restore_history();
        }
        Hit::Cancel => {
            panel.cancel();
            panel.message("Поиск отменён. Отложенное действие удалено.", false);
        }
        Hit::Previous => {
            if panel.query.page > 1 {
                panel.query.page -= 1;
                panel.navigate();
            }
        }
        Hit::Next => {
            if panel
                .session
                .view()
                .page
                .as_ref()
                .is_some_and(|p| p.has_more)
                && panel.query.page < domain::query::MAX_PAGE
            {
                panel.query.page += 1;
                panel.navigate();
            }
        }
        Hit::Row(at) => panel.position(at, layout.catalog_rows(panel)),
        Hit::Up => panel.position(panel.row.saturating_sub(1), layout.catalog_rows(panel)),
        Hit::Down => panel.position(panel.row.saturating_add(1), layout.catalog_rows(panel)),
        Hit::Catalog => {
            if let Some(source) = panel.selected_source().filter(|s| s.supports_search()) {
                panel.change_tab(1);
                panel.switch_source(source);
                panel.focus = Hit::Search;
            }
        }
        Hit::Site => panel.stage_link(),
        _ => {}
    }
    arm(hwnd, app);
    invalidate(hwnd);
}

fn arm(hwnd: Handle, app: &App) {
    downloads::arm(hwnd, app);
    if app.catalog.as_ref().is_some_and(Panel::polls) {
        unsafe {
            SetTimer(hwnd, TIMER, 50, 0);
        }
    }
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> Option<isize> {
    if let Some(result) = downloads::route(hwnd, app, msg, wp) {
        return Some(result);
    }
    if app.ci && msg == CI_ACTION {
        if wp == 0 {
            open(hwnd, app);
            return Some(isize::from(app.catalog.is_some()));
        }
        if matches!(wp, 50 | 51) && std::env::var_os("PIANINO_BROWSER_FIXTURE_ORIGIN").is_some() {
            let Some(panel) = app.catalog.as_mut() else {
                return Some(0);
            };
            let (source, url) = if wp == 50 {
                (
                    SourceId::OnlineSequencer,
                    "https://onlinesequencer.net/318701",
                )
            } else {
                (
                    SourceId::VirtualPiano,
                    "https://virtualpiano.net/music-sheet/fixture/",
                )
            };
            panel.link = Some(Link {
                source,
                url: url.into(),
                root: panel.root.clone(),
                ci: true,
                material: false,
            });
            return Some(1);
        }
        let hit = match wp {
            1..=4 => Hit::Tab((wp - 1) as u8),
            5 => Hit::Format,
            6 => Hit::Go,
            7 => Hit::Cancel,
            8 => Hit::Source,
            9 => Hit::Reset,
            10 => Hit::Next,
            11 => Hit::Previous,
            12 => Hit::Site,
            13 => Hit::Back,
            14 => Hit::QueueImport,
            15 => Hit::QueueCancel,
            16 => Hit::QueueRetry,
            17 => Hit::QueueClear,
            18 => Hit::Catalog,
            19 => Hit::Search,
            20 => Hit::Sort,
            21 => Hit::Period,
            22 => Hit::Filter,
            23 => Hit::Stop,
            24 => Hit::Prepare,
            25 => Hit::MaterialBack,
            26 => Hit::MaterialCancel,
            27 => Hit::MaterialPreview,
            28 => Hit::MaterialStop,
            29 => Hit::MaterialDestination,
            30 => Hit::MaterialSave,
            31 => Hit::MaterialOpen,
            32 => Hit::MaterialOriginal,
            33 => Hit::MaterialSite,
            34 => Hit::MaterialResume,
            35 => Hit::MaterialUp,
            36 => Hit::MaterialDown,
            37 => Hit::QueueStart,
            38 => Hit::QueuePause,
            39 => Hit::QueueEnqueue,
            40 => Hit::QueueDestination,
            41 => Hit::QueueConfirm,
            42 => Hit::QueueDraftCancel,
            43 => Hit::QueueReload,
            44 => Hit::MaterialTransfer,
            45 => Hit::RestoreQuery,
            100..=599 => Hit::Row(wp - 100),
            _ => return Some(-1),
        };
        if app.catalog.is_none() {
            return Some(0);
        }
        activate(hwnd, app, layout, hit);
        return Some(1);
    }
    if app.ci && msg == CI_METRIC {
        if (60..=77).contains(&wp) || (83..=85).contains(&wp) {
            return Some(downloads::metric(app, wp));
        }
        // The current Book identity is independent of an open catalog panel.
        if (48..=55).contains(&wp) {
            return Some(digest_word(
                pianino_midi::project_file::sha256(app.book.project.bytes()),
                wp - 48,
            ));
        }
        let Some(panel) = app.catalog.as_ref() else {
            return Some(if wp == 0 { 0 } else { -1 });
        };
        return Some(match wp {
            0 => 1,
            1 => panel.tab as isize,
            2 => panel.rows() as isize,
            3 => isize::from(panel.busy()),
            4 => isize::from(panel.error),
            5 => panel.session.history().entries().len() as isize,
            6 => panel.query.source.index() as isize,
            7 => panel.query.sort as isize,
            8 => panel.query.period as isize,
            9 => panel.query.filter as isize,
            10 => panel.query.page as isize,
            11 => panel.query.search.chars().count() as isize,
            12 => panel.row as isize,
            13 => panel.top as isize,
            14 => isize::from(panel.queue_busy()),
            15 => panel.jobs().get(panel.row).map_or(-1, |j| j.state as isize),
            16 => isize::from(panel.session.view().page.is_some()),
            17 => panel.format.index() as isize,
            18 => panel.session.view().failure.as_ref().map_or(0, |_| 1),
            20 => isize::from(panel.material.open),
            21 => isize::from(panel.material.loading()),
            22 => isize::from(panel.material.playable().is_some()),
            23 => isize::from(panel.material.error),
            24 => panel
                .material
                .playable()
                .map_or(-1, |p| p.native_notes as isize),
            25 => panel
                .material
                .playable()
                .map_or(-1, |p| p.keyboard_notes as isize),
            26 => panel
                .material
                .listening
                .as_ref()
                .map_or(-1, |p| p.player.read().0 as isize),
            27 => panel
                .material
                .library
                .as_ref()
                .map_or(-1, |l| l.songs().len() as isize),
            28 => panel.material.destination.map_or(0, |id| id as isize),
            29 => isize::from(panel.material.writing()),
            30 => panel.material.saved.as_ref().map_or(0, |s| s.id as isize),
            31 => panel.material.saves as isize,
            32 => item_number(panel.material.item.as_ref()),
            33 => item_number(panel.material.listening.as_ref().map(|p| &p.item)),
            34 => app.book.project.original().notes.len() as isize,
            35 => app.book.project.bytes().len() as isize,
            36 => isize::from(app.book.dirty()),
            37 => app.player.read().0 as isize,
            38 => panel
                .material
                .data
                .as_ref()
                .map_or(-1, |d| d.original.len() as isize),
            39 => item_number(panel.session.view().selected_item()),
            40..=47 => panel
                .material
                .data
                .as_ref()
                .map_or(-1, |d| digest_word(d.digest, wp - 40)),
            78 => material::provider_number(if panel.material.open {
                panel.material.provider()
            } else {
                panel
                    .session
                    .view()
                    .selected_item()
                    .and_then(material::item_provider)
            }),
            79 => {
                if panel.material.playable().is_some() {
                    material::provider_number(panel.material.provider())
                } else {
                    0
                }
            }
            80 => material::provider_number(
                panel
                    .material
                    .listening
                    .as_ref()
                    .and_then(|p| material::item_provider(&p.item)),
            ),
            81 => isize::from(panel.material.preview_matches()),
            82 => panel
                .material
                .data
                .as_ref()
                .and_then(|d| d.duration_ms)
                .map_or(-1, |ms| ms.round() as isize),
            86 => panel.material.generation() as isize,
            87 => isize::from(
                panel.transfer_target && panel.material.can_transfer() && panel.queue_idle(),
            ),
            88 => isize::from(panel.job.as_ref().is_some_and(|job| job.prefetch)),
            89 => panel.session.cache_len() as isize,
            90 => isize::from(panel.prefetch_due.is_some()),
            91 => isize::from(panel.session.view().from_cache),
            92 => panel.session.view().query.page as isize,
            93 => panel.search_started as isize,
            94 => panel.prefetch_started as isize,
            95 => panel.prefetch_admitted as isize,
            96 => panel.prefetch_promoted as isize,
            _ => -1,
        });
    }
    // Every ordinary message uses the same completion boundary as the owned
    // timer. Failed or stopped timers must not leave a finished panel locked.
    // A whole-window WM_CLOSE keeps its own guards and supersedes local import.
    let visible_work = app
        .catalog
        .as_ref()
        .is_some_and(|panel| panel.busy() || panel.material.polls());
    let panel_close = app
        .catalog
        .as_mut()
        .and_then(|panel| panel.poll_owned_work(msg != 0x10));
    retain_failures(app);
    if finish_panel_close(hwnd, app, panel_close) {
        return Some(0);
    }
    if msg == 0x113 && wp == TIMER {
        if app.catalog.as_ref().is_none_or(|p| !p.polls()) {
            unsafe {
                KillTimer(hwnd, TIMER);
            }
        }
        if visible_work {
            invalidate(hwnd);
        }
        return Some(0);
    }
    let panel = app.catalog.as_mut()?;
    if panel.closing && matches!(msg, 0x100 | 0x102 | 0x104 | 0x200..=0x202 | 0x20a) {
        // Stopping current playback remains useful while reads drain. Every
        // replacement, navigation, write and text edit stays disabled.
        let stop = match msg {
            0x201 => {
                layout.catalog_hit(panel, lp as i16 as i32, (lp >> 16) as i16 as i32)
                    == Some(Hit::Stop)
            }
            0x100 | 0x104 if wp <= 255 && lp & (1 << 30) == 0 => {
                let (ctrl, shift, alt) = unsafe {
                    (
                        GetKeyState(17) < 0,
                        GetKeyState(16) < 0,
                        GetKeyState(18) < 0 || GetKeyState(91) < 0 || GetKeyState(92) < 0,
                    )
                };
                let key = wp as u16 | if ctrl { sc::CTRL } else { 0 };
                !alt && !shift && app.keys.0[2] != 0 && key == app.keys.0[2]
            }
            _ => false,
        };
        if stop {
            panel.material.stop();
            action(hwnd, app, 2);
            arm(hwnd, app);
            invalidate(hwnd);
        }
        return Some(0);
    }
    match msg {
        0x102 | 0x200..=0x202 | 0x20a if panel.composing => return Some(0),
        0x100 | 0x104 => {
            if wp > 255 {
                return Some(0);
            }
            let (ctrl, shift, alt) = unsafe {
                (
                    GetKeyState(17) < 0,
                    GetKeyState(16) < 0,
                    GetKeyState(18) < 0 || GetKeyState(91) < 0 || GetKeyState(92) < 0,
                )
            };
            if alt {
                return None;
            }
            if panel.composing {
                return Some(0);
            }
            let repeat = lp & (1 << 30) != 0;
            if repeat && matches!(wp, 9 | 13 | 27 | 32) {
                return Some(0);
            }
            // Stop keeps its existing owner and never starts a catalog task.
            let key = wp as u16 | if ctrl { sc::CTRL } else { 0 };
            if !shift && app.keys.0[2] != 0 && key == app.keys.0[2] {
                panel.material.stop();
                action(hwnd, app, 2);
                arm(hwnd, app);
                return Some(0);
            }
            if ctrl
                && wp == 0x41
                && panel.focus == Hit::Search
                && panel.queue_draft.is_none()
                && !panel.material.open
            {
                panel.select_all = true;
            } else if ctrl
                && matches!(wp, 0x46 | 0x4b)
                && panel.tab < 2
                && !panel.material.open
                && panel.queue_draft.is_none()
            {
                panel.focus = Hit::Search;
                panel.select_all = true;
            } else if ctrl
                && wp == 0x56
                && panel.focus == Hit::Search
                && panel.queue_draft.is_none()
                && !panel.material.open
            {
                match clipboard::paste(hwnd) {
                    Ok(text) => panel.type_text(&text),
                    Err(error) => panel.message(error, true),
                }
            } else if !ctrl {
                match wp {
                    27 => {
                        if panel.queue_draft.is_some() {
                            activate(hwnd, app, layout, Hit::QueueDraftCancel);
                        } else if panel.material.open {
                            let hit = if panel.material.loading() {
                                Hit::MaterialCancel
                            } else {
                                Hit::MaterialBack
                            };
                            activate(hwnd, app, layout, hit);
                        } else if panel.tab == 1 && panel.session.view().loading {
                            activate(hwnd, app, layout, Hit::Cancel);
                        } else {
                            close(hwnd, app);
                        }
                    }
                    9 => {
                        let controls: Vec<_> = layout
                            .catalog_controls(panel)
                            .into_iter()
                            .filter(|c| c.enabled)
                            .collect();
                        let at = controls
                            .iter()
                            .position(|c| c.hit == panel.focus)
                            .unwrap_or(0);
                        panel.focus = controls
                            [(at + if shift { controls.len() - 1 } else { 1 }) % controls.len()]
                        .hit;
                    }
                    13 | 32 if panel.focus != Hit::Search => {
                        let hit = panel.focus;
                        activate(hwnd, app, layout, hit);
                    }
                    13 if panel.tab == 1 && !panel.material.open && panel.queue_draft.is_none() => {
                        activate(hwnd, app, layout, Hit::Go)
                    }
                    0x26 | 0x28 | 0x21 | 0x22 | 0x23 | 0x24 if panel.queue_draft.is_some() => {}
                    0x26 | 0x28 | 0x21 | 0x22 | 0x23 | 0x24 if panel.material.open => {
                        let hit = if matches!(wp, 0x26 | 0x21 | 0x24) {
                            Hit::MaterialUp
                        } else {
                            Hit::MaterialDown
                        };
                        activate(hwnd, app, layout, hit);
                    }
                    0x26 | 0x28 | 0x21 | 0x22 | 0x23 | 0x24
                        if panel.focus != Hit::Search || wp == 0x28 =>
                    {
                        let visible = layout.catalog_rows(panel);
                        let at = match wp {
                            0x26 => panel.row.saturating_sub(1),
                            0x28 => panel.row + 1,
                            0x21 => panel.row.saturating_sub(visible),
                            0x22 => panel.row.saturating_add(visible),
                            0x24 => 0,
                            _ => panel.rows().saturating_sub(1),
                        };
                        panel.position(at, visible);
                        panel.focus = Hit::Row(panel.row);
                    }
                    _ => {}
                }
            }
            invalidate(hwnd);
            return Some(0);
        }
        0x102 | ime::CHARACTER => {
            if msg == 0x102 && unsafe { GetKeyState(17) < 0 && GetKeyState(18) >= 0 } {
                return Some(0);
            }
            if let Ok(unit) = u16::try_from(wp) {
                panel.char_unit(unit);
            }
            invalidate(hwnd);
            return Some(0);
        }
        ime::START => {
            if panel.material.open || panel.queue_draft.is_some() {
                return Some(0);
            }
            panel.composing = true;
            panel.surrogate = None;
            panel.pressed = None;
            unsafe {
                ReleaseCapture();
            }
            return None;
        }
        ime::END => {
            panel.composing = false;
            panel.surrogate = None;
            return None;
        }
        ime::UPDATE if lp & ime::RESULT != 0 => {
            if panel.material.open || panel.queue_draft.is_some() {
                return Some(0);
            }
            panel.surrogate = None;
            match ime::result(hwnd) {
                Ok(text) => panel.type_text(&text),
                Err(error) => panel.message(error, true),
            }
            ime::remaining(hwnd, wp, lp);
            invalidate(hwnd);
            return Some(0);
        }
        ime::LAYOUT_CHANGED => {
            panel.composing = false;
            panel.surrogate = None;
            return None;
        }
        ime::UPDATE => return None,
        0x200..=0x202 => {
            let hit = layout.catalog_hit(panel, lp as i16 as i32, (lp >> 16) as i16 as i32);
            if msg == 0x201 {
                panel.pressed = hit;
                if hit.is_some() {
                    unsafe {
                        SetCapture(hwnd);
                    }
                }
            } else if msg == 0x202 {
                let pressed = panel.pressed.take();
                unsafe {
                    ReleaseCapture();
                }
                if let Some(hit) = pressed.filter(|pressed| Some(*pressed) == hit) {
                    activate(hwnd, app, layout, hit);
                }
            }
            invalidate(hwnd);
            return Some(0);
        }
        0x20a => {
            if panel.queue_draft.is_some() {
                return Some(0);
            }
            let down = ((wp >> 16) as i16) < 0;
            if panel.material.open {
                let hit = if down {
                    Hit::MaterialDown
                } else {
                    Hit::MaterialUp
                };
                activate(hwnd, app, layout, hit);
                return Some(0);
            }
            panel.position(
                if down {
                    panel.row + 1
                } else {
                    panel.row.saturating_sub(1)
                },
                layout.catalog_rows(panel),
            );
            invalidate(hwnd);
            return Some(0);
        }
        0x215 | 0x08 | 0x05 => {
            if msg == 0x08 {
                panel.material.pause_for_focus();
                unsafe {
                    SetTimer(hwnd, TIMER, 50, 0);
                }
            }
            panel.pressed = None;
            panel.surrogate = None;
            panel.composing = false;
        }
        0x10 => {
            if panel.request_window_close(!update_owner::closing()) {
                if !panel.error {
                    panel.message("Завершаем действия каталога…", false);
                }
                arm(hwnd, app);
                invalidate(hwnd);
                return Some(0);
            }
            panel.save_history();
        }
        0x233 => {
            document::discard_drop(wp as Handle);
            let text = "Для открытия файла вернитесь в список и нажмите «Открыть локальный файл».";
            if panel.material.open {
                panel.material.message(text, false);
            } else {
                panel.message(text, false);
            }
            invalidate(hwnd);
            return Some(0);
        }
        _ => {}
    }
    None
}

fn item_number(item: Option<&domain::Item>) -> isize {
    item.and_then(|i| i.id.rsplit('/').next()?.parse().ok())
        .unwrap_or(-1)
}
fn digest_word(digest: [u8; 32], index: usize) -> isize {
    u32::from_le_bytes(digest[index * 4..index * 4 + 4].try_into().unwrap()) as isize
}

/// Opening a browser may synchronously change focus. Execute only after
/// releasing App, as for the existing deferred notification activation.
pub(super) struct Link {
    url: String,
    source: SourceId,
    root: Option<PathBuf>,
    ci: bool,
    material: bool,
}

impl Panel {
    fn stage_link(&mut self) {
        let value = match self.tab {
            0 => self
                .selected_source()
                .map(|s| (s, s.source().address.to_owned())),
            1 => self
                .session
                .view()
                .selected_item()
                .map(|i| (self.query.source, i.id.clone()))
                .or_else(|| self.query.url().ok().map(|url| (self.query.source, url))),
            2 => self
                .session
                .history()
                .get(self.row)
                .and_then(|q| q.url().ok().map(|url| (q.source, url))),
            _ => self.jobs().get(self.row).and_then(|j| {
                crate::catalog_download::provider(&j.url)
                    .ok()
                    .map(|source| (source, j.url.clone()))
            }),
        };
        if let Some((source, url)) = value {
            if url != source.source().address
                && source.page_url(&url).is_err()
                && Query::from_url(source, &url).is_err()
            {
                self.message("Ссылка каталога не прошла проверку.", true);
                return;
            }
            self.link = Some(Link {
                url,
                source,
                root: self.root.clone(),
                ci: self.ci,
                material: false,
            });
        }
    }
    pub(super) fn take_link(&mut self) -> Option<Link> {
        self.link.take()
    }
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        owner: Handle,
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> isize;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut std::ffi::c_void, flags: u32) -> i32;
    fn CoUninitialize();
}

pub(super) fn flush_link(hwnd: Handle, link: Link) {
    let embedded = matches!(
        link.source,
        SourceId::OnlineSequencer | SourceId::VirtualPiano
    ) && (!link.ci || std::env::var_os("PIANINO_BROWSER_FIXTURE_ORIGIN").is_some());
    let result = if embedded {
        link.root
            .as_deref()
            .ok_or_else(|| "Папка отдельного профиля браузера недоступна.".to_owned())
            .and_then(|root| {
                super::browser_window::open(hwnd, link.source, root, &link.url, link.ci)
            })
    } else if link.ci {
        Ok(())
    } else {
        let initialized = unsafe { CoInitializeEx(std::ptr::null_mut(), 6) };
        if initialized < 0 {
            Err("Не удалось открыть браузер. Ссылка доступна в карточке.".to_owned())
        } else {
            let code = unsafe {
                ShellExecuteW(
                    hwnd,
                    wide("open").as_ptr(),
                    wide(&link.url).as_ptr(),
                    null(),
                    null(),
                    1,
                )
            };
            unsafe {
                CoUninitialize();
            }
            if code > 32 {
                Ok(())
            } else {
                Err(
                    "Windows не смогла открыть браузер. Проверьте приложение для HTTPS-ссылок."
                        .to_owned(),
                )
            }
        }
    };
    APP.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(app) = slot.as_mut()
            && let Some(panel) = app.catalog.as_mut()
        {
            let (text, error) = match result {
                Ok(()) => (
                    if embedded {
                        "Открыто встроенное окно сайта. Подготовленную страницу можно передать в каталог."
                    } else if link.ci {
                        "Переход проверен; внешний браузер на стенде не открывается."
                    } else {
                        "Страница открыта в браузере."
                    }.to_owned(),
                    false,
                ),
                Err(error) => (error, true),
            };
            if link.material {
                if panel
                    .material
                    .item
                    .as_ref()
                    .is_some_and(|item| item.id == link.url)
                {
                    panel.material.message(text, error);
                }
            } else {
                panel.message(text, error);
            }
        }
    });
    invalidate(hwnd);
}
