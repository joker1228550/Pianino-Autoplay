//! The row, checkbox and action rectangles are shared by paint and hit tests.
use super::*;
use crate::accessibility::{Bounds, Scroll};
use crate::notes::selection::*;
use pianino_midi::Bookmarks;

fn selection_time(s: &Selection, empty: &str) -> String {
    s.bounds.map_or_else(
        || empty.to_owned(),
        |(a, z)| format!("{}   –   {}", millis(a), millis(z)),
    )
}

#[cfg(test)]
mod accessibility_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn selection_scroll_checkboxes_and_buttons_share_painted_hit_rectangles() {
        let mut book = Book::read(
            Path::new("selection.mid"),
            include_bytes!("../../../../../fixtures/neon-etude.mid"),
        )
        .unwrap();
        book.pick();
        let total = book.project.ids().len();
        for (width, height) in [(850, 500), (880, 520), (1024, 640), (1920, 1080)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::new(width, height, dpi);
                let count = layout.accessible_selection_scroll(&book).visible;
                book.scroll_to(usize::MAX, count);
                let scroll = layout.accessible_selection_scroll(&book);
                let list = layout.accessible_selection_list(&book);
                assert_eq!(scroll.first, total.saturating_sub(count));
                assert!(
                    list.x >= 0.
                        && list.y >= 0.
                        && list.x + list.width <= width as f64
                        && list.y + list.height <= height as f64
                );
                for index in scroll.first..total {
                    let row = layout.accessible_selection_row(&book, index);
                    let check = layout.accessible_selection_check(&book, index);
                    assert!(
                        row.x >= list.x
                            && row.y >= list.y
                            && row.x + row.width <= list.x + list.width
                            && row.y + row.height <= list.y + list.height
                    );
                    assert!(
                        check.x >= row.x
                            && check.y >= row.y
                            && check.x + check.width <= row.x + row.width
                            && check.y + check.height <= row.y + row.height
                    );
                    let (x, y) = layout.logical_point(
                        (check.x + check.width / 2.) as i32,
                        (check.y + check.height / 2.) as i32,
                    );
                    assert_eq!(layout.pick_hit(&book, x, y), Some(CHECK + index));
                    let (x, y) = layout.logical_point(
                        (row.x + row.width / 2.) as i32,
                        (row.y + row.height / 2.) as i32,
                    );
                    assert_eq!(layout.pick_hit(&book, x, y), Some(SELECT + index));
                }
                for marks in [false, true] {
                    book.selection.as_mut().unwrap().marks = marks;
                    for (key, bounds, _) in layout.accessible_selection(&book) {
                        let (x, y) = layout.logical_point(
                            (bounds.x + bounds.width / 2.) as i32,
                            (bounds.y + bounds.height / 2.) as i32,
                        );
                        assert_eq!(layout.pick_hit(&book, x, y), Some(key));
                    }
                }
                assert_eq!(book.cursor, 0);
                assert_eq!(book.selection.as_ref().unwrap().rows.len(), 1);
                assert!(!book.dirty());
            }
        }
    }
}

impl Layout {
    fn page(&self, b: &Book) -> (usize, usize, i32) {
        let rows = ((self.h - 234) / 44).clamp(5, 16) as usize;
        let first = b.selection_first_row(rows);
        (
            first,
            (first + rows).min(b.project.ids().len()),
            ((self.h - 234) / rows as i32).clamp(44, 60),
        )
    }
    pub fn accessible_selection_scroll(&self, b: &Book) -> Scroll {
        let rows = ((self.h - 234) / 44).clamp(5, 16) as usize;
        Scroll::new(b.selection_first_row(rows), rows, b.project.ids().len())
    }
    pub fn accessible_selection_list(&self, b: &Book) -> Bounds {
        let (_, _, stride) = self.page(b);
        self.accessible_rect(
            42,
            136,
            self.w - 350,
            self.accessible_selection_scroll(b).visible as i32 * stride,
        )
    }
    pub fn accessible_selection_row(&self, b: &Book, index: usize) -> Bounds {
        let (first, end, stride) = self.page(b);
        if !(first..end).contains(&index) {
            return Bounds::default();
        }
        self.accessible_rect(
            42,
            138 + (index - first) as i32 * stride,
            self.w - 350,
            stride - 4,
        )
    }
    pub fn accessible_selection_check(&self, b: &Book, index: usize) -> Bounds {
        let (first, end, stride) = self.page(b);
        if !(first..end).contains(&index) {
            return Bounds::default();
        }
        self.accessible_rect(
            54,
            127 + (index - first) as i32 * stride + stride / 2,
            18,
            18,
        )
    }
    pub fn accessible_selection(&self, b: &Book) -> Vec<(usize, Bounds, String)> {
        self.pick_buttons(b)
            .into_iter()
            .map(|Button(key, x, y, w, label)| {
                let half = self.source_button_half(y, w);
                (
                    key,
                    self.accessible_rect(x, y - half, w, half * 2),
                    label.into(),
                )
            })
            .collect()
    }
    pub fn accessible_selection_slot(&self) -> Bounds {
        self.accessible_rect(self.w - 221, 140, 120, 36)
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
    fn pick_buttons(&self, b: &Book) -> Vec<Button> {
        let (w, h) = (self.w, self.h);
        let s = b.selection.as_ref().unwrap();
        let label = if s.rows.contains(&b.cursor) {
            "Снять"
        } else {
            "Отметить"
        };
        let mut controls = vec![
            Button(HEAR, w - 516, 86, 125, "Слушать"),
            Button(sc::PAUSE, w - 383, 86, 110, "Пауза"),
            Button(sc::STOP, w - 265, 86, 77, "Стоп"),
            Button(27, 36, h - 49, 133, "Назад  Esc"),
            Button(PREV_PAGE, 188, h - 49, 46, "←"),
            Button(NEXT_PAGE, 244, h - 49, 46, "→"),
            Button(LEARN, 310, h - 49, 220, "Учить фрагмент"),
            Button(APPLY, w - 232, h - 49, 196, "Правка  Enter"),
        ];
        if s.marks {
            controls.extend([
                Button(BACK, w - 180, 86, 144, "К выделению"),
                Button(PREV_SLOT, w - 267, 158, 44, "←"),
                Button(NEXT_SLOT, w - 99, 158, 44, "→"),
                Button(
                    STORE,
                    w - 271,
                    249,
                    105,
                    if s.confirm == STORE {
                        "Заменить?"
                    } else {
                        "Запомнить"
                    },
                ),
                Button(LOAD, w - 156, 249, 105, "Загрузить"),
                Button(
                    ERASE,
                    w - 271,
                    294,
                    220,
                    if s.confirm == ERASE {
                        "Удалить закладку?"
                    } else {
                        "Очистить ячейку"
                    },
                ),
            ]);
        } else {
            controls.extend([
                Button(MARKS, w - 180, 86, 144, "Закладки"),
                Button(FROM, w - 271, 224, 105, "Отсюда"),
                Button(TO, w - 156, 224, 105, "Досюда"),
                Button(TRACK, w - 271, 268, 105, "Дорожка"),
                Button(ALL, w - 156, 268, 105, "Все"),
                Button(TOGGLE, w - 271, 312, 105, label),
                Button(CLEAR, w - 156, 312, 105, "Очистить"),
            ]);
        }
        controls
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
        self.label((36, 86, 164), "Выделение нот", 21, 700, WHITE, 0);
        let pages = if w < 1050 {
            format!("{}–{} из {count}", start + 1, end)
        } else {
            format!("Исходный порядок    /    {}–{} из {count}", start + 1, end)
        };
        self.label((210, 86, w - 746), &pages, 14, 600, MUTED, 2);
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
            let info = b.project.info(id).unwrap();
            let n = &info.edited;
            let hidden = info.index.is_none() && info.reason.is_some();
            let marked = s.rows.contains(&i);
            let current = b.cursor == i;
            let over = app.hover == Some(SELECT + i + 4) || app.hover == Some(CHECK + i + 4);
            let ink = if b.project.edit(id).excluded {
                ROSE
            } else if hidden {
                MUTED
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
            let row_ink = if hidden { MUTED } else { WHITE };
            self.label((175, y, 87), &b.track_name(i), 15, 600, row_ink, 0);
            self.label((274, y, 63), &n.velocity.to_string(), 15, 600, row_ink, 0);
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
            if hidden {
                let x = if roomy { 480 } else { 339 };
                let color = if ink == ROSE { ROSE } else { GOLD };
                self.round(x, y - 11, 80, 22, 7, mix(SURFACE, color, 1, 8));
                self.label((x, y, 80), "Не звучит", 13, 700, color, 1);
            }
            self.label((right - 123, y, 104), &millis(n.start_us), 15, 600, ink, 2);
        }
        self.panel(w - 286, 109, 250, h - 207, PURPLE);
        if s.marks {
            self.bookmark_panel(b, s);
        } else {
            self.pick_panel(b, s);
        }
        let reason = b
            .project
            .info(b.id())
            .filter(|n| n.index.is_none())
            .and_then(|n| n.reason);
        let hint = b.export_note.as_deref().or(b.message).or(reason).unwrap_or(if s.marks {
            "Пробел   Отметить ноту      Tab   Действие      Enter   Выполнить      Esc   Вернуться к выделению"
        } else {
            "↑ ↓   Нота      Пробел   Отметить      Tab   Действие      Enter   Выполнить      Красным показаны исключённые ноты"
        });
        let color = if b.error {
            ROSE
        } else if b.message.is_some() {
            CYAN
        } else if reason.is_some() {
            GOLD
        } else {
            MUTED
        };
        self.label((37, h - 82, w - 74), hint, 13, 600, color, 0);
        for control in self.layout.pick_buttons(b) {
            self.pick_control(app, s, control);
        }
    }
    fn pick_panel(&mut self, b: &Book, s: &Selection) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label(
            (w - 270, 133, 218),
            &format!("Выбрано   {}", s.rows.len()),
            18,
            700,
            CYAN,
            0,
        );
        let time = selection_time(s, "Нет отмеченных нот");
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
    }
    fn bookmark_panel(&mut self, b: &Book, s: &Selection) {
        let (w, h) = (self.layout.w, self.layout.h);
        let x = w - 270;
        let marks = b.project.bookmarks();
        let count = marks.count(s.slot);
        self.label((x, 126, 119), "Закладки", 17, 700, WHITE, 0);
        self.label(
            (x + 119, 126, 99),
            &format!("Занято   {} / {}", marks.len(), Bookmarks::SLOTS),
            13,
            600,
            MUTED,
            2,
        );
        self.label(
            (x + 49, 158, 120),
            &format!("Ячейка  {}", s.slot + 1),
            15,
            700,
            WHITE,
            1,
        );
        for i in 0..Bookmarks::SLOTS {
            let color = if s.slot == i {
                PURPLE
            } else if marks.count(i) != 0 {
                CYAN
            } else {
                BORDER
            };
            self.round(x + 6 + 13 * i as i32, 182, 10, 4, 2, color);
        }
        let status = if count == 0 {
            "Ячейка свободна".to_owned()
        } else {
            format!("Нот в закладке   {count}")
        };
        self.label(
            (x, 208, 218),
            &status,
            14,
            600,
            if count == 0 { MUTED } else { CYAN },
            1,
        );
        self.bar(x, 321, 218, 1, BORDER);
        self.label(
            (x, 337, 218),
            &format!("Выбрано нот   {}", s.rows.len()),
            16,
            700,
            CYAN,
            0,
        );
        let time = selection_time(s, "Отметьте ноты в списке");
        self.label((x, 360, 218), &time, 14, 600, WHITE, 0);
        if h >= 602 {
            self.bar(x, 380, 218, 1, BORDER);
            for (i, line) in [
                "Загрузка заменяет выделение.",
                "Чтобы оставить закладки,",
                "сохраните проект .pianino",
                "в окне «Ноты».",
            ]
            .into_iter()
            .enumerate()
            {
                self.label((x, 406 + 22 * i as i32, 218), line, 14, 500, MUTED, 0);
            }
        } else {
            self.label(
                (x, 385, 218),
                "Сохраните проект в «Нотах».",
                13,
                600,
                MUTED,
                0,
            );
        }
    }
    fn pick_control(&mut self, app: &App, s: &Selection, Button(k, x, y, width, caption): Button) {
        let primary = k == APPLY;
        let focused = s.action() == k;
        let confirming = s.confirm == k;
        let playing = k == HEAR && app.audition.is_some();
        let idle = (matches!(k, sc::PAUSE | sc::STOP) && app.audition.is_none())
            || (k == LEARN && !app.book.learning_selection_available());
        let over = app.hover == Some(k + 4);
        let half = self.layout.source_button_half(y, width);
        if focused || over || confirming || playing {
            self.round(
                x - 2,
                y - half - 2,
                width + 4,
                2 * half + 4,
                13,
                if confirming {
                    GOLD
                } else if over || playing {
                    CYAN
                } else {
                    PURPLE
                },
            );
        }
        self.cta(x, y - half, width, 2 * half, primary);
        let name = match k {
            APPLY if !focused => "Правка",
            HEAR if playing => "Сначала",
            sc::PAUSE
                if app
                    .audition
                    .as_ref()
                    .is_some_and(|(_, p)| p.read().0 == Phase::Paused) =>
            {
                "Продолжить"
            }
            _ => caption,
        };
        let pad = if k == HEAR {
            self.triangle(x + 13, y, CYAN);
            26
        } else {
            0
        };
        self.action_label(
            (x + pad, y, width - pad),
            name,
            if primary {
                BG
            } else if confirming {
                GOLD
            } else if over || focused || playing || k == MARKS || k == BACK {
                CYAN
            } else if idle {
                MUTED
            } else {
                WHITE
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmarks_keep_the_list_and_transport_in_place() {
        let mut b = Book::read(
            std::path::Path::new("marks.mid"),
            include_bytes!("../../../../../fixtures/neon-etude.mid"),
        )
        .unwrap();
        b.pick();
        for (w, h) in [(850, 500), (880, 520), (1040, 600), (1280, 720)] {
            let layout = Layout::new(w, h, 96);
            for (mode, open) in [(BACK, MARKS), (MARKS, BACK)] {
                b.select(mode).unwrap();
                for (x, y, command) in [
                    (w - 453, 86, HEAR),
                    (w - 328, 86, sc::PAUSE),
                    (w - 226, 86, sc::STOP),
                    (w - 108, 86, open),
                    (62, 158, CHECK),
                    (200, 158, SELECT),
                    (100, h - 49, 27),
                    (w - 110, h - 49, APPLY),
                ] {
                    assert_eq!(layout.pick_hit(&b, x, y), Some(command));
                }
                let buttons = layout.pick_buttons(&b);
                for (i, &Button(k, x, y, width, _)) in buttons.iter().enumerate() {
                    let half = layout.source_button_half(y, width);
                    assert!(
                        (0..w).contains(&x) && x + width <= w && y - half >= 64 && y + half < h
                    );
                    assert_eq!(layout.pick_hit(&b, x + width / 2, y), Some(k));
                    for &Button(_, left, cy, span, _) in &buttons[..i] {
                        assert!(
                            left + span <= x
                                || x + width <= left
                                || (y - cy).abs() > half + layout.source_button_half(cy, span)
                        );
                    }
                }
            }
        }
    }
}
