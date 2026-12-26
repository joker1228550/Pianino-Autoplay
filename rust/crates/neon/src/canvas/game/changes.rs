//! Read-only view. Navigation never changes the audition anchor, active
//! arrangement or file. Source and output indices belong to one draft.
use super::*;
use crate::{
    changes::Changes,
    desk::pitch,
    win::game::{ROW, SOURCE},
};
use pianino_assist::majestic::Review;

fn time(us: u64) -> String {
    format!(
        "{}:{:02}.{:03}",
        us / 60_000_000,
        us / 1_000_000 % 60,
        us / 1000 % 1000
    )
}
impl Layout {
    fn divider(&self) -> i32 {
        (self.w / 3).clamp(270, 406)
    }
    fn rows(&self, c: &Changes, len: usize) -> std::ops::Range<usize> {
        let count = ((self.h - 318) / 37).max(1) as usize;
        let first = c
            .source()
            .saturating_sub(count / 2)
            .min(len.saturating_sub(count));
        first..(first + count).min(len)
    }
    pub(super) fn navigation(&self, c: &Changes, len: usize) -> Vec<Button> {
        let (w, h) = (self.w, self.h);
        let div = self.divider();
        let mut buttons = vec![
            Button(27, 34, h - 68, 136, 42),
            Button(SOURCE, w - 262, h - 68, 228, 42),
            Button(0x21, div - 93, 81, 38, 33),
            Button(0x22, div - 47, 81, 38, 33),
            Button(0x26, 49, h - 174, 85, 32),
            Button(0x28, div - 111, h - 174, 85, 32),
        ];
        if c.output().is_some() {
            let x = 178 + (w - 860) / 2;
            buttons.extend([
                Button(0x41, x, h - 68, 91, 42),
                Button(0x42, x + 97, h - 68, 99, 42),
                Button(0x20, x + 202, h - 68, 112, 42),
                Button(sc::STOP, x + 320, h - 68, 86, 42),
            ]);
        }
        if c.position().1 > 1 {
            buttons.extend([
                Button(0x25, w - 138, h - 175, 40, 34),
                Button(0x27, w - 90, h - 175, 40, 34),
            ]);
        }
        if c.group().1 > 1 {
            buttons.push(Button(9, div + 29, h - 175, 179, 34));
        }
        for (i, row) in self.rows(c, len).enumerate() {
            buttons.push(Button(ROW + row, 42, 137 + i as i32 * 37, div - 58, 35));
        }
        buttons
    }
    pub(super) fn change_hit(&self, c: &Changes, len: usize, x: i32, y: i32) -> Option<usize> {
        self.navigation(c, len)
            .into_iter()
            .find(|b| {
                b.hit(
                    (x as f32 / self.scale) as i32 - self.offset,
                    (y as f32 / self.scale) as i32,
                )
            })
            .map(|b| b.0)
    }
}
impl Canvas<'_> {
    pub(super) fn changes(&mut self, app: &App, c: &Changes, r: &Review) {
        let (w, h) = (self.layout.w, self.layout.h);
        let div = self.layout.divider();
        let project = &app.book.project;
        let song = project.song();
        let i = c.source();
        let n = &song.notes[i];
        let o = c.output();
        let output = o.map(|idx| &r.song.notes[idx]);
        let (j, count) = c.position();
        let (s, group) = c.group();
        let generated = o.is_some_and(|idx| r.generated[idx]);
        let peak = o == Some(r.report.after.peak_index) && !r.report.after.fits();
        self.label((298, 32, w - 510), "Что изменилось", 18, 700, WHITE, 0);
        self.label(
            (w - 206, 32, 170),
            &format!("Majestic   ·   {}%", r.report.speed),
            15,
            700,
            CYAN,
            2,
        );
        self.label((36, 97, div - 134), "Изменения", 16, 700, WHITE, 0);
        let mut number = format!("Нота  {}  из  {}", i + 1, song.notes.len());
        if let Some((bar, beat)) = song.tempo_map.bar_beat(n.start_tick) {
            let metric = format!("    ·    Такт {bar}, доля {beat}");
            if ((number.chars().count() + metric.chars().count()) as i32) * 10 <= w - div - 222 {
                number.push_str(&metric);
            }
        }
        self.label((div + 12, 97, w - div - 222), &number, 17, 700, WHITE, 0);
        let kind = if peak {
            "Перегрузка"
        } else if output.is_none() {
            "Исключена"
        } else if generated {
            "Автоповтор"
        } else if group > 1 {
            "Общая клавиша"
        } else if c.different(i) {
            "Изменена"
        } else {
            "Без правок"
        };
        self.label(
            (w - 203, 97, 166),
            kind,
            15,
            700,
            if peak { PINK } else { CYAN },
            2,
        );
        self.panel(34, 125, div - 42, h - 254, PURPLE);
        self.panel(div + 8, 125, w - div - 42, h - 254, CYAN);
        let left = div + 28;
        let room = w - left - 54;
        let span = (h - 323) / 6;
        let y = 149 + span / 2;
        let compact = if room < 630 { 14 } else { 16 };
        let key = output
            .and_then(|n| app.keyboard.label(n.pitch))
            .unwrap_or("—");
        let desc = if let Some(b) = output {
            let d = (i16::from(b.pitch) - i16::from(n.pitch)) / 12;
            if d == 0 {
                format!(
                    "{}   →   {}     ·     Та же октава",
                    pitch(n.pitch),
                    pitch(b.pitch)
                )
            } else {
                format!(
                    "{}   →   {}     ·     Октавы   {d:+}",
                    pitch(n.pitch),
                    pitch(b.pitch)
                )
            }
        } else {
            format!("{}    ·    Нет игровой ноты", pitch(n.pitch))
        };
        self.label(
            (left, y, room - 95),
            &desc,
            if room < 600 { 17 } else { 21 },
            700,
            WHITE,
            0,
        );
        self.round(w - 110, y - 16, 55, 32, 9, 0x163c48);
        self.label((w - 110, y, 55), key, 18, 700, CYAN, 1);
        let on = |a: &pianino_midi::Note| {
            format!(
                "{}    ·    Длина {:.1} мс",
                time(a.start_us),
                (a.end_us - a.start_us) as f64 / 1000.
            )
        };
        let location = project
            .id_at(i)
            .map(|id| {
                format!(
                    "Дорожка {}   ·   Канал {}   ·   Событие {}   ·   Тик {}",
                    u32::from(id.track) + 1,
                    n.channel + 1,
                    id.ordinal + 1,
                    n.start_tick
                )
            })
            .unwrap_or_default();
        self.label((left, y + span, room), &location, compact, 600, MUTED, 0);
        self.bar(left, y + span + span / 2, room, 1, BORDER);
        for (line, name, text, ink) in [
            (2, "До", on(n), PURPLE),
            (3, "После", output.map_or("—".to_owned(), on), CYAN),
        ] {
            self.label((left, y + line * span, 80), name, compact, 700, ink, 0);
            self.label(
                (left + 85, y + line * span, room - 85),
                &text,
                compact,
                600,
                WHITE,
                0,
            );
        }
        let reason = match output {
            None if n.channel == 9 => "Канал 10 содержит ударные. Они остаются в исходнике.".into(),
            None => "В раскладке нет подходящей клавиши.".into(),
            Some(_) if peak => format!(
                "Задержка по расчёту {:.2} мс. Предел 90 мс.",
                r.report.after.worst_us() as f64 / 1000.
            ),
            Some(b) if generated => format!("Дополнительное нажатие на тике {}.", b.start_tick),
            Some(_) if group > 1 && r.report.restored > 0 => {
                "Общая группа после сверки предыдущих повторов.".into()
            }
            Some(_) if group > 1 => format!("Одна клавиша для группы из {group} нот."),
            Some(b) if n.start_tick != b.start_tick => {
                format!("Начало перенесено к аккорду на тик {}.", b.start_tick)
            }
            Some(b) if n.pitch != b.pitch => "Высота перенесена в диапазон раскладки.".into(),
            Some(_) if count > 1 => "Удержание разбито на несколько нажатий.".into(),
            Some(b) if n.end_tick != b.end_tick => {
                "Длина изменена при подготовке игровой партии.".into()
            }
            Some(_) if r.report.speed != 100 => "Время изменилось вместе с темпом партии.".into(),
            Some(_) => "Начало и длина сохранены.".into(),
        };
        self.label(
            (left, y + 4 * span, room),
            &reason,
            compact,
            600,
            if peak { PINK } else { WHITE },
            0,
        );
        let note = if group > 1 {
            format!("Источник  {} / {}", s + 1, group)
        } else if count != 0 {
            "Один источник".into()
        } else {
            "Только исходник".into()
        };
        self.label((left, y + 5 * span, room / 2), &note, 14, 600, MUTED, 0);
        if count > 0 {
            self.label(
                (left + room / 2, y + 5 * span, room / 2),
                &format!("Нажатие  {} / {}", j + 1, count),
                14,
                700,
                if generated { GOLD } else { CYAN },
                2,
            );
        }
        let p = &app.game;
        let hint = if p.error {
            &p.status
        } else {
            o.map_or(
                "Нет пары для сравнения на фортепиано. Эта нота остаётся в исходнике.",
                |idx| r.repeat_reason(idx),
            )
        };
        self.label(
            (36, h - 101, w - 72),
            hint,
            15,
            600,
            if p.error {
                PINK
            } else if generated {
                GOLD
            } else {
                CYAN
            },
            0,
        );
        if o.is_none() {
            self.label(
                (184, h - 47, w - 462),
                "PgUp / PgDn    ·    Между изменениями",
                14,
                600,
                MUTED,
                1,
            );
        }
        for Button(k, x, top, width, height) in self.layout.navigation(c, song.notes.len()) {
            let cy = top + height / 2;
            if p.review_focus == Some(k) {
                self.round(x - 2, top - 2, width + 4, height + 4, 11, WHITE);
            }
            if k >= ROW {
                let row = k - ROW;
                let a = &song.notes[row];
                if i == row {
                    self.round(x, top, width, height, 9, 0x29345c);
                }
                self.circle(x + 13, cy, 3, if c.different(row) { GOLD } else { MUTED });
                self.label(
                    (x + 26, cy, 56),
                    &pitch(a.pitch),
                    15,
                    700,
                    if i == row { CYAN } else { WHITE },
                    0,
                );
                self.label(
                    (x + 83, cy, width - 97),
                    &time(a.start_us),
                    14,
                    600,
                    if i == row { WHITE } else { MUTED },
                    2,
                );
                continue;
            }
            let caption = match k {
                27 => "Назад  Esc",
                SOURCE => "К исходной ноте  Enter",
                0x41 => "До",
                0x42 => "После",
                0x20 if p.phase == Phase::Paused => "Продолжить",
                0x20 => "Пауза",
                sc::STOP => "Стоп",
                0x21 | 0x25 => "←",
                0x22 | 0x27 => "→",
                0x26 => "Вверх",
                0x28 => "Вниз",
                9 => "Другой источник  Tab",
                _ => "",
            };
            let listening = matches!(k, 0x41 | 0x42) && p.side == k - 0x40 && p.phase.busy();
            let active = listening || k == SOURCE;
            self.cta(x, top, width, height, active);
            let audition = matches!(k, 0x41 | 0x42);
            let icon = if audition && app.keys.label(sc::GAME, k).is_empty() {
                self.triangle(x + 13, cy, if active { BG } else { CYAN });
                20
            } else {
                0
            };
            let muted = matches!(k, 0x20 | sc::STOP) && !p.phase.busy();
            self.action_label(
                (x + icon, cy, width - icon),
                &app.keys
                    .caption(sc::GAME, if k == 0x20 { sc::PAUSE } else { k }, caption),
                if active {
                    BG
                } else if muted {
                    MUTED
                } else {
                    WHITE
                },
            );
        }
    }
}
