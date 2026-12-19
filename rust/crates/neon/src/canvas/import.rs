//! Shared logical geometry for offline profile and detached-draft transfer.
use super::*;
use crate::accessibility::Bounds;
use crate::win::import::Panel;

fn folder_label(panel: &Panel, key: usize) -> String {
    match [&panel.from, &panel.profile, &panel.to][key - 3] {
        Some(path) => path.to_string_lossy().into_owned(),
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
        let (l, t, w) = self.import_area();
        let third = (w - 20) / 3;
        let bottom = t + if panel.draft { 369 } else { 364 };
        match index {
            0..=2 => (l + (third + 10) * index as i32, t, third, 40),
            5 if panel.draft => (l, t + 135, w, 41),
            3..=5 => (l, t + 87 + (index as i32 - 3) * 48, w, 41),
            6..=8 if panel.draft => (l + (third + 10) * (index as i32 - 6), t + 207, third, 34),
            6..=8 => (l + (third + 10) * (index as i32 - 6), t + 261, third, 36),
            9 => (l, bottom, 155, 45),
            11 => (l + 173, bottom, w - 445, 45),
            12 => (l + w - 268, t + 45, 268, 30),
            13..=15 => (l + (third + 10) * (index as i32 - 13), t + 273, third, 34),
            _ => (l + w - 254, bottom, 254, 45),
        }
    }

    pub fn import_hit(&self, panel: &Panel, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.logical_point(x, y);
        (0..16).find(|&i| {
            let (l, t, w, h) = self.import_rect(panel, i);
            panel.visible(i) && (l..l + w).contains(&x) && (t..t + h).contains(&y)
        })
    }

    pub fn accessible_import(&self, panel: &Panel) -> Vec<(usize, Bounds, String)> {
        (0..16)
            .filter(|&key| panel.visible(key))
            .map(|key| {
                let (x, y, w, h) = self.import_rect(panel, key);
                let title = panel.title(key);
                let label = if (3..=5).contains(&key) {
                    format!("{title} · {}", folder_label(panel, key))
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

    pub fn accessible_import_status(&self) -> Bounds {
        let (l, t, w) = self.import_area();
        // The full accessible status also names the two summaries. Keep its
        // hit rectangle in the visible status strip, clear of selectable rows.
        self.accessible_rect(l, t + 309, w, 52)
    }
}

impl Canvas<'_> {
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
        let tips = [
            if p.draft {
                "Папка с previous-studio.json и резервом .bak."
            } else {
                "Создайте копию профиля или выберите готовую."
            },
            "Выберите исходную папку App\\playlist. Все 128 партий будут проверены перед копированием.",
            if p.skill {
                "Выберите папку с neon-performance3187.json. Профиль скопируется без активации."
            } else {
                "Выберите папку с neon-performance-results3187.json. Текущий рейтинг останется без изменений."
            },
        ];
        self.label(
            (l, t + 60, if p.tab == 0 { w - 280 } else { w }),
            tips[p.tab],
            14,
            500,
            MUTED,
            0,
        );
        if p.draft {
            for (index, summary) in p.draft_summaries().iter().enumerate() {
                self.label(
                    (l, t + 192 + index as i32 * 66, w),
                    summary,
                    13,
                    500,
                    MUTED,
                    0,
                );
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
                "Папка назначения · Pianino128"
            } else if p.skill {
                "Папка назначения · PianinoSkills"
            } else {
                "Папка назначения · PianinoResults"
            };
            self.label((l, t + 155, w), desc, 15, 600, MUTED, 0);
        }
        for i in 0..16 {
            if !p.visible(i) {
                continue;
            }
            let (x, y, bw, bh) = self.layout.import_rect(p, i);
            let chosen = p.chosen(i);
            let enabled = p.enabled(i);
            let primary = enabled && if p.draft && p.done { i == 11 } else { i == 10 };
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
            if (3..=5).contains(&i) {
                let text = folder_label(p, i);
                self.label((x + 16, cy, 151), &title, 15, 600, color, 0);
                self.label((x + 174, cy, bw - 190), &text, 15, 500, MUTED, 0);
            } else {
                let label = if i >= 6 && i != 12 && chosen {
                    format!("✓  {title}")
                } else {
                    title
                };
                self.label(
                    (x + 5, cy, bw - 10),
                    &label,
                    if i == 12 { 14 } else { 15 },
                    600,
                    color,
                    1,
                );
            }
        }
        let ink = if p.failed { 0xff929d } else { CYAN };
        let note = t + if p.draft { 328 } else { 318 };
        self.label((l, note, w), &p.note, 15, 600, ink, 0);
        self.label((l, note + 23, w), &p.detail, 14, 500, MUTED, 0);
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
                    let keys: Vec<_> = (0..16)
                        .filter(|&key| if draft { key != 4 } else { key < 13 })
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
}
