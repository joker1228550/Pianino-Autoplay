use super::*;
use crate::win::{
    BeginPaint, Class, ClientToScreen, CreateWindowExW, DefWindowProcW, EndPaint, GetKeyState,
    GetModuleHandleW, LoadCursorW, Paint, RegisterClassExW, SetWindowPos, wide,
};
use std::{
    collections::BTreeMap,
    mem::size_of,
    rc::Weak,
    sync::{
        OnceLock,
        atomic::{AtomicIsize, Ordering},
    },
};

const PANEL_STYLE: u32 = 0x00cf0000;
const PANEL_EX: u32 = 0x10000;
pub(super) const TOAST_EX: u32 = 0x08000000 | 0x80;

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    #[cfg_attr(target_pointer_width = "32", link_name = "GetWindowLongW")]
    fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
    #[cfg_attr(target_pointer_width = "32", link_name = "SetWindowLongW")]
    fn SetWindowLongPtrW(hwnd: Handle, index: i32, value: isize) -> isize;
    fn GetForegroundWindow() -> Handle;
    fn GetFocus() -> Handle;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn SetActiveWindow(hwnd: Handle) -> Handle;
    fn IsWindowVisible(hwnd: Handle) -> i32;
    fn IsIconic(hwnd: Handle) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn MessageBeep(kind: u32) -> i32;
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
}

#[derive(Clone)]
struct Registered {
    cookie: isize,
    kind: WindowKind,
    state: Weak<RefCell<State>>,
}

thread_local! {
    static WINDOWS: RefCell<BTreeMap<Handle, Registered>> = const { RefCell::new(BTreeMap::new()) };
}

pub(super) struct Window {
    pub hwnd: Handle,
    cookie: isize,
}

fn names(kind: WindowKind) -> (&'static str, &'static str) {
    match kind {
        WindowKind::Center => ("Pianino.Neon.Notifications.Center", "Pianino · Уведомления"),
        WindowKind::Settings => (
            "Pianino.Neon.Notifications.Settings",
            "Pianino · Настройки уведомлений",
        ),
        WindowKind::Toast => ("Pianino.Neon.Notifications.Toast", "Pianino · Сообщение"),
    }
}

fn frame(client: [i32; 2], dpi: u32) -> Option<[i32; 2]> {
    let mut rect = Rect {
        l: 0,
        t: 0,
        r: client[0],
        b: client[1],
    };
    (unsafe { AdjustWindowRectExForDpi(&mut rect, PANEL_STYLE, 0, PANEL_EX, dpi) } != 0)
        .then_some([rect.r - rect.l, rect.b - rect.t])
}

impl Window {
    pub fn new(
        owner: Handle,
        kind: WindowKind,
        state: Weak<RefCell<State>>,
    ) -> Result<Self, String> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        static COOKIE: AtomicIsize = AtomicIsize::new(1);
        let cookie = COOKIE
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| "Исчерпан счётчик окон уведомлений.")?;
        let module = unsafe { GetModuleHandleW(null()) };
        if !*REGISTERED.get_or_init(|| {
            [WindowKind::Center, WindowKind::Settings, WindowKind::Toast]
                .into_iter()
                .all(|kind| {
                    let name = wide(names(kind).0);
                    // Class data is copied by Win32. No Rust object pointer is
                    // stored in the class, extra bytes or creation parameter.
                    unsafe {
                        RegisterClassExW(&Class {
                            size: size_of::<Class>() as u32,
                            style: 0,
                            proc: dispatch,
                            cls: 0,
                            extra: size_of::<isize>() as i32,
                            module,
                            icon: 0,
                            cursor: LoadCursorW(0, 32512),
                            background: 0,
                            menu: null(),
                            name: name.as_ptr(),
                            small: 0,
                        }) != 0
                    }
                })
        }) {
            return Err("Не удалось зарегистрировать окна уведомлений.".into());
        }
        let dpi = unsafe { GetDpiForWindow(owner) }.max(96);
        let scale = dpi as f32 / 96.;
        let panel_size = frame(
            [(640. * scale).round() as i32, (560. * scale).round() as i32],
            dpi,
        )
        .ok_or("Не удалось определить размер окна уведомлений.")?;
        let (name, title) = names(kind);
        let (style, ex, size) = if kind == WindowKind::Toast {
            (0x80000000, TOAST_EX, [368, 148])
        } else {
            (PANEL_STYLE, PANEL_EX, panel_size)
        };
        let origin = client(owner).map_or([48, 48], |[x, y, w, h]| {
            [x + (w - size[0]).max(0) / 2, y + (h - size[1]).max(0) / 2]
        });
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                wide(name).as_ptr(),
                wide(title).as_ptr(),
                style,
                origin[0],
                origin[1],
                size[0],
                size[1],
                owner,
                0,
                module,
                0,
            )
        };
        if hwnd == 0 {
            return Err("Не удалось открыть окно уведомлений.".into());
        }
        unsafe { SetWindowLongPtrW(hwnd, 0, cookie) };
        if unsafe { GetWindowLongPtrW(hwnd, 0) } != cookie {
            unsafe { DestroyWindow(hwnd) };
            return Err("Не удалось связать окно уведомлений.".into());
        }
        WINDOWS.with(|windows| {
            windows.borrow_mut().insert(
                hwnd,
                Registered {
                    cookie,
                    kind,
                    state,
                },
            )
        });
        Ok(Self { hwnd, cookie })
    }

    pub fn valid(&self) -> bool {
        unsafe { GetWindowLongPtrW(self.hwnd, 0) == self.cookie }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        WINDOWS.with(|windows| {
            if let Ok(mut windows) = windows.try_borrow_mut()
                && windows
                    .get(&self.hwnd)
                    .is_some_and(|r| r.cookie == self.cookie)
            {
                windows.remove(&self.hwnd);
            }
        });
        if self.valid() {
            // Remove the weak entry before synchronous destruction. A
            // recycled HWND with another cookie is never touched.
            unsafe {
                KillTimer(self.hwnd, TIMER);
                SetWindowLongPtrW(self.hwnd, 0, 0);
                DestroyWindow(self.hwnd);
            }
        }
    }
}

fn state(hwnd: Handle) -> Option<(Rc<RefCell<State>>, WindowKind)> {
    let registered = WINDOWS.with(|windows| windows.try_borrow().ok()?.get(&hwnd).cloned())?;
    if unsafe { GetWindowLongPtrW(hwnd, 0) } != registered.cookie {
        return None;
    }
    Some((registered.state.upgrade()?, registered.kind))
}

pub(super) fn foreground() -> Handle {
    unsafe { GetForegroundWindow() }
}

pub(super) fn client(hwnd: Handle) -> Option<[i32; 4]> {
    let mut rect = Rect::default();
    let mut origin = [0, 0];
    if hwnd == 0
        || unsafe {
            IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || GetClientRect(hwnd, &mut rect) == 0
                || ClientToScreen(hwnd, &mut origin) == 0
        }
    {
        return None;
    }
    Some([origin[0], origin[1], rect.r - rect.l, rect.b - rect.t])
}

fn show_panel(hwnd: Handle) {
    // Opening a page is an explicit user command. Only this owned native
    // window receives focus; toasts never call these activation APIs.
    unsafe {
        ShowWindow(hwnd, if IsIconic(hwnd) != 0 { 9 } else { 5 });
        SetActiveWindow(hwnd);
        SetFocus(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
}

fn hide_panel(hwnd: Handle, owner: Handle, restore: bool) {
    let focused = unsafe { GetFocus() } == hwnd || foreground() == hwnd;
    unsafe { ShowWindow(hwnd, 0) };
    if restore && focused && owner != 0 {
        unsafe {
            SetActiveWindow(owner);
            SetFocus(owner);
        }
    }
}

/// Activating/hiding an owned window can synchronously dispatch to its
/// owner. Apply those native effects after releasing the shared borrow.
pub(super) fn flush(shared: &Rc<RefCell<State>>) {
    let Some((owner, effects)) = shared
        .try_borrow_mut()
        .ok()
        .map(|mut s| (s.owner, std::mem::take(&mut s.effects)))
    else {
        return;
    };
    flush_effects(shared, owner, effects);
}

pub(super) fn flush_effects(shared: &Rc<RefCell<State>>, owner: Handle, effects: Vec<Effect>) {
    for effect in effects {
        let hwnd = match effect {
            Effect::Show(hwnd) | Effect::Hide(hwnd, _) => hwnd,
        };
        if !state(hwnd).is_some_and(|(current, _)| Rc::ptr_eq(shared, &current)) {
            continue;
        }
        match effect {
            Effect::Show(hwnd) => show_panel(hwnd),
            Effect::Hide(hwnd, restore) => hide_panel(hwnd, owner, restore),
        }
    }
}

pub(super) fn show_toast(hwnd: Handle, [x, y, w, h]: [i32; 4]) -> bool {
    // HWND_TOP within this app's owned windows, never TOPMOST. Neither
    // activation, capture, input injection nor global hooks are needed.
    unsafe { SetWindowPos(hwnd, 0, x, y, w, h, 0x10 | 0x40) != 0 && IsWindowVisible(hwnd) != 0 }
}

pub(super) fn post_action(owner: Handle) -> bool {
    unsafe { PostMessageW(owner, ACTION_MESSAGE, 0, 0) != 0 }
}
pub(super) fn beep() -> bool {
    unsafe { MessageBeep(0x40) != 0 }
}

pub(super) fn paint_now(
    hwnd: Handle,
    painter: &mut Painter,
    geometry: Geometry,
    entry: &Entry,
) -> bool {
    struct Dc(Handle, Handle);
    impl Drop for Dc {
        fn drop(&mut self) {
            unsafe { ReleaseDC(self.0, self.1) };
        }
    }
    let dc = Dc(hwnd, unsafe { GetDC(hwnd) });
    dc.1 != 0 && painter.toast(dc.1, geometry, entry)
}

struct PaintSession {
    hwnd: Handle,
    paint: Paint,
}
impl PaintSession {
    fn begin(hwnd: Handle) -> Self {
        let mut session = Self {
            hwnd,
            paint: Paint {
                dc: 0,
                erase: 0,
                rect: Rect::default(),
                restore: 0,
                update: 0,
                reserved: [0; 32],
            },
        };
        unsafe { BeginPaint(hwnd, &mut session.paint) };
        session
    }
}
impl Drop for PaintSession {
    fn drop(&mut self) {
        unsafe { EndPaint(self.hwnd, &self.paint) };
    }
}

extern "system" fn dispatch(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize {
    std::panic::catch_unwind(|| {
        let result = dispatch_inner(hwnd, message, wp, lp);
        if let Some((shared, _)) = state(hwnd) {
            flush(&shared);
        }
        result
    })
    .unwrap_or(0)
}

fn dispatch_inner(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize {
    let Some((shared, kind)) = state(hwnd) else {
        return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
    };
    if message == 0x21 && kind == WindowKind::Toast {
        return 3;
    }
    if message == 0x84 && kind == WindowKind::Toast {
        return 1;
    }
    if message == 0x14 {
        return 1;
    }
    if matches!(message, 0x0f | 0x317 | 0x318) {
        let session = (message == 0x0f).then(|| PaintSession::begin(hwnd));
        let dc = session.as_ref().map_or(wp, |p| p.paint.dc);
        if dc != 0
            && let Ok(mut state) = shared.try_borrow_mut()
        {
            state.paint(kind, dc);
        }
        return 0;
    }
    if message == 0x24 && lp != 0 && kind != WindowKind::Toast {
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let px = |n: i32| (n as f32 * dpi as f32 / 96.).ceil() as i32;
        if let (Some(min), Some(max)) = (
            frame([px(560), px(490)], dpi),
            frame([px(800), px(620)], dpi),
        ) {
            // Win32 supplies this MINMAXINFO buffer. It is not a stored
            // Rust pointer; all minimums describe the actual client DPI.
            let info = unsafe { &mut *(lp as *mut [i32; 10]) };
            info[6] = min[0];
            info[7] = min[1];
            info[8] = max[0];
            info[9] = max[1];
        }
        return 0;
    }
    if message == 0x2e0 && lp != 0 && kind != WindowKind::Toast {
        let rect = unsafe { *(lp as *const Rect) };
        unsafe {
            SetWindowPos(
                hwnd,
                0,
                rect.l,
                rect.t,
                rect.r - rect.l,
                rect.b - rect.t,
                0x14,
            )
        };
    }
    let Ok(mut state) = shared.try_borrow_mut() else {
        return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
    };
    let page = if kind == WindowKind::Center {
        Page::Center
    } else {
        Page::Settings
    };
    match message {
        0x8162 if state.ci => return state.metric(wp),
        0x201 | 0x202 => {
            if message == 0x201 && kind != WindowKind::Toast {
                unsafe { SetFocus(hwnd) };
            }
            state.click(
                kind,
                message == 0x201,
                (lp as u16 as i16) as i32,
                ((lp >> 16) as u16 as i16) as i32,
                &shared,
            );
            return 0;
        }
        0x100 | 0x104 if kind != WindowKind::Toast => {
            let repeated = lp & (1 << 30) != 0;
            let (control, shift, other) = unsafe {
                (
                    GetKeyState(0x11) < 0,
                    GetKeyState(0x10) < 0,
                    GetKeyState(0x12) < 0
                        || GetKeyState(0x5b) < 0
                        || GetKeyState(0x5c) < 0
                        || message == 0x104 && lp & (1 << 29) != 0,
                )
            };
            if interaction::stop_matches(state.stop_binding, wp, control, shift, other, repeated) {
                state.stop_requested = true;
                post_action(state.owner);
                return 0;
            }
            if message == 0x104 || other {
                return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
            }
            if repeated && matches!(wp, 0x20 | 0x0d) {
                return 0;
            }
            if state.key(page, wp as u32, shift, control, &shared) {
                return 0;
            }
        }
        0x102 if kind != WindowKind::Toast => {
            state.character(page, wp as u16);
            return 0;
        }
        0x20a if kind != WindowKind::Toast => {
            let mut origin = [0, 0];
            unsafe { ClientToScreen(hwnd, &mut origin) };
            state.wheel(
                page,
                (lp as u16 as i16) as i32 - origin[0],
                ((lp >> 16) as u16 as i16) as i32 - origin[1],
                ((wp >> 16) as u16 as i16) as i32,
            );
            return 0;
        }
        0x113 if kind == WindowKind::Toast && wp == TIMER => {
            state.timer(&shared);
            return 0;
        }
        0x10 => {
            if kind == WindowKind::Toast {
                state.center.dismiss_toast();
            } else {
                state.close(page, true);
            }
            state.sync(&shared);
            return 0;
        }
        0x05 | 0x2e0 if kind != WindowKind::Toast => {
            if let Some(panel) = &mut state.panels[page_index(page)] {
                panel.resize();
            }
            if message == 0x05 && wp == 1 && page == Page::Center {
                state.center.close();
            }
        }
        0x06 if kind != WindowKind::Toast => {
            if wp & 0xffff != 0 && page == Page::Center {
                state.center.open();
                state.publish();
            }
            state.sync(&shared);
        }
        0x1f | 0x215 | 0x2a3 => {
            if kind == WindowKind::Toast {
                if let Some(toast) = &mut state.toast {
                    toast.pressed = None;
                }
            } else if let Some(panel) = &mut state.panels[page_index(page)] {
                panel.pressed = None;
            }
        }
        0x82 => {
            WINDOWS.with(|windows| {
                if let Ok(mut windows) = windows.try_borrow_mut() {
                    windows.remove(&hwnd);
                }
            });
            if kind == WindowKind::Toast {
                if let Some(toast) = &mut state.toast {
                    toast.visible = false;
                    toast.deadline = None;
                }
            } else {
                if let Some(panel) = &mut state.panels[page_index(page)] {
                    panel.visible = false;
                }
                if page == Page::Center {
                    state.center.close();
                }
            }
        }
        _ => {}
    }
    drop(state);
    unsafe { DefWindowProcW(hwnd, message, wp, lp) }
}
