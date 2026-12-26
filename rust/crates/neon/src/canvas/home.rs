//! One geometry source for the empty studio's accessible actions.
use super::*;

impl Layout {
    pub(super) fn home_buttons(&self) -> [(i32, i32, i32, i32, &'static str); 7] {
        if let Some(g) = &self.home_reflow {
            return std::array::from_fn(|i| {
                let r = g.actions[i];
                (r.x, r.y, r.width, r.height, reflow::HOME_LABELS[i])
            });
        }
        let offset = self.studio_offset();
        let width = (self.w - offset - 80).min(720);
        let left = offset + (self.w - offset - width) / 2;
        let top = self.h / 2 - 4;
        let half = (width - 12) / 2;
        let third = (width - 24) / 3;
        [
            (left, top, half, 56, reflow::HOME_LABELS[0]),
            (
                left + half + 12,
                top,
                width - half - 12,
                56,
                reflow::HOME_LABELS[1],
            ),
            (left, top + 72, third, 44, reflow::HOME_LABELS[2]),
            (
                left + third + 12,
                top + 72,
                third,
                44,
                reflow::HOME_LABELS[3],
            ),
            (
                left + 2 * (third + 12),
                top + 72,
                width - 2 * (third + 12),
                44,
                reflow::HOME_LABELS[4],
            ),
            (left, top + 126, half, 36, reflow::HOME_LABELS[5]),
            (
                left + half + 12,
                top + 126,
                half,
                36,
                reflow::HOME_LABELS[6],
            ),
        ]
    }

    pub fn home_hit(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.logical_point(x, y);
        self.home_buttons()
            .iter()
            .position(|&(l, t, w, h, _)| (l..l + w).contains(&x) && (t..t + h).contains(&y))
    }
}

impl Canvas<'_> {
    pub(super) fn home(&mut self, app: &App) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label((300, 32, w - 336), "Студия", 16, 600, MUTED, 0);
        let offset = self.layout.studio_offset();
        let width = (w - offset - 80).min(720);
        let left = offset + (w - offset - width) / 2;
        let top = h / 2 - 4;
        let title = if app.loading.active() {
            "Открываем композицию…"
        } else {
            "Нет открытой композиции"
        };
        let status = if let Some(g) = self.layout.home_reflow.clone() {
            let r = g.panel;
            self.round(r.x, r.y, r.width, r.height, 20, SURFACE);
            self.label(
                (g.title.x, g.title.center_y(), g.title.width),
                title,
                26,
                700,
                WHITE,
                0,
            );
            for (r, line) in g.help {
                self.label((r.x, r.center_y(), r.width), &line, 15, 500, MUTED, 0);
            }
            (g.status.x, g.status.center_y(), g.status.width)
        } else {
            self.round(left - 16, top - 116, width + 32, 286, 20, SURFACE);
            self.label((left + 18, top - 80, width - 36), title, 26, 700, WHITE, 0);
            self.label(
                (left + 18, top - 42, width - 36),
                reflow::HOME_HELP,
                15,
                500,
                MUTED,
                0,
            );
            (left, top + 187, width)
        };
        for (i, (x, y, bw, bh, name)) in self.layout.home_buttons().into_iter().enumerate() {
            let active = app.focus == Some(i) || app.hover == Some(i);
            self.round(x, y, bw, bh, 12, if active { CYAN } else { BORDER });
            self.round_as(Role::Button, (x + 1, y + 1, bw - 2, bh - 2), 11, 0x20253b);
            self.label_as(
                Role::ButtonText,
                (x + 8, y + bh / 2, bw - 16),
                name,
                (16, 700),
                WHITE,
                1,
            );
        }
        self.label(
            status,
            app.hud_error
                .as_deref()
                .or_else(|| app.loading.status())
                .unwrap_or("Ноты и воспроизведение доступны после открытия партии."),
            14,
            500,
            MUTED,
            0,
        );
    }
}
