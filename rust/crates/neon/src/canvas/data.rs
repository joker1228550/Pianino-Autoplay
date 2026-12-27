//! Shared Neon painting and hit geometry for the storage panel.
use super::*;
use crate::win::data::{Hit, Menu, Panel, Stage};
use pianino_neon::maintenance::Mode;

#[cfg(test)]
mod tests;

const LEFT: i32 = 28;
const TABLE_TOP: i32 = 240;
const ROW: i32 = 28;

impl Layout {
    pub(crate) fn data_visible_rows(&self) -> usize {
        ((self.h - 196 - TABLE_TOP) / ROW).max(1) as usize
    }

    fn data_rect(&self, hit: Hit) -> [i32; 4] {
        match hit {
            Hit::Native => [LEFT, 78, 258, 34],
            Hit::Legacy => [298, 78, 340, 34],
            Hit::Path => [self.w - 158, 122, 130, 44],
            Hit::Contents => [652, 78, self.w - 680, 34],
            Hit::Related => [400, 176, self.w - 512, 32],
            Hit::Backup | Hit::BrowserOnline => [LEFT, 218, self.w - 56, 44],
            Hit::Migrate | Hit::BrowserVirtual => [LEFT, 274, self.w - 56, 44],
            Hit::Browser => [LEFT, 330, self.w - 56, 44],
            Hit::Search => [LEFT, 176, 356, 32],
            Hit::List => [
                LEFT,
                TABLE_TOP,
                self.w - 56,
                self.data_visible_rows() as i32 * ROW,
            ],
            Hit::Up => [self.w - 104, 178, 34, 28],
            Hit::Down => [self.w - 64, 178, 34, 28],
            Hit::Back => [LEFT, self.h - 58, 144, 38],
            Hit::Cancel => [184, self.h - 58, 164, 38],
            Hit::Confirm => [360, self.h - 58, (self.w - 650).clamp(200, 228), 38],
            Hit::Primary => [self.w - 278, self.h - 58, 250, 38],
            Hit::Row(index) => [LEFT, TABLE_TOP + index as i32 * ROW, self.w - 56, ROW - 3],
        }
    }

    pub(crate) fn data_hit(&self, panel: &Panel, x: i32, y: i32) -> Option<Hit> {
        let (x, y) = self.logical_point(x, y);
        let visible = self.data_visible_rows();
        if panel.menu == Menu::None
            && (LEFT..self.w - LEFT).contains(&x)
            && (TABLE_TOP..TABLE_TOP + visible as i32 * ROW).contains(&y)
        {
            let row = panel.scroll + ((y - TABLE_TOP) / ROW) as usize;
            return panel.rows().get(row).map(|_| Hit::Row(row));
        }
        [
            Hit::Native,
            Hit::Legacy,
            Hit::Path,
            Hit::Contents,
            Hit::Related,
            Hit::Backup,
            Hit::Migrate,
            Hit::Browser,
            Hit::BrowserOnline,
            Hit::BrowserVirtual,
            Hit::Search,
            Hit::Up,
            Hit::Down,
            Hit::Back,
            Hit::Cancel,
            Hit::Confirm,
            Hit::Primary,
        ]
        .into_iter()
        .find(|&hit| {
            if hit == Hit::Confirm && panel.stage() != Stage::Confirm {
                return false;
            }
            let [l, t, w, h] = self.data_rect(hit);
            panel.enabled(hit, visible) && (l..l + w).contains(&x) && (t..t + h).contains(&y)
        })
    }

    pub(crate) fn accessible_data_rect(
        &self,
        hit: Hit,
        scroll: usize,
    ) -> crate::accessibility::Bounds {
        let hit = match hit {
            Hit::Row(index) => Hit::Row(index.saturating_sub(scroll)),
            _ => hit,
        };
        let [x, y, w, h] = self.data_rect(hit);
        self.accessible_rect(x, y, w, h)
    }

    pub(crate) fn accessible_data_link_note(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(40, self.h - 116, self.w - 80, 54)
    }

    pub(crate) fn accessible_data_summary(&self, report: bool) -> crate::accessibility::Bounds {
        if report {
            self.accessible_rect(40, self.h - 188, self.w - 80, 114)
        } else {
            self.accessible_rect(40, 122, self.w - 224, 44)
        }
    }
}

fn button(
    canvas: &mut Canvas<'_>,
    panel: &Panel,
    hit: Hit,
    label: &str,
    primary: bool,
    chosen: bool,
) {
    let [x, y, w, h] = canvas.layout.data_rect(hit);
    let enabled = panel.enabled(hit, canvas.layout.data_visible_rows());
    let line = if enabled && panel.focus == hit {
        CYAN
    } else {
        BORDER
    };
    let fill = if primary && enabled {
        CYAN
    } else if chosen {
        0x17343c
    } else {
        SURFACE
    };
    canvas.round(x, y, w, h, 9, line);
    canvas.round(x + 1, y + 1, w - 2, h - 2, 8, fill);
    let color = if !enabled {
        MUTED
    } else if primary {
        BG
    } else if chosen {
        CYAN
    } else {
        WHITE
    };
    canvas.label((x + 8, y + h / 2, w - 16), label, 14, 600, color, 1);
}

impl Canvas<'_> {
    pub(super) fn data(&mut self, panel: &Panel) {
        let w = self.layout.w;
        let h = self.layout.h;
        self.label(
            (298, 32, w - 330),
            "Данные и место на диске",
            17,
            600,
            WHITE,
            0,
        );
        button(
            self,
            panel,
            Hit::Native,
            "Рабочий профиль · только обзор",
            false,
            panel.mode == Some(Mode::Native),
        );
        button(
            self,
            panel,
            Hit::Legacy,
            "Выбрать прежнюю установку…",
            false,
            panel.mode == Some(Mode::LegacyPortable),
        );
        button(
            self,
            panel,
            Hit::Contents,
            if panel.show_files {
                "Категории"
            } else {
                "Состав плана"
            },
            false,
            panel.show_files,
        );

        self.round(LEFT, 122, w - 196, 44, 8, SURFACE);
        let scope = panel.mode.map_or("Область не выбрана", Mode::label);
        let scope = if self.layout.workspace {
            format!("Данные и место на диске · {scope}")
        } else {
            scope.to_owned()
        };
        self.label((LEFT + 12, 134, w - 224), &scope, 11, 600, MUTED, 0);
        let path = panel.root.as_ref().map(|path| path.to_string_lossy());
        self.label(
            (LEFT + 12, 153, w - 224),
            path.as_deref()
                .unwrap_or("Выберите рабочий профиль или папку прежней переносимой установки"),
            13,
            500,
            WHITE,
            0,
        );
        button(self, panel, Hit::Path, "Полный путь", false, false);

        if panel.menu != Menu::None {
            self.label(
                (LEFT, 190, w - 56),
                if panel.menu == Menu::Browser {
                    "Кэш выбранного сайта"
                } else {
                    "Связанные действия"
                },
                17,
                600,
                WHITE,
                0,
            );
            for &hit in panel.menu.actions() {
                let label = match hit {
                    Hit::Backup => "Резервная копия · операции всей библиотеки…",
                    Hit::Migrate => "Перенос старых данных · независимый профиль…",
                    Hit::Browser => "Браузерный кэш · выбрать открытый сайт…",
                    Hit::BrowserOnline => "Online Sequencer · кэш в открытом окне сайта",
                    Hit::BrowserVirtual => "Virtual Piano · кэш в открытом окне сайта",
                    _ => unreachable!("related storage action"),
                };
                button(self, panel, hit, label, false, false);
            }
            for (index, line) in self
                .data_error_lines(&panel.note, w - 80)
                .iter()
                .take(3)
                .enumerate()
            {
                self.label(
                    (40, h - 108 + index as i32 * 17, w - 80),
                    line,
                    12,
                    400,
                    MUTED,
                    0,
                );
            }
            button(self, panel, Hit::Back, "Назад · Esc", false, false);
            return;
        }
        button(
            self,
            panel,
            Hit::Related,
            "Связанные действия…",
            false,
            false,
        );
        let [x, y, sw, sh] = self.layout.data_rect(Hit::Search);
        self.round(
            x,
            y,
            sw,
            sh,
            8,
            if panel.focus == Hit::Search {
                CYAN
            } else {
                BORDER
            },
        );
        self.round(x + 1, y + 1, sw - 2, sh - 2, 7, SURFACE);
        let search = if panel.query.is_empty() {
            "Поиск категории или файла · Ctrl+F"
        } else {
            &panel.query
        };
        self.label(
            (x + 12, y + sh / 2, sw - 24),
            search,
            14,
            400,
            if panel.query.is_empty() { MUTED } else { WHITE },
            0,
        );
        button(self, panel, Hit::Up, "↑", false, false);
        button(self, panel, Hit::Down, "↓", false, false);

        self.label(
            (66, 225, w - 536),
            if panel.show_files {
                "Файл из плана · Enter — сведения"
            } else {
                "Категория"
            },
            12,
            600,
            MUTED,
            0,
        );
        self.label((w - 444, 225, 90), "Файлы", 12, 600, MUTED, 2);
        self.label((w - 342, 225, 154), "Логические байты", 12, 600, MUTED, 2);
        self.label((w - 174, 225, 146), "Доступ", 12, 600, MUTED, 0);
        let rows = panel.rows();
        for (offset, row) in rows
            .iter()
            .skip(panel.scroll)
            .take(self.layout.data_visible_rows())
            .enumerate()
        {
            let y = TABLE_TOP + offset as i32 * ROW;
            let active = panel.focus == Hit::List && panel.cursor == panel.scroll + offset;
            self.round(
                LEFT,
                y,
                w - 56,
                ROW - 3,
                6,
                if active { CYAN } else { BORDER },
            );
            self.round(
                LEFT + 1,
                y + 1,
                w - 58,
                ROW - 5,
                5,
                if row.selected { 0x17343c } else { SURFACE },
            );
            if row.category.is_some() {
                self.round(
                    40,
                    y + 5,
                    16,
                    16,
                    3,
                    if row.selected { CYAN } else { MUTED },
                );
                if row.selected {
                    self.label((41, y + 13, 14), "✓", 13, 700, BG, 1);
                } else {
                    self.round(41, y + 6, 14, 14, 2, SURFACE);
                }
            }
            self.label((66, y + 13, w - 536), &row.name, 13, 500, WHITE, 0);
            let files = row
                .counts
                .map_or_else(|| "—".into(), |counts| counts.files.to_string());
            let bytes = row
                .counts
                .map_or_else(|| "—".into(), |counts| counts.logical_bytes.to_string());
            self.label((w - 444, y + 13, 90), &files, 13, 500, WHITE, 2);
            self.label((w - 342, y + 13, 154), &bytes, 13, 500, WHITE, 2);
            self.label(
                (w - 174, y + 13, 146),
                if row.category.is_some() {
                    if row.selected {
                        "Выбрано"
                    } else {
                        "Не выбрано"
                    }
                } else if row.file.is_some() {
                    "В плане"
                } else {
                    "Только обзор"
                },
                12,
                500,
                if row.category.is_some() { CYAN } else { MUTED },
                0,
            );
        }
        if rows.is_empty() {
            self.label(
                (LEFT + 12, TABLE_TOP + 24, w - 80),
                if !panel.query.is_empty() {
                    "Категории или файлы не найдены. Измените поиск."
                } else if panel.mode.is_none() {
                    "Выберите область, чтобы увидеть доступные действия."
                } else {
                    "Нажмите «Рассчитать», чтобы получить обзор файлов."
                },
                14,
                400,
                MUTED,
                0,
            );
        }

        let report_y = h - 188;
        self.round(LEFT, report_y, w - 56, 114, 10, SURFACE);
        let (title, lines, failed) = panel.report();
        self.label(
            (LEFT + 12, report_y + 15, w - 80),
            &title,
            14,
            600,
            if failed { 0xff929d } else { PURPLE },
            0,
        );
        let lines = if panel.error.is_some() {
            self.data_error_lines(&lines.join(" "), w - 80)
        } else {
            lines
        };
        for (index, line) in lines.iter().take(4).enumerate() {
            self.label(
                (LEFT + 12, report_y + 36 + index as i32 * 20, w - 80),
                line,
                13,
                400,
                WHITE,
                0,
            );
        }

        button(self, panel, Hit::Back, "Назад · Esc", false, false);
        if panel.busy() || panel.stage() == Stage::Confirm {
            button(
                self,
                panel,
                Hit::Cancel,
                if panel.busy() {
                    "Отменить задачу"
                } else {
                    "Отмена"
                },
                false,
                false,
            );
        } else {
            self.label(
                (184, h - 39, w - 476),
                "Tab · переход   Enter/Пробел · выбор",
                12,
                400,
                MUTED,
                0,
            );
        }
        if panel.stage() == Stage::Confirm {
            button(
                self,
                panel,
                Hit::Confirm,
                "Подтвердить очистку",
                true,
                false,
            );
        }
        button(
            self,
            panel,
            Hit::Primary,
            panel.primary_label(),
            panel.stage() != Stage::Confirm,
            false,
        );
    }

    fn data_error_lines(&self, text: &str, width: i32) -> Vec<String> {
        // Error text is bounded by the supervisor. Measure the same Neon
        // font at the same supersampling scale, preserving Russian words.
        let font = unsafe {
            CreateFontW(
                -(13. * self.layout.scale * 4.).round() as i32,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                3,
                0,
                wide("Manrope").as_ptr(),
            )
        };
        if font == 0 {
            return vec![text.into()];
        }
        let old = unsafe { SelectObject(self.dc, font) };
        let limit = (width as f32 * self.layout.scale * 4.).floor() as i32;
        let fits = |value: &str| {
            let value = wide(value);
            let mut rect = Rect::default();
            unsafe {
                DrawTextW(
                    self.dc,
                    value.as_ptr(),
                    (value.len() - 1) as i32,
                    &mut rect,
                    0x400 | 0x20 | 0x800,
                );
            }
            rect.r <= limit
        };
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let next = if line.is_empty() {
                word.into()
            } else {
                format!("{line} {word}")
            };
            if fits(&next) {
                line = next;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            for ch in word.chars() {
                let mut next = line.clone();
                next.push(ch);
                if !line.is_empty() && !fits(&next) {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(ch);
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        unsafe {
            SelectObject(self.dc, old);
            DeleteObject(font);
        }
        lines
    }
}
