//! Shared logical geometry for paint and real pointer targets.
use super::*;
use crate::win::music::quick::{self, Command};
use reflow::Rect;

const ROW: i32 = 26;

struct Quick {
    panel: Rect,
    actions: [(Command, Rect); 4],
    more: [(Command, Rect); 5],
    rows_at: i32,
    rows_left: i32,
    rows_width: i32,
    row_count: usize,
}
impl Quick {
    fn new(l: &Layout) -> Self {
        let width = if l.w < 1050 { 210 } else { 242 };
        let x = l.w - 32 - width;
        let y = if l.h < 680 { 199 } else { 220 };
        let bottom = l.h - 164;
        let rows_at = y + 60;
        let menu_step = ((bottom - y - 52) / 5).clamp(16, 20);
        Self {
            panel: Rect::new(x, y, width, bottom - y),
            actions: [
                (Command::Open, Rect::new(x + 9, y + 30, width - 113, 24)),
                (Command::Import, Rect::new(x + width - 100, y + 30, 28, 24)),
                (Command::Favorite, Rect::new(x + width - 68, y + 30, 28, 24)),
                (Command::More, Rect::new(x + width - 36, y + 30, 27, 24)),
            ],
            more: std::array::from_fn(|i| {
                let action = quick::MENU[i];
                (
                    action,
                    Rect::new(x + 9, y + 30 + i as i32 * menu_step, width - 18, menu_step),
                )
            }),
            rows_at,
            rows_left: x + 9,
            rows_width: width - 21,
            row_count: ((bottom - rows_at - 20).max(0) / ROW) as usize,
        }
    }
    fn row(&self, index: usize) -> Rect {
        Rect::new(
            self.rows_left,
            self.rows_at + index as i32 * ROW,
            self.rows_width,
            ROW - 2,
        )
    }
}
impl Layout {
    pub(super) fn quick_score_right(&self, app: &App) -> i32 {
        if quick::visible(app) {
            Quick::new(self).panel.x + 43
        } else {
            self.w
        }
    }

    pub(crate) fn quick_count(&self, app: &App) -> usize {
        if quick::visible(app) {
            Quick::new(self).row_count
        } else {
            0
        }
    }

    pub(crate) fn accessible_seek(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(92, self.h - 131, self.w - 184, 29)
    }

    pub(crate) fn accessible_compact_panel(&self) -> crate::accessibility::Bounds {
        let r = Quick::new(self).panel;
        self.accessible_rect(r.x, r.y, r.width, r.height)
    }

    pub(crate) fn accessible_compact_actions(
        &self,
        app: &App,
    ) -> Vec<(Command, crate::accessibility::Bounds)> {
        let q = Quick::new(self);
        let actions: &[(Command, Rect)] = if app.quick_music.more {
            &q.more
        } else {
            &q.actions
        };
        actions.iter().map(|&(cmd, r)| {
            (cmd, self.accessible_rect(r.x, r.y, r.width, r.height))
        }).collect()
    }

    pub(crate) fn accessible_compact_row(
        &self,
        app: &App,
        index: usize,
    ) -> crate::accessibility::Bounds {
        let q = Quick::new(self);
        let first = app.quick_music.page_start(q.row_count);
        if !(first..first + q.row_count).contains(&index) {
            return self.accessible_rect(0, 0, 0, 0);
        }
        let r = q.row(index - first);
        self.accessible_rect(r.x, r.y, r.width, r.height)
    }

    pub(crate) fn compact_music_hit(&self, app: &App, x: i32, y: i32) -> Option<Command> {
        if !quick::visible(app) {
            return None;
        }
        let l = Quick::new(self);
        let (x, y) = self.logical_point(x, y);
        if !l.panel.contains(x, y) {
            return None;
        }
        let p = &app.quick_music;
        if p.more {
            return Some(
                l.more.iter()
                    .find(|(_, r)| r.contains(x, y))
                    .map_or(Command::Dismiss, |(cmd, _)| *cmd),
            );
        }
        if let Some((cmd, _)) = l.actions.iter().find(|(_, r)| r.contains(x, y)) {
            return Some(*cmd);
        }
        let n = p.page_start(l.row_count);
        (0..l.row_count)
            .find(|i| n + i < p.len() && l.row(*i).contains(x, y))
            .map_or(Some(Command::Scroll), |i| Some(Command::Row(n + i)))
    }
}

impl Canvas<'_> {
    pub(super) fn quick_music(&mut self, app: &App) {
        if !quick::visible(app) {
            return;
        }
        let l = Quick::new(self.layout);
        let p = &app.quick_music;
        let Rect {
            x,
            y,
            width,
            height,
        } = l.panel;
        self.round_as(Role::Surface, (x, y, width, height), 12, 0x0d1223);
        self.round_as(Role::Button, (x + 8, y + 8, 3, 14), 1, CYAN);
        self.label(
            (x + 17, y + 16, width - 52),
            if p.query.is_empty() {
                "Композиции"
            } else {
                &p.query
            },
            15,
            700,
            WHITE,
            0,
        );
        self.label(
            (x + width - 56, y + 16, 46),
            &p.len().to_string(),
            12,
            600,
            MUTED,
            2,
        );
        let open_label = if p.needs_update() {
            "Обновить"
        } else {
            "Открыть"
        };
        for (cmd, r) in l.actions {
            let enabled = p.enabled(cmd, app.loading.active());
            let (label, main) = match cmd {
                Command::Open => (open_label, true),
                Command::Import => ("+  MIDI", false),
                Command::Favorite => (
                    if p.selected_song().is_some_and(|s| s.favorite) {
                        "★"
                    } else {
                        "☆"
                    },
                    false,
                ),
                _ => ("···", false),
            };
            // The narrow import target uses a single +; the empty-list hint explains what it adds.
            let label = if cmd == Command::Import { "+" } else { label };
            self.round_as(
                if main && enabled {
                    Role::Selection
                } else {
                    Role::Button
                },
                (r.x, r.y, r.width, r.height),
                6,
                if main && enabled { 0x21434e } else { 0x1a2237 },
            );
            self.label_as(
                if enabled {
                    Role::ButtonText
                } else {
                    Role::DisabledText
                },
                (r.x + 2, r.center_y(), r.width - 4),
                label,
                (13, 700),
                if enabled {
                    if main { CYAN } else { WHITE }
                } else {
                    MUTED
                },
                1,
            );
        }
        let first = p.page_start(l.row_count);
        for i in 0..l.row_count {
            let Some(song) = p.item(first + i) else {
                break;
            };
            let row = l.row(i);
            let selected = Some(song.id) == p.selected;
            let playing = app.music_link.is_some_and(|(id, _)| id == song.id);
            if selected || playing {
                self.round_as(
                    Role::Selection,
                    (row.x, row.y, row.width, row.height),
                    6,
                    if selected { 0x20364b } else { 0x19283d },
                );
            }
            if playing || selected {
                self.round_as(
                    Role::Button,
                    (row.x, row.y + 4, 2, row.height - 8),
                    2,
                    if playing { CYAN } else { PURPLE },
                );
            }
            self.label(
                (row.x + 9, row.center_y(), row.width - 28),
                &song.title,
                13,
                if playing { 700 } else { 600 },
                WHITE,
                0,
            );
            if song.favorite {
                self.label(
                    (row.right() - 20, row.center_y(), 18),
                    "★",
                    12,
                    500,
                    0xf4bc83,
                    1,
                );
            }
            if selected && app.focus == Some(quick::FOCUS) {
                let outline = self.rect(row.x + 1, row.y, row.width - 2, row.height);
                unsafe {
                    DrawFocusRect(self.dc, &outline);
                }
            }
        }
        if p.len() == 0 {
            self.label(
                (x + 10, l.rows_at + 11, width - 20),
                if p.query.is_empty() {
                    "Нажмите +, чтобы добавить MIDI"
                } else {
                    "Ничего не найдено"
                },
                12,
                600,
                MUTED,
                0,
            );
        }
        if p.len() > l.row_count && l.row_count > 0 {
            let span = l.row_count as i32 * ROW - 2;
            let track = (span * l.row_count as i32 / p.len() as i32).max(8);
            let offset =
                (span - track) * first as i32 / p.len().saturating_sub(l.row_count).max(1) as i32;
            self.round(x + width - 7, l.rows_at, 2, span, 1, 0x273149);
            self.round(x + width - 7, l.rows_at + offset, 2, track, 1, 0x607994);
        }
        let fallback = if app.loading.active() {
            "Открываем…"
        } else {
            "Двойной щелчок · меню: клавиша ≡"
        };
        let text = if p.message.is_empty() {
            fallback
        } else {
            &p.message
        };
        self.label(
            (x + 9, y + height - 10, width - 18),
            text,
            11,
            600,
            if p.error { 0xffa6ac } else { MUTED },
            0,
        );
        if p.more {
            self.round_as(
                Role::Surface,
                (x + 7, y + 28, width - 14, height - 46),
                8,
                0x222942,
            );
            for (index, (cmd, r)) in l.more.into_iter().enumerate() {
                let enabled = p.enabled(cmd, app.loading.active());
                if p.menu_cursor == index {
                    self.round_as(
                        Role::Selection,
                        (r.x, r.y, r.width, r.height),
                        4,
                        0x31445e,
                    );
                }
                self.label(
                    (r.x + 8, r.center_y(), r.width - 16),
                    p.label(cmd),
                    (r.height - 4).min(13),
                    600,
                    if enabled { WHITE } else { MUTED },
                    0,
                );
            }
        }
        if p.searching {
            self.round_as(Role::Surface, (x + 7, y + 28, width - 14, 28), 6, 0x222942);
            self.label(
                (x + 14, y + 42, width - 28),
                if p.query.is_empty() {
                    "Введите название"
                } else {
                    &p.query
                },
                12,
                700,
                WHITE,
                0,
            );
        }
        if let Some(name) = &p.rename {
            self.round_as(Role::Surface, (x + 7, y + 29, width - 14, 73), 8, 0x222942);
            self.label((x + 16, y + 43, width - 32), "Название", 12, 700, WHITE, 0);
            self.round_as(
                Role::Background,
                (x + 13, y + 54, width - 26, 24),
                5,
                0x101729,
            );
            self.label((x + 18, y + 66, width - 36), name, 13, 600, WHITE, 0);
            self.label(
                (x + 16, y + 91, width - 32),
                "Enter — сохранить · Esc — отменить",
                11,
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

    #[test]
    fn compact_menu_stays_inside_panel_at_supported_scales() {
        for (w, h, dpi) in [(850, 500, 96), (880, 520, 96), (1063, 625, 120), (1600, 900, 144)] {
            let l = Layout::new(w, h, dpi);
            let q = Quick::new(&l);
            for (index, (_, r)) in q.more.iter().enumerate() {
                assert!(q.panel.contains(r.x, r.y));
                assert!(q.panel.contains(r.right() - 1, r.y + r.height - 1));
                assert!(r.y + r.height <= q.panel.y + q.panel.height - 18);
                if index > 0 {
                    let previous = q.more[index - 1].1;
                    assert!(previous.y + previous.height <= r.y);
                }
            }
        }
    }
}
