//! Shared layout for the version browser and pointer hit testing.
use super::*;
use crate::{
    recovery::Reason,
    win::versions::{Action, Panel},
};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn FileTimeToSystemTime(time: *const [u32; 2], utc: *mut [u16; 8]) -> i32;
    fn SystemTimeToTzSpecificLocalTime(
        tz: *const std::ffi::c_void,
        utc: *const [u16; 8],
        local: *mut [u16; 8],
    ) -> i32;
}
pub(super) fn local_date(ms: u64) -> String {
    let Some(t) = ms
        .checked_add(11_644_473_600_000)
        .and_then(|n| n.checked_mul(10_000))
    else {
        return "Дата неизвестна".into();
    };
    let mut utc = [0; 8];
    let mut local = [0; 8];
    let ticks = [t as u32, (t >> 32) as u32];
    // SAFETY: FILETIME is two DWORDs, SYSTEMTIME eight WORDs. All buffers
    // are local, no pointers retained. Null selects the user's time zone.
    if unsafe {
        FileTimeToSystemTime(&ticks, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
    } {
        let [year, m, _, d, h, min, s, _] = local;
        format!("{d:02}.{m:02}.{year}   {h:02}:{min:02}:{s:02}")
    } else {
        "Дата неизвестна".into()
    }
}
const GOLD: u32 = 0xffce89;
const ROSE: u32 = 0xff92a5;
const FIRST: i32 = 149;
const STRIDE: i32 = 45;
impl Layout {
    pub(super) fn versions_button(&self) -> (i32, i32) {
        let super::game::Button(_, x, y, _, _) = self.studio_nav_button(6);
        (x, y)
    }
    pub fn versions_hit(&self, x: i32, y: i32) -> bool {
        if self.workspace {
            return false;
        }
        let (x, y) = self.logical_point(x, y);
        let super::game::Button(_, l, t, w, h) = self.studio_nav_button(6);
        (l..l + w).contains(&x) && (t..t + h).contains(&y)
    }
    pub fn version_count(&self) -> usize {
        ((self.h - FIRST - 115) / STRIDE).max(1) as usize
    }
    pub(super) fn version_row(&self, p: &Panel, index: usize) -> Option<(i32, i32, i32, i32)> {
        let first = p.first(self.version_count());
        (index < p.rows.len() && (first..first + self.version_count()).contains(&index))
            .then(|| (36, FIRST + STRIDE * (index - first) as i32, self.w - 72, 41))
    }
    pub(super) fn version_name(&self) -> (i32, i32, i32, i32) {
        (58, 192, self.w - 116, 52)
    }
    pub(super) fn version_resume_rect(&self) -> (i32, i32, i32, i32) {
        (self.w - 505, 78, 234, 36)
    }
    pub(super) fn version_buttons(&self, naming: bool) -> Vec<(Action, i32, i32, &'static str)> {
        if naming {
            vec![
                (Action::Name, self.w - 252, 216, "Сохранить версию"),
                (Action::Back, 36, 128, "Отмена"),
            ]
        } else {
            vec![
                (Action::Restore, self.w - 259, 223, "Открыть копию…"),
                (Action::Name, 176, 214, "Сохранить версию"),
                (Action::Refresh, 402, 140, "Обновить"),
                (Action::Back, 36, 128, "Назад"),
            ]
        }
    }
    pub fn version_hit(&self, p: &Panel, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        let (left, top, width, height) = self.version_resume_rect();
        if p.name.is_none() && (left..left + width).contains(&x) && (top..top + height).contains(&y)
        {
            return Some(Action::Resume);
        }
        if (self.h - 69..self.h - 27).contains(&y) {
            return self
                .version_buttons(p.name.is_some())
                .into_iter()
                .find(|&(_, l, w, _)| (l..l + w).contains(&x))
                .map(|v| v.0);
        }
        if p.name.is_some() {
            let (left, top, width, height) = self.version_name();
            return ((left..left + width).contains(&x) && (top..top + height).contains(&y))
                .then_some(Action::NameField);
        }
        if !(36..self.w - 36).contains(&x) || y < FIRST {
            return None;
        }
        let slot = ((y - FIRST) / STRIDE) as usize;
        let n = self.version_count();
        let i = p.first(n) + slot;
        self.version_row(p, i)
            .filter(|&(left, top, width, height)| {
                (left..left + width).contains(&x) && (top..top + height).contains(&y)
            })
            .map(|_| Action::Row(i))
    }
}
impl Canvas<'_> {
    pub(super) fn versions_entry(&mut self, app: &App) {
        let super::game::Button(_, x, y, w, h) = self.layout.studio_nav_button(6);
        if app.focus == Some(8) {
            self.round(x - 2, y - 2, w + 4, h + 4, 12, PURPLE)
        }
        self.round(x, y, w, h, 10, 0x222945);
        let label = if app.history.warning.is_some() {
            "Версии !"
        } else {
            "Версии"
        };
        self.label(
            (x, y + h / 2, w),
            label,
            14,
            700,
            if app.history.warning.is_some() {
                GOLD
            } else {
                0xd4c5ff
            },
            1,
        );
    }
    pub(super) fn versions(&mut self, p: &Panel, can_name: bool) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label((298, 32, 280), "Версии композиций", 16, 700, WHITE, 0);
        self.label((w - 290, 32, 254), "На этом компьютере", 14, 600, CYAN, 2);
        if let Some(name) = &p.name {
            self.label(
                (36, 98, w - 72),
                "Сохранить текущую версию",
                23,
                700,
                WHITE,
                0,
            );
            self.panel(36, 137, w - 72, 169, PURPLE);
            self.label((60, 170, w - 180), "Название версии", 15, 700, MUTED, 0);
            self.label(
                (w - 197, 170, 137),
                &format!("{} / 64", name.chars().count()),
                14,
                600,
                MUTED,
                2,
            );
            let (x, y, width, height) = self.layout.version_name();
            self.round(
                x,
                y,
                width,
                height,
                12,
                if p.focus == Action::NameField {
                    CYAN
                } else {
                    BORDER
                },
            );
            self.round(x + 1, y + 1, width - 2, height - 2, 11, SURFACE);
            let cap = ((w - 158) / 19).max(1) as usize;
            let suffix: String = name
                .chars()
                .skip(name.chars().count().saturating_sub(cap))
                .collect();
            let caret = if p.focus == Action::NameField {
                "│"
            } else {
                ""
            };
            self.label(
                (76, 218, w - 152),
                &format!("{suffix}{caret}"),
                18,
                600,
                WHITE,
                0,
            );
            self.label(
                (61, 272, w - 122),
                "Именованные версии остаются в истории при обновлении автокопий.",
                15,
                600,
                MUTED,
                0,
            );
        } else {
            self.label((36, 96, w - 577), "История версий", 23, 700, WHITE, 0);
            let (x, y, width, height) = self.layout.version_resume_rect();
            if p.focus == Action::Resume {
                self.round(x - 2, y - 2, width + 4, height + 4, 12, PURPLE);
            }
            self.cta(x, y, width, height, false);
            self.label(
                (x + 4, y + height / 2, width - 8),
                "Возврат к работе",
                14,
                700,
                WHITE,
                1,
            );
            let n = self.layout.version_count();
            let first = p.first(n);
            let total = p.rows.len();
            let range = if total == 0 {
                "Нет версий".into()
            } else {
                format!("{}–{}  из  {total}", first + 1, (first + n).min(total))
            };
            self.label((w - 261, 96, 225), &range, 15, 600, MUTED, 2);
            if total == 0 {
                self.panel(36, 145, w - 72, 174, PURPLE);
                self.label(
                    (62, 198, w - 124),
                    "Здесь появятся ваши композиции",
                    20,
                    700,
                    WHITE,
                    1,
                );
                self.label((62,238,w-124),"Дайте версии имя или продолжите работу. После паузы в правках появится автокопия.",15,600,MUTED,1);
            } else {
                for (x, width, name) in [
                    (60, w - 492, "Название"),
                    (w - 432, 182, "Причина"),
                    (w - 238, 196, "Местное время"),
                ] {
                    self.label((x, 129, width), name, 13, 600, MUTED, 0)
                }
                for (i, entry) in p.rows.iter().enumerate().skip(first).take(n) {
                    let (x, y, width, height) = self.layout.version_row(p, i).unwrap();
                    let active = i == p.selected;
                    if p.focus == Action::Row(i) {
                        self.round(35, y - 1, w - 70, 43, 12, PURPLE);
                    }
                    self.round(
                        x,
                        y,
                        width,
                        height,
                        11,
                        if active { 0x302951 } else { SURFACE },
                    );
                    if active {
                        self.round(41, y + 8, 3, 25, 2, CYAN);
                    }
                    let ink = match entry.reason {
                        Reason::Manual => CYAN,
                        Reason::Idle => MUTED,
                        Reason::Restore => GOLD,
                        _ => 0xd4c5ff,
                    };
                    self.label(
                        (60, y + 20, w - 505),
                        &entry.title,
                        15,
                        if active { 700 } else { 600 },
                        WHITE,
                        0,
                    );
                    self.label(
                        (w - 432, y + 20, 185),
                        entry.reason.label(),
                        14,
                        600,
                        ink,
                        0,
                    );
                    self.label(
                        (w - 238, y + 20, 195),
                        &local_date(entry.timestamp_ms),
                        14,
                        600,
                        MUTED,
                        0,
                    );
                }
                self.label((36,h-117,w-72),"↑ ↓   Выбрать      PgUp / PgDn   Листать      Enter   Открыть копию      Esc   Назад",14,600,MUTED,0);
            }
        }
        let (hint, color) = if !p.message.is_empty() {
            (p.message.as_str(), if p.error { ROSE } else { CYAN })
        } else if p.name.is_some() {
            (
                "Введите название и нажмите Enter. Esc отменяет ввод.",
                MUTED,
            )
        } else {
            (
                "Выберите новое имя файла. Текущая партия останется в истории.",
                MUTED,
            )
        };
        self.label((36, h - 91, w - 72), hint, 14, 600, color, 0);
        for (action, x, width, label) in self.layout.version_buttons(p.name.is_some()) {
            let disabled = !p.enabled(action, can_name);
            let primary = !disabled
                && (action == Action::Restore || (action == Action::Name && p.name.is_some()));
            if p.focus == action {
                self.round(x - 2, h - 71, width + 4, 46, 13, PURPLE);
            }
            self.cta(x, h - 69, width, 42, primary);
            self.label(
                (x, h - 48, width),
                label,
                15,
                700,
                if primary {
                    BG
                } else if disabled {
                    MUTED
                } else {
                    WHITE
                },
                1,
            );
        }
    }
}
