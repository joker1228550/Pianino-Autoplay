//! Shared logical geometry for offline profile and detached-draft transfer.
use super::*;
use crate::accessibility::Bounds;
use crate::win::import::Panel;

fn folder_label(panel: &Panel, key: usize) -> String {
    match [&panel.from, &panel.profile, &panel.to][key - 3] {
        Some(path) => path.to_string_lossy().into_owned(),
        None if key == 4 && panel.batch_mode() => "Выбрать основу…".into(),
        None if key == 4 && panel.music_mode() => "Текущая папка LocalAppData".into(),
        None if key == 4 => "По умолчанию · App\\UserData".into(),
        None => "Выбрать папку…".into(),
    }
}

impl Layout {
    fn import_area(&self) -> (i32, i32, i32) {
        let w = (self.w - 72).min(920);
        ((self.w - w) / 2, (self.h - 520) / 2 + 78, w)
    }

    fn import_rect(&self, panel: &Panel, index: usize) -> (i32, i32, i32, i32) {
        if panel.diagnostics_open() {
            let (l, t, w) = self.import_area();
            return match index {
                9 => (l, t + 364, 155, 45),
                22 => (l + 175, t + 364, 190, 45),
                23 => (l + w - 190, t + 364, 190, 45),
                _ => (l, t, 0, 0),
            };
        }
        if let Some(position) = [12, 16, 25, 26].iter().position(|key| *key == index) {
            let (l, t, w) = self.import_area();
            let quarter = (w - 30) / 4;
            return (l + (quarter + 10) * position as i32, t + 45, quarter, 30);
        }
        if panel.batch_mode() {
            return self.batch_import_rect(panel.batch_archive_view(), index);
        }
        if panel.history_mode() {
            return self.history_import_rect(panel.history_browsing(), index);
        }
        let (l, t, w) = self.import_area();
        let third = (w - 20) / 3;
        let bottom = t + if panel.draft { 369 } else { 364 };
        if panel.music_mode() {
            return match index {
                0..=2 => (l + (third + 10) * index as i32, t, third, 40),
                13..=15 => (l + (third + 10) * (index as i32 - 13), t + 45, third, 30),
                27 | 28 => (
                    l + (w + 10) / 2 * (index as i32 - 27),
                    t + 87,
                    (w - 10) / 2,
                    30,
                ),
                3..=5 => (l, t + 133 + (index as i32 - 3) * 48, w, 41),
                9 => (l, bottom, 155, 45),
                11 => (l + 173, bottom, w - 445, 45),
                10 => (l + w - 254, bottom, 254, 45),
                _ => (l, t, 0, 0),
            };
        }
        match index {
            13..=15 if panel.tab == 1 => {
                (l + (third + 10) * (index as i32 - 13), t + 45, third, 30)
            }
            0..=2 => (l + (third + 10) * index as i32, t, third, 40),
            5 if panel.draft => (l, t + 135, w, 41),
            3..=5 => (l, t + 87 + (index as i32 - 3) * 48, w, 41),
            6..=8 if panel.draft => (l + (third + 10) * (index as i32 - 6), t + 207, third, 34),
            6..=8 => (l + (third + 10) * (index as i32 - 6), t + 261, third, 36),
            9 => (l, bottom, 155, 45),
            11 => (l + 173, bottom, w - 445, 45),
            12 => (l + w - 268, t + 45, 268, 30),
            16 | 25 => (
                l + if index == 25 { (w - 292) / 2 + 12 } else { 0 },
                t + 45,
                (w - 292) / 2,
                30,
            ),
            13..=15 => (l + (third + 10) * (index as i32 - 13), t + 273, third, 34),
            _ => (l + w - 254, bottom, 254, 45),
        }
    }

    fn batch_import_rect(&self, archive: bool, index: usize) -> (i32, i32, i32, i32) {
        let (l, t, w) = self.import_area();
        let third = (w - 20) / 3;
        let half = (w - 10) / 2;
        match index {
            0..=2 => (l + (third + 10) * index as i32, t, third, 40),
            3 => (l, t + 87, w - 202, 41),
            4 | 5 => (l + if index == 5 { half + 10 } else { 0 }, t + 87, half, 45),
            9 => (l, t + 369, 155, 45),
            10 => (l + w - 254, t + 369, 254, 45),
            11 => (l + 173, t + 369, w - 445, 45),
            27 if archive => (l, t + 285, 165, 32),
            27 | 42 => (
                l + if index == 42 { half + 10 } else { 0 },
                t + 139,
                half,
                30,
            ),
            28..=30 => (l + (third + 10) * (index as i32 - 28), t + 183, third, 34),
            31..=33 => (l + (third + 10) * (index as i32 - 31), t + 244, third, 34),
            34 => (l + w - 192, t + 87, 192, 41),
            35 => (l + w - 254, t + 285, 254, 32),
            36..=38 => (l, t + 179 + (index as i32 - 36) * 36, w, 32),
            39 => (l, t + 291, 150, 28),
            40 => (l + w - 150, t + 291, 150, 28),
            41 => (l + (w - 220) / 2, t + 291, 220, 28),
            _ => (l, t, 0, 0),
        }
    }

    fn history_import_rect(&self, browsing: bool, index: usize) -> (i32, i32, i32, i32) {
        let (l, t, w) = self.import_area();
        let third = (w - 20) / 3;
        let half = (w - 10) / 2;
        let index_width = if browsing { third } else { half };
        match index {
            0..=2 => (l + (third + 10) * index as i32, t, third, 40),
            3 | 5 => (l + if index == 5 { half + 10 } else { 0 }, t + 87, half, 45),
            6..=8 => (l + (third + 10) * (index as i32 - 6), t + 215, third, 32),
            9 => (l, t + 369, 155, 45),
            10 => (l + w - 254, t + 369, 254, 45),
            11 => (l + 173, t + 369, w - 445, 45),
            12 => (l + w - 268, t + 45, 268, 30),
            13..=15 => (l + (third + 10) * (index as i32 - 13), t + 280, third, 32),
            16 | 25 => (
                l + if index == 25 { (w - 292) / 2 + 12 } else { 0 },
                t + 45,
                (w - 292) / 2,
                30,
            ),
            17..=18 => (
                l + (index_width + 10) * (index as i32 - 17),
                t + 139,
                index_width,
                30,
            ),
            19..=21 => (l, t + 177 + (index as i32 - 19) * 38, w, 34),
            22 => (l, t + 295, 150, 28),
            23 => (l + w - 150, t + 295, 150, 28),
            24 => (l + (third + 10) * 2, t + 139, third, 30),
            _ => (l, t, 0, 0),
        }
    }

    pub fn import_hit(&self, panel: &Panel, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.logical_point(x, y);
        (0..43).find(|&i| {
            let (l, t, w, h) = self.import_rect(panel, i);
            panel.visible(i) && (l..l + w).contains(&x) && (t..t + h).contains(&y)
        })
    }

    pub fn accessible_import(&self, panel: &Panel) -> Vec<(usize, Bounds, String)> {
        (0..43)
            .filter(|&key| panel.visible(key))
            .map(|key| {
                let (x, y, w, h) = self.import_rect(panel, key);
                let title = panel.title(key);
                let label = if (3..=5).contains(&key) {
                    format!("{title} · {}", folder_label(panel, key))
                } else if panel.batch_mode() && (28..=33).contains(&key) {
                    format!(
                        "{} · {title}",
                        if key < 31 {
                            "Основная копия"
                        } else {
                            "Резервная копия"
                        }
                    )
                } else if panel.draft && matches!(key, 6..=8 | 13..=15) {
                    format!(
                        "{} · {title}",
                        if key <= 8 {
                            "Основная копия"
                        } else {
                            "Резервная копия"
                        }
                    )
                } else {
                    title
                };
                (key, self.accessible_rect(x, y, w, h), label)
            })
            .collect()
    }

    pub fn accessible_import_status(&self, panel: &Panel) -> Bounds {
        let (l, t, w) = self.import_area();
        if panel.diagnostics_open() {
            return self.accessible_rect(l, t + 80, w, 260);
        }
        // The full accessible status also names the two summaries. Keep its
        // hit rectangle in the visible status strip, clear of selectable rows.
        if panel.history_mode() || panel.batch_mode() {
            self.accessible_rect(l, t + 326, w, 38)
        } else {
            self.accessible_rect(l, t + 309, w, 52)
        }
    }
}

impl Canvas<'_> {
    fn import_diagnostics(&mut self, p: &Panel) {
        let (l, t, w) = self.layout.import_area();
        self.panel(l, t + 80, w, 260, BORDER);
        self.label((l + 14, t + 99, w - 28), &p.note, 15, 600, CYAN, 0);
        for (i, line) in p.diagnostic_lines().iter().enumerate() {
            self.label(
                (l + 14, t + 126 + i as i32 * 18, w - 28),
                line,
                13,
                500,
                WHITE,
                0,
            );
        }
        self.label(
            (l, t + 350, w),
            "Только просмотр. Исходные данные сохранены; создание копии заблокировано.",
            13,
            500,
            MUTED,
            0,
        );
        for key in [9, 22, 23] {
            let (x, y, width, height) = self.layout.import_rect(p, key);
            let enabled = p.enabled(key);
            self.round(
                x,
                y,
                width,
                height,
                10,
                if p.focus == key && enabled {
                    CYAN
                } else {
                    BORDER
                },
            );
            self.round(x + 1, y + 1, width - 2, height - 2, 10, SURFACE);
            self.label(
                (x + 5, y + height / 2, width - 10),
                &p.title(key),
                14,
                600,
                if enabled { WHITE } else { MUTED },
                1,
            );
        }
    }
    pub(super) fn import(&mut self, p: &Panel) {
        let (l, t, w) = self.layout.import_area();
        self.label(
            (300, 32, self.layout.w - 336),
            "Перенос данных",
            16,
            600,
            WHITE,
            0,
        );
        if p.diagnostics_open() {
            self.import_diagnostics(p);
            return;
        }
        let tips = [
            if p.draft {
                "Папка с previous-studio.json и резервом .bak."
            } else {
                "Создайте копию профиля или выберите готовую."
            },
            "Историческая папка App\\playlist. Все 128 партий проверяются перед копированием.",
            if p.skill {
                "Выберите папку с neon-performance3187.json. Профиль скопируется без активации."
            } else {
                "Выберите папку с neon-performance-results3187.json. Текущий рейтинг останется без изменений."
            },
        ];
        if p.tab != 0 && p.tab != 1 && !p.visible(16) {
            self.label(
                (l, t + 60, if p.tab == 0 { w - 280 } else { w }),
                tips[p.tab],
                14,
                500,
                MUTED,
                0,
            );
        }
        if p.music_mode() {
            self.label(
                (l, t + 289, w),
                "Музыка и корзина сохраняются отдельно. Старые настройки не нужны.",
                14,
                500,
                MUTED,
                0,
            );
        } else if p.batch_mode() {
            if p.batch_archive_view() {
                self.label((l, t + 148, w), &p.batch_summary(), 14, 500, WHITE, 0);
                self.label(
                    (l, t + 169, w),
                    "Основная копия · отметьте нужные проекты",
                    13,
                    500,
                    MUTED,
                    0,
                );
                self.label(
                    (l, t + 230, w),
                    "Резервная копия · выбирается отдельно",
                    13,
                    500,
                    MUTED,
                    0,
                );
            }
        } else if p.history_browsing() {
            self.label(
                (l + 160, t + 309, w - 320),
                &p.history_page_summary(),
                13,
                500,
                MUTED,
                1,
            );
        } else if p.draft {
            if p.archive_mode() {
                self.label(
                    (l, t + 150, w),
                    &p.archive_origin_summary(),
                    14,
                    500,
                    WHITE,
                    0,
                );
                self.label(
                    (l, t + 171, w),
                    "Выбор проекта не открывает его автоматически.",
                    13,
                    500,
                    MUTED,
                    0,
                );
            }
            if p.history_mode() {
                self.label(
                    (l, t + 183, w),
                    &p.history_selected_summary(),
                    13,
                    500,
                    WHITE,
                    0,
                );
            }
            for (index, summary) in p.draft_summaries().iter().enumerate() {
                let y = if p.history_mode() {
                    t + 200 + index as i32 * 65
                } else {
                    t + 192 + index as i32 * 66
                };
                self.label((l, y, w), summary, 13, 500, MUTED, 0);
            }
        } else if p.tab == 0 {
            self.label(
                (l, t + 244, w),
                "Использовать .bak при повреждении оригинала",
                14,
                600,
                MUTED,
                0,
            );
        } else {
            let desc = if p.tab == 1 {
                self.label(
                    (l, t + 135, w),
                    if p.current_stock {
                        "Папка Full · проверка всех обязательных файлов"
                    } else {
                        "Исторический комплект · 128 исходных партий"
                    },
                    13,
                    500,
                    MUTED,
                    0,
                );
                if p.current_stock {
                    "Папка назначения · PianinoCurrent"
                } else {
                    "Папка назначения · Pianino128"
                }
            } else if p.skill {
                "Папка назначения · PianinoSkills"
            } else {
                "Папка назначения · PianinoResults"
            };
            self.label((l, t + 155, w), desc, 15, 600, MUTED, 0);
        }
        for i in 0..43 {
            if !p.visible(i) {
                continue;
            }
            let (x, y, bw, bh) = self.layout.import_rect(p, i);
            let chosen = p.chosen(i);
            let enabled = p.enabled(i);
            let primary = enabled
                && if p.batch_mode() {
                    if p.batch_archive_view() {
                        i == 35
                    } else if p.done {
                        i == 11
                    } else {
                        i == 10
                    }
                } else if p.draft && p.done {
                    i == 11
                } else {
                    i == 10
                };
            let line = if p.focus == i && enabled {
                CYAN
            } else {
                BORDER
            };
            let fill = if primary {
                CYAN
            } else if chosen {
                0x15353e
            } else {
                SURFACE
            };
            self.round(x, y, bw, bh, 10, line);
            self.round(x + 1, y + 1, bw - 2, bh - 2, 10, fill);
            let color = if !enabled {
                MUTED
            } else if primary {
                BG
            } else if chosen {
                CYAN
            } else {
                WHITE
            };
            let title = p.title(i);
            let cy = y + bh / 2;
            if p.history_mode() && matches!(i, 3 | 5) || p.batch_mode() && matches!(i, 4 | 5) {
                let text = folder_label(p, i);
                self.label((x + 12, y + 13, bw - 24), &title, 13, 600, color, 0);
                self.label((x + 12, y + 32, bw - 24), &text, 13, 500, MUTED, 0);
            } else if (3..=5).contains(&i) {
                let text = folder_label(p, i);
                self.label((x + 16, cy, 151), &title, 15, 600, color, 0);
                self.label((x + 174, cy, bw - 190), &text, 15, 500, MUTED, 0);
            } else {
                let label = if i >= 6 && !matches!(i, 12 | 16 | 25 | 26) && chosen {
                    format!("✓  {title}")
                } else {
                    title
                };
                self.label(
                    (x + 5, cy, bw - 10),
                    &label,
                    if i >= 16 || i == 12 { 14 } else { 15 },
                    600,
                    color,
                    if p.history_mode() && (19..=21).contains(&i)
                        || p.batch_mode() && (36..=38).contains(&i)
                    {
                        0
                    } else {
                        1
                    },
                );
            }
        }
        let ink = if p.failed { 0xff929d } else { CYAN };
        let note = t + if p.history_mode() || p.batch_mode() {
            337
        } else if p.draft {
            328
        } else {
            318
        };
        self.label((l, note, w), &p.note, 15, 600, ink, 0);
        let detail = note
            + if p.history_mode() || p.batch_mode() {
                20
            } else {
                23
            };
        let summary = if p.batch_mode() && p.detail.is_empty() {
            p.batch_summary()
        } else {
            p.detail.clone()
        };
        self.label((l, detail, w), &summary, 14, 500, MUTED, 0);
        if p.visible(11) {
            return;
        }
        self.label(
            (l + 173, t + 386, w - 445),
            "Tab   переход     Enter   выбор",
            14,
            500,
            MUTED,
            1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_controls_fit_and_remain_disjoint_at_compact_sizes_and_dpi() {
        for (width, height) in [(880, 520), (1280, 720)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::new(width, height, dpi);
                for draft in [false, true] {
                    let mut panel = Panel::default();
                    panel.draft = draft;
                    let keys: Vec<_> = (0..17)
                        .filter(|&key| if draft { key != 4 } else { key < 13 })
                        .chain(draft.then_some(25))
                        .collect();
                    let areas: Vec<_> = keys
                        .iter()
                        .map(|&key| {
                            let (x, y, w, h) = layout.import_rect(&panel, key);
                            (key, layout.accessible_rect(x, y, w, h))
                        })
                        .collect();
                    for (index, (key, area)) in areas.iter().enumerate() {
                        assert!(
                            area.x >= 0. && area.y >= 0. && area.width > 0. && area.height > 0.
                        );
                        assert!(
                            area.x + area.width <= width as f64
                                && area.y + area.height <= height as f64
                        );
                        for (other, rhs) in &areas[index + 1..] {
                            assert!(
                                area.x + area.width <= rhs.x
                                    || rhs.x + rhs.width <= area.x
                                    || area.y + area.height <= rhs.y
                                    || rhs.y + rhs.height <= area.y,
                                "overlap {key}/{other} at {width}x{height} dpi={dpi} draft={draft}"
                            );
                        }
                        if panel.visible(*key) {
                            let x = (area.x + area.width / 2.) as i32;
                            let y = (area.y + area.height / 2.) as i32;
                            assert_eq!(layout.import_hit(&panel, x, y), Some(*key));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn accessible_folder_name_retains_the_complete_unicode_path() {
        let mut panel = Panel::default();
        let path = std::path::PathBuf::from("C:/Музыка 🎹/Прежние черновики/профиль");
        panel.from = Some(path.clone());
        let labels = Layout::new(880, 520, 96).accessible_import(&panel);
        let (_, _, label) = labels.iter().find(|(key, _, _)| *key == 3).unwrap();
        assert!(label.ends_with(path.to_str().unwrap()));
    }

    #[test]
    fn music_import_actions_paths_and_status_remain_disjoint_at_supported_scales() {
        for (width, height) in [(850, 500), (880, 520), (1280, 720)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::new(width, height, dpi);
                let mut panel = Panel::default();
                panel.tab = 1;
                panel.music_only = true;
                let controls = layout.accessible_import(&panel);
                let mut areas: Vec<_> = controls
                    .iter()
                    .map(|(key, area, _)| (*key, *area))
                    .collect();
                areas.push((100, layout.accessible_import_status(&panel)));
                assert!(
                    controls
                        .iter()
                        .any(|(key, _, title)| *key == 4 && title.contains("LocalAppData"))
                );
                assert!(!controls.iter().any(|(key, _, _)| (6..=8).contains(key)));
                for (index, (key, area)) in areas.iter().enumerate() {
                    assert!(area.x >= 0. && area.y >= 0. && area.width > 0. && area.height > 0.);
                    assert!(
                        area.x + area.width <= width as f64
                            && area.y + area.height <= height as f64
                    );
                    for (other, rhs) in &areas[index + 1..] {
                        assert!(
                            area.x + area.width <= rhs.x
                                || rhs.x + rhs.width <= area.x
                                || area.y + area.height <= rhs.y
                                || rhs.y + rhs.height <= area.y,
                            "music controls {key}/{other} overlap at {width}x{height} dpi={dpi}"
                        );
                    }
                    if *key != 100 {
                        assert_eq!(
                            layout.import_hit(
                                &panel,
                                (area.x + area.width / 2.) as i32,
                                (area.y + area.height / 2.) as i32
                            ),
                            Some(*key)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn batch_basket_archive_picker_and_all_mode_controls_fit_without_overlap() {
        for (width, height) in [(850, 500), (880, 520), (1280, 720)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::new(width, height, dpi);
                let mut panel = Panel::default();
                panel.batched = true;
                for archive in [false, true] {
                    let keys: &[usize] = if archive {
                        &[
                            0, 1, 2, 3, 9, 12, 16, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35,
                        ]
                    } else {
                        &[
                            0, 1, 2, 4, 5, 9, 10, 11, 12, 16, 25, 26, 27, 36, 37, 38, 39, 40, 41,
                            42,
                        ]
                    };
                    let mut areas: Vec<_> = keys
                        .iter()
                        .map(|key| {
                            let (x, y, w, h) = if [12, 16, 25, 26].contains(key) {
                                layout.import_rect(&panel, *key)
                            } else {
                                layout.batch_import_rect(archive, *key)
                            };
                            (*key, layout.accessible_rect(x, y, w, h))
                        })
                        .collect();
                    let (l, t, w) = layout.import_area();
                    areas.push((100, layout.accessible_rect(l, t + 326, w, 38)));
                    if archive {
                        for (key, y) in [(101, 140), (102, 161), (103, 222)] {
                            areas.push((key, layout.accessible_rect(l, t + y, w, 16)));
                        }
                    }
                    for (index, (key, area)) in areas.iter().enumerate() {
                        assert!(
                            area.x >= 0. && area.y >= 0. && area.width > 0. && area.height > 0.
                        );
                        assert!(
                            area.x + area.width <= width as f64
                                && area.y + area.height <= height as f64
                        );
                        for (other, rhs) in &areas[index + 1..] {
                            assert!(
                                area.x + area.width <= rhs.x
                                    || rhs.x + rhs.width <= area.x
                                    || area.y + area.height <= rhs.y
                                    || rhs.y + rhs.height <= area.y,
                                "batch overlap {key}/{other} at {width}x{height} dpi={dpi} archive={archive}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn saved_archive_modes_origin_and_project_choices_fit_the_compact_layout() {
        for (width, height) in [(850, 500), (880, 520), (1280, 720)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::new(width, height, dpi);
                let mut panel = Panel::default();
                panel.draft = true;
                panel.archived = true;
                let (l, t, w) = layout.import_area();
                let mut areas: Vec<_> = [0, 1, 2, 3, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 25]
                    .into_iter()
                    .map(|key| {
                        let (x, y, width, height) = layout.import_rect(&panel, key);
                        (key, layout.accessible_rect(x, y, width, height))
                    })
                    .collect();
                for (key, y, h) in [
                    (100, 139, 18),
                    (101, 161, 17),
                    (102, 183, 16),
                    (103, 249, 16),
                    (104, 309, 52),
                ] {
                    areas.push((key, layout.accessible_rect(l, t + y, w, h)));
                }
                for (i, (key, bounds)) in areas.iter().enumerate() {
                    assert!(
                        bounds.x >= 0. && bounds.y >= 0. && bounds.width > 0. && bounds.height > 0.
                    );
                    assert!(
                        bounds.x + bounds.width <= width as f64
                            && bounds.y + bounds.height <= height as f64
                    );
                    for (other, rhs) in &areas[i + 1..] {
                        assert!(
                            bounds.x + bounds.width <= rhs.x
                                || rhs.x + rhs.width <= bounds.x
                                || bounds.y + bounds.height <= rhs.y
                                || rhs.y + rhs.height <= bounds.y,
                            "saved archive overlap {key}/{other} at {width}x{height} dpi={dpi}"
                        );
                    }
                }
                assert!(!panel.visible(5));
                for key in [16, 25, 12] {
                    let (x, y, w, h) = layout.import_rect(&panel, key);
                    let bounds = layout.accessible_rect(x, y, w, h);
                    assert_eq!(
                        layout.import_hit(
                            &panel,
                            (bounds.x + bounds.width / 2.) as i32,
                            (bounds.y + bounds.height / 2.) as i32
                        ),
                        Some(key)
                    );
                }
            }
        }
    }

    #[test]
    fn history_list_and_plan_fit_without_covering_rows_paging_status_or_actions() {
        for (width, height) in [(880, 520), (1024, 640), (1280, 720)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::new(width, height, dpi);
                let (l, t, w) = layout.import_area();
                for browsing in [true, false] {
                    let keys: &[usize] = if browsing {
                        &[
                            0, 1, 2, 3, 5, 9, 10, 12, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
                        ]
                    } else {
                        &[
                            0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 25,
                        ]
                    };
                    let mut areas: Vec<_> = keys
                        .iter()
                        .map(|&key| {
                            let (x, y, w, h) = layout.history_import_rect(browsing, key);
                            (key, layout.accessible_rect(x, y, w, h))
                        })
                        .collect();
                    areas.push((100, layout.accessible_rect(l, t + 326, w, 38)));
                    if browsing {
                        areas.push((101, layout.accessible_rect(l + 160, t + 295, w - 320, 28)));
                    } else {
                        for (key, y) in [(101, 176), (102, 193), (103, 258)] {
                            areas.push((key, layout.accessible_rect(l, t + y, w, 14)));
                        }
                    }
                    for (index, (key, area)) in areas.iter().enumerate() {
                        assert!(
                            area.x >= 0. && area.y >= 0. && area.width > 0. && area.height > 0.
                        );
                        assert!(area.x + area.width <= width as f64);
                        assert!(area.y + area.height <= height as f64);
                        for (other, rhs) in &areas[index + 1..] {
                            assert!(
                                area.x + area.width <= rhs.x
                                    || rhs.x + rhs.width <= area.x
                                    || area.y + area.height <= rhs.y
                                    || rhs.y + rhs.height <= area.y,
                                "history overlap {key}/{other} at {width}x{height} dpi={dpi} browsing={browsing}"
                            );
                        }
                    }
                }
            }
        }
    }
}
