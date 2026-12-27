//! The same geometry feeds paint, pointer hit testing and UIA.
use super::*;
use crate::{export_plan::Version, win::workspace::export::Control};
use std::cell::RefCell;

thread_local! { static METRICS: RefCell<Letters> = RefCell::new(Letters::default()); }
struct Details {
    lines: Vec<String>,
    page: usize,
    pages: usize,
    size: i32,
    step: i32,
}

fn wrap(text: &str, width: i32, measure: &mut impl FnMut(&str) -> i32) -> Vec<String> {
    let mut result = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.into()
        } else {
            format!("{line} {word}")
        };
        if measure(&candidate) <= width {
            line = candidate;
            continue;
        }
        if !line.is_empty() {
            result.push(std::mem::take(&mut line));
        }
        for character in word.chars() {
            let mut candidate = line.clone();
            candidate.push(character);
            if !line.is_empty() && measure(&candidate) > width {
                result.push(std::mem::take(&mut line));
            }
            line.push(character);
        }
    }
    if !line.is_empty() {
        result.push(line);
    }
    result
}

fn row(width: i32, y: i32, count: usize, height: i32) -> Vec<Rect> {
    let available = width - 48;
    (0..count)
        .map(|i| {
            let start = available * i as i32 / count as i32;
            let end = available * (i + 1) as i32 / count as i32;
            Rect::new(
                24 + start,
                y,
                end - start - if i + 1 == count { 0 } else { 8 },
                height,
            )
        })
        .collect()
}
impl Layout {
    fn export_details(&self, app: &App) -> Details {
        let panel = app.workspace.export.as_ref().expect("export owner");
        let size = if self.h < 680 { 12 } else { 14 };
        let font = self.font_at(270, size);
        let step = font + 4;
        let capacity = ((self.h - 383 - 34) / step).max(1) as usize;
        let mut source = if panel.lines().is_empty() {
            vec![
                panel.status.clone(),
                if matches!(panel.format, crate::export_plan::Format::Stream(_)) {
                    "Выберите новое отдельное имя MIDI выбранного потока. Просмотрите ограничения преобразования; существующие файлы не заменяются."
                } else if panel.contextual() {
                    "Выберите новое отдельное имя. Исходный материал сохраняется точно; существующие файлы не заменяются."
                } else {
                    "Новое имя создаёт копию. Существующий файл требует просмотра и отдельного подтверждения замены."
                }.into(),
            ]
        } else {
            panel.lines().to_vec()
        };
        if let Some(path) = &panel.path {
            source.push(format!("Путь: {}", path.display()));
        }
        let lines = METRICS.with(|cache| {
            let mut letters = cache.borrow_mut();
            let mut measure = |text: &str| {
                letters
                    .measure(text, font, 500, self.scale)
                    .map_or(i32::MAX / 16, |(width, _)| {
                        (width as f32 / self.scale).ceil() as i32
                    })
            };
            source
                .iter()
                .flat_map(|line| wrap(line, self.w - 72, &mut measure))
                .collect::<Vec<_>>()
        });
        let pages = lines.len().div_ceil(capacity).max(1);
        let page = panel.detail_page.min(pages - 1);
        Details {
            lines: lines
                .into_iter()
                .skip(page * capacity)
                .take(capacity)
                .collect(),
            page,
            pages,
            size,
            step,
        }
    }
    pub(crate) fn export_actions(&self, app: &App) -> Vec<(Action, Rect, String)> {
        let Some(panel) = &app.workspace.export else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, &format) in panel.formats().iter().enumerate() {
            out.push((
                Action::ExportControl(Control::Format(format)),
                if panel.contextual() {
                    Rect::new(24, 110, self.w - 48, 30)
                } else {
                    row(self.w, 110 + (i / 3) as i32 * 36, 3, 30)[i % 3]
                },
                format.label().into(),
            ));
        }
        for (rect, version) in row(self.w, 184, 3, 30).into_iter().zip(Version::ALL) {
            out.push((
                Action::ExportControl(Control::Version(version)),
                rect,
                version.label().into(),
            ));
        }
        let path = panel.path.as_ref().map_or_else(
            || "Выбрать имя и папку…".into(),
            |path| format!("Файл: {}", path.display()),
        );
        out.push((
            Action::ExportControl(Control::Destination),
            Rect::new(
                24,
                222,
                self.w - if panel.contextual() { 48 } else { 288 },
                32,
            ),
            path,
        ));
        if !panel.contextual() {
            out.push((
                Action::ExportControl(Control::Replacement),
                Rect::new(self.w - 256, 222, 232, 32),
                if panel.replacement {
                    "✓ Замена существующего"
                } else {
                    "Замена существующего"
                }
                .into(),
            ));
        }
        let details = self.export_details(app);
        if details.page > 0 {
            out.push((
                Action::ExportControl(Control::Details(details.page - 1)),
                Rect::new(self.w - 244, self.h - 145, 102, 22),
                "← Состав".into(),
            ));
        }
        if details.page + 1 < details.pages {
            out.push((
                Action::ExportControl(Control::Details(details.page + 1)),
                Rect::new(self.w - 134, self.h - 145, 98, 22),
                "Состав →".into(),
            ));
        }
        out.push((
            Action::ExportControl(Control::Acknowledge),
            Rect::new(24, self.h - 105, self.w - 48, 29),
            if panel.acknowledged {
                "✓ Подтверждаю перечисленные ограничения формата"
            } else {
                "Подтвердить перечисленные ограничения формата"
            }
            .into(),
        ));
        let bottom = row(self.w, self.h - 64, 3, 40);
        if panel.confirming {
            // Consent is in a different slot from the initial Replace action:
            // double-clicking that action cannot consent to the overwrite.
            out.push((
                Action::ExportControl(Control::ConfirmReplace),
                bottom[0],
                "Да, заменить этот файл".into(),
            ));
            out.push((
                Action::ExportControl(Control::Cancel),
                bottom[2],
                "Не заменять".into(),
            ));
        } else {
            let controls = [
                Control::Preview,
                panel.publication_control(),
                Control::Cancel,
            ];
            let labels = [
                "Просмотреть результат",
                if controls[1] == Control::Replace {
                    "Заменить существующий…"
                } else {
                    "Сохранить"
                },
                if panel.busy() {
                    "Отменить операцию"
                } else {
                    "Вернуться"
                },
            ];
            for ((rect, control), label) in bottom.into_iter().zip(controls).zip(labels) {
                out.push((Action::ExportControl(control), rect, label.into()));
            }
        }
        out
    }
    pub(crate) fn export_text(
        &self,
        app: &App,
    ) -> Vec<(String, crate::accessibility::Bounds, String)> {
        let Some(panel) = &app.workspace.export else {
            return Vec::new();
        };
        let details = self.export_details(app);
        let mut out = details
            .lines
            .into_iter()
            .enumerate()
            .map(|(i, text)| {
                (
                    if panel.lines().is_empty() && details.page == 0 && i == 0 {
                        "screen.status".into()
                    } else {
                        format!("export.composition.{}.{i}", panel.generation)
                    },
                    self.accessible_rect(
                        36,
                        270 + i as i32 * details.step,
                        self.w - 72,
                        details.step,
                    ),
                    text,
                )
            })
            .collect::<Vec<_>>();
        out.push((
            "export.composition.page".into(),
            self.accessible_rect(36, self.h - 146, self.w - 300, 24),
            format!(
                "Состав и ограничения · страница {} из {}",
                details.page + 1,
                details.pages
            ),
        ));
        out
    }
}
impl Canvas<'_> {
    pub(in crate::canvas) fn export_screen(&mut self, app: &App) {
        let Some(panel) = &app.workspace.export else {
            return;
        };
        self.label(
            (24, 85, self.layout.w - 48),
            if panel.confirming {
                "Подтверждение замены файла"
            } else if panel.contextual() {
                "События MIDI → Сохранить исходный материал"
            } else {
                "Композиция → Экспорт и сохранение"
            },
            20,
            700,
            WHITE,
            0,
        );
        self.panel(
            24,
            264,
            self.layout.w - 48,
            self.layout.h - 383,
            if panel.confirming { 0xff879e } else { CYAN },
        );
        let details = self.layout.export_details(app);
        let small = self.layout.h < 680;
        for (i, line) in details.lines.iter().enumerate() {
            self.label(
                (
                    36,
                    270 + details.step / 2 + i as i32 * details.step,
                    self.layout.w - 72,
                ),
                line,
                details.size,
                500,
                if panel.error { 0xff879e } else { WHITE },
                0,
            );
        }
        self.label(
            (36, self.layout.h - 134, self.layout.w - 300),
            &format!(
                "Состав и ограничения · {} / {}",
                details.page + 1,
                details.pages
            ),
            12,
            500,
            MUTED,
            0,
        );
        for (action, rect, label) in self.layout.export_actions(app) {
            let Action::ExportControl(control) = action else {
                continue;
            };
            let enabled = panel.enabled(control);
            let selected = panel.selected(control) == Some(true);
            self.round(
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                7,
                if matches!(control, Control::Replace | Control::ConfirmReplace) && enabled {
                    0x512d39
                } else if selected {
                    0x20465c
                } else {
                    SURFACE
                },
            );
            if app.workspace.focus == Some(action) {
                self.bar(rect.x, rect.y + rect.height - 2, rect.width, 2, PURPLE);
            }
            if app.workspace.hover == Some(action) && enabled {
                self.bar(rect.x + 3, rect.y, rect.width - 6, 1, CYAN);
            }
            let size = if matches!(control, Control::Details(_)) {
                11
            } else if small {
                13
            } else {
                14
            };
            let weight = if selected { 700 } else { 500 };
            let label = if self.measured(&label, size, weight, rect.y) > rect.width - 16 {
                let chars = label.chars().collect::<Vec<_>>();
                let (mut low, mut high) = (0, chars.len());
                while low < high {
                    let middle = (low + high).div_ceil(2);
                    let candidate = chars[..middle].iter().collect::<String>() + "…";
                    if self.measured(&candidate, size, weight, rect.y) <= rect.width - 16 {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                chars[..low].iter().collect::<String>() + "…"
            } else {
                label
            };
            self.label(
                (rect.x + 8, rect.y + rect.height / 2, rect.width - 16),
                &label,
                size,
                weight,
                if !enabled {
                    MUTED
                } else if selected || control == Control::Save {
                    CYAN
                } else {
                    WHITE
                },
                1,
            );
        }
    }
}
