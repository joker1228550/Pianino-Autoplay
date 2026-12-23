//! Explicit repeat preference for the next ordinary Studio listening session.
//! Native BUTTON state, keyboard navigation and the system UIA provider stay intact.
use super::*;
use crate::playback_settings::{self as model, Editor, Settings, Store};
use std::cell::Cell;
pub(super) mod theme;

const PALETTE: theme::Style = theme::Style {
    primary: &[IMPORT, SAVE],
    text: &[201, LOOP, CURRENT],
    status: STATUS,
    source: SOURCE,
};

const LOOP: usize = 1001;
const IMPORT: usize = 1003;
const SAVE: usize = 1004;
const CANCEL: usize = 1005;
const RESET: usize = 1006;
const CURRENT: usize = 1011;
const LEGACY: usize = 1013;
const STATUS: usize = 1015;
const SOURCE: usize = 1016;
const METRIC: u32 = 0x817d;
const WIDTH: i32 = 680;
const HEIGHT: i32 = 430;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const BUTTON: u32 = TAB | 0xb;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn EnableWindow(hwnd: Handle, value: i32) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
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
            // SAFETY: WM_NCDESTROY runs after every child has released its font.
            unsafe { DeleteObject(self.font) };
        }
    }
}
thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

fn path(ci: bool) -> Option<PathBuf> {
    if ci {
        std::env::var_os("PIANINO_PLAYBACK_PROFILE")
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
        None => Err("Папка параметров прослушивания недоступна."),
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
    fn update(&self) {
        let hwnd = self.hwnd;
        let mut import = false;
        if let Ok(editor) = &self.editor {
            put(hwnd, CURRENT, editor.current.settings.loop_label());
            check(hwnd, LOOP, editor.draft.loop_enabled);
            if let Some(legacy) = &editor.legacy {
                put(hwnd, LEGACY, legacy.loop_label());
                put(
                    hwnd,
                    SOURCE,
                    &format!(
                        "Прежний профиль {}{} · повтор ещё требует вашего выбора",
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
                put(hwnd, LEGACY, "Нет доступного предложения");
                put(
                    hwnd,
                    SOURCE,
                    "Прежнее значение доступно в проверенной перенесённой копии профиля.",
                );
            }
        } else {
            for id in [CURRENT, LEGACY] {
                put(hwnd, id, "Недоступно");
            }
            put(
                hwnd,
                SOURCE,
                "Исходный файл оставлен без изменений. Для повторной проверки закройте и откройте панель.",
            );
        }
        for id in [LOOP, RESET, SAVE] {
            unsafe { EnableWindow(child(hwnd, id), i32::from(self.editor.is_ok())) };
        }
        unsafe { EnableWindow(child(hwnd, IMPORT), i32::from(import)) };
        put(hwnd, STATUS, &self.notice);
        invalidate(hwnd);
    }
    fn command(&mut self, id: usize) -> bool {
        if matches!(id, CANCEL | 2) {
            return true;
        }
        let result = match &mut self.editor {
            Ok(editor) => match id {
                LOOP => {
                    editor.set_loop_enabled(checked(self.hwnd, LOOP));
                    Ok(())
                }
                RESET => {
                    editor.reset();
                    Ok(())
                }
                IMPORT => editor.import(),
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
            3 => editor.map_or(-1, |editor| isize::from(editor.draft.loop_enabled)),
            4 => editor.map_or(-1, |editor| {
                isize::from(editor.current.settings.loop_enabled)
            }),
            5 => isize::from(editor.is_some_and(Editor::dirty)),
            6 => isize::from(editor.is_some_and(|editor| {
                editor.legacy.as_ref().is_some_and(model::Legacy::available)
            })),
            7 => isize::from(editor.is_some_and(|editor| editor.from_legacy)),
            8 => self.saved as isize,
            9 => isize::from(self.error),
            10 => self.dpi as isize,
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
fn controls() -> [Control; 17] {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    [
        c(201, "STATIC", "Повтор прослушивания", 0, [20, 12, 640, 26]),
        c(
            202,
            "STATIC",
            "Для обычной композиции или выбранного фрагмента студии.\nВыбор действует при следующем запуске прослушивания.",
            0,
            [20, 44, 640, 34],
        ),
        c(203, "STATIC", "Параметр", 0, [20, 86, 208, 22]),
        c(204, "STATIC", "Сохранённое значение", 0, [238, 86, 192, 22]),
        c(205, "STATIC", "Прежнее предложение", 0, [440, 86, 220, 22]),
        c(206, "STATIC", "Повтор прослушивания", 0, [20, 116, 208, 38]),
        c(CURRENT, "STATIC", "", 0, [238, 116, 192, 38]),
        c(LEGACY, "STATIC", "", 0, [440, 116, 220, 38]),
        c(
            207,
            "STATIC",
            "Черновик следующего прослушивания",
            0,
            [20, 166, 640, 22],
        ),
        c(
            LOOP,
            "BUTTON",
            "Повтор прослушивания",
            TAB | 3,
            [20, 196, 640, 28],
        ),
        c(
            208,
            "STATIC",
            "Очередь и тренировки управляют своим повтором.\nСохранение настройки не запускает воспроизведение.",
            0,
            [20, 234, 640, 34],
        ),
        c(SOURCE, "STATIC", "", 0, [20, 278, 640, 32]),
        c(RESET, "BUTTON", "Сбросить", BUTTON, [20, 320, 122, 38]),
        c(
            IMPORT,
            "BUTTON",
            "Прежнее → черновик",
            BUTTON,
            [154, 320, 190, 38],
        ),
        c(CANCEL, "BUTTON", "Отмена", BUTTON, [356, 320, 134, 38]),
        c(SAVE, "BUTTON", "Сохранить", BUTTON, [502, 320, 158, 38]),
        c(STATUS, "STATIC", "", 0, [20, 372, 640, 48]),
    ]
}

fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}
fn layout(hwnd: Handle, owner: Handle) {
    let Some(_layout) = modal_owner::LayoutGuard::enter() else {
        return;
    };
    if !PANEL.with(|slot| {
        slot.try_borrow_mut()
            .is_ok_and(|slot| slot.as_ref().is_some_and(|p| p.hwnd == hwnd))
    }) {
        return;
    }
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
    let swapped = PANEL.with(|slot| {
        slot.try_borrow_mut().ok().and_then(|mut slot| {
            let panel = slot.as_mut().filter(|panel| panel.hwnd == hwnd)?;
            panel.dpi = dpi;
            Some(std::mem::replace(&mut panel.font, font))
        })
    });
    let Some(old) = swapped else {
        if font != 0 {
            unsafe { DeleteObject(font) };
        }
        return;
    };
    // Ownership was installed before assigning the font to child windows.
    // Keep the previous font alive until all child references are replaced.
    for control in controls() {
        let [x, y, w, h] = control.rect.map(|value| scaled(value, dpi));
        unsafe {
            MoveWindow(child(hwnd, control.id), x, y, w, h, 1);
            SendMessageW(
                child(hwnd, control.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
        }
    }
    if old != 0 {
        unsafe { DeleteObject(old) };
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 if wp >> 16 == 0 => {
            let close = PANEL.with(|slot| {
                modal_owner::open_for(hwnd)
                    && slot.try_borrow_mut().is_ok_and(|mut slot| {
                        slot.as_mut()
                            .filter(|p| p.hwnd == hwnd)
                            .is_some_and(|panel| panel.command(wp & 0xffff))
                    })
            });
            if close {
                modal_owner::request(hwnd);
            }
            0
        }
        0x10 => {
            modal_owner::request(hwnd);
            0
        }
        2 => {
            if modal_owner::owns(hwnd) {
                accessibility::release_window_map(hwnd);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x82 => {
            // Normal destruction was queued on the outer pump. Creation
            // failure and shutdown do not hold the command's Panel borrow.
            let panel = PANEL.with(|slot| {
                let Ok(mut slot) = slot.try_borrow_mut() else {
                    return None;
                };
                if slot.as_ref().is_some_and(|p| p.hwnd == hwnd) {
                    slot.take()
                } else {
                    None
                }
            });
            drop(panel);
            modal_owner::detached(hwnd);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            let owner = PANEL.with(|slot| {
                slot.try_borrow_mut().ok().and_then(|slot| {
                    slot.as_ref()
                        .filter(|p| p.hwnd == hwnd)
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
    if let Some(hwnd) = PANEL.with(|slot| slot.borrow().as_ref().map(|panel| panel.hwnd)) {
        unsafe { SetForegroundWindow(hwnd) };
        return Ok(());
    }
    // The caller guards busy playback. Owning modal input keeps a new Start
    // from racing a settings edit; no playback state is changed by this panel.
    if unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 } {
        return Err("Сначала закройте другое окно настроек.".into());
    }
    let editor = path(ci)
        .ok_or("Папка параметров прослушивания недоступна.")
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
    let class = wide("Pianino.Neon.Playback.Settings");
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
            return Err("Не удалось зарегистрировать панель повтора прослушивания.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Повтор прослушивания").as_ptr(),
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
        return Err("Не удалось открыть панель повтора прослушивания.".into());
    }
    PANEL.with(|slot| {
        slot.replace(Some(Panel {
            hwnd,
            owner,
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
            return Err("Не удалось создать элементы повтора прослушивания.".into());
        }
    }
    theme::refresh(hwnd);
    layout(hwnd, owner);
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow().as_ref() {
            panel.update();
        }
    });
    if !modal_owner::claim(owner, hwnd) {
        unsafe { DestroyWindow(hwnd) };
        return Err("Сначала закройте другое окно настроек.".into());
    }
    let focus = PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().expect("new playback settings panel");
        if panel.editor.is_ok() { LOOP } else { CANCEL }
    });
    unsafe {
        EnableWindow(owner, 0);
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, focus));
    }
    Ok(())
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
    let hwnd = PANEL.with(|slot| slot.borrow().as_ref().map(|panel| panel.hwnd));
    let Some(hwnd) = hwnd else { return false };
    if unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && matches!(message.wp, 13 | 27) {
        if message.lp & (1 << 30) == 0 {
            let focus = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
            let id = if message.wp == 27 {
                CANCEL
            } else if matches!(focus, RESET | IMPORT | SAVE | CANCEL) {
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
pub(super) fn reap(hwnd: Handle) {
    PANEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_some_and(|p| p.hwnd == hwnd) {
            slot.take();
        }
    });
}

pub(super) fn close_all() {
    let hwnd = PANEL.with(|slot| slot.borrow().as_ref().map(|panel| panel.hwnd));
    if let Some(hwnd) = hwnd {
        unsafe { DestroyWindow(hwnd) };
    }
}
