//! Accessibility uses the same rectangles as painting and hit testing.
use super::*;
use crate::accessibility::Bounds;
use crate::win;

pub type Area<T> = (T, Bounds, String);

impl Layout {
    pub fn accessible_rect(&self, x: i32, y: i32, w: i32, h: i32) -> Bounds {
        Bounds {
            x: self.xpx(x) as f64,
            y: self.px(y) as f64,
            width: (self.px(x + w) - self.px(x)).max(0) as f64,
            height: (self.px(y + h) - self.px(y)).max(0) as f64,
        }
    }
    pub fn accessible_client(&self) -> Bounds {
        Bounds {
            x: 0.,
            y: 0.,
            width: self.width as f64,
            height: self.height as f64,
        }
    }
    pub fn accessible_home(&self) -> Vec<Area<usize>> {
        self.home_buttons()
            .into_iter()
            .enumerate()
            .map(|(id, (x, y, w, h, name))| (id, self.accessible_rect(x, y, w, h), name.into()))
            .collect()
    }
    pub fn accessible_transport(&self) -> Vec<Area<usize>> {
        let mut v: Vec<_> = self
            .transport_buttons()
            .into_iter()
            .enumerate()
            .map(|(i, (x, w))| {
                (
                    i,
                    self.accessible_rect(x, self.h - 80, w, 46),
                    ["Слушать", "Пауза", "Стоп"][i].into(),
                )
            })
            .collect();
        let (l, r) = self.slider();
        v.push((
            3,
            self.accessible_rect(l - 8, self.h - 80, r - l + 16, 46),
            "Громкость".into(),
        ));
        v
    }
    pub fn accessible_tools(&self, app: &App) -> Vec<Area<usize>> {
        let y = self
            .hud_tools_y(app.placement.editing() && app.placement.settings().legacy().is_some());
        self.tools(app)
            .into_iter()
            .map(|(key, x, w, name)| (key, self.accessible_rect(x, y - 18, w, 36), name.into()))
            .collect()
    }
    pub fn accessible_entries(&self, app: &App) -> Vec<Area<usize>> {
        let mut result = Vec::new();
        for (key, slot, name) in [
            (0, 3, "Плейлист"),
            (1, 5, "Разбор нот"),
            (2, 6, "Версии"),
            (3, 4, "Новая партия"),
        ] {
            let game::Button(_, x, y, w, h) = self.studio_nav_button(slot);
            result.push((key, self.accessible_rect(x, y, w, h), name.into()));
        }
        // Keep the same geometry source for the legacy helper methods.
        let _ = self.compose_button(app);
        let _ = self.music_pos();
        let _ = self.versions_button();
        result
    }
    pub fn accessible_music(&self, p: &win::music::Panel) -> Vec<Area<win::music::Action>> {
        use win::music::Action::*;
        self.music_buttons(p)
            .into_iter()
            .map(|(key, x, y, w, name)| {
                let half = if matches!(key, All | Reset | Details | Review | Preserved | Arrange) {
                    12
                } else {
                    18
                };
                (
                    key,
                    self.accessible_rect(x, y - half, w, half * 2),
                    name.into(),
                )
            })
            .collect()
    }
    pub fn accessible_music_row(&self, p: &win::music::Panel, index: usize) -> Bounds {
        let count = self.music_count();
        let first = p.view.first_row(count);
        if !(first..first + count).contains(&index) {
            return Bounds::default();
        }
        self.accessible_rect(
            36,
            self.music_top() + (index - first) as i32 * 40,
            self.w - 72,
            40,
        )
    }
    pub fn accessible_music_list(&self) -> Bounds {
        self.accessible_rect(
            36,
            self.music_top(),
            self.w - 72,
            self.music_count() as i32 * 40,
        )
    }
    pub fn accessible_resume(
        &self,
        pane: &win::music::Pane,
    ) -> Vec<Area<win::music::ResumeAction>> {
        self.resume_buttons()
            .into_iter()
            .map(|(key, x, y, w, name)| {
                let name = if key == win::music::ResumeAction::Leave {
                    pane.back_label()
                } else {
                    name
                };
                (key, self.accessible_rect(x, y - 18, w, 36), name.into())
            })
            .collect()
    }
    pub fn accessible_versions(
        &self,
        p: &win::versions::Panel,
    ) -> Vec<Area<win::versions::Action>> {
        let mut controls: Vec<_> = self
            .version_buttons(p.name.is_some())
            .into_iter()
            .map(|(action, x, width, label)| {
                (
                    action,
                    self.accessible_rect(x, self.h - 69, width, 42),
                    label.into(),
                )
            })
            .collect();
        if p.name.is_none() {
            let (x, y, width, height) = self.version_resume_rect();
            controls.push((
                win::versions::Action::Resume,
                self.accessible_rect(x, y, width, height),
                "Возврат к работе".into(),
            ));
        }
        controls
    }
    pub fn accessible_version_list(&self) -> Bounds {
        self.accessible_rect(36, 149, self.w - 72, self.version_count() as i32 * 45)
    }
    pub fn accessible_version_row(&self, p: &win::versions::Panel, index: usize) -> Bounds {
        self.version_row(p, index)
            .map_or(Bounds::default(), |(x, y, w, h)| {
                self.accessible_rect(x, y, w, h)
            })
    }
    pub fn accessible_version_name(&self) -> Bounds {
        let (x, y, w, h) = self.version_name();
        self.accessible_rect(x, y, w, h)
    }
    pub fn accessible_version_description(&self, entry: &crate::recovery::Entry) -> String {
        format!(
            "{}. {}",
            entry.reason.label(),
            versions::local_date(entry.timestamp_ms)
        )
    }
    pub fn accessible_source(&self, app: &App) -> Vec<Area<usize>> {
        self.source_buttons(app)
            .into_iter()
            .map(|source::Button(key, x, y, w, name)| {
                let half = self.source_button_half(y, w);
                (
                    key,
                    self.accessible_rect(x, y - half, w, half * 2),
                    name.into(),
                )
            })
            .collect()
    }
    pub fn accessible_writing(&self, editor: &crate::notes::writing::Editor) -> Vec<Area<usize>> {
        self.writing_controls(editor.can_save_as(), editor.is_legacy())
            .map(|source::Button(key, x, y, w, label)| {
                let half = self.source_button_half(y, w);
                (
                    key,
                    self.accessible_rect(x, y - half, w, half * 2),
                    label.into(),
                )
            })
            .collect()
    }
    pub fn accessible_text(
        &self,
        pad: &crate::notes::pad::Pad,
    ) -> (Bounds, crate::accessibility::text::Document) {
        use crate::accessibility::text::{Cell, Document, Span};
        let (x, y, cw, ch, cols, rows) = self.text_grid();
        let top = pad.top();
        let last = (top + rows).min(pad.line_count());
        let mut cells = vec![];
        for row in top..last {
            let mut empty = true;
            for (span, col, width) in pad.cells(row) {
                empty = false;
                cells.push(Cell {
                    span: Span::new(pad.to_utf16(span.start), pad.to_utf16(span.end)),
                    bounds: self.accessible_rect(
                        x + col as i32 * cw,
                        y + (row - top) as i32 * ch,
                        width as i32 * cw,
                        ch,
                    ),
                });
            }
            if empty {
                let at = pad.to_utf16(pad.line(row).start);
                cells.push(Cell {
                    span: Span::new(at, at),
                    bounds: self.accessible_rect(x, y + (row - top) as i32 * ch, 1, ch),
                });
            }
        }
        let end = if last == pad.line_count() {
            pad.text().len()
        } else {
            pad.line(last).start
        };
        (
            self.accessible_rect(x, y, cols as i32 * cw, rows as i32 * ch),
            Document {
                text: pad.accessible_text(),
                lines: pad.accessible_lines(),
                cells,
                selection: Span::new(pad.to_utf16(pad.anchor()), pad.to_utf16(pad.caret())),
                caret: pad.to_utf16(pad.caret()),
                visible: Span::new(pad.to_utf16(pad.line(top).start), pad.to_utf16(end)),
            },
        )
    }
    pub fn accessible_notes(&self, b: &crate::notes::Book) -> Vec<Area<usize>> {
        let (start, end, stride) = self.source_list(b);
        (start..end)
            .map(|index| {
                (
                    index,
                    self.accessible_rect(
                        36,
                        self.source_top() + self.source_heading() + (index - start) as i32 * stride,
                        self.source_column() - 48,
                        stride,
                    ),
                    String::new(),
                )
            })
            .collect()
    }
    pub fn accessible_source_scroll(&self, b: &crate::notes::Book) -> crate::accessibility::Scroll {
        let count = self.source_row_count();
        crate::accessibility::Scroll::new(b.first_row(count), count, b.project.ids().len())
    }
    pub fn accessible_note_list(&self, b: &crate::notes::Book) -> Bounds {
        let (_, _, stride) = self.source_list(b);
        self.accessible_rect(
            36,
            self.source_top() + self.source_heading(),
            self.source_column() - 48,
            self.source_row_count() as i32 * stride,
        )
    }
    pub fn accessible_note_field(&self, field: usize) -> Bounds {
        let span = (self.w - 84) / 2;
        self.accessible_rect(
            36 + (field as i32 % 2) * (span + 12),
            self.field_y(field) - 25,
            span,
            50,
        )
    }
    pub fn accessible_hud(&self, extended: bool) -> Vec<Area<usize>> {
        self.hud_areas(extended)
            .into_iter()
            .map(|(key, l, t, w, h, name)| (key, self.accessible_rect(l, t, w, h), name))
            .collect()
    }
    pub fn accessible_quick(&self, app: &App) -> Vec<Area<usize>> {
        let y = 118 + 6 * ((self.h - 211) / 7).clamp(40, 66);
        self.quick(app)
            .into_iter()
            .map(|(key, x, w, name)| (key, self.accessible_rect(x, y, w, 34), name))
            .collect()
    }
    pub fn accessible_shortcut_controls(&self, p: &sc::Editor) -> Vec<(sc::Control, Bounds)> {
        self.shortcut_controls(p)
            .into_iter()
            .map(|shortcuts::Area(key, x, y, w, h)| (key, self.accessible_rect(x, y, w, h)))
            .collect()
    }
    pub fn accessible_status(&self, app: &App) -> Bounds {
        if app.appearance.panel.is_some() {
            self.accessible_rect(48, self.h - 112, self.w - 96, 28)
        } else if app.placement.editing() {
            self.accessible_rect(
                32,
                if app.placement.settings().legacy().is_some() {
                    170
                } else {
                    57
                },
                self.w - 64,
                38,
            )
        } else if app.history.panel.is_some() || app.music.is_some() {
            self.accessible_rect(36, self.h - 105, self.w - 72, 28)
        } else if app.preferences.is_some() {
            self.accessible_rect(36, self.h - 102, self.w - 72, 28)
        } else if app.game.open
            && let Some(panel) = &app.game.acapella
        {
            self.accessible_acapella_status(panel.page)
        } else if app.book.open {
            self.accessible_rect(37, self.h - 97, self.w - 74, 26)
        } else if (self.r2 || self.workspace) && app.import_page {
            let r = self.hub_geometry().import_status();
            self.accessible_rect(r.x, r.y, r.width, r.height)
        } else if (self.r2 || self.workspace) && app.settings_page.is_some() {
            let r = self.hub_geometry().settings_status();
            self.accessible_rect(r.x, r.y, r.width, r.height)
        } else if self.r2 && app.learning_page {
            let r =
                pianino_neon::studio_navigation::Geometry::new(self.w, self.h).learning_status();
            self.accessible_rect(r.x, r.y, r.width, r.height)
        } else if app.book.is_home() {
            if let Some(g) = &self.home_reflow {
                let r = g.status;
                return self.accessible_rect(r.x, r.y, r.width, r.height);
            }
            let width = (self.w - 80).min(720);
            self.accessible_rect((self.w - width) / 2, self.h / 2 + 170, width, 26)
        } else {
            let y = if self.h < 680 { 106 } else { 117 };
            self.accessible_rect(112, y + 5, self.w - 362, 26)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::Book;
    use std::path::Path;

    #[test]
    fn version_resume_header_and_nested_controls_remain_disjoint_at_desktop_scales() {
        use crate::recovery::view::{Action, Panel};
        fn disjoint(a: Bounds, b: Bounds) -> bool {
            a.x + a.width <= b.x
                || b.x + b.width <= a.x
                || a.y + a.height <= b.y
                || b.y + b.height <= a.y
        }
        for (width, height) in [
            (850, 500),
            (880, 520),
            (960, 600),
            (1366, 768),
            (1920, 1080),
        ] {
            for dpi in [96, 120, 144, 192, 240] {
                let layout = Layout::new(width, height, dpi);
                let mut panel = Panel::new(Vec::new(), None);
                let controls = layout.accessible_versions(&panel);
                let resume = controls
                    .iter()
                    .find(|(action, _, _)| *action == Action::Resume)
                    .unwrap()
                    .1;
                let header = layout.accessible_rect(36, 78, layout.w - 577, 36);
                let count = layout.accessible_rect(layout.w - 261, 78, 225, 36);
                assert!(disjoint(resume, header) && disjoint(resume, count));
                assert!(disjoint(resume, layout.accessible_version_list()));
                for (action, bounds, _) in &controls {
                    assert!(bounds.x >= 0. && bounds.y >= 0.);
                    assert!(
                        bounds.x + bounds.width <= width as f64
                            && bounds.y + bounds.height <= height as f64
                    );
                    if *action != Action::Resume {
                        assert!(disjoint(resume, *bounds));
                    }
                }
                assert_eq!(
                    layout.version_hit(
                        &panel,
                        (resume.x + resume.width / 2.) as i32,
                        (resume.y + resume.height / 2.) as i32
                    ),
                    Some(Action::Resume)
                );
                panel.begin_name();
                assert!(
                    layout
                        .accessible_versions(&panel)
                        .iter()
                        .all(|(action, _, _)| *action != Action::Resume)
                );
                assert_eq!(
                    layout.version_hit(
                        &panel,
                        (resume.x + resume.width / 2.) as i32,
                        (resume.y + resume.height / 2.) as i32
                    ),
                    None
                );

                let mut nested = Vec::new();
                for (action, x, y, w, _) in layout.resume_buttons() {
                    let bounds = layout.accessible_rect(x, y - 18, w, 36);
                    assert!(bounds.x >= 0. && bounds.y >= 0.);
                    assert!(
                        bounds.x + bounds.width <= width as f64
                            && bounds.y + bounds.height <= height as f64
                    );
                    assert!(nested.iter().all(|other| disjoint(bounds, *other)));
                    assert_eq!(
                        layout.resume_hit(
                            (bounds.x + bounds.width / 2.) as i32,
                            (bounds.y + bounds.height / 2.) as i32
                        ),
                        Some(action)
                    );
                    nested.push(bounds);
                }
            }
        }
    }

    #[test]
    fn version_viewport_name_and_roving_controls_share_painted_hit_geometry() {
        use crate::recovery::{
            Reason, Store,
            view::{Action, Panel},
        };
        let directory =
            std::env::temp_dir().join(format!("pianino-version-geometry-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let entry = Store::new(directory.clone())
            .put(b"geometry only", Reason::Manual, "Версия 🎹")
            .unwrap();
        let mut panel = Panel::new(vec![entry; 24], None);
        for (width, height) in [(850, 500), (960, 600), (1280, 720)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::new(width, height, dpi);
                let count = layout.version_count();
                panel.scroll_to(usize::MAX, count);
                assert_eq!(panel.selected, 0);
                assert_eq!(layout.accessible_version_row(&panel, 0), Bounds::default());
                let area = layout.accessible_version_list();
                assert!(area.x >= 0. && area.y >= 0.);
                assert!(
                    area.x + area.width <= width as f64 && area.y + area.height <= height as f64
                );
                for index in panel.first(count)..panel.rows.len() {
                    let row = layout.accessible_version_row(&panel, index);
                    assert!(row.width > 0. && row.height > 0.);
                    assert!(row.x >= area.x && row.y >= area.y);
                    assert!(
                        row.x + row.width <= area.x + area.width
                            && row.y + row.height <= area.y + area.height
                    );
                    assert_eq!(
                        layout.version_hit(
                            &panel,
                            (row.x + row.width / 2.) as i32,
                            (row.y + row.height / 2.) as i32
                        ),
                        Some(Action::Row(index))
                    );
                }
                for (action, rect, _) in layout.accessible_versions(&panel) {
                    assert_eq!(
                        layout.version_hit(
                            &panel,
                            (rect.x + rect.width / 2.) as i32,
                            (rect.y + rect.height / 2.) as i32
                        ),
                        Some(action)
                    );
                }
                panel.begin_name();
                assert_eq!(panel.focus, Action::NameField);
                let rect = layout.accessible_version_name();
                assert_eq!(
                    layout.version_hit(
                        &panel,
                        (rect.x + rect.width / 2.) as i32,
                        (rect.y + rect.height / 2.) as i32
                    ),
                    Some(Action::NameField)
                );
                for (action, rect, _) in layout.accessible_versions(&panel) {
                    assert_eq!(
                        layout.version_hit(
                            &panel,
                            (rect.x + rect.width / 2.) as i32,
                            (rect.y + rect.height / 2.) as i32
                        ),
                        Some(action)
                    );
                }
                panel.cancel_name();
                assert_eq!(panel.first(count), 0);
            }
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn source_scroll_geometry_keeps_last_row_inside_the_painted_list_at_each_scale() {
        let mut book = Book::read(
            Path::new("source-scroll.mid"),
            include_bytes!("../../../../fixtures/neon-etude.mid"),
        )
        .unwrap();
        for (width, height) in [(850, 500), (960, 600), (1280, 720), (1920, 1080)] {
            for dpi in [96, 120, 144, 192, 240] {
                let layout = Layout::new(width, height, dpi);
                let state = layout.accessible_source_scroll(&book);
                book.scroll_to(usize::MAX, state.visible);
                let state = layout.accessible_source_scroll(&book);
                let bounds = layout.accessible_note_list(&book);
                let rows = layout.accessible_notes(&book);
                assert_eq!(rows.len(), state.visible.min(state.total));
                assert_eq!(rows.last().unwrap().0 + 1, state.total);
                assert!(bounds.x >= 0. && bounds.y >= 0.);
                assert!(bounds.x + bounds.width <= width as f64);
                assert!(bounds.y + bounds.height <= height as f64);
                for (index, row, _) in rows {
                    assert!((state.first..state.first + state.visible).contains(&index));
                    assert!(row.width > 0. && row.height > 0.);
                    assert!(row.x >= bounds.x && row.y >= bounds.y);
                    assert!(row.x + row.width <= bounds.x + bounds.width);
                    assert!(row.y + row.height <= bounds.y + bounds.height);
                }
                assert_eq!(book.cursor, 0);
                assert!(!book.dirty());
            }
        }
    }
    #[test]
    fn semantic_targets_match_native_hit_testing_at_fractional_dpi() {
        for (w, h) in [(880, 554), (1024, 640), (1366, 768), (1920, 1080)] {
            for dpi in [96, 120, 144, 168, 192] {
                let layout = Layout::new(w, h, dpi);
                for (key, r, _) in layout.accessible_home() {
                    assert_eq!(
                        layout.home_hit((r.x + r.width / 2.) as i32, (r.y + r.height / 2.) as i32),
                        Some(key)
                    );
                }
                for (key, r, _) in layout.accessible_transport() {
                    assert_eq!(
                        layout.hit((r.x + r.width / 2.) as i32, (r.y + r.height / 2.) as i32),
                        Some(key)
                    );
                }
                for (key, r, _) in layout.accessible_hud(false) {
                    assert_eq!(
                        layout.hud_hit(
                            (r.x + r.width / 2.) as i32,
                            (r.y + r.height / 2.) as i32,
                            false
                        ),
                        Some(key)
                    );
                }
            }
        }
    }
}
