//! Queue and library are two views of the same set of song identities.
use super::*;
use crate::{
    queue::Repeat,
    win::{
        music::Panel,
        playlist::{
            Action::{self, *},
            Deck,
        },
    },
};
use pianino_preview::scaled_frame;
const TOP: i32 = 150;
const STEP: i32 = 40;
type Button = (Action, i32, i32, i32, &'static str);
impl Layout {
    pub fn queue_count(&self) -> usize {
        ((self.h - TOP - 133) / STEP).max(1) as usize
    }
    fn queue_buttons(&self, d: &Deck) -> [Button; 11] {
        let y = self.h - 48;
        let w = self.w;
        [
            (
                Cycle,
                36,
                94,
                146,
                match d.queue.repeat {
                    Repeat::Off => "Без повтора",
                    Repeat::One => "Повтор одной",
                    Repeat::All => "Повтор всех",
                },
            ),
            (
                Shuffle,
                192,
                94,
                169,
                if d.queue.shuffle {
                    "Вернуть порядок"
                } else {
                    "Перемешать"
                },
            ),
            (Slower, 386, 94, 52, "−"),
            (Faster, 522, 94, 52, "+"),
            (Remove, w - 235, 94, 199, "Убрать из очереди"),
            (Back, 36, y, 126, "К музыке"),
            (Previous, 172, y, 120, "Предыдущая"),
            (Next, 302, y, 105, "Далее"),
            (Stop, 417, y, 110, "Стоп"),
            (
                Pause,
                537,
                y,
                134,
                if d.phase == Phase::Paused {
                    "Продолжить"
                } else {
                    "Пауза"
                },
            ),
            (
                Play,
                681,
                y,
                w - 717,
                if matches!(d.phase, Phase::Paused | Phase::Playing)
                    && d.queue.current == d.selected()
                {
                    "С начала"
                } else {
                    "Играть"
                },
            ),
        ]
    }
    pub fn queue_hit(&self, d: &Deck, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        if let Some(button) = self
            .queue_buttons(d)
            .iter()
            .find(|&&(_, l, m, w, _)| (l..l + w).contains(&x) && (m - y).abs() <= 18)
        {
            return Some(button.0);
        }
        if y < TOP || !(36..self.w - 36).contains(&x) {
            return None;
        }
        let row = ((y - TOP) / STEP) as usize;
        let n = self.queue_count();
        let i = d.cursor / n * n + row;
        (row < n && i < d.queue.items.len()).then_some(Row(i))
    }
}
fn clock(frame: u64) -> String {
    let secs = frame / u64::from(RATE);
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}
impl Canvas<'_> {
    pub(super) fn playlist(&mut self, p: &Panel) {
        let d = &p.deck;
        let (w, h) = (self.layout.w, self.layout.h);
        let count = d.queue.items.len();
        let heading_y = if self.layout.workspace { 130 } else { 32 };
        if !self.layout.workspace || count == 0 {
            self.label(
                (if self.layout.workspace { 36 } else { 298 }, heading_y, 170),
                "Очередь",
                18,
                700,
                WHITE,
                0,
            );
        }
        let available = d.times.as_ref().map_or(0, |ts| ts.len());
        let mut summary = if d.measuring() {
            "Считаем длительность…".to_owned()
        } else {
            format!(
                "Доступно  {available} из {count}     ·     {}",
                clock(d.total)
            )
        };
        if d.times.is_none() && !d.measuring() {
            summary = "Длительность неизвестна".into()
        }
        if !self.layout.workspace || count == 0 {
            self.label(
                (
                    if self.layout.workspace { 216 } else { 460 },
                    heading_y,
                    if self.layout.workspace {
                        w - 252
                    } else {
                        w - 496
                    },
                ),
                &summary,
                14,
                600,
                CYAN,
                2,
            );
        }
        self.label(
            (438, 94, 84),
            &format!("{} %", d.speed()),
            15,
            700,
            WHITE,
            1,
        );
        for (a, x, y, width, label) in self.layout.queue_buttons(d) {
            let on = match a {
                Cycle => d.queue.repeat != Repeat::Off,
                Shuffle => d.queue.shuffle,
                _ => false,
            };
            let primary = a == Play && count > 0 && d.phase != Phase::Opening;
            if d.focus == a || on {
                self.round(
                    x - 2,
                    y - 20,
                    width + 4,
                    40,
                    12,
                    if d.focus == a { PURPLE } else { CYAN },
                );
            }
            self.cta(x, y - 18, width, 36, primary);
            let color = if primary {
                BG
            } else if on {
                CYAN
            } else if count == 0 && a != Back && a != Cycle {
                MUTED
            } else {
                WHITE
            };
            self.label(
                (x + 3, y, width - 6),
                label,
                if matches!(a, Slower | Faster) { 20 } else { 14 },
                700,
                color,
                1,
            )
        }
        let n = self.layout.queue_count();
        let first = d.cursor / n * n;
        if count == 0 {
            self.panel(36, 148, w - 72, 145, PURPLE);
            self.label((56, 194, w - 112), "Очередь пуста", 20, 700, WHITE, 1);
            self.label(
                (56, 241, w - 112),
                "В «Моей музыке» выберите композиции и нажмите «В конец» или «Следующими».",
                14,
                600,
                MUTED,
                1,
            );
        } else {
            if self.layout.workspace {
                // Keep the aggregate visible for a populated queue, too.
                // Its range uses the existing number column; no row, control
                // or per-item time column moves at the minimum window size.
                self.label(
                    (36, 131, 80),
                    &format!("{}–{}", first + 1, (first + n).min(count)),
                    12,
                    600,
                    MUTED,
                    0,
                );
                self.label(
                    (124, 131, w - 488),
                    &format!("Очередь · {summary}"),
                    13,
                    600,
                    MUTED,
                    0,
                );
            } else {
                self.label((49, 131, 74), "№", 13, 600, MUTED, 0);
                self.label(
                    (115, 131, w - 479),
                    &format!(
                        "Композиции    {}–{} из {count}",
                        first + 1,
                        (first + n).min(count)
                    ),
                    13,
                    600,
                    MUTED,
                    0,
                );
            }
            self.label((w - 349, 131, 161), "Темп", 13, 600, MUTED, 2);
            self.label((w - 183, 131, 125), "Время", 13, 600, MUTED, 2);
            for i in first..(first + n).min(count) {
                let item = &d.queue.items[i];
                let current = Some(item.id) == d.queue.current;
                let song = d.song(&p.lib, item);
                let y = TOP + (i - first) as i32 * STEP;
                let time = d.times.as_ref().and_then(|t| t.get(&item.id));
                let missing = song.is_none() || d.times.is_some() && time.is_none();
                if d.focus == Row(i) {
                    self.round(35, y - 1, w - 70, 39, 11, PURPLE)
                }
                self.round(
                    36,
                    y,
                    w - 72,
                    37,
                    10,
                    if d.cursor == i { 0x29274d } else { SURFACE },
                );
                if current {
                    self.round(39, y + 6, 4, 25, 2, CYAN)
                }
                self.label((51, y + 19, 59), &(i + 1).to_string(), 14, 600, MUTED, 0);
                let name = song.map_or("Запись недоступна", |s| s.title.as_str());
                self.label(
                    (115, y + 19, w - 412),
                    name,
                    15,
                    600,
                    if current { CYAN } else { WHITE },
                    0,
                );
                self.label(
                    (w - 287, y + 19, 99),
                    &format!("{} %", item.speed),
                    14,
                    600,
                    MUTED,
                    2,
                );
                let duration = if missing {
                    "Недоступно".into()
                } else {
                    time.map_or_else(|| "…".into(), |t| clock(*t))
                };
                self.label(
                    (w - 183, y + 19, 125),
                    &duration,
                    14,
                    600,
                    if missing { 0xff98a9 } else { MUTED },
                    2,
                );
            }
        }
        let state = match d.phase {
            Phase::Paused => "Пауза",
            Phase::Playing => "Звучит",
            Phase::Opening => "Открытие",
            Phase::Finished => "Завершено",
            Phase::Error => "Ошибка",
            Phase::Stopped => "Остановлено",
            _ if d.position > 0 => "Сохранено",
            _ => "Готово",
        };
        let name = d
            .queue
            .current
            .and_then(|id| d.queue.items.get(d.at(id)))
            .and_then(|i| d.song(&p.lib, i))
            .map_or("Выберите композицию", |s| {
                s.title.as_str()
            });
        let frame = scaled_frame(d.position, d.playing_speed);
        self.label(
            (36, h - 119, w - 279),
            &format!("{state}    ·    {name}"),
            14,
            600,
            WHITE,
            0,
        );
        self.label(
            (w - 240, h - 119, 204),
            &format!("{}  /  {}", clock(frame), clock(d.duration)),
            14,
            600,
            CYAN,
            2,
        );
        let note = if d.message.is_empty() {
            "↑ ↓   Выбор     Enter   Играть     Esc   К музыке  ·  Исходная партия останется в студии."
        } else {
            &d.message
        };
        self.label(
            (36, h - 91, w - 72),
            note,
            14,
            600,
            if d.error { 0xff92a5 } else { MUTED },
            0,
        );
    }
}
