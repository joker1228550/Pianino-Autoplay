use super::*;

pub(super) const WIDTH: i32 = 920;
pub(super) const HEIGHT: i32 = 674;
pub(super) const STYLE: u32 = 0x00ca0000;
pub(super) const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;

#[link(name = "user32")]
unsafe extern "system" {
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
    pub(super) fn DeleteObject(object: Handle) -> i32;
}

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

pub(super) struct Control {
    pub id: usize,
    pub class: &'static str,
    pub text: &'static str,
    pub style: u32,
    rect: [i32; 4],
}

pub(super) fn controls() -> [Control; 18] {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    let button = TAB | 0xb;
    let list = TAB | 1 | 0x100 | 0x200000 | 0x800000;
    let read_only = TAB | 4 | 0x40 | 0x800 | 0x200000 | 0x800000;
    [
        c(201, "STATIC", "История и прогресс", 0, [20, 12, 880, 28]),
        c(
            ATTEMPTS,
            "BUTTON",
            "История попыток",
            button,
            [20, 50, 270, 34],
        ),
        c(
            REVIEWS,
            "BUTTON",
            "Сохранённые разборы",
            button,
            [300, 50, 290, 34],
        ),
        c(
            RECORDS,
            "BUTTON",
            "Фиксированные рекорды",
            button,
            [600, 50, 300, 34],
        ),
        c(STATUS, "STATIC", "Читаем историю…", 0, [20, 94, 880, 36]),
        c(
            ROWS,
            "LISTBOX",
            "Попытки выбранного раздела",
            list,
            [20, 138, 880, 140],
        ),
        c(PREVIOUS, "BUTTON", "Предыдущие", button, [20, 286, 130, 28]),
        c(NEXT, "BUTTON", "Следующие", button, [160, 286, 130, 28]),
        c(ROW_PAGE, "STATIC", "Нет записей", 0, [304, 289, 440, 24]),
        c(REFRESH, "BUTTON", "Обновить", button, [760, 286, 140, 28]),
        c(
            INFORMATION,
            "EDIT",
            "Выберите попытку",
            read_only,
            [20, 326, 880, 115],
        ),
        c(
            PROGRESS,
            "EDIT",
            "Сравнение выбранной попытки",
            read_only,
            [20, 451, 880, 70],
        ),
        c(
            205,
            "STATIC",
            "События выбранного сохранённого разбора",
            0,
            [20, 528, 880, 20],
        ),
        c(
            EVENTS,
            "LISTBOX",
            "Сохранённые события",
            list,
            [20, 550, 880, 66],
        ),
        c(
            EVENT_PREVIOUS,
            "BUTTON",
            "События ←",
            button,
            [20, 626, 110, 30],
        ),
        c(
            EVENT_NEXT,
            "BUTTON",
            "События →",
            button,
            [140, 626, 110, 30],
        ),
        c(
            LEARNING,
            "BUTTON",
            "Открыть в обучении",
            button,
            [460, 626, 260, 32],
        ),
        c(CLOSE, "BUTTON", "Закрыть", button, [750, 626, 150, 32]),
    ]
}

fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}

pub(super) fn layout(hwnd: Handle, owner: Handle) {
    let Some(_layout) = modal_owner::LayoutGuard::enter() else {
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
        SetWindowPos(
            hwnd,
            0,
            (origin.l + (origin.r - origin.l - width) / 2).max(info.work.l),
            (origin.t + (origin.b - origin.t - height) / 2).max(info.work.t),
            width,
            height,
            0x14,
        );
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
    let old = PANEL.with(|slot| {
        slot.try_borrow_mut().ok().and_then(|mut slot| {
            let panel = slot.as_mut().filter(|p| p.hwnd == hwnd)?;
            panel.dpi = dpi;
            Some(std::mem::replace(&mut panel.font, font))
        })
    });
    let Some(old) = old else {
        if font != 0 {
            unsafe { DeleteObject(font) };
        }
        return;
    };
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
