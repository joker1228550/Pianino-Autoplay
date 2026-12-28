//! Per-pixel alpha in an owned, non-activating popup. No global topmost
//! window, input injection, desktop capture or second message pump.
use crate::win::{Rect, wide};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    sync::{
        OnceLock,
        atomic::{AtomicIsize, Ordering},
    },
};

type H = usize;
const NAME: &str = "Pianino.Neon.Hud.M1";
const USER_DATA: i32 = -21;
const EX_STYLE: u32 = 0x80000 | 0x20 | 0x08000000 | 0x80;

#[repr(C)]
struct WindowClass {
    style: u32,
    proc: extern "system" fn(H, u32, H, isize) -> isize,
    cls: i32,
    extra: i32,
    module: H,
    icon: H,
    cursor: H,
    background: H,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
struct Monitor {
    bytes: u32,
    screen: Rect,
    work: Rect,
    flags: u32,
}

#[repr(C)]
struct MonitorEx {
    base: Monitor,
    device: [u16; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Display {
    pub device: String,
    pub screen: [i32; 4],
    pub work: [i32; 4],
    pub dpi: u32,
}

impl Display {
    pub(crate) fn contains(&self, [x, y]: [i32; 2]) -> bool {
        let [left, top, width, height] = self.screen;
        (left..left.saturating_add(width)).contains(&x)
            && (top..top.saturating_add(height)).contains(&y)
    }
    pub(crate) fn label(&self) -> String {
        let name = self.device.rsplit('\\').next().unwrap_or(&self.device);
        format!(
            "{} · {}×{} · {}%",
            name,
            self.screen[2],
            self.screen[3],
            self.dpi * 100 / 96
        )
    }
}

#[repr(C)]
struct BitmapInfo {
    bytes: u32,
    width: i32,
    height: i32,
    planes: u16,
    depth: u16,
    // BI_RGB, inferred size, default physical resolution, no palette.
    rest: [u32; 6],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> H;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        style_ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        owner: H,
        menu: H,
        module: H,
        param: H,
    ) -> H;
    fn DestroyWindow(hwnd: H) -> i32;
    fn DefWindowProcW(hwnd: H, msg: u32, wp: H, lp: isize) -> isize;
    fn ShowWindow(hwnd: H, cmd: i32) -> i32;
    fn IsWindowVisible(hwnd: H) -> i32;
    fn IsIconic(hwnd: H) -> i32;
    fn GetClientRect(hwnd: H, rect: *mut Rect) -> i32;
    fn ClientToScreen(hwnd: H, point: *mut [i32; 2]) -> i32;
    fn MonitorFromWindow(hwnd: H, flags: u32) -> H;
    fn GetMonitorInfoW(monitor: H, info: *mut Monitor) -> i32;
    fn EnumDisplayMonitors(
        dc: H,
        clip: *const Rect,
        callback: extern "system" fn(H, H, *const Rect, isize) -> i32,
        data: isize,
    ) -> i32;
    #[cfg_attr(target_pointer_width = "32", link_name = "GetWindowLongW")]
    fn GetWindowLongPtrW(hwnd: H, index: i32) -> isize;
    #[cfg_attr(target_pointer_width = "32", link_name = "SetWindowLongW")]
    fn SetWindowLongPtrW(hwnd: H, index: i32, value: isize) -> isize;
    fn UpdateLayeredWindow(
        hwnd: H,
        screen: H,
        pos: *const [i32; 2],
        size: *const [i32; 2],
        source: H,
        origin: *const [i32; 2],
        key: u32,
        blend: *const [u8; 4],
        flags: u32,
    ) -> i32;
}

#[link(name = "shcore")]
unsafe extern "system" {
    fn GetDpiForMonitor(monitor: H, kind: u32, x: *mut u32, y: *mut u32) -> i32;
}

pub(crate) fn displays(fallback_dpi: u32) -> Vec<Display> {
    extern "system" fn visit(monitor: H, _: H, _: *const Rect, data: isize) -> i32 {
        // SAFETY: synchronous callback with the caller's live exclusive pair.
        let (out, fallback) = unsafe { &mut *(data as *mut (Vec<Display>, u32)) };
        if out.len() >= 64 {
            return 0;
        }
        let mut info = MonitorEx {
            base: Monitor {
                bytes: size_of::<MonitorEx>() as u32,
                screen: Rect::default(),
                work: Rect::default(),
                flags: 0,
            },
            device: [0; 32],
        };
        if unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) } == 0 {
            return 1;
        }
        let len = info.device.iter().position(|&v| v == 0).unwrap_or(32);
        let device = String::from_utf16_lossy(&info.device[..len]);
        let area = |r: Rect| [r.l, r.t, r.r.saturating_sub(r.l), r.b.saturating_sub(r.t)];
        let (mut x, mut y) = (0, 0);
        let dpi = if unsafe { GetDpiForMonitor(monitor, 0, &mut x, &mut y) } == 0 && x != 0 {
            x
        } else {
            *fallback
        }
        .clamp(72, 384);
        let screen = area(info.base.screen);
        let work = area(info.base.work);
        if !device.is_empty() && work[2] > 0 && work[3] > 0 {
            out.push(Display {
                device,
                screen,
                work,
                dpi,
            });
        }
        1
    }
    let mut state: (Vec<Display>, u32) = (Vec::new(), fallback_dpi);
    // SAFETY: the callback is synchronous and does not retain the state.
    unsafe {
        EnumDisplayMonitors(
            0,
            null(),
            visit,
            (&mut state as *mut (Vec<Display>, u32)) as isize,
        )
    };
    state.0.sort_by(|a, b| {
        (a.screen[0], a.screen[1], &a.device).cmp(&(b.screen[0], b.screen[1], &b.device))
    });
    state.0
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: H) -> H;
    fn CreateDIBSection(
        dc: H,
        info: *const BitmapInfo,
        mode: u32,
        bits: *mut *mut u32,
        section: H,
        offset: u32,
    ) -> H;
    fn SelectObject(dc: H, obj: H) -> H;
    fn DeleteObject(obj: H) -> i32;
    fn DeleteDC(dc: H) -> i32;
    fn GdiFlush() -> i32;
    fn BitBlt(dst: H, x: i32, y: i32, w: i32, h: i32, src: H, x0: i32, y0: i32, op: u32) -> i32;
}

fn clip([x, y]: [i32; 2], area: Rect, work: Rect) -> Option<[i32; 4]> {
    let left = x.max(work.l);
    let top = y.max(work.t);
    let width = x.saturating_add(area.r).min(work.r).saturating_sub(left);
    let height = y.saturating_add(area.b).min(work.b).saturating_sub(top);
    (width > 0 && height > 0).then_some([left, top, width, height])
}

/// Physical screen coordinates. A monitor to the left of the primary one
/// legitimately has negative coordinates.
pub fn viewport(owner: H) -> Option<[i32; 4]> {
    let mut origin = [0, 0];
    let mut client = Rect::default();
    let mut info = Monitor {
        bytes: size_of::<Monitor>() as u32,
        screen: Rect::default(),
        work: Rect::default(),
        flags: 0,
    };
    // SAFETY: monitor, point and rectangle storage live for these calls.
    unsafe {
        if owner == 0
            || IsWindowVisible(owner) == 0
            || IsIconic(owner) != 0
            || GetClientRect(owner, &mut client) == 0
            || ClientToScreen(owner, &mut origin) == 0
            || GetMonitorInfoW(MonitorFromWindow(owner, 2), &mut info) == 0
        {
            return None;
        }
    }
    clip(origin, client, info.work)
}

extern "system" fn dispatch(hwnd: H, msg: u32, wp: H, lp: isize) -> isize {
    match msg {
        0x84 => -1, // WM_NCHITTEST: HTTRANSPARENT
        0x21 => 3,  // WM_MOUSEACTIVATE: MA_NOACTIVATE
        0x14 => 1,
        0x317 | 0x318 => {
            // SAFETY: only a fully painted DC is published in USER_DATA.
            // Copy the client's DIB to the caller's print DC, never the desktop.
            unsafe {
                let dc = GetWindowLongPtrW(hwnd, USER_DATA) as H;
                let mut r = Rect::default();
                if wp != 0 && dc != 0 && GetClientRect(hwnd, &mut r) != 0 {
                    BitBlt(wp, 0, 0, r.r, r.b, dc, 0, 0, 0x00cc0020);
                    GdiFlush();
                }
            }
            0
        }
        // SAFETY: forward untouched messages, including WM_NCDESTROY.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

struct Popup {
    hwnd: H,
    owner: H,
    cookie: isize,
}

impl Popup {
    fn new(owner: H) -> Result<Self, String> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        static NEXT_ID: AtomicIsize = AtomicIsize::new(1);
        let name = wide(NAME);
        // SAFETY: local class and terminated strings are valid throughout
        // registration and creation. No Rust pointers are kept by the window.
        unsafe {
            let module = GetModuleHandleW(null());
            let registered = REGISTERED.get_or_init(|| {
                RegisterClassW(&WindowClass {
                    style: 0,
                    proc: dispatch,
                    cls: 0,
                    extra: size_of::<isize>() as i32,
                    module,
                    icon: 0,
                    cursor: 0,
                    background: 0,
                    menu: null(),
                    name: name.as_ptr(),
                }) != 0
            });
            if !registered || owner == 0 {
                return Err("Не удалось зарегистрировать окно HUD".into());
            }
            let hwnd = CreateWindowExW(
                EX_STYLE,
                name.as_ptr(),
                wide("Pianino HUD").as_ptr(),
                0x80000000,
                0,
                0,
                1,
                1,
                owner,
                0,
                module,
                0,
            );
            if hwnd == 0 {
                return Err("Не удалось открыть окно HUD".into());
            }
            let cookie = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            SetWindowLongPtrW(hwnd, 0, cookie);
            if cookie == 0 || GetWindowLongPtrW(hwnd, 0) != cookie {
                DestroyWindow(hwnd);
                return Err("Не удалось связать окно HUD".into());
            }
            Ok(Self {
                hwnd,
                owner,
                cookie,
            })
        }
    }

    fn alive(&self) -> bool {
        // SAFETY: the owner may have destroyed its popup already. Reject
        // recycled HWNDs before hiding or destroying an unrelated window.
        unsafe { GetWindowLongPtrW(self.hwnd, 0) == self.cookie }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        if self.alive() {
            // SAFETY: only the creating UI thread owns this popup and its DC.
            unsafe {
                SetWindowLongPtrW(self.hwnd, USER_DATA, 0);
                DestroyWindow(self.hwnd);
            }
        }
    }
}

pub(crate) struct Dib {
    dc: H,
    bitmap: H,
    previous: H,
    pixels: *mut u32,
    size: [i32; 2],
}

impl Dib {
    pub(crate) fn context(&self) -> H {
        self.dc
    }

    /// Export only the previously submitted, owner-thread DIB. No repaint.
    pub(crate) fn write_frame(&self, variable: &str) -> Option<()> {
        use std::io::Write;
        let dest = std::env::var_os(variable)?;
        let [w, h] = self.size;
        // SAFETY: top-down 32-bit DIB with bounded positive size, flushed
        // synchronously on the drawing thread between paints.
        let bytes = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.pixels.cast::<u8>(), (w * h * 4) as usize)
        };
        std::fs::File::create_new(dest).ok()?.write_all(bytes).ok()
    }

    // Flush pending GDI primitives before reading their background for a
    // software label. Only the owner thread may draw into this private DC.
    pub(crate) fn pixels_mut(&mut self) -> &mut [u32] {
        // SAFETY: the top-down 32-bit DIB has a positive, checked area.
        // The caller finishes the CPU draw before submitting more GDI work.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, (self.size[0] * self.size[1]) as usize)
        }
    }

    // No outstanding GDI work may touch the bitmap during the CPU phase.
    pub(crate) fn draw_mask(&mut self, draw: impl FnOnce(H)) -> &[u32] {
        // SAFETY: exclusively borrowed, owning DIB, with GDI flushed before access.
        unsafe {
            GdiFlush();
            self.pixels
                .write_bytes(0, (self.size[0] * self.size[1]) as usize);
            draw(self.dc);
            GdiFlush();
            std::slice::from_raw_parts(self.pixels, (self.size[0] * self.size[1]) as usize)
        }
    }

    pub(crate) fn new(size: [i32; 2]) -> Result<Self, String> {
        let [width, height] = size;
        if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 16_777_216 {
            return Err("Недопустимый размер HUD".into());
        }
        let info = BitmapInfo {
            bytes: size_of::<BitmapInfo>() as u32,
            width,
            height: -height,
            planes: 1,
            depth: 32,
            rest: [0; 6],
        };
        let mut pixels = null_mut();
        // SAFETY: top-down, 32-bit BI_RGB has exactly width words per scanline.
        // The DIB and its pointer remain live until restored and deleted below.
        unsafe {
            let dc = CreateCompatibleDC(0);
            if dc == 0 {
                return Err("Не удалось создать контекст HUD".into());
            }
            let bitmap = CreateDIBSection(dc, &info, 0, &mut pixels, 0, 0);
            if bitmap == 0 || pixels.is_null() {
                if bitmap != 0 {
                    DeleteObject(bitmap);
                }
                DeleteDC(dc);
                return Err("Не удалось выделить буфер HUD".into());
            }
            let previous = SelectObject(dc, bitmap);
            if previous == 0 || previous == H::MAX {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err("Не удалось выбрать буфер HUD".into());
            }
            // Initialise padding and the background before any CPU read.
            pixels.write_bytes(0, (width * height) as usize);
            Ok(Self {
                dc,
                bitmap,
                previous,
                pixels,
                size,
            })
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: no callback can still access this bitmap when it is replaced.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

#[derive(Default)]
pub struct Layer {
    popup: Option<Popup>,
    dib: Option<Dib>,
}

impl Layer {
    /// CI-only owner request. Copy the exact premultiplied bytes previously
    /// submitted to UpdateLayeredWindow, with no new paint or desktop capture.
    pub fn snapshot(&self) -> Option<()> {
        let p = self.popup.as_ref().filter(|p| p.alive())?;
        let dib = self.dib.as_ref()?;
        // SAFETY: synchronous owner-thread query of the live popup and its DC.
        unsafe {
            if IsWindowVisible(p.hwnd) == 0
                || GetWindowLongPtrW(p.hwnd, USER_DATA) != dib.dc as isize
            {
                return None;
            }
        }
        dib.write_frame("PIANINO_HUD_FRAME")
    }

    pub fn hide(&mut self) {
        if let Some(p) = self.popup.as_ref().filter(|p| p.alive()) {
            // SAFETY: SW_HIDE on the UI thread leaves the reusable DIB intact.
            unsafe {
                ShowWindow(p.hwnd, 0);
            }
        }
    }

    /// The callback must produce premultiplied 0xAARRGGBB. When mixing GDI
    /// and CPU drawing, flush GDI before accessing its pixels in the callback.
    pub fn show(
        &mut self,
        owner: H,
        bounds: [i32; 4],
        opacity: u8,
        draw: impl FnOnce(H, &mut [u32]),
    ) -> Result<(), String> {
        let [x, y, width, height] = bounds;
        let size = [width, height];
        if self
            .popup
            .as_ref()
            .is_none_or(|p| p.owner != owner || !p.alive())
        {
            self.popup = Some(Popup::new(owner)?);
        }
        let hwnd = self.popup.as_ref().expect("popup just created").hwnd;
        // SAFETY: keep the DIB private during resize and mutable pixel access.
        unsafe {
            SetWindowLongPtrW(hwnd, USER_DATA, 0);
        }
        if self.dib.as_ref().is_none_or(|d| d.size != size) {
            self.dib = Some(Dib::new(size)?);
        }
        let dib = self.dib.as_mut().expect("DIB just created");
        // SAFETY: the selected DIB stores width*height aligned words. Only
        // this UI thread writes them. No client pointer outlives draw.
        unsafe {
            GdiFlush();
            let buf = std::slice::from_raw_parts_mut(dib.pixels, (width * height) as usize);
            buf.fill(0);
            draw(dib.dc, buf);
            GdiFlush();
            let blend = [0, 0, opacity, 1]; // AC_SRC_OVER, AC_SRC_ALPHA
            if UpdateLayeredWindow(hwnd, 0, &[x, y], &size, dib.dc, &[0, 0], 0, &blend, 2) == 0 {
                let error = std::io::Error::last_os_error();
                ShowWindow(hwnd, 0);
                return Err(format!("Ошибка показа HUD. {error}"));
            }
            SetWindowLongPtrW(hwnd, USER_DATA, dib.dc as isize);
            if IsWindowVisible(hwnd) == 0 {
                ShowWindow(hwnd, 4); // SW_SHOWNOACTIVATE
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_area_clips_negative_origin_and_taskbar() {
        let work = Rect {
            l: -1920,
            t: -100,
            r: 0,
            b: 940,
        };
        let area = Rect {
            l: 0,
            t: 0,
            r: 1024,
            b: 768,
        };
        assert_eq!(clip([-2000, 300], area, work), Some([-1920, 300, 944, 640]));
        assert_eq!(clip([0, 300], area, work), None);
        assert_eq!(clip([-1100, -868], area, work), None);
    }

    #[test]
    fn dib_storage_and_invalid_dimensions() {
        assert_eq!(size_of::<BitmapInfo>(), 40);
        assert_eq!(size_of::<Monitor>(), 40);
        assert!(Dib::new([0, 200]).is_err());
        assert!(Dib::new([i32::MAX, 2]).is_err());
        assert!(Dib::new([2, i32::MIN]).is_err());
    }
}
