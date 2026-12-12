//! The index and its base order stay separate from the current visible slice.
use super::*;
use crate::win::music::{
    Action::{self, *},
    Panel,
};
const TOP: i32 = 150;
const HEIGHT: i32 = 40;
type Button = (Action, i32, i32, i32, &'static str);
impl Layout {
    fn music_pos(&self) -> (i32, i32) {
        (self.w - 316, if self.h < 680 { 158 } else { 179 })
    }
    pub fn music_entry_hit(&self, x: i32, y: i32) -> bool {
        let (x, y) = self.logical_point(x, y);
        let (l, t) = self.music_pos();
        (l..l + 132).contains(&x) && (t..t + 34).contains(&y)
    }
    pub fn music_count(&self) -> usize {
        ((self.h - TOP - 118) / HEIGHT).max(1) as usize
    }
    fn music_buttons(&self, p: &Panel) -> Vec<Button> {
        let (w, b) = (self.w, self.h - 48);
        if p.name.is_some() {
            return vec![
                (Back, 36, b, 113, "Отмена"),
                (Name, 269, b, 122, "Сохранить"),
            ];
        }
        vec![
            (Insert, 299, 32, 158, "Следующими"),
            (Append, 467, 32, 115, "В конец"),
            (Queue, w - 194, 32, 158, "Очередь"),
            (Add, 36, 94, 149, "+ Добавить…"),
            (
                All,
                36,
                130,
                192,
                if p.view.all_marked() {
                    "Снять выделение"
                } else {
                    "Выбрать показанные"
                },
            ),
            (Reset, 245, 130, 167, "Сбросить фильтры"),
            (Search, 195, 94, w - 544, "Поиск по музыке"),
            (Starred, w - 339, 94, 148, "Избранное"),
            (
                Sort,
                w - 181,
                94,
                145,
                if p.view.alphabetical {
                    "По алфавиту"
                } else {
                    "По порядку"
                },
            ),
            (
                Back,
                36,
                b,
                99,
                if p.busy() {
                    "Отменить"
                } else {
                    "Назад"
                },
            ),
            (Favorite, 144, b, 117, "Избранное"),
            (Name, 270, b, 115, "Название"),
            (
                Remove,
                394,
                b,
                113,
                if p.removing() {
                    "Убрать?"
                } else {
                    "Убрать"
                },
            ),
            (Undo, 516, b, 119, "Вернуть"),
            (
                Open,
                644,
                b,
                w - 680,
                if p.changed() {
                    "Обновить и открыть"
                } else {
                    "Открыть"
                },
            ),
        ]
    }
    pub fn music_hit(&self, p: &Panel, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        if let Some(b) = self.music_buttons(p).into_iter().find(|&(a, l, t, w, _)| {
            (l..l + w).contains(&x)
                && (y - t).abs() <= if matches!(a, All | Reset) { 12 } else { 18 }
        }) {
            return Some(b.0);
        }
        if p.name.is_some() || y < TOP || !(36..self.w - 36).contains(&x) {
            return None;
        }
        let n = self.music_count();
        let row = ((y - TOP) / HEIGHT) as usize;
        let i = p.view.current / n * n + row;
        (row < n && i < p.view.rows.len()).then_some(if x < 82 { Mark(i) } else { Row(i) })
    }
}
fn tail(text: &str, n: usize) -> String {
    let skipped = text.chars().count().saturating_sub(n);
    if skipped == 0 {
        text.to_owned()
    } else {
        format!("…{}", text.chars().skip(skipped).collect::<String>())
    }
}
impl Canvas<'_> {
    pub(super) fn music_entry(&mut self, app: &App) {
        let (x, y) = self.layout.music_pos();
        if app.focus == Some(9) {
            self.round(x - 2, y - 2, 136, 38, 12, PURPLE);
        }
        self.round(x, y, 132, 34, 10, 0x173741);
        self.label((x, y + 17, 132), "Моя музыка", 14, 700, CYAN, 1)
    }
    fn music_rows(&mut self, p: &Panel) {
        let (w, h) = (self.layout.w, self.layout.h);
        let n = self.layout.music_count();
        let view = &p.view;
        let first = view.current / n * n;
        let total = view.rows.len();
        if total == 0 {
            self.panel(36, 150, w - 72, 177, PURPLE);
            let (a, b) = if p.lib.songs().is_empty() {
                (
                    "Добавьте первую композицию",
                    "Выберите файлы или перетащите сюда папку. Поддерживаются MIDI, TXT, .autoplay и .pianino.",
                )
            } else {
                (
                    "Совпадений нет",
                    "Измените запрос или отключите фильтр «Избранное».",
                )
            };
            self.label((60, 197, w - 120), a, 21, 700, WHITE, 1);
            self.label((60, 242, w - 120), b, 14, 600, MUTED, 1);
            return;
        }
        self.label((w / 2 + 10, 130, w / 2 - 242), "Файл", 13, 700, MUTED, 0);
        self.label(
            (w - 238, 130, 190),
            &format!("{}–{}  из  {total}", first + 1, (first + n).min(total)),
            13,
            600,
            MUTED,
            2,
        );
        for i in first..(first + n).min(total) {
            let s = view.song(&p.lib, i).unwrap();
            let y = TOP + (i - first) as i32 * HEIGHT;
            let selected = view.marked.contains(&s.id);
            if p.focus == Row(i) {
                self.round(35, y - 1, w - 70, 39, 11, PURPLE);
            }
            self.round(
                36,
                y,
                w - 72,
                37,
                10,
                if selected { 0x28274b } else { SURFACE },
            );
            self.round(49, y + 10, 18, 18, 5, if selected { CYAN } else { BORDER });
            if selected {
                self.label((49, y + 19, 18), "✓", 13, 700, BG, 1)
            } else {
                self.round(50, y + 11, 16, 16, 4, SURFACE);
            }
            self.label(
                (88, y + 19, w / 2 - 90),
                &s.title,
                15,
                if selected { 700 } else { 600 },
                WHITE,
                0,
            );
            let file = s.path.file_name().unwrap_or_default().to_string_lossy();
            self.label((w / 2 + 10, y + 19, w / 2 - 107), &file, 14, 600, MUTED, 0);
            if s.favorite {
                self.label((w - 89, y + 19, 40), "★", 17, 700, 0xffce89, 1);
            }
        }
        if let Some(song) = view.song(&p.lib, view.current) {
            self.label(
                (36, h - 117, w - 72),
                &tail(&song.path.to_string_lossy(), ((w - 76) / 10) as usize),
                13,
                600,
                MUTED,
                0,
            );
        }
    }
    pub(super) fn music(&mut self, p: &Panel) {
        let (w, h) = (self.layout.w, self.layout.h);
        if p.deck.open {
            self.playlist(p);
            return;
        }
        if p.name.is_some() {
            self.label((298, 32, w - 334), "Моя музыка", 18, 700, WHITE, 0);
        } else {
            self.label(
                (584, 32, w - 782),
                &format!("✓ {}", p.view.marked.len()),
                14,
                600,
                CYAN,
                1,
            );
        }
        if let Some(name) = &p.name {
            self.panel(36, 127, w - 72, 169, PURPLE);
            self.label(
                (60, 164, w - 120),
                "Новое название композиции",
                18,
                700,
                WHITE,
                0,
            );
            self.round(58, 191, w - 116, 45, 11, CYAN);
            self.round(59, 192, w - 118, 43, 10, SURFACE);
            let field = tail(name, ((w - 175) / 18) as usize);
            self.label((77, 213, w - 154), &format!("{field}│"), 17, 600, WHITE, 0);
            self.label(
                (60, 263, w - 120),
                "Изменится только название в списке. Исходный файл сохранит своё имя.",
                15,
                600,
                MUTED,
                0,
            );
        } else {
            self.music_rows(p);
        }
        let (tip, ink) = if !p.message.is_empty() {
            (
                p.message.as_str(),
                if p.error {
                    0xff92a5
                } else if p.removing() {
                    0xffce89
                } else {
                    CYAN
                },
            )
        } else if p.name.is_some() {
            ("Enter сохраняет название, Esc отменяет ввод.", MUTED)
        } else if p.busy() {
            ("Проверяем файлы. Esc отменяет импорт.", CYAN)
        } else {
            (
                "Пробел   Выделить      Shift + ↑ ↓   Диапазон      Enter   Открыть      Esc   Назад",
                MUTED,
            )
        };
        self.label((36, h - 91, w - 72), tip, 14, 600, ink, 0);
        for (a, x, y, width, label) in self.layout.music_buttons(p) {
            if matches!(a, All | Reset) {
                let enabled = if a == All {
                    !p.view.rows.is_empty()
                } else {
                    p.view.favorites || !p.view.query.is_empty()
                };
                if p.focus == a {
                    self.round(x, y - 12, width, 24, 7, 0x333051);
                }
                let color = if enabled { CYAN } else { MUTED };
                if a == All {
                    let selected = p.view.all_marked();
                    self.round(
                        x + 13,
                        y - 9,
                        18,
                        18,
                        5,
                        if selected { CYAN } else { BORDER },
                    );
                    if selected {
                        self.label((x + 13, y, 18), "✓", 13, 700, BG, 1);
                    } else {
                        self.round(x + 14, y - 8, 16, 16, 4, SURFACE);
                    }
                    self.label((x + 42, y, width - 42), label, 13, 600, color, 0);
                } else {
                    self.label((x, y, width), label, 13, 600, color, 1);
                }
                continue;
            }
            let active = a == Starred && p.view.favorites || a == Sort && p.view.alphabetical;
            let primary = a == Open && p.view.marked.len() == 1 || a == Name && p.name.is_some();
            if p.focus == a || active || (a == Remove && p.removing()) {
                self.round(
                    x - 2,
                    y - 20,
                    width + 4,
                    40,
                    12,
                    if a == Remove && p.removing() {
                        0xffce89
                    } else if active {
                        CYAN
                    } else {
                        PURPLE
                    },
                )
            }
            self.cta(x, y - 18, width, 36, primary);
            if a == Search {
                let mut text = tail(&p.view.query, ((width - 40) / 15) as usize);
                if p.focus == Search {
                    text.push('│')
                }
                self.label(
                    (x + 14, y, width - 28),
                    if text.is_empty() { label } else { &text },
                    14,
                    600,
                    if text.is_empty() { MUTED } else { WHITE },
                    0,
                );
            } else {
                let disabled = (a == Undo && !p.lib.can_undo()) || (a == Open && !primary);
                let label = if a == Queue {
                    format!("Очередь  {}", p.deck.queue.items.len())
                } else if a == Starred {
                    format!("Избранное  {}", p.favorite_count)
                } else {
                    label.into()
                };
                self.label(
                    (x + 2, y, width - 4),
                    &label,
                    if p.changed() && a == Open { 13 } else { 14 },
                    700,
                    if primary {
                        BG
                    } else if disabled {
                        MUTED
                    } else if active {
                        CYAN
                    } else {
                        WHITE
                    },
                    1,
                );
            }
        }
    }
}
