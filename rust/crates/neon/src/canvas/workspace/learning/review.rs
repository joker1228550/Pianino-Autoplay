//! A single measured review layout serves paint, pointer and UIA bounds.
use super::*;
use crate::desk::review::{self as model, Navigation as N};
use crate::win::workspace::learning::review as view;
use pianino_preview::practice::Grade;

pub(super) fn profile_label(app: &App) -> String {
    let Some(t) = app.practice.as_ref() else {
        return "Нет завершённой попытки".into();
    };
    let profile = t.session.measured_skill().map_or_else(
        || "базовый профиль".into(),
        |skill| {
            let (rate, chord, _) = skill.limits();
            format!("измеренный профиль · {rate:.1} нот/с · аккорд {chord}")
        },
    );
    format!(
        "Эта попытка: {} · {}% · {profile}",
        t.session.ceiling().label(),
        t.session.speed()
    )
}

struct ReviewGeometry {
    summary: Rect,
    problems: Vec<Rect>,
    notes: Vec<Rect>,
    selected: Rect,
    detail: Rect,
    timing: Rect,
    timeline: Rect,
    bottom: Vec<Rect>,
}
impl ReviewGeometry {
    fn new(g: Geometry) -> Self {
        let x = g.card.x + 12;
        let width = g.card.width - 24;
        let h = if g.short { 28 } else { 32 };
        let py = g.card.y + if g.short { 30 } else { 40 };
        let ny = g.card.y + if g.short { 62 } else { 82 };
        let problem_width = (width - 88) / 4;
        let mut problems = (0..4)
            .map(|i| Rect::new(x + i * (problem_width + 4), py, problem_width, h))
            .collect::<Vec<_>>();
        let edge = x + width - 68;
        problems.extend([Rect::new(edge, py, 32, h), Rect::new(edge + 36, py, 32, h)]);
        let notes = (0..4).map(|i| Rect::new(x + i * 36, ny, 32, h)).collect();
        let timeline_y = g.card.y + if g.short { 136 } else { 188 };
        let bottom_y = g.card.y + g.card.height - if g.short { 42 } else { 52 };
        let bottom = (0..4)
            .map(|i| {
                Rect::new(
                    x + width * i / 4,
                    bottom_y,
                    width / 4 - 6,
                    if g.short { 30 } else { 38 },
                )
            })
            .collect();
        Self {
            summary: Rect::new(x, g.card.y + if g.short { 5 } else { 9 }, width, 22),
            problems,
            notes,
            selected: Rect::new(x + 148, ny, width - 148, h),
            detail: Rect::new(
                x,
                g.card.y + if g.short { 94 } else { 124 },
                width,
                if g.short { 18 } else { 24 },
            ),
            timing: Rect::new(
                x,
                g.card.y + if g.short { 114 } else { 154 },
                width,
                if g.short { 18 } else { 24 },
            ),
            timeline: Rect::new(
                x + 4,
                timeline_y,
                width - 8,
                (bottom_y - 6 - timeline_y).max(24),
            ),
            bottom,
        }
    }
}

pub(super) fn actions(g: Geometry) -> Vec<(C, Rect, String)> {
    let r = ReviewGeometry::new(g);
    let mut out = [
        N::All,
        N::Problem(0),
        N::Problem(1),
        N::Problem(2),
        N::PreviousProblem,
        N::NextProblem,
    ]
    .into_iter()
    .zip(r.problems)
    .map(|(action, rect)| {
        let label = match action {
            N::PreviousProblem => "↑",
            N::NextProblem => "↓",
            _ => action.label(),
        };
        (C::Review(action), rect, label.into())
    })
    .collect::<Vec<_>>();
    out.extend(
        [N::FirstNote, N::PreviousNote, N::NextNote, N::LastNote]
            .into_iter()
            .zip(r.notes)
            .zip(["⇤", "←", "→", "⇥"])
            .map(|((action, rect), label)| (C::Review(action), rect, label.into())),
    );
    out.extend(
        [
            (C::RepeatTake, "Повторить попытку"),
            (C::Repeat, "Повторить участок"),
            (C::ReviewExercise, "К упражнению"),
            (C::Save, "Сохранить разбор"),
        ]
        .into_iter()
        .zip(r.bottom)
        .map(|((action, label), rect)| (action, rect, label.into())),
    );
    out.push((C::ReviewSurface, r.timeline, "Шкала нот разбора".into()));
    out
}

pub(super) fn captions(app: &App, g: Geometry) -> Vec<Caption> {
    let r = ReviewGeometry::new(g);
    let mut out = Vec::new();
    let mut add = |id, rect, text, ink| {
        out.push(Caption {
            id,
            rect,
            text,
            size: if g.short { 12 } else { 14 },
            weight: 600,
            ink,
        })
    };
    let Some((d, t)) = view::desk(app) else {
        add(
            "learning.review.summary",
            r.summary,
            "Подробный разбор появится после завершённой попытки.".into(),
            MUTED,
        );
        add(
            "learning.review.detail",
            r.detail,
            "Без измеренных событий нельзя выбрать ошибку или определить отклонение.".into(),
            MUTED,
        );
        return out;
    };
    let results = t.session.score().results;
    add(
        "learning.review.summary",
        r.summary,
        format!(
            "Очки {} · сыграно {} из {} · пропуски {} · лишние {} · точность {}",
            t.session.score().points,
            results.hits(),
            results.expected(),
            results.miss,
            results.wrong,
            results
                .accuracy()
                .map_or("—".into(), |v| format!("{:.1}%", v * 100.))
        ),
        WHITE,
    );
    let events = d.review_events(&app.book.project, &t.session);
    let (human, accompaniment) = d
        .review_attacks(&app.book.project, &t.session)
        .unwrap_or_default();
    add(
        "learning.review.selected",
        r.selected,
        format!(
            "Нота {} из {} · атаки: вы {} / помощь {} · {}",
            d.review_cursor + 1,
            events.len(),
            human,
            accompaniment,
            if d.problems.is_empty() {
                "без проблемных мест".into()
            } else if d.selected < d.problems.len() {
                format!("фрагмент {}", d.selected + 1)
            } else {
                format!("проблемных мест: {}", d.problems.len())
            }
        ),
        MUTED,
    );
    if let Some(event) = events.get(d.review_cursor) {
        add(
            "learning.review.detail",
            r.detail,
            model::event_detail(event),
            WHITE,
        );
        add(
            "learning.review.timing",
            r.timing,
            model::event_timing(event),
            MUTED,
        );
    }
    out
}

impl Layout {
    pub(crate) fn learning_review_surface(
        &self,
        app: &App,
    ) -> Option<crate::score_fragment::Surface> {
        let (d, t) = view::desk(app)?;
        let range = d.review_clock(&app.book.project, &t.session)?;
        let rect = ReviewGeometry::new(Geometry::new(self.w, self.h)).timeline;
        Some(crate::score_fragment::Surface {
            left: rect.x,
            right: rect.x + rect.width,
            top: rect.y,
            bottom: rect.y + rect.height,
            start: range.start,
            stop: range.end,
        })
    }
}

impl Canvas<'_> {
    pub(super) fn learning_review(&mut self, app: &App, g: Geometry) {
        let rect = ReviewGeometry::new(g).timeline;
        if app.workspace.focus == Some(Action::Learning(C::ReviewSurface)) {
            self.round(
                rect.x - 2,
                rect.y - 2,
                rect.width + 4,
                rect.height + 4,
                5,
                PURPLE,
            );
        }
        self.round(rect.x, rect.y, rect.width, rect.height, 4, BG);
        let Some((d, t)) = view::desk(app) else {
            return;
        };
        let Some(surface) = self.layout.learning_review_surface(app) else {
            return;
        };
        let project = |frame: u64| {
            rect.x
                + ((u128::from(frame.clamp(surface.start, surface.stop) - surface.start)
                    * (rect.width - 6) as u128
                    / u128::from((surface.stop - surface.start).max(1))) as i32)
                + 3
        };
        for i in 0..=5 {
            self.bar(
                rect.x + (rect.width - 1) * i / 5,
                rect.y,
                1,
                rect.height,
                BORDER,
            );
        }
        let events = d.review_events(&app.book.project, &t.session);
        for event in events {
            let color = match event.grade {
                Grade::Miss => 0xff879c,
                Grade::Wrong => 0xffc47a,
                Grade::Perfect => CYAN,
                _ if event.error_ms.is_some_and(|ms| ms < 0.) => 0x81b7ff,
                _ => PURPLE,
            };
            let x = project(model::position(event));
            self.round(x - 2, rect.y + 5, 4, rect.height - 10, 2, color);
        }
        if let Some(event) = events.get(d.review_cursor) {
            let x = project(model::position(event));
            self.round(x - 3, rect.y + 2, 6, rect.height - 4, 2, WHITE);
            self.round(x - 1, rect.y + 5, 2, rect.height - 10, 1, BG);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_controls_text_and_timeline_have_separate_visible_bounds() {
        for (width, height) in [(880, 520), (1024, 768), (1366, 768), (1920, 1080)] {
            let width = if width >= 1160 && height >= 680 {
                width - 184
            } else {
                width
            };
            let g = Geometry::new(width, height);
            let r = ReviewGeometry::new(g);
            assert!(r.timeline.height >= 24);
            let mut rows = vec![r.summary, r.selected, r.detail, r.timing, r.timeline];
            rows.extend(r.problems);
            rows.extend(r.notes);
            rows.extend(r.bottom);
            for (i, a) in rows.iter().enumerate() {
                assert!(a.x >= g.card.x && a.y >= g.card.y && a.width > 0 && a.height >= 18);
                assert!(
                    a.x + a.width <= g.card.x + g.card.width
                        && a.y + a.height <= g.card.y + g.card.height
                );
                for b in &rows[i + 1..] {
                    assert!(
                        !(a.x < b.x + b.width
                            && b.x < a.x + a.width
                            && a.y < b.y + b.height
                            && b.y < a.y + a.height)
                    );
                }
            }
        }
    }
}
