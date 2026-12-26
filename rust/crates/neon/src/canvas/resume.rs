use super::*;
use crate::win::music::{
    Pane, Panel,
    ResumeAction::{self, *},
};
const TOP: i32 = 194;
type Button = (ResumeAction, i32, i32, i32, &'static str);
impl Layout {
    pub(crate) fn resume_preview_rect(&self) -> Option<(i32, i32, i32, i32)> {
        // Keep the footer and the two existing choices intact at 880 × 520.
        // Smaller legacy windows retain the same excerpt in the draft's UIA
        // help text rather than painting it over a footer action or message.
        let top = TOP + 196;
        (top + 22 < self.h - 104).then_some((36, top, self.w - 72, 22))
    }
    pub(super) fn resume_buttons(&self) -> [Button; 4] {
        let (w, b) = (self.w, self.h - 48);
        [
            (Continue, w - 261, TOP, 195, "Продолжить"),
            (Draft, w - 261, TOP + 133, 195, "Вернуть черновик"),
            (Leave, 36, b, 142, "К списку"),
            (Refresh, w - 196, b, 160, "Обновить"),
        ]
    }
    pub fn resume_hit(&self, x: i32, y: i32) -> Option<ResumeAction> {
        let (x, y) = self.logical_point(x, y);
        self.resume_buttons()
            .into_iter()
            .find(|&(_, left, cy, width, _)| {
                (left..left + width).contains(&x) && (cy - y).abs() <= 18
            })
            .map(|b| b.0)
    }
}
impl Canvas<'_> {
    pub(super) fn resume(&mut self, p: &Panel, r: &Pane) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label((298, 32, w - 334), "Возврат к работе", 18, 700, WHITE, 0);
        self.label(
            (36, 103, w - 72),
            if self.layout.workspace {
                "Возврат к работе · звук включится после запуска воспроизведения."
            } else {
                "Звук включится только после запуска воспроизведения."
            },
            15,
            600,
            MUTED,
            0,
        );
        let (song, position) = match (&r.title, r.song) {
            (Some(name), Some(c)) => {
                let ms = u128::from(c.frame) * 1000 / u128::from(pianino_preview::RATE);
                (
                    name.as_str(),
                    format!(
                        "Позиция   {:02}:{:02}.{:03}     ·     Запись №{}",
                        ms / 60000,
                        ms / 1000 % 60,
                        ms % 1000,
                        c.id
                    ),
                )
            }
            (_, Some(_)) => ("Запись недоступна", "Проверьте версию в библиотеке.".into()),
            _ => (
                "Позиция ещё не сохранена",
                "Откройте композицию из «Моей музыки».".into(),
            ),
        };
        let (title, info) = if let Some(e) = &r.entry {
            (
                e.title.as_str(),
                format!(
                    "{}     ·     {}",
                    super::versions::local_date(e.timestamp_ms),
                    e.reason.label()
                ),
            )
        } else if r.pin.is_some() {
            (
                "Копия недоступна",
                "Выберите другую копию в разделе «Версии».".into(),
            )
        } else {
            (
                "Черновика пока нет",
                "Студия создаёт копию при правках и перед сменой партии.".into(),
            )
        };
        for (y, heading, name, sub, color) in [
            (TOP, "Последняя открытая партия", song, position, CYAN),
            (TOP + 133, "Защитная копия", title, info, 0xc5b6ff),
        ] {
            self.panel(
                36,
                y - 58,
                w - 72,
                116,
                if r.focus == if y == TOP { Continue } else { Draft } {
                    color
                } else {
                    BORDER
                },
            );
            self.label((59, y - 31, w - 340), heading, 14, 700, color, 0);
            self.label((59, y, w - 340), name, 20, 700, WHITE, 0);
            self.label((59, y + 31, w - 340), &sub, 14, 600, MUTED, 0);
        }
        if let (Some(preview), Some((x, y, width, height))) =
            (&r.preview, self.layout.resume_preview_rect())
        {
            self.label(
                (x, y + height / 2, width),
                &format!(
                    "{}: {}",
                    if preview.pending.is_some() {
                        "Правки"
                    } else {
                        "Текст"
                    },
                    preview.text
                ),
                14,
                500,
                MUTED,
                0,
            );
        }
        let message = if p.message.is_empty() {
            "Черновик откроется в отдельном файле. Текущая партия останется в истории."
        } else {
            &p.message
        };
        self.label(
            (36, h - 91, w - 72),
            message,
            14,
            600,
            if p.error { 0xff92a5 } else { MUTED },
            0,
        );
        for (cmd, x, y, width, label) in self.layout.resume_buttons() {
            let enabled = match cmd {
                Continue => r.title.is_some(),
                Draft => r.entry.is_some(),
                _ => true,
            };
            let main = enabled && cmd == Continue;
            if r.focus == cmd {
                self.round(x - 2, y - 20, width + 4, 40, 12, PURPLE);
            }
            self.cta(x, y - 18, width, 36, main);
            self.label(
                (x + 4, y, width - 8),
                label,
                14,
                700,
                if main {
                    BG
                } else if enabled {
                    WHITE
                } else {
                    MUTED
                },
                1,
            );
        }
    }
}
