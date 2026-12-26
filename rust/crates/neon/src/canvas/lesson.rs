//! Contextual review replaces the roll only while the transport is idle.
//! Logical coordinates are shared by painting and pointer hit testing.
mod review_geometry;
#[path = "lesson/toolbar.rs"]
pub(super) mod toolbar;
use super::*;
use crate::training::reviews::{self, View};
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
            "К разбору  Esc"
        } else {
            "Настроить  Esc"
        }
    } else if phase == Phase::Finished {
        "Разбор"
    } else {
        "Отрезок"
    }
}
fn project(a: i32, b: i32, from: u64, to: u64, t: u64) -> i32 {
    a + ((t.clamp(from, to) - from) * (b - a) as u64 / (to - from).max(1)) as i32
}
struct Control(usize, i32, i32, i32, String);
fn control_half(id: usize) -> i32 {
    if matches!(id, 13 | 27 | reviews::REPEAT | reviews::RETURN_REVIEW) {
        21
    } else {
        17
    }
}
impl Layout {
    fn controls(&self, d: &Desk, t: &Training) -> Vec<Control> {
        let (w, h) = (self.w, self.h);
        if t.reviews.opened() {
            return self.saved_controls(t);
        }
        if t.clear_token.is_some() {
            return vec![
                Control(27, 36, h - 49, 148, "Отмена   Esc".into()),
                Control(0x702, w - 216, h - 49, 180, "Удалить историю".into()),
            ];
        }
        let review = d.page == Page::Review;
        let saved_clip = t.is_saved_clip_active();
        let mut v = vec![
            Control(
                if saved_clip {
                    reviews::RETURN_REVIEW
                } else {
                    27
                },
                36,
                h - 49,
                if saved_clip { 240 } else { 148 },
                if saved_clip {
                    "К сохранённому разбору   Esc"
                } else if !review && d.finished {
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
        if !saved_clip {
            if t.session.fixed_song() {
                v.push(Control(0x700, 194, h - 49, 202, "Результаты в CSV".into()));
            } else {
                v.push(Control(0x700, 194, h - 49, 82, "CSV".into()));
                v.push(Control(0x701, 286, h - 49, 110, "Очистить…".into()));
            }
            v.push(Control(
                0x703,
                w - 186,
                (64 + box_y(h)) / 2 - 11,
                150,
                if t.normal_controls {
                    "Сложность…"
                } else if t.session.fixed_song() {
                    "К адаптации"
                } else {
                    "На рекорд"
                }
                .into(),
            ));
            let header = (64 + box_y(h)) / 2 - 11;
            v.push(Control(
                reviews::SAVE,
                w - 542,
                header,
                160,
                "Сохранить разбор".into(),
            ));
            v.push(Control(
                reviews::SAVED,
                w - 374,
                header,
                180,
                "Сохранённые разборы".into(),
            ));
        }
        let y = box_y(h);
        if review {
            if !d.problems.is_empty() {
                v.push(Control(0x30, 211, y + 16, 96, "Всё".into()));
            }
            v.push(Control(0x25, w - 140, y + 25, 42, "←".into()));
            v.push(Control(0x27, w - 91, y + 25, 42, "→".into()));
        } else {
            v.extend([
                Control(0x25, 36, y + 21, 42, "←".into()),
                Control(0x27, 85, y + 21, 42, "→".into()),
                Control(0xbd, 139, y + 21, 42, "−".into()),
                Control(0xbb, 188, y + 21, 42, "+".into()),
                Control(0x4c, 246, y + 21, 161, d.part.label().to_string()),
                Control(
                    0x4d,
                    w - 416,
                    y + 21,
                    113,
                    if d.count {
                        "Отсчёт 3 с"
                    } else {
                        "Отсчёт —"
                    }
                    .into(),
                ),
                Control(0x22, w - 291, y + 21, 38, "−".into()),
                Control(0x21, w - 191, y + 21, 38, "+".into()),
                Control(
                    0x54,
                    w - 145,
                    y + 21,
                    109,
                    d.target.map_or("Авто выкл.".into(), |v| format!("До {v}%")),
                ),
                Control(0x20, w - 233, h - 119, 181, "Сменить руку   Space".into()),
            ]);
        }
        v
    }

    fn saved_controls(&self, t: &Training) -> Vec<Control> {
        let (w, h, top) = (self.w, self.h, box_y(self.h));
        let mut controls = vec![Control(27, 36, h - 49, 148, "Назад   Esc".into())];
        match t.reviews.view {
            View::List => {
                controls.extend([
                    Control(reviews::PREVIOUS, w - 140, top + 18, 42, "↑".into()),
                    Control(reviews::NEXT, w - 91, top + 18, 42, "↓".into()),
                    Control(reviews::OPEN, w - 216, h - 49, 180, "Открыть разбор".into()),
                ]);
                for (index, y) in self.saved_rows(t.reviews.rows.len(), t.reviews.selected) {
                    let row = &t.reviews.rows[index];
                    controls.push(Control(
                        reviews::ITEM + index,
                        36,
                        y + 21,
                        w - 72,
                        format!(
                            "{} · {}",
                            super::versions::local_date(row.created_ms),
                            row.title
                        ),
                    ));
                }
            }
            View::Detail => controls.extend([
                Control(reviews::EVENT_PREVIOUS, w - 140, top + 18, 42, "←".into()),
                Control(reviews::EVENT_NEXT, w - 91, top + 18, 42, "→".into()),
                Control(reviews::PROBLEM_PREVIOUS, w - 140, top + 62, 42, "↑".into()),
                Control(reviews::PROBLEM_NEXT, w - 91, top + 62, 42, "↓".into()),
                Control(
                    reviews::DELETE,
                    196,
                    h - 49,
                    182,
                    "Удалить подробности…".into(),
                ),
                Control(
                    reviews::REPEAT,
                    w - 454,
                    h - 49,
                    188,
                    "Повторить участок".into(),
                ),
                Control(
                    reviews::CURRENT,
                    w - 252,
                    h - 49,
                    216,
                    "К текущему упражнению".into(),
                ),
            ]),
            View::ConfirmDelete => controls.extend([
                Control(
                    reviews::CANCEL_DELETE,
                    196,
                    h - 49,
                    148,
                    "Оставить разбор".into(),
                ),
                Control(
                    reviews::CONFIRM_DELETE,
                    w - 244,
                    h - 49,
                    208,
                    "Удалить подробности".into(),
                ),
            ]),
            View::Closed | View::Exercise => {}
        }
        controls
    }

    pub fn saved_rows(&self, count: usize, selected: usize) -> Vec<(usize, i32)> {
        self.review_rows(count, selected, 46)
    }

    pub fn saved_event_rows(&self, count: usize, selected: usize) -> Vec<(usize, i32)> {
        self.review_rows(count, selected, 104)
    }

    fn review_rows(&self, count: usize, selected: usize, offset: i32) -> Vec<(usize, i32)> {
        let top = box_y(self.h) + offset;
        let visible = ((self.h - 126 - top) / 48).clamp(1, 7) as usize;
        let start = selected
            .saturating_sub(visible / 2)
            .min(count.saturating_sub(visible));
        (start..count.min(start + visible))
            .enumerate()
            .map(|(at, index)| (index, top + at as i32 * 48))
            .collect()
    }

    fn shortcut_control(&self, t: &Training, phase: Phase) -> Control {
        let saved = t.is_saved_clip_active();
        let slots = toolbar::Slots::new(self.w, saved);
        Control(
            if saved { reviews::RETURN_REVIEW } else { 0x42 },
            slots.shortcut_left,
            self.hud_tools_y(false),
            slots.shortcut_width,
            if saved {
                "К сохранённому разбору".into()
            } else {
                cue(phase, &t.desk).into()
            },
        )
    }

    pub fn accessible_lesson(&self, app: &App) -> Vec<super::accessibility::Area<usize>> {
        let Some(t) = &app.practice else {
            return Vec::new();
        };
        if let Some(d) = t.panel() {
            self.controls(d, t)
                .into_iter()
                .map(|Control(key, x, cy, width, name)| {
                    let half = control_half(key);
                    (
                        key,
                        self.accessible_rect(x, cy - half, width, half * 2),
                        name,
                    )
                })
                .collect()
        } else {
            let Control(key, x, cy, width, name) = self.shortcut_control(t, app.state);
            vec![(key, self.accessible_rect(x, cy - 17, width, 35), name)]
        }
    }

    pub fn accessible_review_text(&self, t: &Training) -> Vec<super::accessibility::Area<String>> {
        let (w, h, top) = (self.w, self.h, box_y(self.h));
        let mut rows = Vec::new();
        let mut text = |id: String, x, y, width, height, label| {
            rows.push((id, self.accessible_rect(x, y, width, height), label));
        };
        if t.reviews.view == View::List {
            text(
                "review.list-summary".into(),
                36,
                top + 2,
                w - 197,
                30,
                format!("Сохранённых попыток: {}", t.reviews.rows.len()),
            );
            if t.reviews.rows.is_empty() {
                text(
                    "review.empty".into(),
                    36,
                    top + 80,
                    w - 72,
                    36,
                    "Сохранённых разборов нет. В старой истории сохранена только сводка".into(),
                );
            }
        } else if matches!(t.reviews.view, View::Detail | View::ConfirmDelete) {
            text(
                "review.context".into(),
                36,
                (64 + top) / 2 + 5,
                w - 72,
                30,
                t.reviews.context_label(&t.review_context()).into(),
            );
            text(
                "review.summary".into(),
                36,
                top + 1,
                w - 197,
                34,
                t.reviews.summary(),
            );
            if let Some((_, detail)) = &t.reviews.detail {
                if t.reviews.view == View::Detail
                    && let Some(problem) = t.reviews.problems.get(t.reviews.selected_problem)
                {
                    let index = t.reviews.selected_problem;
                    let name = problem.bar.map_or_else(
                        || format!("{}–{}", time(problem.start), time(problem.end)),
                        |bar| format!("Такт {bar}"),
                    );
                    text(
                        format!("review.problem.{index}"),
                        36,
                        top + 42,
                        w - 222,
                        42,
                        format!(
                            "Участок {} из {} · {name} · пропуски {} · лишние {}",
                            index + 1,
                            t.reviews.problems.len(),
                            problem.results.miss,
                            problem.results.wrong
                        ),
                    );
                } else if t.reviews.view == View::Detail {
                    text(
                        "review.no-problems".into(),
                        36,
                        top + 42,
                        w - 222,
                        42,
                        "В этой попытке нет проблемных участков для повтора".into(),
                    );
                }
                for (index, y) in
                    self.saved_event_rows(detail.snapshot.events.len(), t.reviews.event)
                {
                    if t.reviews.view != View::Detail {
                        break;
                    }
                    text(
                        format!("review.event.{index}"),
                        36,
                        y,
                        w - 72,
                        42,
                        reviews::event_label_at(
                            &detail.snapshot.events[index],
                            detail.snapshot.plan.mode.origin_frame(),
                        ),
                    );
                }
            }
            if t.reviews.view == View::ConfirmDelete {
                text(
                    "review.delete-confirmation".into(),
                    36,
                    top + 72,
                    w - 72,
                    38,
                    "Удалить события только этой попытки? Сводка и фиксированные рекорды останутся"
                        .into(),
                );
            }
        }
        text(
            "review.status".into(),
            36,
            h - 113,
            w - 72,
            24,
            t.reviews.status.clone(),
        );
        rows
    }
    pub fn lesson_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let t = app.practice.as_ref()?;
        if app.state.busy() || app.placement.editing() {
            return None;
        }
        let x = (x as f32 / self.scale) as i32 - self.offset;
        let y = (y as f32 / self.scale) as i32;
        let (w, h) = (self.w, self.h);
        let top = box_y(h);
        let Some(d) = t.panel() else {
            let Control(key, left, cy, width, _) = self.shortcut_control(t, app.state);
            return ((app.state != Phase::Error || key == reviews::RETURN_REVIEW)
                && t.review_enabled(key)
                && (left..left + width).contains(&x)
                && (y - cy).abs() <= 18)
                .then_some(key);
        };
        for Control(id, l, cy, ww, _) in self.controls(d, t) {
            if (l..l + ww).contains(&x) && (cy - y).abs() <= control_half(id) {
                return ((app.state != Phase::Error || id == reviews::RETURN_REVIEW)
                    && t.review_enabled(id))
                .then_some(id);
            }
        }
        if app.state == Phase::Error || t.clear_token.is_some() || t.reviews.opened() {
            return None;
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
        if app.state.busy()
            || (app.state == Phase::Error && !t.is_saved_clip_active())
            || app.placement.editing()
        {
            return false;
        }
        let Control(key, x, _, width, name) = self.layout.shortcut_control(t, app.state);
        if app.hover == Some(key + 4) {
            self.round(x - 1, cy - 18, width + 2, 37, 12, CYAN);
        }
        self.cta(x, cy - 17, width, 35, false);
        self.action_label(
            (x, cy, width),
            &if t.desk.is_some() {
                name
            } else {
                app.keys.caption(sc::STUDIO, 0x42, &name)
            },
            CYAN,
        );
        true
    }
    pub(super) fn lesson(&mut self, app: &App, t: &Training, d: &Desk) {
        if t.reviews.opened() {
            self.saved_review(app, t);
            return;
        }
        let (w, h) = (self.layout.w, self.layout.h);
        let top = box_y(h);
        let review = d.page == Page::Review;
        let r = d.range();
        let title = if t.is_saved_clip_active() {
            format!("Повтор участка · {}", d.caption())
        } else if review {
            if t.session.fixed_song() {
                "Разбор · На рекорд".into()
            } else {
                "Разбор исполнения".into()
            }
        } else {
            d.caption()
        };
        self.label(
            (
                36,
                (64 + top) / 2 - 11,
                if t.is_saved_clip_active() {
                    w - 72
                } else {
                    w - 590
                },
            ),
            &title,
            23,
            500,
            WHITE,
            0,
        );
        if t.clear_token.is_some() {
            self.label(
                (w - 330, (64 + top) / 2 - 11, 294),
                &app.title,
                16,
                700,
                MUTED,
                2,
            );
        }
        let y = (64 + top) / 2 + 18;
        if review {
            let results = t.session.score().results;
            let metrics = [
                (
                    36,
                    180,
                    CYAN,
                    format!("{} из {} нот", results.hits(), results.expected()),
                ),
                (226, 160, ROSE, format!("Пропуски  {}", results.miss)),
                (395, 164, GOLD, format!("Лишние  {}", results.wrong)),
            ];
            for (x, width, color, text) in metrics {
                self.circle(x + 4, y, 3, color);
                self.label((x + 16, y, width - 16), &text, 14, 600, WHITE, 0);
            }
            let accuracy = results.accuracy();
            let label = accuracy.map_or_else(
                || "Точность  —".into(),
                |a| format!("Точность  {:.0}%", 100. * a),
            );
            self.label((w - 163, y, 127), &label, 15, 700, CYAN, 2);
            if let Some(a) = accuracy {
                let x = (w - 327).max(583);
                let len = w - 173 - x;
                self.round(x, y - 2, len, 4, 2, BORDER);
                self.round(
                    x,
                    y - 2,
                    (f64::from(len) * a.clamp(0., 1.)).round() as i32,
                    4,
                    2,
                    CYAN,
                );
            }
            self.review(t, d, top)
        } else {
            let notes = d.indices(&t.original);
            let mine = notes.clone().filter(|&i| d.human(&t.session, i)).count();
            self.label(
                (36, y, 210),
                &format!("{}  –  {}", time(r.start), time(r.end)),
                14,
                600,
                MUTED,
                0,
            );
            for (x, color, text) in [
                (254, CYAN, format!("Ваша партия  {mine}")),
                (
                    461,
                    PURPLE,
                    format!("Сопровождение  {}", notes.len() - mine),
                ),
            ] {
                self.round(x, y - 3, 12, 6, 3, color);
                self.label((x + 21, y, 213), &text, 14, 700, color, 0);
            }
            self.drill(t, d, top)
        }
        self.bar(36, h - 89, w - 72, 1, BORDER);
        let text = if let Some(err) = d.error {
            err
        } else if !t.reviews.status.is_empty() {
            &t.reviews.status
        } else if let Some(status) = t.history_status {
            status
        } else if review {
            "↑ ↓  Участок       ← →  Нота"
        } else if d.target.is_some() {
            "2× ≥90% без ошибок атак"
        } else {
            "Один повтор · Темп задан"
        };
        let confirm = t.clear_token.is_some();
        let area = if confirm {
            (194, h - 49, w - 420)
        } else {
            (404, h - 49, w - 656)
        };
        self.label(
            area,
            text,
            if d.error.is_some() { 12 } else { 13 },
            600,
            if d.error.is_some() || confirm {
                ROSE
            } else {
                MUTED
            },
            1,
        );
        for Control(k, x, cy, width, line) in self.layout.controls(d, t) {
            let enabled = t.review_enabled(k);
            let hovered = app.hover == Some(k + 4) || t.history_focus == Some(k);
            let active = (k == 0x30 && d.selected == d.problems.len())
                || (k == 0x54 && d.target.is_some())
                || (k == 0x4d && d.count)
                || (k == 0x4c && d.part != Part::Original);
            let hh = control_half(k);
            if active || hovered {
                self.round(
                    x - 1,
                    cy - hh - 1,
                    width + 2,
                    2 * hh + 2,
                    12,
                    if hovered {
                        CYAN
                    } else {
                        mix(SURFACE, CYAN, 1, 2)
                    },
                );
            }
            self.cta(x, cy - hh, width, 2 * hh, k == 13);
            self.action_label(
                (x, cy, width),
                &app.keys
                    .caption(if review { sc::REVIEW } else { sc::LESSON }, k, &line),
                if !enabled {
                    MUTED
                } else if k == 13 {
                    BG
                } else if active || hovered {
                    CYAN
                } else {
                    WHITE
                },
            );
        }
    }

    fn saved_review(&mut self, app: &App, t: &Training) {
        let (w, h, top) = (self.layout.w, self.layout.h, box_y(self.layout.h));
        self.label(
            (36, (64 + top) / 2 - 11, w - 72),
            &if t.reviews.view == View::List {
                "Сохранённые разборы".into()
            } else if let Some((_, detail)) = &t.reviews.detail {
                format!(
                    "{} · {}",
                    detail.title,
                    super::versions::local_date(detail.created_ms)
                )
            } else {
                "Сохранённая попытка".into()
            },
            23,
            500,
            WHITE,
            0,
        );
        if t.reviews.view == View::List {
            self.label(
                (36, (64 + top) / 2 + 18, w - 72),
                "Музыкальные события выбранных попыток. Рекорды и сводки хранятся отдельно",
                14,
                600,
                MUTED,
                0,
            );
        }
        for (id, bounds, text) in self.layout.accessible_review_text(t) {
            // These rectangles are produced once from the same logical rows
            // used by UI Automation. Undo both client DPI and workspace offset
            // before Canvas adds them for painting.
            let [x, y, width, height] = review_geometry::logical(
                [bounds.x, bounds.y, bounds.width, bounds.height],
                self.layout.scale,
                self.layout.offset,
            );
            if id.starts_with("review.event.") {
                let selected = id == format!("review.event.{}", t.reviews.event);
                self.panel(x, y, width, height, if selected { CYAN } else { BORDER });
                self.label(
                    (x + 12, y + height / 2, width - 24),
                    &text,
                    14,
                    600,
                    if selected { WHITE } else { MUTED },
                    0,
                );
            } else {
                self.label(
                    (x, y + height / 2, width),
                    &text,
                    13,
                    600,
                    if id == "review.delete-confirmation" {
                        ROSE
                    } else if id.starts_with("review.problem.") {
                        WHITE
                    } else {
                        MUTED
                    },
                    0,
                );
            }
        }
        for Control(key, x, cy, width, name) in self.layout.saved_controls(t) {
            let enabled = t.review_enabled(key);
            let selected = key >= reviews::ITEM && key - reviews::ITEM == t.reviews.selected;
            let hovered = app.hover == Some(key + 4) || t.history_focus == Some(key);
            let half = control_half(key);
            if selected || hovered {
                self.round(x - 1, cy - half - 1, width + 2, 2 * half + 2, 10, CYAN);
            }
            let primary = key == reviews::REPEAT && enabled;
            self.cta(x, cy - half, width, 2 * half, primary);
            let label = if key >= reviews::ITEM {
                let row = &t.reviews.rows[key - reviews::ITEM];
                format!(
                    "{} · {} · {} событий",
                    name,
                    reviews::outcome(row.outcome),
                    row.event_count
                )
            } else {
                name
            };
            self.action_label(
                (x + 8, cy, width - 16),
                &label,
                if !enabled {
                    MUTED
                } else if primary {
                    BG
                } else if selected {
                    CYAN
                } else {
                    WHITE
                },
            );
        }
        self.bar(36, h - 89, w - 72, 1, BORDER);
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
            self.panel(36, y, 271, row - 6, if sel { CYAN } else { PURPLE });
            if sel {
                self.beam(38, y + 14, 2, row - 34, col);
            }
            let title = p.bar.map_or_else(
                || format!("{} – {}", time(p.start), time(p.end)),
                |n| format!("Такт {n}"),
            );
            self.label((53, y + row / 2 - 13, 161), &title, 16, 700, col, 0);
            let s = p.results;
            let errors = u64::from(s.miss) + u64::from(s.wrong);
            let total = s.expected() + u64::from(s.wrong);
            let reason = if errors > 0 {
                format!("Пропуски {}  ·  Лишние {}", s.miss, s.wrong)
            } else {
                format!("Неточно  {} из {}", s.good + s.great, total)
            };
            self.label((53, y + row / 2 + 8, 240), &reason, 13, 600, MUTED, 0);
            let category = if errors == 0 {
                PURPLE
            } else if s.miss > 0 {
                ROSE
            } else {
                GOLD
            };
            self.round(
                220,
                y + row / 2 - 24,
                72,
                22,
                8,
                mix(SURFACE, category, 1, 8),
            );
            self.label(
                (220, y + row / 2 - 13, 72),
                &if errors > 0 {
                    format!("{errors} / {total}")
                } else {
                    "Ритм".into()
                },
                14,
                700,
                category,
                1,
            );
        }
        let a = 326;
        let mid = (top + h - 120) / 2;
        let r = d.interval(&t.session);
        let events = d.events(&t.session);
        self.panel(a, top, w - a - 36, h - 103 - top, CYAN);
        self.label(
            (a + 20, top + 25, w - a - 185),
            &format!(
                "{}  –  {}     ·     {}%",
                time(r.start),
                time(r.end),
                t.session.speed()
            ),
            15,
            700,
            WHITE,
            0,
        );
        self.round(a + 14, top + 52, w - a - 64, h - 225 - top, 8, BG);
        let amplitude = (h - 225 - top) / 2 - 14;
        let ordinate =
            |ms: f64| mid + (ms.clamp(-130., 130.) * f64::from(amplitude) / 130.).round() as i32;
        let band = ordinate(-40.);
        self.bar(
            406,
            band,
            w - 461,
            ordinate(40.) - band,
            mix(BG, CYAN, 1, 13),
        );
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
                if ms == 0 {
                    mix(BORDER, CYAN, 1, 3)
                } else {
                    BORDER
                },
            );
        }
        for i in 1..4 {
            let x = 414 + (w - 481) * i / 4;
            self.bar(x, top + 58, 1, h - top - 237, mix(BORDER, BG, 1, 3));
        }
        let step = events.len().div_ceil((w - 410) as usize).max(1);
        for e in events.iter().step_by(step).chain(events.get(d.cursor)) {
            let x = project(414, w - 67, r.start, r.end, pos(e));
            let (col, _) = field(e);
            let y = ordinate(e.error_ms.unwrap_or(0.));
            if events.get(d.cursor) == Some(e) {
                self.bar(x, top + 59, 1, h - top - 239, mix(col, BG, 1, 2));
                self.circle(x, y, 14, mix(BG, col, 1, 4));
                self.circle(x, y, 10, col);
                self.circle(x, y, 8, BG);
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
        self.panel(36, top + 56, w - 72, h - top - 156, PURPLE);
        self.round(47, top + 65, w - 94, h - top - 216, 7, BG);
        for n in (36..=84).step_by(12) {
            let y = pitch_y(n, top, h);
            self.bar(95, y, w - 157, 1, BORDER);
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
            self.bar(x, top + 95, 1, h - 255 - top, mix(BORDER, BG, 1, 3));
            self.label((x - 35, top + 81, 70), &time(frame), 12, 600, MUTED, 1);
        }
        for edge in d.grid[d.first + 1..d.first + d.span]
            .iter()
            .step_by(d.span.div_ceil(w as usize))
        {
            self.bar(
                xp(*edge),
                top + 95,
                1,
                h - 255 - top,
                mix(BORDER, PURPLE, 1, 3),
            );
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
            let accent = if own { CYAN } else { PURPLE };
            if i == selected {
                self.round(x - 6, y - 11, width + 12, 22, 9, mix(BG, accent, 1, 4));
                self.round(x - 3, y - 8, width + 6, 16, 6, WHITE);
                self.round(x - 2, y - 7, width + 4, 14, 5, BG);
            }
            self.round(x, y - 5, width, 10, 4, accent);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_separate(layout: &Layout, controls: &[Control]) {
        for (index, Control(key, x, cy, width, _)) in controls.iter().enumerate() {
            let half = control_half(*key);
            assert!(
                *x >= 0 && *x + *width <= layout.w,
                "control {key} outside width"
            );
            assert!(
                *cy - half >= 0 && *cy + half <= layout.h,
                "control {key} outside height"
            );
            for Control(other, ox, oy, ow, _) in &controls[index + 1..] {
                let other_half = control_half(*other);
                assert!(
                    x + width <= *ox
                        || ox + ow <= *x
                        || cy + half <= oy - other_half
                        || oy + other_half <= cy - half,
                    "controls {key} and {other} overlap"
                );
            }
        }
    }

    #[test]
    fn saved_problem_actions_fit_the_shared_layout_and_keep_events_readable() {
        let (training, _) = crate::training::saved_clip_fixture();
        for (width, height, dpi) in [(864, 515, 96), (1280, 720, 96), (880, 554, 192)] {
            let layout = Layout::new(width, height, dpi);
            let controls = layout.saved_controls(&training);
            assert_separate(&layout, &controls);
            for key in [
                reviews::REPEAT,
                reviews::PROBLEM_PREVIOUS,
                reviews::PROBLEM_NEXT,
            ] {
                assert_eq!(controls.iter().filter(|c| c.0 == key).count(), 1);
            }
            let text = layout.accessible_review_text(&training);
            let (_, problem, label) = text
                .iter()
                .find(|(id, _, _)| id == "review.problem.0")
                .unwrap();
            assert!(label.contains("Участок 1 из 1"));
            for (_, event, _) in text
                .iter()
                .filter(|(id, _, _)| id.starts_with("review.event."))
            {
                assert!(problem.y + problem.height <= event.y);
            }
            for Control(key, x, cy, width, _) in &controls {
                if matches!(*key, reviews::PROBLEM_PREVIOUS | reviews::PROBLEM_NEXT) {
                    let bounds = layout.accessible_rect(*x, cy - 17, *width, 34);
                    assert!(problem.x + problem.width <= bounds.x);
                }
            }
        }
    }

    #[test]
    fn saved_event_panel_pixels_follow_accessible_bounds_with_workspace_rail_and_dpi() {
        let (training, _) = crate::training::saved_clip_fixture();
        for dpi in [96, 120, 144, 192] {
            let (width, height) = (1280 * dpi as i32 / 96, 720 * dpi as i32 / 96);
            let mut layout = Layout::new(width, height, dpi);
            layout.workspace = true;
            layout.offset = 184;
            layout.w -= layout.offset;
            let (_, bounds, _) = layout
                .accessible_review_text(&training)
                .into_iter()
                .find(|(id, _, _)| id.starts_with("review.event."))
                .expect("saved event from the actual review fixture");
            let [x, y, w, h] = review_geometry::logical(
                [bounds.x, bounds.y, bounds.width, bounds.height],
                layout.scale,
                layout.offset,
            );
            let mut surface = Surface::new((width, height)).expect("native saved review test DIB");
            surface.bitmap.pixels_mut().fill(0);
            let mut canvas = Canvas {
                dc: surface.bitmap.context(),
                layout: &layout,
                bitmap: &mut surface.bitmap,
                letters: &mut surface.letters,
                palette: Palette::Neon,
            };
            canvas.panel(x, y, w, h, CYAN);
            let middle = (bounds.y + bounds.height / 2.) as usize;
            let left = bounds.x as usize;
            let right = (bounds.x + bounds.width) as usize;
            let pixels = surface.bitmap.pixels_mut();
            assert_ne!(pixels[middle * width as usize + left + 8], 0, "dpi={dpi}");
            assert_ne!(pixels[middle * width as usize + right - 8], 0, "dpi={dpi}");
            assert_eq!(pixels[middle * width as usize + left - 2], 0, "dpi={dpi}");
            assert_eq!(pixels[middle * width as usize + right + 2], 0, "dpi={dpi}");
            assert_eq!(layout.xpx(x), bounds.x as i32, "dpi={dpi}");
            assert!(
                right + 2 < width as usize,
                "event must retain its right client margin"
            );
        }
    }

    #[test]
    fn saved_clip_setup_exposes_separate_start_and_return_and_hides_history_mutations() {
        let (mut training, project) = crate::training::saved_clip_fixture();
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let mut chart = crate::model::Chart::new(&training.song);
        let (visit, _) = training
            .commit_saved_clip(prepared, &project, &mut chart)
            .unwrap();
        let layout = Layout::new(864, 515, 96);
        let controls = layout.controls(training.panel().unwrap(), &training);
        assert_separate(&layout, &controls);
        assert!(training.panel().unwrap().page == Page::Setup);
        assert!(!training.active);
        assert_eq!(controls.iter().filter(|c| c.0 == 13).count(), 1);
        assert_eq!(
            controls
                .iter()
                .filter(|c| c.0 == reviews::RETURN_REVIEW)
                .count(),
            1
        );
        assert!(!controls.iter().any(|c| matches!(c.0,
            reviews::SAVE..=reviews::PROBLEM_NEXT | 0x700..=0x703 | 27 | 0x42
        )));
        // The playing screen and the error screen retain the same explicit
        // Return target, instead of falling back to the live lesson command.
        training.desk.as_mut().unwrap().page = Page::Playing;
        for phase in [Phase::Stopped, Phase::Finished, Phase::Error] {
            let Control(key, x, _, width, name) = layout.shortcut_control(&training, phase);
            assert_eq!(key, reviews::RETURN_REVIEW);
            assert_eq!(name, "К сохранённому разбору");
            assert!(x >= 0 && x + width <= layout.w);
        }
        training.exit_saved_clip(visit, &project).unwrap();
        let returned = layout.saved_controls(&training);
        assert!(returned.iter().any(|c| c.0 == reviews::REPEAT));
        assert!(!returned.iter().any(|c| c.0 == reviews::RETURN_REVIEW));
    }

    #[test]
    fn ordinary_and_saved_exercise_headers_keep_hud_and_return_separate_in_each_phase() {
        let (mut training, project) = crate::training::saved_clip_fixture();
        for saved in [false, true] {
            if saved {
                let prepared = training.prepare_saved_clip(&project, false).unwrap();
                let mut chart = crate::model::Chart::new(&training.song);
                training
                    .commit_saved_clip(prepared, &project, &mut chart)
                    .unwrap();
            }
            for (width, height, dpi) in [
                (850, 500, 96),
                (880, 520, 96),
                (1280, 720, 96),
                (1280, 720, 144),
                (1920, 1080, 192),
            ] {
                let layout = Layout::new(width, height, dpi);
                for phase in [Phase::Ready, Phase::Playing, Phase::Finished] {
                    let shortcut = layout.shortcut_control(&training, phase);
                    let center = shortcut.2;
                    assert_eq!(
                        shortcut.0,
                        if saved { reviews::RETURN_REVIEW } else { 0x42 }
                    );
                    let mut controls = vec![shortcut];
                    controls.extend(
                        layout
                            .playback_tools(Some(&training), phase, false)
                            .into_iter()
                            .map(|(key, x, width, name)| {
                                Control(key, x, center, width, name.into())
                            }),
                    );
                    assert_eq!(controls.len(), if phase.busy() { 2 } else { 3 });
                    assert!(controls.iter().any(|control| control.0 == 0x48));
                    assert_separate(&layout, &controls);
                }
            }
        }
    }
}
