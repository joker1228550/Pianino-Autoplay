//! Shared logical geometry for paint and real pointer targets.
use super::*;
use crate::win::music::quick::{self, Command, EditAction, EditKind};
use reflow::Rect;

const ROW: i32 = 26;

struct Quick {
    panel: Rect,
    actions: Vec<(Command, Rect)>,
    more: [(Command, Rect); 6],
    rows_at: i32,
    rows_left: i32,
    rows_width: i32,
    row_count: usize,
}
impl Quick {
    fn new(l: &Layout) -> Self {
        let x = l.quick_panel_left();
        let width = l.w - 32 - x;
        let y = if l.h < 680 { 199 } else { 220 } + if l.modern() && l.h >= 620 { 44 } else { 0 };
        let bottom = l.h - 164;
        let filters = l.modern() && l.h >= 620;
        let rows_at = y + if filters { 112 } else { 84 };
        let menu_step = ((bottom - y - 42) / 6).clamp(15, 20);
        let mut actions = vec![
            (Command::Open, Rect::new(x + 9, y + 30, width - 113, 24)),
            (Command::Import, Rect::new(x + width - 100, y + 30, 28, 24)),
            (Command::Favorite, Rect::new(x + width - 68, y + 30, 28, 24)),
            (Command::More, Rect::new(x + width - 36, y + 30, 27, 24)),
            (
                Command::Search,
                Rect::new(x + 9, y + 57, if filters { 60 } else { 72 }, 24),
            ),
            (
                Command::Performance,
                if filters {
                    Rect::new(x + 101, y + 57, width - 110, 24)
                } else {
                    Rect::new(x + 86, y + 57, width - 95, 24)
                },
            ),
        ];
        if filters {
            actions.push((Command::ClearSearch, Rect::new(x + 73, y + 57, 24, 24)));
            let third = (width - 28) / 3;
            actions.extend([
                (Command::AllSongs, Rect::new(x + 9, y + 85, third, 24)),
                (
                    Command::Favorites,
                    Rect::new(x + 14 + third, y + 85, third, 24),
                ),
                (
                    Command::Queue,
                    Rect::new(x + 19 + 2 * third, y + 85, width - 28 - 2 * third, 24),
                ),
            ]);
        }
        Self {
            panel: Rect::new(x, y, width, bottom - y),
            actions,
            more: std::array::from_fn(|i| {
                let action = quick::MENU[i];
                (
                    action,
                    Rect::new(x + 9, y + 24 + i as i32 * menu_step, width - 18, menu_step),
                )
            }),
            rows_at,
            rows_left: x + 9,
            rows_width: width - 21,
            row_count: ((bottom - rows_at - 20).max(0) / ROW) as usize,
        }
    }
    fn editor(&self) -> [(EditAction, Rect); 3] {
        let Rect { x, y, width, .. } = self.panel;
        let half = (width - 24) / 2;
        [
            (EditAction::Value, Rect::new(x + 9, y + 31, width - 18, 25)),
            (EditAction::Accept, Rect::new(x + 9, y + 63, half, 26)),
            (
                EditAction::Cancel,
                Rect::new(x + 15 + half, y + 63, width - 24 - half, 26),
            ),
        ]
    }
    fn dismiss(&self) -> Rect {
        let r = self.panel;
        Rect::new(r.right() - 33, r.y + 5, 24, 19)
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
    pub(super) fn quick_panel_left(&self) -> i32 {
        self.w - 32 - if self.w < 1050 { 210 } else { 242 }
    }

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
        let mut controls: Vec<_> = actions
            .iter()
            .map(|&(cmd, r)| (cmd, self.accessible_rect(r.x, r.y, r.width, r.height)))
            .collect();
        if app.quick_music.more {
            let r = q.dismiss();
            controls.push((
                Command::Dismiss,
                self.accessible_rect(r.x, r.y, r.width, r.height),
            ));
        }
        controls
    }

    pub(crate) fn accessible_compact_editor(
        &self,
    ) -> [(EditAction, crate::accessibility::Bounds); 3] {
        Quick::new(self)
            .editor()
            .map(|(action, r)| (action, self.accessible_rect(r.x, r.y, r.width, r.height)))
    }

    pub(crate) fn compact_edit_hit(&self, x: i32, y: i32) -> Option<EditAction> {
        let (x, y) = self.logical_point(x, y);
        Quick::new(self)
            .editor()
            .into_iter()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(action, _)| action)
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
            if l.dismiss().contains(x, y) {
                return Some(Command::Dismiss);
            }
            return Some(
                l.more
                    .iter()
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
        self.smooth_role_round(Role::Surface, (x, y, width, height), 12, 0x0d1223);
        self.smooth_role_round(Role::Button, (x + 8, y + 8, 3, 14), 1, CYAN);
        self.label(
            (x + 17, y + 16, width - 52),
            match p.edit_kind() {
                Some(EditKind::Search) => "Поиск",
                Some(EditKind::Rename) => "Название",
                None if p.query.is_empty() => "Плейлист",
                None => &p.query,
            },
            15,
            700,
            WHITE,
            0,
        );
        if p.more {
            let r = l.dismiss();
            self.smooth_role_round(Role::Button, (r.x, r.y, r.width, r.height), 5, 0x1a2237);
            self.label(
                (r.x, r.center_y(), r.width),
                p.painted_label(Command::Dismiss),
                15,
                700,
                WHITE,
                1,
            );
        } else {
            self.label(
                (x + width - 56, y + 16, 46),
                &p.len().to_string(),
                12,
                600,
                MUTED,
                2,
            );
        }
        if let Some(kind) = p.edit_kind() {
            let value = p.edit_value().unwrap_or("");
            for (action, r) in l.editor() {
                let selected = p.edit_focus == action;
                self.smooth_role_round(
                    if action == EditAction::Value {
                        Role::Background
                    } else {
                        Role::Button
                    },
                    (r.x, r.y, r.width, r.height),
                    5,
                    if selected { 0x31445e } else { 0x222942 },
                );
                let label = match action {
                    EditAction::Value if value.is_empty() => "Введите название",
                    EditAction::Value => value,
                    EditAction::Accept if kind == EditKind::Search => "Найти",
                    EditAction::Accept => "Сохранить",
                    EditAction::Cancel => "Отмена",
                };
                self.label(
                    (r.x + 6, r.center_y(), r.width - 12),
                    label,
                    12,
                    600,
                    WHITE,
                    if action == EditAction::Value { 0 } else { 1 },
                );
                if selected && app.focus == Some(quick::FOCUS) {
                    let outline = self.rect(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
                    unsafe {
                        DrawFocusRect(self.dc, &outline);
                    }
                }
            }
            let detail = if !p.message.is_empty() {
                p.message.clone()
            } else if kind == EditKind::Search {
                format!("Найдено: {} · Enter — применить", p.len())
            } else {
                "Имя файла не меняется".into()
            };
            self.label(
                (x + 9, y + 101, width - 18),
                &detail,
                11,
                600,
                if p.error { 0xffa6ac } else { MUTED },
                0,
            );
            return;
        }
        if p.more {
            self.smooth_role_round(
                Role::Surface,
                (x + 7, y + 22, width - 14, height - 40),
                8,
                0x222942,
            );
            for (index, (cmd, r)) in l.more.into_iter().enumerate() {
                let enabled = p.enabled(cmd, app.loading.active());
                if p.menu_cursor == index {
                    self.smooth_role_round(
                        Role::Selection,
                        (r.x, r.y, r.width, r.height),
                        4,
                        0x31445e,
                    );
                }
                self.label(
                    (r.x + 8, r.center_y(), r.width - 16),
                    p.painted_label(cmd),
                    (r.height - 4).min(13),
                    600,
                    if enabled { WHITE } else { MUTED },
                    0,
                );
            }
            // Do not draw hidden underlying list/actions. Apart from
            // eliminating needless glyph work this keeps the paint receipt
            // consistent with the modal UIA tree.
            if !p.message.is_empty() {
                self.label(
                    (x + 9, y + height - 10, width - 18),
                    &p.message,
                    11,
                    600,
                    if p.error { 0xffa6ac } else { MUTED },
                    0,
                );
            }
            return;
        }
        for &(cmd, r) in &l.actions {
            let enabled = !app.workspace_assist.modal() && p.enabled(cmd, app.loading.active());
            let main = matches!(cmd, Command::Open | Command::Performance)
                || (cmd == Command::AllSongs && !p.favorites_only)
                || (cmd == Command::Favorites && p.favorites_only);
            let label = match cmd {
                Command::Search => "Поиск",
                Command::Performance => "Игра / вокал",
                Command::Favorites => "Избр.",
                _ => p.painted_label(cmd),
            };
            self.smooth_role_round(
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
            let linked = app.music_link.filter(|(id, _)| *id == song.id);
            let playing = linked.is_some_and(|(_, digest)| digest == song.digest);
            let older = linked.is_some() && !playing;
            if selected || linked.is_some() {
                self.smooth_role_round(
                    Role::Selection,
                    (row.x, row.y, row.width, row.height),
                    6,
                    if selected { 0x20364b } else { 0x19283d },
                );
            }
            if linked.is_some() || selected {
                self.smooth_role_round(
                    Role::Button,
                    (row.x, row.y + 4, 2, row.height - 8),
                    2,
                    if playing {
                        CYAN
                    } else if older {
                        0xf4bc83
                    } else {
                        PURPLE
                    },
                );
            }
            let octave = self
                .layout
                .modern()
                .then(|| quick::octaves::badge(app, song));
            let reserved = if octave.is_some() { 88 } else { 28 };
            self.label(
                (row.x + 9, row.center_y(), row.width - reserved),
                &song.title,
                13,
                if playing { 700 } else { 600 },
                if app.workspace_assist.modal() {
                    MUTED
                } else {
                    WHITE
                },
                0,
            );
            if let Some(octave) = octave {
                self.label(
                    (row.right() - 77, row.center_y(), 55),
                    octave.compact(),
                    11,
                    600,
                    MUTED,
                    1,
                );
            }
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
                if p.query.is_empty() && p.favorites_only {
                    "Нет избранных композиций"
                } else if p.query.is_empty() {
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
            self.smooth_role_round(
                Role::Border,
                (x + width - 7, l.rows_at, 2, span),
                1,
                0x273149,
            );
            self.smooth_role_round(
                Role::Accent,
                (x + width - 7, l.rows_at + offset, 2, track),
                1,
                0x607994,
            );
        }
        let fallback = if app.loading.active() {
            "Открываем…"
        } else if self.layout.sidebar_px > 0 {
            match app.state {
                Phase::Playing => "Воспроизведение",
                Phase::Paused | Phase::CountPaused => "Пауза",
                Phase::Error => "Ошибка воспроизведения",
                _ if app.music_link.is_some() => "Композиция открыта · двойной щелчок",
                _ => "Двойной щелчок — открыть",
            }
        } else {
            "Двойной щелчок — открыть"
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_and_performance_are_first_level_actions_at_supported_scales() {
        for (w, h) in [
            (850, 500),
            (880, 520),
            (1280, 720),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192, 240] {
                let l = Layout::new(w, h, dpi);
                let q = Quick::new(&l);
                assert!(q.row_count > 0);
                assert!(q.actions.iter().any(|(cmd, _)| *cmd == Command::Search));
                assert!(
                    q.actions
                        .iter()
                        .any(|(cmd, _)| *cmd == Command::Performance)
                );
                for (i, (_, r)) in q.actions.iter().enumerate() {
                    assert!(q.panel.contains(r.x, r.y));
                    assert!(q.panel.contains(r.right() - 1, r.bottom() - 1));
                    assert!(r.bottom() <= q.rows_at);
                    for (_, other) in &q.actions[i + 1..] {
                        assert!(
                            r.right() <= other.x
                                || other.right() <= r.x
                                || r.bottom() <= other.y
                                || other.bottom() <= r.y
                        );
                    }
                }
                let last = q.row(q.row_count - 1);
                assert!(last.bottom() <= q.panel.bottom() - 18);
            }
        }
    }

    #[test]
    fn workspace_filters_have_distinct_visible_targets_and_rows() {
        for (w, h) in [
            (850, 500),
            (880, 520),
            (1024, 600),
            (1280, 720),
            (1440, 810),
            (1920, 1080),
        ] {
            for dpi in [96, 120, 144, 192, 240] {
                let l = Layout::workspace(w, h, dpi);
                let q = Quick::new(&l);
                assert!(q.row_count > 0);
                for cmd in [
                    Command::AllSongs,
                    Command::Favorites,
                    Command::Queue,
                    Command::ClearSearch,
                ] {
                    let (_, r) = q.actions.iter().find(|(a, _)| *a == cmd).unwrap();
                    assert!(r.bottom() <= q.rows_at);
                    assert!(q.panel.contains(r.right() - 1, r.bottom() - 1));
                    assert!(
                        q.actions
                            .iter()
                            .filter(|(_, other)| other.contains(r.x, r.y))
                            .count()
                            == 1
                    );
                }
            }
        }
    }

    #[test]
    fn compact_menu_stays_inside_panel_at_supported_scales() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (1063, 625, 120),
            (1600, 900, 144),
        ] {
            let l = Layout::new(w, h, dpi);
            let q = Quick::new(&l);
            for (_, r) in q.editor() {
                assert!(q.panel.contains(r.x, r.y));
                assert!(q.panel.contains(r.right() - 1, r.y + r.height - 1));
                assert!(r.y + r.height <= q.panel.y + q.panel.height - 18);
            }
            let edit = q.editor();
            assert!(edit[0].1.y + edit[0].1.height <= edit[1].1.y);
            assert!(edit[1].1.right() <= edit[2].1.x);
            assert!(q.panel.contains(q.dismiss().right() - 1, q.dismiss().y));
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
