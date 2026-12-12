//! The row, checkbox and action rectangles are shared by paint and hit tests.
use super::*;
use crate::notes::selection::*;

impl Layout {
    fn page(&self, b: &Book) -> (usize, usize, i32) {
        let rows = ((self.h - 234) / 44).clamp(5, 16) as usize;
        let first = b.cursor / rows * rows;
        (
            first,
            (first + rows).min(b.project.ids().len()),
            ((self.h - 234) / rows as i32).clamp(44, 60),
        )
    }
    pub fn selection_page(&self, b: &Book, back: bool) -> usize {
        let (start, end, _) = self.page(b);
        let i = if back {
            start.checked_sub(1)
        } else {
            (end < b.project.ids().len()).then_some(end)
        };
        SELECT + i.unwrap_or(b.cursor)
    }
    fn pick_buttons(&self, b: &Book) -> [Button; 10] {
        let (w, h) = (self.w, self.h);
        let s = b.selection.as_ref().unwrap();
        let label = if s.rows.contains(&b.cursor) {
            "Снять"
        } else {
            "Отметить"
        };
        [
            Button(FROM, w - 271, 224, 105, "Отсюда"),
            Button(TO, w - 156, 224, 105, "Досюда"),
            Button(TRACK, w - 271, 268, 105, "Дорожка"),
            Button(ALL, w - 156, 268, 105, "Все"),
            Button(TOGGLE, w - 271, 312, 105, label),
            Button(CLEAR, w - 156, 312, 105, "Очистить"),
            Button(27, 36, h - 49, 133, "Назад  Esc"),
            Button(PREV_PAGE, 188, h - 49, 46, "←"),
            Button(NEXT_PAGE, 244, h - 49, 46, "→"),
            Button(APPLY, w - 232, h - 49, 196, "Правка  Enter"),
        ]
    }
    pub(super) fn pick_hit(&self, b: &Book, x: i32, y: i32) -> Option<usize> {
        for Button(k, l, cy, width, _) in self.pick_buttons(b) {
            if (l..l + width).contains(&x) && (y - cy).abs() <= self.source_button_half(cy, width) {
                return Some(k);
            }
        }
        if (36..self.w - 302).contains(&x) && y >= 136 {
            let (start, end, stride) = self.page(b);
            let i = start + ((y - 136) / stride) as usize;
            if i < end {
                return Some(if x < 86 { CHECK + i } else { SELECT + i });
            }
        }
        None
    }
}
impl Canvas<'_> {
    pub(super) fn pick_notes(&mut self, app: &App) {
        let b = &app.book;
        let s = b.selection.as_ref().unwrap();
        let (w, h) = (self.layout.w, self.layout.h);
        let count = b.project.ids().len();
        let (start, end, stride) = self.layout.page(b);
        let right = w - 302;
        self.label((36, 88, 266), "Выделение нот", 21, 700, WHITE, 0);
        self.label(
            (300, 88, w - 336),
            &format!(
                "Исходный порядок    /    {}–{} из {}",
                start + 1,
                end,
                count
            ),
            14,
            600,
            MUTED,
            2,
        );
        self.panel(36, 109, right - 36, h - 207, CYAN);
        let roomy = w >= 1040;
        for (x, span, name) in [
            (88, 83, "Нота"),
            (175, 84, "Дорожка"),
            (274, 63, "Сила"),
            (right - 123, 104, "Позиция"),
        ] {
            self.label(
                (x, 123, span),
                name,
                13,
                600,
                MUTED,
                if name == "Позиция" { 2 } else { 0 },
            )
        }
        if roomy {
            self.label((356, 123, 108), "Длина, тики", 13, 600, MUTED, 0)
        }
        for i in start..end {
            let y = 136 + stride * (i - start) as i32 + stride / 2;
            let id = b.project.ids()[i];
            let n = &b.project.info(id).unwrap().edited;
            let marked = s.rows.contains(&i);
            let current = b.cursor == i;
            let over = app.hover == Some(SELECT + i + 4) || app.hover == Some(CHECK + i + 4);
            let ink = if b.project.edit(id).excluded {
                ROSE
            } else if marked {
                CYAN
            } else {
                WHITE
            };
            if current || over || marked {
                self.round(
                    42,
                    y - stride / 2 + 2,
                    right - 48,
                    stride - 4,
                    10,
                    mix(
                        SURFACE,
                        if current { PURPLE } else { CYAN },
                        if current || over { 3 } else { 1 },
                        19,
                    ),
                );
            }
            if current {
                self.beam(43, y - 11, 3, 22, PURPLE)
            }
            self.round(
                54,
                y - 9,
                18,
                18,
                5,
                if marked || over { CYAN } else { MUTED },
            );
            if marked {
                self.label((54, y, 18), "✓", 14, 700, BG, 1)
            } else {
                self.round(55, y - 8, 16, 16, 4, SURFACE)
            }
            self.label((88, y, 79), &pitch(n.pitch), 16, 700, ink, 0);
            if s.anchor == i {
                self.round(141, y - 3, 6, 6, 3, PURPLE)
            }
            self.label((175, y, 87), &(id.track + 1).to_string(), 15, 600, WHITE, 0);
            self.label((274, y, 63), &n.velocity.to_string(), 15, 600, WHITE, 0);
            if roomy {
                self.label(
                    (356, y, 108),
                    &(n.end_tick - n.start_tick).to_string(),
                    15,
                    600,
                    MUTED,
                    0,
                )
            }
            self.label((right - 123, y, 104), &millis(n.start_us), 15, 600, ink, 2);
        }
        self.panel(w - 286, 109, 250, h - 207, PURPLE);
        self.label(
            (w - 270, 133, 218),
            &format!("Выбрано   {}", s.rows.len()),
            18,
            700,
            CYAN,
            0,
        );
        let time = s.bounds.map_or_else(
            || "Нет отмеченных нот".to_string(),
            |(a, z)| format!("{}   –   {}", millis(a), millis(z)),
        );
        self.label((w - 270, 162, 218), &time, 15, 600, WHITE, 0);
        self.bar(w - 270, 185, 218, 1, BORDER);
        self.round(w - 270, 353, 6, 6, 3, PURPLE);
        self.label(
            (w - 256, 356, 205),
            &format!("Начало диапазона   № {}", s.anchor + 1),
            13,
            600,
            MUTED,
            0,
        );
        self.label(
            (w - 270, 383, 218),
            &format!("Текущая нота   № {}", b.cursor + 1),
            13,
            600,
            WHITE,
            0,
        );
        if h >= 628 {
            self.bar(w - 270, 411, 218, 1, BORDER);
            for (j, line) in [
                "«Досюда» добавляет ноты",
                "между двумя границами.",
                "Снимите лишние галочки",
                "перед правкой.",
            ]
            .iter()
            .enumerate()
            {
                self.label((w - 270, 439 + j as i32 * 21, 218), line, 14, 500, MUTED, 0);
            }
        }
        self.label((37,h-82,w-74), b.message.unwrap_or("↑ ↓   Нота      Пробел   Отметить      Tab   Действие      Enter   Выполнить      Красным показаны исключённые ноты"),13,600,if b.error {ROSE}else{MUTED},0);
        self.label((310, h - 49, w - 555), "Страницы", 14, 600, MUTED, 0);
        for Button(k, x, y, width, caption) in self.layout.pick_buttons(b) {
            let primary = k == APPLY;
            let focused = ACTIONS[s.focus] == k;
            let over = app.hover == Some(k + 4);
            let half = self.layout.source_button_half(y, width);
            if focused || over {
                self.round(
                    x - 2,
                    y - half - 2,
                    width + 4,
                    2 * half + 4,
                    13,
                    if over { CYAN } else { PURPLE },
                );
            }
            self.cta(x, y - half, width, 2 * half, primary);
            let name = if primary && s.focus != 0 {
                "Правка"
            } else {
                caption
            };
            self.action_label(
                (x, y, width),
                name,
                if primary {
                    BG
                } else if over || focused {
                    CYAN
                } else {
                    WHITE
                },
            );
        }
    }
}
