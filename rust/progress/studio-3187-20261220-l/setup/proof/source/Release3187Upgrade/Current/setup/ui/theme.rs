//! Paint-only Neon adaptation of native controls. BUTTON, EDIT and STATIC keep
//! their Windows procedures, styles, input and UI Automation providers.
use super::{GetClientRect, GetStockObject, GetWindowLongPtrW, Handle, Rect, SendMessageW, wide};
use std::{cell::Cell, ffi::c_void, ptr::null};

const BG: u32 = 0x080914;
const SURFACE: u32 = 0x14162b;
const BORDER: u32 = 0x2b304b;
const WHITE: u32 = 0xf3f6ff;
const MUTED: u32 = 0xa7afd0;
const CYAN: u32 = 0x44ffdf;
const PURPLE: u32 = 0xaa87ff;
const SUBCLASS: usize = 0x504e5354;
type Subclass = unsafe extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}
#[repr(C)]
struct Paint {
    dc: Handle,
    erase: i32,
    rect: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn BeginPaint(hwnd: Handle, paint: *mut Paint) -> Handle;
    fn EndPaint(hwnd: Handle, paint: *const Paint) -> i32;
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
    fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn FrameRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn DrawFocusRect(dc: Handle, rect: *const Rect) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, length: i32, rect: *mut Rect, flags: u32) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, length: i32) -> i32;
    fn GetClassNameW(hwnd: Handle, name: *mut u16, length: i32) -> i32;
    fn GetDlgCtrlID(hwnd: Handle) -> i32;
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn IsWindowVisible(hwnd: Handle) -> i32;
    fn GetFocus() -> Handle;
    fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn MapWindowPoints(from: Handle, to: Handle, points: *mut Rect, count: u32) -> i32;
    fn EnumChildWindows(
        hwnd: Handle,
        callback: unsafe extern "system" fn(Handle, isize) -> i32,
        data: isize,
    ) -> i32;
    fn InvalidateRect(hwnd: Handle, rect: *const Rect, erase: i32) -> i32;
    fn RedrawWindow(hwnd: Handle, rect: *const Rect, region: Handle, flags: u32) -> i32;
    fn SetWindowLongPtrW(hwnd: Handle, index: i32, value: isize) -> isize;
    fn SetWindowPos(
        hwnd: Handle,
        after: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, flags: u32) -> i32;
    fn GetWindow(hwnd: Handle, relation: u32) -> Handle;
    fn SetWindowsHookExW(
        kind: i32,
        callback: unsafe extern "system" fn(i32, usize, isize) -> isize,
        module: Handle,
        thread: u32,
    ) -> Handle;
    fn UnhookWindowsHookEx(hook: Handle) -> i32;
    fn CallNextHookEx(hook: Handle, code: i32, wp: usize, lp: isize) -> isize;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: Handle, callback: Subclass, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(hwnd: Handle, callback: Subclass, id: usize) -> i32;
    fn DefSubclassProc(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn SetDCBrushColor(dc: Handle, color: u32) -> u32;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkColor(dc: Handle, color: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn SaveDC(dc: Handle) -> i32;
    fn RestoreDC(dc: Handle, saved: i32) -> i32;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
}
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: Handle, attribute: u32, value: *const i32, size: u32) -> i32;
}

thread_local! {
    static HIGH: Cell<bool> = const { Cell::new(true) };
    static CONFIRM_OWNER: Cell<Handle> = const { Cell::new(0) };
}

fn color(rgb: u32) -> u32 {
    (rgb & 255) << 16 | rgb & 0xff00 | rgb >> 16
}
fn brush(dc: Handle, rgb: u32) -> Handle {
    unsafe {
        SetDCBrushColor(dc, color(rgb));
        GetStockObject(18)
    }
}
fn class(hwnd: Handle, expected: &str) -> bool {
    let mut name = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n.min(name.len())]).eq_ignore_ascii_case(expected)
}
fn text(hwnd: Handle) -> Vec<u16> {
    let mut value = vec![0u16; 4096];
    let n = unsafe { GetWindowTextW(hwnd, value.as_mut_ptr(), value.len() as i32) }.max(0) as usize;
    value.truncate(n);
    value
}

pub(super) fn extent(hwnd: Handle, width: i32, wrap: bool) -> [i32; 2] {
    let dc = unsafe { GetDC(hwnd) };
    if dc == 0 {
        return [width, 24];
    }
    let mut rect = Rect {
        right: width.max(1),
        ..Rect::default()
    };
    let label = text(hwnd);
    unsafe {
        let saved = SaveDC(dc);
        let font = SendMessageW(hwnd, 0x31, 0, 0);
        if font != 0 {
            SelectObject(dc, font as Handle);
        }
        DrawTextW(
            dc,
            label.as_ptr(),
            label.len() as i32,
            &mut rect,
            0x400 | if wrap { 0x10 } else { 0x20 },
        );
        if saved != 0 {
            RestoreDC(dc, saved);
        }
        ReleaseDC(hwnd, dc);
    }
    [rect.right - rect.left, (rect.bottom - rect.top).max(1)]
}

pub(super) fn invalidate(hwnd: Handle) {
    unsafe {
        InvalidateRect(hwnd, null(), 1);
    }
}

pub(super) fn refresh(hwnd: Handle) {
    let mut info = HighContrast {
        size: size_of::<HighContrast>() as u32,
        flags: 0,
        scheme: std::ptr::null_mut(),
    };
    let high = unsafe {
        SystemParametersInfoW(0x42, info.size, (&mut info as *mut HighContrast).cast(), 0) == 0
            || info.flags & 1 != 0
    };
    HIGH.set(high);
    unsafe {
        EnumChildWindows(hwnd, attach, isize::from(high));
    }
    let dark = i32::from(!high);
    unsafe {
        DwmSetWindowAttribute(hwnd, 20, &dark, size_of::<i32>() as u32);
        RedrawWindow(hwnd, null(), 0, 0x485);
    }
}

pub(super) unsafe extern "system" fn attach(hwnd: Handle, high: isize) -> i32 {
    if class(hwnd, "BUTTON") && matches!(unsafe { GetWindowLongPtrW(hwnd, -16) } & 15, 0 | 1) {
        unsafe {
            SetWindowSubclass(hwnd, button, SUBCLASS, high as usize);
        }
    } else if class(hwnd, "EDIT") {
        let before = unsafe { GetWindowLongPtrW(hwnd, -20) };
        let after = if high != 0 {
            before | 0x200
        } else {
            before & !0x200
        };
        if before != after {
            unsafe {
                SetWindowLongPtrW(hwnd, -20, after);
                SetWindowPos(hwnd, 0, 0, 0, 0, 0, 0x37);
            }
        }
    }
    invalidate(hwnd);
    1
}

fn draw_button(hwnd: Handle, dc: Handle) {
    let mut rect = Rect::default();
    if dc == 0 || unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
        return;
    }
    let saved = unsafe { SaveDC(dc) };
    if saved == 0 {
        return;
    }
    let enabled = unsafe { IsWindowEnabled(hwnd) } != 0;
    let state = unsafe { SendMessageW(hwnd, 0xf2, 0, 0) };
    let pressed = enabled && state & 4 != 0;
    let focus = enabled && state & 8 != 0;
    let primary = enabled && unsafe { GetWindowLongPtrW(hwnd, -16) } & 15 == 1;
    let ink = if !enabled {
        MUTED
    } else if primary {
        CYAN
    } else {
        WHITE
    };
    let edge = if focus || primary { CYAN } else { BORDER };
    unsafe {
        FillRect(dc, &rect, brush(dc, if pressed { BORDER } else { SURFACE }));
        FrameRect(dc, &rect, brush(dc, edge));
        let mut inner = Rect {
            left: 3,
            top: 3,
            right: rect.right - 3,
            bottom: rect.bottom - 3,
        };
        if focus {
            FrameRect(dc, &inner, brush(dc, CYAN));
        } else if !enabled {
            // Unavailable is also a dotted inset, not just a colour change.
            SetTextColor(dc, color(MUTED));
            SetBkColor(dc, color(SURFACE));
            DrawFocusRect(dc, &inner);
        }
        let font = SendMessageW(hwnd, 0x31, 0, 0);
        if font != 0 {
            SelectObject(dc, font as Handle);
        }
        let label = text(hwnd);
        inner.left += 5 + i32::from(pressed);
        inner.right -= 5;
        inner.top += i32::from(pressed);
        SetTextColor(dc, color(ink));
        SetBkMode(dc, 1);
        let hidden = if SendMessageW(hwnd, 0x129, 0, 0) & 2 != 0 {
            0x100000
        } else {
            0
        };
        DrawTextW(
            dc,
            label.as_ptr(),
            label.len() as i32,
            &mut inner,
            0x25 | hidden,
        );
        RestoreDC(dc, saved);
    }
}

unsafe extern "system" fn button(
    hwnd: Handle,
    message: u32,
    wp: usize,
    lp: isize,
    id: usize,
    high: usize,
) -> isize {
    if message == 0x82 {
        unsafe {
            RemoveWindowSubclass(hwnd, button, id);
        }
    } else if high == 0 {
        match message {
            0xf => {
                let mut paint: Paint = unsafe { std::mem::zeroed() };
                let dc = unsafe { BeginPaint(hwnd, &mut paint) };
                draw_button(hwnd, dc);
                unsafe {
                    EndPaint(hwnd, &paint);
                }
                return 0;
            }
            0x318 if lp & 1 == 0 || unsafe { IsWindowVisible(hwnd) } != 0 => {
                draw_button(hwnd, wp);
                return 0;
            }
            0x14 => return 1,
            _ => {}
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, message, wp, lp) };
    if high == 0 && matches!(message, 0x6..=0x8 | 0xa | 0xc | 0x30 | 0xf3 | 0xf4 | 0x128) {
        invalidate(hwnd);
    }
    result
}

fn draw_parent(hwnd: Handle, dc: Handle) {
    let mut rect = Rect::default();
    if dc == 0 || unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
        return;
    }
    let saved = unsafe { SaveDC(dc) };
    if saved == 0 {
        return;
    }
    unsafe {
        FillRect(dc, &rect, brush(dc, BG));
    }
    for id in [101, 102, 103, 302] {
        let control = unsafe { GetDlgItem(hwnd, id) };
        if control == 0 {
            continue;
        }
        let mut bounds = Rect::default();
        unsafe {
            GetWindowRect(control, &mut bounds);
            MapWindowPoints(0, hwnd, &mut bounds, 2);
            bounds.left -= 2;
            bounds.top -= 2;
            bounds.right += 2;
            bounds.bottom += 2;
            FrameRect(
                dc,
                &bounds,
                brush(dc, if GetFocus() == control { CYAN } else { BORDER }),
            );
        }
    }
    unsafe {
        RestoreDC(dc, saved);
    }
}

/// Called before borrowing Window: native paint notifications can re-enter
/// while EnableWindow/MoveWindow still hold the owning UI's state borrow.
pub(super) fn message(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    if matches!(msg, 0x15 | 0x1a | 0x31a) {
        refresh(hwnd);
    }
    if HIGH.get() {
        return None;
    }
    match msg {
        0x14 => {
            draw_parent(hwnd, wp);
            Some(1)
        }
        0xf => {
            let mut paint: Paint = unsafe { std::mem::zeroed() };
            let dc = unsafe { BeginPaint(hwnd, &mut paint) };
            draw_parent(hwnd, dc);
            unsafe {
                EndPaint(hwnd, &paint);
            }
            Some(0)
        }
        0x318 => {
            draw_parent(hwnd, wp);
            Some(0)
        }
        0x133 | 0x138 => {
            let control = lp as Handle;
            let edit = class(control, "EDIT");
            let ink = if unsafe { IsWindowEnabled(control) } == 0 {
                MUTED
            } else if unsafe { GetDlgCtrlID(control) } == 301 {
                PURPLE
            } else if !edit && unsafe { GetDlgCtrlID(control) } != 300 {
                MUTED
            } else {
                WHITE
            };
            let background = if edit { SURFACE } else { BG };
            unsafe {
                SetTextColor(wp, color(ink));
                SetBkColor(wp, color(background));
                SetBkMode(wp, 1);
            }
            Some(brush(wp, background) as isize)
        }
        0x111 if matches!(wp >> 16, 0x100 | 0x200) => {
            invalidate(hwnd);
            None
        }
        _ => None,
    }
}

unsafe extern "system" fn dialog(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _: usize,
) -> isize {
    if msg == 0x82 {
        unsafe {
            RemoveWindowSubclass(hwnd, dialog, id);
        }
    } else if let Some(result) = message(hwnd, msg, wp, lp) {
        return result;
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

unsafe extern "system" fn confirm_hook(code: i32, wp: usize, lp: isize) -> isize {
    if code == 5 && unsafe { GetWindow(wp, 4) } == CONFIRM_OWNER.get() && class(wp, "#32770") {
        unsafe {
            SetWindowLongPtrW(wp, -16, GetWindowLongPtrW(wp, -16) | 0x0200_0000);
            SetWindowSubclass(wp, dialog, SUBCLASS, 0);
        }
        refresh(wp);
    }
    unsafe { CallNextHookEx(0, code, wp, lp) }
}

/// Thread-local, owned confirmation only. MessageBox retains its real modal
/// dialog, default-No button, keyboard processing and Windows UIA provider.
pub(super) fn confirm(owner: Handle, title: &str, value: &str) -> bool {
    CONFIRM_OWNER.set(owner);
    let hook = unsafe { SetWindowsHookExW(5, confirm_hook, 0, GetCurrentThreadId()) };
    let result =
        unsafe { super::MessageBoxW(owner, wide(value).as_ptr(), wide(title).as_ptr(), 0x124) };
    if hook != 0 {
        unsafe {
            UnhookWindowsHookEx(hook);
        }
    }
    CONFIRM_OWNER.set(0);
    result == 6
}
