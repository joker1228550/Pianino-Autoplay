//! Actual native R2 root. Geometry is shared with pointer input and UIA; all
//! notes, cursor positions, library titles and ownership come from live data.
use super::*;
use crate::studio_shell::{Action, Geometry, Page};

impl Layout {
    pub(crate) fn r2_geometry(&self, app: &App) -> Geometry {
        Geometry::new(self.w, self.h, app.shell.page, app.book.is_home())
    }
    pub(crate) fn accessible_r2(&self, r: reflow::Rect) -> crate::accessibility::Bounds {
        self.accessible_rect(r.x, r.y, r.width, r.height)
    }
}

impl Canvas<'_> {
    fn r2_button(&mut self, app: &App, action: Action, r: reflow::Rect) {
        let selected = match action {
            Action::Studio => app.shell.page == Page::Studio,
            Action::Learning => app.shell.page == Page::Learning,
            Action::Mode(mode) => crate::win::r2::effective_mode(app) == mode,
            Action::Destination(destination) => app.shell.destination == destination,
            _ => false,
        };
        let enabled = crate::win::r2::enabled(app, action);
        let focus = app.shell.focus == Some(action);
        let hot = app.shell.hover == Some(action);
        self.round_as(
            Role::Button,
            (r.x, r.y, r.width, r.height),
            10,
            if focus {
                WHITE
            } else if selected {
                CYAN
            } else if hot && enabled {
                PURPLE
            } else {
                BORDER
            },
        );
        self.round_as(
            if selected {
                Role::Selection
            } else {
                Role::Surface
            },
            (r.x + 1, r.y + 1, r.width - 2, r.height - 2),
            9,
            if selected { 0x15444d } else { 0x161a30 },
        );
        let ink = if selected {
            CYAN
        } else if enabled {
            WHITE
        } else {
            MUTED
        };
        let size = if matches!(action, Action::Mode(_)) {
            15
        } else {
            13
        };
        let label = action.label();
        if self.measured(label, size, 600, r.y) <= r.width - 12 {
            self.label_as(
                Role::ButtonText,
                (r.x + 6, r.center_y(), r.width - 12),
                label,
                (size, 600),
                ink,
                1,
            );
        } else {
            let lines = reflow::wrap(label, r.width - 12, |text| {
                self.measured(text, 12, 600, r.y)
            });
            let count = lines.len().min(2) as i32;
            for (i, line) in lines.into_iter().take(2).enumerate() {
                self.label_as(
                    Role::ButtonText,
                    (
                        r.x + 6,
                        r.center_y() - (count - 1) * 7 + i as i32 * 14,
                        r.width - 12,
                    ),
                    &line,
                    (12, 600),
                    ink,
                    1,
                );
            }
        }
    }

    pub(super) fn r2(&mut self, app: &App) {
        let (w, h) = (self.layout.w, self.layout.h);
        let g = self.layout.r2_geometry(app);
        self.bar(0, 0, w + 1, h + 1, BG);
        self.bar(0, 63, w, 1, BORDER);
        self.brand("Pianino Studio");
        self.bar(g.rail.right(), 64, 1, h - 64, BORDER);
        for (action, r) in &g.controls {
            if *action != Action::Notifications {
                self.r2_button(app, *action, *r);
            }
        }
        let title = crate::win::r2::title(app);
        self.label(
            (g.title.x, g.title.center_y(), g.title.width),
            title,
            if w < 1100 { 22 } else { 28 },
            700,
            WHITE,
            0,
        );
        let subtitle = crate::win::r2::subtitle(app);
        self.label(
            (g.title.x, 116, w - g.title.x - 24),
            &subtitle,
            13,
            500,
            MUTED,
            0,
        );
        if app.shell.page == Page::Learning || app.book.is_home() {
            self.r2_landing(app, &g);
            if !app.book.is_home() {
                self.transport(app);
            }
            return;
        }
        let context = crate::win::r2::context(app);
        self.label(
            (g.context.x, g.context.center_y(), g.context.width),
            &context,
            12,
            500,
            MUTED,
            0,
        );
        self.r2_score(app, &g);
        self.transport(app);
        if crate::win::music::quick::visible(app) {
            self.quick_music(app);
        } else {
            self.r2_retained_library(app, &g);
        }
    }

    fn r2_landing(&mut self, app: &App, g: &Geometry) {
        let text = crate::win::r2::landing_help(app);
        let bottom = crate::win::r2::landing_bottom(g);
        self.label(
            (g.title.x, bottom + 30, self.layout.w - g.title.x - 24),
            text,
            13,
            500,
            MUTED,
            0,
        );
        let note = crate::win::r2::landing_status(app);
        self.label(
            (g.title.x, bottom + 57, self.layout.w - g.title.x - 24),
            note,
            13,
            500,
            CYAN,
            0,
        );
    }

    fn r2_score(&mut self, app: &App, g: &Geometry) {
        let r = g.score;
        let x0 = r.x + 30;
        let x1 = r.right() - 8;
        let low = (i32::from(app.chart.low) - 3).max(0);
        let high = (i32::from(app.chart.high) + 3).max(low + 12);
        let (start, stop) = keys::studio_window(app.frame, app.duration);
        let xf = |frame: u64| {
            x0 + ((frame.saturating_sub(start).min(stop - start) as u128 * (x1 - x0) as u128)
                / (stop - start).max(1) as u128) as i32
        };
        let grid_top = r.y + 17;
        let grid_height = (r.height - 17).max(1);
        let yp = |pitch: i32| r.bottom() - (pitch - low) * grid_height / (high - low);
        self.round_as(
            Role::Surface,
            (r.x - 2, r.y - 3, r.width + 4, r.height + 8),
            10,
            0x101329,
        );
        for i in 0..=4 {
            let frame = start + (stop - start) * i / 4;
            let x = xf(frame);
            self.bar(x, grid_top, 1, grid_height, 0x292d49);
            self.label((x - 25, r.y + 6, 50), &mmss(frame), 10, 500, MUTED, 1);
        }
        for pitch in (low..=high).filter(|p| p % 12 == 0) {
            let y = yp(pitch);
            self.bar(x0, y, x1 - x0, 1, 0x292d49);
            self.label(
                (r.x, y, 28),
                &format!("C{}", pitch / 12 - 1),
                11,
                500,
                MUTED,
                0,
            );
        }
        let mut lit = [0u32; 128];
        for note in app.chart.visible(start, stop) {
            let x = xf(note.start);
            let width = (xf(note.end) - x).max(2).min(x1 - x);
            if width <= 0 {
                continue;
            }
            let color = if app.practice.is_some() {
                if note.voice == 0 { CYAN } else { PURPLE }
            } else if note.voice % 2 == 0 {
                CYAN
            } else {
                PURPLE
            };
            let live = note.start <= app.frame
                && app.frame < note.end
                && matches!(app.state, Phase::Playing | Phase::Paused);
            if live && (app.practice.is_none() || note.voice != 0) {
                lit[usize::from(note.pitch)] = color;
            }
            let height = (r.height / (high - low)).clamp(3, 7);
            self.round_as(
                Role::Accent,
                (x, yp(i32::from(note.pitch)) - height / 2, width, height),
                3,
                if live { WHITE } else { color },
            );
        }
        let at = xf(app.frame);
        self.bar(at, grid_top, 1, grid_height, CYAN);
        self.played(app, &mut lit);
        let keyboard = Keyboard::new(
            app.chart.low,
            app.chart.high,
            g.keyboard.x,
            g.keyboard.width,
        );
        self.keyboard(keyboard, &lit, g.keyboard.y, g.keyboard.bottom());
        if app.practice.is_some() {
            self.legends(
                keyboard,
                g.keyboard.y,
                g.keyboard.bottom(),
                app.keyboard,
                &lit,
            );
        }
    }

    fn r2_retained_library(&mut self, app: &App, g: &Geometry) {
        let r = g.library;
        self.round_as(Role::Surface, (r.x, r.y, r.width, r.height), 12, 0x0d1223);
        self.label(
            (r.x + 12, r.y + 18, r.width - 24),
            "Композиции",
            15,
            700,
            WHITE,
            0,
        );
        let count = ((r.height - 70).max(0) / 26) as usize;
        for row in 0..count {
            if let Some(song) = app
                .quick_music
                .item(app.quick_music.page_start(count) + row)
            {
                self.label(
                    (r.x + 12, r.y + 48 + row as i32 * 26, r.width - 24),
                    &song.title,
                    12,
                    500,
                    MUTED,
                    0,
                );
            }
        }
        self.label(
            (r.x + 10, r.bottom() - 14, r.width - 20),
            "Каталог — в автоматическом режиме",
            10,
            500,
            MUTED,
            0,
        );
    }
}
