use super::*;
pub(super) const WIDTH: i32 = 780;
pub(super) const HEIGHT: i32 = 600;
pub(super) const STYLE: u32 = 0x00ca0000;
pub(super) const EX: u32 = 0x00010000;
pub(super) const PALETTE: theme::Style = theme::Style {
    primary: &[START, ANALYZE],
    text: &[201, 202, 203, 204, 205, 206, CONSENT, CONTENTS],
    status: STATUS,
    source: STATUS,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    pub(super) fn EnableWindow(hwnd: Handle, enabled: i32) -> i32;
    pub(super) fn IsWindow(hwnd: Handle) -> i32;
    pub(super) fn IsWindowEnabled(hwnd: Handle) -> i32;
    pub(super) fn DestroyWindow(hwnd: Handle) -> i32;
    pub(super) fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    pub(super) fn SetForegroundWindow(hwnd: Handle) -> i32;
    pub(super) fn SetFocus(hwnd: Handle) -> Handle;
    pub(super) fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    pub(super) fn IsDialogMessageW(hwnd: Handle, message: *mut Msg) -> i32;
    fn GetWindowTextLengthW(hwnd: Handle) -> i32;
    fn GetWindowTextW(hwnd: Handle, buffer: *mut u16, length: i32) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateFontW(
        h: i32,
        w: i32,
        escape: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
    pub(super) fn DeleteObject(object: Handle) -> i32;
    fn GetStockObject(kind: i32) -> Handle;
}
#[repr(C)]
#[derive(Default)]
struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoCreateGuid(guid: *mut Guid) -> i32;
}

pub(super) fn nonce() -> Result<String, String> {
    let mut value = Guid::default();
    // SAFETY: a writable, correctly sized GUID. No COM object is returned.
    if unsafe { CoCreateGuid(&mut value) } < 0 {
        return Err("Не удалось создать имя новой записи.".into());
    }
    Ok(format!(
        "{:08x}{:04x}{:04x}{}",
        value.a,
        value.b,
        value.c,
        pianino_neon::audio_diagnostics::hex(&value.d)
    ))
}
pub(super) fn child(hwnd: Handle, id: usize) -> Handle {
    unsafe { GetDlgItem(hwnd, id as i32) }
}
pub(super) fn put(hwnd: Handle, id: usize, text: &str) {
    unsafe {
        SetWindowTextW(child(hwnd, id), wide(text).as_ptr());
    }
}
pub(super) fn checked(hwnd: Handle, id: usize) -> bool {
    unsafe { SendMessageW(child(hwnd, id), 0xf0, 0, 0) == 1 }
}
pub(super) fn selection(hwnd: Handle, id: usize) -> Option<usize> {
    usize::try_from(unsafe { SendMessageW(child(hwnd, id), 0x147, 0, 0) }).ok()
}
pub(super) fn text(hwnd: Handle, id: usize) -> Result<String, String> {
    let h = child(hwnd, id);
    let n = unsafe { GetWindowTextLengthW(h) };
    if !(0..=32768).contains(&n) {
        return Err("Слишком длинное поле.".into());
    }
    let mut value = vec![0u16; n as usize + 1];
    if unsafe { GetWindowTextW(h, value.as_mut_ptr(), n + 1) } != n {
        return Err("Поле изменилось при чтении.".into());
    }
    String::from_utf16(&value[..n as usize]).map_err(|_| "Неверный текст поля.".into())
}
pub(super) fn path(hwnd: Handle, id: usize) -> Result<PathBuf, String> {
    let value = PathBuf::from(text(hwnd, id)?);
    if !value.is_absolute()
        || value
            .to_str()
            .is_none_or(|s| s.chars().any(char::is_control))
    {
        return Err("Выберите полный локальный путь.".into());
    }
    Ok(value)
}
pub(super) fn add(hwnd: Handle, id: usize, value: &str) {
    unsafe {
        SendMessageW(child(hwnd, id), 0x143, 0, wide(value).as_ptr() as isize);
    }
}

pub(super) struct Control {
    pub id: usize,
    pub class: &'static str,
    pub text: &'static str,
    pub style: u32,
    pub rect: [i32; 4],
}
pub(super) fn controls() -> [Control; 26] {
    let label = |id, text, x, y, w, h| Control {
        id,
        class: "STATIC",
        text,
        style: 0,
        rect: [x, y, w, h],
    };
    let button = |id, text, x, y, w| Control {
        id,
        class: "BUTTON",
        text,
        style: 0x1000b,
        rect: [x, y, w, 32],
    };
    let edit = |id, x, y, w| Control {
        id,
        class: "EDIT",
        text: "",
        style: 0x00810080,
        rect: [x, y, w, 26],
    };
    [
        label(
            201,
            "Записываемый звуковой выход — выберите явно",
            18,
            10,
            744,
            20,
        ),
        Control {
            id: ENDPOINT,
            class: "COMBOBOX",
            text: "",
            style: 0x00210003,
            rect: [18, 36, 608, 26],
        },
        button(REFRESH, "Обновить", 638, 34, 124),
        label(
            202,
            "Папка записи: новая кнопкой «Новая…» или сохранённая кнопкой «Открыть…»",
            18,
            72,
            744,
            20,
        ),
        edit(ROOT, 18, 96, 608),
        button(NEW, "Новая…", 638, 94, 124),
        label(
            203,
            "Будет записан общий звук выбранного выхода, включая другие приложения.\r\nМикрофон напрямую не захватывается. WAV и журнал сохраняются локально.",
            18,
            134,
            744,
            40,
        ),
        Control {
            id: CONSENT,
            class: "BUTTON",
            text: "Согласен на запись общего звука этого выхода",
            style: 0x10003,
            rect: [18, 176, 500, 26],
        },
        label(204, "Длительность, с", 530, 178, 155, 24),
        edit(SECONDS, 700, 176, 62),
        button(START, "Записать", 18, 214, 110),
        button(STOP, "Остановить", 140, 214, 110),
        button(CANCEL, "Отмена", 262, 214, 110),
        button(INSPECT, "Проверить", 384, 214, 116),
        button(RECOVER, "Восстановить", 512, 214, 126),
        button(OPEN, "Открыть…", 650, 214, 112),
        label(
            205,
            "Состояние записи и результат анализа",
            18,
            254,
            744,
            20,
        ),
        Control {
            id: CONTENTS,
            class: "EDIT",
            text: "",
            style: 0x00a10844,
            rect: [18, 278, 744, 134],
        },
        label(
            206,
            "После записи: движок и локальная модель (папка Dettato или файл ONNX Basic Pitch)",
            18,
            424,
            744,
            20,
        ),
        Control {
            id: ENGINE,
            class: "COMBOBOX",
            text: "",
            style: 0x00210003,
            rect: [18, 450, 180, 26],
        },
        edit(MODEL, 210, 450, 416),
        button(PICK_MODEL, "Модель…", 638, 448, 124),
        button(ANALYZE, "Распознать и сравнить", 18, 490, 300),
        button(CLOSE, "Закрыть", 638, 490, 124),
        label(STATUS, "", 18, 534, 744, 54),
        label(207, "Dettato — экспериментальный движок", 330, 494, 296, 24),
    ]
}

pub(super) fn layout(hwnd: Handle) {
    let Some(identity) = IDENTITY.get().filter(|p| p.hwnd == hwnd) else {
        return;
    };
    if RETIRED.get() == Some(identity)
        || LAYOUT_ACTIVE.get()
        || PANEL.with(|s| s.try_borrow_mut().is_err())
    {
        return;
    }
    struct LayoutGuard;
    impl Drop for LayoutGuard {
        fn drop(&mut self) {
            LAYOUT_ACTIVE.set(false);
        }
    }
    LAYOUT_ACTIVE.set(true);
    let _guard = LayoutGuard;
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let scale = |n: i32| ((i64::from(n) * i64::from(dpi) + 48) / 96) as i32;
    let mut rect = Rect {
        l: 0,
        t: 0,
        r: scale(WIDTH),
        b: scale(HEIGHT),
    };
    unsafe {
        AdjustWindowRectExForDpi(&mut rect, STYLE, 0, EX, dpi);
        SetWindowPos(hwnd, 0, 0, 0, rect.r - rect.l, rect.b - rect.t, 0x16);
    }
    let alive = || IDENTITY.get() == Some(identity) && RETIRED.get() != Some(identity);
    if !alive() {
        return;
    }
    let font = unsafe {
        CreateFontW(
            -scale(15),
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
        if !alive() {
            break;
        }
        let [x, y, w, h] = control.rect;
        unsafe {
            MoveWindow(
                child(hwnd, control.id),
                scale(x),
                scale(y),
                scale(w),
                scale(if control.class == "COMBOBOX" { 220 } else { h }),
                1,
            );
        }
        if !alive() {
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
    let adopted = PANEL.with(|s| {
        let mut s = s.try_borrow_mut().ok()?;
        s.as_mut()
            .filter(|p| p.identity() == identity && RETIRED.get() != Some(identity))
            .map(|p| std::mem::replace(&mut p.font, font))
    });
    // A synchronous MoveWindow/WM_SETFONT can destroy the native dialog.
    // An unadopted new font still belongs to this invocation.
    let discard = adopted.unwrap_or(font);
    if discard != 0 {
        unsafe {
            DeleteObject(discard);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_visible_control_has_separate_bounded_geometry() {
        let values = controls();
        let mut ids = std::collections::BTreeSet::new();
        for (i, a) in values.iter().enumerate() {
            assert!(ids.insert(a.id));
            let [x, y, w, h] = a.rect;
            assert!(x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= WIDTH && y + h <= HEIGHT);
            for b in &values[..i] {
                let [bx, by, bw, bh] = b.rect;
                assert!(
                    x >= bx + bw || bx >= x + w || y >= by + bh || by >= y + h,
                    "controls {} and {} overlap",
                    a.id,
                    b.id
                );
            }
        }
        assert!(values.iter().find(|v| v.id == CONTENTS).unwrap().style & 0x800 != 0);
    }
}
