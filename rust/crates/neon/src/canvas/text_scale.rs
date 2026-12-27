//! Explicit appearance preferences share paint, pointer and UIA geometry.
use super::*;
use crate::appearance_settings::{Action, Panel};

impl Layout {
    pub fn appearance_controls(&self) -> Vec<(Action, crate::accessibility::Bounds)> {
        self.appearance_areas()
            .into_iter()
            .map(|(a, r)| (a, self.accessible_rect(r.x, r.y, r.width, r.height)))
            .collect()
    }
    fn appearance_areas(&self) -> [(Action, reflow::Rect); 12] {
        let left = 48;
        let span = (self.w - 120) / 3;
        let choice_span = (self.w - 108) / 2;
        let paired_span = (self.w - 132) / 4;
        std::array::from_fn(|i| {
            let rect = if i < 3 {
                reflow::Rect::new(left + i as i32 * (span + 12), 154, span, 42)
            } else if i < 7 {
                reflow::Rect::new(
                    left + (i - 3) as i32 * (paired_span + 12),
                    272,
                    paired_span,
                    42,
                )
            } else if i < 9 {
                reflow::Rect::new(
                    left + (i - 7) as i32 * (choice_span + 12),
                    351,
                    choice_span,
                    42,
                )
            } else {
                reflow::Rect::new(
                    if i == 9 {
                        48
                    } else {
                        self.w - if i == 10 { 344 } else { 192 }
                    },
                    self.h - 66,
                    if i == 9 { 190 } else { 144 },
                    42,
                )
            };
            (Action::ALL[i], rect)
        })
    }
    fn appearance_text_areas(&self) -> [reflow::Rect; 8] {
        let paired_span = (self.w - 132) / 4;
        [
            reflow::Rect::new(48, 86, self.w - 96, 34),
            reflow::Rect::new(48, 125, self.w - 96, 22),
            reflow::Rect::new(48, 205, self.w - 96, 30),
            reflow::Rect::new(48, 242, paired_span * 2 + 12, 24),
            reflow::Rect::new(48 + 2 * (paired_span + 12), 242, paired_span * 2 + 12, 24),
            reflow::Rect::new(48, 321, self.w / 2 - 60, 24),
            reflow::Rect::new(self.w / 2, 321, self.w / 2 - 48, 24),
            reflow::Rect::new(48, self.h - 100, self.w - 96, 24),
        ]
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
        let w = self.layout.w;
        let [
            heading,
            explanation,
            preview,
            navigation,
            keyboard,
            motion,
            observed,
            notice,
        ] = self.layout.appearance_text_areas();
        self.label((298, 32, w - 330), "Оформление", 16, 600, WHITE, 0);
        self.label(
            (heading.x, heading.center_y(), heading.width),
            "Оформление студии",
            25,
            700,
            WHITE,
            0,
        );
        self.label(
            (explanation.x, explanation.center_y(), explanation.width),
            "Выбор сохраняется только после нажатия «Сохранить».",
            14,
            600,
            MUTED,
            0,
        );
        for (action, r) in self.layout.appearance_areas() {
            let selected = action.selected(panel.editor.draft) == Some(true);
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
        self.round(
            preview.x,
            preview.y,
            preview.width,
            preview.height,
            10,
            SURFACE,
        );
        self.label(
            (preview.x + 18, preview.center_y(), preview.width - 36),
            "Ноты · Слушать · Сохранить",
            reflow::font(panel.editor.draft.text_scale, 16),
            700,
            WHITE,
            0,
        );
        self.label(
            (navigation.x, navigation.center_y(), navigation.width),
            "Левая навигация",
            16,
            700,
            WHITE,
            0,
        );
        self.label(
            (keyboard.x, keyboard.center_y(), keyboard.width),
            "Клавиатура под партитурой",
            16,
            700,
            WHITE,
            0,
        );
        self.label(
            (motion.x, motion.center_y(), motion.width),
            "Декоративное движение",
            16,
            700,
            WHITE,
            0,
        );
        self.label(
            (observed.x, observed.center_y(), observed.width),
            match pianino_neon::appearance::system::client_area_animation() {
                Some(true) => "Windows: анимация включена",
                Some(false) => "Windows: анимация выключена",
                None => "Windows: состояние неизвестно",
            },
            12,
            600,
            MUTED,
            2,
        );
        self.label(
            (notice.x, notice.center_y(), notice.width),
            if !panel.notice.is_empty() {
                &panel.notice
            } else if panel.editor.dirty() {
                "Изменения пока не сохранены"
            } else {
                "Контрастность — из Windows. Движение не меняет ноты, звук и ввод."
            },
            13,
            600,
            MUTED,
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance_settings::Navigation;

    #[test]
    fn appearance_preferences_have_disjoint_visible_pointer_and_uia_targets() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 768),
            (1280, 720),
            (1584, 821),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192] {
                for navigation in Navigation::ALL {
                    let mut layout = Layout::new(width, height, dpi);
                    layout.enable_workspace_navigation(navigation);
                    let areas = layout.appearance_areas();
                    let controls = layout.appearance_controls();
                    assert_eq!(
                        controls
                            .iter()
                            .map(|(action, _)| *action)
                            .collect::<Vec<_>>(),
                        Action::ALL
                    );
                    for (i, ((action, rect), (_, bounds))) in
                        areas.iter().zip(controls.iter()).enumerate()
                    {
                        assert!(rect.x >= 48 && rect.right() <= layout.w - 48);
                        assert!(rect.y >= 154 && rect.bottom() <= layout.h - 24);
                        assert!(rect.width >= 144 && rect.height >= 42);
                        assert!(bounds.x >= 0.0 && bounds.y >= 0.0);
                        assert!(bounds.x + bounds.width <= f64::from(width));
                        assert!(bounds.y + bounds.height <= f64::from(height));
                        let x = layout.xpx(rect.x + rect.width / 2);
                        let y = layout.px(rect.center_y());
                        assert_eq!(layout.appearance_hit(x, y), Some(*action));
                        for (_, next) in areas.iter().skip(i + 1) {
                            assert!(
                                rect.right() + 8 <= next.x
                                    || next.right() + 8 <= rect.x
                                    || rect.bottom() + 8 <= next.y
                                    || next.bottom() + 8 <= rect.y
                            );
                        }
                    }
                    let texts = layout.appearance_text_areas();
                    for (i, text) in texts.iter().enumerate() {
                        assert!(text.x >= 48 && text.right() <= layout.w - 48);
                        assert!(text.y >= 86 && text.bottom() <= layout.h - 76);
                        for other in texts
                            .iter()
                            .skip(i + 1)
                            .chain(areas.iter().map(|(_, area)| area))
                        {
                            assert!(
                                text.right() <= other.x
                                    || other.right() <= text.x
                                    || text.bottom() <= other.y
                                    || other.bottom() <= text.y,
                                "Appearance caption overlaps {text:?} / {other:?}"
                            );
                        }
                    }
                    assert!(areas[2].1.bottom() + 8 <= texts[2].y);
                    assert!(texts[3].bottom() + 6 <= areas[3].1.y);
                    assert!(texts[4].bottom() + 6 <= areas[5].1.y);
                    assert!(texts[5].bottom() + 6 <= areas[7].1.y);
                    assert!(areas[8].1.bottom() + 7 <= texts[7].y);
                    assert!(texts[7].bottom() + 10 <= areas[9].1.y);
                }
            }
        }
    }
}
