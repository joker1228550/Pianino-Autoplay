//! Contextual review replaces the roll only while the transport is idle.
//! Logical coordinates are shared by painting and pointer hit testing.
use super::*;
use crate::{
    desk::{Desk, Page, Part, pitch, time},
    training::Training,
};
use pianino_preview::practice::{Grade, ReviewEvent};

const ROSE: u32 = 0xff879c;
const GOLD: u32 = 0xffc47a;
fn field(e: &ReviewEvent) -> (u32, &'static str) {
    match e.grade {
        Grade::Miss => (ROSE, "Пропуск"),
        Grade::Wrong => (GOLD, "Лишняя"),
        Grade::Perfect => (CYAN, "Точно"),
        _ if e.error_ms.unwrap_or(0.) < 0. => (0x81b7ff, "Раньше"),
        _ => (PURPLE, "Позже"),
    }
}
fn pos(e: &ReviewEvent) -> u64 {
    e.expected_frame.or(e.actual_frame).unwrap_or(0)
}
fn box_y(h: i32) -> i32 {
    if h < 568 { 138 } else { 159 }
}
fn lane(h: i32) -> i32 {
    ((h - 116 - box_y(h) - 44) / 3).clamp(55, 91)
}
fn cue(phase: Phase, d: &Option<Desk>) -> &'static str {
    if let Some(d) = d {
        if d.finished {
            "К разбору   ·   Esc"
        } else {
            "Настроить   ·   Esc"
        }
    } else if phase == Phase::Finished {
        "Разбор   ·   B"
    } else {
        "Отрезок   ·   B"
    }
}
fn project(a: i32, b: i32, from: u64, to: u64, t: u64) -> i32 {
    a + ((t.clamp(from, to) - from) * (b - a) as u64 / (to - from).max(1)) as i32
}
struct Control(usize, i32, i32, i32, String);
impl Layout {
    fn controls(&self, d: &Desk) -> Vec<Control> {
        let (w, h) = (self.w, self.h);
        let review = d.page == Page::Review;
        let mut v = vec![
            Control(
                27,
                36,
                h - 49,
                148,
                if !review && d.finished {
                    "К разбору   Esc"
                } else {
                    "Назад   Esc"
                }
                .into(),
            ),
            Control(
                13,
                w - 244,
                h - 49,
                208,
                if review {
                    "К упражнению   Enter"
                } else {
                    "Сыграть   Enter"
                }
                .into(),
            ),
        ];
        let y = box_y(h);
        if review {
            if !d.problems.is_empty() {
                v.push(Control(0x30, 211, y + 16, 96, "Всё   0".into()));
            }
            v.push(Control(0x25, w - 140, y + 25, 42, "←".into()));
            v.push(Control(0x27, w - 91, y + 25, 42, "→".into()));
        } else {
            v.extend([
                Control(0x25, 36, y + 21, 42, "←".into()),
                Control(0x27, 85, y + 21, 42, "→".into()),
                Control(0xbd, 139, y + 21, 42, "−".into()),
                Control(0xbb, 188, y + 21, 42, "+".into()),
                Control(0x4c, 246, y + 21, 161, format!("{}   L", d.part.label())),
                Control(
                    0x4d,
                    w - 416,
                    y + 21,
                    113,
                    if d.count {
                        "Отсчёт 3 с   M"
                    } else {
                        "Отсчёт —   M"
                    }
                    .into(),
                ),
                Control(0x22, w - 291, y + 21, 38, "−".into()),
                Control(0x21, w - 191, y + 21, 38, "+".into()),
                Control(
                    0x54,
                    w - 142,
                    y + 21,
                    106,
                    d.target
                        .map_or("Авто выкл. T".into(), |v| format!("До {v}%  T")),
                ),
                Control(0x20, w - 233, h - 119, 181, "Сменить руку   Space".into()),
            ]);
        }
        v
    }
    pub fn lesson_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let t = app.practice.as_ref()?;
        if app.state.busy() || app.video || app.placement.editing() || app.state == Phase::Error {
            return None;
        }
        let x = (x as f32 / self.scale) as i32;
        let y = (y as f32 / self.scale) as i32;
        let (w, h) = (self.w, self.h);
        let top = box_y(h);
        let Some(d) = t.panel() else {
            return ((w - 230..w - 36).contains(&x)
                && (y - if h < 680 { 106 } else { 117 }).abs() <= 18)
                .then_some(0x42);
        };
        for Control(id, l, cy, ww, _) in self.controls(d) {
            if (l..l + ww).contains(&x) && (cy - y).abs() <= 18 {
                return Some(id);
            }
        }
        if d.page == Page::Review {
            if (36..304).contains(&x) && y >= top + 41 {
                let n = ((y - top - 41) / lane(h)) as usize;
                return (n < d.problems.len()).then_some(0x31 + n);
            }
            if (335..w - 43).contains(&x) && (top + 49..h - 161).contains(&y) {
                let r = d.interval(&t.session);
                return d
                    .events(&t.session)
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, e)| (project(414, w - 67, r.start, r.end, pos(e)) - x).abs())
                    .map(|(i, _)| i + 0x1000);
            }
        } else if (52..w - 50).contains(&x) && (top + 59..h - 151).contains(&y) {
            let r = d.range();
            return d
                .indices(&t.original)
                .enumerate()
                .min_by_key(|&(_, i)| {
                    let (a, b) = t.original[i];
                    let start = project(104, w - 82, r.start, r.end, a);
                    let end = project(104, w - 82, r.start, r.end, b);
                    (x.clamp(start, end) - x).abs() + (note_y(t, i, top, h) - y).abs()
                })
                .map(|(i, _)| i + 0x1000);
        }
        None
    }
}

fn pitch_y(pitch: u8, top: i32, h: i32) -> i32 {
    let p = i32::from(pitch).clamp(36, 88);
    h - 167 - (p - 36) * (h - 167 - top - 105) / 52
}
fn note_y(t: &Training, i: usize, top: i32, h: i32) -> i32 {
    pitch_y(t.song.notes[i].pitch, top, h)
}
impl Canvas<'_> {
    pub(super) fn shortcut(&mut self, app: &App, cy: i32) -> bool {
        let Some(t) = &app.practice else { return false };
        if app.state.busy() || app.state == Phase::Error || app.placement.editing() {
            return false;
        }
        let w = self.layout.w;
        self.round(
            w - 230,
            cy - 17,
            194,
            35,
            10,
            if app.hover == Some(0x46) {
                0x275266
            } else {
                0x183448
            },
        );
        self.label(
            (w - 230, cy, 194),
            cue(app.state, &t.desk),
            15,
            700,
            CYAN,
            1,
        );
        true
    }
    pub(super) fn lesson(&mut self, app: &App, t: &Training, d: &Desk) {
        let (w, h) = (self.layout.w, self.layout.h);
        let top = box_y(h);
        let review = d.page == Page::Review;
        let r = d.range();
        let title = if review {
            "Разбор исполнения".into()
        } else {
            d.caption()
        };
        self.label(
            (36, (64 + top) / 2 - 11, w - 370),
            &title,
            23,
            500,
            WHITE,
            0,
        );
        self.label(
            (w - 330, (64 + top) / 2 - 11, 294),
            &app.title,
            16,
            700,
            MUTED,
            2,
        );
        let results = t.session.score().results;
        let sub = if review {
            format!(
                "{} из {} нот    /    Пропуски  {}    /    Лишние  {}    /    Точность  {:.0}%",
                results.hits(),
                results.expected(),
                results.miss,
                results.wrong,
                100. * results.accuracy().unwrap_or(0.)
            )
        } else {
            let notes = d.indices(&t.original);
            let mine = notes.clone().filter(|&i| d.human(&t.session, i)).count();
            format!(
                "{}  –  {}    /    Ваша партия  {}    /    Сопровождение  {}",
                time(r.start),
                time(r.end),
                mine,
                notes.len() - mine
            )
        };
        self.label((37, (64 + top) / 2 + 18, w - 77), &sub, 14, 600, MUTED, 0);
        if review {
            self.review(t, d, top)
        } else {
            self.drill(t, d, top)
        }
        self.bar(36, h - 89, w - 72, 1, BORDER);
        let text = if let Some(err) = d.error {
            err
        } else if review {
            "↑ ↓  Участок       ← →  Нота"
        } else if d.target.is_some() {
            "Дважды ≥90% без пропусков и лишних нот"
        } else {
            "Один повтор    ·    Темп и ноты закреплены"
        };
        self.label(
            (193, h - 49, w - 446),
            text,
            if d.error.is_some() { 12 } else { 14 },
            600,
            if d.error.is_some() { ROSE } else { MUTED },
            1,
        );
        for Control(k, x, cy, width, line) in self.layout.controls(d) {
            let hovered = app.hover == Some(k + 4);
            let (bg, fg) = if k == 13 {
                (if hovered { 0x90fbfa } else { CYAN }, BG)
            } else if hovered {
                (0x29455e, WHITE)
            } else if (k == 0x30 && d.selected == d.problems.len())
                || (k == 0x54 && d.target.is_some())
                || (k == 0x4d && d.count)
                || (k == 0x4c && d.part != Part::Original)
            {
                (0x183448, CYAN)
            } else {
                (0x1b2a43, WHITE)
            };
            let hh = if k == 13 || k == 27 { 21 } else { 17 };
            self.round(x, cy - hh, width, hh * 2, 9, bg);
            self.label(
                (x + 2, cy, width - 4),
                &line,
                if width < 50 { 18 } else { 14 },
                700,
                fg,
                1,
            );
        }
    }
    fn review(&mut self, t: &Training, d: &Desk, top: i32) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label((37, top + 17, 170), "Места для повтора", 16, 700, WHITE, 0);
        let row = lane(h);
        if d.problems.is_empty() {
            self.label(
                (37, top + 68, 258),
                "Все ноты сыграны точно",
                15,
                700,
                CYAN,
                0,
            );
        }
        for (idx, p) in d.problems.iter().enumerate() {
            let sel = d.selected == idx;
            let y = top + 41 + row * idx as i32;
            let col = if sel { CYAN } else { WHITE };
            self.round(
                36,
                y,
                271,
                row - 5,
                10,
                if sel { 0x16374b } else { SURFACE },
            );
            if sel {
                self.round(36, y + 8, 3, row - 21, 1, col);
            }
            let title = p.bar.map_or_else(
                || format!("{} – {}", time(p.start), time(p.end)),
                |n| format!("Такт {n}"),
            );
            self.label((49, y + row / 2 - 13, 161), &title, 15, 700, col, 0);
            let s = p.results;
            let errors = u64::from(s.miss) + u64::from(s.wrong);
            let total = s.expected() + u64::from(s.wrong);
            let reason = if errors > 0 {
                format!("Пропуски {}  ·  Лишние {}", s.miss, s.wrong)
            } else {
                format!("Неточно  {} из {}", s.good + s.great, total)
            };
            self.label((49, y + row / 2 + 8, 240), &reason, 13, 600, MUTED, 0);
            self.label(
                (216, y + row / 2 - 13, 74),
                &if errors > 0 {
                    format!("{errors} / {total}")
                } else {
                    "Ритм".into()
                },
                14,
                700,
                col,
                2,
            );
        }
        let a = 326;
        let mid = (top + h - 120) / 2;
        let r = d.interval(&t.session);
        let events = d.events(&t.session);
        self.round(a, top, w - a - 36, h - 103 - top, 14, SURFACE);
        self.label(
            (a + 20, top + 25, w - a - 185),
            &format!(
                "{}  –  {}     /     {}%",
                time(r.start),
                time(r.end),
                t.session.speed()
            ),
            15,
            700,
            WHITE,
            0,
        );
        self.round(a + 14, top + 52, w - a - 64, h - 225 - top, 8, 0x0a1325);
        let amplitude = (h - 225 - top) / 2 - 14;
        let ordinate =
            |ms: f64| mid + (ms.clamp(-130., 130.) * f64::from(amplitude) / 130.).round() as i32;
        let band = ordinate(-40.);
        self.bar(406, band, w - 461, ordinate(40.) - band, 0x0f2133);
        for ms in [-85, 0, 85] {
            let y = ordinate(f64::from(ms));
            self.label(
                (344, y, 55),
                &if ms == 0 {
                    "0 мс".into()
                } else {
                    format!("{ms:+} мс")
                },
                12,
                600,
                MUTED,
                2,
            );
            self.bar(
                406,
                y,
                w - 462,
                1,
                if ms == 0 { 0x466280 } else { 0x283956 },
            );
        }
        for i in 1..4 {
            let x = 414 + (w - 481) * i / 4;
            self.bar(x, top + 58, 1, h - top - 237, 0x21334c);
        }
        let step = events.len().div_ceil((w - 410) as usize).max(1);
        for e in events.iter().step_by(step).chain(events.get(d.cursor)) {
            let x = project(414, w - 67, r.start, r.end, pos(e));
            let (col, _) = field(e);
            let y = ordinate(e.error_ms.unwrap_or(0.));
            if events.get(d.cursor) == Some(e) {
                self.bar(x, top + 59, 1, h - top - 239, 0x587387);
                self.circle(x, y, 10, WHITE);
                self.circle(x, y, 8, 0x0a1325);
            }
            if y != mid {
                self.bar(x - 1, y.min(mid), 2, (y - mid).abs(), col);
            }
            match e.grade {
                Grade::Miss => self.round(x - 5, y - 5, 11, 11, 2, col),
                Grade::Wrong => {
                    self.bar(x - 6, y - 1, 13, 3, col);
                    self.bar(x - 1, y - 6, 3, 13, col);
                }
                _ => self.circle(x, y, 5, col),
            }
            if events.len() <= 4
                && (w > 990 || events.len() <= 2)
                && events.iter().all(|v| {
                    v.id == e.id || project(414, w - 67, r.start, r.end, pos(v)).abs_diff(x) > 88
                })
            {
                let txt = if let Some(ms) = e.error_ms {
                    format!("{ms:+.0} мс")
                } else {
                    field(e).1.into()
                };
                let cy = if y < top + 86 || (y >= mid && y < h - 205) {
                    y + 23
                } else {
                    y - 23
                };
                self.label(
                    ((x - 42).clamp(404, w - 140), cy, 84),
                    &txt,
                    13,
                    700,
                    col,
                    1,
                );
            }
        }
        if let Some(e) = events.get(d.cursor) {
            let (col, txt) = field(e);
            let fmt = |p: Option<u8>| p.map_or("—".into(), pitch);
            let detail = if let Some(ms) = e.error_ms {
                format!("{txt}    {ms:+.0} мс")
            } else {
                txt.into()
            };
            self.label((a + 21, h - 152, 193), &detail, 16, 700, col, 0);
            self.label(
                (a + 217, h - 152, w - a - 273),
                &format!("{} из {}", d.cursor + 1, events.len()),
                14,
                600,
                MUTED,
                2,
            );
            let data = format!(
                "{}    /    Ожидалось  {}     ·     Сыграно  {}",
                time(pos(e)),
                fmt(e.expected_pitch),
                fmt(e.actual_pitch)
            );
            self.label((a + 21, h - 124, w - a - 70), &data, 14, 600, WHITE, 0);
        } else {
            self.label(
                (a + 20, h - 136, w - a - 64),
                "Для этой попытки нет подробных данных",
                14,
                600,
                MUTED,
                0,
            );
        }
    }
    fn drill(&mut self, t: &Training, d: &Desk, top: i32) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label(
            (w - 253, top + 21, 62),
            &format!("{}%", d.speed),
            14,
            700,
            CYAN,
            1,
        );
        let r = d.range();
        let notes = d.indices(&t.original);
        let selected = notes.start + d.cursor;
        let xp = |v| project(104, w - 82, r.start, r.end, v);
        self.round(36, top + 56, w - 72, h - top - 156, 13, SURFACE);
        self.round(47, top + 65, w - 94, h - top - 216, 7, 0x0a1325);
        for n in (36..=84).step_by(12) {
            let y = pitch_y(n, top, h);
            self.bar(95, y, w - 157, 1, 0x233550);
            self.label((55, y, 31), &pitch(n), 12, 600, MUTED, 2);
        }
        let cols = if w >= 1160 && r.end - r.start >= 4 * u64::from(RATE) {
            8
        } else {
            4
        };
        for i in 0..=cols {
            let frame = r.start + (r.end - r.start) * i / cols;
            let x = xp(frame);
            self.bar(x, top + 95, 1, h - 255 - top, 0x1c2f4a);
            self.label((x - 35, top + 81, 70), &time(frame), 12, 600, MUTED, 1);
        }
        for edge in d.grid[d.first + 1..d.first + d.span]
            .iter()
            .step_by(d.span.div_ceil(w as usize))
        {
            self.bar(xp(*edge), top + 95, 1, h - 255 - top, 0x46617f);
        }
        let step = notes.len().div_ceil(w as usize * 2).max(1);
        for i in notes
            .clone()
            .step_by(step)
            .chain(notes.contains(&selected).then_some(selected))
        {
            let (start, end) = t.original[i];
            let x = xp(start);
            let y = note_y(t, i, top, h);
            let width = (xp(end) - x - 2).max(5);
            let own = d.human(&t.session, i);
            if i == selected {
                self.round(x - 3, y - 8, width + 6, 16, 6, WHITE);
            }
            self.round(x, y - 5, width, 10, 4, if own { CYAN } else { PURPLE });
            if own {
                self.bar(x, y - 4, 2, 8, WHITE);
            }
        }
        if notes.contains(&selected) {
            let hand = if d.right[selected] {
                "правая"
            } else {
                "левая"
            };
            let text = format!(
                "↑ ↓   {} из {}    /    {}    ·    {}    /    {} рука",
                d.cursor + 1,
                notes.len(),
                pitch(t.song.notes[selected].pitch),
                time(t.original[selected].0),
                hand
            );
            self.label((55, h - 119, w - 300), &text, 14, 600, WHITE, 0);
        } else {
            self.label(
                (55, h - 119, w - 300),
                "Здесь нет новых нот",
                14,
                600,
                MUTED,
                0,
            );
        }
    }
}
