//! MIDI rehearsal exposes the same controls used by drawing and pointer
//! input. Each command belongs to the current take and input setup revision.
use super::*;

impl Builder<'_> {
    pub(super) fn rehearsal(&mut self) {
        let panel = &self.app.midi;
        let revision = panel.accessibility_revision();
        for (key, bounds, label, enabled) in self.layout.accessible_rehearsal(self.app) {
            let (id, name) = match key {
                27 => ("back", label),
                0x25 => ("previous-port", "Предыдущий MIDI-вход".into()),
                0x27 => ("next-port", "Следующий MIDI-вход".into()),
                0x28 => ("previous-channel", "Предыдущий MIDI-канал".into()),
                0x26 => ("next-channel", "Следующий MIDI-канал".into()),
                0x74 => ("refresh", "Обновить MIDI-входы".into()),
                13 if panel.step == 1 => ("verify", "Проверить выбранный MIDI-вход".into()),
                13 => ("record", "Записать дубль после отсчёта".into()),
                0x44 => ("dynamics", "Динамика прослушивания дубля".into()),
                0x50 => ("pedal", "Педаль прослушивания дубля".into()),
                0x52 => ("open", "Открыть сохранённый MIDI-дубль".into()),
                0x53 => ("save", "Сохранить дубль отдельным файлом".into()),
                0x41 => (
                    "original",
                    "Слушать оригинал с текущей позиции сравнения".into(),
                ),
                0x42 => ("take", "Слушать дубль с текущей позиции сравнения".into()),
                sc::PAUSE => ("pause", label),
                sc::STOP if panel.step == 3 => ("finish", "Завершить запись дубля".into()),
                sc::STOP => ("stop", "Остановить сравнение и вернуться к началу".into()),
                _ => continue,
            };
            let mut node = Node::button(format!("rehearsal.{id}"), name, bounds);
            node.enabled = enabled;
            node.focused = panel.focus == Some(key);
            node.identity = format!("{revision}:{key}");
            if matches!(key, 0x44 | 0x50) {
                node.role = Role::CheckBox;
                node.invoke = false;
                node.toggle = Some(if key == 0x44 {
                    panel.dynamics
                } else {
                    panel.sustain
                });
                node.help = "Меняет только прослушивание дубля с сохранением позиции, паузы и выбранной стороны сравнения. Исходная динамика, каналы и события педали сохраняются в файле.".into();
            } else if key == 0x52 {
                node.help = "Можно выбрать старый, переименованный или перемещённый дубль этой композиции. Сначала сохраните текущий дубль и остановите сравнение. Отмена и непригодный файл сохраняют прежний результат.".into();
            } else if matches!(key, 0x41 | 0x42) {
                node.help = "Оригинал и дубль используют общую шкалу времени. Переключение сохраняет позицию и паузу; короткая сторона продолжается тишиной до конца общей шкалы.".into();
            }
            self.add(node, Some(Command::Rehearsal { key, revision }));
        }
        let port = panel
            .ports
            .get(panel.port)
            .map_or("Нет доступных входов", String::as_str);
        let summary = if panel.step == 4 {
            format!(
                "Совпало {} из {}. Сыграно {} нот. {}. Сравнение {} из {}.",
                panel.matched,
                panel.expected,
                panel
                    .take
                    .as_ref()
                    .map_or(0, pianino_midi::take::Take::attacks),
                if panel
                    .take
                    .as_ref()
                    .is_some_and(pianino_midi::take::Take::interrupted)
                {
                    "Неполный дубль"
                } else {
                    "Запись завершена"
                },
                crate::desk::time(panel.comparison_position()),
                crate::desk::time(panel.comparison_duration),
            )
        } else {
            let detail = if panel.step == 2 {
                let note = panel.last.map_or_else(
                    || "Нажатие ещё не получено".into(),
                    |(pitch, velocity, channel)| {
                        format!(
                            "Последнее нажатие: {}, канал {}, сила {}",
                            crate::desk::pitch(pitch),
                            channel,
                            velocity,
                        )
                    },
                );
                format!(" {note}. {}.", panel.monitor_state.pedal_label())
            } else {
                String::new()
            };
            format!(
                "MIDI-вход №{}: {}. Канал: {}. {}{}",
                panel.port + 1,
                port,
                if panel.channel == 0 {
                    "Все".into()
                } else {
                    panel.channel.to_string()
                },
                if panel.step == 3 {
                    "Идёт запись"
                } else if panel.count != 0 {
                    "Обратный отсчёт"
                } else if panel.verified {
                    "Контрольная нота получена"
                } else {
                    "Запись не идёт"
                },
                detail,
            )
        };
        self.add(
            Node::new(
                "rehearsal.summary",
                summary,
                Role::Text,
                self.layout.accessible_rehearsal_summary(panel.step),
            ),
            None,
        );
        self.status(if panel.notice.is_empty() {
            "Репетиция MIDI: Tab выбирает элемент, Enter выполняет команду. Оригинал и записанные события сохраняются."
        } else {
            &panel.notice
        });
    }
}
