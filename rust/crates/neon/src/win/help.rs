//! Offline, explicitly opened help. Native read-only text keeps selection,
//! scrolling and accessibility. File reads and preference writes run off the UI.
use super::{playback_settings::theme, *};
use crate::help::{self as model, Settings, Snapshot, Store, Topic};
use std::{cell::Cell, thread::JoinHandle};
mod navigation;
#[cfg(test)]
mod navigation_tests;

const FIRST: usize = 101;
const KEYS: usize = 102;
const LIMITS: usize = 103;
const DOCUMENTS: usize = 104;
const LISTENING: usize = 105;
const PERFORMANCE: usize = 106;
const LEARNING: usize = 107;
const CONTENT: usize = 110;
const HINTS: usize = 111;
const MANUAL: usize = 112;
const DIAGNOSTICS: usize = 113;
const CLOSE: usize = 114;
const STATUS: usize = 115;
const METRIC: u32 = 0x8186;
const ACTION: u32 = 0x8187;
const TIMER: usize = 1;
const STYLE: u32 = 0x00cf0000;
const EX: u32 = 0x00010000;
const PALETTE: theme::Style = theme::Style {
    primary: &[],
    text: &[CONTENT],
    status: STATUS,
    source: STATUS,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn EnableWindow(hwnd: Handle, enabled: i32) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetFocus() -> Handle;
    fn GetDlgCtrlID(hwnd: Handle) -> i32;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsDialogMessageW(hwnd: Handle, msg: *mut Msg) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn MonitorFromWindow(hwnd: Handle, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, length: i32, rect: *mut Rect, flags: u32) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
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
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn GetTextExtentPoint32W(dc: Handle, text: *const u16, length: i32, size: *mut Size) -> i32;
}
#[derive(Default)]
#[repr(C)]
struct Size {
    x: i32,
    y: i32,
}
#[repr(C)]
struct MinMax {
    reserved: Size,
    maximum: Size,
    position: Size,
    minimum: Size,
    limit: Size,
}
#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

enum Completed {
    Loaded(Snapshot),
    Saved(Snapshot),
    Instruction(String),
}
struct Pending {
    kind: usize,
    work: JoinHandle<Result<Completed, String>>,
}
enum Intent {
    Diagnostics,
    Stop,
    Navigate(model::StartRoute, navigation::Context),
}
struct Requested {
    owner: Handle,
    serial: usize,
    intent: Intent,
}

struct Panel {
    hwnd: Handle,
    owner: Handle,
    owner_disabled: bool,
    ci: bool,
    bindings: sc::Bindings,
    text_scale: u8,
    topic: Topic,
    path: Option<PathBuf>,
    instruction_path: Option<PathBuf>,
    snapshot: Option<Snapshot>,
    pending: Option<Pending>,
    instruction: Option<String>,
    notice: String,
    error: bool,
    saved: usize,
    closing: bool,
    close_owner: bool,
    diagnostics: bool,
    navigation: navigation::Context,
    font: Handle,
    dpi: u32,
}
impl Drop for Panel {
    fn drop(&mut self) {
        // Forced teardown drains this panel's bounded local I/O as well.
        if let Some(task) = self.pending.take() {
            let _ = task.work.join();
        }
        if self.font != 0 {
            unsafe { DeleteObject(self.font) };
        }
    }
}
thread_local! {
    static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};
    static REGISTERED:Cell<bool>=const{Cell::new(false)};
    static INTENT:Cell<Option<Requested>>=const{Cell::new(None)};
    static SERIAL:Cell<usize>=const{Cell::new(0)};
}

fn queue(owner: Handle, intent: Intent) {
    let serial = SERIAL.get().wrapping_add(1).max(1);
    SERIAL.set(serial);
    INTENT.set(Some(Requested {
        owner,
        serial,
        intent,
    }));
    if unsafe { PostMessageW(owner, ACTION, serial, 0) } == 0 {
        INTENT.set(None);
    }
}

fn destination(id: usize) -> Option<model::StartRoute> {
    match id {
        LISTENING => Some(model::StartRoute::Listening),
        PERFORMANCE => Some(model::StartRoute::Performance),
        LEARNING => Some(model::StartRoute::Learning),
        _ => None,
    }
}

fn child(hwnd: Handle, id: usize) -> Handle {
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, text: &str) {
    unsafe { SetWindowTextW(child(hwnd, id), wide(text).as_ptr()) };
}
fn preference(ci: bool) -> Option<PathBuf> {
    if ci {
        std::env::var_os("PIANINO_HELP_PROFILE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    } else {
        sc::location().map(|p| p.with_file_name(model::NAME))
    }
}
impl Panel {
    fn hints(&self) -> bool {
        self.snapshot
            .as_ref()
            .is_none_or(|s| s.settings.show_start_hints)
    }
    fn body(&self) -> String {
        if self.topic == Topic::FirstSteps && self.pending.as_ref().is_some_and(|p| p.kind == 1) {
            return "Читаем сохранённый выбор подсказок…".into();
        }
        let mut body = if self.topic == Topic::Documents {
            self.instruction.as_ref().map_or_else(
                || model::content(self.topic, &self.bindings, self.hints()),
                |text| format!("Поставленная инструкция\r\n\r\n{text}"),
            )
        } else {
            model::content(self.topic, &self.bindings, self.hints())
        };
        if self.topic == Topic::Documents {
            body.push_str("\r\n\r\nИнструкция этой копии:\r\n");
            body.push_str(
                &self
                    .instruction_path
                    .as_ref()
                    .map_or_else(|| "Путь недоступен".into(), |p| p.display().to_string()),
            );
            body.push_str("\r\n\r\nТекущий профиль:\r\n");
            body.push_str(
                &self
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map_or_else(|| "Путь недоступен".into(), |p| p.display().to_string()),
            );
            if !self.diagnostics {
                body.push_str("\r\n\r\nПереход к диагностике недоступен, пока не сохранён или не отменён черновик клавиш либо не завершено прослушивание.");
            }
        }
        body.push_str("\r\n\r\nПервые действия\r\nКнопки открывают существующие разделы. Исполнение и тест навыков запускаются отдельно.\r\n");
        for route in model::StartRoute::ALL {
            if let Some(reason) = self.navigation.reason(route) {
                body.push_str(&format!("\r\n{}: {reason}", route.label()));
            }
        }
        body
    }
    fn update(&self, content: bool) {
        if content {
            put(self.hwnd, CONTENT, &self.body());
        }
        put(
            self.hwnd,
            HINTS,
            if self.hints() {
                "Скрыть подсказки первых шагов"
            } else {
                "Восстановить подсказки"
            },
        );
        put(self.hwnd, STATUS, &self.notice);
        let idle = self.pending.is_none() && !self.closing;
        for (id, enabled) in [
            (HINTS, idle && self.snapshot.is_some()),
            (MANUAL, idle && self.instruction_path.is_some()),
            (DIAGNOSTICS, idle && self.diagnostics),
        ] {
            unsafe { EnableWindow(child(self.hwnd, id), i32::from(enabled)) };
        }
        for id in [LISTENING, PERFORMANCE, LEARNING] {
            let route = destination(id).expect("first-step control");
            let enabled = idle && self.navigation.reason(route).is_none();
            unsafe { EnableWindow(child(self.hwnd, id), i32::from(enabled)) };
        }
        invalidate(self.hwnd);
    }
    fn begin(
        &mut self,
        kind: usize,
        work: impl FnOnce() -> Result<Completed, String> + Send + 'static,
    ) -> Result<(), String> {
        if self.pending.is_some() || self.closing {
            return Err("Дождитесь завершения чтения или сохранения.".into());
        }
        if unsafe { SetTimer(self.hwnd, TIMER, 30, 0) } == 0 {
            return Err("Не удалось запустить ожидание помощи. Повторите открытие окна.".into());
        }
        let work = std::thread::Builder::new()
            .name("pianino-help".into())
            .spawn(work)
            .map_err(|_| {
                unsafe { KillTimer(self.hwnd, TIMER) };
                "Не удалось запустить чтение помощи."
            })?;
        self.pending = Some(Pending { kind, work });
        self.error = false;
        self.notice = match kind {
            1 => "Читаем настройку подсказок…",
            2 => "Сохраняем выбор подсказок…",
            _ => "Открываем поставленную инструкцию…",
        }
        .into();
        self.update(false);
        Ok(())
    }
    fn command(&mut self, id: usize) -> Result<Option<Intent>, String> {
        if let Some(route) = destination(id) {
            if self.pending.is_none() && !self.closing && self.navigation.reason(route).is_none() {
                return Ok(Some(Intent::Navigate(route, self.navigation.clone())));
            }
            return Ok(None);
        }
        let next = match id {
            FIRST => Some(Topic::FirstSteps),
            KEYS => Some(Topic::Keys),
            LIMITS => Some(Topic::Limits),
            DOCUMENTS => Some(Topic::Documents),
            _ => None,
        };
        if let Some(topic) = next {
            self.topic = topic;
            self.instruction = None;
            self.update(true);
            return Ok(None);
        }
        match id {
            HINTS => {
                let path = self.path.clone().ok_or("Профиль недоступен.")?;
                let snapshot = self
                    .snapshot
                    .clone()
                    .ok_or("Настройка подсказок недоступна. Исходный файл сохранён.")?;
                let settings = Settings {
                    show_start_hints: !snapshot.settings.show_start_hints,
                };
                self.begin(2, move || {
                    Store::new(path)
                        .save(settings, &snapshot)
                        .map(Completed::Saved)
                        .map_err(str::to_owned)
                })?;
            }
            MANUAL => {
                let path = self
                    .instruction_path
                    .clone()
                    .ok_or("Путь инструкции недоступен.")?;
                self.begin(3, move || {
                    model::instruction(&path)
                        .map(Completed::Instruction)
                        .map_err(str::to_owned)
                })?;
            }
            DIAGNOSTICS if self.pending.is_none() && self.diagnostics => {
                return Ok(Some(Intent::Diagnostics));
            }
            _ => {}
        }
        Ok(None)
    }
    fn metric(&self, key: usize) -> isize {
        match key {
            0 => 1,
            1 => self.topic.index() as isize,
            2 => isize::from(self.snapshot.is_some()),
            3 => self
                .snapshot
                .as_ref()
                .map_or(-1, |s| isize::from(s.settings.show_start_hints)),
            4 => self.saved as isize,
            5 => self.pending.as_ref().map_or(0, |p| p.kind as isize),
            6 => isize::from(self.error),
            7 => isize::from(self.instruction.is_some()),
            8 => self.text_scale as isize,
            9 => self.dpi as isize,
            10 => isize::from(self.closing),
            11 => isize::from(self.diagnostics),
            _ => -1,
        }
    }
}

fn controls() -> [(usize, &'static str, &'static str, u32); 13] {
    let button = 0x10000 | 0xb;
    [
        (FIRST, "BUTTON", "Первые шаги", button),
        (KEYS, "BUTTON", "Клавиши", button),
        (LIMITS, "BUTTON", "Ограничения", button),
        (DOCUMENTS, "BUTTON", "Документы", button),
        (LISTENING, "BUTTON", "Первое прослушивание", button),
        (PERFORMANCE, "BUTTON", "Первое выступление", button),
        (LEARNING, "BUTTON", "Начать обучение", button),
        (CONTENT, "EDIT", "", 0x10000 | 0x200000 | 0x800 | 0x40 | 4),
        (HINTS, "BUTTON", "Скрыть подсказки первых шагов", button),
        (MANUAL, "BUTTON", "Открыть инструкцию", button),
        (DIAGNOSTICS, "BUTTON", "Диагностика и отчёт", button),
        (CLOSE, "BUTTON", "Закрыть", button),
        (STATUS, "STATIC", "", 0),
    ]
}
fn label_width(hwnd: Handle, font: Handle, value: &str) -> i32 {
    let text = wide(value);
    let mut size = Size::default();
    unsafe {
        let dc = GetDC(hwnd);
        if dc == 0 {
            return text.len() as i32 * 14;
        }
        let old = SelectObject(dc, font);
        let result = GetTextExtentPoint32W(dc, text.as_ptr(), (text.len() - 1) as i32, &mut size);
        if old != 0 {
            SelectObject(dc, old);
        }
        ReleaseDC(hwnd, dc);
        if result == 0 {
            text.len() as i32 * 14
        } else {
            size.x
        }
    }
}
fn label_height(hwnd: Handle, font: Handle, value: &str, width: i32) -> i32 {
    let text = wide(value);
    let mut bounds = Rect {
        l: 0,
        t: 0,
        r: width.max(1),
        b: 0,
    };
    unsafe {
        let dc = GetDC(hwnd);
        if dc == 0 {
            return 0;
        }
        let old = SelectObject(dc, font);
        DrawTextW(
            dc,
            text.as_ptr(),
            (text.len() - 1) as i32,
            &mut bounds,
            0x400 | 0x10 | 0x800,
        );
        if old != 0 {
            SelectObject(dc, old);
        }
        ReleaseDC(hwnd, dc);
    }
    bounds.b
}
struct Geometry {
    margin: i32,
    gap: i32,
    height: i32,
    width: i32,
    columns: i32,
    nav_cell: i32,
    routes_top: i32,
    route_columns: i32,
    route_cell: i32,
    top: i32,
    paired: bool,
    close_width: i32,
    status_height: i32,
    minimum_height: i32,
}
fn geometry(
    hwnd: Handle,
    font: Handle,
    dpi: u32,
    text_scale: u8,
    client_width: i32,
    notice: &str,
) -> Geometry {
    let px = |value: i32| value * dpi as i32 / 96;
    let font_px = px(14) * i32::from(text_scale) / 100;
    let (margin, gap, height) = (px(16), px(8), px(36).max(font_px * 2 + px(8)));
    let width = (client_width - 2 * margin).max(1);
    let nav_width = ["Первые шаги", "Клавиши", "Ограничения", "Документы"]
        .iter()
        .map(|s| label_width(hwnd, font, s) + px(28))
        .max()
        .unwrap_or(px(150));
    let columns = if width >= 4 * nav_width + 3 * gap {
        4
    } else if width >= 2 * nav_width + gap {
        2
    } else {
        1
    };
    let nav_cell = (width - (columns - 1) * gap) / columns;
    let routes_top = margin + (4 / columns) * (height + gap);
    let route_width = model::StartRoute::ALL
        .iter()
        .map(|route| label_width(hwnd, font, route.label()) + px(28))
        .max()
        .unwrap_or(px(220));
    let route_columns = if width >= 3 * route_width + 2 * gap {
        3
    } else if width >= 2 * route_width + gap {
        2
    } else {
        1
    };
    let route_cell = (width - (route_columns - 1) * gap) / route_columns;
    let top = routes_top + ((3 + route_columns - 1) / route_columns) * (height + gap);
    let pair_width = ["Открыть инструкцию", "Диагностика и отчёт"]
        .iter()
        .map(|s| label_width(hwnd, font, s) + px(28))
        .max()
        .unwrap_or(px(240));
    let paired = width >= 2 * pair_width + gap;
    let close_width = label_width(hwnd, font, "Закрыть") + px(40);
    let status_height = label_height(hwnd, font, notice, width - close_width - gap)
        .saturating_add(px(8))
        .max(height);

    let minimum_height = top
        + px(96).max(font_px * 4)
        + 3 * gap
        + height
        + if paired { height } else { 2 * height + gap }
        + status_height
        + margin;
    Geometry {
        margin,
        gap,
        height,
        width,
        columns,
        nav_cell,
        routes_top,
        route_columns,
        route_cell,
        top,
        paired,
        close_width,
        status_height,
        minimum_height,
    }
}

fn layout(hwnd: Handle) {
    let state = PANEL.with(|s| {
        s.try_borrow().ok().and_then(|s| {
            s.as_ref()
                .map(|p| (p.text_scale, p.dpi, p.font, p.notice.clone()))
        })
    });
    let Some((text_scale, old_dpi, old_font, notice)) = state else {
        return;
    };
    let dpi = unsafe { GetDpiForWindow(hwnd).max(96) };
    let px = |v: i32| v * dpi as i32 / 96;
    let font_px = px(14) * i32::from(text_scale) / 100;
    let font = if old_font == 0 || dpi != old_dpi {
        unsafe {
            CreateFontW(
                -font_px,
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
                wide("Manrope").as_ptr(),
            )
        }
    } else {
        old_font
    };
    let borrowed = if font == 0 {
        unsafe { GetStockObject(17) }
    } else {
        font
    };
    for (id, _, _, _) in controls() {
        unsafe { SendMessageW(child(hwnd, id), 0x30, borrowed, 0) };
    }
    if old_font != 0 && old_font != font {
        unsafe { DeleteObject(old_font) };
    }
    PANEL.with(|s| {
        if let Ok(mut s) = s.try_borrow_mut()
            && let Some(p) = s.as_mut()
        {
            p.font = font;
            p.dpi = dpi;
        }
    });
    let mut client = Rect::default();
    unsafe { GetClientRect(hwnd, &mut client) };
    let minimum_width = px(540);
    let Geometry {
        margin,
        gap,
        height,
        width,
        columns,
        nav_cell,
        routes_top,
        route_columns,
        route_cell,
        top,
        paired,
        close_width,
        status_height,
        minimum_height,
    } = geometry(
        hwnd,
        borrowed,
        dpi,
        text_scale,
        client.r.max(minimum_width),
        &notice,
    );
    if client.b < minimum_height || client.r < minimum_width {
        let mut outer = Rect::default();
        if unsafe { GetWindowRect(hwnd, &mut outer) } != 0 {
            // Programmatic resizing can bypass WM_GETMINMAXINFO. Grow to the
            // same measured minimum before placing any child over the footer.
            unsafe {
                SetWindowPos(
                    hwnd,
                    0,
                    0,
                    0,
                    outer.r - outer.l + minimum_width.saturating_sub(client.r).max(0),
                    outer.b - outer.t + minimum_height.saturating_sub(client.b).max(0),
                    0x16,
                )
            };
            return;
        }
    }
    let place = |id: usize, x: i32, y: i32, w: i32, h: i32| {
        unsafe { MoveWindow(child(hwnd, id), x, y, w.max(1), h.max(1), 1) };
    };
    for (i, id) in [FIRST, KEYS, LIMITS, DOCUMENTS].into_iter().enumerate() {
        let i = i as i32;
        place(
            id,
            margin + i % columns * (nav_cell + gap),
            margin + i / columns * (height + gap),
            nav_cell,
            height,
        );
    }
    for (i, id) in [LISTENING, PERFORMANCE, LEARNING].into_iter().enumerate() {
        let i = i as i32;
        place(
            id,
            margin + i % route_columns * (route_cell + gap),
            routes_top + i / route_columns * (height + gap),
            route_cell,
            height,
        );
    }
    let bottom = client.b - margin - status_height;
    place(
        CLOSE,
        margin + width - close_width,
        bottom,
        close_width,
        height,
    );
    place(
        STATUS,
        margin,
        bottom,
        width - close_width - gap,
        status_height,
    );
    let actions = bottom - gap - if paired { height } else { 2 * height + gap };
    if paired {
        let half = (width - gap) / 2;
        place(MANUAL, margin, actions, half, height);
        place(
            DIAGNOSTICS,
            margin + half + gap,
            actions,
            width - half - gap,
            height,
        );
    } else {
        place(MANUAL, margin, actions, width, height);
        place(DIAGNOSTICS, margin, actions + height + gap, width, height);
    }
    let hints = actions - gap - height;
    place(HINTS, margin, hints, width, height);
    place(CONTENT, margin, top, width, hints - gap - top);
    invalidate(hwnd);
}

fn request_close(hwnd: Handle, owner: bool) -> bool {
    let waiting = PANEL.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else {
            return true;
        };
        let Some(p) = s.as_mut() else { return false };
        if p.pending.is_none() {
            return false;
        }
        p.closing = true;
        p.close_owner |= owner;
        p.notice = "Завершаем чтение или сохранение. Окно закроется после завершения.".into();
        p.update(false);
        true
    });
    layout(hwnd);
    if !waiting && !owner {
        unsafe { DestroyWindow(hwnd) };
    }
    !waiting
}
fn poll(hwnd: Handle) {
    let pending = PANEL.with(|s| {
        s.try_borrow_mut().ok().and_then(|mut s| {
            let p = s.as_mut()?;
            p.pending
                .as_ref()
                .is_some_and(|p| p.work.is_finished())
                .then(|| p.pending.take())
                .flatten()
        })
    });
    let Some(pending) = pending else { return };
    let result = pending
        .work
        .join()
        .unwrap_or_else(|_| Err("Не удалось завершить чтение или сохранение помощи.".into()));
    let closing = PANEL.with(|s| {
        let mut s = s.borrow_mut();
        let p = s.as_mut()?;
        p.error = result.is_err();
        match result {
            Ok(Completed::Loaded(snapshot)) => {
                p.snapshot = Some(snapshot);
                p.notice = "Выбор подсказок сохраняется только по вашей команде.".into();
            }
            Ok(Completed::Saved(snapshot)) => {
                p.snapshot = Some(snapshot);
                p.saved += 1;
                p.notice = "Выбор подсказок сохранён.".into();
            }
            Ok(Completed::Instruction(text)) => {
                p.instruction = Some(text);
                p.topic = Topic::Documents;
                p.notice = "Открыта инструкция рядом с этой копией программы.".into();
            }
            Err(error) => p.notice = error,
        }
        unsafe { KillTimer(hwnd, TIMER) };
        p.update(true);
        p.closing.then_some((p.owner, p.close_owner))
    });
    layout(hwnd);
    if let Some((owner, close_owner)) = closing {
        unsafe { DestroyWindow(hwnd) };
        if close_owner {
            unsafe { PostMessageW(owner, 0x10, 0, 0) };
        }
    }
}
extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(reply) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return reply;
    }
    match msg {
        0x111 if wp >> 16 == 0 => {
            let id = wp & 0xffff;
            if matches!(id, CLOSE | 2) {
                request_close(hwnd, false);
                return 0;
            }
            let action = PANEL.with(|s| {
                let Ok(mut s) = s.try_borrow_mut() else {
                    return None;
                };
                let p = s.as_mut()?;
                match p.command(id) {
                    Ok(intent) => intent.map(|intent| (p.owner, intent)),
                    Err(error) => {
                        p.error = true;
                        p.notice = error;
                        p.update(false);
                        None
                    }
                }
            });
            if let Some((owner, intent)) = action {
                if unsafe { DestroyWindow(hwnd) } != 0 {
                    queue(owner, intent);
                }
            } else {
                layout(hwnd);
            }
            0
        }
        0x113 if wp == TIMER => {
            poll(hwnd);
            0
        }
        0x10 => {
            request_close(hwnd, false);
            0
        }
        0x05 => {
            layout(hwnd);
            0
        }
        0x24 if lp != 0 => {
            let dpi = unsafe { GetDpiForWindow(hwnd).max(96) };
            let width = 540 * dpi as i32 / 96;
            let minimum = PANEL
                .with(|slot| {
                    slot.try_borrow().ok().and_then(|slot| {
                        slot.as_ref().map(|panel| {
                            let font = if panel.font == 0 {
                                unsafe { GetStockObject(17) }
                            } else {
                                panel.font
                            };
                            geometry(hwnd, font, dpi, panel.text_scale, width, &panel.notice)
                                .minimum_height
                        })
                    })
                })
                .unwrap_or(460 * dpi as i32 / 96);
            let mut bounds = Rect {
                l: 0,
                t: 0,
                r: width,
                b: minimum,
            };
            unsafe { AdjustWindowRectExForDpi(&mut bounds, STYLE, 0, EX, dpi) };
            let info = unsafe { &mut *(lp as *mut MinMax) };
            info.minimum.x = bounds.r - bounds.l;
            info.minimum.y = bounds.b - bounds.t;
            0
        }
        0x2e0 if lp != 0 => {
            let r = unsafe { *(lp as *const Rect) };
            unsafe { SetWindowPos(hwnd, 0, r.l, r.t, r.r - r.l, r.b - r.t, 0x14) };
            layout(hwnd);
            0
        }
        METRIC if lp == 0 => PANEL.with(|s| {
            s.try_borrow()
                .ok()
                .and_then(|s| s.as_ref().filter(|p| p.ci).map(|p| p.metric(wp)))
                .unwrap_or(-1)
        }),
        0x82 => {
            unsafe { KillTimer(hwnd, TIMER) };
            let panel = PANEL.with(|s| s.borrow_mut().take());
            let owner = panel.as_ref().filter(|p| p.owner_disabled).map(|p| p.owner);
            drop(panel);
            if let Some(owner) = owner
                && unsafe { IsWindow(owner) } != 0
            {
                unsafe {
                    EnableWindow(owner, 1);
                    SetForegroundWindow(owner);
                    SetFocus(owner);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(owner: Handle, app: &App, diagnostics: bool) -> Result<(), String> {
    if let Some(hwnd) = PANEL.with(|s| s.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe { SetForegroundWindow(hwnd) };
        return Ok(());
    }
    if unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 } {
        return Err("Сначала закройте другое окно.".into());
    }
    // A queued request belongs to the previous Help visit, never this one.
    INTENT.set(None);
    let (ci, bindings, text_scale) = (
        app.ci,
        app.keys,
        app.appearance.applied.text_scale.percent(),
    );
    let navigation = navigation::Context::new(app);
    let class = wide("Pianino.Neon.Help");
    let module = unsafe { GetModuleHandleW(null()) };
    if !REGISTERED.get() {
        let definition = Class {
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
        if unsafe { RegisterClassExW(&definition) } == 0 {
            return Err("Не удалось зарегистрировать окно помощи.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Помощь").as_ptr(),
            STYLE,
            i32::MIN,
            i32::MIN,
            780,
            620,
            owner,
            0,
            module,
            0,
        )
    };
    if hwnd == 0 {
        return Err("Не удалось открыть помощь.".into());
    }
    let path = preference(ci);
    PANEL.with(|s| {
        s.replace(Some(Panel {
            hwnd,
            owner,
            owner_disabled: false,
            ci,
            bindings,
            text_scale,
            topic: Topic::FirstSteps,
            path: path.clone(),
            instruction_path: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|p| p.join("README_RU.txt"))),
            snapshot: None,
            pending: None,
            instruction: None,
            notice: String::new(),
            error: false,
            saved: 0,
            closing: false,
            close_owner: false,
            diagnostics,
            navigation,
            font: 0,
            dpi: 0,
        }))
    });
    for (id, class, text, style) in controls() {
        if unsafe {
            CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                0x50000000 | style,
                0,
                0,
                0,
                0,
                hwnd,
                id,
                module,
                0,
            )
        } == 0
        {
            unsafe { DestroyWindow(hwnd) };
            return Err("Не удалось создать элементы помощи.".into());
        }
    }
    unsafe { SendMessageW(child(hwnd, CONTENT), 0xc5, 384 * 1024, 0) };
    let dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let mut bounds = Rect {
        l: 0,
        t: 0,
        r: 760 * dpi as i32 / 96,
        b: 590 * dpi as i32 / 96,
    };
    let mut parent = Rect::default();
    unsafe {
        AdjustWindowRectExForDpi(&mut bounds, STYLE, 0, EX, dpi);
        GetWindowRect(owner, &mut parent);
        let (mut width, mut height) = (bounds.r - bounds.l, bounds.b - bounds.t);
        let mut x = parent.l + (parent.r - parent.l - width) / 2;
        let mut y = parent.t + (parent.b - parent.t - height) / 2;
        let mut monitor = MonitorInfo {
            size: size_of::<MonitorInfo>() as u32,
            monitor: Rect::default(),
            work: Rect::default(),
            flags: 0,
        };
        if GetMonitorInfoW(MonitorFromWindow(owner, 2), &mut monitor) != 0 {
            let work = monitor.work;
            width = width.min((work.r - work.l).max(1));
            height = height.min((work.b - work.t).max(1));
            x = x.clamp(work.l, work.r - width);
            y = y.clamp(work.t, work.b - height);
        }
        SetWindowPos(hwnd, 0, x, y, width, height, 0x14);
    }
    theme::refresh(hwnd);
    layout(hwnd);
    PANEL.with(|s| {
        let mut s = s.borrow_mut();
        let p = s.as_mut().expect("created help window");
        if let Err(error) = p.begin(1, move || {
            let path = path.ok_or("Папка подсказок недоступна.")?;
            Store::new(path)
                .load()
                .map(Completed::Loaded)
                .map_err(str::to_owned)
        }) {
            p.error = true;
            p.notice = error;
        }
        p.owner_disabled = true;
        p.update(true);
    });
    unsafe {
        EnableWindow(owner, 0);
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, CONTENT));
    }
    Ok(())
}

pub(super) fn route(owner: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    if msg != ACTION {
        return false;
    }
    if lp != 0 {
        return true;
    }
    let requested = INTENT.take();
    let Some(requested) = requested else {
        return true;
    };
    if owner != requested.owner || wp != requested.serial {
        // An old posted message must not consume a newer visit's action.
        INTENT.set(Some(requested));
        return true;
    }
    if unsafe { IsWindow(owner) == 0 }
        || !matches!(&requested.intent, Intent::Stop) && unsafe { IsWindowEnabled(owner) == 0 }
    {
        return true;
    }
    match requested.intent {
        Intent::Stop => notice_bridge::stop(owner, app),
        Intent::Navigate(destination, context) => {
            navigation::activate(owner, app, destination, &context);
        }
        Intent::Diagnostics => {
            let result = if app
                .preferences
                .as_ref()
                .is_some_and(|p| p.draft != app.keys)
            {
                Err("Сначала сохраните или отмените изменения клавиш.".into())
            } else if notice_bridge::performing(app) {
                Err("Сначала остановите прослушивание.".into())
            } else {
                diagnostic_export::open(owner, app.ci)
            };
            if let Err(error) = result {
                if let Some(p) = app.preferences.as_mut() {
                    p.notice = error;
                } else {
                    app.hud_error = Some(error);
                }
            }
            invalidate(owner);
        }
    }
    true
}
pub(super) fn dialog_message(message: &mut Msg) -> bool {
    let state = PANEL.with(|s| {
        s.borrow()
            .as_ref()
            .map(|p| (p.hwnd, p.owner, p.bindings.0[2]))
    });
    let Some((hwnd, owner, stop)) = state else {
        return false;
    };
    if unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if (message.msg == 0x100
        || message.msg == 0x104 && message.wp == 0x79 && message.lp & (1 << 29) == 0)
        && message.wp <= 255
    {
        let down = |k| unsafe { GetKeyState(k) < 0 };
        let key = message.wp as u16 | if down(17) { sc::CTRL } else { 0 };
        if stop != 0 && key == stop && !down(16) && !down(18) && !down(91) && !down(92) {
            if message.lp & (1 << 30) == 0 {
                queue(owner, Intent::Stop);
            }
            return true;
        }
        if matches!(message.wp, 13 | 27) && !down(17) && !down(16) && !down(18) {
            if message.lp & (1 << 30) == 0 {
                let focused = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
                let id = if message.wp == 27 { CLOSE } else { focused };
                if matches!(
                    id,
                    FIRST
                        | KEYS
                        | LIMITS
                        | DOCUMENTS
                        | LISTENING
                        | PERFORMANCE
                        | LEARNING
                        | HINTS
                        | MANUAL
                        | DIAGNOSTICS
                        | CLOSE
                ) {
                    unsafe { SendMessageW(child(hwnd, id), 0xf5, 0, 0) };
                }
            }
            return true;
        }
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}
pub(super) fn busy(owner: Handle) -> bool {
    PANEL.with(|s| {
        s.try_borrow()
            .map_or(true, |s| s.as_ref().is_some_and(|p| p.owner == owner))
    })
}
pub(super) fn close_guard(owner: Handle) -> bool {
    let state = PANEL.with(|s| {
        s.try_borrow()
            .map(|s| s.as_ref().filter(|p| p.owner == owner).map(|p| p.hwnd))
            .map_err(|_| ())
    });
    let Ok(hwnd) = state else { return false };
    hwnd.is_none_or(|hwnd| request_close(hwnd, true))
}
pub(super) fn close_all() {
    let hwnd = PANEL.with(|s| s.borrow().as_ref().map(|p| p.hwnd));
    if let Some(hwnd) = hwnd {
        unsafe { DestroyWindow(hwnd) };
    }
    INTENT.set(None);
}
