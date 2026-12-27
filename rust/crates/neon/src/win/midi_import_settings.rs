//! Reviewed defaults for a future MIDI arrangement, never the open document.
//! Native controls retain ordinary keyboard navigation and accessible roles.
use super::*;
use crate::midi_import_settings::{self as model, Editor, Settings, Store};
use std::cell::Cell;
mod theme;

const MODE: usize = 1001;
const OCTAVE: usize = 1002;
const IMPORT: usize = 1003;
const SAVE: usize = 1004;
const CANCEL: usize = 1005;
const RESET: usize = 1006;
const CURRENT_MODE: usize = 1011;
const CURRENT_OCTAVE: usize = 1012;
const LEGACY_MODE: usize = 1013;
const LEGACY_OCTAVE: usize = 1014;
const STATUS: usize = 1015;
const SOURCE: usize = 1016;
const METRIC: u32 = 0x817b;
const WIDTH: i32 = 680;
const HEIGHT: i32 = 490;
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
        std::env::var_os("PIANINO_MIDI_IMPORT_PROFILE")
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
        None => Err("Папка параметров импорта MIDI недоступна."),
    }
}
fn child(hwnd: Handle, id: usize) -> Handle {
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
impl Panel {
    fn identity(&self) -> settings_lifetime::Identity {
        settings_lifetime::Identity {
            hwnd: self.hwnd,
            owner: self.owner,
            serial: self.serial,
        }
    }
    fn update(&self) {
        let hwnd = self.hwnd;
        let mut import = false;
        if let Ok(editor) = &self.editor {
            put(hwnd, CURRENT_MODE, editor.current.settings.mode_label());
            put(hwnd, CURRENT_OCTAVE, editor.current.settings.octave_label());
            check(hwnd, MODE, editor.draft.automatic);
            unsafe {
                SendMessageW(
                    child(hwnd, OCTAVE),
                    0x14e,
                    (editor.draft.octave + 3) as usize,
                    0,
                )
            };
            if let Some(legacy) = &editor.legacy {
                put(hwnd, LEGACY_MODE, legacy.mode_label());
                put(hwnd, LEGACY_OCTAVE, legacy.octave_label());
                put(
                    hwnd,
                    SOURCE,
                    &format!(
                        "Прежний профиль {}{} · значения ещё требуют вашего выбора",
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
                put(hwnd, LEGACY_MODE, "Нет доступного предложения");
                put(hwnd, LEGACY_OCTAVE, "Нет доступного предложения");
                put(
                    hwnd,
                    SOURCE,
                    "Прежние значения доступны в проверенной перенесённой копии профиля.",
                );
            }
        } else {
            for id in [CURRENT_MODE, CURRENT_OCTAVE, LEGACY_MODE, LEGACY_OCTAVE] {
                put(hwnd, id, "Недоступно");
            }
            put(
                hwnd,
                SOURCE,
                "Исходный файл оставлен без изменений. Для повторной проверки закройте и откройте панель.",
            );
        }
        for id in [MODE, RESET, SAVE] {
            unsafe { EnableWindow(child(hwnd, id), i32::from(self.editor.is_ok())) };
        }
        unsafe {
            EnableWindow(child(hwnd, IMPORT), i32::from(import));
            EnableWindow(
                child(hwnd, OCTAVE),
                i32::from(
                    self.editor
                        .as_ref()
                        .is_ok_and(|editor| !editor.draft.automatic),
                ),
            );
        };
        put(hwnd, STATUS, &self.notice);
        invalidate(hwnd);
    }
    fn command(&mut self, id: usize) -> bool {
        if matches!(id, CANCEL | 2) {
            return true;
        }
        let result = match &mut self.editor {
            Ok(editor) => match id {
                MODE | OCTAVE => {
                    editor.draft.automatic = checked(self.hwnd, MODE);
                    let selected = unsafe { SendMessageW(child(self.hwnd, OCTAVE), 0x147, 0, 0) };
                    if (0..=6).contains(&selected) {
                        editor.draft.octave = selected as i8 - 3;
                    }
                    editor.notice =
                        "Черновик изменён. Запись произойдёт только после «Сохранить».".into();
                    Ok(())
                }
                IMPORT => editor.import(),
                RESET => {
                    editor.reset();
                    Ok(())
                }
                SAVE | 1 => path(self.ci)
                    .ok_or("Выбранный профиль недоступен.")
                    .and_then(|path| {
                        editor.save(&path)?;
                        self.saved += 1;
                        Ok(())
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
        self.update();
        false
    }
    fn metric(&self, key: usize) -> isize {
        let editor = self.editor.as_ref().ok();
        match key {
            1 => 1,
            2 => isize::from(editor.is_some()),
            3 => editor.map_or(-1, |editor| isize::from(editor.draft.automatic)),
            4 => editor.map_or(-1, |editor| isize::from(editor.draft.octave)),
            5 => editor.map_or(-1, |editor| isize::from(editor.current.settings.automatic)),
            6 => editor.map_or(-1, |editor| isize::from(editor.current.settings.octave)),
            7 => isize::from(editor.is_some_and(|editor| {
                editor.legacy.as_ref().is_some_and(model::Legacy::available)
            })),
            8 => isize::from(editor.is_some_and(|editor| editor.from_legacy)),
            9 => self.saved as isize,
            10 => isize::from(self.error),
            11 => self.dpi as isize,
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
fn controls() -> [Control; 22] {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    [
        c(
            201,
            "STATIC",
            "Октава новой аранжировки MIDI",
            0,
            [20, 12, 640, 26],
        ),
        c(
            202,
            "STATIC",
            "Перенос меняет рабочее прослушивание нового MIDI. Оригинал остаётся без переноса; открытая композиция не меняется.",
            0,
            [20, 44, 640, 52],
        ),
        c(203, "STATIC", "Параметр", 0, [20, 104, 208, 22]),
        c(204, "STATIC", "Текущее значение", 0, [238, 104, 192, 22]),
        c(205, "STATIC", "Прежнее значение", 0, [440, 104, 220, 22]),
        c(206, "STATIC", "Выбор октавы", 0, [20, 134, 208, 28]),
        c(CURRENT_MODE, "STATIC", "", 0, [238, 134, 192, 28]),
        c(LEGACY_MODE, "STATIC", "", 0, [440, 134, 220, 28]),
        c(207, "STATIC", "Ручной перенос", 0, [20, 172, 208, 38]),
        c(CURRENT_OCTAVE, "STATIC", "", 0, [238, 172, 192, 38]),
        c(LEGACY_OCTAVE, "STATIC", "", 0, [440, 172, 220, 38]),
        c(
            208,
            "STATIC",
            "Черновик следующего импорта",
            0,
            [20, 220, 640, 22],
        ),
        c(
            MODE,
            "BUTTON",
            "Подбирать октаву автоматически",
            TAB | 3,
            [20, 248, 304, 28],
        ),
        c(209, "STATIC", "Ручной перенос:", 0, [340, 250, 150, 24]),
        c(
            OCTAVE,
            "COMBOBOX",
            "Ручной перенос",
            TAB | 3 | 0x200000,
            [500, 246, 160, 220],
        ),
        c(SOURCE, "STATIC", "", 0, [20, 286, 640, 38]),
        c(
            IMPORT,
            "BUTTON",
            "Прежние → черновик",
            BUTTON,
            [20, 334, 218, 38],
        ),
        c(RESET, "BUTTON", "Сбросить", BUTTON, [250, 334, 118, 38]),
        c(CANCEL, "BUTTON", "Отмена", BUTTON, [380, 334, 118, 38]),
        c(SAVE, "BUTTON", "Сохранить", BUTTON, [510, 334, 150, 38]),
        c(STATUS, "STATIC", "", 0, [20, 388, 640, 48]),
        c(
            210,
            "STATIC",
            "Автовыбор учитывает мелодические дорожки. Канал ударных остаётся без переноса.",
            0,
            [20, 444, 640, 34],
        ),
    ]
}
fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}
fn layout(hwnd: Handle, owner: Handle) {
    let Some(_layout) = modal_owner::LayoutGuard::enter() else {
        return;
    };
    // Reentrant DPI messages during a command must not take a second Panel
    // borrow or select a font that cannot subsequently be adopted.
    let identity = PANEL.with(|slot| {
        slot.try_borrow_mut().ok().and_then(|slot| {
            slot.as_ref()
                .filter(|panel| panel.hwnd == hwnd && panel.owner == owner)
                .map(Panel::identity)
        })
    });
    let Some(identity) = identity.filter(|identity| LIFETIME.with(|life| life.live(*identity)))
    else {
        return;
    };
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
    if let Some(value) = theme::message(hwnd, msg, wp, lp) {
        return value;
    }
    match msg {
        0x111 if wp >> 16 == 0 || (wp >> 16 == 1 && wp & 0xffff == OCTAVE) => {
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
            let owner = PANEL.with(|slot| {
                slot.try_borrow_mut().ok().and_then(|slot| {
                    slot.as_ref()
                        .filter(|panel| panel.hwnd == hwnd)
                        .map(|panel| panel.owner)
                })
            });
            if let Some(owner) = owner {
                layout(hwnd, owner);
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
    if !LIFETIME.with(settings_lifetime::Lifetime::can_open) {
        return Err("Дождитесь закрытия предыдущего окна настроек.".into());
    }
    let editor = path(ci)
        .ok_or("Папка параметров импорта MIDI недоступна.")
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
    let class = wide("Pianino.Neon.Midi.Import.Settings");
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
            return Err("Не удалось зарегистрировать панель импорта MIDI.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Импорт MIDI").as_ptr(),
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
        return Err("Не удалось открыть панель импорта MIDI.".into());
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
            return Err("Не удалось создать элементы параметров импорта MIDI.".into());
        }
    }
    for octave in -3..=3 {
        let label = Settings {
            automatic: false,
            octave,
        }
        .octave_label();
        unsafe { SendMessageW(child(hwnd, OCTAVE), 0x143, 0, wide(label).as_ptr() as isize) };
    }
    theme::refresh(hwnd);
    layout(hwnd, owner);
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow().as_ref() {
            panel.update();
        }
    });
    unsafe {
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, MODE));
    }
    Ok(())
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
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
    if message.msg == 0x100
        && matches!(message.wp, 13 | 27)
        && unsafe { GetDlgCtrlID(GetFocus()) } as usize == OCTAVE
        && unsafe { SendMessageW(child(hwnd, OCTAVE), 0x157, 0, 0) } != 0
    {
        return unsafe { IsDialogMessageW(hwnd, message) != 0 };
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
    LIFETIME.with(|life| {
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
        });
    });
}

pub(super) fn close_all() {
    LIFETIME.with(settings_lifetime::Lifetime::request_close_current);
    drain();
}

#[cfg(test)]
mod lifetime_regression {
    include!("settings_lifetime_regression.rs");
}
