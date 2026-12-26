//! The approved R2 shell shares its rectangles with pointer and UIA routes.
use super::*;
use crate::win::workspace::{self, Action, Destination, Mode};
use reflow::Rect;

const RAIL: i32 = 184;

impl Layout {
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
        let mut out = Vec::new();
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
            let x = 36;
            let width = self.w - 72;
            let half = (width - 16) / 2;
            let y = if self.h < 680 { 220 } else { 245 };
            for (a, r, label) in [
                (Action::Assess, Rect::new(x, y, half, 46), "Оценить уровень"),
                (
                    Action::Setup,
                    Rect::new(x + half + 16, y, half, 46),
                    "Настроить полуавтомат",
                ),
                (
                    Action::Review,
                    Rect::new(x, y + 60, half, 46),
                    "Разбор игры и повтор",
                ),
                (
                    Action::Input,
                    Rect::new(x + half + 16, y + 60, half, 46),
                    "Подключить MIDI-клавиатуру",
                ),
                (
                    Action::Song,
                    Rect::new(x, y + if self.h < 680 { 140 } else { 180 }, half, 42),
                    "Выбрать композицию",
                ),
                (
                    Action::Keyboard,
                    Rect::new(
                        x + half + 16,
                        y + if self.h < 680 { 140 } else { 180 },
                        half,
                        42,
                    ),
                    "Сменить раскладку клавиш",
                ),
            ] {
                out.push((a, r, label.into()));
            }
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
                out.push((
                    Action::Learn,
                    Rect::new(right - 190, top + 8, 158, 32),
                    "Учить фрагмент".into(),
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
    if let Some(s) = app.practice.as_ref().and_then(|t| t.skill.as_ref()) {
        let (rate, chord, verified) = s.limits();
        format!(
            "Профиль измерен · {rate:.1} нот/с · аккорд {chord} · подтверждено {verified} аккордов"
        )
    } else {
        "Профиль не оценён · пройдите оценку своей игры".into()
    }
}

impl Canvas<'_> {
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
            _ => false,
        };
        let enabled = workspace::enabled(app, a);
        let focus = app.workspace.focus == Some(a);
        if focus {
            self.round(r.x - 2, r.y - 2, r.width + 4, r.height + 4, 10, PURPLE);
        }
        let nav = matches!(a, Action::Navigate(_));
        if chosen {
            if matches!(a, Action::Mode(_)) {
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
            if nav { 15 } else { 13 },
            if chosen { 700 } else { 600 },
            if !enabled {
                0x65728b
            } else if chosen && matches!(a, Action::Mode(_)) {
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
            if !matches!(a, Action::Navigate(_) | Action::Menu)
                && r.y <= self.layout.workspace_score_top(app) + 8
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
    pub(super) fn workspace_learning(&mut self, app: &App) {
        let w = self.layout.w;
        let short = self.layout.h < 680;
        self.label(
            (36, if short { 91 } else { 101 }, w - 72),
            "Обучение",
            30,
            700,
            WHITE,
            0,
        );
        self.label(
            (37, if short { 125 } else { 136 }, w - 74),
            "Оценка → упражнение → разбор → повтор",
            16,
            600,
            MUTED,
            0,
        );
        self.panel(36, if short { 144 } else { 164 }, w - 72, 62, CYAN);
        self.label(
            (54, if short { 166 } else { 186 }, w - 108),
            &profile_label(app),
            17,
            700,
            WHITE,
            0,
        );
        let hint = if app.book.is_home() {
            "Сначала откройте свою MIDI-композицию кнопкой ниже."
        } else if app.keyboard != keys::Mapping::Virtual {
            "Для оценки навыков выберите раскладку Virtual Piano."
        } else {
            "Оценка измеряет вашу игру; результаты появятся после выполнения задания."
        };
        self.label(
            (54, if short { 189 } else { 209 }, w - 108),
            hint,
            13,
            600,
            MUTED,
            0,
        );
        for (a, r, name) in self.layout.workspace_actions(app) {
            if !matches!(a, Action::Navigate(_) | Action::Menu) {
                self.workspace_button(app, a, r, &name);
            }
        }
        self.label(
            (37, if short { 335 } else { 390 }, w - 74),
            "Ваш материал",
            18,
            700,
            WHITE,
            0,
        );
        self.label(
            (38, if short { 352 } else { 410 }, w - 76),
            if app.book.is_home() {
                "Композиция ещё не выбрана"
            } else {
                &app.title
            },
            14,
            600,
            MUTED,
            0,
        );
        self.label(
            (38, if short { 435 } else { 510 }, w - 76),
            "Выберите фрагмент в разборе. Темп и помощь настраиваются перед попыткой.",
            14,
            600,
            MUTED,
            0,
        );
        if let Some(error) = &app.hud_error {
            self.label(
                (38, if short { 475 } else { 548 }, w - 76),
                error,
                14,
                600,
                0xffabbd,
                0,
            );
        }
    }
}
