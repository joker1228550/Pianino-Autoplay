//! Stored MIDI streams stay independent of the editable keyboard arrangement.
use super::*;
use pianino_midi::legacy_stream::{self, Stream};

const SOURCES: [Stream; 2] = [Stream::MidiEvents, Stream::SourceData];
struct Control(usize, i32, i32, i32, &'static str);
impl Layout {
    fn archive_card(&self, i: usize) -> (i32, i32, i32, i32) {
        let w = (self.w - 88) / 2;
        (36 + i as i32 * (w + 16), 130, w, self.h - 288)
    }
    fn archive_controls(&self, app: &App) -> Vec<Control> {
        let mut buttons = vec![Control(27, 36, self.h - 50, 151, "К нотам  Esc")];
        if let Some((_, p)) = &app.audition {
            buttons.push(Control(
                sc::PAUSE,
                self.w - 388,
                self.h - 50,
                190,
                if p.read().0 == Phase::Paused {
                    "Продолжить"
                } else {
                    "Пауза"
                },
            ));
            buttons.push(Control(sc::STOP, self.w - 185, self.h - 50, 149, "Стоп"));
        }
        if app.audition.is_none() && app.audition_busy() {
            buttons.push(Control(sc::STOP, self.w - 185, self.h - 50, 149, "Стоп"));
        }
        for (i, which) in SOURCES.into_iter().enumerate() {
            if legacy_stream::count(app.book.root(), which) == 0 {
                continue;
            }
            let (x, y, w, h) = self.archive_card(i);
            let half = (w - 52) / 2;
            buttons.push(Control(
                0x41 + i,
                x + 20,
                y + h - 42,
                half,
                if app
                    .audition
                    .as_ref()
                    .is_some_and(|(s, _)| *s == i as u8 + 3)
                {
                    "Сначала"
                } else {
                    "Слушать"
                },
            ));
            buttons.push(Control(
                sc::SAVE_A + i,
                x + 32 + half,
                y + h - 42,
                half,
                "Сохранить MIDI",
            ));
        }
        buttons
    }
    pub(super) fn archive_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        self.archive_controls(app)
            .into_iter()
            .find(|b| (b.1..b.1 + b.3).contains(&x) && (y - b.2).abs() <= 20)
            .map(|b| b.0)
    }
}
impl Canvas<'_> {
    pub(super) fn archive(&mut self, app: &App) {
        let (w, h) = (self.layout.w, self.layout.h);
        let b = &app.book;
        self.label((36, 96, w - 385), "События MIDI", 23, 700, WHITE, 0);
        self.label(
            (w - 348, 96, 312),
            "Правки нот сюда не переносятся",
            14,
            600,
            MUTED,
            2,
        );
        for (i, which) in SOURCES.into_iter().enumerate() {
            let (x, y, width, height) = self.layout.archive_card(i);
            let color = if i == 0 { PURPLE } else { CYAN };
            let accent = mix(SURFACE, color, 1, 6);
            let count = legacy_stream::count(b.root(), which);
            self.panel(x, y, width, height, color);
            self.round(x + 20, y + 18, 34, 30, 9, accent);
            self.label(
                (x + 20, y + 33, 34),
                if i == 0 { "A" } else { "B" },
                16,
                700,
                color,
                1,
            );
            self.label(
                (x + 66, y + 33, width - 82),
                if i == 0 {
                    "Партия из документа"
                } else {
                    "Исходник рабочей области"
                },
                if width < 440 { 17 } else { 20 },
                700,
                WHITE,
                0,
            );
            if count == 0 {
                self.label(
                    (x + 20, y + height / 2, width - 40),
                    "В файле нет этого потока",
                    16,
                    600,
                    MUTED,
                    1,
                );
                continue;
            }
            let stats = &b.stream_stats[i];
            self.label(
                (x + 20, y + 70, width - 40),
                &format!("{} сообщений    /    Нажатий  {}", count, stats.notes),
                15,
                600,
                MUTED,
                0,
            );
            let low = y + height - 82;
            let span = width - 40;
            self.bar(x + 20, low, span, 1, accent);
            for (j, velocity) in stats.bars.into_iter().enumerate() {
                if velocity == 0 {
                    continue;
                }
                let value = (i32::from(velocity) * (height - 174).min(150) / 127).max(3);
                let left = j as i32 * span / 64;
                let right = (j as i32 + 1) * span / 64;
                self.round(
                    x + 20 + left,
                    low - value,
                    (right - left - 2).max(2),
                    value,
                    2,
                    color,
                );
            }
        }
        self.label((36,h-125,w-72),"Высота столбиков показывает силу нажатия. При прослушивании звучит фортепиано без ударных.",14,500,MUTED,0);
        let info = b.export_note.as_deref().or(b.message).unwrap_or(
            "В MIDI сохраняются все каналы и сообщения. Карта темпа исходного файла недоступна.",
        );
        self.label(
            (36, h - 98, w - 72),
            info,
            14,
            600,
            if b.error {
                0xff92a5
            } else if b.export_note.is_some() {
                CYAN
            } else {
                MUTED
            },
            0,
        );
        self.bar(36, h - 79, w - 72, 1, 0x292743);
        if let Some((s, p)) = &app.audition {
            let state = if p.read().0 == Phase::Paused {
                "Пауза"
            } else {
                "Воспроизведение"
            };
            self.label(
                (205, h - 50, w - 606),
                &format!("{}   /   {state}", if *s == 3 { "A" } else { "B" }),
                15,
                700,
                if *s == 3 { PURPLE } else { CYAN },
                0,
            );
        }
        for Control(id, x, y, width, name) in self.layout.archive_controls(app) {
            let on = matches!(id, 0x41 | 0x42);
            if app.hover == Some(id + 4) {
                self.round(
                    x - 2,
                    y - 22,
                    width + 4,
                    44,
                    13,
                    if on { PURPLE } else { CYAN },
                );
            }
            self.cta(x, y - 20, width, 40, on);
            let title = app.keys.caption(sc::ARCHIVE, id, name);
            self.action_label((x, y, width), &title, if on { BG } else { WHITE });
        }
    }
}
