//! Native import landing. Every visible action has a real owner and shared
//! pointer/UIA geometry; no fake search result or progress value.
use super::*;
use crate::win::workspace::import_page::{self, Action};

impl Layout {
    fn workspace_import_areas(&self, focus: Action) -> Vec<(Action, reflow::Rect)> {
        let left = 32;
        let width = (self.w - 80) / 2;
        let actions = focus.actions();
        let rows = actions.len().div_ceil(2) as i32;
        // Reserve the fixed footer at every supported Workspace size.
        let height = ((self.h - 294 - (rows - 1) * 10) / rows).clamp(42, 78);
        (0..actions.len())
            .map(|i| {
                let column = (i % 2) as i32;
                let row = (i / 2) as i32;
                (
                    actions[i],
                    reflow::Rect::new(
                        left + column * (width + 16),
                        138 + row * (height + 10),
                        width,
                        height,
                    ),
                )
            })
            .collect()
    }
    pub(crate) fn workspace_import_hit(&self, focus: Action, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        self.workspace_import_areas(focus)
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(a, _)| a)
    }
    pub(crate) fn accessible_workspace_import(
        &self,
        focus: Action,
    ) -> Vec<(Action, crate::accessibility::Bounds)> {
        self.workspace_import_areas(focus)
            .into_iter()
            .map(|(a, r)| (a, self.accessible_rect(r.x, r.y, r.width, r.height)))
            .collect()
    }
}
impl Canvas<'_> {
    pub(super) fn workspace_import(&mut self, app: &App) {
        let (w, h) = (self.layout.w, self.layout.h);
        let Some(focus) = app.workspace_import else {
            return;
        };
        self.label((298, 32, w - 330), focus.page().label(), 17, 700, WHITE, 0);
        self.label((32, 92, w - 64), focus.heading(), 24, 700, WHITE, 0);
        self.label((32, 116, w - 64), focus.introduction(), 13, 600, MUTED, 0);
        for (action, r) in self.layout.workspace_import_areas(focus) {
            let enabled = import_page::available(app, action);
            let focused = app.focus.is_none() && app.workspace_import == Some(action);
            self.panel(
                r.x,
                r.y,
                r.width,
                r.height,
                if focused {
                    CYAN
                } else if enabled {
                    mix(
                        PURPLE,
                        CYAN,
                        i32::from(app.motion.landing_value(action)),
                        100,
                    )
                } else {
                    PURPLE
                },
            );
            if focused {
                self.smooth_role_round(
                    Role::Accent,
                    (r.x + 6, r.y + 10, 3, r.height - 20),
                    2,
                    CYAN,
                );
            }
            self.label(
                (r.x + 17, r.y + 17, r.width - 34),
                action.live_label(app),
                15,
                700,
                if enabled { WHITE } else { MUTED },
                0,
            );
            self.label(
                (r.x + 17, r.y + 37, r.width - 34),
                action.live_description(app),
                12,
                500,
                MUTED,
                0,
            );
        }
        if crate::win::workspace::landing_transport(app) {
            self.bar(32, h - 156, w - 64, 1, 0x303650);
            self.label((35, h - 139, w - 70), &app.title, 14, 700, WHITE, 0);
            self.transport(app);
        }
        self.label(
            (32, h - 24, w - 64),
            app.hud_error
                .as_deref()
                .unwrap_or("Tab — выбор · Enter — открыть · Esc — в студию"),
            12,
            600,
            MUTED,
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_landing_rectangles_are_distinct_and_inside_workspace() {
        for (w, h) in [(850, 500), (1280, 720), (1440, 810), (1920, 1080)] {
            for dpi in [96, 120, 144, 192] {
                let l = Layout::workspace(w, h, dpi);
                for focus in [
                    Action::MidiFile,
                    Action::Sound,
                    Action::Assist,
                    Action::Instructions,
                    Action::RecognitionQueue,
                    Action::OverlayEdit,
                ] {
                    let areas = l.workspace_import_areas(focus);
                    assert_eq!(areas.len(), focus.actions().len());
                    for (i, (a, r)) in areas.iter().enumerate() {
                        assert!(
                            r.x >= 0 && r.y >= 64 && r.right() <= l.w && r.bottom() <= l.h - 156
                        );
                        assert_eq!(
                            l.workspace_import_hit(
                                focus,
                                l.px(r.x + r.width / 2),
                                l.px(r.center_y())
                            ),
                            Some(*a)
                        );
                        assert!(areas[i + 1..].iter().all(|(_, other)| r.right() <= other.x
                            || other.right() <= r.x
                            || r.bottom() <= other.y
                            || other.bottom() <= r.y));
                    }
                }
            }
        }
    }
}
