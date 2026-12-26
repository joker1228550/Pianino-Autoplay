//! The approved R2 shell shares its rectangles with pointer and UIA routes.
use super::*;
use crate::win::workspace::{self, Action, Destination, Mode};
use reflow::Rect;

mod learning;

const RAIL: i32 = 184;

impl Layout {
    pub(crate) fn workspace_header_actions(&self) -> Vec<(Action, Rect, String)> {
        if !self.workspace {
            return Vec::new();
        }
        let (x, y, width, height) = self.notification_bell_rect(false);
        vec![
            (
                Action::Sound,
                Rect::new(self.w - 348, 10, 120, 40),
                "Звук".into(),
            ),
            (
                Action::Controls,
                Rect::new(self.w - 220, 10, 150, 40),
                "Управление".into(),
            ),
            (
                Action::Notifications,
                Rect::new(x, y, width, height),
                "Уведомления".into(),
            ),
        ]
    }
    pub(crate) fn legacy_workspace(&self) -> bool {
        !self.workspace
    }
    pub(crate) fn compact_workspace(&self) -> bool {
        self.workspace && self.offset == 0
    }
    pub(super) fn enable_workspace(&mut self, app: &App) {
        if hud_toolbar_visible(app) {
            return;
        }
        self.workspace = true;
        self.offset = if self.w < 1160 || self.h < 680 {
            0
        } else {
            RAIL
        };
        self.w -= self.offset;
    }
    pub(super) fn workspace_mode_y(&self) -> i32 {
        if self.h < 680 {
            132
        } else if self.h < 760 {
            148
        } else {
            158
        }
    }
    pub(super) fn workspace_score_bottom(&self) -> i32 {
        self.h
            - if self.compact_workspace() && self.h < 680 {
                110
            } else {
                153
            }
    }
    pub(super) fn workspace_timeline_y(&self) -> i32 {
        self.h
            - if self.compact_workspace() && self.h < 680 {
                99
            } else {
                117
            }
    }
    pub(super) fn workspace_score_top(&self, app: &App) -> i32 {
        if !self.workspace {
            return if self.h < 680 { 149 } else { 170 };
        }
        self.workspace_mode_y()
            + if self.compact_workspace() {
                46
            } else if app.practice.is_some() {
                124
            } else {
                57
            }
    }
    pub(crate) fn workspace_actions(&self, app: &App) -> Vec<(Action, Rect, String)> {
        if !self.workspace {
            return Vec::new();
        }
        let mut out = self.workspace_header_actions();
        let compact = self.compact_workspace();
        if compact {
            out.push((Action::Menu, Rect::new(28, 10, 207, 46), "Разделы".into()));
        }
        if !compact || app.workspace.drawer {
            for (i, d) in Destination::ALL.into_iter().enumerate() {
                let (x, y, width) = if compact {
                    (16, 74 + i as i32 * 47, 204)
                } else {
                    (
                        -RAIL + 12,
                        match i {
                            0 => 88,
                            1 => 140,
                            2 => 224,
                            3 => 274,
                            4 => 324,
                            5 => 374,
                            6 => self.h - 113,
                            _ => self.h - 63,
                        },
                        RAIL - 24,
                    )
                };
                out.push((
                    Action::Navigate(d),
                    Rect::new(x, y, width, 43),
                    d.label().into(),
                ));
            }
        }
        if compact && app.workspace.drawer {
            return out;
        }
        if workspace::learning_visible(app) {
            out.extend(self.learning_actions(app));
        } else if workspace::primary(app) && !app.book.is_home() {
            let right = if app.manual.is_some() {
                self.w - 32
            } else {
                self.quick_score_right(app) - 46
            };
            let width = right - 36;
            let y = self.workspace_mode_y();
            for (i, m) in Mode::ALL.into_iter().enumerate() {
                let x = 36 + width * i as i32 / 3;
                out.push((
                    Action::Mode(m),
                    Rect::new(x, y, width / 3 - 5, 38),
                    m.label().into(),
                ));
            }
            if app.manual.is_none() {
                let top = self.workspace_score_top(app);
                let toolbar = if compact {
                    [
                        (Action::Setup, "Профиль", 94),
                        (Action::Assess, "Оценить уровень", 136),
                        (Action::Review, "Разбор", 92),
                    ]
                } else {
                    [
                        (Action::Tracks, "Дорожки", 80),
                        (Action::Adapt, "Адаптация", 92),
                        (Action::Notes, "Редактор", 80),
                    ]
                };
                let mut x = 134;
                for (a, label, width) in toolbar {
                    out.push((a, Rect::new(x, top + 8, width, 32), label.into()));
                    x += width + 5;
                }
                if compact {
                    out.push((
                        Action::Library,
                        Rect::new(x, top + 8, (right - 200 - x).max(90), 32),
                        "Композиции".into(),
                    ));
                }
                let next = workspace::offer(app);
                out.push((
                    if next.is_some() {
                        Action::Offer
                    } else {
                        Action::Learn
                    },
                    Rect::new(right - 190, top + 8, 158, 32),
                    next.map_or_else(|| "Учить фрагмент".into(), |offer| offer.label()),
                ));
                out.push((
                    Action::More,
                    Rect::new(right - 28, top + 8, 28, 32),
                    "⋯".into(),
                ));
                if app.workspace.more {
                    let entries = if compact {
                        vec![
                            (Action::Game, "Подготовка к игре"),
                            (Action::Tracks, "Дорожки"),
                            (Action::Adapt, "Адаптация"),
                            (Action::Notes, "Редактор"),
                            (Action::Versions, "Версии"),
                            (Action::New, "Новая партия"),
                        ]
                    } else {
                        vec![
                            (Action::Game, "Подготовка к игре"),
                            (Action::Library, "Вся библиотека"),
                            (Action::Versions, "Версии композиции"),
                            (Action::New, "Новая партия"),
                        ]
                    };
                    for (i, (a, label)) in entries.into_iter().enumerate() {
                        out.push((
                            a,
                            Rect::new(
                                right - 240,
                                (top + 45).min(self.h - 36 * 7 - 12) + i as i32 * 36,
                                240,
                                34,
                            ),
                            label.into(),
                        ));
                    }
                }
                if !compact && app.practice.is_some() {
                    let third = (width - 24) / 3;
                    for (i, a, label) in [
                        (0, Action::Setup, "Профиль и помощь"),
                        (1, Action::Assess, "Оценить уровень"),
                        (2, Action::Review, "Разбор игры"),
                    ] {
                        out.push((
                            a,
                            Rect::new(44 + i * (third + 4), y + 76, third, 30),
                            label.into(),
                        ));
                    }
                } else if !compact {
                    // Assessment remains a first-class entry even before Assist is prepared.
                    out.push((
                        Action::Assess,
                        Rect::new(-RAIL + 20, 184, RAIL - 40, 22),
                        "Оценить уровень".into(),
                    ));
                }
            }
        }
        out
    }
    pub(crate) fn workspace_hit(&self, app: &App, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        self.workspace_actions(app)
            .into_iter()
            .find(|(_, r, _)| r.contains(x, y))
            .map(|v| v.0)
    }
    pub(crate) fn accessible_workspace(
        &self,
        app: &App,
    ) -> Vec<(Action, crate::accessibility::Bounds, String)> {
        self.workspace_actions(app)
            .into_iter()
            .map(|(a, r, s)| (a, self.accessible_rect(r.x, r.y, r.width, r.height), s))
            .collect()
    }
}

pub(crate) fn profile_label(app: &App) -> String {
    if let Some(s) = app
        .assist_preferences
        .settings()
        .profile
        .as_ref()
        .map(|p| p.skill())
        .or_else(|| app.practice.as_ref().and_then(|t| t.skill.as_ref()))
    {
        let (rate, chord, verified) = s.limits();
        format!(
            "Профиль измерен · {rate:.1} нот/с · аккорд {chord} · подтверждено {verified} аккордов"
        )
    } else {
        "Профиль не оценён · пройдите оценку своей игры".into()
    }
}

impl Canvas<'_> {
    pub(super) fn workspace_header(&mut self, app: &App) {
        if !self.layout.workspace {
            return;
        }
        // R2 owns this row on every page. Page-specific commands are placed
        // in their content rows; hidden legacy header targets never receive
        // pointer events or accessibility nodes.
        let offset = self.layout.offset;
        self.wash(
            (-offset, 0, self.layout.w + offset, 64),
            0,
            0x0b2530,
            0x171127,
        );
        self.bar(-offset, 63, self.layout.w + offset, 1, BORDER);
        self.brand("Pianino Studio");
        for (action, r, label) in self.layout.workspace_header_actions() {
            if action == Action::Notifications {
                continue;
            }
            let enabled = workspace::enabled(app, action);
            if app.workspace.focus == Some(action) {
                self.round(r.x - 2, r.y - 2, r.width + 4, r.height + 4, 10, PURPLE);
                self.round(r.x, r.y, r.width, r.height, 8, BG);
            } else if app.workspace.hover == Some(action) && enabled {
                self.round(r.x, r.y, r.width, r.height, 8, SURFACE);
            }
            self.label(
                (r.x, r.y + r.height / 2, r.width),
                &label,
                15,
                600,
                if !enabled {
                    0x65728b
                } else if action == Action::Sound {
                    CYAN
                } else {
                    0xd4c5ff
                },
                1,
            );
        }
    }
    pub(super) fn workspace_navigation(&mut self, app: &App) {
        if !self.layout.workspace {
            return;
        }
        let compact = self.layout.compact_workspace();
        let h = self.layout.h;
        if compact {
            if app.workspace.drawer {
                self.panel(8, 65, 220, 390, CYAN);
            }
        } else {
            self.wash((-RAIL, 64, RAIL, h - 64), 0, 0x0b1020, BG);
            self.bar(-1, 64, 1, h - 64, BORDER);
            self.bar(-RAIL + 24, 207, RAIL - 48, 1, BORDER);
            self.bar(-RAIL + 24, h - 133, RAIL - 48, 1, BORDER);
            self.round(247 - RAIL, 19, 42, 26, 8, 0x302450);
            self.label((247 - RAIL, 32, 42), "R2", 13, 700, WHITE, 1);
        }
        for (a, r, name) in self.layout.workspace_actions(app) {
            if a == Action::Menu {
                self.label(
                    (85, 51, 151),
                    "Разделы ▾",
                    10,
                    600,
                    if app.workspace.hover == Some(a) {
                        CYAN
                    } else {
                        MUTED
                    },
                    0,
                );
                if app.workspace.focus == Some(a) {
                    self.bar(r.x, r.y, r.width, 1, PURPLE);
                    self.bar(r.x, r.y + r.height - 1, r.width, 1, PURPLE);
                }
            } else if matches!(a, Action::Navigate(_)) || r.x < 0 {
                self.workspace_button(app, a, r, &name);
            }
        }
        if !compact {
            self.label(
                (-RAIL + 24, h - 15, RAIL - 48),
                "PIANINO / RUST · R2",
                10,
                600,
                MUTED,
                0,
            );
        }
    }
    fn workspace_button(&mut self, app: &App, a: Action, r: Rect, label: &str) {
        let chosen = match a {
            Action::Navigate(d) => workspace::selected(app) == d,
            Action::Mode(m) => workspace::mode(app) == m,
            Action::Learning(workspace::LearningControl::Tab(tab)) => {
                app.workspace.learning_tab == tab
            }
            _ => false,
        };
        let enabled = workspace::enabled(app, a);
        let primary = matches!(a, Action::Learning(workspace::LearningControl::Start));
        let focus = app.workspace.focus == Some(a);
        if focus {
            self.round(r.x - 2, r.y - 2, r.width + 4, r.height + 4, 10, PURPLE);
        }
        let nav = matches!(a, Action::Navigate(_));
        if primary && enabled {
            self.cta(r.x, r.y, r.width, r.height, true);
        } else if chosen {
            if matches!(
                a,
                Action::Mode(_) | Action::Learning(workspace::LearningControl::Tab(_))
            ) {
                self.wash((r.x, r.y, r.width, r.height), 10, PURPLE, CYAN);
            } else {
                self.wash((r.x, r.y, r.width, r.height), 10, 0x193b43, 0x292347);
                self.round(r.x, r.y + 8, 2, r.height - 16, 1, CYAN);
            }
        } else if !nav || app.workspace.hover == Some(a) {
            self.round(
                r.x,
                r.y,
                r.width,
                r.height,
                9,
                if enabled { SURFACE } else { 0x111626 },
            );
        }
        self.label(
            (
                r.x + if nav { 18 } else { 4 },
                r.y + r.height / 2,
                r.width - if nav { 24 } else { 8 },
            ),
            label,
            if nav {
                15
            } else if self.layout.h >= 680 {
                14
            } else {
                13
            },
            if chosen { 700 } else { 600 },
            if !enabled {
                0x65728b
            } else if primary
                || chosen
                    && matches!(
                        a,
                        Action::Mode(_) | Action::Learning(workspace::LearningControl::Tab(_))
                    )
            {
                BG
            } else if chosen {
                CYAN
            } else {
                WHITE
            },
            if nav { 0 } else { 1 },
        );
    }
    pub(super) fn workspace_studio_controls(&mut self, app: &App) {
        if !self.layout.workspace {
            return;
        }
        let y = self.layout.workspace_mode_y();
        let right = if app.manual.is_some() {
            self.layout.w - 32
        } else {
            self.layout.quick_score_right(app) - 46
        };
        if !self.layout.compact_workspace() && app.practice.is_some() && app.manual.is_none() {
            self.panel(36, y + 47, right - 36, 67, CYAN);
            self.label(
                (48, y + 62, right - 248),
                &profile_label(app),
                12,
                600,
                MUTED,
                0,
            );
            self.circle(right - 190, y + 62, 4, CYAN);
            self.label((right - 180, y + 62, 83), "Вы играете", 11, 600, CYAN, 0);
            self.circle(right - 94, y + 62, 4, PURPLE);
            self.label((right - 84, y + 62, 80), "Помощь", 11, 600, PURPLE, 0);
        }
        for (a, r, name) in self.layout.workspace_actions(app) {
            if !matches!(
                a,
                Action::Navigate(_)
                    | Action::Menu
                    | Action::Sound
                    | Action::Controls
                    | Action::Notifications
            ) && r.y <= self.layout.workspace_score_top(app) + 8
            {
                self.workspace_button(app, a, r, &name);
            }
        }
    }
    pub(super) fn workspace_popovers(&mut self, app: &App) {
        if app.workspace.more && workspace::primary(app) {
            let top = self.layout.workspace_score_top(app) + 40;
            let items = self
                .layout
                .workspace_actions(app)
                .into_iter()
                .filter(|(_, r, _)| r.y > top && r.height == 34)
                .collect::<Vec<_>>();
            if let (Some((_, first, _)), Some((_, last, _))) = (items.first(), items.last()) {
                self.panel(
                    first.x - 5,
                    first.y - 5,
                    first.width + 10,
                    last.y + last.height - first.y + 10,
                    CYAN,
                );
            }
            for (a, r, name) in items {
                self.workspace_button(app, a, r, &name);
            }
        }
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;

    #[test]
    fn common_header_is_disjoint_and_legacy_header_targets_are_absent() {
        for (width, height) in [
            (880, 520),
            (1024, 768),
            (1280, 720),
            (1584, 821),
            (1920, 1080),
        ] {
            for dpi in [96, 120, 144, 192] {
                let mut l = Layout::new(width, height, dpi);
                l.workspace = true;
                l.offset = if l.w < 1160 || l.h < 680 { 0 } else { RAIL };
                l.w -= l.offset;
                let items = l.workspace_header_actions();
                assert_eq!(
                    items.iter().map(|v| v.0).collect::<Vec<_>>(),
                    vec![Action::Sound, Action::Controls, Action::Notifications]
                );
                for (i, (_, r, name)) in items.iter().enumerate() {
                    assert!(!name.is_empty() && r.x + l.offset >= 300);
                    assert!(r.y >= 10 && r.y + r.height <= 53 && r.width >= 34);
                    assert!(r.x + r.width <= l.w - 24);
                    for (_, next, _) in items.iter().skip(i + 1) {
                        assert!(r.x + r.width + 8 <= next.x);
                    }
                    let (x, y) = (l.xpx(r.x + r.width / 2), l.px(r.y + r.height / 2));
                    assert!(!l.sound_open(x, y) && !l.rehearsal_open(x, y));
                    assert!(!l.mapping_hit(x, y) && !l.calibration_open(x, y));
                    assert_eq!(l.notification_bell_hit(x, y, false), i == 2);
                }
            }
        }
    }
}
