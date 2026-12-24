//! Native-resolution sidebar; row rectangles are shared with UIA and clicks.
use super::*;
use crate::win::workspace::{self, Page, StudioAction, Tone};
use reflow::Rect;
use workspace::score;

/// Complete paint input for a rail layer; not a screenshot of the window.
/// DPI and fractional scale must participate even at unchanged pixel sizes.
#[derive(PartialEq, Eq)]
pub(super) struct RailFrame {
    geometry: (i32, i32, u32),
    rows: Vec<(workspace::Entry, u8)>,
}

impl RailFrame {
    pub(super) fn capture(layout: &Layout, app: &App) -> Self {
        Self {
            geometry: (layout.w, layout.h, layout.scale.to_bits()),
            rows: workspace::entries(app)
                .into_iter()
                .map(|entry| {
                    let hover = app.motion.rail_value(entry.page);
                    (entry, hover)
                })
                .collect(),
        }
    }
}

impl Layout {
    pub(crate) fn score_bar(&self, app: &App) -> bool {
        self.modern() && self.h >= 620 && score::visible(app)
    }

    fn score_top(&self) -> i32 {
        if self.h < 680 { 149 } else { 170 }
    }

    fn score_actions(&self) -> [(score::Action, Rect); 10] {
        let gap = 6;
        let count = score::Action::ALL.len() as i32;
        let width = (self.w - 96 - (count - 1) * gap) / count;
        std::array::from_fn(|i| {
            (
                score::Action::ALL[i],
                Rect::new(
                    48 + i as i32 * (width + gap),
                    self.score_top() + 9,
                    width,
                    34,
                ),
            )
        })
    }

    // The entire replacement strip owns the pointer, including the gaps.
    // No old hidden score-header target receives a click.
    pub(crate) fn score_header_hit(&self, app: &App, x: i32, y: i32) -> bool {
        if !self.score_bar(app) {
            return false;
        }
        let (x, y) = self.logical_point(x, y);
        Rect::new(32, self.score_top(), self.w - 64, 48).contains(x, y)
    }

    pub(crate) fn score_action_hit(&self, x: i32, y: i32) -> Option<score::Action> {
        let (x, y) = self.logical_point(x, y);
        self.score_actions()
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(action, _)| action)
    }

    pub(crate) fn accessible_score_actions(
        &self,
    ) -> [(score::Action, crate::accessibility::Bounds); 10] {
        self.score_actions()
            .map(|(action, r)| (action, self.accessible_rect(r.x, r.y, r.width, r.height)))
    }

    pub(crate) fn navigation_rect(&self, page: Page) -> Rect {
        let compact = self.w < 180;
        Rect::new(
            8,
            page.y(compact),
            self.w - 16,
            if compact { 36 } else { 42 },
        )
    }

    pub(crate) fn navigation_hit(&self, x: i32, y: i32) -> Option<Page> {
        Page::ALL.into_iter().find(|&page| {
            let r = self.navigation_rect(page);
            (self.px(r.x)..self.px(r.right())).contains(&x)
                && (self.px(r.y)..self.px(r.bottom())).contains(&y)
        })
    }

    pub(crate) fn studio_strip(&self, app: &App) -> bool {
        self.modern() && self.h >= 620 && workspace::studio_action_visible(app)
    }

    pub(super) fn studio_audio_strip(&self, app: &App) -> bool {
        self.studio_strip(app) && StudioAction::is_main(StudioAction::actions(app))
    }

    fn studio_action_rects(&self, actions: &[StudioAction]) -> Vec<(StudioAction, Rect)> {
        let top = self.score_top();
        let left = 48;
        let mut rows = Vec::with_capacity(actions.len());
        let mut append = |actions: &[StudioAction], right: i32, y: i32| {
            let count = actions.len() as i32;
            let width = (right - left - (count - 1) * 8) / count;
            rows.extend(actions.iter().copied().enumerate().map(|(i, action)| {
                (
                    action,
                    Rect::new(left + i as i32 * (width + 8), y, width, 34),
                )
            }));
        };
        if StudioAction::is_main(actions) {
            let (modes, audio) = actions.split_at(StudioAction::MODE_COUNT);
            append(modes, self.w - 48, top + 49);
            // The second strip occupies only the score's left region;
            // the playlist remains the same size and in the same place.
            append(audio, self.quick_panel_left() - 8, top + 89);
        } else {
            append(actions, self.w - 48, top + 49);
        }
        rows
    }

    fn studio_actions(&self, app: &App) -> Vec<(StudioAction, Rect)> {
        self.studio_action_rects(StudioAction::actions(app))
    }

    pub(crate) fn studio_action_hit(&self, app: &App, x: i32, y: i32) -> Option<StudioAction> {
        if !self.studio_strip(app) {
            return None;
        }
        let (x, y) = self.logical_point(x, y);
        self.studio_actions(app)
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(action, _)| action)
    }

    pub(crate) fn accessible_studio_actions(
        &self,
        app: &App,
    ) -> Vec<(StudioAction, crate::accessibility::Bounds)> {
        if !self.studio_strip(app) {
            return Vec::new();
        }
        self.studio_actions(app)
            .into_iter()
            .map(|(action, r)| (action, self.accessible_rect(r.x, r.y, r.width, r.height)))
            .collect()
    }
}

impl Canvas<'_> {
    pub(super) fn workspace_score_actions(&mut self, app: &App) {
        for (action, r) in self.layout.score_actions() {
            let enabled = score::enabled(app, action);
            let active = action == score::Action::Wave && app.workspace_wave.wave()
                || action == score::Action::Keys && app.workspace_wave.keys()
                || action == score::Action::Notes
                    && !app.workspace_wave.wave()
                    && !app.workspace_wave.keys();
            let fill = if enabled && (active || action == score::Action::Save && app.book.dirty()) {
                0x23554d
            } else if enabled {
                0x26334a
            } else {
                0x171d2b
            };
            let fill = if enabled {
                mix(
                    fill,
                    0x375f72,
                    i32::from(app.motion.score_value(action)),
                    100,
                )
            } else {
                fill
            };
            self.smooth_role_round(Role::Button, (r.x, r.y, r.width, r.height), 7, fill);
            self.label(
                (r.x + 3, r.center_y(), r.width - 6),
                if r.width < 90 {
                    action.compact_label()
                } else {
                    action.label()
                },
                12,
                700,
                if enabled { WHITE } else { MUTED },
                1,
            );
            if app.focus == Some(action.focus()) && enabled {
                let outline = self.rect(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
                unsafe { DrawFocusRect(self.dc, &outline) };
            }
        }
    }

    pub(super) fn workspace_studio_actions(&mut self, app: &App) {
        if !self.layout.studio_strip(app) {
            return;
        }
        for (action, r) in self.layout.studio_actions(app) {
            let enabled = workspace::studio_action_enabled(app, action);
            let hover = if enabled {
                i32::from(app.motion.studio_value(action))
            } else {
                0
            };
            self.wash(
                (r.x, r.y, r.width, r.height),
                8,
                mix(0x18333c, 0x2b555e, hover, 100),
                mix(0x242840, 0x3c3c59, hover, 100),
            );
            let label = if action == StudioAction::VocalFile {
                "Файл вокала"
            } else if action == StudioAction::Register {
                "В библиотеку"
            } else if r.width < 152 {
                match action {
                    StudioAction::Automatic => "Авто",
                    StudioAction::Assist => "Полуавто",
                    StudioAction::Chords => "Аккорды",
                    StudioAction::Window => "Окно игры",
                    StudioAction::Vocal => "Акапелла",
                    StudioAction::Output => "Выход",
                    StudioAction::Voice => "Микрофон",
                    StudioAction::GamePlay => "В игре",
                    StudioAction::Lesson => "Обучение",
                    StudioAction::SkillTest => "Проверка",
                    _ => action.label(),
                }
            } else {
                action.label()
            };
            let secondary = workspace::readiness::secondary(app, action);
            self.label(
                (
                    r.x + 4,
                    r.center_y() - if secondary.is_some() { 6 } else { 0 },
                    r.width - 8,
                ),
                label,
                13,
                700,
                if enabled { WHITE } else { MUTED },
                1,
            );
            if let Some(status) = secondary {
                self.label(
                    (r.x + 4, r.center_y() + 9, r.width - 8),
                    status,
                    11,
                    500,
                    MUTED,
                    1,
                );
            }
            if enabled && app.focus == Some(action.focus()) {
                let outline = self.rect(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
                unsafe { DrawFocusRect(self.dc, &outline) };
            }
        }
    }

    pub(super) fn workspace_navigation(&mut self, frame: &RailFrame) {
        let w = self.layout.w;
        let h = self.layout.h;
        self.bar(0, 0, w + 1, h + 1, 0x0c1220);
        self.bar_as(Role::Border, w - 1, 0, 1, h, BORDER);
        self.wash((12, 15, 31, 31), 8, 0x20454c, 0x30294c);
        for i in 0..3 {
            self.smooth_role_round(Role::Accent, (19 + i * 7, 23, 4, 15), 2, CYAN);
        }
        self.label((53, 23, w - 61), "PIANINO", 17, 700, WHITE, 0);
        self.label((54, 39, w - 62), "NEON STUDIO", 10, 600, MUTED, 0);
        let compact = w < 180;
        for (page, name) in [
            (Page::Studio, "МУЗЫКА"),
            (Page::Import, "ИНСТРУМЕНТЫ"),
            (Page::Settings, "СИСТЕМА"),
        ] {
            self.label((14, page.y(compact) - 16, w - 28), name, 10, 600, MUTED, 0);
        }
        for (entry, hover) in &frame.rows {
            let r = self.layout.navigation_rect(entry.page);
            let y = r.y;
            let row = (r.x, r.y, r.width, r.height);
            let hover = i32::from(*hover);
            let color = match entry.tone {
                Tone::Neutral => MUTED,
                Tone::Active => CYAN,
                Tone::Warning => 0xf4c38d,
                Tone::Error => 0xffa0ad,
            };
            if entry.selected {
                if self.palette.decoration() {
                    self.wash(row, 8, 0x1d3944, 0x27243f);
                } else {
                    self.round_as(Role::Selection, row, 8, CYAN);
                }
                self.smooth_role_round(Role::Accent, (r.x, y + 7, 3, r.height - 14), 2, CYAN);
            } else if entry.enabled {
                self.wash(
                    row,
                    8,
                    mix(0x111a2a, 0x1c3a45, hover, 100),
                    mix(0x111a2a, 0x292b49, hover, 100),
                );
            }
            let icon = if entry.selected {
                CYAN
            } else if entry.enabled {
                WHITE
            } else {
                MUTED
            };
            self.rail_icon(entry.page, r.x + 7, y + (r.height - 19) / 2, icon);
            self.smooth_role_round(
                Role::Accent,
                (r.right() - 13, y + r.height - 14, 6, 6),
                3,
                color,
            );
            self.label(
                (39, y + 13, r.width - 38),
                entry.page.label(),
                13,
                700,
                if entry.enabled || entry.selected {
                    WHITE
                } else {
                    MUTED
                },
                0,
            );
            self.label(
                (39, y + if compact { 27 } else { 30 }, r.width - 48),
                &entry.status,
                11,
                500,
                color,
                0,
            );
        }
        self.label(
            (14, h - 18, w - 28),
            "Навигация · Ctrl+Tab",
            10,
            600,
            MUTED,
            0,
        );
    }

    // Stroke coverage is evaluated directly at the physical pixel centres.
    // No glyph bitmap, enlarged raster or downloaded icon asset is used.
    fn rail_icon(&mut self, page: Page, x: i32, y: i32, color: u32) {
        let scale = self.layout.scale;
        let (width, height) = (self.layout.width, self.layout.height);
        let color = self.palette.color(Role::Text, color);
        let bounds = [x, y, x + 19, y + 19].map(|v| (v as f32 * scale).round() as i32);
        let segments = icon_segments(page);
        let pixels = self.bitmap.pixels_mut();
        for py in bounds[1].max(0)..bounds[3].min(height) {
            for px in bounds[0].max(0)..bounds[2].min(width) {
                let p = [
                    (px as f32 + 0.5) / scale - x as f32,
                    (py as f32 + 0.5) / scale - y as f32,
                ];
                let d = segments
                    .iter()
                    .map(|line| distance_to_stroke(p, *line))
                    .fold(f32::INFINITY, f32::min);
                let coverage = ((0.9 - d) * scale + 0.5).clamp(0., 1.);
                let alpha = (coverage * 255.).round() as i32;
                if alpha != 0 {
                    let pixel = &mut pixels[(py * width + px) as usize];
                    *pixel = mix(*pixel, color, alpha, 255);
                }
            }
        }
    }
}

fn distance_to_stroke([x, y]: [f32; 2], [ax, ay, bx, by]: [f32; 4]) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let length = dx * dx + dy * dy;
    let t = if length == 0. {
        0.
    } else {
        ((x - ax) * dx + (y - ay) * dy) / length
    }
    .clamp(0., 1.);
    ((x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2)).sqrt()
}

fn icon_segments(page: Page) -> &'static [[f32; 4]] {
    match page {
        Page::Studio => &[
            [2., 3., 17., 3.],
            [17., 3., 17., 15.],
            [17., 15., 2., 15.],
            [2., 15., 2., 3.],
            [7., 3., 7., 15.],
            [12., 3., 12., 15.],
        ],
        Page::Music => &[
            [3., 3., 3., 16.],
            [7., 3., 7., 16.],
            [11., 3., 11., 16.],
            [14., 4., 17., 16.],
        ],
        Page::Midi => &[
            [2., 4., 17., 4.],
            [2., 9., 12., 9.],
            [2., 14., 8., 14.],
            [15., 9., 15., 17.],
            [15., 17., 11., 17.],
            [15., 9., 18., 10.],
        ],
        Page::Notes => &[
            [3., 2., 12., 2.],
            [12., 2., 16., 6.],
            [16., 6., 16., 17.],
            [16., 17., 3., 17.],
            [3., 17., 3., 2.],
            [12., 2., 12., 6.],
            [12., 6., 16., 6.],
            [6., 9., 13., 9.],
            [6., 13., 13., 13.],
        ],
        Page::Import => &[
            [9., 2., 9., 12.],
            [5., 8., 9., 12.],
            [13., 8., 9., 12.],
            [2., 12., 2., 17.],
            [2., 17., 17., 17.],
            [17., 17., 17., 12.],
        ],
        Page::Recognition => &[
            [2., 8., 2., 11.],
            [6., 4., 6., 15.],
            [10., 2., 10., 17.],
            [14., 6., 14., 13.],
            [18., 8., 18., 11.],
        ],
        Page::Preview => &[
            [2., 10., 2., 7.],
            [2., 7., 5., 3.],
            [5., 3., 13., 3.],
            [13., 3., 17., 7.],
            [17., 7., 17., 10.],
            [2., 10., 5., 10.],
            [5., 10., 5., 16.],
            [5., 16., 2., 16.],
            [2., 16., 2., 10.],
            [17., 10., 14., 10.],
            [14., 10., 14., 16.],
            [14., 16., 17., 16.],
            [17., 16., 17., 10.],
        ],
        Page::Training => &[
            [1., 7., 9., 3.],
            [9., 3., 18., 7.],
            [18., 7., 9., 11.],
            [9., 11., 1., 7.],
            [4., 9., 4., 14.],
            [4., 14., 9., 17.],
            [9., 17., 15., 14.],
            [15., 14., 15., 9.],
        ],
        Page::Overlay => &[
            [2., 3., 17., 3.],
            [17., 3., 17., 13.],
            [17., 13., 2., 13.],
            [2., 13., 2., 3.],
            [9., 13., 9., 17.],
            [5., 17., 13., 17.],
        ],
        Page::Settings => &[
            [2., 4., 17., 4.],
            [2., 9., 17., 9.],
            [2., 14., 17., 14.],
            [6., 2., 6., 6.],
            [13., 7., 13., 11.],
            [8., 12., 8., 16.],
        ],
        Page::Help => &[
            [6., 2., 13., 2.],
            [13., 2., 17., 6.],
            [17., 6., 17., 13.],
            [17., 13., 13., 17.],
            [13., 17., 6., 17.],
            [6., 17., 2., 13.],
            [2., 13., 2., 6.],
            [2., 6., 6., 2.],
            [9., 8., 9., 13.],
            [9., 5., 9., 5.],
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rail_key_changes_for_geometry_semantics_and_motion() {
        let entry = workspace::Entry {
            page: Page::Studio,
            status: "Готово".into(),
            tone: Tone::Neutral,
            selected: true,
            enabled: false,
            listening: false,
        };
        let frame = |geometry, entry, hover| RailFrame {
            geometry,
            rows: vec![(entry, hover)],
        };
        let geometry = (188, 810, 1f32.to_bits());
        let original = frame(geometry, entry.clone(), 0);
        assert!(original == frame(geometry, entry.clone(), 0));
        assert!(original != frame((188, 810, 1.25f32.to_bits()), entry.clone(), 0));
        assert!(original != frame(geometry, entry.clone(), 50));
        let mut changed = entry.clone();
        changed.status = "Воспроизведение".into();
        changed.tone = Tone::Active;
        assert!(original != frame(geometry, changed, 0));
        let mut changed = entry;
        changed.enabled = true;
        assert!(original != frame(geometry, changed, 0));
    }

    #[test]
    fn vector_icons_are_distinct_bounded_and_have_valid_coverage() {
        for (i, page) in Page::ALL.into_iter().enumerate() {
            let lines = icon_segments(page);
            assert!(!lines.is_empty());
            assert!(lines.iter().flatten().all(|v| (0.0..=19.0).contains(v)));
            assert!(
                Page::ALL[i + 1..]
                    .iter()
                    .all(|&p| icon_segments(p) != lines)
            );
        }
        assert_eq!(distance_to_stroke([5., 5.], [2., 5., 8., 5.]), 0.);
        assert_eq!(distance_to_stroke([5., 7.], [2., 5., 8., 5.]), 2.);
    }
    #[test]
    fn score_toolbar_is_disjoint_from_modes_at_supported_scales() {
        for (w, h) in [
            (850, 500),
            (880, 520),
            (1280, 720),
            (1440, 810),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 192, 240] {
                let l = Layout::workspace(w, h, dpi);
                let actions = l.score_actions();
                for (i, (action, r)) in actions.iter().enumerate() {
                    assert!(r.width >= 70 && r.right() <= l.w - 32);
                    assert!(r.bottom() < l.score_top() + 49);
                    assert_eq!(
                        l.score_action_hit(l.px(r.x + r.width / 2), l.px(r.center_y())),
                        Some(*action)
                    );
                    assert!(
                        actions[i + 1..]
                            .iter()
                            .all(|(_, other)| r.right() <= other.x)
                    );
                }
            }
        }
    }

    #[test]
    fn direct_audio_strip_keeps_playlist_and_score_time_labels_clear() {
        for (w, h) in [
            (850, 500),
            (880, 520),
            (1280, 720),
            (1440, 810),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 192, 240] {
                let l = Layout::workspace(w, h, dpi);
                let rows = l.studio_action_rects(&StudioAction::MAIN);
                assert_eq!(rows.len(), StudioAction::MAIN.len());
                let unlinked = l.studio_action_rects(&StudioAction::UNLINKED);
                assert_eq!(unlinked.len(), rows.len());
                for ((linked_action, linked_rect), (unlinked_action, unlinked_rect)) in
                    rows.iter().zip(&unlinked)
                {
                    assert_eq!(linked_rect, unlinked_rect);
                    if *linked_action == StudioAction::VocalFile {
                        assert_eq!(*unlinked_action, StudioAction::Register);
                    } else {
                        assert_eq!(linked_action, unlinked_action);
                    }
                }
                for (i, (_, r)) in rows.iter().enumerate() {
                    assert!(r.width >= 90 && r.right() <= l.w - 32);
                    if i >= StudioAction::MODE_COUNT {
                        assert!(r.right() <= l.quick_panel_left() - 8);
                        assert!(r.bottom() <= l.score_top() + 123);
                    }
                    assert!(rows[i + 1..].iter().all(|(_, other)| {
                        r.right() <= other.x
                            || other.right() <= r.x
                            || r.bottom() <= other.y
                            || other.bottom() <= r.y
                    }));
                }
                let compact = l.h < 680;
                let roll_start = l.score_top() + 152;
                let roll_end = l.h - 153 - if compact { 76 } else { 96 } - 19;
                assert!(roll_end - roll_start >= 60);
                assert!(l.score_top() + 123 < roll_start - 16);
            }
        }
    }

    #[test]
    fn wide_layout_keeps_content_and_navigation_disjoint_at_real_dpi() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 600),
            (1280, 720),
            (1440, 810),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::workspace(width, height, dpi);
                assert!(layout.w >= 850 && layout.h >= 620);
                assert!(layout.sidebar_px() > 0);
                assert_eq!(layout.width + layout.sidebar_px(), width);
                assert_eq!(
                    layout.accessible_rect(0, 0, 10, 10).x,
                    layout.sidebar_px() as f64
                );
                let rail = layout.sidebar_layout();
                for page in Page::ALL {
                    let r = rail.navigation_rect(page);
                    let bounds = rail.accessible_rect(r.x, r.y, r.width, r.height);
                    assert_eq!(
                        rail.navigation_hit(rail.px(r.x + r.width / 2), rail.px(r.center_y())),
                        Some(page)
                    );
                    assert!(r.bottom() <= rail.h - 28);
                    assert!(
                        bounds.x >= 0.0 && bounds.x + bounds.width <= layout.sidebar_px() as f64
                    );
                    assert!(bounds.y + bounds.height <= height as f64);
                }
            }
        }
        assert_eq!(Layout::workspace(840, 490, 96).sidebar_px(), 0);
    }
}
