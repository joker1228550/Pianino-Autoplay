//! Ordinary update preferences in an owned native settings window.
//! Native controls keep the system UIA provider and dialog keyboard handling.
//! The unconfigured channel cannot fetch, stage, install or start a process.
use super::playback_settings::theme;
use super::*;
use crate::updates::{
    Activity, CheckDecision, ManagerStatus, Mode, OwnerState, Reason, SETTINGS_FILE, Store,
};
use pianino_neon::appearance::TextScale;
use std::cell::Cell;

#[path = "updates/state.rs"]
mod state;
use state::State;
#[cfg(test)]
mod lifetime_tests;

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
pub(super) const OWNER_COMMAND: u32 = 0x8182;
const WIDTH: i32 = 720;
const HEIGHT: i32 = 568;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const BUTTON: u32 = TAB | 0xb;
const CHANNEL_TEXT: &str =
    "Канал обновлений не настроен.\nПроверка, загрузка и установка сейчас недоступны.";
const ATTACHED_CHANNEL_TEXT: &str =
    "Канал обновлений не настроен.\nПроверка и загрузка из сети сейчас недоступны.";
const PALETTE: theme::Style = theme::Style {
    primary: &[CHECK, APPLY],
    text: &[201, 202, 203, CURRENT, CHANNEL],
    status: STATUS,
    source: HELP,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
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
    serial: usize,
    owner_disabled: bool,
    ci: bool,
    state: State,
    font: Handle,
    dpi: u32,
    text_scale: TextScale,
    request: Option<(OwnerRequest, bool)>,
    channel: update_owner::ChannelView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OwnerAction {
    ShowManager,
    Restart,
    Check,
    Download,
    CancelChannel,
    RestartChannel,
}

impl OwnerAction {
    pub(super) const fn is_channel(self) -> bool {
        matches!(
            self,
            Self::Check | Self::Download | Self::CancelChannel | Self::RestartChannel
        )
    }

    pub(super) const fn is_restart(self) -> bool {
        matches!(self, Self::Restart | Self::RestartChannel)
    }
}

/// An action queued by this exact page instance. An arbitrary posted message
/// cannot create consent, and closing/reopening the page invalidates it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OwnerRequest {
    id: u64,
    pub(super) action: OwnerAction,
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
    static NEXT_REQUEST: Cell<u64> = const { Cell::new(0) };
    static NEXT_SERIAL: Cell<usize> = const { Cell::new(0) };
    static IDENTITY: Cell<Option<Identity>> = const { Cell::new(None) };
    static CLOSING: Cell<Option<Identity>> = const { Cell::new(None) };
    static RETIRED: Cell<Option<Identity>> = const { Cell::new(None) };
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    static LAYOUT_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static LAYOUT_PENDING: Cell<Option<Identity>> = const { Cell::new(None) };
    static OPENING: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
}

struct DrainGuard;
impl Drop for DrainGuard {
    fn drop(&mut self) {
        DRAINING.set(false);
    }
}

struct LayoutGuard;
impl Drop for LayoutGuard {
    fn drop(&mut self) {
        LAYOUT_ACTIVE.set(false);
    }
}

struct OpenGuard;
impl Drop for OpenGuard {
    fn drop(&mut self) {
        OPENING.set(false);
    }
}

/// Keep both the old and replacement font alive while synchronous control
/// messages can still refer to them. Forced native destruction only retires
/// the page; the outer pump releases its font after this guard has unwound.
struct Font(Handle);
impl Drop for Font {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { DeleteObject(self.0) };
        }
    }
}

fn live(identity: Identity) -> bool {
    IDENTITY.get() == Some(identity)
        && RETIRED.get() != Some(identity)
        && unsafe { IsWindow(identity.hwnd) != 0 }
}

fn accepts(hwnd: Handle) -> bool {
    IDENTITY.get().is_some_and(|identity| {
        identity.hwnd == hwnd && live(identity) && CLOSING.get() != Some(identity)
    })
}

fn request_close(hwnd: Handle) {
    if let Some(identity) = IDENTITY.get().filter(|identity| identity.hwnd == hwnd) {
        CLOSING.set(Some(identity));
        // No native callback destroys its own controls. The normal pump
        // drains even if the wake cannot be posted.
        unsafe { PostMessageW(identity.owner, modal_owner::WAKE, 0, 0) };
    }
}

fn destroy_queued(identity: Identity) {
    if !live(identity) {
        return;
    }
    let unborrowed = PANEL.with(|slot| {
        slot.try_borrow_mut().is_ok_and(|slot| {
            slot.as_ref()
                .is_some_and(|panel| panel.identity() == identity)
        })
    });
    if unborrowed {
        unsafe { DestroyWindow(identity.hwnd) };
    }
}

pub(super) fn drain() {
    if LAYOUT_ACTIVE.get() || DRAINING.replace(true) {
        return;
    }
    let _guard = DrainGuard;
    if let Some(identity) = CLOSING.get() {
        destroy_queued(identity);
    }
    let Some(retired) = RETIRED.get() else {
        if let Some(identity) = LAYOUT_PENDING.get() {
            let context = PANEL.with(|slot| {
                slot.try_borrow_mut().ok().and_then(|slot| {
                    slot.as_ref()
                        .filter(|panel| panel.identity() == identity && accepts(panel.hwnd))
                        .map(|panel| (panel.owner, panel.text_scale))
                })
            });
            if let Some((owner, scale)) = context {
                // Replay the latest DPI after the original callback. The
                // layout reads current monitor metrics instead of stale lParam.
                LAYOUT_PENDING.set(None);
                layout(identity.hwnd, owner, scale);
            }
        }
        return;
    };
    let taken = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        Some(
            if slot
                .as_ref()
                .is_some_and(|panel| panel.identity() == retired)
            {
                slot.take()
            } else {
                None
            },
        )
    });
    let Some(panel) = taken else {
        return;
    };
    RETIRED.set(None);
    if IDENTITY.get() == Some(retired) {
        IDENTITY.set(None);
    }
    if CLOSING.get() == Some(retired) {
        CLOSING.set(None);
    }
    if LAYOUT_PENDING.get() == Some(retired) {
        LAYOUT_PENDING.set(None);
    }
    let owner = panel
        .as_ref()
        .filter(|panel| panel.owner_disabled)
        .map(|panel| panel.owner);
    // Release the owned font and retire pending consent before restoring
    // owner input. No PANEL borrow remains during focus/enable callbacks.
    drop(panel);
    if let Some(owner) = owner
        && unsafe { IsWindow(owner) != 0 }
    {
        unsafe {
            EnableWindow(owner, 1);
            SetForegroundWindow(owner);
            SetFocus(owner);
        }
    }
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

pub(super) fn saved_policy(
    ci: bool,
) -> Result<crate::update_owner::channel::PersistedPolicy, String> {
    match path(ci) {
        Some(path) => Store::new(path)
            .load()
            .map(|snapshot| snapshot.policy())
            .map_err(|error| error.message().to_owned()),
        None if ci => Ok(crate::update_owner::channel::PersistedPolicy::default()),
        None => Err("Папка настроек обновлений недоступна.".into()),
    }
}

fn child(hwnd: Handle, id: usize) -> Handle {
    if !IDENTITY
        .get()
        .is_some_and(|identity| identity.hwnd == hwnd && live(identity))
    {
        return 0;
    }
    // SAFETY: these IDs belong to this UI thread's top-level settings window.
    unsafe { GetDlgItem(hwnd, id as i32) }
}

fn put(hwnd: Handle, id: usize, text: &str) {
    // SAFETY: SetWindowTextW copies the temporary buffer synchronously.
    unsafe { SetWindowTextW(child(hwnd, id), wide(text).as_ptr()) };
}

impl Panel {
    fn identity(&self) -> Identity {
        Identity {
            hwnd: self.hwnd,
            owner: self.owner,
            serial: self.serial,
        }
    }

    fn update(&self) {
        put(self.hwnd, CURRENT, &self.state.current_label());
        put(self.hwnd, HELP, self.state.help());
        let manager = self.state.manager_status();
        put(
            self.hwnd,
            OWNER,
            if manager.can_show() && self.channel.staged() {
                ManagerStatus::Available { prepared: true }.message()
            } else {
                manager.message()
            },
        );
        let channel_caption = self.channel.caption();
        put(
            self.hwnd,
            CHANNEL,
            if self.channel.configured || self.channel.negotiating || self.channel.failed {
                &channel_caption
            } else if manager.can_show() {
                ATTACHED_CHANNEL_TEXT
            } else {
                CHANNEL_TEXT
            },
        );
        put(self.hwnd, STATUS, self.state.notice());
        put(
            self.hwnd,
            CHECK,
            if self.channel.cancellable {
                if self.channel.busy {
                    "Отменить запрос"
                } else {
                    "Отменить обновление"
                }
            } else {
                "Проверить сейчас"
            },
        );
        put(
            self.hwnd,
            INSTALL,
            if self.channel.configured {
                "Загрузить обновление"
            } else {
                "Установить ZIP…"
            },
        );
        let selected = self.state.draft().map_or(usize::MAX, |mode| mode as usize);
        // Programmatic synchronization is readback of the draft; only real
        // CBN_SELCHANGE and Apply commands can change or publish that draft.
        unsafe {
            SendMessageW(child(self.hwnd, MODE), 0x14e, selected, 0);
            EnableWindow(child(self.hwnd, MODE), i32::from(self.state.editable()));
            EnableWindow(
                child(self.hwnd, APPLY),
                i32::from(
                    self.state.can_apply()
                        && !self.channel.returning
                        && !self
                            .request
                            .is_some_and(|(request, _)| request.action.is_restart()),
                ),
            );
            EnableWindow(
                child(self.hwnd, CHECK),
                i32::from(
                    self.channel.cancellable
                        || (!self.channel.busy
                            && !self.channel.returning
                            && self.request.is_none()),
                ),
            );
            EnableWindow(
                child(self.hwnd, MANAGER),
                i32::from(self.request.is_none() && manager.can_show()),
            );
            EnableWindow(
                child(self.hwnd, RESTART),
                i32::from(
                    self.request.is_none()
                        && (manager.can_restart() || (manager.can_show() && self.channel.staged())),
                ),
            );
            // Selecting a new local ZIP while Studio owns the installation is
            // a separate operation. The existing verified offer may be used.
            EnableWindow(
                child(self.hwnd, INSTALL),
                i32::from(self.request.is_none() && manager.can_show() && self.channel.available()),
            );
        }
        if live(self.identity()) {
            invalidate(self.hwnd);
        }
    }

    fn command(&mut self, id: usize, notification: usize) -> bool {
        if id == CANCEL || id == 2 {
            return true;
        }
        if !matches!(id, MODE | CHECK | APPLY | MANAGER | INSTALL | RESTART)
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
                    let before = self.state.draft();
                    self.state.select(*mode);
                    if self.state.draft() != before
                        && self
                            .request
                            .is_some_and(|(request, _)| request.action.is_restart())
                    {
                        // Retire consent permanently, including a quick change
                        // back to the old mode before the owner replies.
                        self.request = None;
                        self.state
                            .owner_notice("Запрос обновления отменён: выбранный режим изменился.");
                    }
                }
            }
            (CHECK, 0) => {
                if self.channel.cancellable {
                    self.queue(OwnerAction::CancelChannel);
                } else if self.state.check_now() == CheckDecision::RequestOwner {
                    self.queue(OwnerAction::Check);
                }
            }
            (APPLY, 0) => {
                let selected = path(self.ci);
                if self.state.apply(selected.as_deref())
                    && let Some(policy) = self.state.policy()
                {
                    update_owner::policy_saved(policy);
                    if self
                        .request
                        .is_some_and(|(request, _)| request.action.is_channel())
                    {
                        self.request = None;
                    }
                }
            }
            (MANAGER | INSTALL | RESTART, 0) => {
                if id == RESTART && self.state.dirty() {
                    self.state.owner_notice(
                        "Сначала примените выбранный режим обновлений или отмените изменения.",
                    );
                } else if self.request.is_none() {
                    self.queue(if id == MANAGER {
                        OwnerAction::ShowManager
                    } else if id == INSTALL {
                        OwnerAction::Download
                    } else if self.channel.staged() {
                        OwnerAction::RestartChannel
                    } else {
                        OwnerAction::Restart
                    });
                }
            }
            _ => return false,
        }
        self.update();
        false
    }

    fn queue(&mut self, action: OwnerAction) {
        if self.request.is_some() && action != OwnerAction::CancelChannel {
            return;
        }
        let next = NEXT_REQUEST.with(|value| {
            let next = value.get().checked_add(1)?;
            value.set(next);
            Some(next)
        });
        if let Some(next) = next {
            self.request = Some((OwnerRequest { id: next, action }, false));
            if unsafe { PostMessageW(self.owner, OWNER_COMMAND, 0, 0) } == 0 {
                self.request = None;
                self.state
                    .owner_notice("Не удалось передать запрос мастеру. Повторите действие.");
            } else {
                self.state.owner_notice("Ожидаем ответ связанного мастера…");
            }
        }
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
                ManagerStatus::Blocked(Reason::ChannelUnconfigured) => 1,
                ManagerStatus::Blocked(Reason::Busy) => 2,
                ManagerStatus::Blocked(Reason::OwnerAbsent) => 3,
                ManagerStatus::Blocked(Reason::ManagerUnavailable) => 4,
                ManagerStatus::Available { prepared: false } => 5,
                ManagerStatus::Available { prepared: true } => 6,
            },
            12 => match self.state.automatic_decision() {
                CheckDecision::NotScheduled => 0,
                CheckDecision::Blocked(Reason::ChannelUnconfigured) => 1,
                CheckDecision::Blocked(_) => -1,
                CheckDecision::RequestOwner => 2,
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
    let Some(identity) = IDENTITY
        .get()
        .filter(|identity| identity.hwnd == hwnd && identity.owner == owner && accepts(hwnd))
    else {
        return;
    };
    if LAYOUT_ACTIVE.replace(true) {
        return;
    }
    let _layout = LayoutGuard;
    if !PANEL.with(|slot| slot.try_borrow_mut().is_ok()) {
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
    let font_height = text_scale.font_height(14).unwrap_or(14) as i32;
    if !live(identity) {
        return;
    }
    let mut font = Font(unsafe {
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
    });
    let old = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        let panel = slot.as_mut().filter(|panel| panel.identity() == identity)?;
        if !live(identity) {
            return None;
        }
        panel.dpi = dpi;
        Some(Font(std::mem::replace(
            &mut panel.font,
            std::mem::replace(&mut font.0, 0),
        )))
    });
    let Some(_old) = old else { return };
    let selected_font = PANEL.with(|slot| {
        slot.try_borrow()
            .ok()
            .and_then(|slot| slot.as_ref().map(|panel| panel.font))
            .unwrap_or(0)
    });
    for control in controls() {
        if !live(identity) {
            break;
        }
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
                if selected_font == 0 {
                    GetStockObject(17)
                } else {
                    selected_font
                },
                1,
            );
            MoveWindow(child(hwnd, control.id), x, y, width, height, 1);
        }
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 => {
            let close = PANEL.with(|slot| {
                accepts(hwnd)
                    && slot.try_borrow_mut().is_ok_and(|mut slot| {
                        slot.as_mut()
                            .filter(|panel| panel.hwnd == hwnd)
                            .is_some_and(|panel| panel.command(wp & 0xffff, wp >> 16))
                    })
            });
            if close {
                request_close(hwnd);
            }
            0
        }
        0x10 => {
            request_close(hwnd);
            0
        }
        2 => {
            if IDENTITY.get().is_some_and(|identity| identity.hwnd == hwnd) {
                accessibility::release_window_map(hwnd);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x82 => {
            // Destruction may be nested in SetWindowText, EnableWindow or
            // WM_SETFONT. Retain the exact owner until all callbacks unwind.
            if let Some(identity) = IDENTITY.get().filter(|identity| identity.hwnd == hwnd) {
                RETIRED.set(Some(identity));
                unsafe { PostMessageW(identity.owner, modal_owner::WAKE, 0, 0) };
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            if let Some(identity) = IDENTITY
                .get()
                .filter(|identity| identity.hwnd == hwnd && accepts(hwnd))
            {
                LAYOUT_PENDING.set(Some(identity));
                unsafe { PostMessageW(identity.owner, modal_owner::WAKE, 0, 0) };
            }
            0
        }
        METRIC => PANEL.with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|slot| {
                    slot.as_ref()
                        .filter(|panel| panel.ci && panel.hwnd == hwnd && accepts(hwnd))
                        .map(|panel| panel.metric(wp))
                })
                .unwrap_or(-1)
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
    drain();
    if DRAINING.get() || LAYOUT_ACTIVE.get() || OPENING.replace(true) {
        return Err("Дождитесь завершения действия окна обновлений.".into());
    }
    let _opening = OpenGuard;
    if let Some(identity) = IDENTITY.get() {
        if accepts(identity.hwnd) && identity.owner == owner {
            sync(activity, owner_state);
            if accepts(identity.hwnd) {
                unsafe { SetForegroundWindow(identity.hwnd) };
                return Ok(());
            }
        }
        return Err("Дождитесь закрытия предыдущего окна обновлений.".into());
    }
    if unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 } {
        return Err("Сначала закройте другое окно настроек.".into());
    }
    let mut state = State::new(path(ci), activity, owner_state);
    let serial = NEXT_SERIAL
        .get()
        .checked_add(1)
        .ok_or("Исчерпана последовательность окон обновлений.")?;
    NEXT_SERIAL.set(serial);
    let channel = update_owner::channel_view();
    state.channel(channel.configured);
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
            serial,
            owner_disabled: false,
            ci,
            state,
            font: 0,
            dpi: 96,
            text_scale,
            request: None,
            channel,
        }))
    });
    IDENTITY.set(Some(Identity {
        hwnd,
        owner,
        serial,
    }));
    for control in controls() {
        if !accepts(hwnd) {
            drain();
            return Err("Окно обновлений было закрыто при подготовке.".into());
        }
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
            drain();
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
            drain();
            return Err("Не удалось заполнить режимы обновлений.".into());
        }
    }
    theme::refresh(hwnd);
    layout(hwnd, owner, text_scale);
    drain();
    if !accepts(hwnd) {
        return Err("Окно обновлений было закрыто при подготовке.".into());
    }
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow().as_ref() {
            panel.update();
        }
    });
    let focus = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        let panel = slot
            .as_mut()
            .filter(|panel| panel.hwnd == hwnd && accepts(hwnd))?;
        panel.owner_disabled = true;
        Some(if panel.state.editable() { MODE } else { CHECK })
    });
    let Some(focus) = focus else {
        request_close(hwnd);
        drain();
        return Err("Окно обновлений было закрыто при подготовке.".into());
    };
    unsafe {
        EnableWindow(owner, 0);
        if accepts(hwnd) {
            ShowWindow(hwnd, 5);
            SetForegroundWindow(hwnd);
            SetFocus(child(hwnd, focus));
        }
    }
    drain();
    if accepts(hwnd) {
        Ok(())
    } else {
        Err("Окно обновлений было закрыто при подготовке.".into())
    }
}

pub(super) fn sync(activity: Activity, owner: OwnerState) {
    let channel = update_owner::channel_view();
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(panel) = slot.as_mut().filter(|panel| accepts(panel.hwnd))
        {
            let changed = panel.channel != channel;
            panel.channel = channel;
            panel.state.channel(channel.configured);
            if panel.state.sync(activity, owner) || changed {
                panel.update();
            }
        }
    });
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
    let Some(identity) = IDENTITY.get().filter(|identity| accepts(identity.hwnd)) else {
        return false;
    };
    let hwnd = identity.hwnd;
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
            } else if matches!(focus, CHECK | APPLY | CANCEL | MANAGER | INSTALL | RESTART) {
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

pub(super) fn take_owner_request() -> Option<OwnerRequest> {
    PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        let panel = slot.as_mut().filter(|panel| accepts(panel.hwnd))?;
        let (request, sent) = panel.request.as_mut()?;
        if *sent {
            return None;
        }
        *sent = true;
        Some(*request)
    })
}

pub(super) fn owner_request_current(request: OwnerRequest) -> bool {
    PANEL.with(|slot| {
        slot.try_borrow().is_ok_and(|slot| {
            slot.as_ref().is_some_and(|panel| {
                accepts(panel.hwnd)
                    && panel.request == Some((request, true))
                    && (!request.action.is_restart() || !panel.state.dirty())
            })
        })
    })
}

pub(super) fn finish_owner_request(request: OwnerRequest, message: &str) {
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(panel) = slot.as_mut().filter(|panel| accepts(panel.hwnd))
            && panel.request == Some((request, true))
        {
            panel.request = None;
            panel.state.owner_notice(message);
            panel.update();
        }
    });
}

pub(super) fn close_all() {
    drain();
    if let Some(identity) = IDENTITY.get() {
        request_close(identity.hwnd);
    }
    drain();
}
