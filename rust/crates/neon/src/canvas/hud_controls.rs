//! Draft HUD controls in the studio header. The popup stays click-through.
use super::*;
use crate::hud;

pub(super) const GROUPS: [(&str, [(usize, &str); 2]); 4] = [
    ("Горизонталь", [(0x25, "←"), (0x27, "→")]),
    ("Вертикаль", [(0x26, "↑"), (0x28, "↓")]),
    ("Масштаб", [(0xbd, "−"), (0xbb, "+")]),
    ("Непрозрачность", [(0x22, "−"), (0x21, "+")]),
];
pub(super) const EXTRA: [(&str, [(usize, &str); 2]); 3] = [
    ("Ширина", [(hud::WIDTH_DOWN, "−"), (hud::WIDTH_UP, "+")]),
    ("Высота", [(hud::HEIGHT_DOWN, "−"), (hud::HEIGHT_UP, "+")]),
    ("Вперёд", [(hud::AHEAD_DOWN, "−"), (hud::AHEAD_UP, "+")]),
];

impl Layout {
    pub(super) fn hud_left(&self, group: usize) -> i32 {
        (self.w - 760) / 2 + group as i32 * 190
    }
    fn hud_base_bottom(&self, extended: bool) -> i32 {
        if extended {
            218
        } else if self.h < 680 {
            128
        } else {
            139
        }
    }
    pub fn hud_toolbar_bottom(&self, extended: bool) -> i32 {
        self.px(self.hud_base_bottom(extended) + if self.modern() { 47 } else { 0 })
    }
    fn hud_drag_rect(&self, extended: bool) -> reflow::Rect {
        reflow::Rect::new(270, self.hud_base_bottom(extended) + 5, 236, 34)
    }
    pub(crate) fn hud_drag_hit(&self, x: i32, y: i32, extended: bool) -> bool {
        let (x, y) = self.logical_point(x, y);
        self.modern() && self.hud_drag_rect(extended).contains(x, y)
    }
    pub fn hud_tools_y(&self, extended: bool) -> i32 {
        if extended {
            146
        } else if self.h < 680 {
            106
        } else {
            117
        }
    }
    pub(super) fn hud_areas(&self, extended: bool) -> Vec<(usize, i32, i32, i32, i32, String)> {
        let mut out = vec![];
        for (row, groups) in [
            (0, &GROUPS[..]),
            (1, if extended { &EXTRA[..] } else { &[] }),
        ] {
            for (i, (name, pair)) in groups.iter().enumerate() {
                for ((key, glyph), offset) in pair.iter().zip([22, 168]) {
                    out.push((
                        *key,
                        self.hud_left(i) + offset - 18,
                        13 + row * 52,
                        36,
                        38,
                        format!("{name}: {glyph}"),
                    ));
                }
            }
        }
        if extended {
            out.push((
                hud::AUTO_SHOW,
                self.hud_left(3) + 4,
                65,
                180,
                22,
                "Автопоказ ручного HUD".into(),
            ));
            out.push((
                hud::ALL_KEYS,
                self.hud_left(3) + 4,
                92,
                180,
                22,
                "Все 61 клавиша".into(),
            ));
        }
        if self.modern() {
            let top = self.hud_base_bottom(extended) + 5;
            out.push((hud::MONITOR, 24, top, 232, 34, "Выбрать монитор".into()));
            out.push((
                hud::RESET_POSITION,
                520,
                top,
                200,
                34,
                "Сбросить положение".into(),
            ));
        }
        out
    }
    pub fn hud_hit(&self, x: i32, y: i32, extended: bool) -> Option<usize> {
        self.hud_areas(extended)
            .into_iter()
            .find(|(_, l, t, w, h, _)| {
                (self.px(*l)..self.px(l + w)).contains(&x)
                    && (self.px(*t)..self.px(t + h)).contains(&y)
            })
            .map(|a| a.0)
    }
}

impl Canvas<'_> {
    pub(super) fn hud_controls(&mut self, app: &App) {
        let legacy = app.placement.settings().legacy();
        let extended = legacy.is_some();
        let bottom = if self.layout.modern() {
            self.layout.hud_base_bottom(extended) + 47
        } else if extended {
            218
        } else {
            139
        };
        self.bar(0, 0, self.layout.w, bottom, BG);
        let values = app.placement.settings().percentages();
        for (i, (name, pair)) in GROUPS.iter().enumerate() {
            let x = self.layout.hud_left(i);
            let name = if extended && i == 0 {
                "Центр X"
            } else if extended && i == 1 {
                "Верх"
            } else {
                name
            };
            self.label((x + 41, 21, 108), name, 12, 600, MUTED, 1);
            let label = legacy.map_or_else(
                || format!("{}%", values[i]),
                |v| format!("{:.1}%", v.value([0, 1, 4, 5][i]) * 100.),
            );
            self.label((x + 41, 42, 108), &label, 16, 700, WHITE, 1);
            for ((key, glyph), offset) in pair.iter().zip([22, 168]) {
                let left = x + offset - 18;
                if app.desktop.hud_focus == Some(*key) {
                    self.round(left - 2, 11, 40, 42, 12, PURPLE);
                }
                self.round(left, 13, 36, 38, 10, 0x182437);
                self.label((left, 32, 36), glyph, 19, 700, CYAN, 1);
            }
        }
        if let Some(v) = legacy {
            for (i, (name, pair)) in EXTRA.iter().enumerate() {
                let x = self.layout.hud_left(i);
                self.label((x + 41, 73, 108), name, 12, 600, MUTED, 1);
                let label = if i == 2 {
                    format!("{:.2} с", v.value(6) / 1000.)
                } else {
                    format!("{:.1}%", v.value(i + 2) * 100.)
                };
                self.label((x + 41, 94, 108), &label, 16, 700, WHITE, 1);
                for ((key, glyph), offset) in pair.iter().zip([22, 168]) {
                    let left = x + offset - 18;
                    if app.desktop.hud_focus == Some(*key) {
                        self.round(left - 2, 63, 40, 42, 12, PURPLE);
                    }
                    self.round(left, 65, 36, 38, 10, 0x182437);
                    self.label((left, 84, 36), glyph, 19, 700, CYAN, 1);
                }
            }
            for (key, top, name, on) in [
                (hud::AUTO_SHOW, 65, "Автопоказ", v.enabled()),
                (hud::ALL_KEYS, 92, "Все 61 клавиша", v.all_keys()),
            ] {
                let x = self.layout.hud_left(3) + 4;
                if app.desktop.hud_focus == Some(key) {
                    self.round(x - 2, top - 2, 184, 26, 8, PURPLE);
                }
                self.round(x, top, 180, 22, 6, 0x182437);
                self.label(
                    (x, top + 11, 180),
                    &format!("{name} {}", if on { "✓" } else { "—" }),
                    12,
                    600,
                    CYAN,
                    1,
                );
            }
        }
        self.tools(app, self.layout.hud_tools_y(extended));
        if self.layout.modern() {
            let top = self.layout.hud_base_bottom(extended) + 5;
            for (key, x, w, text) in [
                (hud::MONITOR, 24, 232, app.desktop.monitor_label()),
                (hud::RESET_POSITION, 520, 200, "Сбросить положение".into()),
            ] {
                if app.desktop.hud_focus == Some(key) {
                    self.smooth_role_round(Role::Focus, (x - 2, top - 2, w + 4, 38), 9, PURPLE);
                }
                self.cta(x, top, w, 34, false);
                self.label((x + 6, top + 17, w - 12), &text, 12, 700, WHITE, 1);
            }
            let r = self.layout.hud_drag_rect(extended);
            self.cta(r.x, r.y, r.width, r.height, false);
            self.label(
                (r.x + 6, r.center_y(), r.width - 12),
                "Зажать и перетащить HUD",
                12,
                700,
                CYAN,
                1,
            );
        }
        let status = app.desktop.hud_status(app.hud_error.as_deref(), extended);
        let mut lines = vec![String::new()];
        let width = self.layout.w - 64;
        for word in status.split_whitespace() {
            let line = lines.last().unwrap();
            let next = if line.is_empty() {
                word.into()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty()
                && self
                    .letters
                    .measure(&next, 12, 600, self.layout.scale)
                    .is_some_and(|v| v.0 > self.layout.px(width))
            {
                lines.push(word.into());
            } else {
                *lines.last_mut().unwrap() = next;
            }
        }
        for (i, line) in lines.iter().take(2).enumerate() {
            self.label(
                (32, if extended { 180 } else { 67 } + i as i32 * 16, width),
                line,
                12,
                600,
                if app.hud_error.is_some() {
                    0xffb7a1
                } else {
                    MUTED
                },
                0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_hud_controls_have_distinct_targets_and_leave_tools_and_status_clear() {
        for (width, height) in [(850, 500), (880, 520), (1024, 640), (1920, 1080)] {
            for dpi in [96, 120, 144, 168, 192, 240] {
                let layout = Layout::new(width, height, dpi);
                let areas = layout.hud_areas(true);
                assert_eq!(areas.len(), 16);
                for (i, (key, x, y, w, h, _)) in areas.iter().enumerate() {
                    assert!(*x >= 0 && x + w <= layout.w);
                    assert!(*y >= 0 && y + h < layout.hud_tools_y(true) - 18);
                    let point = (layout.px(x + w / 2), layout.px(y + h / 2));
                    assert_eq!(layout.hud_hit(point.0, point.1, true), Some(*key));
                    assert!(!layout.notification_bell_hit(point.0, point.1, true));
                    for (other, xx, yy, ww, hh, _) in &areas[i + 1..] {
                        assert_ne!(key, other);
                        assert!(x + w <= *xx || xx + ww <= *x || y + h <= *yy || yy + hh <= *y);
                    }
                }
                assert!(layout.hud_tools_y(true) + 18 < 170);
                assert!(layout.px(208) < layout.hud_toolbar_bottom(true));
            }
        }
    }

    #[test]
    fn hud_controls_and_notifications_remain_separate_at_each_scale() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (960, 600),
            (1024, 640),
            (1280, 720),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192, 240] {
                let layout = Layout::new(width, height, dpi);
                let cy = layout.px(32);
                let (bell_x, bell_y, bell_w, bell_h) = layout.notification_bell_rect(true);
                assert!(bell_x >= 0 && bell_x + bell_w <= layout.w);
                assert!(bell_y >= 0 && bell_y + bell_h < 63);
                for (i, (_, pair)) in GROUPS.iter().enumerate() {
                    let left = layout.hud_left(i);
                    assert_eq!(layout.hud_hit(layout.px(left + 95), cy, false), None);
                    for ((key, _), offset) in pair.iter().zip([22, 168]) {
                        let cx = layout.px(left + offset);
                        assert_eq!(layout.hud_hit(cx, cy, false), Some(*key));
                        assert!(!layout.notification_bell_hit(cx, cy, true));
                        assert_eq!(layout.hud_hit(cx, layout.px(51), false), None);
                        assert_eq!(layout.hit(cx, cy), None);
                        assert!(left + offset + 18 + 4 <= bell_x);
                    }
                }
                let center = (
                    layout.px(bell_x + bell_w / 2),
                    layout.px(bell_y + bell_h / 2),
                );
                assert!(layout.notification_bell_hit(center.0, center.1, true));
                assert_eq!(layout.hud_hit(center.0, center.1, false), None);
                for x in 0..width {
                    assert!(
                        !layout.notification_bell_hit(x, cy, true)
                            || layout.hud_hit(x, cy, false).is_none(),
                        "HUD pointer target intercepted at {width}x{height}, DPI {dpi}"
                    );
                }
            }
        }
    }
}
