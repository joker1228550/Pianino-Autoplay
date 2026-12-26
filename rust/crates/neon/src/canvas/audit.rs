use super::*;
use crate::win::music::{Audit, audit::Access};

const TOP: i32 = 178;
type Button = (Access, i32, i32, i32, &'static str);

impl Layout {
    fn audit_step(&self, a: &Audit) -> i32 {
        if a.group().is_some() { 58 } else { 36 }
    }
    pub fn audit_count(&self, a: &Audit) -> usize {
        ((self.h - TOP - 112) / self.audit_step(a)).max(1) as usize
    }
    fn audit_buttons(&self, a: &Audit) -> Vec<Button> {
        let y = self.h - 48;
        let mut buttons = vec![(
            Access::Back,
            36,
            y,
            144,
            if a.group().is_some() {
                "К группам"
            } else if a.report.is_none() && a.error.is_empty() {
                "Отмена"
            } else {
                "К списку"
            },
        )];
        if a.offset > 0 {
            buttons.push((Access::Previous, 190, y, 115, "Раньше"));
        }
        if a.offset + self.audit_count(a) < a.count() {
            buttons.push((Access::Next, 316, y, 115, "Дальше"));
        }
        buttons
    }
    pub fn accessible_audit(
        &self,
        a: &Audit,
    ) -> Vec<(Access, crate::accessibility::Bounds, String)> {
        let mut controls: Vec<_> = self
            .audit_buttons(a)
            .into_iter()
            .map(|(action, x, y, w, label)| {
                (action, self.accessible_rect(x, y - 18, w, 36), label.into())
            })
            .collect();
        for (slot, index) in (a.offset..a.count()).take(self.audit_count(a)).enumerate() {
            if a.is_group_row(index) {
                controls.push((
                    Access::Group(index),
                    self.accessible_audit_row(a, slot),
                    a.row_title(index).unwrap(),
                ));
            }
        }
        controls
    }
    pub fn accessible_audit_row(&self, a: &Audit, slot: usize) -> crate::accessibility::Bounds {
        self.accessible_rect(
            49,
            TOP + slot as i32 * self.audit_step(a),
            self.w - 98,
            self.audit_step(a) - 3,
        )
    }
    pub fn accessible_audit_summary(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(55, 94, self.w - 110, 70)
    }
    pub fn audit_actions(&self, a: &Audit) -> Vec<Access> {
        self.accessible_audit(a)
            .into_iter()
            .map(|item| item.0)
            .collect()
    }
    pub fn audit_hit(&self, a: &Audit, x: i32, y: i32) -> Option<Access> {
        self.accessible_audit(a)
            .into_iter()
            .find(|(_, bounds, _)| bounds.contains(f64::from(x), f64::from(y)))
            .map(|row| row.0)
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
            let n = self.layout.audit_count(a);
            let (title, criteria) = if let Some((index, group)) = a.group() {
                (
                    format!("Группа {} · {} записей", index + 1, group.members.len()),
                    group.criteria(),
                )
            } else {
                (
                    format!(
                        "Проверено {} · Групп {} · В группах {} · Пропущено {}",
                        r.checked, r.groups, r.members, r.skipped
                    ),
                    "Выберите группу, чтобы увидеть её записи и признаки совпадения.",
                )
            };
            self.label((55, 108, w - 110), &title, 17, 700, CYAN, 0);
            self.label((55, 139, w - 110), criteria, 14, 600, MUTED, 0);
            for (slot, index) in (a.offset..a.count()).take(n).enumerate() {
                let top = TOP + slot as i32 * self.layout.audit_step(a);
                let group = a.is_group_row(index);
                let selected = group && a.selected == Some(index);
                if selected || slot % 2 == 0 {
                    self.round(
                        49,
                        top,
                        w - 98,
                        self.layout.audit_step(a) - 3,
                        7,
                        if selected { 0x263a4e } else { SURFACE },
                    );
                }
                self.label(
                    (62, top + 16, w - 124),
                    &a.row_title(index).unwrap_or_default(),
                    15,
                    if selected { 700 } else { 600 },
                    if group { CYAN } else { WHITE },
                    0,
                );
                if let Some(path) = a.row_path(index) {
                    self.label(
                        (62, top + 40, w - 124),
                        &path.to_string_lossy(),
                        13,
                        600,
                        MUTED,
                        0,
                    );
                }
            }
            let count = a.count();
            self.label(
                (448, h - 48, w - 484),
                &format!(
                    "{}–{} из {}",
                    if count == 0 { 0 } else { a.offset + 1 },
                    (a.offset + n).min(count),
                    count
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
        self.label((36,h-87,w-72),
            if a.group().is_some() {
                "Состав на момент проверки. Файлы сохраняются. PgUp / PgDn · страницы. Esc · к группам"
            } else {
                "Вся библиотека. Только просмотр. ↑ ↓ · группа. Enter · открыть. Esc · к списку"
            },14,600,MUTED,0);
        for (action, x, y, width, label) in self.layout.audit_buttons(a) {
            self.cta(x, y - 18, width, 36, a.focus == action);
            self.label((x + 3, y, width - 6), label, 14, 700, WHITE, 1);
        }
    }
}
