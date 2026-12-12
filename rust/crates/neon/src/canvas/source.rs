//! Source inspection and draft editing reuse the studio surface. Buttons
//! and keyboard commands share IDs. Hit-testing uses logical, DPI-free units.
use super::*;
use crate::{
    desk::pitch,
    notes::{Book, FIELD, FIELDS, SELECT},
};

const ROSE: u32 = 0xff92a5;
const GOLD: u32 = 0xffce89;
const FAINT: u32 = 0x1b2a43;

fn millis(us: u64) -> String {
    format!(
        "{}:{:02}.{:03}",
        us / 60_000_000,
        (us / 1_000_000) % 60,
        (us / 1000) % 1000
    )
}
struct Button(usize, i32, i32, i32, &'static str);

impl Layout {
    fn source_top(&self) -> i32 {
        if self.h < 600 { 129 } else { 155 }
    }
    fn source_list(&self, b: &Book) -> (usize, usize, i32) {
        let height = self.h - 150 - self.source_top();
        let rows = ((height - 43) / 42).clamp(3, 8) as usize;
        let first = b
            .cursor
            .saturating_sub(rows / 2)
            .min(b.project.ids().len().saturating_sub(rows));
        (
            first,
            (first + rows).min(b.project.ids().len()),
            ((height - 43) / rows as i32).min(64),
        )
    }
    fn source_column(&self) -> i32 {
        (self.w * 29 / 100).clamp(267, 395)
    }
    fn source_buttons(&self, app: &App) -> Vec<Button> {
        let (w, h) = (self.w, self.h);
        let b = &app.book;
        let y = (64 + self.source_top()) / 2;
        let draft = b.draft.is_some();
        let mut out = vec![
            Button(
                27,
                36,
                h - 49,
                133,
                if draft {
                    "Отмена  Esc"
                } else {
                    "Назад  Esc"
                },
            ),
            Button(
                13,
                w - 232,
                h - 49,
                196,
                if draft {
                    "Применить  Enter"
                } else {
                    "Правка  Enter"
                },
            ),
            Button(0x41, w - 345, y, 144, "Исходник  A"),
            Button(
                0x42,
                w - 192,
                y,
                156,
                if draft {
                    "Черновик  B"
                } else {
                    "Результат  B"
                },
            ),
        ];
        if draft {
            if b.links().len() > 1 {
                out.push(Button(
                    0x47,
                    181,
                    h - 49,
                    194,
                    if b.group {
                        "Весь унисон  G"
                    } else {
                        "Одна нота  G"
                    },
                ))
            }
            let span = (w - 84) / 2;
            for i in 0..8 {
                let x = 36 + (i as i32 % 2) * (span + 12);
                let cy = self.field_y(i);
                out.push(Button(FIELD + 2 * i, x + span - 89, cy, 34, "−"));
                out.push(Button(FIELD + 2 * i + 1, x + span - 46, cy, 34, "+"));
            }
        } else {
            if b.links().len() > 1 {
                out.push(Button(
                    9,
                    self.source_column() + 20,
                    self.source_top() + 28,
                    147,
                    "Источники  Tab",
                ))
            }
            out.push(Button(0x5a, 178, h - 49, 105, "Отмена  Z"));
            out.push(Button(0x59, 291, h - 49, 105, "Повтор  Y"));
            out.push(Button(0x53, 404, h - 49, 139, "Сохранить  S"));
            out.push(Button(0x52, w - 370, h - 122, 164, "Вернуть MIDI  R"));
            out.push(Button(0x49, w - 198, h - 122, 162, "Копия MIDI  I"));
            if b.project.ids().len() > 3 {
                out.push(Button(
                    0x21,
                    self.source_column() - 95,
                    self.source_top() + 21,
                    32,
                    "↑",
                ));
                out.push(Button(
                    0x22,
                    self.source_column() - 57,
                    self.source_top() + 21,
                    32,
                    "↓",
                ));
            }
        }
        out
    }
    fn field_y(&self, i: usize) -> i32 {
        let top = self.source_top() + 54;
        top + (2 * (i as i32 / 2) + 1) * (self.h - 139 - top) / 8
    }
    pub fn note_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let x = (x as f32 / self.scale) as i32;
        let y = (y as f32 / self.scale) as i32;
        let b = &app.book;
        if b.open {
            for Button(id, left, mid, width, _) in self.source_buttons(app) {
                if (left..left + width).contains(&x) && (y - mid).abs() <= 16 {
                    return Some(id);
                }
            }
            if b.draft.is_none() && (36..self.source_column() - 12).contains(&x) {
                let (first, end, stride) = self.source_list(b);
                let dy = y - self.source_top() - 41;
                let i = first + dy.max(0) as usize / stride as usize;
                if dy >= 0 && i < end {
                    return Some(SELECT + i);
                }
            }
            return None;
        }
        let top = if self.h < 680 { 149 } else { 170 };
        if (self.w - 547..self.w - 441).contains(&x) && (y - top - 26).abs() < 18 {
            return Some(0x45);
        }
        if app.staged() {
            return None;
        }
        let roll = Roll::new(self, app);
        let (start, stop) = keys::studio_window(app.frame, app.duration);
        let tones = app.chart.visible(start, stop);
        for tone in tones {
            let (l, t, width, height) = roll.rect(tone);
            if (l - 2..l + width + 2).contains(&x) && (t - 2..t + height + 2).contains(&y) {
                let i = app.chart.notes.partition_point(|n| n.start < tone.start);
                let offset = app.chart.notes[i..]
                    .iter()
                    .position(|n| std::ptr::eq(n, tone))?;
                return Some(SELECT + b.project.info(b.project.id_at(i + offset)?)?.original);
            }
        }
        if (self.h - 153 - if self.h < 680 { 76 } else { 96 }..self.h - 169).contains(&y) {
            let keyboard = studio_keys(app, self.w);
            for black in [true, false] {
                for pitch in keyboard.first..=keyboard.last {
                    let k = keyboard.key(pitch);
                    let top = self.h - 153 - if self.h < 680 { 76 } else { 96 };
                    if k.black != black
                        || !(k.x..k.x + k.width).contains(&x)
                        || (black && y > top + (self.h - 169 - top) * 3 / 5)
                    {
                        continue;
                    }
                    let (i, _) = app
                        .chart
                        .notes
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| n.pitch == pitch)
                        .min_by_key(|(_, n)| n.start.abs_diff(app.frame))?;
                    return Some(SELECT + b.project.info(b.project.id_at(i)?)?.original);
                }
            }
        }
        None
    }
}
impl Canvas<'_> {
    pub(super) fn source(&mut self, app: &App) {
        let b = &app.book;
        let (w, h) = (self.layout.w, self.layout.h);
        let top = self.layout.source_top();
        let y = (64 + top) / 2;
        let id = b.id();
        let draft = b.draft.is_some();
        let title = if draft {
            format!(
                "Правка   /   {}   ·   Дорожка {}",
                pitch(b.original().pitch),
                id.track + 1
            )
        } else {
            format!("Источник ноты   /   {}", pitch(b.original().pitch))
        };
        self.label(
            (36, y, w - 390),
            &title,
            if w < 1000 { 19 } else { 23 },
            500,
            WHITE,
            0,
        );
        if draft {
            self.source_form(app)
        } else {
            self.source_detail(app)
        }
        let status = if let Some((which, _)) = &app.audition {
            format!(
                "{}    /    F{}  Стоп",
                if *which == 1 {
                    "Исходное звучание"
                } else {
                    "Правки"
                },
                app.keys.0[2]
            )
        } else if let Some(t) = b.message {
            t.into()
        } else if draft {
            if b.links().len() > 1 && !b.group {
                format!(
                    "Меняется только нота дорожки {}. Нажмите G для всего унисона.",
                    id.track + 1
                )
            } else if b.group {
                format!(
                    "Правка всех источников унисона за один шаг   ·   Нот {}",
                    b.links().len()
                )
            } else {
                "Сила и длительность меняются отдельно. Отмена сохраняет исходную ноту.".into()
            }
        } else if let Some(warning) = b.project.export_warning() {
            warning.into()
        } else {
            "← →  Выбрать ноту     ·     Копия MIDI сохраняет исходные байты".into()
        };
        self.label(
            (37, h - 84, w - 74),
            &status,
            13,
            600,
            if b.error {
                ROSE
            } else if b.message.is_some() {
                CYAN
            } else {
                MUTED
            },
            0,
        );
        if !draft {
            let info = if b.saved {
                "Сохранено"
            } else if b.dirty() {
                "Есть несохранённые правки"
            } else {
                "Исходник"
            };
            self.label(
                (37, h - 122, w - 424),
                &format!("{info}    /    Изменено нот  {}", b.project.edits().len()),
                14,
                700,
                if b.saved { CYAN } else { MUTED },
                0,
            );
        } else {
            self.label(
                (37, h - 120, w - 74),
                "↑ ↓   Параметр       ← →   Значение       Q   Привязка       X   В партии",
                14,
                600,
                MUTED,
                0,
            )
        }
        for Button(k, x, y, width, name) in self.layout.source_buttons(app) {
            let active = app
                .audition
                .as_ref()
                .is_some_and(|(which, _)| usize::from(*which) + 0x40 == k)
                || (k == 0x47 && b.group);
            let disabled =
                (k == 0x5a && !b.project.can_undo()) || (k == 0x59 && !b.project.can_redo());
            let strong = k == 13;
            let fill = if strong {
                CYAN
            } else if active {
                0x154051
            } else if disabled {
                0x10182b
            } else {
                FAINT
            };
            let ink = if strong {
                0x08182a
            } else if disabled {
                0x7182a1
            } else if active || matches!(k, 9 | 0x53) {
                CYAN
            } else {
                WHITE
            };
            let half = if y == h - 49 {
                20
            } else if width <= 34 {
                14
            } else {
                16
            };
            self.round(x, y - half, width, 2 * half, 8, fill);
            self.label(
                (x, y, width),
                name,
                if width <= 34 { 17 } else { 14 },
                700,
                ink,
                1,
            );
        }
    }
    fn source_detail(&mut self, app: &App) {
        let b = &app.book;
        let (w, h) = (self.layout.w, self.layout.h);
        let (x, top) = (self.layout.source_column(), self.layout.source_top());
        let height = h - 150 - top;
        self.round(36, top, x - 49, height, 13, SURFACE);
        let (first, end, stride) = self.layout.source_list(b);
        self.label(
            (49, top + 21, x - 144),
            &format!("{} из {}", b.cursor + 1, b.project.ids().len()),
            14,
            700,
            MUTED,
            0,
        );
        for i in first..end {
            let id = b.project.ids()[i];
            let n = &b.project.original().notes[i];
            let mid = top + 41 + stride * (i - first) as i32 + stride / 2;
            let on = i == b.cursor;
            let color = if b.project.edit(id).excluded {
                ROSE
            } else if on {
                CYAN
            } else {
                WHITE
            };
            if on {
                self.round(43, mid - stride / 2 + 2, x - 62, stride - 5, 8, 0x17384b)
            }
            self.label((55, mid, 44), &pitch(n.pitch), 15, 700, color, 0);
            self.label(
                (102, mid, x - 220),
                &format!("Тр. {}", id.track + 1),
                13,
                600,
                MUTED,
                0,
            );
            self.label((x - 116, mid, 85), &millis(n.start_us), 14, 700, color, 2);
        }
        self.round(x, top, w - x - 36, height, 13, SURFACE);
        let (n, info) = (b.original(), b.info());
        let result = &info.edited;
        let key = if info.index.is_none() {
            "—"
        } else {
            app.keyboard.label(result.pitch).unwrap_or("—")
        };
        let links = b.links();
        let title = if links.len() > 1 {
            let count = links.len();
            let noun = match (count % 100, count % 10) {
                (11..=14, _) => "нот",
                (_, 1) => "нота",
                (_, 2..=4) => "ноты",
                _ => "нот",
            };
            format!("Унисон   ·   {count} {noun}")
        } else if info.index.is_none() {
            "Исключено".into()
        } else {
            "Один источник".into()
        };
        let left = x + 21;
        let width = w - left - 56;
        self.label(
            (
                left + if links.len() > 1 { 164 } else { 0 },
                top + 28,
                width - 190,
            ),
            &title,
            15,
            700,
            WHITE,
            0,
        );
        self.round(w - 115, top + 11, 57, 34, 8, 0x174255);
        self.label((w - 115, top + 28, 57), key, 19, 700, CYAN, 1);
        let step = (height - 61) / 6;
        let y = top + 52 + step / 2;
        let metric = match (info.bar, info.beat) {
            (Some(m), Some(d)) => format!("Такт {m}    ·    Доля {d}"),
            _ => "Размер неизвестен".to_string(),
        };
        let map = &b.project.original().tempo_map;
        let bpm = |t: u32| format!("{:.1}", 60_000_000. / f64::from(t)).replace('.', ",");
        let tempo = bpm(map.us_per_quarter_at(n.start_tick));
        let result_note = if let Some(reason) = info.reason {
            reason.into()
        } else {
            format!(
                "{}   →   {}     /     Тик {}     /     Перенос {:+}{}",
                pitch(n.pitch),
                pitch(result.pitch),
                result.start_tick,
                b.edit().transpose,
                if info.overlap {
                    "   ·   Перекрытие"
                } else {
                    ""
                }
            )
        };
        let details = [
            (
                format!(
                    "Дорожка {}    ·    Канал {}    ·    Порт {}    ·    Событие {}",
                    n.track + 1,
                    n.channel + 1,
                    n.port,
                    b.id().ordinal + 1
                ),
                WHITE,
            ),
            (
                format!(
                    "{metric}    ·    Тик {}    ·    {}",
                    n.start_tick,
                    millis(n.start_us)
                ),
                MUTED,
            ),
            (
                format!(
                    "Сила {}    ·    Длина {} тик.    ·    {tempo} BPM",
                    n.velocity,
                    n.end_tick - n.start_tick
                ),
                MUTED,
            ),
            (result_note, if info.reason.is_some() { ROSE } else { CYAN }),
        ];
        for (i, (text, col)) in details.iter().enumerate() {
            self.label(
                (left, y + i as i32 * step, width),
                text,
                if height < 280 { 14 } else { 16 },
                600,
                *col,
                0,
            )
        }
        let t = y + 4 * step;
        self.bar(left, t - step / 2 + 1, width, 1, BORDER);
        let changes = map.changes();
        let len = changes.len();
        self.label(
            (left, t + 2, width),
            &format!("Карта темпа    /    PPQ {}", b.project.original().ppq),
            13,
            700,
            MUTED,
            0,
        );
        let count = len.min((width / 135).clamp(1, 6) as usize);
        let active = map
            .changes()
            .take_while(|&(tick, _)| tick <= n.start_tick)
            .count()
            .saturating_sub(1);
        let first = active.saturating_sub(1).min(len - count);
        for (i, (tick, us)) in changes.skip(first).take(count).enumerate() {
            let span = width / count as i32;
            let ox = left + i as i32 * span;
            let ink = if i + first == active { CYAN } else { PURPLE };
            self.bar(ox, t + step - 7, 3, 14, ink);
            self.label(
                (ox + 10, t + step, span - 13),
                &format!("{}    ·    {} BPM", tick, bpm(us)),
                14,
                700,
                ink,
                0,
            )
        }
    }
    fn source_form(&mut self, app: &App) {
        let b = &app.book;
        let (w, top) = (self.layout.w, self.layout.source_top());
        let span = (w - 84) / 2;
        let n = b.original();
        let e = b.edit();
        let pos = e.position(n.start_tick);
        let result = n.pitch.checked_add_signed(e.transpose).filter(|&p| p < 128);
        let (summary, col) = match (pos, result) {
            (Ok(tick), Some(p)) => {
                let key = app.keyboard.label(p).unwrap_or("—");
                let key_label = if e.excluded {
                    "Исключена".into()
                } else {
                    format!("Клавиша   {key}")
                };
                (
                    format!(
                        "{}   →   {}      /      Тик {}   →   {tick}      /      {key_label}",
                        pitch(n.pitch),
                        pitch(p),
                        n.start_tick
                    ),
                    if e.excluded { ROSE } else { CYAN },
                )
            }
            _ => ("Проверьте смещение и высоту ноты".into(), ROSE),
        };
        self.round(36, top, w - 72, 44, 10, 0x122a3c);
        self.label((53, top + 22, w - 108), &summary, 16, 700, col, 0);
        let row = (self.layout.h - 139 - top - 54) / 4;
        for (i, title) in FIELDS.iter().enumerate() {
            let y = self.layout.field_y(i);
            let x = 36 + (i as i32 % 2) * (span + 12);
            let selected = b.field == i;
            let hh = ((row - 5) / 2).clamp(16, 42);
            self.round(
                x,
                y - hh,
                span,
                hh * 2,
                9,
                if selected { 0x19394e } else { SURFACE },
            );
            if selected {
                self.round(x, y - 11, 3, 22, 2, CYAN)
            }
            self.label(
                (x + 15, y, span - 236),
                title,
                14,
                600,
                if selected { WHITE } else { MUTED },
                0,
            );
            self.label(
                (x + span - 223, y, 122),
                &b.value(i),
                15,
                700,
                if selected {
                    CYAN
                } else if i == 6 && e.excluded {
                    GOLD
                } else {
                    WHITE
                },
                2,
            );
        }
    }
}
