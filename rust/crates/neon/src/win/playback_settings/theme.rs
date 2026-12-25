//! Native Win32 controls with the shared Neon palette. Native keyboard,
//! accessibility, text editing and list selection remain intact.
use crate::canvas::{BG, BORDER, CYAN, MUTED, PURPLE, SURFACE, WHITE, bgr};
use crate::win::{GetClientRect, Handle, Rect, SendMessageW};
use std::cell::Cell;
use std::mem::size_of;

#[derive(Clone, Copy)]
pub(in crate::win) struct Style {
    pub primary: &'static [usize],
    pub text: &'static [usize],
    pub status: usize,
    pub source: usize,
}

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

#[repr(C)]
struct DrawItem {
    kind: u32,
    id: u32,
    item: u32,
    action: u32,
    state: u32,
    hwnd: Handle,
    dc: Handle,
    rect: Rect,
    data: usize,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SystemParametersInfoW(
        action: u32,
        param: u32,
        data: *mut std::ffi::c_void,
        flags: u32,
    ) -> i32;
    fn GetSysColor(index: i32) -> u32;
    fn GetDlgCtrlID(hwnd: Handle) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, max: i32) -> i32;
    fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn FrameRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, len: i32, rect: *mut Rect, flags: u32) -> i32;
    fn RedrawWindow(hwnd: Handle, rect: *const Rect, region: Handle, flags: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetStockObject(kind: i32) -> Handle;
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
    // Fall back to system colours if the setting cannot be read.
    static HIGH: Cell<bool> = const { Cell::new(true) };
}

#[derive(Clone, Copy)]
struct Colors {
    background: u32,
    surface: u32,
    border: u32,
    text: u32,
    muted: u32,
    accent: u32,
    secondary: u32,
    button: u32,
    pressed: u32,
    pressed_text: u32,
}

fn colors() -> Colors {
    if HIGH.get() {
        // SAFETY: documented COLOR_* indexes, no resource ownership.
        let sys = |i| unsafe { GetSysColor(i) };
        Colors {
            background: sys(5),
            surface: sys(5),
            border: sys(18),
            text: sys(8),
            muted: sys(8),
            accent: sys(13),
            secondary: sys(8),
            button: sys(15),
            pressed: sys(13),
            pressed_text: sys(14),
        }
    } else {
        Colors {
            background: bgr(BG),
            surface: bgr(SURFACE),
            border: bgr(BORDER),
            text: bgr(WHITE),
            muted: bgr(MUTED),
            accent: bgr(CYAN),
            secondary: bgr(PURPLE),
            button: bgr(SURFACE),
            pressed: bgr(BORDER),
            pressed_text: bgr(WHITE),
        }
    }
}

pub(in crate::win) fn refresh(hwnd: Handle) {
    let mut info = HighContrast {
        size: size_of::<HighContrast>() as u32,
        flags: 0,
        scheme: std::ptr::null_mut(),
    };
    // SAFETY: SPI_GETHIGHCONTRAST uses a writable HIGHCONTRASTW.
    let high = unsafe {
        SystemParametersInfoW(0x42, info.size, (&mut info as *mut HighContrast).cast(), 0) == 0
            || info.flags & 1 != 0
    };
    HIGH.set(high);
    crate::win::native_checkboxes::refresh(hwnd, high);
    let dark = i32::from(!high);
    // The title-bar preference is local to this HWND and optional on older
    // Windows. Never change the OS theme or the user's accessibility setting.
    unsafe {
        DwmSetWindowAttribute(hwnd, 20, &dark, size_of::<i32>() as u32);
        RedrawWindow(hwnd, std::ptr::null(), 0, 0x85);
    }
}

fn brush(dc: Handle, color: u32) -> Handle {
    // SAFETY: DC_BRUSH is a borrowed stock object, colour belongs to the HDC.
    unsafe {
        SetDCBrushColor(dc, color);
        GetStockObject(18)
    }
}

fn draw_button(item: &DrawItem, style: Style) {
    let c = colors();
    let disabled = item.state & (0x2 | 0x4) != 0;
    let pressed = item.state & 1 != 0;
    let focus = item.state & 0x10 != 0;
    let primary = style.primary.contains(&(item.id as usize));
    let high = HIGH.get();
    let edge = if disabled {
        c.border
    } else if focus || pressed || primary {
        c.accent
    } else {
        c.border
    };
    let ink = if disabled {
        if high {
            unsafe { GetSysColor(17) }
        } else {
            c.muted
        }
    } else if pressed {
        c.pressed_text
    } else if primary && !high {
        c.accent
    } else if high {
        unsafe { GetSysColor(18) }
    } else {
        c.text
    };
    let fill = if pressed && !disabled {
        c.pressed
    } else {
        c.button
    };
    let mut label = [0u16; 256];
    // SAFETY: DRAWITEMSTRUCT and its HDC are valid for this synchronous
    // message. Save/restore DC state; stock brushes and the control's font
    // are borrowed, never destroyed here.
    unsafe {
        let saved = SaveDC(item.dc);
        if saved == 0 {
            return;
        }
        if high
            || !crate::win::native_checkboxes::paint_neon_button(
                item.dc,
                item.rect,
                [c.background, fill, edge],
                focus && !disabled,
            )
        {
            FillRect(item.dc, &item.rect, brush(item.dc, fill));
            FrameRect(item.dc, &item.rect, brush(item.dc, edge));
            let mut inner = item.rect;
            if focus && !disabled {
                inner.l += 2;
                inner.t += 2;
                inner.r -= 2;
                inner.b -= 2;
                FrameRect(item.dc, &inner, brush(item.dc, edge));
            }
        }
        let font = SendMessageW(item.hwnd, 0x31, 0, 0) as Handle;
        if font != 0 {
            SelectObject(item.dc, font);
        }
        let n = GetWindowTextW(item.hwnd, label.as_mut_ptr(), label.len() as i32);
        let mut text = item.rect;
        text.l += 4;
        text.r -= 4;
        SetTextColor(item.dc, ink);
        SetBkMode(item.dc, 1);
        // CENTER | VCENTER | SINGLELINE | NOPREFIX | END_ELLIPSIS.
        DrawTextW(item.dc, label.as_ptr(), n, &mut text, 0x8825);
        RestoreDC(item.dc, saved);
    }
}

pub(in crate::win) fn message(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    style: Style,
) -> Option<isize> {
    match msg {
        0x14 => {
            let mut rect = Rect::default();
            // SAFETY: WM_ERASEBKGND supplies the window's HDC.
            unsafe {
                if GetClientRect(hwnd, &mut rect) != 0 {
                    FillRect(wp, &rect, brush(wp, colors().background));
                }
            }
            Some(1)
        }
        0x2b if lp != 0 => {
            // SAFETY: WM_DRAWITEM passes a live DRAWITEMSTRUCT.
            let item = unsafe { &*(lp as *const DrawItem) };
            if item.kind != 4 {
                return None;
            }
            draw_button(item, style);
            Some(1)
        }
        0x133 | 0x134 | 0x135 | 0x138 => {
            // Edit, list box, static and read-only edit controls.
            let id = unsafe { GetDlgCtrlID(lp as Handle) };
            let c = colors();
            let edit = matches!(msg, 0x133 | 0x134);
            let bg = if edit { c.surface } else { c.background };
            let fg = if edit || style.text.contains(&(id as usize)) {
                c.text
            } else if id as usize == style.status {
                c.accent
            } else if id as usize == style.source {
                c.secondary
            } else {
                c.muted
            };
            // SAFETY: parent colours the child-control HDC for this paint.
            unsafe {
                SetTextColor(wp, fg);
                SetBkColor(wp, bg);
                SetBkMode(wp, 2);
            }
            Some(brush(wp, bg) as isize)
        }
        0x15 | 0x1a | 0x31a => {
            refresh(hwnd);
            None
        }
        _ => None,
    }
}
