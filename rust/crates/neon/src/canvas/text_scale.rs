//! Existing Controls destination; no extra main-screen action or OS mutation.
use super::*;
use crate::appearance_settings::{Action, Panel};

impl Layout {
    pub fn appearance_controls(&self) -> Vec<(Action, crate::accessibility::Bounds)> {
        self.appearance_areas()
            .into_iter()
            .map(|(a, r)| (a, self.accessible_rect(r.x, r.y, r.width, r.height)))
            .collect()
    }
    fn appearance_areas(&self) -> Vec<(Action, reflow::Rect)> {
        let left = 48;
        let span = (self.w - 120) / 3;
        let mut areas: Vec<_> = (0..6)
            .map(|i| {
                let rect = if i < 3 {
                    reflow::Rect::new(left + i as i32 * (span + 12), 163, span, 54)
                } else {
                    reflow::Rect::new(
                        if i == 3 {
                            48
                        } else {
                            self.w - if i == 4 { 344 } else { 192 }
                        },
                        self.h - 66,
                        if i == 3 { 190 } else { 144 },
                        42,
                    )
                };
                (Action::ALL[i], rect)
            })
            .collect();
        if self.modern() {
            let motion = Action::MOTION.into_iter().enumerate().map(|(i, action)| {
                (
                    action,
                    reflow::Rect::new(left + i as i32 * (span + 12), 344, span, 36),
                )
            });
            areas.splice(3..3, motion);
        }
        areas
    }
    pub fn appearance_hit(&self, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        self.appearance_areas()
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|v| v.0)
    }
}

impl Canvas<'_> {
    pub(super) fn appearance_panel(&mut self, panel: &Panel) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label((298, 32, w - 330), "Оформление", 16, 600, WHITE, 0);
        self.label(
            (48, 101, w - 96),
            "Масштаб основного текста",
            25,
            700,
            WHITE,
            0,
        );
        self.label(
            (48, 136, w - 96),
            "Выбор меняет образец. Применение — после сохранения.",
            14,
            600,
            MUTED,
            0,
        );
        for (action, r) in self.layout.appearance_areas() {
            let selected = matches!(action, Action::Scale(s) if s == panel.editor.draft.text_scale)
                || matches!(action, Action::Motion(p) if p == panel.editor.draft.motion);
            let focused = panel.focus == action;
            self.round(
                r.x - 2,
                r.y - 2,
                r.width + 4,
                r.height + 4,
                12,
                if focused { WHITE } else { BORDER },
            );
            self.round_as(
                if selected {
                    Role::Selection
                } else {
                    Role::Button
                },
                (r.x, r.y, r.width, r.height),
                10,
                if selected { CYAN } else { SURFACE },
            );
            self.label_as(
                if selected {
                    Role::SelectionText
                } else {
                    Role::ButtonText
                },
                (r.x + 8, r.center_y(), r.width - 16),
                action.label(),
                (17, 700),
                if selected { BG } else { WHITE },
                1,
            );
        }
        self.round(48, 238, w - 96, 78, 12, SURFACE);
        self.label(
            (66, 276, w - 132),
            "Ноты · Слушать · Сохранить",
            reflow::font(panel.editor.draft.text_scale, 16),
            700,
            WHITE,
            0,
        );
        if self.layout.modern() {
            self.label(
                (48, 330, w - 96),
                "Анимации интерфейса · ограничения Windows действуют всегда",
                14,
                700,
                WHITE,
                0,
            );
        } else {
            self.label(
                (48, 343, w - 96),
                "Главная, студия и список нот. Шапка, HUD и остальные панели — 100%.",
                14,
                600,
                MUTED,
                0,
            );
            self.label(
                (48, 371, w - 96),
                "Высокая контрастность следует настройке Windows автоматически.",
                14,
                600,
                MUTED,
                0,
            );
        }
        self.label(
            (48, h - 98, w - 96),
            if !panel.notice.is_empty() {
                &panel.notice
            } else if panel.editor.dirty() {
                "Изменения пока не сохранены"
            } else {
                "Tab — выбор действия · Enter — выполнить · Esc — отмена"
            },
            13,
            600,
            MUTED,
            0,
        );
    }
}
