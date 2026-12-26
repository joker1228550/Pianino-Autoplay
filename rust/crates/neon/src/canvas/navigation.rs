//! R2 shell: named rail, explicit modes and a separate local/game destination.
use super::*;
use pianino_neon::studio_navigation::{Action, Geometry, SettingsPage};

impl Layout {
    pub(super) fn hub_geometry(&self) -> Geometry {
        if self.workspace {
            Geometry::embedded(self.w, self.h)
        } else {
            Geometry::new(self.w, self.h)
        }
    }
    pub(super) fn studio_offset(&self) -> i32 {
        if self.r2 {
            Geometry::new(self.w, self.h).rail
        } else {
            0
        }
    }
    pub(super) fn studio_top(&self) -> i32 {
        match (self.r2, self.h < 680) {
            (true, true) => 174,
            (true, false) => 195,
            (false, true) => 149,
            (false, false) => 170,
        }
    }
    pub(super) fn studio_phase_width(&self) -> i32 {
        if self.r2 && self.w < 1050 { 106 } else { 194 }
    }
    pub(crate) fn navigation_controls(
        &self,
        app: &App,
    ) -> Vec<(Action, crate::accessibility::Bounds)> {
        // The compact navigation drawer owns the body while it is open.
        // Sharing this list keeps hidden hub cards out of pointer routing,
        // keyboard traversal and UI Automation together.
        if self.workspace_drawer_open(app) {
            return Vec::new();
        }
        let g = self.hub_geometry();
        let mut controls = if self.workspace {
            Vec::new()
        } else {
            g.sections().to_vec()
        };
        if app.import_page {
            controls.extend(g.imports());
        } else if let Some(page) = app.settings_page {
            controls.extend(g.settings(page));
        } else if app.learning_page {
            controls.extend(g.learning());
        } else if !app.book.is_home() {
            controls.extend(g.modes());
            controls.extend(g.main_learning());
        }
        controls
            .into_iter()
            .map(|(a, r)| (a, self.accessible_rect(r.x, r.y, r.width, r.height)))
            .collect()
    }
    pub(crate) fn navigation_hit(&self, app: &App, x: i32, y: i32) -> Option<Action> {
        self.navigation_controls(app)
            .into_iter()
            .find(|(_, r)| {
                x as f64 >= r.x
                    && (x as f64) < r.x + r.width
                    && y as f64 >= r.y
                    && (y as f64) < r.y + r.height
            })
            .map(|(a, _)| a)
    }
}

impl Canvas<'_> {
    fn navigation_button(&mut self, app: &App, action: Action, r: reflow::Rect, index: usize) {
        use crate::win::navigation;
        let selected = navigation::selected(app, action);
        let enabled = navigation::enabled(app, action);
        if app.focus == Some(navigation::FOCUS_BASE + index) {
            self.round(r.x - 2, r.y - 2, r.width + 4, r.height + 4, 10, WHITE);
        }
        self.round_as(
            if selected {
                Role::Selection
            } else {
                Role::Button
            },
            (r.x, r.y, r.width, r.height),
            8,
            if selected { 0x23534f } else { 0x171a30 },
        );
        if selected {
            self.round(r.x, r.y + 6, 3, r.height - 12, 2, CYAN);
        }
        self.label_as(
            if enabled {
                Role::ButtonText
            } else {
                Role::DisabledText
            },
            (r.x + 8, r.center_y(), r.width - 16),
            action.label(),
            (
                if self.layout.w < 1050 { 12 } else { 14 },
                if selected { 700 } else { 600 },
            ),
            if selected {
                CYAN
            } else if enabled {
                WHITE
            } else {
                MUTED
            },
            1,
        );
    }
    pub(super) fn settings(&mut self, app: &App, page: SettingsPage) {
        let g = self.layout.hub_geometry();
        let left = g.left() + 26;
        self.label(
            (left, 100, g.width - left - 38),
            match page {
                SettingsPage::General => "Настройки",
                SettingsPage::Execution => "Настройки · Исполнение",
            },
            26,
            700,
            WHITE,
            0,
        );
        self.label(
            (left, 132, g.width - left - 38),
            "Выберите раздел. Изменения применяются после сохранения.",
            13,
            500,
            MUTED,
            0,
        );
        for (i, (action, rect)) in g.settings(page).into_iter().enumerate() {
            let Action::Setting(setting) = action else {
                continue;
            };
            let enabled = crate::win::navigation::enabled(app, action);
            let focused = app.focus
                == Some(
                    crate::win::navigation::FOCUS_BASE
                        + if self.layout.workspace { i } else { 8 + i },
                );
            if focused {
                self.round(
                    rect.x - 2,
                    rect.y - 2,
                    rect.width + 4,
                    rect.height + 4,
                    10,
                    WHITE,
                );
            }
            self.round_as(
                Role::Button,
                (rect.x, rect.y, rect.width, rect.height),
                8,
                0x171a30,
            );
            self.label_as(
                if enabled {
                    Role::ButtonText
                } else {
                    Role::DisabledText
                },
                (rect.x + 12, rect.y + 20, rect.width - 24),
                setting.label(),
                (14, 700),
                if enabled { WHITE } else { MUTED },
                0,
            );
            self.label_as(
                if enabled {
                    Role::Text
                } else {
                    Role::DisabledText
                },
                (
                    rect.x + 12,
                    rect.y + if rect.height < 70 { 43 } else { 49 },
                    rect.width - 24,
                ),
                setting.description(),
                (12, 500),
                MUTED,
                0,
            );
        }
        let status = g.settings_status();
        self.label(
            (status.x, status.center_y(), status.width),
            app.hud_error
                .as_deref()
                .unwrap_or_else(|| crate::win::navigation::settings_status(app)),
            12,
            500,
            MUTED,
            0,
        );
    }

    pub(super) fn import_hub(&mut self, app: &App) {
        let g = self.layout.hub_geometry();
        let left = g.left() + 26;
        self.label(
            (left, 100, g.width - left - 38),
            "Импорт · Файлы и папки",
            26,
            700,
            WHITE,
            0,
        );
        let status = g.import_status();
        self.label(
            (status.x, status.center_y(), status.width),
            app.hud_error
                .as_deref()
                .unwrap_or_else(|| crate::win::navigation::import_status(app)),
            12,
            500,
            MUTED,
            0,
        );
        for (index, (action, rect)) in g.imports().into_iter().enumerate() {
            let Action::Import(entry) = action else {
                continue;
            };
            if index >= 9 {
                self.navigation_button(
                    app,
                    action,
                    rect,
                    if self.layout.workspace {
                        index
                    } else {
                        8 + index
                    },
                );
                continue;
            }
            let enabled = crate::win::navigation::enabled(app, action);
            if app.focus
                == Some(
                    crate::win::navigation::FOCUS_BASE
                        + if self.layout.workspace {
                            index
                        } else {
                            8 + index
                        },
                )
            {
                self.round(
                    rect.x - 2,
                    rect.y - 2,
                    rect.width + 4,
                    rect.height + 4,
                    10,
                    WHITE,
                );
            }
            self.round_as(
                Role::Button,
                (rect.x, rect.y, rect.width, rect.height),
                8,
                0x171a30,
            );
            self.label_as(
                if enabled {
                    Role::ButtonText
                } else {
                    Role::DisabledText
                },
                (rect.x + 12, rect.y + 17, rect.width - 24),
                entry.label(),
                (14, 700),
                if enabled { WHITE } else { MUTED },
                0,
            );
            self.label_as(
                if enabled {
                    Role::Text
                } else {
                    Role::DisabledText
                },
                (
                    rect.x + 12,
                    rect.y + if rect.height < 60 { 38 } else { 46 },
                    rect.width - 24,
                ),
                entry.description(),
                (11, 500),
                MUTED,
                0,
            );
        }
    }
}
