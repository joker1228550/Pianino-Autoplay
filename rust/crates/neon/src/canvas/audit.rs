use super::*;
use crate::win::music::{
    Audit,
    Command::{self, Leave, Next, Prev},
};

const TOP: i32 = 165;
const STEP: i32 = 32;
type Button = (Command, i32, i32, i32, &'static str);
impl Layout {
    pub fn audit_count(&self) -> usize {
        ((self.h - TOP - 112) / STEP).max(1) as usize
    }
    fn audit_buttons(&self, a: &Audit) -> Vec<Button> {
        let y = self.h - 48;
        let mut buttons = vec![(
            Leave,
            36,
            y,
            136,
            if a.report.is_none() && a.error.is_empty() {
                "Отмена"
            } else {
                "К списку"
            },
        )];
        if a.offset > 0 {
            buttons.push((Prev, 190, y, 115, "Раньше"));
        }
        if a.offset + self.audit_count() < a.count() {
            buttons.push((Next, 316, y, 115, "Дальше"));
        }
        buttons
    }
    pub fn audit_hit(&self, a: &Audit, x: i32, y: i32) -> Option<Command> {
        let (x, y) = self.logical_point(x, y);
        self.audit_buttons(a)
            .into_iter()
            .find(|&(_, left, cy, w, _)| (left..left + w).contains(&x) && (y - cy).abs() <= 18)
            .map(|b| b.0)
    }
}
impl Canvas<'_> {
    pub(super) fn audit(&mut self, a: &Audit) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label(
            (298, 32, w - 334),
            "Одинаковые клавиатурные партии",
            18,
            700,
            WHITE,
            0,
        );
        self.panel(36, 83, w - 72, h - 193, PURPLE);
        if let Some(r) = &a.report {
            let n = self.layout.audit_count();
            self.label(
                (55, 108, w - 110),
                &format!(
                    "Проверено  {}     Групп  {}     В группах  {}     Пропущено  {}",
                    r.checked, r.groups, r.members, r.skipped
                ),
                17,
                700,
                CYAN,
                0,
            );
            self.label(
                (55, 137, w - 110),
                "Сравнение всей библиотеки по клавишам, времени и силе нажатия.",
                15,
                600,
                MUTED,
                0,
            );
            for (slot, row) in r.rows.iter().skip(a.offset).take(n).enumerate() {
                let idx = slot + a.offset;
                let error = r.skipped > 0 && idx + r.skipped + 1 >= r.rows.len();
                let cy = TOP + slot as i32 * STEP + 14;
                if slot % 2 == 0 {
                    self.round(49, cy - 14, w - 98, 29, 7, SURFACE);
                }
                self.label(
                    (62, cy, w - 124),
                    row,
                    15,
                    600,
                    if error { 0xffce89 } else { WHITE },
                    0,
                );
            }
            self.label(
                (448, h - 48, w - 484),
                &format!(
                    "{}–{} из {}",
                    a.offset + 1,
                    (a.offset + n).min(a.count()),
                    a.count()
                ),
                14,
                600,
                MUTED,
                2,
            );
        } else if a.error.is_empty() {
            self.label(
                (56, 127, w - 112),
                "Сравниваем все партии в библиотеке…",
                18,
                700,
                CYAN,
                0,
            );
        } else {
            self.label((56, 127, w - 112), &a.error, 17, 700, 0xff92a5, 0);
        }
        self.label(
            (36, h - 87, w - 72),
            "Только просмотр. Файлы и записи сохраняются.    ↑ ↓   Листать     Esc   К списку",
            14,
            600,
            MUTED,
            0,
        );
        for (_, x, y, width, label) in self.layout.audit_buttons(a) {
            self.cta(x, y - 18, width, 36, false);
            self.label((x + 3, y, width - 6), label, 14, 700, WHITE, 1);
        }
    }
}
