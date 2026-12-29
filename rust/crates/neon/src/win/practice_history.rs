//! P05 reads the three existing stores in an owned native window. Browsing
//! does not construct a Session, replace a Player, or open an audio endpoint.
//! Only the explicit Learning action is deferred to the restored outer owner.
use super::playback_settings::theme;
use super::*;
use crate::{
    session::{
        attempt_review::{Receipt, Summary},
        attempts::catalog,
    },
    training::reviews,
};
use pianino_midi::project_file;
use std::cell::Cell;

#[cfg(test)]
mod lifetime_tests;
mod reader;
mod ui;

const ATTEMPTS: usize = 1001;
const REVIEWS: usize = 1002;
const RECORDS: usize = 1003;
const ROWS: usize = 1004;
const INFORMATION: usize = 1005;
const PROGRESS: usize = 1006;
const EVENTS: usize = 1007;
const PREVIOUS: usize = 1008;
const NEXT: usize = 1009;
const EVENT_PREVIOUS: usize = 1010;
const EVENT_NEXT: usize = 1011;
const REFRESH: usize = 1012;
const LEARNING: usize = 1013;
const CLOSE: usize = 1014;
const STATUS: usize = 202;
const ROW_PAGE: usize = 203;
const ROW_LIMIT: usize = 24;
const EVENT_LIMIT: usize = 24;
const METRIC: u32 = 0x81e9;
const PALETTE: theme::Style = theme::Style {
    primary: &[LEARNING],
    text: &[201],
    status: STATUS,
    source: ROW_PAGE,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn EnableWindow(hwnd: Handle, enabled: i32) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn GetFocus() -> Handle;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetDlgCtrlID(hwnd: Handle) -> i32;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsDialogMessageW(hwnd: Handle, msg: *mut Msg) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn PostMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> i32;
}

#[derive(Clone)]
struct Input {
    source: [u8; 32],
    project: [u8; 32],
    keyboard: keys::Mapping,
    skill: Option<Vec<u8>>,
    timing: Option<(i64, u64)>,
    training: Option<u64>,
}

impl Input {
    fn capture(app: &App) -> Option<Self> {
        if !lesson::entry_available(app) {
            return None;
        }
        let encoded =
            project_file::encode_layers(&app.book.project, [None, None], 0, "review").ok()?;
        Some(Self {
            source: project_file::sha256(app.book.project.bytes()),
            project: project_file::sha256(&encoded),
            keyboard: app.keyboard,
            skill: calibrate::exercise::selected(app).map(|skill| skill.identity_bytes()),
            timing: app
                .calibration
                .saved
                .as_ref()
                .map(|saved| (saved.offset_us(), saved.identity())),
            training: app.practice.as_ref().map(|t| t.reviews.owner),
        })
    }

    fn matches(&self, app: &App) -> bool {
        Self::capture(app).is_some_and(|current| {
            self.source == current.source
                && self.project == current.project
                && self.keyboard == current.keyboard
                && self.skill == current.skill
                && self.timing == current.timing
                && self.training == current.training
        })
    }

    fn accepts(&self, summary: &Summary) -> bool {
        !summary.mode.is_game()
            && self.source == summary.context.source_digest
            && self.project == summary.context.project_digest
    }
}

struct Pending {
    owner: Handle,
    input: Input,
    root: PathBuf,
    rows: Vec<Summary>,
    receipt: Receipt,
}

struct Panel {
    hwnd: Handle,
    owner: Handle,
    ci: bool,
    root: Option<PathBuf>,
    input: Option<Input>,
    section: catalog::Section,
    data: Option<catalog::Catalog>,
    selected: usize,
    first: usize,
    event_first: usize,
    opened: Option<catalog::detail::Opened>,
    requested: Option<catalog::link::ReviewLink>,
    revision: u64,
    pending: Option<reader::Request>,
    job: Option<reader::Job>,
    error: Option<String>,
    followup: Option<Pending>,
    font: Handle,
    dpi: u32,
}

impl Drop for Panel {
    fn drop(&mut self) {
        // Reaping happens only after child destruction on the outer pump.
        // Cancelling the retained task never joins filesystem work here.
        // Its shared read-only lane survives close/reopen with one worker.
        self.job.take();
        if self.font != 0 {
            unsafe { ui::DeleteObject(self.font) };
        }
    }
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<Handle> = const { Cell::new(0) };
    // Preserve cancellation independently of a temporarily borrowed Panel.
    static CANCELLED: Cell<Handle> = const { Cell::new(0) };
}

pub(super) fn available(app: &App) -> bool {
    !app.state.busy()
        && !app.player.read().0.busy()
        && !app.book.open
        && !app.loading.active()
        && app.pending.is_none()
        && app.pressed.is_none()
        && app.manual.is_none()
        && !app.placement.editing()
        && !app.calibration.active()
        && !app.game.open
        && app.game.active.is_none()
        && !app.sound.open
        && app.midi.step == 0
        && app.preferences.is_none()
        && app.data.is_none()
        && app.catalog.is_none()
        && app.import.is_none()
        && app.music.is_none()
        && app.appearance.panel.is_none()
        && app.history.panel.is_none()
        && app
            .practice
            .as_ref()
            .is_none_or(|t| !t.active && !t.is_saved_clip_active() && !t.reviews.opened())
}

fn location(ci: bool) -> Option<PathBuf> {
    if ci {
        std::env::var_os("PIANINO_PRACTICE_DIR")
            .map(PathBuf::from)
            .filter(|root| root.is_absolute())
    } else {
        sc::location().map(|path| path.with_file_name("Practice"))
    }
}

fn child(hwnd: Handle, id: usize) -> Handle {
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, value: &str) {
    unsafe { SetWindowTextW(child(hwnd, id), wide(value).as_ptr()) };
}
fn enable(hwnd: Handle, id: usize, value: bool) {
    unsafe { EnableWindow(child(hwnd, id), i32::from(value)) };
}

fn list(
    hwnd: Handle,
    id: usize,
    values: impl IntoIterator<Item = String>,
    selected: Option<usize>,
) {
    let control = child(hwnd, id);
    unsafe {
        SendMessageW(control, 0xb, 0, 0);
        SendMessageW(control, 0x184, 0, 0);
    }
    for value in values {
        unsafe { SendMessageW(control, 0x180, 0, wide(&value).as_ptr() as isize) };
    }
    if let Some(index) = selected {
        unsafe { SendMessageW(control, 0x186, index, 0) };
    }
    unsafe { SendMessageW(control, 0xb, 1, 0) };
    invalidate(control);
}

impl Panel {
    fn busy(&self) -> bool {
        self.pending.is_some() || self.job.is_some()
    }

    fn count(&self) -> usize {
        self.data
            .as_ref()
            .map_or(0, |data| data.count(self.section))
    }

    fn review(&self) -> Option<&Summary> {
        (self.section == catalog::Section::Reviews).then_some(())?;
        self.data.as_ref()?.reviews.items.get(self.selected)
    }

    fn can_learn(&self) -> bool {
        !self.busy()
            && self.review().is_some_and(|row| {
                self.input.as_ref().is_some_and(|input| input.accepts(row))
                    && self
                        .opened
                        .as_ref()
                        .is_some_and(|opened| opened.receipt == row.receipt)
            })
    }

    fn queue(&mut self, request: reader::Request) {
        self.revision = self.revision.wrapping_add(1).max(1);
        if let Some(job) = &self.job {
            job.cancel();
        }
        self.pending = Some(request);
        self.error = None;
    }

    fn refresh_data(&mut self) {
        self.data = None;
        self.opened = None;
        self.selected = 0;
        self.first = 0;
        self.event_first = 0;
        if self.root.is_some() {
            self.queue(reader::Request::Catalog);
        }
        self.rebuild_rows();
        self.update();
    }

    fn selection_changed(&mut self) {
        self.opened = None;
        self.event_first = 0;
        // A section choice during the initial catalogue read does not cancel
        // that read. It only selects which verified result will be displayed.
        if let Some(data) = &self.data {
            let request = if self.section == catalog::Section::Reviews {
                data.reviews
                    .items
                    .get(self.selected)
                    .map(|row| reader::Request::Detail {
                        receipt: row.receipt.clone(),
                        rows: data.reviews.items.clone(),
                    })
            } else {
                None
            };
            self.revision = self.revision.wrapping_add(1).max(1);
            if let Some(job) = &self.job {
                job.cancel();
            }
            self.pending = None;
            self.error = None;
            if let Some(request) = request {
                self.queue(request);
            }
        }
        self.update();
    }

    fn rebuild_rows(&self) {
        let end = (self.first + ROW_LIMIT).min(self.count());
        list(
            self.hwnd,
            ROWS,
            (self.first..end).filter_map(|index| self.data.as_ref()?.label(self.section, index)),
            (self.selected >= self.first && self.selected < end)
                .then_some(self.selected - self.first),
        );
    }

    fn update(&self) {
        let base = self.data.as_ref().map_or_else(
            || {
                if self.root.is_none() {
                    "Папка локальной истории недоступна.".into()
                } else if !self.busy() {
                    "История не загружена.".into()
                } else {
                    "Читаем локальную историю…".into()
                }
            },
            |data| data.status(self.section),
        );
        let status = self
            .error
            .as_ref()
            .map_or_else(|| base.clone(), |error| format!("{base}\r\n{error}"));
        put(self.hwnd, STATUS, &status);
        let mut selection = self
            .data
            .as_ref()
            .and_then(|data| data.selection(self.section, self.selected));
        if let Some(opened) = &self.opened {
            selection = Some(catalog::Selection {
                information: opened.information(),
                progress: opened.progress.clone(),
            });
        }
        if let Some(selection) = &mut selection {
            if self.section == catalog::Section::Reviews
                && self.opened.is_some()
                && !self.can_learn()
            {
                selection.information.push_str("\r\n");
                selection
                    .information
                    .push_str(self.opened.as_ref().unwrap().learning_unavailable_hint());
            }
        }
        put(
            self.hwnd,
            INFORMATION,
            selection.as_ref().map_or(
                "Выберите запись в одном из трёх разделов.",
                |s| s.information.as_str(),
            ),
        );
        put(
            self.hwnd,
            PROGRESS,
            self.error.as_deref().unwrap_or_else(|| {
                selection.as_ref().map_or(
                    "Сводки, подробные события и фиксированные рекорды хранятся отдельно.",
                    |s| s.progress.as_str(),
                )
            }),
        );
        let event_count = self
            .opened
            .as_ref()
            .map_or(0, catalog::detail::Opened::event_count);
        let event_end = (self.event_first + EVENT_LIMIT).min(event_count);
        list(
            self.hwnd,
            EVENTS,
            (self.event_first..event_end).filter_map(|index| self.opened.as_ref()?.event(index)),
            (event_count != 0).then_some(0),
        );
        let count = self.count();
        put(
            self.hwnd,
            ROW_PAGE,
            &if count == 0 {
                "Нет записей".into()
            } else {
                format!(
                    "Записи {}–{} из {}",
                    self.first + 1,
                    (self.first + ROW_LIMIT).min(count),
                    count
                )
            },
        );
        put(
            self.hwnd,
            205,
            &if event_count == 0 {
                "События доступны у сохранённого подробного разбора".into()
            } else {
                format!(
                    "События {}–{} из {} · время относительно исполнения при его темпе",
                    self.event_first + 1,
                    event_end,
                    event_count
                )
            },
        );
        enable(self.hwnd, ROWS, count > 0);
        enable(self.hwnd, PREVIOUS, self.first > 0);
        enable(self.hwnd, NEXT, self.first + ROW_LIMIT < count);
        enable(self.hwnd, EVENTS, event_count > 0);
        enable(self.hwnd, EVENT_PREVIOUS, self.event_first > 0);
        enable(
            self.hwnd,
            EVENT_NEXT,
            self.event_first + EVENT_LIMIT < event_count,
        );
        enable(self.hwnd, REFRESH, self.root.is_some());
        enable(self.hwnd, LEARNING, self.can_learn());
        invalidate(self.hwnd);
    }

    fn command(&mut self, id: usize, notification: usize) -> bool {
        if matches!(id, CLOSE | 2) && notification == 0 {
            self.followup = None;
            if let Some(job) = &self.job {
                job.cancel();
            }
            return true;
        }
        if notification == 0 {
            match id {
                ATTEMPTS | REVIEWS | RECORDS => {
                    let section = catalog::Section::ALL[id - ATTEMPTS];
                    if self.section != section {
                        self.requested = None;
                        self.section = section;
                        self.selected = 0;
                        self.first = 0;
                        self.rebuild_rows();
                        self.selection_changed();
                    }
                }
                PREVIOUS | NEXT => {
                    let first = if id == PREVIOUS {
                        self.first.saturating_sub(ROW_LIMIT)
                    } else if self.first + ROW_LIMIT < self.count() {
                        self.first + ROW_LIMIT
                    } else {
                        self.first
                    };
                    if first != self.first {
                        self.requested = None;
                        self.first = first;
                        self.selected = first;
                        self.rebuild_rows();
                        self.selection_changed();
                    }
                }
                EVENT_PREVIOUS | EVENT_NEXT => {
                    let count = self
                        .opened
                        .as_ref()
                        .map_or(0, catalog::detail::Opened::event_count);
                    self.event_first = if id == EVENT_PREVIOUS {
                        self.event_first.saturating_sub(EVENT_LIMIT)
                    } else if self.event_first + EVENT_LIMIT < count {
                        self.event_first + EVENT_LIMIT
                    } else {
                        self.event_first
                    };
                    self.update();
                }
                REFRESH => self.refresh_data(),
                LEARNING if self.can_learn() => {
                    self.followup = Some(Pending {
                        owner: self.owner,
                        input: self.input.clone().unwrap(),
                        root: self.root.clone().unwrap(),
                        rows: self.data.as_ref().unwrap().reviews.items.clone(),
                        receipt: self.review().unwrap().receipt.clone(),
                    });
                    return true;
                }
                _ => {}
            }
        } else if id == ROWS && notification == 1 {
            let index = unsafe { SendMessageW(child(self.hwnd, ROWS), 0x188, 0, 0) };
            if let Ok(index) = usize::try_from(index) {
                let selected = self.first.saturating_add(index);
                if index < ROW_LIMIT && selected < self.count() && selected != self.selected {
                    self.requested = None;
                    self.selected = selected;
                    self.selection_changed();
                }
            }
        }
        false
    }

    fn poll(&mut self) {
        if let Some(value) = self.job.as_mut().and_then(reader::Job::poll) {
            let job = self.job.take().unwrap();
            let current = job.revision == self.revision;
            drop(job);
            if current {
                match value {
                    Ok(reader::Update::Catalog(data)) => {
                        let requested = self
                            .requested
                            .as_ref()
                            .map(|link| link.locate(&data.reviews.items));
                        self.data = Some(data);
                        self.selected = requested
                            .as_ref()
                            .map_or(0, |value| value.as_ref().copied().unwrap_or(usize::MAX));
                        self.first = if self.selected == usize::MAX {
                            0
                        } else {
                            self.selected / ROW_LIMIT * ROW_LIMIT
                        };
                        self.rebuild_rows();
                        if let Some(Err(reason)) = requested {
                            // An explicit result must never silently open a
                            // different row after deletion or replacement.
                            self.opened = None;
                            self.error = Some(reason.into());
                        } else {
                            self.selection_changed();
                        }
                    }
                    Ok(reader::Update::Detail(opened)) => {
                        if self
                            .review()
                            .is_some_and(|row| row.receipt == opened.receipt)
                        {
                            match self.requested.as_ref().map_or(Ok(()), |link| {
                                link.accepts(&opened.receipt, &opened.detail)
                            }) {
                                Ok(()) => {
                                    self.opened = Some(opened);
                                    self.error = None;
                                }
                                Err(reason) => self.error = Some(reason.into()),
                            }
                        }
                    }
                    Err(reason) => self.error = Some(reason.into()),
                }
            }
            self.update();
        }
        if self.job.is_none()
            && let Some(request) = self.pending.take()
            && let Some(root) = self.root.clone()
        {
            match reader::Job::start(root, request, self.revision, self.hwnd) {
                Ok(job) => self.job = Some(job),
                Err(reason) => self.error = Some(reason.into()),
            }
            self.update();
        }
    }

    fn metric(&self, key: usize) -> isize {
        match key {
            0 => isize::from(self.busy()),
            1 => self.section as isize,
            2 => self.count() as isize,
            3 => self.selected as isize,
            4 => self
                .opened
                .as_ref()
                .map_or(0, |value| value.event_count() as isize),
            5 => isize::from(self.opened.as_ref().is_some_and(|value| value.compared)),
            6 => isize::from(self.can_learn()),
            7 => self.first as isize,
            8 => self.dpi as isize,
            9 => isize::from(
                self.data
                    .as_ref()
                    .is_some_and(|data| data.origin(self.section) == &catalog::Origin::Backup),
            ),
            _ => -1,
        }
    }
}

pub(super) fn reap(hwnd: Handle) -> bool {
    if WINDOW.get() != hwnd {
        return true;
    }
    if modal_owner::layout_active() {
        return false;
    }
    if unsafe { IsWindow(hwnd) != 0 } {
        return false;
    }
    let panel = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().map_err(|_| ())?;
        if slot.as_ref().is_some_and(|panel| panel.hwnd != hwnd) {
            return Err(());
        }
        Ok(slot.take())
    });
    let Ok(panel) = panel else { return false };
    if let Some(mut panel) = panel {
        if CANCELLED.get() == hwnd {
            panel.followup = None;
        }
        if let Some(pending) = panel.followup.take() {
            PENDING.with(|slot| slot.replace(Some(pending)));
        }
        if WINDOW.get() == hwnd {
            WINDOW.set(0);
        }
    }
    if CANCELLED.get() == hwnd {
        CANCELLED.set(0);
    }
    true
}

fn request_cancel(hwnd: Handle) {
    if WINDOW.get() != hwnd || !modal_owner::owns(hwnd) {
        return;
    }
    CANCELLED.set(hwnd);
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(panel) = slot.as_mut().filter(|panel| panel.hwnd == hwnd)
        {
            panel.followup = None;
            if let Some(job) = &panel.job {
                job.cancel();
            }
        }
    });
    // Reader cancellation never joins on the UI thread. Reaping retains the
    // owner and font until any in-flight native callback has returned.
    modal_owner::request(hwnd);
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 => {
            if matches!(wp & 0xffff, CLOSE | 2) && wp >> 16 == 0 {
                request_cancel(hwnd);
                return 0;
            }
            let close = modal_owner::open_for(hwnd)
                && PANEL.with(|slot| {
                    slot.try_borrow_mut().is_ok_and(|mut slot| {
                        slot.as_mut()
                            .filter(|p| p.hwnd == hwnd)
                            .is_some_and(|panel| panel.command(wp & 0xffff, wp >> 16))
                    })
                });
            if close {
                modal_owner::request(hwnd);
            }
            0
        }
        0x10 => {
            request_cancel(hwnd);
            0
        }
        2 => {
            accessibility::release_window_map(hwnd);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x82 => {
            modal_owner::detached(hwnd);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            let owner = PANEL.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|slot| slot.as_ref().filter(|p| p.hwnd == hwnd).map(|p| p.owner))
            });
            if let Some(owner) = owner {
                ui::layout(hwnd, owner);
            }
            0
        }
        reader::READY => 0,
        METRIC => PANEL.with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|slot| {
                    slot.as_ref()
                        .filter(|p| p.hwnd == hwnd && p.ci)
                        .map(|panel| panel.metric(wp))
                })
                .unwrap_or(-1)
        }),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(owner: Handle, app: &App) -> Result<(), String> {
    open_selected(owner, app, None)
}

/// Explicit navigation from a fully joined Game Assist result. The existing
/// catalogue and exact-receipt reader run asynchronously; no Session or
/// Player is constructed, and GameFixed still cannot enter local training.
pub(super) fn open_game_review(
    owner: Handle,
    app: &App,
    root: PathBuf,
    link: catalog::link::ReviewLink,
) -> Result<(), String> {
    if location(app.ci).as_ref() != Some(&root) {
        return Err("Папка истории изменилась. Откройте сохранённый разбор через историю.".into());
    }
    open_selected(owner, app, Some(link))
}

fn open_selected(
    owner: Handle,
    app: &App,
    requested: Option<catalog::link::ReviewLink>,
) -> Result<(), String> {
    let existing = WINDOW.get();
    if existing != 0 {
        if requested.is_some() {
            return Err("Закройте открытое окно истории перед переходом к этому разбору.".into());
        }
        unsafe { SetForegroundWindow(existing) };
        return Ok(());
    }
    if !available(app) || unsafe { IsWindowEnabled(owner) == 0 } {
        return Err(
            "Остановите исполнение и закройте другое окно перед просмотром истории.".into(),
        );
    }
    let class = wide("Pianino.Neon.Practice.History");
    let module = unsafe { GetModuleHandleW(null()) };
    if !REGISTERED.get() {
        let info = Class {
            size: size_of::<Class>() as u32,
            style: 3,
            proc,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: unsafe { LoadCursorW(0, 32512) },
            background: 0,
            menu: null(),
            name: class.as_ptr(),
            small: 0,
        };
        if unsafe { RegisterClassExW(&info) } == 0 {
            return Err("Не удалось создать окно истории.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            ui::EX,
            class.as_ptr(),
            wide("Pianino Studio · История и прогресс").as_ptr(),
            ui::STYLE,
            i32::MIN,
            i32::MIN,
            ui::WIDTH,
            ui::HEIGHT,
            owner,
            0,
            module,
            0,
        )
    };
    if hwnd == 0 {
        return Err("Не удалось открыть историю.".into());
    }
    let root = location(app.ci);
    let section = if requested.is_some() {
        catalog::Section::Reviews
    } else {
        catalog::Section::Attempts
    };
    PANEL.with(|slot| {
        slot.replace(Some(Panel {
            hwnd,
            owner,
            ci: app.ci,
            root,
            input: Input::capture(app),
            section,
            data: None,
            selected: 0,
            first: 0,
            event_first: 0,
            opened: None,
            requested,
            revision: 1,
            pending: None,
            job: None,
            error: None,
            followup: None,
            font: 0,
            dpi: 96,
        }))
    });
    WINDOW.set(hwnd);
    for control in ui::controls() {
        if unsafe {
            CreateWindowExW(
                0,
                wide(control.class).as_ptr(),
                wide(control.text).as_ptr(),
                0x50000000 | control.style,
                0,
                0,
                0,
                0,
                hwnd,
                control.id,
                module,
                0,
            )
        } == 0
        {
            unsafe { DestroyWindow(hwnd) };
            reap(hwnd);
            return Err("Не удалось создать элементы истории.".into());
        }
    }
    theme::refresh(hwnd);
    ui::layout(hwnd, owner);
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(panel) = slot.as_mut()
        {
            panel.refresh_data();
        }
    });
    if !modal_owner::claim(owner, hwnd) {
        unsafe { DestroyWindow(hwnd) };
        reap(hwnd);
        return Err("Другое окно уже использует студию.".into());
    }
    unsafe {
        EnableWindow(owner, 0);
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(
            hwnd,
            if section == catalog::Section::Reviews {
                REVIEWS
            } else {
                ATTEMPTS
            },
        ));
    }
    Ok(())
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
    let hwnd = WINDOW.get();
    if hwnd == 0 || unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && matches!(message.wp, 13 | 27) {
        if message.lp & (1 << 30) == 0 {
            let focus = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
            let id = if message.wp == 27 {
                Some(CLOSE)
            } else if matches!(
                focus,
                ATTEMPTS
                    | REVIEWS
                    | RECORDS
                    | PREVIOUS
                    | NEXT
                    | EVENT_PREVIOUS
                    | EVENT_NEXT
                    | REFRESH
                    | LEARNING
                    | CLOSE
            ) {
                Some(focus)
            } else {
                None
            };
            if let Some(id) = id {
                unsafe { SendMessageW(child(hwnd, id), 0xf5, 0, 0) };
            }
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}

pub(super) fn drain() {
    let hwnd = WINDOW.get();
    if hwnd != 0 {
        reap(hwnd);
        if modal_owner::open_for(hwnd) {
            PANEL.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut()
                    && let Some(panel) = slot.as_mut()
                {
                    panel.poll();
                }
            });
        }
    }
    if !modal_owner::close_guard() {
        return;
    }
    APP.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            // Preserve the selected receipt and original source while a
            // synchronous native callback still borrows the Studio owner.
            return;
        };
        let pending = PENDING.with(|slot| slot.borrow_mut().take());
        let Some(pending) = pending else { return };
        if unsafe { IsWindow(pending.owner) == 0 } {
            return;
        }
        let Some(app) = slot.as_mut() else {
            return;
        };
        if !pending.input.matches(app) || location(app.ci).as_ref() != Some(&pending.root) {
            app.hud_error = Some(
                "Композиция или профиль изменились. Откройте историю и выберите разбор заново."
                    .into(),
            );
            invalidate(pending.owner);
            return;
        }
        let Some(selected) = pending
            .rows
            .iter()
            .position(|row| row.receipt == pending.receipt)
        else {
            return;
        };
        // Explicit navigation prepares the established idle Learning owner.
        // The existing review loader rechecks the exact receipt once again;
        // the existing repeat guard checks source/profile before any exercise.
        app.studio.learning = false;
        lesson::open_entry(pending.owner, app, lesson::Entry::Fragment);
        if app.hud_error.is_none()
            && let Some(training) = &mut app.practice
        {
            training.reviews.rows = pending.rows;
            training.reviews.selected = selected;
            training.reviews.view = reviews::View::List;
            training.reviews.action(reviews::OPEN);
        }
        refresh(pending.owner, app);
        sync_layer(pending.owner, app);
        invalidate(pending.owner);
    });
}

pub(super) fn close_all() {
    let hwnd = WINDOW.get();
    CANCELLED.set(hwnd);
    PENDING.with(|slot| slot.borrow_mut().take());
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(panel) = slot.as_mut()
        {
            panel.followup = None;
            if let Some(job) = &panel.job {
                job.cancel();
            }
        }
    });
    if hwnd != 0 {
        unsafe { DestroyWindow(hwnd) };
        reap(hwnd);
    }
}
