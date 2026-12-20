//! Ordinary update preferences in an owned native settings window.
//! Native controls keep the system UIA provider and dialog keyboard handling.
//! The unconfigured channel cannot fetch, stage, install or start a process.
use super::playback_settings::theme;
use super::*;
use crate::updates::{Activity, CheckDecision, Mode, OwnerState, Reason, SETTINGS_FILE, Store};
use pianino_neon::appearance::TextScale;
use std::cell::Cell;

#[path = "updates/state.rs"]
mod state;
use state::State;

// Stable native child IDs, also exposed by the system UIA provider.
const MODE: usize = 1001;
const CHECK: usize = 1002;
const APPLY: usize = 1003;
const CANCEL: usize = 1004;
const MANAGER: usize = 1005;
const INSTALL: usize = 1006;
const RESTART: usize = 1007;
const CURRENT: usize = 1011;
const HELP: usize = 1012;
const CHANNEL: usize = 1013;
const OWNER: usize = 1014;
const STATUS: usize = 1015;
const METRIC: u32 = 0x8181;
const WIDTH: i32 = 720;
const HEIGHT: i32 = 568;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const BUTTON: u32 = TAB | 0xb;
const CHANNEL_TEXT: &str =
    "Канал обновлений не настроен.\nПроверка, загрузка и установка сейчас недоступны.";
const PALETTE: theme::Style = theme::Style {
    primary: &[CHECK, APPLY],
    text: &[201, 202, 203, CURRENT, CHANNEL],
    status: STATUS,
    source: HELP,
};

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
    owner_disabled: bool,
    ci: bool,
    state: State,
    font: Handle,
    dpi: u32,
    text_scale: TextScale,
}
impl Drop for Panel {
    fn drop(&mut self) {
        if self.font != 0 {
            // SAFETY: children have released their borrowed font at WM_NCDESTROY.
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
        std::env::var_os("PIANINO_UPDATES_PROFILE")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    } else {
        sc::location().map(|path| path.with_file_name(SETTINGS_FILE))
    }
}

/// Load-only startup policy. CI without an explicit owned profile is temporary.
pub(super) fn defaults(ci: bool) -> Result<Mode, String> {
    match path(ci) {
        Some(path) => Store::new(path)
            .load()
            .map(|snapshot| snapshot.mode())
            .map_err(|error| error.message().to_owned()),
        None if ci => Ok(Mode::default()),
        None => Err("Папка настроек обновлений недоступна.".into()),
    }
}

fn child(hwnd: Handle, id: usize) -> Handle {
    // SAFETY: these IDs belong to this UI thread's top-level settings window.
    unsafe { GetDlgItem(hwnd, id as i32) }
}

fn put(hwnd: Handle, id: usize, text: &str) {
    // SAFETY: SetWindowTextW copies the temporary buffer synchronously.
    unsafe { SetWindowTextW(child(hwnd, id), wide(text).as_ptr()) };
}

impl Panel {
    fn update(&self) {
        put(self.hwnd, CURRENT, &self.state.current_label());
        put(self.hwnd, HELP, self.state.help());
        put(self.hwnd, OWNER, self.state.manager_status().message());
        put(self.hwnd, STATUS, self.state.notice());
        let selected = self.state.draft().map_or(usize::MAX, |mode| mode as usize);
        // Programmatic synchronization is readback of the draft; only real
        // CBN_SELCHANGE and Apply commands can change or publish that draft.
        unsafe {
            SendMessageW(child(self.hwnd, MODE), 0x14e, selected, 0);
            EnableWindow(child(self.hwnd, MODE), i32::from(self.state.editable()));
            EnableWindow(child(self.hwnd, APPLY), i32::from(self.state.can_apply()));
            for id in [MANAGER, INSTALL, RESTART] {
                EnableWindow(child(self.hwnd, id), 0);
            }
        }
        invalidate(self.hwnd);
    }

    fn command(&mut self, id: usize, notification: usize) -> bool {
        if id == CANCEL || id == 2 {
            return true;
        }
        if !matches!(id, MODE | CHECK | APPLY)
            || unsafe { IsWindowEnabled(child(self.hwnd, id)) == 0 }
        {
            return false;
        }
        match (id, notification) {
            (MODE, 1) => {
                let selected = unsafe { SendMessageW(child(self.hwnd, MODE), 0x147, 0, 0) };
                if let Some(mode) = usize::try_from(selected)
                    .ok()
                    .and_then(|index| Mode::ALL.get(index))
                {
                    self.state.select(*mode);
                }
            }
            (CHECK, 0) => {
                self.state.check_now();
            }
            (APPLY, 0) => {
                let selected = path(self.ci);
                self.state.apply(selected.as_deref());
            }
            _ => return false,
        }
        self.update();
        false
    }

    fn metric(&self, key: usize) -> isize {
        match key {
            1 => 1,
            2 => isize::from(self.state.editable()),
            3 => self.state.draft().map_or(-1, |mode| mode as isize),
            4 => self.state.current().map_or(-1, |mode| mode as isize),
            5 => isize::from(self.state.dirty()),
            6 => self.state.saved() as isize,
            7 => self.state.checked() as isize,
            8 => isize::from(self.state.error()),
            9 => self.dpi as isize,
            10 => self.text_scale.percent() as isize,
            11 => match self.state.manager_status() {
                Reason::ChannelUnconfigured => 1,
                Reason::Busy => 2,
                Reason::OwnerAbsent => 3,
                Reason::ManagerUnavailable => 4,
            },
            12 => match self.state.automatic_decision() {
                CheckDecision::NotScheduled => 0,
                CheckDecision::Blocked(Reason::ChannelUnconfigured) => 1,
                CheckDecision::Blocked(_) => -1,
            },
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

fn controls() -> [Control; 16] {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    [
        c(201, "STATIC", "Обновления", 0, [20, 12, 680, 26]),
        c(
            202,
            "STATIC",
            "Pianino Studio 3.18.7 Rust",
            0,
            [20, 44, 680, 22],
        ),
        c(CHANNEL, "STATIC", CHANNEL_TEXT, 0, [20, 74, 680, 44]),
        c(203, "STATIC", "Режим обновлений", 0, [20, 130, 680, 22]),
        c(MODE, "COMBOBOX", "", TAB | 3 | 0x200000, [20, 158, 680, 32]),
        c(HELP, "STATIC", "", 0, [20, 200, 680, 58]),
        c(CURRENT, "STATIC", "", 0, [20, 266, 680, 22]),
        c(
            CHECK,
            "BUTTON",
            "Проверить сейчас",
            BUTTON,
            [20, 304, 220, 36],
        ),
        c(
            204,
            "STATIC",
            "Ручная проверка доступна во всех режимах.",
            0,
            [250, 304, 450, 36],
        ),
        c(OWNER, "STATIC", "", 0, [20, 352, 680, 44]),
        c(
            MANAGER,
            "BUTTON",
            "Открыть мастер…",
            BUTTON,
            [20, 406, 190, 36],
        ),
        c(
            INSTALL,
            "BUTTON",
            "Установить ZIP…",
            BUTTON,
            [222, 406, 190, 36],
        ),
        c(
            RESTART,
            "BUTTON",
            "Перезапустить и обновить",
            BUTTON,
            [424, 406, 276, 36],
        ),
        c(STATUS, "STATIC", "", 0, [20, 452, 680, 50]),
        c(CANCEL, "BUTTON", "Отмена", BUTTON, [402, 516, 136, 36]),
        c(APPLY, "BUTTON", "Применить", BUTTON, [550, 516, 150, 36]),
    ]
}

fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}

fn layout(hwnd: Handle, owner: Handle, text_scale: TextScale) {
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
    let font_height = text_scale.font_height(14).unwrap_or(14) as i32;
    let font = unsafe {
        CreateFontW(
            -scaled(font_height, dpi),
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
        let [x, y, width, mut height] = control.rect.map(|value| scaled(value, dpi));
        // A dropdown-list window includes its expanded list height; the
        // collapsed native control retains the font-derived single-row size.
        if control.id == MODE {
            height += scaled(100, dpi);
        }
        unsafe {
            SendMessageW(
                child(hwnd, control.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
            MoveWindow(child(hwnd, control.id), x, y, width, height, 1);
        }
    }
    let old = PANEL.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |panel| {
            panel.dpi = dpi;
            std::mem::replace(&mut panel.font, font)
        })
    });
    if old != 0 {
        unsafe { DeleteObject(old) };
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 => {
            let close = PANEL.with(|slot| {
                slot.borrow_mut()
                    .as_mut()
                    .is_some_and(|panel| panel.command(wp & 0xffff, wp >> 16))
            });
            if close {
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        0x10 => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        0x82 => {
            // Drop the borrow before focus/enable messages can re-enter Studio.
            let panel = PANEL.with(|slot| slot.borrow_mut().take());
            let owner = panel
                .as_ref()
                .filter(|panel| panel.owner_disabled)
                .map(|panel| panel.owner);
            drop(panel);
            if let Some(owner) = owner {
                unsafe {
                    if IsWindow(owner) != 0 {
                        EnableWindow(owner, 1);
                        SetForegroundWindow(owner);
                        SetFocus(owner);
                    }
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            let parent = PANEL.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|panel| (panel.owner, panel.text_scale))
            });
            if let Some((owner, scale)) = parent {
                layout(hwnd, owner, scale);
            }
            0
        }
        METRIC => PANEL.with(|slot| {
            slot.borrow()
                .as_ref()
                .filter(|panel| panel.ci)
                .map_or(-1, |panel| panel.metric(wp))
        }),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(
    owner: Handle,
    ci: bool,
    text_scale: TextScale,
    activity: Activity,
    owner_state: OwnerState,
) -> Result<(), String> {
    if let Some(hwnd) = PANEL.with(|slot| slot.borrow().as_ref().map(|panel| panel.hwnd)) {
        sync(activity, owner_state);
        unsafe { SetForegroundWindow(hwnd) };
        return Ok(());
    }
    if unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 } {
        return Err("Сначала закройте другое окно настроек.".into());
    }
    let state = State::new(path(ci), activity, owner_state);
    let class = wide("Pianino.Neon.Updates");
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
            return Err("Не удалось зарегистрировать окно обновлений.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Обновления").as_ptr(),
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
        return Err("Не удалось открыть окно обновлений.".into());
    }
    PANEL.with(|slot| {
        slot.replace(Some(Panel {
            hwnd,
            owner,
            owner_disabled: false,
            ci,
            state,
            font: 0,
            dpi: 96,
            text_scale,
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
            return Err("Не удалось создать элементы окна обновлений.".into());
        }
    }
    for mode in Mode::ALL {
        if unsafe {
            SendMessageW(
                child(hwnd, MODE),
                0x143,
                0,
                wide(mode.label()).as_ptr() as isize,
            )
        } < 0
        {
            unsafe { DestroyWindow(hwnd) };
            return Err("Не удалось заполнить режимы обновлений.".into());
        }
    }
    theme::refresh(hwnd);
    layout(hwnd, owner, text_scale);
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow().as_ref() {
            panel.update();
        }
    });
    let focus = PANEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        let panel = slot.as_mut().expect("new updates panel");
        panel.owner_disabled = true;
        if panel.state.editable() { MODE } else { CHECK }
    });
    unsafe {
        EnableWindow(owner, 0);
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, focus));
    }
    Ok(())
}

pub(super) fn sync(activity: Activity, owner: OwnerState) {
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow_mut().as_mut()
            && panel.state.sync(activity, owner)
        {
            panel.update();
        }
    });
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
    let hwnd = PANEL.with(|slot| slot.borrow().as_ref().map(|panel| panel.hwnd));
    let Some(hwnd) = hwnd else { return false };
    if unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && matches!(message.wp, 13 | 27) {
        // Let the native dropdown close itself before Escape closes the page.
        if unsafe { SendMessageW(child(hwnd, MODE), 0x157, 0, 0) != 0 } {
            return unsafe { IsDialogMessageW(hwnd, message) != 0 };
        }
        if message.lp & (1 << 30) == 0 {
            let focus = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
            let id = if message.wp == 27 {
                Some(CANCEL)
            } else if matches!(focus, CHECK | APPLY | CANCEL) {
                Some(focus)
            } else {
                None
            };
            if let Some(id) = id
                && unsafe { IsWindowEnabled(child(hwnd, id)) != 0 }
            {
                unsafe { SendMessageW(child(hwnd, id), 0xf5, 0, 0) };
            }
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}

pub(super) fn close_all() {
    let hwnd = PANEL.with(|slot| slot.borrow().as_ref().map(|panel| panel.hwnd));
    if let Some(hwnd) = hwnd {
        unsafe { DestroyWindow(hwnd) };
    }
}
