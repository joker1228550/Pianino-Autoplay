//! Native-resolution sidebar; row rectangles are shared with UIA and clicks.
use super::*;
use crate::win::workspace::{self, Tone};

impl Canvas<'_> {
    pub(super) fn workspace_navigation(&mut self, app: &App) {
        let w = self.layout.w;
        let h = self.layout.h;
        self.bar(0, 0, w + 1, h + 1, 0x0c1220);
        self.bar_as(Role::Border, w - 1, 0, 1, h, BORDER);
        self.wash((12, 15, 31, 31), 8, 0x20454c, 0x30294c);
        for i in 0..3 {
            self.smooth_role_round(Role::Accent, (19 + i * 7, 23, 4, 15), 2, CYAN);
        }
        self.label((53, 23, w - 61), "PIANINO", 17, 700, WHITE, 0);
        self.label((54, 39, w - 62), "NEON STUDIO", 10, 600, MUTED, 0);
        for (y, name) in [(72, "МУЗЫКА"), (272, "ИНСТРУМЕНТЫ"), (517, "СИСТЕМА")]
        {
            self.label((14, y, w - 28), name, 10, 600, MUTED, 0);
        }
        for entry in workspace::entries(app) {
            let y = entry.page.y();
            let color = match entry.tone {
                Tone::Neutral => MUTED,
                Tone::Active => CYAN,
                Tone::Warning => 0xf4c38d,
                Tone::Error => 0xffa0ad,
            };
            if entry.selected {
                if self.palette.decoration() {
                    self.wash((8, y, 172, 42), 8, 0x1d3944, 0x27243f);
                } else {
                    self.round_as(Role::Selection, (8, y, 172, 42), 8, CYAN);
                }
                self.smooth_role_round(Role::Accent, (8, y + 7, 3, 28), 2, CYAN);
            } else if entry.enabled {
                self.smooth_role_round(Role::Button, (8, y, 172, 42), 8, 0x111a2a);
            }
            self.smooth_role_round(Role::Accent, (17, y + 16, 7, 7), 3, color);
            self.label(
                (32, y + 13, 143),
                entry.page.label(),
                13,
                700,
                if entry.enabled || entry.selected {
                    WHITE
                } else {
                    MUTED
                },
                0,
            );
            self.label((32, y + 30, 142), &entry.status, 11, 500, color, 0);
        }
        self.label((14, h - 18, w - 28), "NEON WORKSPACE", 10, 600, MUTED, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::workspace::Page;
    #[test]
    fn wide_layout_keeps_content_and_navigation_disjoint_at_real_dpi() {
        for (width, height) in [(1280, 720), (1440, 810), (1920, 1080), (2560, 1440)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::workspace(width, height, dpi);
                assert!(layout.w >= 850 && layout.h >= 660);
                assert!(layout.sidebar_px() > 0);
                assert_eq!(layout.width + layout.sidebar_px(), width);
                assert_eq!(
                    layout.accessible_rect(0, 0, 10, 10).x,
                    layout.sidebar_px() as f64
                );
                let rail = layout.sidebar_layout();
                for page in Page::ALL {
                    let bounds = rail.accessible_rect(8, page.y(), 172, 42);
                    assert!(
                        bounds.x >= 0.0 && bounds.x + bounds.width <= layout.sidebar_px() as f64
                    );
                    assert!(bounds.y + bounds.height <= height as f64);
                }
            }
        }
        assert_eq!(Layout::workspace(850, 500, 96).sidebar_px(), 0);
    }
}
