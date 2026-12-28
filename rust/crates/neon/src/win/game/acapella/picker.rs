//! Explicit owner-window choice. Opening or dismissing this popup changes no
//! profile, starts no audio and never sends keys to a selected process.
use super::*;
use std::ffi::c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn CreatePopupMenu() -> Handle;
    fn AppendMenuW(menu: Handle, flags: u32, id: usize, text: *const u16) -> i32;
    fn DestroyMenu(menu: Handle) -> i32;
    fn TrackPopupMenuEx(
        menu: Handle,
        flags: u32,
        x: i32,
        y: i32,
        owner: Handle,
        params: *const c_void,
    ) -> u32;
}

struct Menu(Handle);
impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: this owns one menu created by CreatePopupMenu.
        unsafe { DestroyMenu(self.0) };
    }
}

fn caption(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect::<String>()
        .replace('&', "&&")
}

pub(in crate::win) fn choose(
    hwnd: Handle,
    labels: &[String],
    selected: Option<usize>,
) -> Result<Option<usize>, String> {
    if labels.is_empty() {
        return Err("Нет доступных вариантов.".into());
    }
    if labels.len() > 512 {
        return Err("Слишком много вариантов. Уточните список устройств или окон.".into());
    }
    // SAFETY: the native menu is owned by this synchronous UI call. Return
    // command IDs instead of delivering WM_COMMAND to another handler.
    unsafe {
        let menu = Menu(CreatePopupMenu());
        if menu.0 == 0 {
            return Err("Не удалось открыть список выбора.".into());
        }
        for (index, label) in labels.iter().enumerate() {
            let text = wide(&caption(label));
            let flags = if selected == Some(index) { 8 } else { 0 };
            if AppendMenuW(menu.0, flags, index + 1, text.as_ptr()) == 0 {
                return Err("Не удалось заполнить список выбора.".into());
            }
        }
        let mut rect = Rect::default();
        if GetClientRect(hwnd, &mut rect) == 0 {
            return Err("Окно настроек недоступно.".into());
        }
        let mut at = [rect.r / 2, rect.b / 3];
        if ClientToScreen(hwnd, &mut at) == 0 {
            return Err("Не удалось расположить список выбора.".into());
        }
        let picked = TrackPopupMenuEx(menu.0, 0x100 | 0x80, at[0], at[1], hwnd, std::ptr::null());
        Ok(picked
            .checked_sub(1)
            .map(|id| id as usize)
            .filter(|&id| id < labels.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_labels_never_define_accelerators_or_new_rows() {
        assert_eq!(caption("A&B\n\tC"), "A&&BC");
        assert_eq!(caption(&"я".repeat(300)).chars().count(), 240);
    }
}
