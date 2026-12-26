//! ZIP previews, import results and the last report use the same pager.
use super::*;
use crate::win::music::{
    Command::{self, *},
    Stage, Transfer,
};

const TOP: i32 = 245;
const STEP: i32 = 30;
type Button = (Command, i32, i32, i32, &'static str);
impl Layout {
    pub fn transfer_count(&self) -> usize {
        ((self.h - TOP - 110) / STEP).max(1) as usize
    }
    fn transfer_buttons(&self, t: &Transfer) -> Vec<Button> {
        let (w, b) = (self.w, self.h - 48);
        let mut v = vec![
            (Shown, 36, 94, 194, "Экспорт показанных"),
            (Full, 240, 94, 190, "Полная копия"),
            (Import, 440, 94, 198, "Импорт из ZIP"),
            (Last, 648, 94, w - 684, "Отчёт импорта"),
            (
                Leave,
                36,
                b,
                136,
                if t.cancelling {
                    "Отменяем…"
                } else if t.busy() || t.stage == Stage::Preview {
                    "Отмена"
                } else {
                    "Назад"
                },
            ),
        ];
        if let Some(s) = &t.summary {
            if t.offset > 0 || s.rows.len() > self.transfer_count() {
                v.extend([(Prev, 189, b, 106, "Раньше"), (Next, 304, b, 106, "Дальше")]);
            }
            if matches!(t.stage, Stage::Preview | Stage::Report) {
                v.push((
                    Apply,
                    w - 246,
                    b,
                    210,
                    if t.stage == Stage::Report {
                        "Сохранить отчёт…"
                    } else if s.importing {
                        "Импортировать"
                    } else {
                        "Сохранить ZIP"
                    },
                ));
            }
            if t.stage == Stage::Report && s.incomplete() {
                v.push((Retry, w - 420, b, 164, "Повторить"));
            }
        }
        v
    }
    pub fn transfer_actions(&self, t: &Transfer) -> Vec<Command> {
        self.transfer_buttons(t)
            .into_iter()
            .map(|b| b.0)
            .filter(|&a| {
                if t.busy() {
                    a == Leave && !t.cancelling
                } else {
                    match a {
                        Last => t.last,
                        Prev => t.offset > 0,
                        Next => t
                            .summary
                            .as_ref()
                            .is_some_and(|s| t.offset + self.transfer_count() < s.rows.len()),
                        _ => true,
                    }
                }
            })
            .collect()
    }
    pub(crate) fn accessible_transfer(
        &self,
        t: &Transfer,
    ) -> Vec<super::accessibility::Area<Command>> {
        self.transfer_buttons(t)
            .into_iter()
            .map(|(action, x, y, width, label)| {
                (
                    action,
                    self.accessible_rect(x, y - 18, width, 36),
                    label.into(),
                )
            })
            .collect()
    }
    pub(crate) fn accessible_transfer_summary(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(56, 142, self.w - 112, 85)
    }
    pub(crate) fn accessible_transfer_row(&self, row: usize) -> crate::accessibility::Bounds {
        self.accessible_rect(117, TOP + row as i32 * STEP, self.w - 178, STEP)
    }
    pub fn transfer_hit(&self, t: &Transfer, x: i32, y: i32) -> Option<Command> {
        let (x, y) = self.logical_point(x, y);
        self.transfer_buttons(t)
            .into_iter()
            .find(|&(_, left, cy, width, _)| {
                (left..left + width).contains(&x) && (y - cy).abs() <= 18
            })
            .map(|b| b.0)
            .filter(|a| self.transfer_actions(t).contains(a))
    }
}
impl Canvas<'_> {
    pub(super) fn transfer(&mut self, t: &Transfer) {
        let (w, h) = (self.layout.w, self.layout.h);
        let n = self.layout.transfer_count();
        self.label((298, 32, w - 334), "Перенос библиотеки", 18, 700, WHITE, 0);
        let incomplete = t.summary.as_ref().is_some_and(|s| s.incomplete());
        let ink = match t.stage {
            Stage::Error => 0xff92a5,
            Stage::Done | Stage::Report if incomplete => 0xffce89,
            _ => CYAN,
        };
        self.panel(
            36,
            131,
            w - 72,
            h - 241,
            if t.stage == Stage::Error { ink } else { PURPLE },
        );
        let cancelled = t.summary.as_ref().is_some_and(|s| s.cancelled);
        let title = match t.stage {
            _ if t.cancelling => "Ожидаем безопасной остановки…",
            Stage::Done | Stage::Report if cancelled && incomplete => {
                "Остановлено · сохранённые данные перечислены ниже"
            }
            Stage::Idle => "Сохраните музыку вместе с подборками",
            Stage::Checking => "Проверяем архив и партии…",
            Stage::Preview => "Проверьте состав перед подтверждением",
            Stage::Applying => "Сохраняем изменения…",
            Stage::Done if incomplete => "Импорт завершён частично",
            Stage::Done if t.summary.as_ref().is_some_and(|s| s.importing) => "Импорт завершён",
            Stage::Done => "Архив сохранён",
            Stage::Error => "Операция прервана",
            Stage::Cancelled => "Операция отменена",
            Stage::Report if t.retried && incomplete => "После повтора остались ошибки",
            Stage::Report if t.retried => "Повтор завершён без ошибок",
            Stage::Report if incomplete => "Отчёт импорта · есть ошибки",
            Stage::Report => "Последний импорт",
        };
        let retry = t.stage == Stage::Report && incomplete;
        let title_width = if retry { w - 352 } else { w - 112 };
        let title = if self.layout.workspace {
            format!("Перенос библиотеки · {title}")
        } else {
            title.to_owned()
        };
        self.label((56, 158, title_width), &title, 18, 700, ink, 0);
        if let Some(s) = &t.summary {
            self.label((56, 185, w - 112), &s.heading(), 15, 600, WHITE, 0);
            self.label((56, 212, w - 112), &s.details(), 14, 600, MUTED, 0);
            for (i, index) in (t.offset..s.rows.len()).take(n).enumerate() {
                let cy = TOP + i as i32 * STEP + 12;
                self.label(
                    (53, cy, 48),
                    &(t.offset + i + 1).to_string(),
                    13,
                    600,
                    MUTED,
                    2,
                );
                self.label((117, cy, w - 178), &s.display_row(index), 15, 600, WHITE, 0);
            }
            if t.offset > 0 || s.rows.len() > n {
                // Keep the page range clear of Retry at the minimum width.
                let range = if retry {
                    (w - 286, 158, 230)
                } else {
                    (420, h - 48, w - 676)
                };
                self.label(
                    range,
                    &format!(
                        "{}–{} из {}",
                        t.offset + 1,
                        (t.offset + n).min(s.rows.len()),
                        s.rows.len()
                    ),
                    14,
                    600,
                    MUTED,
                    if retry { 2 } else { 1 },
                );
            }
            let filename = s.path.file_name().unwrap_or_default().to_string_lossy();
            let tip = if t.cancelling {
                "Остановка запрошена. Дождитесь результата; сохранённые данные останутся в отчёте."
                    .to_owned()
            } else if cancelled && incomplete {
                "Сохранённая музыка доступна. Незавершённую часть можно повторить из отчёта."
                    .to_owned()
            } else if cancelled {
                "Запрос отмены поступил после сохранения. Показан фактически завершённый результат."
                    .to_owned()
            } else if t.saved {
                "Отчёт сохранён.".to_owned()
            } else if retry {
                format!("Повтор затронет только незавершённые операции.   ·   {filename}")
            } else if t.stage == Stage::Report && t.retried {
                format!("Музыкальные файлы и местные правки сохранены.   ·   {filename}")
            } else if t.stage == Stage::Done && incomplete {
                format!("Для повтора откройте «Отчёт импорта».   ·   {filename}")
            } else if s.importing {
                format!("При совпадении сохраняются местные правки.   ·   {filename}")
            } else {
                filename.to_string()
            };
            self.label((36, h - 87, w - 72), &tip, 15, 600, ink, 0);
        } else if matches!(t.stage, Stage::Error | Stage::Cancelled) {
            let mut chars = t.message.chars();
            for i in 0..6 {
                let line: String = chars.by_ref().take(((w - 128) / 14) as usize).collect();
                if line.is_empty() {
                    break;
                }
                self.label((56, 201 + i * 29, w - 112), &line, 16, 600, WHITE, 0);
            }
            self.label(
                (36, h - 87, w - 72),
                if t.last {
                    "Предыдущий результат доступен по кнопке «Отчёт импорта»."
                } else {
                    "Проверьте файл или выберите другую операцию."
                },
                15,
                600,
                MUTED,
                0,
            );
        } else {
            let lines = [
                (
                    "Экспорт показанных",
                    "Все страницы по текущему фильтру, независимо от выделения.",
                ),
                ("Полная копия", "Все композиции и подборки, включая пустые."),
                (
                    "Импорт из ZIP",
                    "Проверьте состав и совпадения. Существующие записи сохранят свои названия и теги.",
                ),
            ];
            for (i, (heading, line)) in lines.into_iter().enumerate() {
                let y = 202 + i as i32 * 70;
                self.label((56, y, w - 112), heading, 16, 700, WHITE, 0);
                self.label((56, y + 25, w - 112), line, 15, 600, MUTED, 0);
            }
            self.label(
                (36, h - 87, w - 72),
                "До подтверждения файлы и библиотека останутся без изменений.",
                15,
                600,
                MUTED,
                0,
            );
        }
        let actions = self.layout.transfer_actions(t);
        for (a, x, y, width, label) in self.layout.transfer_buttons(t) {
            let enabled = actions.contains(&a);
            let primary = enabled && a == Apply;
            if enabled && a == t.focus {
                self.round(x - 2, y - 20, width + 4, 40, 12, PURPLE);
            }
            self.cta(x, y - 18, width, 36, primary);
            self.label(
                (x + 3, y, width - 6),
                label,
                14,
                700,
                if primary {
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
