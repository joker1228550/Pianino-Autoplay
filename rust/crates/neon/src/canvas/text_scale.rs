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
    fn appearance_areas(&self) -> [(Action, reflow::Rect); 8] {
        let left = 48;
        let span = (self.w - 120) / 3;
        let navigation_span = (self.w - 108) / 2;
        std::array::from_fn(|i| {
            let rect = if i < 3 {
                reflow::Rect::new(left + i as i32 * (span + 12), 163, span, 44)
            } else if i < 5 {
                reflow::Rect::new(
                    left + (i - 3) as i32 * (navigation_span + 12),
                    314,
                    navigation_span,
                    42,
                )
            } else {
                reflow::Rect::new(
                    if i == 5 {
                        48
                    } else {
                        self.w - if i == 6 { 344 } else { 192 }
                    },
                    self.h - 66,
                    if i == 5 { 190 } else { 144 },
                    42,
                )
            };
            (Action::ALL[i], rect)
        })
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
            "Масштаб текста и навигация",
            25,
            700,
            WHITE,
            0,
        );
        self.label(
            (48, 136, w - 96),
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
        self.round(48, 224, w - 96, 48, 12, SURFACE);
        self.label(
            (66, 248, w - 132),
            "Ноты · Слушать · Сохранить",
            reflow::font(panel.editor.draft.text_scale, 16),
            700,
            WHITE,
            0,
        );
        self.label((48, 292, w - 96), "Левая навигация", 16, 700, WHITE, 0);
        self.label(
            (48, 375, w - 96),
            "Контрастность — из Windows. В малом окне разделы открываются через меню.",
            13,
            600,
            MUTED,
            0,
        );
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
            for dpi in [96, 120, 144, 192] {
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
                        assert!(rect.y >= 163 && rect.bottom() <= layout.h - 24);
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
                    assert!(areas[2].1.bottom() + 16 <= 224);
                    assert!(272 + 16 <= areas[3].1.y);
                    assert!(areas[4].1.bottom() + 16 <= 375);
                    assert!(375 + 16 <= layout.h - 98);
                }
            }
        }
    }
}
