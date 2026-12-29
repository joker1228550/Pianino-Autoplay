//! Explicit old-text timing rules. The panel owns a candidate; only Apply
//! updates the captured editor. Text, rules, and their Undo history stay in
//! the document, while the next-nudge preference stays in the local profile.
use super::*;
use crate::legacy_timing_settings::{self as model, Editor as Preference, Store};
use crate::notes::writing::EditorRevision;
use pianino_midi::legacy::timing::{Direction, Rules};
use std::cell::Cell;

// Shared native palette, button painting, high contrast and checkbox handling.
use super::playback_settings::theme;
const PALETTE: theme::Style = theme::Style {
    primary: &[IMPORT, SAVE],
    text: &[201, LOOP, CURRENT],
    status: STATUS,
    source: SOURCE,
};

const NORMAL: usize = 1101;
const FAST: usize = 1102;
const PAUSES: usize = 1103;
const CHARACTER: usize = 1104;
const MILLISECONDS: usize = 1105;
const SET: usize = 1106;
const REMOVE: usize = 1107;
const CLEAR: usize = 1108;
const SLOWER: usize = 1109;
const FASTER: usize = 1110;
const PAUSES_SLOWER: usize = 1111;
const PAUSES_FASTER: usize = 1112;
const LOOP: usize = 1113; // Shared theme's checkbox ID; this is not playback repeat.
const IMPORT: usize = 1114;
const SAVE: usize = 1115;
const CANCEL: usize = 1116;
const STATUS: usize = 1117;
const SOURCE: usize = 1118;
const CURRENT: usize = 1119;
const RESET: usize = 1120;
const METRIC: u32 = 0x817e;
const WIDTH: i32 = 680;
const HEIGHT: i32 = 590;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const BUTTON: u32 = TAB | 0xb;
const STALE: &str = "Текст или композиция изменились. Закройте панель и откройте правила снова.";

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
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
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, max: i32) -> i32;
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
    ci: bool,
    rules: Rules,
    expected: EditorRevision,
    preference: Result<Preference, String>,
    selected: Option<char>,
    notice: String,
    error: bool,
    applied: u32,
    font: Handle,
    dpi: u32,
}
impl Drop for Panel {
    fn drop(&mut self) {
        if self.font != 0 {
            // Outer reap follows native destruction and every borrowed layout callback.
            unsafe { DeleteObject(self.font) };
        }
    }
}
thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<Handle> = const { Cell::new(0) };
    static RETIRED: Cell<Handle> = const { Cell::new(0) };
}

fn path(ci: bool) -> Option<PathBuf> {
    if ci {
        std::env::var_os("PIANINO_LEGACY_TIMING_PROFILE")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    } else {
        sc::location().map(|path| path.with_file_name(model::NAME))
    }
}
fn current(hwnd: Handle) -> bool {
    WINDOW.get() == hwnd && RETIRED.get() != hwnd && unsafe { IsWindow(hwnd) != 0 }
}
fn child(hwnd: Handle, id: usize) -> Handle {
    if !current(hwnd) {
        return 0;
    }
    // SAFETY: stable IDs owned by this top-level window.
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, value: &str) -> bool {
    let target = child(hwnd, id);
    if target == 0 {
        return false;
    }
    unsafe { SetWindowTextW(target, wide(value).as_ptr()) };
    current(hwnd)
}
fn send_child(hwnd: Handle, id: usize, message: u32, wp: usize, lp: isize) -> bool {
    let target = child(hwnd, id);
    if target == 0 {
        return false;
    }
    unsafe { SendMessageW(target, message, wp, lp) };
    current(hwnd)
}
fn text(hwnd: Handle, id: usize) -> String {
    let mut value = [0u16; 64];
    let length = unsafe { GetWindowTextW(child(hwnd, id), value.as_mut_ptr(), value.len() as i32) };
    String::from_utf16_lossy(&value[..length.max(0) as usize])
}
fn number(hwnd: Handle, id: usize) -> Result<u32, String> {
    text(hwnd, id)
        .trim()
        .parse()
        .map_err(|_| "Введите целую длительность в миллисекундах.".into())
}
fn check(hwnd: Handle, value: bool) {
    unsafe { SendMessageW(child(hwnd, LOOP), 0xf1, usize::from(value), 0) };
}
fn checked(hwnd: Handle) -> bool {
    unsafe { SendMessageW(child(hwnd, LOOP), 0xf0, 0, 0) == 1 }
}
fn pause_label(character: char) -> String {
    if character == ' ' {
        "Пробел".into()
    } else if character.is_control()
        || character.is_whitespace()
        || matches!(character, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    {
        format!("U+{:04X}", u32::from(character))
    } else {
        format!("«{character}»")
    }
}

impl Panel {
    fn select_pause(&mut self) {
        let index = unsafe { SendMessageW(child(self.hwnd, PAUSES), 0x188, 0, 0) };
        self.selected = usize::try_from(index)
            .ok()
            .and_then(|index| self.rules.delays.get(index))
            .map(|pause| pause.character);
        self.pause_fields();
    }
    fn pause_fields(&self) {
        let selected = self.selected.and_then(|character| {
            self.rules
                .delays
                .iter()
                .find(|pause| pause.character == character)
        });
        put(
            self.hwnd,
            CHARACTER,
            &selected.map_or_else(String::new, |pause| pause.character.to_string()),
        );
        put(
            self.hwnd,
            MILLISECONDS,
            &selected.map_or(0, |pause| pause.milliseconds).to_string(),
        );
        unsafe { EnableWindow(child(self.hwnd, REMOVE), i32::from(selected.is_some())) };
    }
    fn update(&self) {
        let hwnd = self.hwnd;
        if !put(hwnd, NORMAL, &self.rules.normal_ms.to_string())
            || !put(hwnd, FAST, &self.rules.fast_ms.to_string())
        {
            return;
        }
        if !put(
            hwnd,
            CURRENT,
            &format!(
                "Удержание: {} мс · Подстановок: {} · Сохраняются вместе с правилами",
                self.rules.hold_ms,
                self.rules.mappings.len()
            ),
        ) {
            return;
        }
        // The bounded legacy table can contain many symbols. Rebuild its
        // native rows without repainting after each insertion. Each message
        // can destroy the page: never retain a child HWND across callbacks.
        if !send_child(hwnd, PAUSES, 0xb, 0, 0) || !send_child(hwnd, PAUSES, 0x184, 0, 0) {
            return;
        }
        for (index, pause) in self.rules.delays.iter().enumerate() {
            let label = format!(
                "{}    {} мс    {}",
                pause_label(pause.character),
                pause.milliseconds,
                if pause.manual {
                    "ручная"
                } else {
                    "из документа"
                }
            );
            if !send_child(hwnd, PAUSES, 0x180, 0, wide(&label).as_ptr() as isize) {
                return;
            }
            if self.selected == Some(pause.character) && !send_child(hwnd, PAUSES, 0x186, index, 0)
            {
                return;
            }
        }
        if !send_child(hwnd, PAUSES, 0xb, 1, 0) {
            return;
        }
        let list = child(hwnd, PAUSES);
        if list == 0 {
            return;
        }
        // A null HWND means all windows to InvalidateRect, not a no-op.
        invalidate(list);
        self.pause_fields();
        self.update_preference();
        if put(hwnd, STATUS, &self.notice) {
            invalidate(hwnd);
        }
    }
    fn update_preference(&self) {
        let hwnd = self.hwnd;
        let mut can_import = false;
        if let Ok(preference) = &self.preference {
            check(hwnd, preference.draft.apply_tempo_to_customization);
            if let Some(legacy) = &preference.legacy {
                put(
                    hwnd,
                    SOURCE,
                    &format!(
                        "Прежнее значение: {} · Профиль {}{}",
                        legacy.label(),
                        legacy.release(),
                        if legacy.backup() {
                            " · копия"
                        } else {
                            ""
                        }
                    ),
                );
                can_import = legacy.available();
            } else {
                put(
                    hwnd,
                    SOURCE,
                    "Прежнее значение не предложено. Выбор сохраняется в текущем профиле.",
                );
            }
        } else {
            put(
                hwnd,
                SOURCE,
                "Параметр не прочитан. Исходный файл оставлен без изменений.",
            );
        }
        for id in [
            NORMAL,
            FAST,
            PAUSES,
            CHARACTER,
            MILLISECONDS,
            SET,
            CLEAR,
            SLOWER,
            FASTER,
            PAUSES_SLOWER,
            PAUSES_FASTER,
            LOOP,
            RESET,
            SAVE,
        ] {
            unsafe { EnableWindow(child(hwnd, id), i32::from(self.preference.is_ok())) };
        }
        unsafe {
            EnableWindow(child(hwnd, IMPORT), i32::from(can_import));
            EnableWindow(
                child(hwnd, REMOVE),
                i32::from(self.preference.is_ok() && self.selected.is_some()),
            );
        }
    }
    fn candidate(&self) -> Result<Rules, String> {
        let mut candidate = self.rules.clone();
        candidate.normal_ms = number(self.hwnd, NORMAL)?;
        candidate.fast_ms = number(self.hwnd, FAST)?;
        candidate.validate()?;
        Ok(candidate)
    }
    fn pending_pause(&self) -> bool {
        let character = text(self.hwnd, CHARACTER);
        let ms = text(self.hwnd, MILLISECONDS);
        if let Some(selected) = self.selected {
            self.rules
                .delays
                .iter()
                .find(|pause| pause.character == selected)
                .is_none_or(|pause| {
                    character != pause.character.to_string()
                        || ms.trim() != pause.milliseconds.to_string()
                })
        } else {
            !character.is_empty() || ms.trim() != "0"
        }
    }
    fn apply(&mut self) -> Result<(), String> {
        if self.pending_pause() {
            return Err("Запишите введённую паузу в таблицу или выберите строку заново.".into());
        }
        let candidate = self.candidate()?;
        let preference = self.preference.as_mut().map_err(|error| error.clone())?;
        let (expected, frame) = APP.with(|slot| -> Result<_, String> {
            let mut slot = slot.try_borrow_mut().map_err(|_| STALE)?;
            let app = slot.as_mut().ok_or(STALE)?;
            if !source::available(app) || app.audition.is_some() {
                return Err(STALE.into());
            }
            let editor = app
                .book
                .text
                .as_mut()
                .filter(|editor| !editor.composing)
                .ok_or(STALE)?;
            editor.can_apply_legacy_rules(self.expected, &candidate)?;
            // Profile I/O is synchronous. No messages are pumped between the
            // last semantic check and the validated in-memory transaction.
            if preference.dirty() || preference.from_legacy {
                preference.save(&path(self.ci).ok_or("Папка настроек недоступна.")?)?;
            }
            editor.apply_legacy_rules(self.expected, candidate.clone())?;
            let expected = editor.semantic_revision();
            editor.status =
                "Правила изменены в черновике. Сохраните проект; «Применить» изменит партию."
                    .into();
            versions::edited(self.owner, app);
            refresh(self.owner, app);
            invalidate(self.owner);
            Ok((
                expected,
                accessibility::capture_after_mutation(self.owner, app),
            ))
        })?;
        accessibility::publish(self.owner, frame);
        self.expected = expected;
        self.rules = candidate;
        self.applied += 1;
        self.notice =
            "Правила применены к черновику. Сохраните проект, затем примените текст к партии."
                .into();
        Ok(())
    }
    fn change(&mut self, id: usize) -> Result<(), String> {
        if id == SAVE || id == 1 {
            return self.apply();
        }
        let preference = self.preference.as_mut().map_err(|error| error.clone())?;
        if id == LOOP {
            preference.set_apply_tempo_to_customization(checked(self.hwnd));
            self.notice =
                "Выбор относится к следующему нажатию темпа. Для сохранения нажмите «Применить»."
                    .into();
            return Ok(());
        }
        if id == IMPORT {
            preference.import()?;
            self.notice =
                "Прежний выбор перенесён в черновик настройки. Таблица пауз не изменена.".into();
            return Ok(());
        }
        if id == RESET {
            preference.reset();
            self.notice =
                "Совместное изменение пауз выключено в черновике. Таблица пауз сохранена.".into();
            return Ok(());
        }
        let include = preference.draft.apply_tempo_to_customization;
        let mut candidate = self.candidate()?;
        match id {
            SET => {
                let value = text(self.hwnd, CHARACTER);
                let mut chars = value.chars();
                let character = chars
                    .next()
                    .ok_or("Введите один символ паузы, в том числе пробел.")?;
                if chars.next().is_some() {
                    return Err("Введите только один символ паузы.".into());
                }
                candidate.set_pause(character, number(self.hwnd, MILLISECONDS)?)?;
                self.selected = Some(character);
            }
            REMOVE => {
                if let Some(character) = self.selected.take() {
                    candidate.remove_pause(character);
                }
            }
            CLEAR => {
                candidate.clear_pauses();
                self.selected = None;
            }
            SLOWER | FASTER | PAUSES_SLOWER | PAUSES_FASTER => {
                if self.pending_pause() {
                    return Err("Сначала запишите введённую паузу в таблицу.".into());
                }
                let direction = if matches!(id, SLOWER | PAUSES_SLOWER) {
                    Direction::Slower
                } else {
                    Direction::Faster
                };
                if matches!(id, PAUSES_SLOWER | PAUSES_FASTER) {
                    candidate.nudge_pauses(direction)?;
                } else {
                    candidate.nudge(direction, include)?;
                }
            }
            _ => return Ok(()),
        }
        self.rules = candidate;
        self.notice = if matches!(id, PAUSES_SLOWER | PAUSES_FASTER) {
            "Кнопки пауз меняют только имеющиеся «;», «:», «,». Другие символы сохранены. Нажмите «Применить»."
        } else {
            "Изменён только черновик панели. «Применить» добавит одну правку в историю текста."
        }.into();
        Ok(())
    }
    fn command(&mut self, id: usize) -> bool {
        if matches!(id, CANCEL | 2) {
            return true;
        }
        let result = self.change(id);
        self.error = result.is_err();
        if let Err(error) = result {
            self.notice = error;
            // Preserve invalid/unfinished fields so the user can correct them.
            if put(self.hwnd, STATUS, &self.notice) {
                invalidate(self.hwnd);
            }
        } else if matches!(id, LOOP | IMPORT | RESET) {
            // Toggling a preference must not rewrite unfinished numeric or
            // pause fields. Only an explicit table/nudge/apply action reads them.
            self.update_preference();
            if put(self.hwnd, STATUS, &self.notice) {
                invalidate(self.hwnd);
            }
        } else {
            self.update();
        }
        false
    }
    fn metric(&self, key: usize, selector: isize) -> isize {
        let preference = self.preference.as_ref().ok();
        match key {
            1 => 1,
            2 => isize::from(preference.is_some()),
            3 => self.rules.normal_ms as isize,
            4 => self.rules.fast_ms as isize,
            5 => self.rules.delays.len() as isize,
            6 => self
                .rules
                .delays
                .iter()
                .filter(|pause| pause.manual)
                .count() as isize,
            7 => preference.map_or(-1, |p| isize::from(p.draft.apply_tempo_to_customization)),
            8 => preference.map_or(-1, |p| {
                isize::from(p.current.settings.apply_tempo_to_customization)
            }),
            9 => isize::from(preference.is_some_and(Preference::dirty)),
            10 => isize::from(self.error),
            11 => self.applied as isize,
            12 => self.dpi as isize,
            20 | 21 => u32::try_from(selector)
                .ok()
                .and_then(char::from_u32)
                .and_then(|character| {
                    self.rules
                        .delays
                        .iter()
                        .find(|pause| pause.character == character)
                })
                .map_or(-1, |pause| {
                    if key == 20 {
                        pause.milliseconds as isize
                    } else {
                        isize::from(pause.manual)
                    }
                }),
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
fn controls() -> Vec<Control> {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    vec![
        c(
            201,
            "STATIC",
            "Старый текст · паузы и темп",
            0,
            [20, 12, 640, 24],
        ),
        c(
            202,
            "STATIC",
            "Меняются правила текстового черновика.\nЧтобы они прозвучали, примените текст к партии в основном окне.",
            0,
            [20, 44, 640, 36],
        ),
        c(203, "STATIC", "Обычный шаг, мс", 0, [20, 94, 166, 22]),
        c(
            NORMAL,
            "EDIT",
            "",
            TAB | 0x2080 | 0x800000,
            [186, 88, 130, 28],
        ),
        c(204, "STATIC", "Быстрый шаг, мс", 0, [344, 94, 166, 22]),
        c(
            FAST,
            "EDIT",
            "",
            TAB | 0x2080 | 0x800000,
            [510, 88, 150, 28],
        ),
        c(SLOWER, "BUTTON", "Темп ниже", BUTTON, [20, 126, 148, 34]),
        c(FASTER, "BUTTON", "Темп выше", BUTTON, [178, 126, 148, 34]),
        c(
            PAUSES_SLOWER,
            "BUTTON",
            "Паузы длиннее",
            BUTTON,
            [344, 126, 154, 34],
        ),
        c(
            PAUSES_FASTER,
            "BUTTON",
            "Паузы короче",
            BUTTON,
            [508, 126, 152, 34],
        ),
        c(
            LOOP,
            "BUTTON",
            "Изменять паузы ; : , вместе с общим темпом",
            TAB | 3,
            [20, 172, 640, 28],
        ),
        c(
            205,
            "STATIC",
            "Таблица пауз · «Паузы длиннее/короче»: только ; : ,",
            0,
            [20, 210, 640, 22],
        ),
        c(
            PAUSES,
            "LISTBOX",
            "Паузы",
            TAB | 0x200000 | 0x800000 | 0x1 | 0x100,
            [20, 240, 306, 160],
        ),
        c(206, "STATIC", "Символ паузы", 0, [344, 244, 142, 22]),
        c(
            CHARACTER,
            "EDIT",
            "",
            TAB | 0x80 | 0x800000,
            [490, 238, 170, 28],
        ),
        c(207, "STATIC", "Длительность, мс", 0, [344, 282, 142, 22]),
        c(
            MILLISECONDS,
            "EDIT",
            "0",
            TAB | 0x2080 | 0x800000,
            [490, 276, 170, 28],
        ),
        c(
            SET,
            "BUTTON",
            "Записать в таблицу",
            BUTTON,
            [344, 314, 316, 34],
        ),
        c(
            REMOVE,
            "BUTTON",
            "Удалить паузу",
            BUTTON,
            [344, 360, 154, 34],
        ),
        c(CLEAR, "BUTTON", "Удалить все", BUTTON, [508, 360, 152, 34]),
        c(CURRENT, "STATIC", "", 0, [20, 412, 640, 22]),
        c(SOURCE, "STATIC", "", 0, [20, 444, 640, 32]),
        c(
            IMPORT,
            "BUTTON",
            "Прежний выбор",
            BUTTON,
            [20, 484, 176, 38],
        ),
        c(RESET, "BUTTON", "Сброс выбора", BUTTON, [206, 484, 128, 38]),
        c(CANCEL, "BUTTON", "Отмена", BUTTON, [344, 484, 154, 38]),
        c(SAVE, "BUTTON", "Применить", BUTTON, [508, 484, 152, 38]),
        c(STATUS, "STATIC", "", 0, [20, 536, 640, 46]),
    ]
}
fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}
fn layout(hwnd: Handle, owner: Handle) {
    let Some(_layout) = modal_owner::LayoutGuard::enter() else {
        return;
    };
    if !PANEL.with(|slot| {
        slot.try_borrow_mut()
            .is_ok_and(|slot| slot.as_ref().is_some_and(|p| p.hwnd == hwnd))
    }) {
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
    if !current(hwnd) {
        return;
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
    for control in controls() {
        if !current(hwnd) {
            break;
        }
        let [x, y, w, h] = control.rect.map(|value| scaled(value, dpi));
        unsafe {
            MoveWindow(child(hwnd, control.id), x, y, w, h, 1);
            if !current(hwnd) {
                break;
            }
            SendMessageW(
                child(hwnd, control.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
        }
    }
    let old = PANEL.with(|slot| {
        slot.try_borrow_mut().ok().and_then(|mut slot| {
            let panel = slot
                .as_mut()
                .filter(|panel| panel.hwnd == hwnd && panel.owner == owner && current(hwnd))?;
            panel.dpi = dpi;
            Some(std::mem::replace(&mut panel.font, font))
        })
    });
    // WM_SETFONT can synchronously destroy the page. Its old font remains
    // owned until that callback and this layout return; the new allocation
    // is adopted only by the same live page (including a deferred Close).
    let release = old.unwrap_or(font);
    if release != 0 {
        unsafe { DeleteObject(release) };
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 if wp & 0xffff == PAUSES && wp >> 16 == 1 => {
            PANEL.with(|slot| {
                if modal_owner::open_for(hwnd)
                    && let Ok(mut slot) = slot.try_borrow_mut()
                    && let Some(panel) = slot.as_mut().filter(|panel| panel.hwnd == hwnd)
                {
                    panel.select_pause();
                }
            });
            0
        }
        0x111 if wp >> 16 == 0 => {
            let close = PANEL.with(|slot| {
                modal_owner::open_for(hwnd)
                    && slot.try_borrow_mut().is_ok_and(|mut slot| {
                        slot.as_mut()
                            .filter(|p| p.hwnd == hwnd)
                            .is_some_and(|panel| panel.command(wp & 0xffff))
                    })
            });
            if close {
                modal_owner::request(hwnd);
            }
            0
        }
        0x10 => {
            modal_owner::request(hwnd);
            0
        }
        2 => {
            if modal_owner::owns(hwnd) {
                accessibility::release_window_map(hwnd);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x82 => {
            if WINDOW.get() == hwnd {
                RETIRED.set(hwnd);
            }
            modal_owner::detached(hwnd);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            let owner = PANEL.with(|slot| {
                slot.try_borrow_mut().ok().and_then(|slot| {
                    slot.as_ref()
                        .filter(|p| p.hwnd == hwnd)
                        .map(|panel| panel.owner)
                })
            });
            if let Some(owner) = owner {
                layout(hwnd, owner);
            }
            0
        }
        METRIC => PANEL.with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|slot| {
                    slot.as_ref()
                        .filter(|panel| panel.ci && panel.hwnd == hwnd)
                        .map(|panel| panel.metric(wp, lp))
                })
                .unwrap_or(-1)
        }),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(owner: Handle, app: &App) -> Result<(), String> {
    if WINDOW.get() != 0 {
        if current(WINDOW.get()) {
            unsafe { SetForegroundWindow(WINDOW.get()) };
            return Ok(());
        }
        return Err("Дождитесь закрытия предыдущего окна настроек.".into());
    }
    if !source::available(app)
        || app.audition.is_some()
        || unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 }
    {
        return Err("Сначала остановите прослушивание и закройте другое окно настроек.".into());
    }
    let editor = app
        .book
        .text
        .as_ref()
        .filter(|editor| !editor.composing)
        .ok_or(STALE)?;
    let rules = editor
        .legacy_rules()
        .ok_or("Откройте старый текст с паузами в разделе нот.")?
        .clone();
    let expected = editor.semantic_revision();
    open_panel(owner, app.ci, rules, expected)
}

fn open_panel(
    owner: Handle,
    ci: bool,
    rules: Rules,
    expected: EditorRevision,
) -> Result<(), String> {
    let preference = path(ci)
        .ok_or("Папка параметров пауз недоступна.")
        .and_then(|path| Preference::new(Store::new(path)))
        .map_err(str::to_owned);
    let notice = preference.as_ref().map_or_else(Clone::clone, |preference| {
        if preference.notice.is_empty() {
            "Выберите правила черновика. «Отмена» закрывает панель без изменений.".into()
        } else {
            preference.notice.clone()
        }
    });
    let error = preference.is_err() || preference.as_ref().is_ok_and(|p| !p.notice.is_empty());
    let class = wide("Pianino.Neon.Legacy.Timing");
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
            return Err("Не удалось зарегистрировать панель пауз.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Паузы и темп старого текста").as_ptr(),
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
        return Err("Не удалось открыть панель пауз.".into());
    }
    let selected = rules.delays.first().map(|pause| pause.character);
    WINDOW.set(hwnd);
    RETIRED.set(0);
    PANEL.with(|slot| {
        slot.replace(Some(Panel {
            hwnd,
            owner,
            ci,
            rules,
            expected,
            preference,
            selected,
            notice,
            error,
            applied: 0,
            font: 0,
            dpi: 96,
        }))
    });
    for control in controls() {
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
            close_all();
            return Err("Не удалось создать элементы панели пауз.".into());
        }
    }
    for (id, limit) in [(NORMAL, 7), (FAST, 7), (MILLISECONDS, 7), (CHARACTER, 2)] {
        unsafe { SendMessageW(child(hwnd, id), 0xc5, limit, 0) };
    }
    theme::refresh(hwnd);
    layout(hwnd, owner);
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow().as_ref() {
            panel.update();
        }
    });
    if !modal_owner::claim(owner, hwnd) {
        close_all();
        return Err("Сначала закройте другое окно настроек.".into());
    }
    let focus = PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().expect("new timing panel");
        if panel.preference.is_ok() {
            NORMAL
        } else {
            CANCEL
        }
    });
    unsafe {
        EnableWindow(owner, 0);
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, focus));
    }
    Ok(())
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
    let hwnd = PANEL.with(|slot| slot.borrow().as_ref().map(|panel| panel.hwnd));
    let Some(hwnd) = hwnd else { return false };
    if unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && matches!(message.wp, 13 | 27) {
        if message.lp & (1 << 30) == 0 {
            let focus = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
            let id = if message.wp == 27 {
                CANCEL
            } else if matches!(focus, CHARACTER | MILLISECONDS) {
                SET
            } else if matches!(
                focus,
                SLOWER
                    | FASTER
                    | PAUSES_SLOWER
                    | PAUSES_FASTER
                    | SET
                    | REMOVE
                    | CLEAR
                    | IMPORT
                    | RESET
                    | SAVE
                    | CANCEL
            ) {
                focus
            } else {
                SAVE
            };
            unsafe { SendMessageW(child(hwnd, id), 0xf5, 0, 0) };
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}
/// Keep the owner disabled while a native callback owns Panel or its fonts.
pub(super) fn reap(hwnd: Handle) -> bool {
    if WINDOW.get() != hwnd {
        return true;
    }
    if RETIRED.get() != hwnd || modal_owner::layout_active() {
        return false;
    }
    let removed = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().map_err(|_| ())?;
        if slot.as_ref().is_some_and(|panel| panel.hwnd != hwnd) {
            return Err(());
        }
        Ok(slot.take())
    });
    let Ok(panel) = removed else { return false };
    drop(panel);
    WINDOW.set(0);
    RETIRED.set(0);
    true
}

pub(super) fn close_all() {
    let hwnd = WINDOW.get();
    if hwnd == 0 {
        return;
    }
    if modal_owner::owns(hwnd) {
        modal_owner::request(hwnd);
        modal_owner::drain();
    } else {
        // Creation failure or Studio destruction can precede modal ownership.
        // Only our retained live identity authorizes DestroyWindow.
        if current(hwnd) {
            unsafe { DestroyWindow(hwnd) };
        }
        if RETIRED.get() == hwnd {
            reap(hwnd);
        }
    }
}

/// Read-only inspection of the actual editor. No timing or state injection.
pub(super) fn editor_metric(app: &App, key: usize, selector: isize) -> isize {
    if key == 760 {
        return isize::from(app.book.can_open_legacy_text());
    }
    if key == 774 {
        return path(app.ci)
            .and_then(|path| Store::new(path).load().ok())
            .map_or(-1, |value| {
                isize::from(value.settings.apply_tempo_to_customization)
            });
    }
    let Some(editor) = &app.book.text else {
        return -1;
    };
    match key {
        761 => isize::from(editor.is_legacy()),
        767 => isize::from(editor.pad.can_undo()),
        768 => isize::from(editor.pad.can_redo()),
        769 => isize::from(editor.saved),
        775 => isize::from(editor.error.is_some()),
        _ => {
            let Some(rules) = editor.legacy_rules() else {
                return -1;
            };
            match key {
                762 => rules.normal_ms as isize,
                763 => rules.fast_ms as isize,
                764 => rules.hold_ms as isize,
                765 => rules.delays.len() as isize,
                766 => rules.delays.iter().filter(|pause| pause.manual).count() as isize,
                770 | 771 => u32::try_from(selector)
                    .ok()
                    .and_then(char::from_u32)
                    .and_then(|character| {
                        rules
                            .delays
                            .iter()
                            .find(|pause| pause.character == character)
                    })
                    .map_or(-1, |pause| {
                        if key == 770 {
                            pause.milliseconds as isize
                        } else {
                            isize::from(pause.manual)
                        }
                    }),
                772 => app.book.project.song().duration_us as isize,
                _ => -1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_panel_control_bounds_and_ids_are_unique() {
        let controls = controls();
        for (index, control) in controls.iter().enumerate() {
            let [x, y, width, height] = control.rect;
            assert!(x >= 20 && y >= 12 && x + width <= WIDTH - 20 && y + height <= HEIGHT);
            for previous in &controls[..index] {
                assert_ne!(control.id, previous.id);
                let [left, top, span, rows] = previous.rect;
                assert!(
                    x + width <= left || left + span <= x || y + height <= top || top + rows <= y
                );
            }
        }
        assert_eq!(
            controls
                .iter()
                .filter(|control| control.class == "EDIT")
                .count(),
            4
        );
        assert_eq!(
            controls
                .iter()
                .filter(|control| control.class == "LISTBOX")
                .count(),
            1
        );
    }
}

#[cfg(test)]
fn lifetime_open(owner: Handle) -> Result<(), String> {
    let mut book = crate::notes::Book::read(
        Path::new("lifetime.autoplay"),
        br#"Version: 3.2
{"Format":"3.2","Notes":"q","NormalDelayMs":55,"FastDelayMs":15,
"SingleKeyHoldMs":43,"ChordInternalDelayMs":0,"MaxNotesPerBurst":5,
"BurstGapMs":15,"TimedNotes":[],"MidiEvents":[],"DurationMs":0,
"TimingReferenceNormalMs":55,"Delays":[],"Mappings":[]}"#,
    )?;
    book.open_legacy_text()?;
    let editor = book.text.as_ref().ok_or(STALE)?;
    open_panel(
        owner,
        true,
        editor.legacy_rules().ok_or(STALE)?.clone(),
        editor.semantic_revision(),
    )
}

#[cfg(test)]
mod lifetime_tests {
    include!("settings_lifetime_tests.rs");
}
