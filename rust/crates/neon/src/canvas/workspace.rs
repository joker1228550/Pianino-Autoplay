//! The approved R2 shell shares its rectangles with pointer and UIA routes.
use super::*;
use crate::win::workspace::{self, Action, Destination, Mode};
use reflow::Rect;

mod export;
mod learning;

const RAIL: i32 = 184;

struct AssistanceGeometry {
    current: Rect,
    next: Option<Rect>,
    panel: Option<Rect>,
    controls_y: i32,
    parts: [Rect; 2],
}
impl AssistanceGeometry {
    fn score_top(y: i32, compact: bool) -> i32 {
        y + if compact { 70 } else { 146 }
    }
    fn new(y: i32, right: i32, compact: bool) -> Self {
        let part_y = y + if compact { 43 } else { 72 };
        let parts = [
            Rect::new(right - 264, part_y, 104, 24),
            Rect::new(right - 156, part_y, 156, 24),
        ];
        if compact {
            Self {
                current: Rect::new(36, y + 44, right - 312, 22),
                next: None,
                panel: None,
                controls_y: y + 78,
                parts,
            }
        } else {
            Self {
                current: Rect::new(48, y + 52, right - 60, 20),
                next: Some(Rect::new(48, y + 74, right - 320, 20)),
                panel: Some(Rect::new(36, y + 47, right - 36, 89)),
                controls_y: y + 98,
                parts,
            }
        }
    }
}

struct AssistanceCaption {
    id: &'static str,
    rect: Rect,
    text: String,
    size: i32,
}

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
        // A user-collapsed rail changes horizontal space only. Keep the
        // wide Studio toolbar, assistance captions and right library unless
        // the actual logical viewport requires their compact arrangement.
        self.workspace && (self.w + self.offset < 1160 || self.h < 680)
    }
    pub(crate) fn compact_navigation(&self) -> bool {
        self.workspace && self.offset == 0
    }
    pub(crate) fn workspace_drawer_open(&self, app: &App) -> bool {
        self.compact_navigation() && app.workspace.drawer
    }
    pub(super) fn enable_workspace(&mut self, app: &App) {
        if hud_toolbar_visible(app) {
            return;
        }
        self.enable_workspace_navigation(app.appearance.applied.navigation);
    }
    pub(super) fn enable_workspace_navigation(
        &mut self,
        navigation: crate::appearance_settings::Navigation,
    ) {
        self.workspace = true;
        self.offset = if navigation == crate::appearance_settings::Navigation::Compact
            || self.w < 1160
            || self.h < 680
        {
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
        if app.practice.is_some() {
            return AssistanceGeometry::score_top(
                self.workspace_mode_y(),
                self.compact_workspace(),
            );
        }
        self.workspace_mode_y() + if self.compact_workspace() { 46 } else { 57 }
    }
    fn studio_assistance_captions(&self, app: &App) -> Vec<AssistanceCaption> {
        if !self.workspace
            || !workspace::primary(app)
            || app.book.is_home()
            || workspace::learning_visible(app)
            || app.manual.is_some()
            || self.workspace_drawer_open(app)
        {
            return Vec::new();
        }
        let Some(training) = app.practice.as_ref() else {
            return Vec::new();
        };
        let g = AssistanceGeometry::new(
            self.workspace_mode_y(),
            self.quick_score_right(app) - 46,
            self.compact_workspace(),
        );
        let mut captions = vec![AssistanceCaption {
            id: "studio.assistance.current",
            rect: g.current,
            text: crate::studio_assistance::current(training),
            size: 14,
        }];
        if let Some(rect) = g.next {
            captions.push(AssistanceCaption {
                id: "studio.assistance.next-profile",
                rect,
                text: crate::studio_assistance::next_profile(app.assist_preferences.settings()),
                size: 12,
            });
        }
        if workspace::parts::visible(app) && workspace::parts::view(app).empty() {
            let roll = self.fragment_surface(app);
            captions.push(AssistanceCaption {
                id: "studio.score.parts-hidden",
                rect: Rect::new(
                    roll.left + 8,
                    roll.top + (roll.bottom - roll.top - 24) / 2,
                    roll.right - roll.left - 16,
                    24,
                ),
                text: workspace::parts::EMPTY.into(),
                size: 12,
            });
        }
        captions
    }
    pub(crate) fn accessible_studio_assistance(
        &self,
        app: &App,
    ) -> Vec<(&'static str, crate::accessibility::Bounds, String)> {
        self.studio_assistance_captions(app)
            .into_iter()
            .map(|caption| {
                let r = caption.rect;
                (
                    caption.id,
                    self.accessible_rect(r.x, r.y, r.width, r.height),
                    caption.text,
                )
            })
            .collect()
    }
    pub(crate) fn workspace_actions(&self, app: &App) -> Vec<(Action, Rect, String)> {
        if !self.workspace {
            return Vec::new();
        }
        if let Some(serial) = workspace::clear::serial(app) {
            let panel = self.clear_document_rect();
            let width = (panel.width - 60) / 2;
            return vec![
                (
                    Action::ClearCancel(serial),
                    Rect::new(panel.x + 20, panel.y + panel.height - 52, width, 34),
                    "Отменить".into(),
                ),
                (
                    Action::ClearConfirm(serial),
                    Rect::new(panel.x + 40 + width, panel.y + panel.height - 52, width, 34),
                    "Очистить партию".into(),
                ),
            ];
        }
        if app.workspace.export.is_some() {
            return self.export_actions(app);
        }
        let mut out = self.workspace_header_actions();
        let compact = self.compact_workspace();
        let collapsed = self.compact_navigation();
        if collapsed {
            out.push((Action::Menu, Rect::new(28, 10, 207, 46), "Разделы".into()));
        }
        if !collapsed || app.workspace.drawer {
            for (i, d) in Destination::ALL.into_iter().enumerate() {
                let (x, y, width) = if collapsed {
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
        if self.workspace_drawer_open(app) {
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
            if app.manual.is_some() {
                out.push((
                    Action::Game,
                    self.manual_game_rect(),
                    "Подготовка к игре".into(),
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
                    let game_label = if app.practice.is_some() {
                        "Игровой Assist"
                    } else {
                        "Подготовка к игре"
                    };
                    let entries = if compact {
                        vec![
                            (Action::Game, game_label),
                            (Action::Tracks, "Дорожки"),
                            (Action::Adapt, "Адаптация"),
                            (Action::Notes, "Редактор"),
                            (Action::Versions, "Версии"),
                            (Action::Export, "Экспорт / сохранить копию"),
                            (Action::New, "Новая партия"),
                            (Action::Clear, "Очистить открытую партию…"),
                        ]
                    } else {
                        vec![
                            (Action::Game, game_label),
                            (Action::Library, "Вся библиотека"),
                            (Action::Versions, "Версии композиции"),
                            (Action::Export, "Экспорт / сохранить копию"),
                            (Action::New, "Новая партия"),
                            (Action::Clear, "Очистить открытую партию…"),
                        ]
                    };
                    let menu_top = (top + 45).min(self.h - 36 * entries.len() as i32 - 12);
                    for (i, (a, label)) in entries.into_iter().enumerate() {
                        out.push((
                            a,
                            Rect::new(right - 240, menu_top + i as i32 * 36, 240, 34),
                            label.into(),
                        ));
                    }
                }
                if !compact && app.practice.is_some() {
                    let third = (width - 24) / 3;
                    let controls_y = AssistanceGeometry::new(y, right, false).controls_y;
                    for (i, a, label) in [
                        (0, Action::Setup, "Профиль и помощь"),
                        (1, Action::Assess, "Оценить уровень"),
                        (2, Action::Review, "Разбор игры"),
                    ] {
                        out.push((
                            a,
                            Rect::new(44 + i * (third + 4), controls_y, third, 30),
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
        if workspace::parts::visible(app) {
            let g = AssistanceGeometry::new(
                self.workspace_mode_y(),
                self.quick_score_right(app) - 46,
                compact,
            );
            for (part, rect) in crate::score_parts::Part::ALL.into_iter().zip(g.parts) {
                out.push((
                    Action::ScorePart(part),
                    rect,
                    workspace::parts::label(app, part),
                ));
            }
        }
        if workspace::fragment::visible(app) {
            let surface = self.fragment_surface(app);
            out.push((
                Action::Fragment,
                Rect::new(
                    surface.left,
                    surface.top,
                    surface.right - surface.left,
                    surface.bottom - surface.top,
                ),
                workspace::fragment::caption(app),
            ));
        }
        out
    }
    pub(crate) fn workspace_hit(&self, app: &App, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        let actions = self.workspace_actions(app);
        // The menu is painted last, also over score-part and fragment rows
        // that are appended later to the ordinary action inventory.
        if app.workspace.more
            && workspace::primary(app)
            && let Some((action, _, _)) = actions
                .iter()
                .find(|(_, r, _)| r.height == 34 && r.contains(x, y))
        {
            return Some(*action);
        }
        actions
            .into_iter()
            .find(|(_, r, _)| r.contains(x, y))
            .map(|v| v.0)
    }
    pub(crate) fn clear_document_rect(&self) -> Rect {
        let width = (self.w - 64).clamp(260, 600);
        let height = 224;
        Rect::new(
            (self.w - width) / 2,
            ((self.h - height) / 2).max(68),
            width,
            height,
        )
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
    } else if app.keyboard != crate::keys::Mapping::Virtual {
        "Для оценки выберите Virtual Piano в «Раскладке клавиш»".into()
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
        let compact = self.layout.compact_navigation();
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
        if let Action::ScorePart(part) = a {
            self.workspace_part_toggle(app, part, r, label);
            return;
        }
        let chosen = match a {
            Action::Navigate(d) => workspace::selected(app) == d,
            Action::Mode(m) => workspace::mode(app) == m,
            Action::Learning(workspace::LearningControl::Tab(tab)) => {
                app.workspace.learning_tab == tab
            }
            Action::Learning(workspace::LearningControl::Review(action)) => {
                workspace::learning::review::selected(app, action)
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
    fn workspace_part_toggle(
        &mut self,
        app: &App,
        part: crate::score_parts::Part,
        r: Rect,
        label: &str,
    ) {
        use crate::score_parts::Part;
        let action = Action::ScorePart(part);
        let enabled = workspace::enabled(app, action);
        let shown = workspace::parts::view(app).shown(part);
        let accent = if part == Part::Human { CYAN } else { PURPLE };
        if app.workspace.focus == Some(action) {
            self.round(r.x - 2, r.y - 2, r.width + 4, r.height + 4, 6, PURPLE);
        }
        self.round(
            r.x,
            r.y,
            r.width,
            r.height,
            4,
            if app.workspace.hover == Some(action) && enabled {
                0x253346
            } else {
                SURFACE
            },
        );
        let middle = r.y + r.height / 2;
        self.round(
            r.x + 4,
            middle - 6,
            12,
            12,
            3,
            if shown { accent } else { BORDER },
        );
        if shown {
            self.label((r.x + 4, middle, 12), "✓", 10, 700, BG, 1);
        } else {
            self.round(r.x + 5, middle - 5, 10, 10, 2, SURFACE);
        }
        let size = if self.measured(label, 11, 600, middle) <= r.width - 24 {
            11
        } else {
            10
        };
        self.label(
            (r.x + 21, middle, r.width - 24),
            label,
            size,
            600,
            if !enabled {
                MUTED
            } else if shown {
                accent
            } else {
                WHITE
            },
            0,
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
            let g = AssistanceGeometry::new(y, right, false);
            if let Some(r) = g.panel {
                self.panel(r.x, r.y, r.width, r.height, CYAN);
            }
        }
        for caption in self.layout.studio_assistance_captions(app) {
            let r = caption.rect;
            let empty = caption.id == "studio.score.parts-hidden";
            if empty {
                self.round(r.x, r.y, r.width, r.height, 4, SURFACE);
            }
            self.label(
                (r.x, r.y + r.height / 2, r.width),
                &caption.text,
                caption.size,
                600,
                if caption.id == "studio.assistance.current" {
                    WHITE
                } else {
                    MUTED
                },
                if empty { 1 } else { 0 },
            );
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
        if workspace::clear::opened(app) {
            let r = self.layout.clear_document_rect();
            self.panel(r.x, r.y, r.width, r.height, CYAN);
            self.label(
                (r.x + 20, r.y + 30, r.width - 40),
                "Очистить открытую партию?",
                19,
                600,
                WHITE,
                0,
            );
            self.label(
                (r.x + 20, r.y + 62, r.width - 40),
                &app.title,
                15,
                500,
                CYAN,
                0,
            );
            self.label(
                (r.x + 20, r.y + 94, r.width - 40),
                "Файлы библиотеки сохранятся.",
                14,
                400,
                MUTED,
                0,
            );
            let detail = if app.book.dirty() {
                "Несохранённые правки останутся в восстановимой версии."
            } else {
                "Текущая композиция закроется. Звук не запускается."
            };
            self.label(
                (r.x + 20, r.y + 119, r.width - 40),
                detail,
                13,
                400,
                MUTED,
                0,
            );
            if let Some(reason) = &app.hud_error {
                self.label(
                    (r.x + 20, r.y + 145, r.width - 40),
                    reason,
                    12,
                    400,
                    MUTED,
                    0,
                );
            }
            for (a, rect, name) in self.layout.workspace_actions(app) {
                self.workspace_button(app, a, rect, &name);
            }
            return;
        }
        if app.workspace.more && workspace::primary(app) {
            let items = self
                .layout
                .workspace_actions(app)
                .into_iter()
                .filter(|(_, r, _)| r.height == 34)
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
    use crate::appearance_settings::Navigation;

    #[test]
    fn navigation_preference_preserves_viewport_reflow_and_small_window_fallback() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 768),
            (1160, 680),
            (1280, 720),
            (1584, 821),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 192] {
                let viewport = Layout::new(width, height, dpi);
                let small = viewport.w < 1160 || viewport.h < 680;
                let mut labelled = Layout::new(width, height, dpi);
                labelled.enable_workspace_navigation(Navigation::Labelled);
                let mut compact = Layout::new(width, height, dpi);
                compact.enable_workspace_navigation(Navigation::Compact);
                assert_eq!(labelled.compact_workspace(), small);
                assert_eq!(compact.compact_workspace(), small);
                assert_eq!(labelled.compact_navigation(), small);
                assert!(compact.compact_navigation());
                assert_eq!(labelled.w + labelled.offset, viewport.w);
                assert_eq!(compact.w, viewport.w);
                assert_eq!(compact.w - labelled.w, if small { 0 } else { RAIL });
                assert_eq!(labelled.workspace_mode_y(), compact.workspace_mode_y());
                assert_eq!(
                    labelled.workspace_score_bottom(),
                    compact.workspace_score_bottom()
                );
                assert_eq!(
                    labelled.workspace_timeline_y(),
                    compact.workspace_timeline_y()
                );
                assert_eq!(labelled.h, compact.h);
            }
        }
    }

    #[test]
    fn current_assistance_and_next_profile_have_separate_space_above_the_roll() {
        for (width, height, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (1160, 680, 96),
            (1280, 720, 96),
            (1584, 821, 96),
            (1920, 1080, 144),
            (2560, 1440, 192),
        ] {
            let mut l = Layout::new(width, height, dpi);
            l.enable_workspace_navigation(Navigation::Labelled);
            let compact = l.compact_workspace();
            // The visible quick-library panel has its actual 210/242px width.
            let right = if compact {
                l.w - 46
            } else {
                l.w - 35 - if l.w < 1050 { 210 } else { 242 }
            };
            let y = l.workspace_mode_y();
            let g = AssistanceGeometry::new(y, right, compact);
            let score_top = AssistanceGeometry::score_top(y, compact);
            assert!(g.current.y >= y + 38 + 4);
            assert!(g.current.x >= 36 && g.current.right() <= right);
            assert!(g.current.bottom() + 4 <= score_top);
            let roll_bottom = l.workspace_score_bottom() - if l.h < 680 { 95 } else { 115 };
            assert!(roll_bottom - (score_top + 62) >= 31);
            if let Some(next) = g.next {
                assert!(g.current.bottom() <= next.y);
                assert!(next.bottom() <= g.controls_y);
                assert!(next.right() + 6 <= g.parts[0].x);
                let panel = g.panel.unwrap();
                assert!(panel.y <= g.current.y && panel.bottom() >= g.controls_y + 30);
                assert!(panel.bottom() + 10 <= score_top);
                assert!(next.width >= 411);
            } else {
                assert!(compact && g.panel.is_none());
                assert!(g.current.right() + 6 <= g.parts[0].x);
            }
            for rect in g.parts {
                assert!(rect.x >= 36 && rect.right() <= right && rect.height >= 24);
                assert!(rect.bottom() < score_top);
                if !compact {
                    assert!(rect.y >= g.current.bottom() && rect.bottom() <= g.controls_y);
                }
            }
            assert!(g.parts[0].right() + 4 <= g.parts[1].x);
        }
    }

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
                for navigation in Navigation::ALL {
                    let mut l = Layout::new(width, height, dpi);
                    l.enable_workspace_navigation(navigation);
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
                    // The entire common header belongs to R2, including space
                    // between its buttons and former calibration/mapping slots.
                    // Check physical pixels at both edge rows, not only centers.
                    for y in [l.px(12), l.px(32), l.px(51)] {
                        for x in 0..width {
                            assert!(!l.sound_open(x, y));
                            assert!(!l.rehearsal_open(x, y));
                            assert!(!l.mapping_hit(x, y));
                            assert!(!l.calibration_open(x, y));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn common_header_keeps_the_old_calibration_entry_only_on_legacy_surfaces() {
        for (width, height) in [(850, 500), (880, 520), (1366, 768), (1920, 1080)] {
            for dpi in [96, 120, 144, 192] {
                let legacy = Layout::new(width, height, dpi);
                let x = legacy.xpx(legacy.w - 241);
                let y = legacy.px(32);
                assert!(legacy.calibration_open(x, y));
                assert!(!legacy.mapping_hit(x, y));
                assert!(!legacy.sound_open(x, y));
                assert!(!legacy.rehearsal_open(x, y));
            }
        }
    }
}
