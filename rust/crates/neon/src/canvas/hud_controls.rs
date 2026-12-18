//! Draft HUD controls in the studio header. The popup stays click-through.
use super::*;

pub(super) const GROUPS: [(&str, [(usize, &str); 2]); 4] = [
    ("Горизонталь", [(0x25, "←"), (0x27, "→")]),
    ("Вертикаль", [(0x26, "↑"), (0x28, "↓")]),
    ("Масштаб", [(0xbd, "−"), (0xbb, "+")]),
    ("Непрозрачность", [(0x22, "−"), (0x21, "+")]),
];

impl Layout {
    pub(super) fn hud_left(&self, group: usize) -> i32 {
        (self.w - 760) / 2 + group as i32 * 190
    }
    pub fn hud_toolbar_bottom(&self) -> i32 {
        self.px(if self.h < 680 { 128 } else { 139 })
    }
    pub fn hud_hit(&self, x: i32, y: i32) -> Option<usize> {
        if !(self.px(13)..self.px(51)).contains(&y) {
            return None;
        }
        for (i, (_, pair)) in GROUPS.iter().enumerate() {
            for ((key, _), offset) in pair.iter().zip([22, 168]) {
                let cx = self.hud_left(i) + offset;
                if (self.px(cx - 18)..self.px(cx + 18)).contains(&x) {
                    return Some(*key);
                }
            }
        }
        None
    }
}

impl Canvas<'_> {
    pub(super) fn hud_controls(&mut self, app: &App) {
        self.bar(0, 0, self.layout.w, 63, BG);
        let values = app.placement.settings().percentages();
        for (i, (name, pair)) in GROUPS.iter().enumerate() {
            let x = self.layout.hud_left(i);
            self.label((x + 41, 21, 108), name, 12, 600, MUTED, 1);
            self.label(
                (x + 41, 42, 108),
                &format!("{}%", values[i]),
                16,
                700,
                WHITE,
                1,
            );
            for ((_, glyph), offset) in pair.iter().zip([22, 168]) {
                let left = x + offset - 18;
                self.round(left, 13, 36, 38, 10, 0x182437);
                self.label((left, 32, 36), glyph, 19, 700, CYAN, 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                    assert_eq!(layout.hud_hit(layout.px(left + 95), cy), None);
                    for ((key, _), offset) in pair.iter().zip([22, 168]) {
                        let cx = layout.px(left + offset);
                        assert_eq!(layout.hud_hit(cx, cy), Some(*key));
                        assert!(!layout.notification_bell_hit(cx, cy, true));
                        assert_eq!(layout.hud_hit(cx, layout.px(51)), None);
                        assert_eq!(layout.hit(cx, cy), None);
                        assert!(left + offset + 18 + 4 <= bell_x);
                    }
                }
                let center = (
                    layout.px(bell_x + bell_w / 2),
                    layout.px(bell_y + bell_h / 2),
                );
                assert!(layout.notification_bell_hit(center.0, center.1, true));
                assert_eq!(layout.hud_hit(center.0, center.1), None);
                for x in 0..width {
                    assert!(
                        !layout.notification_bell_hit(x, cy, true)
                            || layout.hud_hit(x, cy).is_none(),
                        "HUD pointer target intercepted at {width}x{height}, DPI {dpi}"
                    );
                }
            }
        }
    }
}
