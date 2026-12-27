//! E07 painting, pointer targets and UIA share the same event controls.
use super::*;
use crate::notes::archive as a;

struct Control(usize, i32, i32, i32, &'static str);
impl Layout {
    fn archive_controls(&self, app: &App) -> Vec<Control> {
        let b = &app.book;
        let mut buttons = vec![Control(
            27,
            36,
            self.h - 50,
            151,
            if b.archive.menu {
                "Назад  Esc"
            } else {
                "К нотам  Esc"
            },
        )];
        if b.archive.menu {
            let mut actions = vec![(a::SAVE_STREAM, "MIDI выбранного потока")];
            if b.original_book().archive.full_midi() {
                actions.push((a::ORIGINAL, "Точная копия исходного MIDI"));
            } else if let Some(kind) = b.original_book().archive.source_copy {
                actions.push((a::EXACT_SOURCE, kind.label()));
            }
            actions.push((
                a::EDITED,
                if b.project.sheet().is_none() {
                    "Рабочий MIDI с правками"
                } else {
                    "Рабочий текст с правками"
                },
            ));
            actions.push((a::PROJECT, "Проект .pianino со всеми слоями"));
            for (i, (key, title)) in actions.into_iter().enumerate() {
                buttons.push(Control(key, 56, 160 + i as i32 * 54, self.w - 112, title));
            }
            buttons.push(Control(
                a::MATERIAL,
                self.w - 260,
                self.h - 50,
                224,
                "К событиям",
            ));
            return buttons;
        }
        let half = (self.w - 88) / 2;
        buttons.push(Control(a::DOCUMENT, 36, 144, half, "Партия из документа"));
        buttons.push(Control(
            a::WORKSPACE,
            52 + half,
            144,
            half,
            "Исходник рабочей области",
        ));
        let width = (self.w - 108) / 4;
        for (i, (key, title)) in [
            (a::PREVIOUS, "Предыдущее  ←"),
            (a::NEXT, "Следующее  →"),
            (
                a::LISTEN,
                if app.audition_kind() == Some(b.archive.selected as u8 + 3) {
                    "Сначала"
                } else {
                    "Слушать"
                },
            ),
            (a::MATERIAL, "Сохранить материал"),
        ]
        .into_iter()
        .enumerate()
        {
            buttons.push(Control(
                key,
                36 + i as i32 * (width + 12),
                self.h - 141,
                width,
                title,
            ));
        }
        if let Some((_, player)) = &app.audition {
            buttons.push(Control(
                sc::PAUSE,
                self.w - 388,
                self.h - 50,
                190,
                if player.read().0 == Phase::Paused {
                    "Продолжить"
                } else {
                    "Пауза"
                },
            ));
        }
        buttons.push(Control(a::SOUND, 205, self.h - 50, 230, "Звучание и WAV"));
        if app.audition.is_some() || app.audition_busy() {
            buttons.push(Control(sc::STOP, self.w - 185, self.h - 50, 149, "Стоп"));
        }
        buttons
    }
    pub fn archive_keys(&self, app: &App) -> Vec<usize> {
        self.archive_controls(app)
            .into_iter()
            .map(|control| control.0)
            .collect()
    }
    pub fn accessible_archive(&self, app: &App) -> Vec<accessibility::Area<usize>> {
        self.archive_controls(app)
            .into_iter()
            .map(|Control(key, x, y, width, title)| {
                (
                    key,
                    self.accessible_rect(x, y - 20, width, 40),
                    title.into(),
                )
            })
            .collect()
    }
    pub fn accessible_archive_detail(&self, line: usize) -> crate::accessibility::Bounds {
        self.accessible_rect(56, 237 + line as i32 * 29, self.w - 112, 26)
    }
    pub fn accessible_archive_summary(&self, line: usize) -> crate::accessibility::Bounds {
        self.accessible_rect(36, 175 + line as i32 * 25, self.w - 72, 26)
    }
    pub(super) fn archive_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        self.archive_controls(app)
            .into_iter()
            .find(|b| {
                (b.1..b.1 + b.3).contains(&x)
                    && (y - b.2).abs() <= 20
                    && app.book.archive.enabled(b.0, &app.book)
            })
            .map(|b| b.0)
    }
}
impl Canvas<'_> {
    pub(super) fn archive(&mut self, app: &App) {
        let (w, h) = (self.layout.w, self.layout.h);
        let b = &app.book;
        self.label(
            (36, 96, w - 72),
            if b.archive.menu {
                "Сохранить материал"
            } else {
                "События MIDI и экспорт"
            },
            23,
            700,
            WHITE,
            0,
        );
        if b.archive.menu {
            self.label(
                (36, h - 163, w - 72),
                "Создаётся отдельный файл. Исходник и текущий проект остаются на месте.",
                14,
                600,
                MUTED,
                0,
            );
            self.label(
                (36, h - 134, w - 72),
                "MIDI с правками сохраняет сообщения MIDI; фортепианная проекция — другой формат.",
                14,
                500,
                MUTED,
                0,
            );
        } else {
            self.label(
                (36, 188, w - 72),
                &b.archive.summary_line(),
                15,
                600,
                MUTED,
                0,
            );
            self.label(
                (36, 213, w - 72),
                &b.original_book().archive.material_line(),
                14,
                500,
                MUTED,
                0,
            );
            self.panel(36, 230, w - 72, h - 400, PURPLE);
            for (line, text) in b.archive.detail(b.root()).into_iter().enumerate() {
                self.label(
                    (56, 250 + line as i32 * 29, w - 112),
                    &text,
                    if line == 0 { 17 } else { 15 },
                    if line == 0 { 700 } else { 500 },
                    if line == 0 { WHITE } else { MUTED },
                    0,
                );
            }
        }
        let info = b
            .export_note
            .as_deref()
            .or(b.message)
            .unwrap_or(b.archive.notice());
        self.label(
            (36, h - 98, w - 72),
            info,
            14,
            600,
            if b.error { 0xff92a5 } else { MUTED },
            0,
        );
        self.bar(36, h - 79, w - 72, 1, 0x292743);
        for Control(key, x, y, width, title) in self.layout.archive_controls(app) {
            let enabled = b.archive.enabled(key, b);
            let selected = key == a::DOCUMENT + b.archive.selected && !b.archive.menu;
            if enabled && (app.hover == Some(key + 4) || b.archive.focus == key) {
                self.round(
                    x - 2,
                    y - 22,
                    width + 4,
                    44,
                    13,
                    if selected { PURPLE } else { CYAN },
                );
            }
            self.cta(x, y - 20, width, 40, selected);
            self.action_label(
                (x, y, width),
                title,
                if !enabled {
                    MUTED
                } else if selected {
                    BG
                } else {
                    WHITE
                },
            );
        }
    }
}
