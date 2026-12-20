//! Sound controls use their actual canvas rectangles. Output/channel choices
//! are drafts, and every retained action belongs to one panel revision.
use super::*;
use crate::win::sound::{BUFFER_PROFILE, BUILTIN_BANK, LEGACY_PREVIEW, OUTPUT, REMEMBER, midi};

impl Builder<'_> {
    pub(super) fn sound(&mut self) {
        let panel = &self.app.sound;
        let revision = panel.accessibility_revision();
        let picker = panel.picker.as_ref();
        for (key, bounds) in self.layout.accessible_sound(self.app) {
            let (id, name) = if let Some(picker) = picker {
                let (id, name) = match key {
                    27 => ("cancel".into(), "Назад к звучанию".into()),
                    13 => ("select".into(), "Выбрать выход для черновика".into()),
                    0x25 => ("previous".into(), "Предыдущий выход".into()),
                    0x27 => ("next".into(), "Следующий выход".into()),
                    REMEMBER => (
                        "remember".into(),
                        "Запомнить аудиовыход, профиль и громкость при применении".into(),
                    ),
                    BUFFER_PROFILE => ("low-latency".into(), "Малая задержка".into()),
                    LEGACY_PREVIEW => ("legacy-preview".into(), "Прежние настройки звука…".into()),
                    midi::SOURCE_PREVIOUS => (
                        "source-previous".into(),
                        "Предыдущий исходный MIDI-порт".into(),
                    ),
                    midi::SOURCE_NEXT => {
                        ("source-next".into(), "Следующий исходный MIDI-порт".into())
                    }
                    midi::CHANNEL..=0x71f => {
                        let channel = key - midi::CHANNEL + 1;
                        (
                            format!("channel.{channel}"),
                            format!("Канал {channel} только для Pianino"),
                        )
                    }
                    _ => continue,
                };
                let mut node = Node::button(format!("sound.output.{id}"), name, bounds);
                node.enabled = picker.enabled(key);
                node.focused = picker.focus == key;
                node.identity = format!("{revision}:{key}");
                if key == BUFFER_PROFILE {
                    node.role = Role::CheckBox;
                    node.invoke = false;
                    node.toggle = Some(
                        picker.buffer_profile == pianino_output::latency::BufferProfile::LowLatency,
                    );
                    node.help = "Выключено: устойчивый профиль. Включено: меньший программный буфер, если его поддерживает выход. При прерываниях выберите устойчивый профиль. Применяется вместе с выходом; результат зависит от устройства.".into();
                } else if key == REMEMBER {
                    node.role = Role::CheckBox;
                    node.invoke = false;
                    node.toggle = Some(picker.remember);
                } else if key == LEGACY_PREVIEW {
                    node.help = "Выбрать прежний preview-audio.json или резерв. Громкость переносится после явного выбора текущего аудиовыхода и применения. Старые waveOut-имена не сопоставляются автоматически; MIDI-выходы не изменяются.".into();
                } else if (midi::CHANNEL..midi::CHANNEL + 16).contains(&key) {
                    node.role = Role::CheckBox;
                    node.invoke = false;
                    node.toggle = Some(picker.channels & (1 << (key - midi::CHANNEL)) != 0);
                    node.help = "Отметьте только канал, зарезервированный для Pianino. Другие приложения на этом канале могут управлять теми же нотами. Выбор не открывает порт и не отправляет MIDI.".into();
                }
                self.add(node, Some(Command::Sound { key, revision }));
                continue;
            } else {
                match key {
                    27 => ("cancel", "Отмена".into()),
                    13 => (
                        "apply",
                        if panel.confirm {
                            "Сохранить WAV"
                        } else {
                            "Применить звучание и выход"
                        }
                        .into(),
                    ),
                    OUTPUT => ("output", "Выход звука".into()),
                    BUILTIN_BANK => (
                        "builtin-bank",
                        "Использовать штатный банк для этой композиции".into(),
                    ),
                    0x57 => ("export", "Экспорт WAV".into()),
                    0x53 => ("source", format!("Версия для звучания: {}", panel.source)),
                    0x48 => ("blind", "Скрыть имена вариантов A и B".into()),
                    0x41 => ("variant-a", "Послушать вариант A через аудиовыход".into()),
                    0x42 => ("variant-b", "Послушать вариант B через аудиовыход".into()),
                    0x72 => (
                        "pause",
                        if panel.phase == Phase::Paused {
                            "Продолжить прослушивание"
                        } else {
                            "Пауза прослушивания"
                        }
                        .into(),
                    ),
                    0x73 => ("stop", "Остановить прослушивание".into()),
                    0x25 => (
                        "earlier",
                        if panel.midi_output.is_some() {
                            "Позиция MIDI на 5 секунд раньше"
                        } else {
                            "Начать сравнение на 5 секунд раньше"
                        }
                        .into(),
                    ),
                    0x27 => (
                        "later",
                        if panel.midi_output.is_some() {
                            "Позиция MIDI на 5 секунд позже"
                        } else {
                            "Начать сравнение на 5 секунд позже"
                        }
                        .into(),
                    ),
                    0x26 => ("volume-up", "Увеличить громкость".into()),
                    0x28 => ("volume-down", "Уменьшить громкость".into()),
                    _ => continue,
                }
            };
            let mut node = Node::button(format!("sound.{id}"), name, bounds);
            node.enabled = panel.enabled(key);
            node.focused = panel.focus == key;
            node.identity = format!("{revision}:{key}");
            if key == 0x48 {
                node.role = Role::CheckBox;
                node.invoke = false;
                node.toggle = Some(panel.blind);
            }
            if key == BUILTIN_BANK {
                node.role = Role::CheckBox;
                node.invoke = false;
                node.toggle = Some(panel.bank_selection == pianino_preview::BankSelection::Builtin);
                node.help = "Явно заменяет недоступный банк только для местного прослушивания и WAV. Ноты и исходный MIDI сохраняются. Выбор не включает звук; «Применить» изменит текущий проигрыватель, «Отмена» сохранит прежний выбор. При открытии композиции или применении новой редакции выбор требуется заново.".into();
            }
            if key == 13 && panel.midi_output.is_some() {
                node.help = "Применить выход и позицию только к этому проигрывателю. Для отправки MIDI затем явно нажмите «Слушать» в студии. При открытии другого проекта выход выбирается заново.".into();
            }
            self.add(node, Some(Command::Sound { key, revision }));
        }
        if let Some(picker) = picker {
            if picker.midi().is_none()
                && let Some(source) = &picker.legacy
            {
                let mut node = Node::new(
                    "sound.output.legacy-source",
                    source.preferences().label(),
                    Role::Text,
                    self.layout.accessible_legacy_preview(),
                );
                node.help = "Это прежнее устройство. Выберите доступный текущий аудиовыход ниже. Пока «Применить» не нажато, действующие настройки сохранены.".into();
                self.add(node, None);
            }
            let mut node = Node::new(
                "sound.output.device",
                &picker.row().label,
                Role::Text,
                self.layout
                    .accessible_sound_summary(true, picker.midi().is_some()),
            );
            node.help = format!(
                "Выход {} из {}. {}",
                picker.cursor + 1,
                picker.rows.len(),
                if picker.row().available {
                    "Доступен для выбора"
                } else {
                    "Недоступен; повторно выберите устройство"
                }
            );
            self.add(node, None);
            if picker.midi().is_some() {
                let mut node = Node::new(
                    "sound.output.source",
                    picker.source_label(),
                    Role::Text,
                    self.layout.accessible_sound_source(),
                );
                node.help = format!(
                    "Выбрано {} нот. Исходные MIDI-порты не объединяются; каналы не переназначаются.",
                    picker.note_count()
                );
                self.add(node, None);
            }
        } else if let Some(target) = &panel.midi_output {
            let channels = (0..16)
                .filter(|&channel| target.channels.contains(channel))
                .map(|channel| (channel + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ");
            self.add(
                Node::new(
                    "sound.midi-route",
                    format!(
                        "MIDI · {} · исходный порт {} · каналы {channels}",
                        target.port.name, target.source_port
                    ),
                    Role::Text,
                    self.layout.accessible_sound_summary(false, true),
                ),
                None,
            );
            let mut position = Node::new(
                "sound.position",
                format!("Старт MIDI {}", crate::desk::time(panel.anchor)),
                Role::Text,
                self.layout.accessible_sound_position(),
            );
            position.help = format!(
                "Позиция выбирается без отправки MIDI. Длительность {}. Примените, затем явно запустите из студии.",
                crate::desk::time(panel.duration)
            );
            self.add(position, None);
        }
        self.status(if panel.status.is_empty() {
            if picker.is_some() {
                "Выбор выхода: Tab — следующий элемент, Enter — выбрать, Escape — назад"
            } else if let Some(summary) = &panel.output_summary {
                summary
            } else {
                "Звучание и выход применяются только по явной команде"
            }
        } else {
            &panel.status
        });
    }
}
