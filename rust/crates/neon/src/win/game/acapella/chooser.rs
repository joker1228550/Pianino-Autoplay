//! Native keyboard-accessible selection menu. No action is delivered to
//! a target: the menu returns a bounded index or cancellation.
use super::*;
#[link(name = "user32")]
unsafe extern "system" {
    fn CreatePopupMenu() -> usize;
    fn AppendMenuW(menu: usize, flags: u32, id: usize, text: *const u16) -> i32;
    fn DestroyMenu(menu: usize) -> i32;
    fn TrackPopupMenuEx(
        menu: usize,
        flags: u32,
        x: i32,
        y: i32,
        owner: Handle,
        params: usize,
    ) -> u32;
}
struct Menu(usize);
impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: unique owned native menu; released on all paths.
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

fn caption(label: &str) -> Vec<u16> {
    // Do not interpret ampersands as menu accelerators, or allow embedded
    // newlines/tabs from an endpoint or process title to alter the rows.
    let s: String = label
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    wide(&s.replace('&', "&&"))
}

pub(super) fn pick(
    hwnd: Handle,
    page: Page,
    key: usize,
    labels: &[String],
    selected: Option<usize>,
) -> Result<Option<usize>, String> {
    if labels.is_empty() || labels.len() > 256 || selected.is_some_and(|i| i >= labels.len()) {
        return Err("Список устройств или окон недоступен.".into());
    }
    let bounds = client_layout(hwnd)
        .accessible_p09_buttons(page)
        .into_iter()
        .find(|(id, _)| *id == key)
        .ok_or("Кнопка выбора недоступна.")?
        .1;
    let mut point = [bounds.x as i32, (bounds.y + bounds.height) as i32];
    // SAFETY: the current UI thread owns the window; the point and
    // each menu caption remain valid through their respective calls.
    if unsafe { ClientToScreen(hwnd, &mut point) } == 0 {
        return Err("Не удалось определить положение списка.".into());
    }
    let menu = Menu(unsafe { CreatePopupMenu() });
    if menu.0 == 0 {
        return Err("Не удалось открыть список.".into());
    }
    for (index, label) in labels.iter().enumerate() {
        let text = caption(label);
        let flags = if selected == Some(index) { 8 } else { 0 };
        if unsafe { AppendMenuW(menu.0, flags, index + 1, text.as_ptr()) } == 0 {
            return Err("Не удалось заполнить список.".into());
        }
    }
    // TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON. A cancelled list
    // returns zero and does not change the draft or send WM_COMMAND.
    let result = unsafe { TrackPopupMenuEx(menu.0, 0x182, point[0], point[1], hwnd, 0) };
    if result == 0 {
        return Ok(None);
    }
    let index = result as usize - 1;
    if index >= labels.len() {
        return Err("Некорректный выбор.".into());
    }
    Ok(Some(index))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_choice_caption_escapes_accelerators_and_control_text() {
        assert_eq!(caption("A&B\t\n\0"), wide("A&&B"));
        assert_eq!(caption(&"x".repeat(300)).len(), 201);
    }
}
