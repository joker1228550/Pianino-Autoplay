//! A read-only proposal over one prepared card and one editor revision.
//! The worker owns detached inputs; the window owner alone commits a draft.
use super::*;
use crate::notes::writing::{CatalogMode, CatalogTarget, CatalogTransfer};
use crate::win::playback_settings::theme;
use pianino_midi::legacy::timing::Rules;
use std::cell::Cell;

const REPLACE: usize = 1301;
const APPEND: usize = 1302;
const TEXT: usize = 1303;
const RULES: usize = 1304;
const APPLY: usize = 1305;
const CANCEL: usize = 1306;
const STATUS: usize = 1307;
const SOURCE: usize = 1308;
const METRIC: u32 = 0x8180;
const TIMER: usize = 1;
const WIDTH: i32 = 720;
const HEIGHT: i32 = 620;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const BUTTON: u32 = TAB | 0xb;
const READONLY: u32 = TAB | 0x800000 | 0x200000 | 0x804 | 0x40;
const STALE: &str =
    "Карточка или редактор изменились. Закройте просмотр и подготовьте перенос заново.";
const PREPARING: &str = "Проверяем сохранённую страницу и готовим два варианта переноса…";
const PALETTE: theme::Style = theme::Style {
    primary: &[APPLY],
    text: &[201, REPLACE, APPEND, TEXT, RULES, SOURCE],
    status: STATUS,
    source: SOURCE,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn GetWindowTextLengthW(hwnd: Handle) -> i32;
    fn EnableWindow(hwnd: Handle, enabled: i32) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetFocus() -> Handle;
    fn GetDlgCtrlID(hwnd: Handle) -> i32;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsDialogMessageW(hwnd: Handle, message: *mut Msg) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, width: i32, height: i32, paint: i32) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn MonitorFromWindow(hwnd: Handle, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetStockObject(kind: i32) -> Handle;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
}
#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

struct Previews {
    replace: Result<CatalogTransfer, String>,
    append: Result<CatalogTransfer, String>,
    speed: bool,
}
struct Work {
    cancel: Arc<AtomicBool>,
    handle: Option<JoinHandle<Result<Previews, String>>>,
}
impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Work {
    fn spawn(source: material::TransferSource, target: CatalogTarget) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let handle = std::thread::Builder::new()
            .name("catalog-text-proposal".into())
            .spawn(move || {
                let prepared = source.data.prepared.as_ref().ok_or(STALE)?;
                let converted = crate::catalog_transfer::virtual_proposal(
                    prepared,
                    &source.data.requested_url,
                    source.data.digest,
                    &flag,
                )?;
                let replace =
                    target.preview(source.data.digest, &converted, CatalogMode::Replace, &flag);
                let append =
                    target.preview(source.data.digest, &converted, CatalogMode::Append, &flag);
                if flag.load(Ordering::Acquire) {
                    return Err("Подготовка переноса отменена.".into());
                }
                Ok(Previews {
                    replace,
                    append,
                    speed: converted.speed_suggestion_applied,
                })
            })
            .map_err(|_| "Не удалось начать проверку переноса.")?;
        Ok(Self {
            cancel,
            handle: Some(handle),
        })
    }
}

struct Panel {
    hwnd: Handle,
    owner: Handle,
    ci: bool,
    source: material::TransferSource,
    mode: CatalogMode,
    work: Option<Work>,
    previews: Option<Previews>,
    notice: String,
    error: bool,
    font: Handle,
    dpi: u32,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.work.take();
        if self.font != 0 {
            unsafe { DeleteObject(self.font) };
        }
    }
}
thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}
fn child(hwnd: Handle, id: usize) -> Handle {
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, value: &str) -> bool {
    unsafe { SetWindowTextW(child(hwnd, id), wide(value).as_ptr()) != 0 }
}
fn edit_text(text: &str) -> Vec<u16> {
    let mut value = Vec::with_capacity(text.len() + 1);
    let mut previous = 0;
    for unit in text.encode_utf16() {
        if unit == 10 && previous != 13 {
            value.push(13);
        }
        value.push(unit);
        previous = unit;
    }
    value.push(0);
    value
}
fn show_text(hwnd: Handle, text: &str) -> bool {
    // Native multiline Edit uses CRLF. This is display-only: the proposal
    // and its one undoable transaction retain the exact source text bytes.
    let value = edit_text(text);
    let edit = child(hwnd, TEXT);
    unsafe {
        SetWindowTextW(edit, value.as_ptr()) != 0
            && GetWindowTextLengthW(edit) as usize == value.len() - 1
    }
}
fn symbol(c: char) -> String {
    if c == ' ' {
        "пробел".into()
    } else {
        format!("«{c}»")
    }
}
fn pause(rules: &Rules, c: char) -> String {
    rules.delays.iter().find(|p| p.character == c).map_or_else(
        || "нет записи".into(),
        |p| {
            format!(
                "{} мс{}",
                p.milliseconds,
                if p.manual { " (ручная)" } else { "" }
            )
        },
    )
}
fn summary(proposal: &CatalogTransfer, speed: bool) -> String {
    let before = proposal.before_rules();
    let after = proposal.rules();
    let keep = proposal.mode() == CatalogMode::Append && proposal.has_previous();
    let reason = if keep {
        "Добавление к существующей партии: текущие шаги и паузы сохраняются."
    } else if !speed {
        "На странице нет рекомендации времени: текущие шаги и паузы сохраняются."
    } else {
        "Рекомендация страницы применяется к шагам и разрешённым автоматическим паузам."
    };
    let mut text = format!(
        "{reason}\r\nОбычный шаг: {} → {} мс. Быстрый: {} → {} мс.\r\n",
        before.normal_ms, after.normal_ms, before.fast_ms, after.fast_ms
    );
    for c in [';', ':', ','] {
        let manual = before.delays.iter().any(|p| p.character == c && p.manual);
        let why = if manual {
            "ручная пауза сохранена"
        } else if keep || !speed {
            "текущее правило сохранено"
        } else {
            "по рекомендации страницы"
        };
        text.push_str(&format!(
            "{}: {} → {} · {why}\r\n",
            symbol(c),
            pause(before, c),
            pause(after, c)
        ));
    }
    let other = before
        .delays
        .iter()
        .filter(|p| !matches!(p.character, ';' | ':' | ','))
        .count();
    text.push_str(&format!(
        "Другие паузы: все {other} сохранены. Удержание {} мс и подстановки ({}) сохраняются.",
        before.hold_ms,
        before.mappings.len()
    ));
    text
}
fn live_source(app: &App, source: &material::TransferSource) -> bool {
    app.catalog.as_ref().is_some_and(|catalog| {
        catalog.transfer_target
            && catalog.queue_draft.is_none()
            && catalog.queue_idle()
            && catalog.material.matches_transfer(source)
    })
}
fn available(app: &App) -> bool {
    source::available(app)
        && app.audition.is_none()
        && !app.player.read().0.busy()
        && app
            .book
            .text
            .as_ref()
            .is_some_and(|editor| !editor.composing && !editor.dragging)
}

impl Panel {
    fn chosen(&self) -> Option<&Result<CatalogTransfer, String>> {
        self.previews.as_ref().map(|p| {
            if self.mode == CatalogMode::Replace {
                &p.replace
            } else {
                &p.append
            }
        })
    }
    fn proposal(&self) -> Option<&CatalogTransfer> {
        self.chosen()?.as_ref().ok()
    }
    fn update(&mut self) {
        unsafe {
            SendMessageW(
                child(self.hwnd, REPLACE),
                0xf1,
                usize::from(self.mode == CatalogMode::Replace),
                0,
            );
            SendMessageW(
                child(self.hwnd, APPEND),
                0xf1,
                usize::from(self.mode == CatalogMode::Append),
                0,
            );
        }
        let shown = if let Some(proposal) = self.proposal() {
            show_text(self.hwnd, proposal.text())
                && put(
                    self.hwnd,
                    RULES,
                    &summary(proposal, self.previews.as_ref().unwrap().speed),
                )
        } else {
            put(self.hwnd, TEXT, "");
            put(
                self.hwnd,
                RULES,
                self.chosen().and_then(|p| p.as_ref().err()).map_or_else(
                    || {
                        if self.work.is_some() {
                            PREPARING
                        } else {
                            self.notice.as_str()
                        }
                    },
                    String::as_str,
                ),
            );
            false
        };
        if self.proposal().is_some() && !shown {
            self.notice =
                "Не удалось показать полный текст. Закройте просмотр и повторите перенос.".into();
            self.error = true;
        }
        unsafe {
            EnableWindow(
                child(self.hwnd, APPLY),
                i32::from(shown && self.work.is_none()),
            )
        };
        put(self.hwnd, STATUS, &self.notice);
        invalidate(self.hwnd);
    }
    fn select(&mut self, mode: CatalogMode) {
        self.mode = mode;
        if self.work.is_some() {
            self.notice = PREPARING.into();
            self.error = false;
        } else if let Some(chosen) = self.chosen() {
            let error = chosen.as_ref().err().cloned();
            self.error = error.is_some();
            self.notice = error.unwrap_or_else(|| {
                "Просмотрите результат. «Перенести в черновик» добавит одну правку в историю текста.".into()
            });
        }
        self.update();
    }
    fn tick(&mut self) {
        if !self
            .work
            .as_ref()
            .is_some_and(|work| work.handle.as_ref().is_some_and(JoinHandle::is_finished))
        {
            return;
        }
        let mut work = self.work.take().unwrap();
        let result = work
            .handle
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err("Проверка переноса прервалась.".into()));
        unsafe { KillTimer(self.hwnd, TIMER) };
        match result {
            Ok(previews) => {
                self.previews = Some(previews);
                self.select(self.mode);
            }
            Err(error) => {
                self.notice = error;
                self.error = true;
                self.update();
            }
        }
    }
    fn apply(&mut self) -> Result<(), String> {
        if unsafe { IsWindow(self.owner) == 0 || IsWindowEnabled(self.owner) == 0 } {
            return Err("Завершите открытое окно перед переносом карточки.".into());
        }
        let proposal = self
            .proposal()
            .ok_or("Дождитесь допустимого результата проверки.")?
            .clone();
        let frame = APP.with(|slot| -> Result<_, String> {
            let mut slot = slot.try_borrow_mut().map_err(|_| STALE)?;
            let app = slot.as_mut().ok_or(STALE)?;
            if !available(app) {
                return Err(
                    "Остановите прослушивание и завершите текущую операцию редактора.".into(),
                );
            }
            app.book
                .can_apply_catalog_transfer(&proposal, self.source.data.digest)?;
            if !live_source(app, &self.source) {
                return Err(STALE.into());
            }
            // No parsing, I/O or message pump separates these final guards
            // from the single, already compiled editor transaction.
            app.book
                .apply_catalog_transfer(proposal, self.source.data.digest)?;
            if let Some(editor) = &mut app.book.text {
                editor.status =
                    "Карточка перенесена в черновик. Сохраните текст; «Применить» изменит партию."
                        .into();
            }
            versions::edited(self.owner, app);
            super::close(self.owner, app);
            refresh(self.owner, app);
            invalidate(self.owner);
            Ok(accessibility::capture_after_mutation(self.owner, app))
        })?;
        accessibility::publish(self.owner, frame);
        Ok(())
    }
    fn metric(&self, key: usize, selector: isize) -> isize {
        let proposal = self.proposal();
        let rules = proposal.map(CatalogTransfer::rules);
        match key {
            1 => 1,
            2 => isize::from(self.work.is_some()),
            3 => isize::from(proposal.is_some()),
            4 => isize::from(self.mode == CatalogMode::Append),
            5 => isize::from(self.error),
            6 => 0,
            7 => rules.map_or(-1, |r| r.normal_ms as isize),
            8 => rules.map_or(-1, |r| r.fast_ms as isize),
            9 => rules.map_or(-1, |r| r.delays.len() as isize),
            10 => rules.map_or(-1, |r| {
                r.delays.iter().filter(|p| p.manual).count() as isize
            }),
            11 => proposal.map_or(-1, |p| p.text().len() as isize),
            12 => self.dpi as isize,
            13 => self.source.generation as isize,
            14 | 15 | 16 | 48..=55 => APP.with(|slot| {
                let Ok(slot) = slot.try_borrow() else {
                    return -1;
                };
                let Some(app) = slot.as_ref() else {
                    return -1;
                };
                match key {
                    14 => app
                        .catalog
                        .as_ref()
                        .map_or(-1, |p| p.material.generation() as isize),
                    15 => isize::from(live_source(app, &self.source)),
                    16 => isize::from(proposal.is_some_and(|p| {
                        app.book
                            .can_apply_catalog_transfer(p, self.source.data.digest)
                            .is_ok()
                    })),
                    _ => app
                        .catalog
                        .as_ref()
                        .and_then(|p| p.material.data.as_ref())
                        .map_or(-1, |d| super::digest_word(d.digest, key - 48)),
                }
            }),
            17 => proposal.map_or(-1, |p| isize::from(p.has_previous())),
            18 => self.previews.as_ref().map_or(-1, |p| isize::from(p.speed)),
            20 | 21 => rules
                .and_then(|r| {
                    u32::try_from(selector)
                        .ok()
                        .and_then(char::from_u32)
                        .and_then(|c| r.delays.iter().find(|p| p.character == c))
                })
                .map_or(-1, |p| {
                    if key == 20 {
                        p.milliseconds as isize
                    } else {
                        isize::from(p.manual)
                    }
                }),
            22 => proposal.map_or(-1, |p| p.before_rules().normal_ms as isize),
            23 => proposal.map_or(-1, |p| p.before_rules().fast_ms as isize),
            24 => proposal.map_or(-1, |p| p.before_rules().delays.len() as isize),
            25 => proposal.map_or(-1, |p| {
                p.before_rules().delays.iter().filter(|p| p.manual).count() as isize
            }),
            40..=47 => super::digest_word(self.source.data.digest, key - 40),
            _ => -1,
        }
    }
}

struct Control {
    id: usize,
    class: &'static str,
    text: &'static str,
    style: u32,
    rect: [i32; 4],
}
fn controls() -> Vec<Control> {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    vec![
        c(
            201,
            "STATIC",
            "Карточка Virtual Piano → старый текст",
            0,
            [20, 12, 680, 24],
        ),
        c(SOURCE, "EDIT", "", READONLY, [20, 44, 680, 48]),
        c(
            REPLACE,
            "BUTTON",
            "Заменить текст",
            TAB | 0x20000 | 9,
            [20, 104, 320, 26],
        ),
        c(
            APPEND,
            "BUTTON",
            "Добавить к тексту",
            TAB | 9,
            [360, 104, 340, 26],
        ),
        c(
            202,
            "STATIC",
            "Текст после переноса · просмотр",
            0,
            [20, 140, 680, 20],
        ),
        c(TEXT, "EDIT", "", READONLY | 0x20000, [20, 164, 680, 124]),
        c(
            203,
            "STATIC",
            "Паузы и шаги после переноса",
            0,
            [20, 300, 680, 20],
        ),
        c(RULES, "EDIT", "", READONLY, [20, 324, 680, 148]),
        c(
            204,
            "STATIC",
            "Одна правка черновика; применение к партии — в редакторе.",
            0,
            [20, 482, 680, 20],
        ),
        c(CANCEL, "BUTTON", "Отмена", BUTTON, [322, 514, 146, 36]),
        c(
            APPLY,
            "BUTTON",
            "Перенести в черновик",
            BUTTON,
            [480, 514, 220, 36],
        ),
        c(STATUS, "STATIC", "", 0, [20, 564, 680, 44]),
    ]
}
fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}
fn layout(hwnd: Handle, owner: Handle) {
    let os_dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let mut frame = Rect::default();
    let mut origin = Rect::default();
    let mut info = MonitorInfo {
        size: size_of::<MonitorInfo>() as u32,
        monitor: Rect::default(),
        work: Rect::default(),
        flags: 0,
    };
    let mut dpi = os_dpi;
    unsafe {
        AdjustWindowRectExForDpi(&mut frame, STYLE, 0, EX, os_dpi);
        GetWindowRect(owner, &mut origin);
        if GetMonitorInfoW(MonitorFromWindow(owner, 2), &mut info) != 0 {
            dpi = dpi
                .min(
                    ((info.work.r - info.work.l - (frame.r - frame.l) - 8).max(1) * 96 / WIDTH)
                        as u32,
                )
                .min(
                    ((info.work.b - info.work.t - (frame.b - frame.t) - 8).max(1) * 96 / HEIGHT)
                        as u32,
                )
                .max(48);
        }
        let width = scaled(WIDTH, dpi) + frame.r - frame.l;
        let height = scaled(HEIGHT, dpi) + frame.b - frame.t;
        SetWindowPos(
            hwnd,
            0,
            (origin.l + (origin.r - origin.l - width) / 2).max(info.work.l),
            (origin.t + (origin.b - origin.t - height) / 2).max(info.work.t),
            width,
            height,
            0x14,
        );
    }
    let font = unsafe {
        CreateFontW(
            -scaled(14, dpi),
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
    for control in controls() {
        let [x, y, width, height] = control.rect.map(|n| scaled(n, dpi));
        unsafe {
            MoveWindow(child(hwnd, control.id), x, y, width, height, 1);
            SendMessageW(
                child(hwnd, control.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
        }
    }
    let previous = PANEL.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |p| {
            p.dpi = dpi;
            std::mem::replace(&mut p.font, font)
        })
    });
    if previous != 0 {
        unsafe { DeleteObject(previous) };
    }
}
extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 if wp >> 16 == 0 => {
            let close = PANEL.with(|slot| {
                let mut slot = slot.borrow_mut();
                let Some(p) = slot.as_mut() else {
                    return false;
                };
                match wp & 0xffff {
                    CANCEL | 2 => true,
                    REPLACE => {
                        p.select(CatalogMode::Replace);
                        false
                    }
                    APPEND => {
                        p.select(CatalogMode::Append);
                        false
                    }
                    APPLY | 1 => match p.apply() {
                        Ok(()) => true,
                        Err(error) => {
                            p.notice = error;
                            p.error = true;
                            put(hwnd, STATUS, &p.notice);
                            invalidate(hwnd);
                            false
                        }
                    },
                    _ => false,
                }
            });
            if close {
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        0x113 if wp == TIMER => {
            PANEL.with(|slot| {
                if let Some(p) = slot.borrow_mut().as_mut() {
                    p.tick();
                }
            });
            0
        }
        0x10 => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        0x82 => {
            unsafe { KillTimer(hwnd, TIMER) };
            let p = PANEL.with(|slot| slot.borrow_mut().take());
            drop(p);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            let owner = PANEL.with(|slot| slot.borrow().as_ref().map(|p| p.owner));
            if let Some(owner) = owner {
                layout(hwnd, owner);
            }
            0
        }
        METRIC => PANEL.with(|slot| {
            slot.borrow()
                .as_ref()
                .filter(|p| p.ci)
                .map_or(-1, |p| p.metric(wp, lp))
        }),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(owner: Handle, app: &App) -> Result<(), String> {
    if let Some(hwnd) = PANEL.with(|slot| slot.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe { SetForegroundWindow(hwnd) };
        return Ok(());
    }
    if !available(app) || unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 } {
        return Err("Остановите прослушивание и завершите текущую операцию редактора.".into());
    }
    let catalog = app
        .catalog
        .as_ref()
        .filter(|p| p.transfer_target && p.queue_draft.is_none() && p.queue_idle())
        .ok_or(STALE)?;
    let source = catalog.material.transfer_source()?;
    let target = app.book.capture_catalog_transfer()?;
    let work = Work::spawn(source.clone(), target)?;
    let class = wide("Pianino.Neon.Catalog.Transfer");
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
            name: class.as_ptr(),
            small: 0,
        };
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err("Не удалось зарегистрировать просмотр переноса.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Перенос карточки в текст").as_ptr(),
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
        return Err("Не удалось открыть просмотр переноса.".into());
    }
    let source_text = format!("{}\r\n{}", source.item.title, source.item.id);
    PANEL.with(|slot| {
        slot.replace(Some(Panel {
            hwnd,
            owner,
            ci: app.ci,
            source,
            mode: CatalogMode::Replace,
            work: Some(work),
            previews: None,
            notice: PREPARING.into(),
            error: false,
            font: 0,
            dpi: 96,
        }))
    });
    for control in controls() {
        let made = unsafe {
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
        };
        if made == 0 {
            unsafe { DestroyWindow(hwnd) };
            return Err("Не удалось создать элементы просмотра.".into());
        }
    }
    unsafe { SendMessageW(child(hwnd, TEXT), 0xc5, crate::notes::pad::MAX_BYTES * 2, 0) };
    put(hwnd, SOURCE, &source_text);
    theme::refresh(hwnd);
    layout(hwnd, owner);
    PANEL.with(|slot| {
        if let Some(p) = slot.borrow_mut().as_mut() {
            p.update();
        }
    });
    if unsafe { SetTimer(hwnd, TIMER, 30, 0) } == 0 {
        unsafe { DestroyWindow(hwnd) };
        return Err("Не удалось начать проверку результата.".into());
    }
    unsafe {
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, REPLACE));
    }
    Ok(())
}
pub(in crate::win) fn dialog_message(message: &mut Msg) -> bool {
    let hwnd = PANEL.with(|slot| slot.borrow().as_ref().map(|p| p.hwnd));
    let Some(hwnd) = hwnd else {
        return false;
    };
    if unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && matches!(message.wp, 13 | 27) {
        if message.lp & (1 << 30) == 0 {
            let focused = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
            let id = if message.wp == 27 {
                CANCEL
            } else if matches!(focused, REPLACE | APPEND | CANCEL) {
                focused
            } else {
                APPLY
            };
            unsafe { SendMessageW(child(hwnd, id), 0xf5, 0, 0) };
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}
pub(in crate::win) fn busy(owner: Handle) -> bool {
    PANEL.with(|slot| {
        slot.try_borrow().map_or(true, |panel| {
            panel
                .as_ref()
                .is_some_and(|panel| panel.owner == owner && panel.work.is_some())
        })
    })
}

pub(in crate::win) fn close_all() {
    if let Some(hwnd) = PANEL.with(|slot| slot.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe { DestroyWindow(hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_text_preserves_existing_crlf_and_displays_all_lines() {
        assert_eq!(
            edit_text("a\nb\r\nc 🎹\n"),
            "a\r\nb\r\nc 🎹\r\n\0".encode_utf16().collect::<Vec<_>>()
        );
    }
    #[test]
    fn preview_controls_have_unique_ids_and_no_overlaps() {
        let all = controls();
        for (index, control) in all.iter().enumerate() {
            let [x, y, w, h] = control.rect;
            assert!(x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= WIDTH && y + h <= HEIGHT);
            for other in &all[..index] {
                let [a, b, c, d] = other.rect;
                assert_ne!(control.id, other.id);
                assert!(x + w <= a || a + c <= x || y + h <= b || b + d <= y);
            }
        }
    }
}
