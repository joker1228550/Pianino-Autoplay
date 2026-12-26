use super::*;
use crate::runtime::Phase;
use crate::win::catalog::material::State;

impl Layout {
    pub(super) fn catalog_material_controls(&self, p: &Panel) -> Vec<Control> {
        let mut controls = Vec::with_capacity(14);
        let s = &p.material;
        let mut add = |hit, rect, enabled| controls.push(Control { hit, rect, enabled });
        let width = self.w - 2 * PAD;
        let y = self.h - 48;
        add(Hit::Stop, self.catalog_stop_rect(), true);
        add(
            Hit::MaterialCancel,
            [PAD, 134, 160, 32],
            !s.writing() && (s.loading() || p.queue_idle()),
        );
        add(
            Hit::MaterialSite,
            [PAD + 168, 134, 140, 32],
            s.item.is_some(),
        );
        add(
            Hit::MaterialOriginal,
            [PAD + 316, 134, 208, 32],
            s.data.is_some() && !s.loading() && !s.writing(),
        );
        add(
            Hit::QueueEnqueue,
            [PAD + 532, 134, width - 532, 32],
            p.can_queue(),
        );
        add(Hit::MaterialUp, [self.w - 62, 282, 24, 28], s.scroll > 0);
        let lines = text_lines(s, self.material_columns());
        add(
            Hit::MaterialDown,
            [self.w - 62, self.h - 152, 24, 28],
            s.scroll + self.material_rows() < lines.len(),
        );
        add(
            Hit::MaterialDestination,
            [
                PAD,
                self.h - 114,
                width - if p.transfer_target { 192 } else { 0 },
                32,
            ],
            !s.writing() && s.library.is_some(),
        );
        if p.transfer_target {
            add(
                Hit::MaterialTransfer,
                [self.w - PAD - 184, self.h - 114, 184, 32],
                s.can_transfer() && p.queue_idle(),
            );
        }
        add(Hit::MaterialBack, [PAD, y, 96, 32], true);
        add(
            Hit::MaterialPreview,
            [142, y, 148, 32],
            s.playable().is_some() && !s.loading() && p.queue_idle(),
        );
        add(
            Hit::MaterialStop,
            [298, y, 112, 32],
            s.listening
                .as_ref()
                .is_some_and(|p| p.player.read().0.busy()),
        );
        add(
            Hit::MaterialSave,
            [418, y, 194, 32],
            s.can_save() && p.queue_idle(),
        );
        add(
            Hit::MaterialOpen,
            [620, y, self.w - 656, 32],
            s.saved.is_some() && !s.writing(),
        );
        controls
    }
    fn material_columns(&self) -> usize {
        ((self.w - 2 * PAD - 64) / 7).max(1) as usize
    }
    fn material_rows(&self) -> usize {
        ((self.h - 422) / 18).max(1) as usize
    }
}

// Every message is reachable through the scroll area. Unlike one-line status
// labels, long titles, words and paths do not silently disappear at a cutoff.
fn flow(text: &str, columns: usize, out: &mut Vec<String>) {
    let mut line = String::new();
    let mut size = 0;
    for word in text.split_whitespace() {
        let count = word.chars().count();
        if size != 0 && size + count + 1 > columns {
            out.push(std::mem::take(&mut line));
            size = 0;
        }
        if size != 0 {
            line.push(' ');
            size += 1;
        }
        for c in word.chars() {
            if size == columns {
                out.push(std::mem::take(&mut line));
                size = 0;
            }
            line.push(c);
            size += 1;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
}
fn text_lines(s: &State, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(item) = &s.item {
        flow(&format!("Композиция: {}", item.title), width, &mut lines);
    }
    if !s.note.is_empty() {
        flow(&s.note, width, &mut lines);
    }
    if let Some(prepared) = s.playable() {
        let details = if s.provider() == Some(SourceId::VirtualPiano) {
            "Буквенные ноты · исходная HTML-страница сохранена в проекте. Тайминги приблизительные."
                .into()
        } else {
            format!(
                "Клавиатурная партия · сдвиг октав: {:+}. Исходный .sequence и отдельный поток нот сохраняются в проекте.",
                prepared.octave_offset
            )
        };
        flow(&details, width, &mut lines);
        for warning in &prepared.warnings {
            flow(warning, width, &mut lines);
        }
    }
    if !s.library_error.is_empty() {
        flow(
            &format!("Библиотека: {}", s.library_error),
            width,
            &mut lines,
        );
    }
    if let Some(listening) = &s.listening {
        flow(
            &format!("Предпросмотр: {}", listening.item.title),
            width,
            &mut lines,
        );
    }
    if !s.saved_destination.is_empty() {
        flow(
            &format!("Сохранённая подборка: {}", s.saved_destination),
            width,
            &mut lines,
        );
    }
    lines
}
fn duration(value: Option<f64>) -> String {
    value.map_or_else(
        || "—".into(),
        |ms| {
            let total = ms.max(0.).round() as u64;
            let seconds = total / 1000;
            let millis = total % 1000;
            format!("{}:{:02}.{:03}", seconds / 60, seconds % 60, millis)
        },
    )
}
fn preview_label(s: &State) -> &'static str {
    if s.preview_matches() {
        match s.listening.as_ref().unwrap().player.read().0 {
            Phase::Playing => "Пауза",
            Phase::Paused => "Продолжить",
            _ => "Прослушать",
        }
    } else {
        "Прослушать"
    }
}

impl Canvas<'_> {
    pub(super) fn catalog_material(&mut self, p: &Panel) {
        let s = &p.material;
        let w = self.layout.w;
        let h = self.layout.h;
        self.label((300, 32, w - 464), "Материал каталога", 17, 700, WHITE, 0);
        let title = s.item.as_ref().map_or("Подготовка композиции", |item| {
            item.title.as_str()
        });
        let title = if self.layout.workspace {
            format!("Материал каталога · {title}")
        } else {
            title.to_owned()
        };
        self.label(
            (
                PAD,
                88,
                w - 2 * PAD - if self.layout.workspace { 124 } else { 0 },
            ),
            &title,
            17,
            700,
            WHITE,
            0,
        );
        self.label(
            (PAD, 113, w - 2 * PAD),
            s.item.as_ref().map_or("", |item| item.id.as_str()),
            12,
            500,
            CYAN,
            0,
        );
        self.round(PAD, 180, w - 2 * PAD, 88, 10, SURFACE);
        let counts = s.playable().map(|p| (p.native_notes, p.keyboard_notes));
        let cell = (w - 2 * PAD - 24) / 4;
        for (i, (label, value)) in [
            (
                if s.provider() == Some(SourceId::VirtualPiano) {
                    "Нот после разбора"
                } else {
                    "Мелодических нот"
                },
                counts.map_or_else(|| "—".into(), |v| v.0.to_string()),
            ),
            (
                "Клавиш в партии",
                counts.map_or_else(|| "—".into(), |v| v.1.to_string()),
            ),
            (
                if s.provider() == Some(SourceId::VirtualPiano) {
                    "Оценка времени"
                } else {
                    "Длительность"
                },
                duration(s.data.as_ref().and_then(|d| d.duration_ms)),
            ),
            (
                "Исходник · байт",
                s.data
                    .as_ref()
                    .map_or_else(|| "—".into(), |d| d.original.len().to_string()),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = PAD + 12 + i as i32 * cell;
            self.label((x, 205, cell - 12), label, 12, 500, MUTED, 0);
            self.label((x, 235, cell - 12), &value, 16, 600, WHITE, 0);
        }
        self.round(PAD, 280, w - 2 * PAD, h - 402, 10, SURFACE);
        let lines = text_lines(s, self.layout.material_columns());
        let rows = self.layout.material_rows();
        let top = s.scroll.min(lines.len().saturating_sub(rows));
        for (i, line) in lines.iter().skip(top).take(rows).enumerate() {
            self.label(
                (PAD + 12, 296 + i as i32 * 18, w - 2 * PAD - 52),
                line,
                13,
                500,
                if s.error { 0xff929d } else { MUTED },
                0,
            );
        }
        for control in self.layout.catalog_material_controls(p) {
            let [x, y, cw, ch] = control.rect;
            let focused = control.hit == p.focus && control.enabled;
            self.round(x, y, cw, ch, 8, if focused { CYAN } else { BORDER });
            self.round(x + 1, y + 1, cw - 2, ch - 2, 7, SURFACE);
            let label = match control.hit {
                Hit::Stop => "Стоп".into(),
                Hit::MaterialCancel => if s.loading() {
                    "Отменить подготовку"
                } else {
                    "Получить заново"
                }
                .into(),
                Hit::MaterialSite => "Открыть сайт".into(),
                Hit::MaterialOriginal => if s.provider() == Some(SourceId::VirtualPiano) {
                    "Сохранить .html…"
                } else {
                    "Сохранить .sequence…"
                }
                .into(),
                Hit::MaterialDestination => {
                    if s.library.is_some() {
                        format!("Подборка · {}  ›", s.destination_name())
                    } else {
                        "Библиотека недоступна".into()
                    }
                }
                Hit::MaterialBack => "Назад".into(),
                Hit::MaterialPreview => preview_label(s).into(),
                Hit::MaterialStop => "Остановить".into(),
                Hit::MaterialSave => "В библиотеку".into(),
                Hit::QueueEnqueue => "В очередь…".into(),
                Hit::MaterialOpen => "Открыть в студии".into(),
                Hit::MaterialTransfer => "В старый текст…".into(),
                Hit::MaterialUp => "↑".into(),
                Hit::MaterialDown => "↓".into(),
                _ => continue,
            };
            self.label(
                (x + 8, y + ch / 2, cw - 16),
                &label,
                12,
                600,
                if control.enabled { WHITE } else { MUTED },
                if control.hit == Hit::MaterialDestination {
                    0
                } else {
                    1
                },
            );
        }
        let status = if s.writing() {
            "Сохраняем…"
        } else if !p.queue_idle() {
            "Приостановите очередь и дождитесь текущего задания для действий с материалом"
        } else if let Some(p) = &s.listening {
            match p.player.read().0 {
                Phase::Playing | Phase::Opening => {
                    "Предпросмотр играет · текущая партия сохранена в студии"
                }
                Phase::Paused => "Предпросмотр на паузе",
                Phase::Error => "Предпросмотр недоступен · проверьте устройство вывода",
                _ => "Предпросмотр остановлен · выбор строки не запускает звук",
            }
        } else {
            "Подготовка и импорт сохраняют текущую партию в студии"
        };
        self.label(
            (PAD + 10, h - 77, w - 2 * PAD - 20),
            status,
            12,
            500,
            MUTED,
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_details_keep_long_unicode_words_and_every_line_reachable() {
        let mut out = Vec::new();
        flow("🎹🎹🎹🎹🎹🎹🎹🎹🎹 заголовок", 4, &mut out);
        assert_eq!(out.concat(), "🎹🎹🎹🎹🎹🎹🎹🎹🎹заголовок");
        assert!(out.iter().all(|s| s.chars().count() <= 4));
        assert_eq!(duration(Some(750.)), "0:00.750");
    }
}
