//! Explicit keyboard intervals for a future preparation, never the ready party.
//! Native controls retain ordinary keyboard navigation and accessible roles.
use super::*;
use crate::keyboard_timing_settings::{self as model, Editor, Settings, Store};
use std::cell::Cell;
mod theme;

const MODE: usize = 1001;
const NUMBERS: [usize; 4] = [1002, 1003, 1004, 1005];
const IMPORT: usize = 1010;
const SAVE: usize = 1011;
const CANCEL: usize = 1012;
const RESET: usize = 1013;
const CURRENT: usize = 1100;
const LEGACY: usize = 1200;
const SOURCE: usize = 1300;
const STATUS: usize = 1301;
const METRIC: u32 = 0x817c;
const WIDTH: i32 = 760;
const HEIGHT: i32 = 600;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const BUTTON: u32 = TAB | 0xb;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn EnableWindow(hwnd: Handle, value: i32) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn GetFocus() -> Handle;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetDlgCtrlID(hwnd: Handle) -> i32;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsDialogMessageW(hwnd: Handle, msg: *mut Msg) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, w: i32, h: i32, paint: i32) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, max: i32) -> i32;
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

struct Panel {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
    ci: bool,
    editor: Result<Editor, String>,
    notice: String,
    error: bool,
    saved: u32,
    font: Handle,
    dpi: u32,
}
impl Drop for Panel {
    fn drop(&mut self) {
        if self.font != 0 {
            // Retirement follows WM_NCDESTROY and every child has released
            // its font before the outer message pump drops this Panel.
            unsafe { DeleteObject(self.font) };
        }
    }
}
thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static LIFETIME: settings_lifetime::Lifetime = const { settings_lifetime::Lifetime::new() };
}

fn path(ci: bool) -> Option<PathBuf> {
    if ci {
        std::env::var_os("PIANINO_KEYBOARD_TIMING_PROFILE")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    } else {
        sc::location().map(|path| path.with_file_name(model::NAME))
    }
}
pub(super) fn defaults(ci: bool) -> Result<Settings, &'static str> {
    match path(ci) {
        Some(path) => Store::new(path).load().map(|snapshot| snapshot.settings),
        None if ci => Ok(Settings::default()),
        None => Err("Папка таймингов подготовки недоступна."),
    }
}
fn child(hwnd: Handle, id: usize) -> Handle {
    if LIFETIME.with(|life| {
        life.identity(hwnd)
            .is_none_or(|identity| !life.live(identity))
    }) {
        return 0;
    }
    // SAFETY: stable IDs owned by this top-level window.
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, value: &str) {
    // SAFETY: SetWindowTextW copies the temporary UTF-16 buffer synchronously.
    unsafe { SetWindowTextW(child(hwnd, id), wide(value).as_ptr()) };
}
fn check(hwnd: Handle, id: usize, value: bool) {
    unsafe { SendMessageW(child(hwnd, id), 0xf1, usize::from(value), 0) };
}
fn checked(hwnd: Handle, id: usize) -> bool {
    unsafe { SendMessageW(child(hwnd, id), 0xf0, 0, 0) == 1 }
}
fn text(hwnd: Handle, id: usize) -> String {
    let mut value = [0u16; 32];
    let count = unsafe { GetWindowTextW(child(hwnd, id), value.as_mut_ptr(), value.len() as i32) };
    String::from_utf16_lossy(&value[..count.max(0) as usize])
}
impl Panel {
    fn identity(&self) -> settings_lifetime::Identity {
        settings_lifetime::Identity {
            hwnd: self.hwnd,
            owner: self.owner,
            serial: self.serial,
        }
    }
    fn draft(&self) -> Result<Settings, &'static str> {
        let values = NUMBERS.map(|id| text(self.hwnd, id));
        Settings::parse(
            checked(self.hwnd, MODE),
            std::array::from_fn(|i| values[i].as_str()),
        )
    }
    fn update(&self, write_draft: bool) {
        let hwnd = self.hwnd;
        let mut import = false;
        if let Ok(editor) = &self.editor {
            put(hwnd, CURRENT, editor.current.settings.mode_label());
            for (i, value) in editor.current.settings.values().iter().enumerate() {
                put(hwnd, CURRENT + i + 1, &value.to_string());
            }
            if write_draft {
                check(hwnd, MODE, editor.draft.automatic);
                for (id, value) in NUMBERS.into_iter().zip(editor.draft.values()) {
                    put(hwnd, id, &value.to_string());
                }
            }
            if let Some(legacy) = &editor.legacy {
                put(hwnd, LEGACY, &legacy.label("AutoTuneKeyboard"));
                for (i, field) in model::FIELDS.iter().enumerate() {
                    put(hwnd, LEGACY + i + 1, &legacy.label(field));
                }
                put(
                    hwnd,
                    SOURCE,
                    &format!(
                        "Прежний профиль {}{} · значения ожидают вашего выбора",
                        legacy.release(),
                        if legacy.backup() {
                            " · резервная копия"
                        } else {
                            ""
                        }
                    ),
                );
                import = legacy.available();
            } else {
                for id in LEGACY..LEGACY + 5 {
                    put(hwnd, id, "Нет предложения");
                }
                put(
                    hwnd,
                    SOURCE,
                    "Прежние значения доступны из проверенной перенесённой копии профиля.",
                );
            }
        } else {
            for id in (CURRENT..CURRENT + 5).chain(LEGACY..LEGACY + 5) {
                put(hwnd, id, "Недоступно");
            }
            put(
                hwnd,
                SOURCE,
                "Исходный файл сохранён. Для повторной проверки закройте и откройте панель.",
            );
        }
        for id in [MODE, RESET, SAVE] {
            unsafe { EnableWindow(child(hwnd, id), i32::from(self.editor.is_ok())) };
        }
        for id in NUMBERS {
            unsafe {
                EnableWindow(
                    child(hwnd, id),
                    i32::from(self.editor.is_ok() && !checked(hwnd, MODE)),
                )
            };
        }
        unsafe { EnableWindow(child(hwnd, IMPORT), i32::from(import)) };
        put(hwnd, STATUS, &self.notice);
        invalidate(hwnd);
    }
    fn command(&mut self, id: usize) -> bool {
        if matches!(id, CANCEL | 2) {
            return true;
        }
        let read = matches!(id, IMPORT | SAVE | 1).then(|| self.draft());
        let mut write_draft = false;
        let result = match &mut self.editor {
            Ok(editor) => match id {
                MODE => {
                    editor.draft.automatic = checked(self.hwnd, MODE);
                    editor.notice =
                        "Черновик изменён. Запись произойдёт только после «Сохранить».".into();
                    Ok(())
                }
                IMPORT => read.expect("import reads controls").and_then(|draft| {
                    editor.draft = draft;
                    editor.import()?;
                    write_draft = true;
                    Ok(())
                }),
                RESET => {
                    write_draft = true;
                    editor.reset();
                    Ok(())
                }
                SAVE | 1 => read.expect("save reads controls").and_then(|draft| {
                    editor.draft = draft;
                    path(self.ci)
                        .ok_or("Выбранный профиль недоступен.")
                        .and_then(|path| {
                            editor.save(&path)?;
                            self.saved += 1;
                            write_draft = true;
                            Ok(())
                        })
                }),
                _ => return false,
            },
            Err(_) => return false,
        };
        self.error = result.is_err();
        self.notice = match result {
            Ok(()) => self
                .editor
                .as_ref()
                .map(|editor| editor.notice.clone())
                .unwrap_or_default(),
            Err(error) => error.to_owned(),
        };
        self.update(write_draft && !self.error);
        false
    }
    fn metric(&self, key: usize) -> isize {
        let editor = self.editor.as_ref().ok();
        let draft = self.draft().ok();
        match key {
            1 => 1,
            2 => isize::from(editor.is_some()),
            3 => draft.map_or(-1, |value| isize::from(value.automatic)),
            4..=7 => draft.map_or(-1, |value| value.values()[key - 4] as isize),
            8 => editor.map_or(-1, |editor| isize::from(editor.current.settings.automatic)),
            9..=12 => editor.map_or(-1, |editor| {
                editor.current.settings.values()[key - 9] as isize
            }),
            13 => isize::from(editor.is_some_and(|editor| {
                editor.legacy.as_ref().is_some_and(model::Legacy::available)
            })),
            14 => isize::from(editor.is_some_and(|editor| editor.from_legacy)),
            15 => self.saved as isize,
            16 => isize::from(self.error),
            17 => self.dpi as isize,
            18 => isize::from(draft.is_some()),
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
    let mut out = vec![
        c(
            201,
            "STATIC",
            "Тайминги следующей подготовки",
            0,
            [20, 12, 720, 26],
        ),
        c(
            202,
            "STATIC",
            "Изменения действуют при новой подготовке. Готовая партия и исходные ноты сохраняются. Вручную проверяется исходный темп; режим ввода и профиль могут увеличить минимумы.",
            0,
            [20, 45, 720, 52],
        ),
        c(203, "STATIC", "Параметр", 0, [20, 106, 260, 22]),
        c(204, "STATIC", "Сохранено", 0, [300, 106, 190, 22]),
        c(205, "STATIC", "Прежнее значение", 0, [510, 106, 230, 22]),
    ];
    for (i, label) in [
        "Выбор интервалов",
        "Ручное нажатие, мс",
        "Ручной переход Shift, мс",
        "Клавиш в ручной группе",
        "Ручная пауза, мс",
    ]
    .into_iter()
    .enumerate()
    {
        let y = 136 + i as i32 * 29;
        out.push(c(210 + i, "STATIC", label, 0, [20, y, 260, 24]));
        out.push(c(CURRENT + i, "STATIC", "", 0, [300, y, 190, 24]));
        out.push(c(LEGACY + i, "STATIC", "", 0, [510, y, 230, 24]));
    }
    out.push(c(
        220,
        "STATIC",
        "Черновик · числа действуют только вручную",
        0,
        [20, 288, 720, 24],
    ));
    out.push(c(
        MODE,
        "BUTTON",
        "Подбирать интервалы автоматически",
        TAB | 3,
        [20, 318, 720, 28],
    ));
    for (i, label) in [
        "Нажатие, мс (1–10000)",
        "Shift, мс (0–10000)",
        "Клавиш в группе (1–128)",
        "Пауза, мс (0–10000)",
    ]
    .into_iter()
    .enumerate()
    {
        let x = 20 + (i % 2) as i32 * 370;
        let y = 358 + (i / 2) as i32 * 40;
        out.push(c(230 + i, "STATIC", label, 0, [x, y + 4, 242, 24]));
        out.push(c(
            NUMBERS[i],
            "EDIT",
            "",
            TAB | 0x800000 | 0x80 | 0x2000,
            [x + 250, y, 100, 30],
        ));
    }
    out.extend([
        c(SOURCE, "STATIC", "", 0, [20, 440, 720, 34]),
        c(
            IMPORT,
            "BUTTON",
            "Прежние → черновик",
            BUTTON,
            [20, 484, 228, 38],
        ),
        c(RESET, "BUTTON", "Сбросить", BUTTON, [260, 484, 140, 38]),
        c(CANCEL, "BUTTON", "Отмена", BUTTON, [412, 484, 140, 38]),
        c(SAVE, "BUTTON", "Сохранить", BUTTON, [564, 484, 176, 38]),
        c(STATUS, "STATIC", "", 0, [20, 536, 720, 52]),
    ]);
    out
}

fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}
fn layout(hwnd: Handle, owner: Handle) {
    let Some(identity) = LIFETIME
        .with(|life| life.identity(hwnd))
        .filter(|identity| identity.owner == owner)
    else {
        return;
    };
    if PANEL.with(|slot| slot.try_borrow_mut().is_err()) {
        LIFETIME.with(|life| life.defer_layout(identity));
        return;
    }
    if !LIFETIME.with(|life| life.begin_layout(identity)) {
        return;
    }
    struct LayoutGuard;
    impl Drop for LayoutGuard {
        fn drop(&mut self) {
            LIFETIME.with(settings_lifetime::Lifetime::end_layout);
        }
    }
    let _layout = LayoutGuard;
    let os_dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let mut frame = Rect::default();
    let mut info = MonitorInfo {
        size: size_of::<MonitorInfo>() as u32,
        monitor: Rect::default(),
        work: Rect::default(),
        flags: 0,
    };
    let mut origin = Rect::default();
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
        let x = (origin.l + (origin.r - origin.l - width) / 2).max(info.work.l);
        let y = (origin.t + (origin.b - origin.t - height) / 2).max(info.work.t);
        SetWindowPos(hwnd, 0, x, y, width, height, 0x14);
    }
    if !LIFETIME.with(|life| life.live(identity)) {
        return;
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
        if !LIFETIME.with(|life| life.live(identity)) {
            break;
        }
        let [x, y, w, h] = control.rect.map(|value| scaled(value, dpi));
        unsafe {
            MoveWindow(child(hwnd, control.id), x, y, w, h, 1);
        }
        if !LIFETIME.with(|life| life.live(identity)) {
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
    let old = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        let panel = slot.as_mut().filter(|panel| {
            panel.identity() == identity && LIFETIME.with(|life| life.live(identity))
        })?;
        panel.dpi = dpi;
        Some(std::mem::replace(&mut panel.font, font))
    });
    // A native callback may already have destroyed the children. If the
    // original generation did not adopt this font, release the new allocation.
    let release = old.unwrap_or(font);
    if release != 0 {
        unsafe { DeleteObject(release) };
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if LIFETIME.with(|life| {
        life.identity(hwnd)
            .is_some_and(|identity| !life.live(identity))
    }) && !matches!(msg, 2 | 0x82)
    {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    if let Some(value) = theme::message(hwnd, msg, wp, lp) {
        return value;
    }
    match msg {
        0x111 if wp >> 16 == 0 => {
            let close = PANEL.with(|slot| {
                LIFETIME.with(|life| life.open_for(hwnd))
                    && slot.try_borrow_mut().is_ok_and(|mut slot| {
                        slot.as_mut()
                            .filter(|panel| panel.hwnd == hwnd)
                            .is_some_and(|panel| panel.command(wp & 0xffff))
                    })
            });
            if close {
                LIFETIME.with(|life| life.request_close(hwnd));
            }
            0
        }
        0x10 => {
            LIFETIME.with(|life| life.request_close(hwnd));
            0
        }
        2 => {
            if LIFETIME.with(|life| life.owns(hwnd)) {
                LIFETIME.with(|life| life.destroying(hwnd));
                accessibility::release_window_map(hwnd);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x82 => {
            // Destruction can reenter while update/layout borrows Panel.
            // Retirement owns the exact generation; the outer pump reaps it.
            LIFETIME.with(|life| life.destroyed(hwnd));
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            if let Some(identity) = LIFETIME.with(|life| life.identity(hwnd)) {
                layout(hwnd, identity.owner);
            }
            0
        }
        METRIC => PANEL.with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|slot| {
                    slot.as_ref()
                        .filter(|panel| panel.ci && panel.hwnd == hwnd)
                        .map(|panel| panel.metric(wp))
                })
                .unwrap_or(-1)
        }),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(owner: Handle, ci: bool) -> Result<(), String> {
    drain();
    if LIFETIME.with(settings_lifetime::Lifetime::busy) {
        return Err("Дождитесь завершения изменения настроек.".into());
    }
    let existing = PANEL.with(|slot| {
        slot.try_borrow()
            .map(|slot| slot.as_ref().map(|panel| panel.hwnd))
            .map_err(|_| "Дождитесь завершения изменения настроек.")
    })?;
    if let Some(hwnd) = existing {
        if !LIFETIME.with(|life| life.open_for(hwnd)) {
            return Err("Дождитесь закрытия предыдущего окна настроек.".into());
        }
        unsafe { SetForegroundWindow(hwnd) };
        return Ok(());
    }
    LIFETIME.with(settings_lifetime::Lifetime::begin_open)?;
    struct OpeningGuard;
    impl Drop for OpeningGuard {
        fn drop(&mut self) {
            LIFETIME.with(settings_lifetime::Lifetime::end_open);
        }
    }
    let _opening = OpeningGuard;
    let editor = path(ci)
        .ok_or("Папка таймингов подготовки недоступна.")
        .and_then(|path| Editor::new(Store::new(path)))
        .map_err(str::to_owned);
    let notice = editor.as_ref().map_or_else(Clone::clone, |editor| {
        if editor.notice.is_empty() {
            "Выберите значения черновика. «Отмена» закрывает панель без записи.".into()
        } else {
            editor.notice.clone()
        }
    });
    let error = editor.is_err()
        || editor
            .as_ref()
            .is_ok_and(|editor| !editor.notice.is_empty());
    let class = wide("Pianino.Neon.Keyboard.Timing.Settings");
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
            return Err("Не удалось зарегистрировать панель таймингов.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Тайминги клавиш").as_ptr(),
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
        return Err("Не удалось открыть панель таймингов.".into());
    }
    let identity = LIFETIME
        .with(|life| life.adopt(hwnd, owner))
        .inspect_err(|_| {
            unsafe { DestroyWindow(hwnd) };
        })?;
    PANEL.with(|slot| {
        slot.replace(Some(Panel {
            hwnd,
            owner,
            serial: identity.serial,
            ci,
            editor,
            notice,
            error,
            saved: 0,
            font: 0,
            dpi: 96,
        }))
    });
    let alive = || {
        if LIFETIME.with(|life| life.open_for(hwnd) && life.live(identity)) {
            Ok(())
        } else {
            Err("Окно настроек закрыто во время открытия. Повторите команду.")
        }
    };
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
            return Err("Не удалось создать элементы таймингов подготовки.".into());
        }
        alive()?;
    }
    for id in NUMBERS {
        unsafe { SendMessageW(child(hwnd, id), 0xc5, 5, 0) };
        alive()?;
    }
    theme::refresh(hwnd);
    alive()?;
    layout(hwnd, owner);
    alive()?;
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow().as_ref() {
            panel.update(true);
        }
    });
    alive()?;
    unsafe { ShowWindow(hwnd, 5) };
    alive()?;
    unsafe { SetForegroundWindow(hwnd) };
    alive()?;
    unsafe { SetFocus(child(hwnd, MODE)) };
    alive()?;
    Ok(())
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
    drain();
    let hwnd = PANEL.with(|slot| {
        slot.try_borrow().ok().and_then(|slot| {
            slot.as_ref()
                .filter(|panel| LIFETIME.with(|life| life.open_for(panel.hwnd)))
                .map(|panel| panel.hwnd)
        })
    });
    let Some(hwnd) = hwnd else { return false };
    if unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && matches!(message.wp, 13 | 27) {
        if message.lp & (1 << 30) == 0 {
            let focus = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
            let id = if message.wp == 27 {
                CANCEL
            } else if matches!(focus, IMPORT | SAVE | CANCEL | RESET) {
                focus
            } else {
                SAVE
            };
            unsafe { SendMessageW(child(hwnd, id), 0xf5, 0, 0) };
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}
pub(super) fn drain() {
    // A native control can call open/close while command/update holds Panel.
    // Do not destroy its HWND or release resources until that call unwinds.
    if PANEL.with(|slot| slot.try_borrow_mut().is_err()) {
        return;
    }
    let pending = LIFETIME.with(|life| {
        life.drain(|identity| {
            PANEL.with(|slot| {
                let mut slot = slot.try_borrow_mut().map_err(|_| ())?;
                Ok(
                    if slot
                        .as_ref()
                        .is_some_and(|panel| panel.identity() == identity)
                    {
                        slot.take()
                    } else {
                        None
                    },
                )
            })
        })
    });
    if let Some(identity) = pending {
        layout(identity.hwnd, identity.owner);
    }
}

pub(super) fn close_all() {
    LIFETIME.with(settings_lifetime::Lifetime::request_close_current);
    drain();
}

#[cfg(test)]
mod lifetime_tests {
    include!("settings_lifetime_regression.rs");
}
