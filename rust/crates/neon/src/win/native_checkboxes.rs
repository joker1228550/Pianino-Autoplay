//! Neon paint for real native check boxes. BUTTON keeps its style, check state,
//! dialog navigation and system UI Automation provider. Only its paint is
//! replaced: classic disabled BUTTON text otherwise draws an embossed shadow
//! against the dark parent. High-contrast mode always uses Windows paint.
use super::{
    BeginPaint, EndPaint, GetClientRect, Handle, InvalidateRect, IsWindowVisible, Paint, Rect,
    SendMessageW,
};
use crate::canvas::{BG, BORDER, CYAN, MUTED, SURFACE, WHITE, bgr};

use pianino_neon::appearance::raster::{Shape, paint, stroke};
use std::cell::RefCell;

type Subclass = extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;
const SUBCLASS_ID: usize = 0x504e4342;
const COMBO_SUBCLASS_ID: usize = 0x504e434f;

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: Handle, proc: Subclass, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(hwnd: Handle, proc: Subclass, id: usize) -> i32;
    fn DefSubclassProc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn EnumChildWindows(
        hwnd: Handle,
        proc: extern "system" fn(Handle, isize) -> i32,
        data: isize,
    ) -> i32;
    fn GetClassNameW(hwnd: Handle, name: *mut u16, max: i32) -> i32;
    fn GetComboBoxInfo(hwnd: Handle, info: *mut ComboInfo) -> i32;
    fn GetFocus() -> Handle;
    fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, max: i32) -> i32;
    fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn FrameRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn DrawFocusRect(dc: Handle, rect: *const Rect) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, len: i32, rect: *mut Rect, flags: u32) -> i32;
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
    fn GetTextMetricsW(dc: Handle, metrics: *mut TextMetrics) -> i32;
    fn CreatePen(style: i32, width: i32, color: u32) -> Handle;
    fn MoveToEx(dc: Handle, x: i32, y: i32, previous: *mut [i32; 2]) -> i32;
    fn LineTo(dc: Handle, x: i32, y: i32) -> i32;
    fn DeleteObject(object: Handle) -> i32;
    fn SetDIBitsToDevice(
        dc: Handle,
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        sx: i32,
        sy: i32,
        first: u32,
        lines: u32,
        pixels: *const u32,
        info: *const u32,
        mode: u32,
    ) -> i32;
}

#[repr(C)]
struct ComboInfo {
    bytes: u32,
    item: Rect,
    button: Rect,
    state: u32,
    combo: Handle,
    edit: Handle,
    list: Handle,
}

#[derive(Default)]
#[repr(C)]
struct TextMetrics {
    height: i32,
    ascent: i32,
    descent: i32,
    internal: i32,
    external: i32,
    average: i32,
    maximum: i32,
    weight: i32,
    overhang: i32,
    aspect_x: i32,
    aspect_y: i32,
    first: u16,
    last: u16,
    default: u16,
    break_char: u16,
    italic: u8,
    underlined: u8,
    struck_out: u8,
    pitch: u8,
    charset: u8,
}

/// Called on the owning UI thread after controls exist and on each theme
/// refresh. Updating reference data changes paint only, never the OS setting.
pub(super) fn refresh(parent: Handle, high_contrast: bool) {
    extern "system" fn attach(hwnd: Handle, data: isize) -> i32 {
        let mut name = [0u16; 16];
        // SAFETY: the synchronous enumeration gives a live child HWND. The
        // subclass helper is used only on windows owned by this UI thread.
        unsafe {
            let len = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
            if len == 6
                && name[..6]
                    .iter()
                    .zip(b"BUTTON")
                    .all(|(a, b)| *a == u16::from(*b) || *a == u16::from(b.to_ascii_lowercase()))
                && matches!(GetWindowLongPtrW(hwnd, -16) as u32 & 0xf, 2 | 3 | 5 | 6)
            {
                // If Windows refuses attachment, leave the fully functioning
                // native control in place. No state is moved into the theme.
                SetWindowSubclass(hwnd, checkbox_proc, SUBCLASS_ID, data as usize);
                InvalidateRect(hwnd, std::ptr::null(), 1);
            } else if len == 8
                && name[..8]
                    .iter()
                    .zip(b"COMBOBOX")
                    .all(|(a, b)| *a == u16::from(*b) || *a == u16::from(b.to_ascii_lowercase()))
            {
                let style = GetWindowLongPtrW(hwnd, -16) as u32;
                // Only a native noneditable string dropdown. Editable and
                // owner-drawn variants keep their own renderer and IME.
                if style & 3 == 3 && style & 0x30 == 0 {
                    SetWindowSubclass(hwnd, combo_proc, COMBO_SUBCLASS_ID, data as usize);
                    InvalidateRect(hwnd, std::ptr::null(), 1);
                }
            }
        }
        1
    }
    // SAFETY: no borrowed state crosses the synchronous enumeration boundary.
    unsafe { EnumChildWindows(parent, attach, isize::from(high_contrast)) };
}

fn brush(dc: Handle, color: u32) -> Handle {
    // SAFETY: a stock brush is borrowed; its colour belongs to this DC.
    unsafe {
        SetDCBrushColor(dc, color);
        GetStockObject(18)
    }
}

thread_local! {
    // One bounded CPU tile per UI thread, not one GDI bitmap per control.
    static NEON_TILE: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

fn tile(
    dc: Handle,
    rect: Rect,
    background: u32,
    draw: impl FnOnce(&mut [u32], (i32, i32)),
) -> bool {
    let (width, height) = (rect.r - rect.l, rect.b - rect.t);
    if dc == 0 || width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 1_048_576 {
        return false;
    }
    NEON_TILE.with(|slot| {
        let Ok(mut pixels) = slot.try_borrow_mut() else {
            return false;
        };
        let size = (width * height) as usize;
        let additional = size.saturating_sub(pixels.len());
        if pixels.try_reserve(additional).is_err() {
            return false;
        }
        pixels.resize(size, background);
        pixels.fill(background);
        draw(&mut pixels, (width, height));
        let mut info = [0_u32; 10];
        info[..4].copy_from_slice(&[40, width as u32, (-height) as u32, 1 | (32 << 16)]);
        // SAFETY: bounded top-down opaque BGRX tile, borrowed HDC, no new
        // GDI resources. The synchronous call does not retain the pointer.
        unsafe {
            SetDIBitsToDevice(
                dc,
                rect.l,
                rect.t,
                width as u32,
                height as u32,
                0,
                0,
                0,
                height as u32,
                pixels.as_ptr(),
                info.as_ptr(),
                0,
            ) == height
        }
    })
}

fn button_pixels(
    pixels: &mut [u32],
    (width, height): (i32, i32),
    [background, fill, edge]: [u32; 3],
    focus: bool,
) {
    pixels.fill(background);
    let radius = (height as f32 * 0.24).clamp(2., 14.);
    let mut layer = |inset: f32, color: u32| {
        paint(
            pixels,
            (width, height),
            Shape::Rounded {
                bounds: [inset, inset, width as f32 - inset, height as f32 - inset],
                radius: (radius - inset).max(0.),
                colors: (color, color),
            },
        );
    };
    layer(0., edge);
    layer(1., fill);
    if focus && width >= 8 && height >= 8 {
        layer(2., edge);
        layer(3., fill);
    }
}

/// Shared ordinary Neon owner-draw push button. HWND state, caption, focus
/// and native accessibility remain owned by the original control. Callers
/// keep the original Windows/high-contrast and paint-failure fallback.
pub(in crate::win) fn paint_neon_button(
    dc: Handle,
    rect: Rect,
    colorrefs: [u32; 3],
    focus: bool,
) -> bool {
    let colors = colorrefs.map(bgr);
    tile(dc, rect, colors[0], |pixels, size| {
        button_pixels(pixels, size, colors, focus);
    })
}

fn paint_neon_check(dc: Handle, glyph: Rect, fill: u32, ink: u32) -> bool {
    let interior = inset(glyph, 1);
    tile(dc, interior, bgr(fill), |pixels, (w, h)| {
        let (w, h) = (w as f32, h as f32);
        stroke(
            pixels,
            (w as i32, h as i32),
            &[
                [w * 0.18, h * 0.49],
                [w * 0.42, h * 0.76],
                [w * 0.82, h * 0.21],
            ],
            (h / 14.).max(0.7),
            bgr(ink),
        );
    })
}

fn inset(mut rect: Rect, amount: i32) -> Rect {
    rect.l += amount;
    rect.t += amount;
    rect.r -= amount;
    rect.b -= amount;
    rect
}

fn draw(hwnd: Handle, dc: Handle) {
    let mut rect = Rect::default();
    // SAFETY: paint/print messages provide a valid HDC, and the HWND stays live
    // for this synchronous callback. All GDI state is restored before return.
    unsafe {
        if dc == 0 || GetClientRect(hwnd, &mut rect) == 0 || rect.r <= 0 || rect.b <= 0 {
            return;
        }
        let saved = SaveDC(dc);
        if saved == 0 {
            return;
        }
        let font = SendMessageW(hwnd, 0x31, 0, 0) as Handle;
        if font != 0 {
            SelectObject(dc, font);
        }
        let mut metrics = TextMetrics::default();
        let height = if GetTextMetricsW(dc, &mut metrics) != 0 {
            metrics.height.max(1)
        } else {
            14
        };
        // Follow the control's actual font, including the layout's constrained
        // scale. Using the monitor DPI alone would oversize the glyph after a
        // compact dialog has fitted itself to a smaller work area.
        let stroke = (height / 14).max(1);
        let gap = (height / 3).max(3);
        let size = height
            .min(rect.b - stroke * 4)
            .min(rect.r - stroke * 4)
            .max(1);
        let style = GetWindowLongPtrW(hwnd, -16) as u32;
        let state = SendMessageW(hwnd, 0xf2, 0, 0) as u32;
        let checked = SendMessageW(hwnd, 0xf0, 0, 0);
        let enabled = IsWindowEnabled(hwnd) != 0;
        let pressed = enabled && state & 4 != 0;
        let focused = enabled && state & 8 != 0;
        let background = bgr(BG);
        let ink = bgr(if enabled { WHITE } else { MUTED });
        let accent = bgr(if enabled { CYAN } else { MUTED });
        FillRect(dc, &rect, brush(dc, background));
        let left = if style & 0x20 != 0 {
            rect.r - size - stroke * 2
        } else {
            rect.l + stroke * 2
        };
        let glyph = Rect {
            l: left,
            t: (rect.b - size) / 2,
            r: left + size,
            b: (rect.b - size) / 2 + size,
        };
        FillRect(
            dc,
            &glyph,
            brush(dc, bgr(if pressed { BORDER } else { SURFACE })),
        );
        if enabled {
            FrameRect(
                dc,
                &glyph,
                brush(
                    dc,
                    if checked != 0 || pressed {
                        accent
                    } else {
                        bgr(MUTED)
                    },
                ),
            );
        } else {
            // A dotted outline distinguishes an unavailable control without
            // depending on the muted colour alone. The checked mark remains.
            SetTextColor(dc, accent);
            SetBkColor(dc, background);
            DrawFocusRect(dc, &glyph);
        }
        if checked == 2 {
            let bar = Rect {
                l: glyph.l + size / 4,
                r: glyph.r - size / 4,
                t: glyph.t + size / 2 - stroke,
                b: glyph.t + size / 2 + stroke,
            };
            FillRect(dc, &bar, brush(dc, accent));
        } else if checked == 1
            && !paint_neon_check(
                dc,
                glyph,
                bgr(if pressed { BORDER } else { SURFACE }),
                accent,
            )
        {
            let pen = CreatePen(0, (size / 7).max(1), accent);
            if pen != 0 {
                let old = SelectObject(dc, pen);
                MoveToEx(
                    dc,
                    glyph.l + size / 5,
                    glyph.t + size / 2,
                    std::ptr::null_mut(),
                );
                LineTo(dc, glyph.l + size * 2 / 5, glyph.t + size * 3 / 4);
                LineTo(dc, glyph.l + size * 4 / 5, glyph.t + size / 4);
                SelectObject(dc, old);
                DeleteObject(pen);
            }
        }
        let mut label_rect = rect;
        if style & 0x20 != 0 {
            label_rect.r = glyph.l - gap;
            label_rect.l += stroke * 2;
        } else {
            label_rect.l = glyph.r + gap;
            label_rect.r -= stroke * 2;
        }
        let mut label = [0u16; 1024];
        let count = GetWindowTextW(hwnd, label.as_mut_ptr(), label.len() as i32);
        SetTextColor(dc, ink);
        SetBkMode(dc, 1);
        // The real BUTTON retains its mnemonic/accessible name. Honour the
        // system's hidden-prefix state without inventing a second label.
        let prefix = if SendMessageW(hwnd, 0x129, 0, 0) & 2 != 0 {
            0x100000
        } else {
            0
        };
        DrawTextW(dc, label.as_ptr(), count, &mut label_rect, 0x8024 | prefix);
        if focused {
            FrameRect(dc, &inset(rect, stroke), brush(dc, accent));
        }
        RestoreDC(dc, saved);
    }
}

extern "system" fn checkbox_proc(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    high_contrast: usize,
) -> isize {
    // Preserve the native window procedure for all semantics, including
    // WM_GETOBJECT, BM_CLICK, keyboard input and check/focus state changes.
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, checkbox_proc, id) };
    } else if high_contrast == 0 {
        match msg {
            0xf => {
                let mut paint: Paint = unsafe { std::mem::zeroed() };
                let dc = unsafe { BeginPaint(hwnd, &mut paint) };
                draw(hwnd, dc);
                unsafe { EndPaint(hwnd, &paint) };
                return 0;
            }
            0x318 if lp & 1 == 0 || unsafe { IsWindowVisible(hwnd) } != 0 => {
                draw(hwnd, wp);
                return 0;
            }
            0x14 => return 1,
            _ => {}
        }
    }
    // Some native BUTTON state messages paint synchronously in the classic
    // implementation. Repaint after it has changed state, never before it.
    let result = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    if high_contrast == 0 && matches!(msg, 0x6..=0x8 | 0xa | 0xc | 0x30 | 0xf1 | 0xf3 | 0x128) {
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 1) };
    }
    result
}

// The native dropdown stays the real COMBOBOX. Paint only its closed face;
// the popup, selection, notification, keyboard, focus, UIA and HC paths
// still belong to Windows. rcButton is supplied by Windows (including RTL).
fn draw_combo(hwnd: Handle, dc: Handle) -> bool {
    let mut rect = Rect::default();
    // SAFETY: COMBOBOXINFO is initialized with its documented ABI size.
    let mut info: ComboInfo = unsafe { std::mem::zeroed() };
    info.bytes = std::mem::size_of::<ComboInfo>() as u32;
    unsafe {
        if dc == 0
            || GetClientRect(hwnd, &mut rect) == 0
            || GetComboBoxInfo(hwnd, &mut info) == 0
            || info.combo != hwnd
            || info.button.r <= info.button.l
            || info.button.b <= info.button.t
            || rect.r < 16
            || rect.b < 12
        {
            return false;
        }
        let selected = SendMessageW(hwnd, 0x147, 0, 0);
        let mut label = [0u16; 1024];
        let count = if selected < 0 {
            0
        } else {
            let len = SendMessageW(hwnd, 0x149, selected as usize, 0);
            if !(0..1024).contains(&len) {
                return false;
            }
            let copied = SendMessageW(
                hwnd,
                0x148,
                selected as usize,
                label.as_mut_ptr() as isize,
            );
            if copied != len {
                return false;
            }
            len as i32
        };
        let saved = SaveDC(dc);
        if saved == 0 {
            return false;
        }
        let enabled = IsWindowEnabled(hwnd) != 0;
        let dropped = SendMessageW(hwnd, 0x157, 0, 0) != 0;
        let focus = enabled && (GetFocus() == hwnd || dropped);
        let ink = if enabled { WHITE } else { MUTED };
        let edge = if focus { CYAN } else { BORDER };
        let painted = tile(dc, rect, BG, |pixels, size| {
            button_pixels(pixels, size, [BG, SURFACE, edge], focus);
            let cx = (info.button.l + info.button.r) as f32 * 0.5;
            let cy = (info.button.t + info.button.b) as f32 * 0.5;
            let radius = ((info.button.r - info.button.l).min(info.button.b - info.button.t)
                as f32 * 0.22)
                .clamp(2., 10.);
            let direction = if dropped { -1. } else { 1. };
            stroke(
                pixels,
                size,
                &[
                    [cx - radius, cy - radius * 0.45 * direction],
                    [cx, cy + radius * 0.45 * direction],
                    [cx + radius, cy - radius * 0.45 * direction],
                ],
                (radius / 5.).max(0.7),
                if focus { CYAN } else { MUTED },
            );
        });
        if painted {
            let font = SendMessageW(hwnd, 0x31, 0, 0) as Handle;
            if font != 0 {
                SelectObject(dc, font);
            }
            SetBkMode(dc, 1);
            SetTextColor(dc, bgr(ink));
            let mut label_rect = info.item;
            label_rect.l = (label_rect.l + 4).max(2);
            label_rect.r = (label_rect.r - 2).min(rect.r - 2);
            label_rect.t = label_rect.t.max(0);
            label_rect.b = label_rect.b.min(rect.b);
            if label_rect.l < label_rect.r && label_rect.t < label_rect.b {
                DrawTextW(dc, label.as_ptr(), count, &mut label_rect, 0x8824);
            }
        }
        RestoreDC(dc, saved);
        painted
    }
}

extern "system" fn combo_proc(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    high_contrast: usize,
) -> isize {
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, combo_proc, id) };
    } else if high_contrast == 0 {
        match msg {
            0xf => {
                let mut paint: Paint = unsafe { std::mem::zeroed() };
                let dc = unsafe { BeginPaint(hwnd, &mut paint) };
                if !draw_combo(hwnd, dc) {
                    unsafe { DefSubclassProc(hwnd, 0x318, dc, 0) };
                }
                unsafe { EndPaint(hwnd, &paint) };
                return 0;
            }
            0x318 if lp & 1 == 0 || unsafe { IsWindowVisible(hwnd) } != 0 => {
                if draw_combo(hwnd, wp) {
                    return 0;
                }
            }
            0x134 if wp != 0 => {
                // This changes the unselected popup colors only if Windows
                // asks this owner; selected items and scrollbars stay native.
                unsafe {
                    SetTextColor(wp, bgr(WHITE));
                    SetBkColor(wp, bgr(SURFACE));
                    SetBkMode(wp, 2);
                }
                return brush(wp, bgr(SURFACE)) as isize;
            }
            0x14 => return 1,
            _ => {}
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    // State lives exclusively in the real control. Paint after the native
    // state transition; do not synthesize any notification or selection.
    if high_contrast == 0
        && matches!(msg, 0x6..=0x8 | 0xa | 0xc | 0x30 | 0x100..=0x103
            | 0x14e | 0x14f | 0x201 | 0x202 | 0x20a)
    {
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }
    result
}

#[cfg(test)]
mod tests;
