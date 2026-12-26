//! Explicit local diagnostics: review, confirmed export, independent readback.
//! The companion owns all filesystem access; UI output is a typed receipt.
use super::playback_settings::theme;
use super::*;
use crate::diagnostics::{Finding, Routes, Status, private_comment};
use pianino_neon::diagnostic_report::{self as report, Plan, Review, Selection};
use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const PROFILE: usize = 101;
const PICK_PROFILE: usize = 102;
const RECOGNITION_ON: usize = 103;
const RECOGNITION: usize = 104;
const PICK_RECOGNITION: usize = 105;
const ATTEMPT_ON: usize = 106;
const ATTEMPT: usize = 107;
const PICK_ATTEMPT: usize = 108;
const OUTPUT: usize = 109;
const PICK_OUTPUT: usize = 110;
const PREVIEW: usize = 111;
const EXPORT: usize = 112;
const CANCEL: usize = 113;
const CLOSE: usize = 114;
const CONTENTS: usize = 115;
const STATUS: usize = 116;
const MARK: usize = 117;
const MANUAL_START: usize = 118;
const MANUAL_STOP: usize = 119;
const ROUTES: usize = 120;
const COMMENT: usize = 121;
const PASS: usize = 122;
const BLOCKED: usize = 123;
const UNVERIFIED: usize = 124;
const MANUAL_STATUS: usize = 203;
const ROUTE_LABEL: usize = 204;
const COMMENT_LABEL: usize = 205;
const CI_METRIC: u32 = 0x8185;
// Deferred close runs only after the originating Win32 control callback
// has unwound. A serial prevents a stale message targeting a reused HWND.
const DESTROY_LATER: u32 = 0x80f2;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const WIDTH: i32 = 760;
const HEIGHT: i32 = 560;
const PALETTE: theme::Style = theme::Style {
    primary: &[PREVIEW, EXPORT],
    text: &[
        201,
        202,
        MANUAL_STATUS,
        ROUTE_LABEL,
        COMMENT_LABEL,
        RECOGNITION_ON,
        ATTEMPT_ON,
        CONTENTS,
    ],
    status: STATUS,
    source: STATUS,
};
const CHANGED: &str = "Выбор изменился. Просмотрите состав отчёта заново.";
const CANCELLED: &str = "Операция отменена. Готовность отчёта не подтверждена. Если новая папка уже создана, она сохранена для проверки.";
const REFUSED: &str = "Отчёт не подтверждён: выбранные данные недоступны, повреждены или изменились. Повторите просмотр. Исходники сохранены.";

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn EnableWindow(hwnd: Handle, enabled: i32) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsDialogMessageW(hwnd: Handle, msg: *mut Msg) -> i32;
    fn GetWindowTextLengthW(hwnd: Handle) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, length: i32) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateFontW(
        h: i32,
        w: i32,
        escape: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn GetStockObject(kind: i32) -> Handle;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Preview,
    Export,
    Check,
}

struct Pending {
    action: Action,
    selection: Selection,
    revision: u64,
    work: recognition::Work,
    cancel: recognition::command::Cancel,
}

struct Panel {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
    destroy_queued: bool,
    font: Handle,
    exe: PathBuf,
    ci: bool,
    review: Review,
    pending: Option<Pending>,
    closing: bool,
    stage: isize,
    manual_status: String,
    // A poll observes only durable journal state. Repeated identical
    // ticks must not allocate labels or walk the entire native control set.
    last_manual: Option<Option<Status>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PanelIdentity {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
}

impl PanelIdentity {
    fn alive(self) -> bool {
        IDENTITY.get() == Some(self) && RETIRED.get() != Some(self)
    }
}

impl Panel {
    fn identity(&self) -> PanelIdentity {
        PanelIdentity {
            hwnd: self.hwnd,
            owner: self.owner,
            serial: self.serial,
        }
    }
}

fn journal_controls(status: Option<Status>) -> (bool, bool, bool) {
    (
        status.is_some_and(|s| s.ready && !s.failed),
        status.is_some_and(|s| s.active),
        status.is_some_and(|s| s.pending),
    )
}

impl Drop for Panel {
    fn drop(&mut self) {
        // Forced owner destruction also closes the supervisor's private job
        // and drains its readers. Ordinary Close is asynchronous below.
        if let Some(task) = self.pending.take() {
            task.cancel.request();
            let _ = task.work.join();
        }
        if self.font != 0 {
            unsafe {
                DeleteObject(self.font);
            }
        }
    }
}

thread_local! {
    static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};
    static REGISTERED:Cell<bool>=const{Cell::new(false)};
    static NEXT_SERIAL:Cell<usize>=const{Cell::new(0)};
    // Keep the owner protected through both EnableWindow and focus
    // restoration, which can synchronously dispatch messages.
    static MODAL_OWNER:Cell<Handle>=const{Cell::new(0)};
    static DRAINING:Cell<bool>=const{Cell::new(false)};
    static LAYOUT_ACTIVE:Cell<bool>=const{Cell::new(false)};
    // Native destruction can reenter while a command owns PANEL. Keep the
    // exact generation outside that borrow and retire it on the outer pump.
    static IDENTITY:Cell<Option<PanelIdentity>>=const{Cell::new(None)};
    static RETIRED:Cell<Option<PanelIdentity>>=const{Cell::new(None)};
}

struct DrainGuard;

impl DrainGuard {
    fn enter() -> Option<Self> {
        if DRAINING.replace(true) {
            None
        } else {
            Some(Self)
        }
    }
}

impl Drop for DrainGuard {
    fn drop(&mut self) {
        DRAINING.set(false);
    }
}

/// Reap only a native window whose exact generation has been destroyed.
/// Cancel/join and owner restoration happen after the control callback and
/// Panel borrow end, including forced destruction during a native update.
pub(super) fn drain() {
    // WM_SETFONT and native layout callbacks can reenter before every child
    // has released the previous font. Keep both font owners until layout
    // has returned, even if the native window was destroyed in a callback.
    if LAYOUT_ACTIVE.get() {
        return;
    }
    let Some(retired) = RETIRED.get() else {
        return;
    };
    let Some(_guard) = DrainGuard::enter() else {
        return;
    };
    let taken = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        Some(if slot.as_ref().is_some_and(|p| p.identity() == retired) {
            slot.take()
        } else {
            None
        })
    });
    let Some(panel) = taken else {
        // Still inside a synchronous callback. The outer pump will retry.
        return;
    };
    if RETIRED.get() == Some(retired) {
        RETIRED.set(None);
    }
    if IDENTITY.get() == Some(retired) {
        IDENTITY.set(None);
    }
    let owned = panel.is_some();
    drop(panel);
    if owned && MODAL_OWNER.get() == retired.owner {
        // Forced destruction never activates a dying owner. Keep the modal
        // guard through EnableWindow's synchronous reentrant notifications.
        unsafe {
            if IsWindow(retired.owner) != 0 {
                EnableWindow(retired.owner, 1);
            }
        }
        MODAL_OWNER.set(0);
    }
}

struct LayoutGuard;

impl LayoutGuard {
    fn enter() -> Option<Self> {
        if LAYOUT_ACTIVE.replace(true) {
            None
        } else {
            Some(Self)
        }
    }
}

impl Drop for LayoutGuard {
    fn drop(&mut self) {
        LAYOUT_ACTIVE.set(false);
    }
}

fn child(hwnd: Handle, id: usize) -> Handle {
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, text: &str) {
    unsafe {
        SetWindowTextW(child(hwnd, id), wide(text).as_ptr());
    }
}
fn checked(hwnd: Handle, id: usize) -> bool {
    unsafe { SendMessageW(child(hwnd, id), 0xf0, 0, 0) == 1 }
}
fn edit_text(hwnd: Handle, id: usize, limit: i32) -> Result<String, String> {
    let window = child(hwnd, id);
    let n = unsafe { GetWindowTextLengthW(window) };
    if !(0..=limit).contains(&n) {
        return Err("Слишком длинный текст.".into());
    }
    let mut text = vec![0u16; n as usize + 1];
    if unsafe { GetWindowTextW(window, text.as_mut_ptr(), n + 1) } != n {
        return Err("Текст изменился во время чтения.".into());
    }
    String::from_utf16(&text[..n as usize]).map_err(|_| "Некорректный текст.".into())
}
fn path(hwnd: Handle, id: usize) -> Result<PathBuf, String> {
    let window = child(hwnd, id);
    let n = unsafe { GetWindowTextLengthW(window) };
    if !(1..=32768).contains(&n) {
        return Err("Выберите полный локальный путь.".into());
    }
    let mut text = vec![0u16; n as usize + 1];
    if unsafe { GetWindowTextW(window, text.as_mut_ptr(), n + 1) } != n {
        return Err("Путь изменился во время чтения.".into());
    }
    let value = PathBuf::from(OsString::from_wide(&text[..n as usize]));
    if !value.is_absolute()
        || value
            .to_str()
            .is_none_or(|v| v.chars().any(char::is_control))
    {
        return Err("Укажите полный локальный путь.".into());
    }
    Ok(value)
}

impl Panel {
    fn selection(&self) -> Result<Selection, String> {
        Ok(Selection {
            profile: path(self.hwnd, PROFILE)?,
            attempt: checked(self.hwnd, ATTEMPT_ON)
                .then(|| path(self.hwnd, ATTEMPT))
                .transpose()?,
            recognition: checked(self.hwnd, RECOGNITION_ON)
                .then(|| path(self.hwnd, RECOGNITION))
                .transpose()?,
            output: path(self.hwnd, OUTPUT)?,
        })
    }

    fn update(&self) {
        self.update_with(super::manual_diagnostics_status());
    }

    fn update_with(&self, journal: Option<Status>) {
        let idle = self.pending.is_none() && !self.closing;
        let (ready, active, waiting) = journal_controls(journal);
        let recognition = idle && checked(self.hwnd, RECOGNITION_ON);
        let attempt = idle && checked(self.hwnd, ATTEMPT_ON);
        for (id, enabled) in [
            (PROFILE, idle),
            (PICK_PROFILE, idle),
            (RECOGNITION_ON, idle),
            (RECOGNITION, recognition),
            (PICK_RECOGNITION, recognition),
            (ATTEMPT_ON, idle),
            (ATTEMPT, attempt),
            (PICK_ATTEMPT, attempt),
            (OUTPUT, idle),
            (PICK_OUTPUT, idle),
            (PREVIEW, idle),
            (ROUTES, idle && !active),
            (COMMENT, idle && ready && active),
            (MARK, idle && ready),
            (PASS, idle && ready && active),
            (BLOCKED, idle && ready && active),
            (UNVERIFIED, idle && ready && active),
            (MANUAL_START, idle && ready && !active && !waiting),
            (MANUAL_STOP, idle && ready && active),
            (EXPORT, idle && self.review.available()),
            (CANCEL, self.pending.is_some() && !self.closing),
            (CLOSE, !self.destroy_queued),
        ] {
            let window = child(self.hwnd, id);
            unsafe {
                if (IsWindowEnabled(window) != 0) != enabled {
                    EnableWindow(window, i32::from(enabled));
                }
            }
        }
    }

    fn invalidate(&mut self) {
        self.review.invalidate();
        put(self.hwnd, CONTENTS, CHANGED);
        if let Some(task) = &self.pending {
            task.cancel.request();
            self.stage = 7;
        } else {
            self.stage = 0;
        }
        put(self.hwnd, STATUS, CHANGED);
        self.update();
    }

    fn spawn(
        &mut self,
        action: Action,
        selection: Selection,
        args: Vec<OsString>,
    ) -> Result<(), String> {
        let (work, cancel) =
            recognition::command::spawn(self.exe.clone(), args, Duration::from_secs(60))?;
        self.pending = Some(Pending {
            action,
            selection,
            revision: self.review.revision(),
            work,
            cancel,
        });
        self.stage = match action {
            Action::Preview => 1,
            Action::Export => 3,
            Action::Check => 4,
        };
        put(
            self.hwnd,
            STATUS,
            match action {
                Action::Preview => "Читаю только разрешённые сведения выбранных источников…",
                Action::Export => "Повторно проверяю выбор и сохраняю отчёт в новую папку…",
                Action::Check => "Независимо проверяю состав и целостность сохранённого архива…",
            },
        );
        self.update();
        Ok(())
    }

    fn begin(&mut self, action: Action) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("Дождитесь завершения текущей операции.".into());
        }
        let selected = self.selection()?;
        let args = match action {
            Action::Preview => {
                self.review.invalidate();
                put(self.hwnd, CONTENTS, "Просмотр ещё не подтверждён.");
                selected.plan_args()
            }
            Action::Export => {
                let plan = self.review.take(&selected).map_err(str::to_owned)?;
                selected.export_args(&plan)
            }
            Action::Check => unreachable!(),
        };
        self.spawn(action, selected, args)
    }

    fn cancel(&mut self) {
        self.review.invalidate();
        if let Some(task) = &self.pending {
            task.cancel.request();
            self.stage = 7;
            put(
                self.hwnd,
                STATUS,
                "Останавливаю операцию и ожидаю завершения локального процесса…",
            );
        }
        self.update();
    }

    fn refresh_manual_status(&mut self) {
        let status = super::manual_diagnostics_status();
        let previous = self.last_manual.replace(status);
        if previous == Some(status) {
            return;
        }
        let label = status.map_or_else(|| "Журнал недоступен".into(), |status| status.label());
        if label != self.manual_status {
            put(self.hwnd, MANUAL_STATUS, &label);
            self.manual_status = label;
        }
        if let Some(status) = status.filter(|s| s.active) {
            let expected = status.routes.label();
            if edit_text(self.hwnd, ROUTES, 256).as_deref() != Ok(expected.as_str()) {
                put(self.hwnd, ROUTES, &expected);
            }
        }
        // Elapsed seconds, bytes and resource warnings can change the
        // label without changing any available action. Explicit commands
        // and worker completion still call update() independently.
        if previous.is_none_or(|old| journal_controls(old) != journal_controls(status)) {
            self.update_with(status);
        }
    }

    fn poll(&mut self) -> bool {
        self.refresh_manual_status();
        if self.pending.is_none() {
            return self.closing && !self.destroy_queued;
        }
        if !self.pending.as_ref().is_some_and(|p| p.work.is_finished()) {
            return false;
        }
        let task = self.pending.take().unwrap();
        let cancelled =
            task.cancel.requested() || task.revision != self.review.revision() || self.closing;
        let response = task
            .work
            .join()
            .map_err(|_| REFUSED)
            .and_then(|r| r.map_err(|_| REFUSED));
        let result = (|| {
            if cancelled {
                return Err(CANCELLED.to_owned());
            }
            if self.selection().as_ref() != Ok(&task.selection) {
                return Err(CHANGED.to_owned());
            }
            let response = response.map_err(str::to_owned)?;
            match task.action {
                Action::Preview => {
                    let plan = Plan::parse(&response, &task.selection.sections())
                        .map_err(str::to_owned)?;
                    let preview = plan.preview();
                    if !self.review.accept(task.revision, task.selection, plan) {
                        return Err(CHANGED.into());
                    }
                    put(self.hwnd, CONTENTS, &preview);
                    put(
                        self.hwnd,
                        STATUS,
                        "Состав просмотрен. Нажмите «Сохранить отчёт», чтобы создать новый локальный архив.",
                    );
                    self.stage = 2;
                }
                Action::Export => {
                    let receipt = report::export_receipt(&response).map_err(str::to_owned)?;
                    let args = vec![
                        "--check-diagnostics".into(),
                        task.selection.output.clone().into_os_string(),
                        receipt.into(),
                    ];
                    self.spawn(Action::Check, task.selection, args)?;
                }
                Action::Check => {
                    if !report::checked(&response) {
                        return Err(REFUSED.into());
                    }
                    self.stage = 5;
                    put(
                        self.hwnd,
                        STATUS,
                        "Отчёт сохранён и независимо проверен в указанной новой папке: diagnostics.zip. Отправки не было.",
                    );
                }
            }
            Ok::<(), String>(())
        })();
        if let Err(error) = result {
            self.review.invalidate();
            self.stage = if cancelled { 8 } else { 6 };
            put(self.hwnd, STATUS, &error);
        }
        self.update();
        self.closing && self.pending.is_none()
    }

    fn command(&mut self, id: usize, notification: usize) -> bool {
        // Even a programmatic change to a disabled edit revokes in-flight
        // work. The worker's own source binding remains a separate check.
        if notification == 0x300 && matches!(id, PROFILE | RECOGNITION | ATTEMPT | OUTPUT) {
            self.invalidate();
            return false;
        }
        if notification != 0 {
            return false;
        }
        if id == CLOSE {
            self.closing = true;
            if self.pending.is_some() {
                self.cancel();
                return false;
            }
            self.update();
            return !self.destroy_queued;
        }
        if self.closing {
            return false;
        }
        if id == CANCEL {
            self.cancel();
            return false;
        }
        if self.pending.is_some() || unsafe { IsWindowEnabled(child(self.hwnd, id)) } == 0 {
            return false;
        }
        let result = match id {
            RECOGNITION_ON | ATTEMPT_ON => {
                self.invalidate();
                Ok(())
            }
            PICK_PROFILE | PICK_RECOGNITION | PICK_ATTEMPT | PICK_OUTPUT => {
                document::pick_folder(self.hwnd, false).and_then(|mut folders| {
                    if let Some(mut folder) = folders.pop() {
                        let target = match id {
                            PICK_PROFILE => PROFILE,
                            PICK_RECOGNITION => RECOGNITION,
                            PICK_ATTEMPT => ATTEMPT,
                            _ => OUTPUT,
                        };
                        if target == OUTPUT {
                            // Suggest a separate name without enumerating or
                            // probing filesystem paths on the UI thread.
                            // Only the companion authorizes create-new.
                            let stamp = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map_err(|_| "Введите полный путь новой папки отчёта.")?
                                .as_millis();
                            folder = folder.join(format!("Pianino-diagnostics-{stamp}"));
                        }
                        put(self.hwnd, target, &folder.to_string_lossy());
                        self.invalidate();
                    }
                    Ok(())
                })
            }
            MANUAL_START | MANUAL_STOP => {
                let start = id == MANUAL_START;
                let routes = if start {
                    edit_text(self.hwnd, ROUTES, 256)
                        .and_then(|text| Routes::parse(&text).map_err(str::to_owned))
                } else {
                    Ok(Routes::default())
                };
                let routes = match routes {
                    Ok(routes) => routes,
                    Err(error) => {
                        self.stage = 6;
                        put(self.hwnd, STATUS, &error);
                        self.update();
                        return false;
                    }
                };
                if super::manual_diagnostics_boundary(self.owner, start, routes) {
                    self.invalidate();
                    put(
                        self.hwnd,
                        STATUS,
                        if start {
                            "Начало ручной проверки поставлено в очередь записи."
                        } else {
                            "Конец ручной проверки поставлен в очередь. Проверьте обе отметки в отчёте."
                        },
                    );
                    Ok(())
                } else {
                    Err(
                        "Граница не записана: проверьте состояние сеанса и доступность журнала."
                            .into(),
                    )
                }
            }
            MARK | PASS | BLOCKED | UNVERIFIED => {
                let finding = match id {
                    PASS => Finding::Passed,
                    BLOCKED => Finding::Blocked,
                    UNVERIFIED => Finding::Unverified,
                    _ => Finding::Failure,
                };
                let comment = if super::manual_diagnostics_status().is_some_and(|s| s.active) {
                    edit_text(self.hwnd, COMMENT, 512)
                        .and_then(|text| private_comment(&text).map_err(str::to_owned))
                } else {
                    Ok(None)
                };
                match comment {
                    Err(error) => Err(error),
                    Ok(comment)
                        if super::mark_diagnostics(self.owner, finding, comment.clone()) =>
                    {
                        put(self.hwnd, COMMENT, "");
                        self.invalidate();
                        put(
                            self.hwnd,
                            STATUS,
                            "Результат пользователя поставлен в очередь. Комментарий остаётся локально, в ZIP попадает только тип отметки.",
                        );
                        Ok(())
                    }
                    Ok(_) => Err(
                        "Не удалось поставить отметку: журнал недоступен или очередь занята."
                            .into(),
                    ),
                }
            }
            PREVIEW => self.begin(Action::Preview),
            EXPORT => self.begin(Action::Export),
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.stage = 6;
            put(self.hwnd, STATUS, &error);
            self.update();
        }
        false
    }
}

struct Control {
    id: usize,
    class: &'static str,
    text: &'static str,
    style: u32,
    rect: [i32; 4],
}
fn controls() -> [Control; 29] {
    let label = |id, text, y| Control {
        id,
        class: "STATIC",
        text,
        style: 0,
        rect: [18, y, 724, 20],
    };
    let edit = |id, y| Control {
        id,
        class: "EDIT",
        text: "",
        style: 0x00810080,
        rect: [18, y, 606, 26],
    };
    let button = |id, text, x, y, w, h| Control {
        id,
        class: "BUTTON",
        text,
        style: 0x1000b,
        rect: [x, y, w, h],
    };
    let check = |id, text, y| Control {
        id,
        class: "BUTTON",
        text,
        style: 0x10003,
        rect: [18, y, 724, 26],
    };
    [
        label(
            201,
            "Профиль: версия, очередь, технические журналы, акапелла и объём данных",
            8,
        ),
        edit(PROFILE, 30),
        button(PICK_PROFILE, "Выбрать…", 636, 28, 106, 30),
        check(
            RECOGNITION_ON,
            "Добавить очередь распознавания — выбрать её корневую папку",
            61,
        ),
        edit(RECOGNITION, 89),
        button(PICK_RECOGNITION, "Выбрать…", 636, 87, 106, 30),
        check(
            ATTEMPT_ON,
            "Добавить состояние выбранной попытки переноса",
            120,
        ),
        edit(ATTEMPT, 148),
        button(PICK_ATTEMPT, "Выбрать…", 636, 146, 106, 30),
        label(202, "Новая папка для локального отчёта", 178),
        edit(OUTPUT, 200),
        button(PICK_OUTPUT, "Выбрать…", 636, 198, 106, 30),
        button(PREVIEW, "Просмотреть состав", 18, 232, 166, 30),
        button(EXPORT, "Сохранить отчёт", 194, 232, 164, 30),
        button(CANCEL, "Отмена", 506, 232, 113, 30),
        button(CLOSE, "Закрыть", 629, 232, 113, 30),
        Control {
            id: ROUTE_LABEL,
            class: "STATIC",
            text: "Маршруты ТЗ (T18, T43.05)",
            style: 0,
            rect: [18, 274, 246, 20],
        },
        Control {
            id: ROUTES,
            class: "EDIT",
            text: "",
            style: 0x00810080,
            rect: [274, 269, 468, 26],
        },
        Control {
            id: COMMENT_LABEL,
            class: "STATIC",
            text: "Комментарий · только локально",
            style: 0,
            rect: [18, 304, 246, 20],
        },
        Control {
            id: COMMENT,
            class: "EDIT",
            text: "",
            style: 0x00810080,
            rect: [274, 299, 468, 26],
        },
        button(MANUAL_START, "Начать проверку", 18, 331, 177, 30),
        button(MANUAL_STOP, "Закончить проверку", 205, 331, 195, 30),
        Control {
            id: MANUAL_STATUS,
            class: "STATIC",
            text: "",
            style: 0,
            rect: [410, 329, 332, 36],
        },
        button(MARK, "Здесь сбой", 18, 369, 171, 29),
        button(PASS, "Успешно", 199, 369, 171, 29),
        button(BLOCKED, "Блокер", 380, 369, 171, 29),
        button(UNVERIFIED, "Не проверено", 561, 369, 181, 29),
        Control {
            id: CONTENTS,
            class: "EDIT",
            text: "",
            style: 0x00a10844,
            rect: [18, 405, 724, 99],
        },
        Control {
            id: STATUS,
            class: "STATIC",
            text: "",
            style: 0,
            rect: [18, 511, 724, 44],
        },
    ]
}

fn layout(hwnd: Handle) {
    let Some(_guard) = LayoutGuard::enter() else {
        return;
    };
    // CreateWindow can deliver DPI messages before PANEL has been adopted.
    // Do not allocate a font or walk child handles in that state.
    let identity = PANEL.with(|slot| {
        let slot = slot.try_borrow_mut().ok()?;
        slot.as_ref()
            .filter(|p| p.hwnd == hwnd && p.identity().alive())
            .map(Panel::identity)
    });
    let Some(identity) = identity else {
        return;
    };
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let scale = |n: i32| ((i64::from(n) * i64::from(dpi) + 48) / 96) as i32;
    let mut rect = Rect {
        l: 0,
        t: 0,
        r: scale(WIDTH),
        b: scale(HEIGHT),
    };
    unsafe {
        AdjustWindowRectExForDpi(&mut rect, STYLE, 0, EX, dpi);
        SetWindowPos(hwnd, 0, 0, 0, rect.r - rect.l, rect.b - rect.t, 0x16);
    }
    if !identity.alive() {
        return;
    }
    let font = unsafe {
        CreateFontW(
            -scale(15),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        )
    };
    // Adopt the font BEFORE giving any live child its handle. A shared
    // Panel borrow used to let layout run, refuse the later mutable borrow,
    // then delete the very font just assigned to all native controls.
    let adopted = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        slot.as_mut()
            .filter(|p| p.identity() == identity && identity.alive())
            .map(|p| std::mem::replace(&mut p.font, font))
    });
    let Some(previous) = adopted else {
        if font != 0 {
            unsafe { DeleteObject(font) };
        }
        return;
    };
    for control in controls() {
        if !identity.alive() {
            break;
        }
        let [x, y, w, h] = control.rect;
        unsafe {
            MoveWindow(
                child(hwnd, control.id),
                scale(x),
                scale(y),
                scale(w),
                scale(h),
                1,
            );
        }
        if !identity.alive() {
            break;
        }
        unsafe {
            SendMessageW(
                child(hwnd, control.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
        }
    }
    // Every surviving child now uses the adopted font. If destruction
    // interrupted the loop, those child HWNDs have already been destroyed;
    // the retired Panel still owns the new font until the outer drain.
    if previous != 0 {
        unsafe {
            DeleteObject(previous);
        }
    }
}

fn queue_destroy(hwnd: Handle) {
    PANEL.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return;
        };
        let Some(p) = slot
            .as_mut()
            .filter(|p| p.hwnd == hwnd && p.closing && p.pending.is_none() && !p.destroy_queued)
        else {
            return;
        };
        // PostMessage is asynchronous. No destruction, focus changes or
        // nested owner close occurs while a native BUTTON is dispatching.
        p.destroy_queued = unsafe { PostMessageW(hwnd, DESTROY_LATER, p.serial, 0) } != 0;
        if !p.destroy_queued {
            put(hwnd, STATUS, "Не удалось закрыть окно. Повторите закрытие.");
        }
        p.update();
    });
}

fn matches_close(p: &Panel, hwnd: Handle, serial: usize) -> bool {
    p.hwnd == hwnd && p.serial == serial && p.closing && p.destroy_queued && p.pending.is_none()
}

fn destroy_queued(hwnd: Handle, serial: usize) {
    let owner = PANEL.with(|slot| {
        let slot = slot.try_borrow().ok()?;
        slot.as_ref()
            .filter(|p| matches_close(p, hwnd, serial))
            .map(|p| p.owner)
    });
    let Some(owner) = owner else {
        return;
    };
    if MODAL_OWNER.get() != owner || DRAINING.replace(true) {
        return;
    }
    // Re-enable the exact owner BEFORE destroying the modal, so default
    // Win32 activation cannot select another top-level window. The owner
    // remains logically guarded during these reentrant messages.
    unsafe {
        if IsWindow(owner) != 0 {
            EnableWindow(owner, 1);
        }
        if DestroyWindow(hwnd) != 0 {
            if IsWindow(owner) != 0 {
                SetForegroundWindow(owner);
                SetFocus(owner);
            }
            MODAL_OWNER.set(0);
        } else {
            if IsWindow(owner) != 0 {
                EnableWindow(owner, 0);
            }
            PANEL.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut()
                    && let Some(p) = slot.as_mut().filter(|p| matches_close(p, hwnd, serial))
                {
                    p.destroy_queued = false;
                    put(hwnd, STATUS, "Не удалось закрыть окно. Повторите закрытие.");
                    p.update();
                }
            });
        }
    }
    DRAINING.set(false);
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        CI_METRIC => PANEL.with(|s| {
            s.try_borrow()
                .ok()
                .and_then(|s| {
                    s.as_ref()
                        .filter(|p| p.ci && p.hwnd == hwnd)
                        .map(|p| match wp {
                            1 => p.stage,
                            2 => isize::from(p.pending.is_some()),
                            3 => isize::from(p.review.available()),
                            4 => isize::from(p.closing),
                            _ => -1,
                        })
                })
                .unwrap_or(-1)
        }),
        DESTROY_LATER => {
            if lp == 0 {
                destroy_queued(hwnd, wp);
            }
            0
        }
        0x111 | 0x113 | 0x10 => {
            if msg == 0x111 && (lp == 0 || child(hwnd, wp & 0xffff) != lp as Handle)
                || msg == 0x113 && wp != 1
            {
                return 0;
            }
            let close = PANEL.with(|s| {
                let Ok(mut s) = s.try_borrow_mut() else {
                    return false;
                };
                let Some(p) = s.as_mut().filter(|p| p.hwnd == hwnd) else {
                    return false;
                };
                if msg == 0x113 {
                    p.poll()
                } else {
                    p.command(
                        if msg == 0x10 { CLOSE } else { wp & 0xffff },
                        if msg == 0x10 { 0 } else { wp >> 16 },
                    )
                }
            });
            if close {
                queue_destroy(hwnd);
            }
            0
        }
        2 => {
            // Stop polling before any reentrant accessibility notification.
            unsafe {
                KillTimer(hwnd, 1);
            }
            // Release only the event map of this destroyed native dialog.
            // The system owns its standard child providers.
            accessibility::release_window_map(hwnd);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x82 => {
            unsafe {
                KillTimer(hwnd, 1);
            }
            if let Some(identity) = IDENTITY.get().filter(|p| p.hwnd == hwnd) {
                RETIRED.set(Some(identity));
                // The original window is gone. Wake its owner, never a
                // potentially reused child HWND, to reach the outer drain.
                unsafe {
                    PostMessageW(identity.owner, modal_owner::WAKE, 0, 0);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            layout(hwnd);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(owner: Handle, ci: bool) -> Result<(), String> {
    if DRAINING.get() || RETIRED.get().is_some() {
        return Err("Дождитесь закрытия диагностики.".into());
    }
    if let Some(hwnd) = PANEL.with(|s| s.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe {
            SetForegroundWindow(hwnd);
        }
        return Ok(());
    }
    if unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 } {
        return Err("Сначала закройте другое окно настроек.".into());
    }
    let serial = NEXT_SERIAL.with(|next| {
        let value = next
            .get()
            .checked_add(1)
            .ok_or("Исчерпан идентификатор окна.")?;
        next.set(value);
        Ok::<_, &str>(value)
    })?;
    let exe = recognition::companion()?;
    let name = wide("Pianino.Neon.Diagnostics");
    let module = unsafe { GetModuleHandleW(null()) };
    if !REGISTERED.get() {
        let class = Class {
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
            name: name.as_ptr(),
            small: 0,
        };
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err("Не удалось создать окно диагностики.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            name.as_ptr(),
            wide("Pianino Studio · Диагностика и отчёт").as_ptr(),
            STYLE,
            i32::MIN,
            i32::MIN,
            WIDTH,
            HEIGHT,
            owner,
            0,
            module,
            0,
        )
    };
    if hwnd == 0 {
        return Err("Не удалось открыть окно диагностики.".into());
    }
    PANEL.with(|s| {
        let panel = Panel {
            hwnd,
            owner,
            serial,
            destroy_queued: false,
            font: 0,
            exe,
            ci,
            review: Review::default(),
            pending: None,
            closing: false,
            stage: 0,
            manual_status: String::new(),
            last_manual: None,
        };
        IDENTITY.set(Some(panel.identity()));
        s.replace(Some(panel))
    });
    for control in controls() {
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
            unsafe {
                DestroyWindow(hwnd);
            }
            return Err("Не удалось создать элементы окна диагностики.".into());
        }
        if control.class == "EDIT" {
            unsafe {
                SendMessageW(
                    child(hwnd, control.id),
                    0xc5,
                    match control.id {
                        CONTENTS => 8192,
                        ROUTES => 256,
                        COMMENT => 512,
                        _ => 32768,
                    },
                    0,
                );
            }
        }
    }
    if let Some(profile) = sc::location().and_then(|p| p.parent().map(Path::to_owned)) {
        put(hwnd, PROFILE, &profile.to_string_lossy());
    }
    layout(hwnd);
    theme::refresh(hwnd);
    put(
        hwnd,
        CONTENTS,
        "Выберите профиль и новую папку отчёта. Дополнительные источники включаются только флажками выше.\r\nПросмотр не записывает файлы и не отправляет данные.",
    );
    put(
        hwnd,
        STATUS,
        "Очередь распознавания и попытка переноса не выбираются автоматически.",
    );
    PANEL.with(|s| {
        let mut slot = s.borrow_mut();
        let panel = slot.as_mut().unwrap();
        panel.update();
        panel.refresh_manual_status();
    });
    unsafe {
        if SetTimer(hwnd, 1, 80, 0) == 0 {
            DestroyWindow(hwnd);
            return Err("Не удалось запустить таймер диагностики.".into());
        }
        MODAL_OWNER.set(owner);
        EnableWindow(owner, 0);
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, PROFILE));
    }
    Ok(())
}

pub(super) fn busy() -> bool {
    PANEL.with(|s| {
        s.try_borrow()
            .map_or(true, |s| s.as_ref().is_some_and(|p| p.pending.is_some()))
    })
}
pub(super) fn close_guard() -> bool {
    // The disabled owner cannot be an independent exit command. Finish
    // or explicitly cancel/close the diagnostic dialog first. In
    // particular, a late or reentrant WM_CLOSE must not close Studio.
    MODAL_OWNER.get() == 0
        && !DRAINING.get()
        && PANEL.with(|s| s.try_borrow().is_ok_and(|s| s.is_none()))
}
pub(super) fn close_all() {
    // Called after the main pump unwinds. Drop owns the final cancel+join,
    // including unexpected owner destruction and GetMessage failure.
    drain();
    if let Some(hwnd) = PANEL.with(|s| s.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe {
            DestroyWindow(hwnd);
        }
    }
    drain();
}
pub(super) fn dialog_message(message: &mut Msg) -> bool {
    let Some(hwnd) = PANEL.with(|s| s.borrow().as_ref().map(|p| p.hwnd)) else {
        return false;
    };
    if unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && message.wp == 27 && message.lp & (1 << 30) == 0 {
        unsafe {
            SendMessageW(hwnd, 0x10, 0, 0);
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}

#[cfg(test)]
#[path = "diagnostic_export/lifetime_tests.rs"]
mod lifetime_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periodic_journal_refresh_distinguishes_labels_from_action_availability() {
        let mut status = Status {
            ready: true,
            failed: false,
            resource_failed: false,
            active: false,
            routes: Routes::default(),
            pending: false,
            seconds: 0,
            bytes: 73,
        };
        let before = journal_controls(Some(status));
        status.seconds = 1;
        status.bytes += 96;
        status.resource_failed = true;
        assert_eq!(journal_controls(Some(status)), before);
        status.pending = true;
        assert_ne!(journal_controls(Some(status)), before);
        status.pending = false;
        status.active = true;
        assert_eq!(journal_controls(Some(status)), (true, true, false));
        status.failed = true;
        assert_eq!(journal_controls(Some(status)), (false, true, false));
        assert_eq!(journal_controls(None), (false, false, false));
    }

    #[test]
    fn layout_guard_rejects_nested_calls_and_releases_after_unwind() {
        let result = std::panic::catch_unwind(|| {
            let _guard = LayoutGuard::enter().unwrap();
            assert!(LayoutGuard::enter().is_none());
            assert!(LayoutGuard::enter().is_none());
            panic!("fixture interrupted layout");
        });
        assert!(result.is_err());
        assert!(LayoutGuard::enter().is_some());
    }

    #[test]
    fn diagnostic_close_guard_refuses_owner_until_modal_teardown_finishes() {
        assert!(close_guard());
        MODAL_OWNER.set(42);
        assert!(!close_guard());
        DRAINING.set(true);
        MODAL_OWNER.set(0);
        assert!(!close_guard());
        DRAINING.set(false);
        assert!(close_guard());
        PANEL.with(|slot| {
            let _borrow = slot.borrow_mut();
            assert!(!close_guard());
        });
    }

    #[test]
    fn retired_generation_cannot_reap_a_replacement_with_the_same_hwnd() {
        let identity = PanelIdentity {
            hwnd: 20,
            owner: 10,
            serial: 2,
        };
        PANEL.with(|slot| {
            slot.replace(Some(Panel {
                hwnd: identity.hwnd,
                owner: identity.owner,
                serial: identity.serial,
                destroy_queued: false,
                font: 0,
                exe: PathBuf::new(),
                ci: true,
                review: Review::default(),
                pending: None,
                closing: false,
                stage: 0,
                manual_status: String::new(),
                last_manual: None,
            }));
        });
        IDENTITY.set(Some(identity));
        RETIRED.set(Some(PanelIdentity {
            serial: 1,
            ..identity
        }));
        MODAL_OWNER.set(identity.owner);
        drain();
        assert_eq!(RETIRED.get(), None);
        assert_eq!(IDENTITY.get(), Some(identity));
        assert_eq!(MODAL_OWNER.get(), identity.owner);
        assert!(!close_guard());
        PANEL.with(|slot| {
            assert_eq!(slot.borrow().as_ref().unwrap().identity(), identity);
            slot.replace(None);
        });
        IDENTITY.set(None);
        MODAL_OWNER.set(0);
        assert!(close_guard());
    }

    #[test]
    fn diagnostics_native_controls_fit_without_overlap() {
        let controls = controls();
        for (i, c) in controls.iter().enumerate() {
            let [x, y, w, h] = c.rect;
            assert!(x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= WIDTH && y + h <= HEIGHT);
            for d in &controls[..i] {
                let [a, b, v, u] = d.rect;
                assert!(
                    x + w <= a || a + v <= x || y + h <= b || b + u <= y,
                    "{} overlaps {}",
                    c.id,
                    d.id
                );
            }
        }
    }
}
