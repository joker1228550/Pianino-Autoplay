//! Source inspection and draft editing reuse the studio surface. Buttons
//! and keyboard commands share IDs. Hit-testing uses logical, DPI-free units.
mod notation;
mod selection;
mod tracks;
use super::*;
use crate::notes::selection::PICK;
use crate::notes::tracks::OPEN;
use crate::{
    desk::pitch,
    notes::{Book, FIELD, FIELDS, SELECT},
};

const ROSE: u32 = 0xff92a5;
const GOLD: u32 = 0xffce89;

fn millis(us: u64) -> String {
    format!(
        "{}:{:02}.{:03}",
        us / 60_000_000,
        (us / 1_000_000) % 60,
        (us / 1000) % 1000
    )
}
pub(super) struct Button(pub usize, pub i32, pub i32, pub i32, pub &'static str);

impl Layout {
    pub(super) fn source_top(&self) -> i32 {
        self.source_reflow
            .map_or(if self.h < 600 { 129 } else { 155 }, |g| g.top)
    }
    pub(super) fn source_heading(&self) -> i32 {
        self.source_reflow.map_or(41, |g| g.heading)
    }
    pub(super) fn source_button_half(&self, y: i32, width: i32) -> i32 {
        if y == self.h - 49 {
            20
        } else if width <= 34 {
            14
        } else {
            16
        }
    }
    pub(super) fn source_list(&self, b: &Book) -> (usize, usize, i32) {
        let height = self.h - 150 - self.source_top();
        let rows = self.source_row_count();
        let first = b.first_row(rows);
        (
            first,
            (first + rows).min(b.project.ids().len()),
            self.source_reflow
                .map_or(((height - 43) / rows as i32).min(64), |g| g.stride),
        )
    }
    pub(super) fn source_row_count(&self) -> usize {
        self.source_reflow.map_or(
            ((self.h - 150 - self.source_top() - 43) / 42).clamp(3, 8) as usize,
            |g| g.rows,
        )
    }
    pub(super) fn source_column(&self) -> i32 {
        self.source_reflow
            .map_or((self.w * 29 / 100).clamp(267, 395), |g| g.column)
    }
    fn tracks_left(&self) -> i32 {
        (self.w - 660).clamp(214, 430)
    }
    fn writing_left(&self, b: &Book) -> i32 {
        self.w
            - if b.project.sheet().is_some() {
                698
            } else {
                543
            }
    }
    pub(super) fn source_buttons(&self, app: &App) -> Vec<Button> {
        let (w, h) = (self.w, self.h);
        let b = &app.book;
        let y = (64 + self.source_top()) / 2;
        let draft = b.draft.is_some();
        let mut out = vec![
            Button(
                27,
                36,
                h - 49,
                if !draft && w < 925 { 112 } else { 133 },
                if draft {
                    "Отмена  Esc"
                } else {
                    "Назад  Esc"
                },
            ),
            Button(
                13,
                w - 232,
                h - 49,
                196,
                if b.pick_focus || b.track_focus || b.text_focus {
                    "Правка"
                } else if draft {
                    "Применить  Enter"
                } else {
                    "Правка  Enter"
                },
            ),
            Button(
                0x41,
                w - 345,
                y,
                144,
                if b.batch.is_some() {
                    "До правки"
                } else {
                    "Исходник"
                },
            ),
            Button(
                0x42,
                w - 192,
                y,
                156,
                if draft {
                    "Черновик"
                } else {
                    "Результат"
                },
            ),
        ];
        if let Some((_, player)) = &app.audition {
            out.push(Button(
                sc::PAUSE,
                w - 500,
                y,
                145,
                if player.read().0 == Phase::Paused {
                    "Продолжить"
                } else {
                    "Пауза"
                },
            ));
        } else if !draft
            && b.root().sheet().is_some_and(|s| {
                !s.events.is_empty()
                    || s.workspace
                        .as_ref()
                        .is_some_and(|ws| !ws.source_events.is_empty())
            })
        {
            out.push(Button(sc::STREAMS, w - 500, y, 145, "События MIDI"));
        }
        for item in &mut out {
            if app
                .audition_kind()
                .is_some_and(|i| usize::from(i) + 0x40 == item.0)
            {
                item.0 = sc::STOP;
                item.4 = "Стоп";
            }
        }
        if draft {
            out.push(Button(
                crate::notes::roll_edit::OPEN,
                389,
                h - 49,
                (w - 645).min(235),
                "На пианоролле",
            ));
            if b.batch.is_none() && b.links().len() > 1 {
                out.push(Button(
                    0x47,
                    181,
                    h - 49,
                    194,
                    if b.group {
                        "Весь унисон"
                    } else {
                        "Одна нота"
                    },
                ))
            }
            let span = (w - 84) / 2;
            for i in 0..8 {
                let x = 36 + (i as i32 % 2) * (span + 12);
                let cy = self.field_y(i);
                out.push(Button(FIELD + 2 * i, x + span - 89, cy, 34, "−"));
                out.push(Button(FIELD + 2 * i + 1, x + span - 46, cy, 34, "+"));
            }
        } else {
            if b.can_open_legacy_text() {
                out.push(Button(
                    crate::notes::writing::OPEN_LEGACY,
                    36,
                    h - 122,
                    (self.writing_left(b) - 44).min(196),
                    if self.writing_left(b) < 204 {
                        "С паузами…"
                    } else {
                        "Текст с паузами"
                    },
                ));
            }
            if b.has_tracks() {
                let left = self.tracks_left();
                out.push(Button(
                    OPEN,
                    left,
                    y,
                    (w - 510 - left).min(150),
                    if b.track_focus {
                        "Дорожки  Enter"
                    } else {
                        "Дорожки"
                    },
                ));
            }
            if b.links().len() > 1 {
                out.push(Button(
                    9,
                    self.source_column() + 20,
                    self.source_top() + 28,
                    147,
                    "Источники  Tab",
                ))
            }
            let (x1, x2, x3, x4) = if w < 925 {
                (156, 252, 348, 481)
            } else {
                (178, 291, 404, 551)
            };
            out.push(Button(0x5a, x1, h - 49, x2 - x1 - 8, "Отмена"));
            out.push(Button(0x59, x2, h - 49, x3 - x2 - 8, "Повтор"));
            out.push(Button(0x53, x3, h - 49, x4 - x3 - 8, "Сохранить"));
            out.push(Button(
                PICK,
                x4,
                h - 49,
                (w - 240 - x4).min(153),
                if b.pick_focus {
                    "Выделить  Enter"
                } else {
                    "Выделить"
                },
            ));
            out.push(Button(
                crate::notes::writing::OPEN,
                self.writing_left(b),
                h - 122,
                165,
                if b.text_focus {
                    "Текст  Enter"
                } else if b.backup.is_some() {
                    "Текст нот"
                } else {
                    "Как текст…"
                },
            ));
            out.push(Button(
                0x52,
                w - 370,
                h - 122,
                164,
                if b.backup.is_some() && b.original_book().project.sheet().is_some()
                    || b.project.sheet().is_some()
                {
                    "Вернуть ноты"
                } else {
                    "Вернуть MIDI"
                },
            ));
            out.push(Button(
                0x49,
                w - 198,
                h - 122,
                162,
                if b.original_book().root().sheet().is_some() {
                    "Копия нот"
                } else {
                    "Копия MIDI"
                },
            ));
            if b.project.sheet().is_some() {
                out.push(Button(sc::EXPORT, w - 525, h - 122, 147, "С правками"));
            }
            if b.project.ids().len() > 3 {
                out.push(Button(
                    0x21,
                    self.source_column() - 95,
                    self.source_top() + 21,
                    32,
                    "↑",
                ));
                out.push(Button(
                    0x22,
                    self.source_column() - 57,
                    self.source_top() + 21,
                    32,
                    "↓",
                ));
            }
        }
        out
    }
    pub(super) fn field_y(&self, i: usize) -> i32 {
        let top = self.source_top() + 54;
        top + (2 * (i as i32 / 2) + 1) * (self.h - 139 - top) / 8
    }
    pub fn note_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let x = (x as f32 / self.scale) as i32 - self.offset;
        let y = (y as f32 / self.scale) as i32;
        let b = &app.book;
        if b.text.is_some() {
            return self.text_hit(app, x, y);
        }
        if b.streams {
            return self.archive_hit(app, x, y);
        }
        if let Some(r) = &b.rack {
            return self.track_hit(app, r, x, y);
        }
        if b.selecting() {
            return self.pick_hit(b, x, y);
        }
        if b.open {
            for Button(id, left, mid, width, _) in self.source_buttons(app) {
                if (left..left + width).contains(&x)
                    && (y - mid).abs() <= self.source_button_half(mid, width)
                {
                    return Some(id);
                }
            }
            if b.draft.is_none() && (36..self.source_column() - 12).contains(&x) {
                let (first, end, stride) = self.source_list(b);
                let dy = y - self.source_top() - self.source_heading();
                let i = first + dy.max(0) as usize / stride as usize;
                if dy >= 0 && i < end {
                    return Some(SELECT + i);
                }
            }
            return None;
        }
        let top = if self.h < 680 { 149 } else { 170 };
        let super::game::Button(_, left, _, width, _) = self.studio_nav_button(5);
        let (left, width) = if app.practice.is_some() {
            (self.w - 547, 106)
        } else {
            (left, width)
        };
        if !self.workspace && (left..left + width).contains(&x) && (y - top - 26).abs() < 18 {
            return Some(0x45);
        }
        if app.staged() {
            return None;
        }
        let original_index = |idx: usize| -> Option<usize> {
            let note = if let Some(review) = &app.game.active {
                *review.sources.get(idx)?.first()?
            } else if !app.sound.play_version {
                return b
                    .project
                    .original()
                    .notes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| app.practice.is_none() || n.channel != 9)
                    .nth(idx)
                    .map(|v| v.0);
            } else {
                b.project
                    .song()
                    .notes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| app.practice.is_none() || n.channel != 9)
                    .nth(idx)?
                    .0
            };
            Some(b.project.info(b.project.id_at(note)?)?.original)
        };
        let roll = Roll::new(self, app);
        let (start, stop) = keys::studio_window(app.frame, app.duration);
        let tones = app.chart.visible(start, stop);
        for tone in tones {
            let (l, t, width, height) = roll.rect(tone);
            if (l - 2..l + width + 2).contains(&x) && (t - 2..t + height + 2).contains(&y) {
                let i = app.chart.notes.partition_point(|n| n.start < tone.start);
                let offset = app.chart.notes[i..]
                    .iter()
                    .position(|n| std::ptr::eq(n, tone))?;
                return Some(SELECT + original_index(i + offset)?);
            }
        }
        if (self.h - 153 - if self.h < 680 { 76 } else { 96 }..self.h - 169).contains(&y) {
            let keyboard = studio_keys(app, self.w);
            for black in [true, false] {
                for pitch in keyboard.first..=keyboard.last {
                    let k = keyboard.key(pitch);
                    let top = self.h - 153 - if self.h < 680 { 76 } else { 96 };
                    if k.black != black
                        || !(k.x..k.x + k.width).contains(&x)
                        || (black && y > top + (self.h - 169 - top) * 3 / 5)
                    {
                        continue;
                    }
                    let (i, _) = app
                        .chart
                        .notes
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| n.pitch == pitch)
                        .min_by_key(|(_, n)| n.start.abs_diff(app.frame))?;
                    return Some(SELECT + original_index(i)?);
                }
            }
        }
        None
    }
}
impl Canvas<'_> {
    // Context actions share one keycap treatment in the editor, exercise
    // and review. The suffix is separate from the action's text alignment.
    pub(super) fn action_label(&mut self, (x, y, w): (i32, i32, i32), line: &str, ink: u32) {
        self.action_label_as(
            if ink == BG {
                Role::SelectionText
            } else {
                Role::ButtonText
            },
            (x, y, w),
            line,
            ink,
        );
    }
    pub(super) fn action_label_as(
        &mut self,
        role: Role,
        (x, y, w): (i32, i32, i32),
        line: &str,
        ink: u32,
    ) {
        let Some((name, key)) = line.rsplit_once("  ") else {
            self.label_as(
                role,
                (x, y, w),
                line,
                (if w < 50 { 18 } else { 14 }, 700),
                ink,
                1,
            );
            return;
        };
        let primary = ink == BG;
        let width = if self.layout.text_scale == TextScale::Normal {
            cap_width(key, w - 12 - (name.trim_end().chars().count() as i32 * 8))
        } else {
            let name_width = self.measured(name.trim_end(), 14, 700, y);
            let key_width = self.measured(key, 12, 700, y) + 10;
            reflow::caption(w, name_width, Some(key_width), 0).key_width
        };
        if width == 0 {
            self.label_as(role, (x, y, w), name.trim_end(), (14, 700), ink, 1);
            return;
        }
        let left = x + w - width - 7;
        let fill = if primary {
            mix(CYAN, BG, 1, 9)
        } else {
            mix(SURFACE, ink, 1, 9)
        };
        self.round_as(Role::Button, (left, y - 10, width, 20), 6, fill);
        self.label_as(
            if role == Role::DisabledText {
                role
            } else {
                Role::ButtonText
            },
            (left, y, width),
            key,
            (12, 700),
            ink,
            1,
        );
        self.label_as(
            role,
            (x + 3, y, left - x - 6),
            name.trim_end(),
            (14, 700),
            ink,
            1,
        );
    }

    pub(super) fn source(&mut self, app: &App) {
        if app.book.text.is_some() {
            self.notation(app);
            return;
        }
        if let Some(r) = &app.book.rack {
            self.tracks(app, r);
            return;
        }
        if app.book.selecting() {
            self.pick_notes(app);
            return;
        }
        if app.book.streams {
            self.archive(app);
            return;
        }
        let b = &app.book;
        let (w, h) = (self.layout.w, self.layout.h);
        let top = self.layout.source_top();
        let y = (64 + top) / 2;
        let draft = b.draft.is_some();
        let tracks = !draft && b.has_tracks();
        let title = if b.batch.is_some() {
            "Групповая правка".into()
        } else if draft && w < 1000 && app.audition_busy() {
            "Правка ноты".into()
        } else if draft {
            format!("Правка ноты   ·   {}", b.track_label(b.cursor))
        } else if b.layers.active == 1 {
            "MIDI".into()
        } else if b.layers.active == 2 {
            "Архив".into()
        } else if tracks && w < 970 {
            "Нота".into()
        } else {
            "Источник ноты".into()
        };
        let accent = if draft { PURPLE } else { CYAN };
        self.round(36, y - 18, 64, 36, 12, mix(SURFACE, accent, 1, 7));
        let badge = if b.batch.is_some() {
            "Ноты".into()
        } else {
            pitch(b.original().pitch)
        };
        self.label((36, y, 64), &badge, 17, 700, accent, 1);
        self.label(
            (
                114,
                y,
                if tracks {
                    self.layout.tracks_left() - 126
                } else if app.audition_busy() || (!draft && b.root().sheet().is_some()) {
                    w - 627
                } else {
                    w - 473
                },
            ),
            &title,
            if w < 1000 { 19 } else { 23 },
            500,
            WHITE,
            0,
        );
        if draft {
            self.source_form(app)
        } else {
            self.source_detail(app)
        }
        let status = if app.audition_waiting() && !b.error {
            if app.audition_kind().is_some() {
                "Подготавливаем прослушивание… Стоп отменяет запрос.".into()
            } else {
                "Завершаем прослушивание…".into()
            }
        } else if let Some(msg) = &b.export_note {
            msg.clone()
        } else if let Some((which, player)) = &app.audition {
            format!(
                "{}    /    {}",
                if *which == 1 {
                    if b.batch.is_some() {
                        "До групповой правки"
                    } else {
                        "Исходное звучание"
                    }
                } else if draft {
                    "Черновик"
                } else {
                    "Правки"
                },
                if player.read().0 == Phase::Paused {
                    "Пауза"
                } else {
                    "Воспроизведение"
                }
            )
        } else if draft && crate::notes::roll_edit::available(b).is_err() {
            "Примените текущую правку или отмените её перед пианороллом.".into()
        } else if let Some(t) = b.message {
            t.into()
        } else if b.batch.is_some() {
            "Изменения прибавляются к значениям каждой ноты. «Оставить» сохраняет её настройку."
                .into()
        } else if draft {
            if b.links().len() > 1 && !b.group {
                format!(
                    "{}. Выберите «Весь унисон» для совместной правки.",
                    b.track_label(b.cursor)
                )
            } else if b.group {
                format!(
                    "Правка всех источников унисона за один шаг   ·   Нот {}",
                    b.links().len()
                )
            } else {
                "Сила и длительность меняются отдельно. Отмена сохраняет исходную ноту.".into()
            }
        } else if let Some(warning) = b.project.export_warning() {
            warning.into()
        } else if self.layout.text_scale != TextScale::Normal {
            "← → Нота · Shift+Tab Действия · Копия сохраняет исходник".into()
        } else if tracks {
            "← →  Выбрать ноту     ·     Shift + Tab  Выбрать действие     ·     Копия сохраняет исходный файл".into()
        } else {
            "← →  Выбрать ноту     ·     Shift + Tab  Перейти к выделению     ·     Копия сохраняет исходный файл".into()
        };
        self.label(
            (37, h - 84, w - 74),
            &status,
            13,
            600,
            if b.error {
                ROSE
            } else if b.message.is_some() {
                CYAN
            } else {
                MUTED
            },
            0,
        );
        if !draft && !b.can_open_legacy_text() {
            let info = if b.saved {
                "Сохранено"
            } else if b.dirty() {
                "Есть несохранённые правки"
            } else {
                "Исходник"
            };
            let room = self.layout.writing_left(b) - 50;
            let detail = if room >= 312 {
                format!("{info}    ·    Изменено нот  {}", b.project.edits().len())
            } else if b.saved {
                "Сохранено".to_owned()
            } else if b.dirty() {
                "Есть правки".to_owned()
            } else {
                "Исходник".to_owned()
            };
            self.label(
                (37, h - 122, room),
                &detail,
                14,
                700,
                if b.saved { CYAN } else { MUTED },
                0,
            );
        } else if draft {
            self.label(
                (37, h - 120, w - 74),
                "↑ ↓  Параметр    ·    ← →  Значение    ·    Shift+Tab  Пианоролл",
                14,
                600,
                MUTED,
                0,
            )
        }
        for Button(k, x, y, width, name) in self.layout.source_buttons(app) {
            let active = app
                .audition
                .as_ref()
                .is_some_and(|(which, _)| usize::from(*which) + 0x40 == k)
                || (k == 0x47 && b.group)
                || (k == PICK && b.pick_focus)
                || (k == OPEN && b.track_focus)
                || (k == crate::notes::writing::OPEN && b.text_focus);
            let disabled = (k == 0x5a && !b.can_undo())
                || (k == 0x59 && !b.can_redo())
                || (k == crate::notes::roll_edit::OPEN
                    && crate::notes::roll_edit::available(b).is_err());
            let strong = (if app.focus == Some(crate::notes::roll_edit::OPEN) {
                k == crate::notes::roll_edit::OPEN
            } else if b.text_focus {
                k == crate::notes::writing::OPEN
            } else if b.track_focus {
                k == OPEN
            } else if b.pick_focus {
                k == PICK
            } else {
                k == 13
            }) && !disabled;
            let hovered = app.hover == Some(k + 4) && !disabled;
            let ink = if strong {
                BG
            } else if disabled {
                0x78819e
            } else if active || hovered || matches!(k, 9 | 0x53) {
                CYAN
            } else {
                WHITE
            };
            let half = self.layout.source_button_half(y, width);
            if hovered || active {
                self.round(
                    x - 1,
                    y - half - 1,
                    width + 2,
                    2 * half + 2,
                    12,
                    if hovered { CYAN } else { PURPLE },
                );
            }
            if disabled {
                self.round_as(
                    Role::Button,
                    (x, y - half, width, 2 * half),
                    11,
                    mix(BG, SURFACE, 1, 2),
                );
            } else {
                self.cta(x, y - half, width, 2 * half, strong);
            }
            let audition = matches!(k, 0x41 | 0x42);
            if audition {
                let accent = if k == 0x41 { PURPLE } else { CYAN };
                if active {
                    for (i, height) in [7, 15, 10].into_iter().enumerate() {
                        self.round(x + 12 + i as i32 * 5, y - height / 2, 3, height, 1, accent);
                    }
                } else {
                    self.triangle(x + 12, y, accent);
                }
            }
            let pad = if audition { 27 } else { 0 };
            let caption = if k == crate::notes::writing::OPEN && b.text_focus {
                name.to_owned()
            } else {
                app.keys
                    .caption(if draft { sc::EDIT } else { sc::NOTES }, k, name)
            };
            self.action_label_as(
                if disabled {
                    Role::DisabledText
                } else if strong {
                    Role::SelectionText
                } else {
                    Role::ButtonText
                },
                (x + pad, y, width - pad),
                &caption,
                ink,
            );
        }
    }
    fn source_detail(&mut self, app: &App) {
        let b = &app.book;
        let (w, h) = (self.layout.w, self.layout.h);
        let (x, top) = (self.layout.source_column(), self.layout.source_top());
        let height = h - 150 - top;
        self.panel(36, top, x - 49, height, PURPLE);
        let (first, end, stride) = self.layout.source_list(b);
        self.label(
            (49, top + 21, x - 144),
            &format!("{} из {}", b.cursor + 1, b.project.ids().len()),
            14,
            700,
            MUTED,
            0,
        );
        for i in first..end {
            let id = b.project.ids()[i];
            let n = &b.project.original().notes[i];
            let mid = top + self.layout.source_heading() + stride * (i - first) as i32 + stride / 2;
            let on = i == b.cursor;
            let color = if b.project.edit(id).excluded {
                ROSE
            } else if on {
                CYAN
            } else {
                WHITE
            };
            if on || app.hover == Some(SELECT + i + 4) {
                self.round_as(
                    if on { Role::Selection } else { Role::Surface },
                    (43, mid - stride / 2 + 2, x - 62, stride - 5),
                    10,
                    mix(SURFACE, color, if on { 2 } else { 1 }, 14),
                );
            }
            if on {
                self.beam(45, mid - 9, 2, 18, color);
            }
            let pitch_width = reflow::font(self.layout.text_scale, 44);
            let time_width = reflow::font(self.layout.text_scale, 85);
            let track_left = 58 + pitch_width;
            let time_left = x - time_width - 31;
            self.label((57, mid, pitch_width), &pitch(n.pitch), 15, 700, color, 0);
            self.label(
                (track_left, mid, time_left - track_left - 2),
                &match Book::voice(&b.project, i) {
                    v @ 10000.. => format!("К. {}", v - 9999),
                    v => format!("Тр. {}", v + 1),
                },
                13,
                600,
                MUTED,
                0,
            );
            self.label(
                (time_left, mid, time_width),
                &millis(n.start_us),
                14,
                700,
                color,
                2,
            );
        }
        self.panel(x, top, w - x - 36, height, CYAN);
        let (n, info) = (b.original(), b.info());
        let result = &info.edited;
        let key = if info.index.is_none() {
            "—"
        } else {
            app.keyboard.label(result.pitch).unwrap_or("—")
        };
        let links = b.links();
        let title = if links.len() > 1 {
            let count = links.len();
            let noun = match (count % 100, count % 10) {
                (11..=14, _) => "нот",
                (_, 1) => "нота",
                (_, 2..=4) => "ноты",
                _ => "нот",
            };
            format!("Унисон   ·   {count} {noun}")
        } else if info.index.is_none() {
            "Исключено".into()
        } else {
            "Один источник".into()
        };
        let left = x + 21;
        let width = w - left - 56;
        self.label(
            (
                left + if links.len() > 1 { 164 } else { 0 },
                top + 28,
                width - if links.len() > 1 { 235 } else { 72 },
            ),
            &title,
            15,
            700,
            WHITE,
            0,
        );
        self.round(w - 115, top + 11, 57, 34, 10, mix(SURFACE, CYAN, 1, 3));
        self.round(w - 114, top + 12, 55, 32, 9, mix(SURFACE, CYAN, 1, 12));
        self.label((w - 115, top + 28, 57), key, 19, 700, CYAN, 1);
        self.bar(left, top + 51, width, 1, BORDER);
        let step = (height - 61) / 6;
        let y = top + 52 + step / 2;
        let metric = match (info.bar, info.beat) {
            (Some(m), Some(d)) => format!("Такт {m}    ·    Доля {d}"),
            _ => "Размер неизвестен".to_string(),
        };
        let map = &b.project.original().tempo_map;
        let bpm = |t: u32| format!("{:.1}", 60_000_000. / f64::from(t)).replace('.', ",");
        let tempo = bpm(map.us_per_quarter_at(n.start_tick));
        let result_note = if let Some(reason) = info.reason {
            reason.into()
        } else {
            format!(
                "{}   →   {}     /     Тик {}     /     Перенос {:+}{}",
                pitch(n.pitch),
                pitch(result.pitch),
                result.start_tick,
                b.edit().transpose,
                if info.overlap {
                    "   ·   Перекрытие"
                } else {
                    ""
                }
            )
        };
        // Keep the three columns aligned as the user moves between notes.
        let mut details = [
            [
                if Book::voice(&b.project, b.cursor) >= 10000 {
                    b.track_label(b.cursor)
                } else {
                    format!("{}   ·   Канал {}", b.track_label(b.cursor), n.channel + 1)
                },
                format!("Порт {}", n.port),
                format!("Событие {}", b.id().ordinal + 1),
            ],
            [metric, format!("Тик {}", n.start_tick), millis(n.start_us)],
            [
                format!("Сила нажатия  {}", n.velocity),
                format!("Длина {} тик.", n.end_tick - n.start_tick),
                format!("{tempo} BPM"),
            ],
        ];
        if let Some(sheet) = b.project.sheet() {
            let a = &sheet.notes[b.cursor];
            details[0] = [
                format!("Формат {}", sheet.version),
                format!("Символ    {}", a.character),
                format!("MIDI {}", a.pitch),
            ];
            details[1][0] = "Время ноты".to_owned();
            details[1][1] = format!("{:.3} мс", a.start_ms);
            details[1][2] = format!("№ {}", b.cursor + 1);
            details[2][1] = format!("{:.3} мс", a.duration_ms);
            details[2][2] = "Длина".to_owned();
        }
        if self.layout.text_scale != TextScale::Normal {
            // A narrow enlarged detail pane uses complete descriptive lines
            // instead of squeezing the former three-column table.
            let line_step = (height - 57) / 7;
            let lines = [
                format!("{} · {}", details[0][0], details[0][1]),
                format!("{} · {}", details[0][2], details[1][2]),
                format!("{} · {}", details[1][0], details[1][1]),
                if b.project.sheet().is_some() {
                    format!("Сила {} · Длина {}", n.velocity, details[2][1])
                } else {
                    format!(
                        "Сила {} · Длина {} тик. · {} BPM",
                        n.velocity,
                        n.end_tick - n.start_tick,
                        tempo
                    )
                },
                result_note,
                b.project.sheet().map_or_else(
                    || format!("Карта темпа · PPQ {}", b.project.original().ppq),
                    |s| format!("Исходник сохранён · Событий MIDI {}", s.events.len()),
                ),
                b.project.sheet().map_or_else(
                    || {
                        let (tick, us) = map
                            .changes()
                            .take_while(|&(tick, _)| tick <= n.start_tick)
                            .last()
                            .unwrap_or((0, 500_000));
                        format!("{} · {} BPM", tick, bpm(us))
                    },
                    |_| "Время из файла · 1 тик = 20 мкс".into(),
                ),
            ];
            for (i, line) in lines.into_iter().enumerate() {
                let mid = top + 53 + line_step * i as i32 + line_step / 2;
                self.label(
                    (left, mid, width),
                    &line,
                    14,
                    if i == 4 { 700 } else { 600 },
                    if i == 4 || i == 6 {
                        CYAN
                    } else if i == 0 {
                        WHITE
                    } else {
                        MUTED
                    },
                    0,
                );
            }
            return;
        }
        let edges = [0, width * 39 / 100, width * 72 / 100, width];
        let size = if width < 610 || height < 280 { 14 } else { 16 };
        for (row, values) in details.iter().enumerate() {
            for (col, text) in values.iter().enumerate() {
                self.label(
                    (
                        left + edges[col],
                        y + row as i32 * step,
                        edges[col + 1] - edges[col] - 6,
                    ),
                    text,
                    size,
                    600,
                    if row == 0 { WHITE } else { MUTED },
                    0,
                );
            }
        }
        let color = if info.reason.is_some() { ROSE } else { CYAN };
        let mid = y + 3 * step;
        let height = (step - 6).min(40);
        self.round(
            left - 5,
            mid - height / 2,
            width + 10,
            height,
            8,
            mix(SURFACE, color, 1, 12),
        );
        self.label(
            (left + 7, mid, width - 14),
            &result_note,
            size,
            700,
            color,
            0,
        );
        let t = y + 4 * step;
        self.bar(left, t - step / 2 + 1, width, 1, BORDER);
        if let Some(sheet) = b.project.sheet() {
            self.label(
                (left, t + 2, width),
                &format!(
                    "Исходник сохранён    /    Событий MIDI  {}",
                    sheet.events.len()
                ),
                14,
                700,
                MUTED,
                0,
            );
            self.label(
                (left, t + step, width),
                "Время задано в файле нот    ·    1 тик проекта = 20 мкс",
                14,
                600,
                CYAN,
                0,
            );
            return;
        }
        let changes = map.changes();
        let len = changes.len();
        self.label(
            (left, t + 2, width),
            &format!("Карта темпа    ·    PPQ {}", b.project.original().ppq),
            13,
            700,
            MUTED,
            0,
        );
        let count = len.min((width / 192).clamp(1, 6) as usize);
        let active = map
            .changes()
            .take_while(|&(tick, _)| tick <= n.start_tick)
            .count()
            .saturating_sub(1);
        let first = active.saturating_sub(1).min(len - count);
        for (i, (tick, us)) in changes.skip(first).take(count).enumerate() {
            let span = width / count as i32;
            let ox = left + i as i32 * span;
            let ink = if i + first == active { CYAN } else { PURPLE };
            self.round(ox, t + step - 7, 3, 14, 1, ink);
            self.label(
                (ox + 10, t + step, span - 13),
                &format!("{}    ·    {} BPM", tick, bpm(us)),
                14,
                700,
                ink,
                0,
            )
        }
    }
    fn source_form(&mut self, app: &App) {
        let b = &app.book;
        let (w, top) = (self.layout.w, self.layout.source_top());
        let span = (w - 84) / 2;
        let n = b.original();
        let e = b.edit();
        let pos = e.position(n.start_tick);
        let result = n.pitch.checked_add_signed(e.transpose).filter(|&p| p < 128);
        let (summary, col) = if let Some((a, z)) = b.selection.as_ref().and_then(|s| s.bounds) {
            (
                format!(
                    "Выбрано   {}      /      {}   –   {}      /      Одна отмена для всей группы",
                    b.selected_ids().len(),
                    millis(a),
                    millis(z)
                ),
                CYAN,
            )
        } else {
            match (pos, result) {
                (Ok(tick), Some(p)) => {
                    let key = app.keyboard.label(p).unwrap_or("—");
                    let key_label = if e.excluded {
                        "Исключена".into()
                    } else {
                        format!("Клавиша   {key}")
                    };
                    (
                        format!(
                            "{}   →   {}      /      Тик {}   →   {tick}      /      {key_label}",
                            pitch(n.pitch),
                            pitch(p),
                            n.start_tick
                        ),
                        if e.excluded { ROSE } else { CYAN },
                    )
                }
                _ => ("Проверьте смещение и высоту ноты".into(), ROSE),
            }
        };
        self.panel(36, top, w - 72, 44, col);
        self.beam(51, top + 14, 2, 16, col);
        self.label((66, top + 22, w - 120), &summary, 16, 700, col, 0);
        let row = (self.layout.h - 139 - top - 54) / 4;
        // Group related settings under one surface per column. Allow large
        // windows to grow rows without turning each field into a giant button.
        self.panel(36, top + 54, span, row * 4, PURPLE);
        self.panel(48 + span, top + 54, span, row * 4, CYAN);
        for (i, title) in FIELDS.iter().enumerate() {
            let y = self.layout.field_y(i);
            let x = 36 + (i as i32 % 2) * (span + 12);
            let selected = b.field == i;
            let hh = ((row - 8) / 2).clamp(16, 42);
            if i >= 2 {
                self.bar(x + 16, y - row / 2, span - 32, 1, BORDER);
            }
            if selected {
                self.round(
                    x + 5,
                    y - hh,
                    span - 10,
                    2 * hh,
                    11,
                    mix(SURFACE, CYAN, 1, 9),
                );
                self.beam(x + 6, y - 10, 2, 20, CYAN);
            }
            let amount = match i {
                0 => Some((i32::from(e.strength), 100)),
                2 => Some((i32::from(e.velocity.unwrap_or(n.velocity)), 127)),
                _ => None,
            };
            if b.batch.is_none()
                && let Some((value, limit)) = amount
            {
                let width = (span - 315).clamp(48, 186);
                let left = x + span - 158 - width;
                self.round(left, y - 2, width, 4, 2, BORDER);
                self.round(
                    left,
                    y - 2,
                    width * value / limit,
                    4,
                    2,
                    if selected { CYAN } else { PURPLE },
                );
            }
            self.label(
                (x + 19, y, span - 242),
                title,
                if span < 440 { 14 } else { 16 },
                600,
                if selected { WHITE } else { MUTED },
                0,
            );
            self.label(
                (x + span - 223, y, 122),
                &b.value(i),
                if span < 440 { 15 } else { 16 },
                700,
                if selected {
                    CYAN
                } else if b.batch.is_none() && i == 6 && e.excluded {
                    GOLD
                } else {
                    WHITE
                },
                2,
            );
        }
    }
}
