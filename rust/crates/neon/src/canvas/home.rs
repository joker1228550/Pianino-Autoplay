//! One geometry source for the empty studio's accessible actions.
use super::*;

impl Layout {
    pub(super) fn home_buttons(&self) -> [(i32, i32, i32, i32, &'static str); 7] {
        let width = (self.w - 80).min(720);
        let left = (self.w - width) / 2;
        let top = self.h / 2 - 4;
        let half = (width - 12) / 2;
        let third = (width - 24) / 3;
        [
            (left, top, half, 56, "Открыть композицию"),
            (left + half + 12, top, width - half - 12, 56, "Новая партия"),
            (left, top + 72, third, 44, "Моя музыка"),
            (left + third + 12, top + 72, third, 44, "Версии"),
            (
                left + 2 * (third + 12),
                top + 72,
                width - 2 * (third + 12),
                44,
                "Управление",
            ),
            (left, top + 126, half, 36, "Распознавание локального WAV"),
            (left + half + 12, top + 126, half, 36, "Перенос данных"),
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
        let width = (w - 80).min(720);
        let left = (w - width) / 2;
        let top = h / 2 - 4;
        self.round(left - 16, top - 116, width + 32, 286, 20, SURFACE);
        self.label(
            (left + 18, top - 80, width - 36),
            if app.loading.active() {
                "Открываем композицию…"
            } else {
                "Нет открытой композиции"
            },
            26,
            700,
            WHITE,
            0,
        );
        self.label(
            (left + 18, top - 42, width - 36),
            "Выберите MIDI, проект или текст нот. Можно перетащить файл в окно.",
            15,
            500,
            MUTED,
            0,
        );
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
            (left, top + 187, width),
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
