//! Shared logical hit rectangles for the three offline import routes.
use super::*;
use crate::win::import::Panel;

impl Layout {
    fn import_area(&self) -> (i32, i32, i32) {
        let w = (self.w - 72).min(920);
        ((self.w - w) / 2, (self.h - 520) / 2 + 78, w)
    }

    fn import_rect(&self, index: usize) -> (i32, i32, i32, i32) {
        let (l, t, w) = self.import_area();
        let third = (w - 20) / 3;
        match index {
            0..=2 => (l + (third + 10) * index as i32, t, third, 40),
            3..=5 => (l, t + 87 + (index as i32 - 3) * 48, w, 41),
            6..=8 => (l + (third + 10) * (index as i32 - 6), t + 261, third, 36),
            9 => (l, t + 364, 155, 45),
            11 => (l + 173, t + 364, w - 445, 45),
            _ => (l + w - 254, t + 364, 254, 45),
        }
    }

    pub fn import_hit(&self, panel: &Panel, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.logical_point(x, y);
        (0..=11).find(|&i| {
            let (l, t, w, h) = self.import_rect(i);
            panel.visible(i) && (l..l + w).contains(&x) && (t..t + h).contains(&y)
        })
    }
}

impl Canvas<'_> {
    pub(super) fn import(&mut self, p: &Panel) {
        let (l, t, w) = self.layout.import_area();
        self.label(
            (300, 32, self.layout.w - 336),
            "Перенос данных",
            16,
            600,
            WHITE,
            0,
        );
        let tips = [
            "Новая копия — укажите App. Для возврата нажмите «Выбрать копию…» и укажите папку pianino-…",
            "Выберите исходную папку App\\playlist. Все 128 партий будут проверены перед копированием.",
            if p.skill {
                "Выберите папку с neon-performance3187.json. Профиль скопируется без активации."
            } else {
                "Выберите папку с neon-performance-results3187.json. Текущий рейтинг останется без изменений."
            },
        ];
        self.label((l, t + 63, w), tips[p.tab], 15, 500, MUTED, 0);
        if p.tab == 0 {
            self.label(
                (l, t + 244, w),
                "Использовать .bak при повреждении оригинала",
                14,
                600,
                MUTED,
                0,
            );
        } else {
            let desc = if p.tab == 1 {
                "Папка назначения · Pianino128"
            } else if p.skill {
                "Папка назначения · PianinoSkills"
            } else {
                "Папка назначения · PianinoResults"
            };
            self.label((l, t + 155, w), desc, 15, 600, MUTED, 0);
        }
        for i in 0..=11 {
            if !p.visible(i) {
                continue;
            }
            let (x, y, bw, bh) = self.layout.import_rect(i);
            let chosen = p.tab == i || ((6..=8).contains(&i) && p.recover[i - 6]);
            let primary = i == 10 && !p.busy();
            let line = if p.focus == i { CYAN } else { BORDER };
            let fill = if primary {
                CYAN
            } else if chosen {
                0x15353e
            } else {
                SURFACE
            };
            self.round(x, y, bw, bh, 10, line);
            self.round(x + 1, y + 1, bw - 2, bh - 2, 10, fill);
            let color = if primary {
                BG
            } else if chosen {
                CYAN
            } else {
                WHITE
            };
            let title = match i {
                0 => "Профиль 3.x",
                1 => "Комплектные ноты",
                2 if p.skill => "Профиль навыков",
                2 => "Результаты",
                3 => "Источник",
                4 => "Профиль",
                5 if p.has_copy() => "Папка копии",
                5 => "Куда сохранить",
                6 => "Настройки",
                7 => "Библиотека",
                8 => "Рабочая область",
                9 if p.ready() => "Отмена   Esc",
                9 => "Назад   Esc",
                _ if p.busy() => "Подождите…",
                11 if p.skill => "Перейти к результатам",
                11 if p.tab == 2 => "Перенести навыки",
                11 if p.has_copy() => "Открыть копию",
                11 => "Выбрать копию…",
                _ if p.done => "Новая проверка",
                _ if p.ready() => "Создать копию",
                _ if p.tab == 0 => "Проверить план",
                _ => "Продолжить",
            };
            let cy = y + bh / 2;
            if (3..=5).contains(&i) {
                let path = [&p.from, &p.profile, &p.to][i - 3];
                let text = match path {
                    Some(v) => v.to_string_lossy(),
                    None if i == 4 => "По умолчанию · App\\UserData".into(),
                    None => "Выбрать папку…".into(),
                };
                self.label((x + 16, cy, 151), title, 15, 600, WHITE, 0);
                self.label((x + 174, cy, bw - 190), &text, 15, 500, MUTED, 0);
            } else {
                let label = if i >= 6 && chosen {
                    format!("✓  {title}")
                } else {
                    title.to_string()
                };
                self.label((x + 5, cy, bw - 10), &label, 15, 600, color, 1);
            }
        }
        let ink = if p.failed { 0xff929d } else { CYAN };
        self.label((l, t + 318, w), &p.note, 15, 600, ink, 0);
        self.label((l, t + 341, w), &p.detail, 14, 500, MUTED, 0);
        if p.visible(11) {
            return;
        }
        self.label(
            (l + 173, t + 386, w - 445),
            "Tab   переход     Enter   выбор",
            14,
            500,
            MUTED,
            1,
        );
    }
}
