//! An output choice is a draft until the existing Sound Apply action. Ports
//! retain their enumerated identity; names never authorize a replacement.
use crate::runtime::MidiTarget;
use pianino_midi::Song;
use pianino_output::latency::BufferProfile;
use pianino_output::midi_output::{Channels, winmm::Port};
use std::collections::BTreeMap;

pub(crate) const SOURCE_PREVIOUS: usize = 0x703;
pub(crate) const SOURCE_NEXT: usize = 0x704;
pub(crate) const CHANNEL: usize = 0x710;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Audio(Option<String>),
    Midi(Port),
}

pub(crate) struct Row {
    pub destination: Destination,
    pub label: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourcePort {
    pub id: u8,
    pub notes: [usize; 16],
}

pub(crate) fn sources(song: &Song) -> Vec<SourcePort> {
    let mut ports = BTreeMap::<u8, [usize; 16]>::new();
    for note in &song.notes {
        if let Some(count) = ports
            .entry(note.port)
            .or_default()
            .get_mut(note.channel as usize)
        {
            *count += 1;
        }
    }
    for control in song.controls() {
        ports.entry(control.port).or_default();
    }
    ports
        .into_iter()
        .map(|(id, notes)| SourcePort { id, notes })
        .collect()
}

pub(crate) struct Picker {
    pub rows: Vec<Row>,
    pub cursor: usize,
    pub remember: bool,
    pub buffer_profile: BufferProfile,
    pub channels: u16,
    pub sources: Vec<SourcePort>,
    pub source: Option<usize>,
    pub focus: usize,
    pub legacy: Option<crate::desktop_settings::legacy::Review>,
}

impl Picker {
    pub fn new(
        audio: Vec<(String, String)>,
        endpoint: &Option<String>,
        ports: Vec<Port>,
        selected: Option<&MidiTarget>,
        sources: Vec<SourcePort>,
    ) -> Self {
        let mut rows = vec![Row {
            destination: Destination::Audio(None),
            label: "По умолчанию в Windows".into(),
            available: true,
        }];
        rows.extend(audio.into_iter().map(|(id, label)| Row {
            destination: Destination::Audio(Some(id)),
            label,
            available: true,
        }));
        let audio = rows
            .iter()
            .position(
                |row| matches!(&row.destination, Destination::Audio(value) if value == endpoint),
            )
            .unwrap_or_else(|| {
                rows.push(Row {
                    destination: Destination::Audio(endpoint.clone()),
                    label: "Выбранный аудиовыход недоступен".into(),
                    available: false,
                });
                rows.len() - 1
            });
        rows.extend(ports.into_iter().map(|port| Row {
            label: format!("MIDI · {}", port.name),
            available: port.stable_identity() && port.available_channels() != 0,
            destination: Destination::Midi(port),
        }));
        let cursor = selected.map_or(audio, |target| {
            rows.iter()
                .position(|row| matches!(&row.destination, Destination::Midi(value) if value == &target.port))
                .unwrap_or_else(|| {
                    rows.push(Row {
                        destination: Destination::Midi(target.port.clone()),
                        label: format!("MIDI · {} · недоступен", target.port.name),
                        available: false,
                    });
                    rows.len() - 1
                })
        });
        let source = selected
            .and_then(|target| {
                sources
                    .iter()
                    .position(|source| source.id == target.source_port)
            })
            .or_else(|| (sources.len() == 1).then_some(0));
        Self {
            rows,
            cursor,
            remember: false,
            buffer_profile: BufferProfile::Stable,
            channels: selected.map_or(0, |target| target.channels.mask()),
            sources,
            source,
            focus: 13,
            legacy: None,
        }
    }

    pub fn row(&self) -> &Row {
        &self.rows[self.cursor]
    }

    pub fn toggle_buffer_profile(&mut self) {
        self.buffer_profile = match self.buffer_profile {
            BufferProfile::Stable => BufferProfile::LowLatency,
            BufferProfile::LowLatency => BufferProfile::Stable,
        };
    }

    pub fn midi(&self) -> Option<&Port> {
        match &self.row().destination {
            Destination::Midi(port) => Some(port),
            Destination::Audio(_) => None,
        }
    }

    pub fn available_channel(&self, channel: u8) -> bool {
        channel < 16
            && self.row().available
            && self
                .midi()
                .is_some_and(|port| port.available_channels() & (1 << channel) != 0)
    }

    pub fn select_row(&mut self, next: usize) {
        let next = next.min(self.rows.len() - 1);
        if next != self.cursor {
            self.cursor = next;
            // An explicit reservation belongs to one exact output identity.
            self.channels = 0;
            self.source = (self.sources.len() == 1).then_some(0);
            self.focus = 13;
        }
    }

    pub fn move_source(&mut self, forward: bool) {
        let count = self.sources.len();
        if count == 0 || self.midi().is_none() {
            return;
        }
        self.source = Some(match self.source {
            None if forward => 0,
            None => count - 1,
            Some(index) if forward => (index + 1) % count,
            Some(index) => (index + count - 1) % count,
        });
    }

    pub fn toggle_channel(&mut self, channel: u8) -> Result<(), &'static str> {
        if !self.available_channel(channel) {
            return Err("Этот канал недоступен на выбранном MIDI-выходе");
        }
        self.channels ^= 1 << channel;
        Ok(())
    }

    pub fn target(&self) -> Result<Option<MidiTarget>, &'static str> {
        if !self.row().available {
            return Err("Выход недоступен. Выберите устройство снова");
        }
        let Some(port) = self.midi() else {
            return Ok(None);
        };
        let source = self
            .source
            .and_then(|index| self.sources.get(index))
            .ok_or("Выберите исходный MIDI-порт. Порты не объединяются автоматически")?;
        let channels = Channels::new(self.channels)?;
        if channels.mask() & !port.available_channels() != 0 {
            return Err("Выбранные каналы недоступны на MIDI-выходе");
        }
        if self.note_count() == 0 {
            return Err("На выбранном исходном порту и каналах нет нот");
        }
        Ok(Some(MidiTarget {
            port: port.clone(),
            channels,
            source_port: source.id,
        }))
    }

    pub fn note_count(&self) -> usize {
        self.source
            .and_then(|index| self.sources.get(index))
            .map_or(0, |source| {
                source
                    .notes
                    .iter()
                    .enumerate()
                    .filter(|(channel, _)| self.channels & (1 << channel) != 0)
                    .map(|(_, count)| count)
                    .sum()
            })
    }

    pub fn source_label(&self) -> String {
        match self.source.and_then(|index| self.sources.get(index)) {
            Some(source) => format!(
                "Исходный MIDI-порт {} · {} нот",
                source.id,
                self.note_count()
            ),
            None => "Выберите исходный MIDI-порт".into(),
        }
    }

    pub fn enabled(&self, key: usize) -> bool {
        match key {
            27 => true,
            13 => self.target().is_ok(),
            0x25 => self.cursor > 0,
            0x27 => self.cursor + 1 < self.rows.len(),
            super::REMEMBER | super::BUFFER_PROFILE | super::LEGACY_PREVIEW => {
                self.midi().is_none()
            }
            SOURCE_PREVIOUS | SOURCE_NEXT => self.midi().is_some() && self.sources.len() > 1,
            CHANNEL..=0x71f => self.available_channel((key - CHANNEL) as u8),
            _ => false,
        }
    }

    pub fn next_focus(&mut self) {
        let mut order = vec![0x25, 0x27];
        if self.midi().is_some() {
            order.extend([SOURCE_PREVIOUS, SOURCE_NEXT]);
            order.extend(CHANNEL..CHANNEL + 16);
        } else {
            order.extend([
                super::LEGACY_PREVIEW,
                super::BUFFER_PROFILE,
                super::REMEMBER,
            ]);
        }
        order.extend([27, 13]);
        order.retain(|key| self.enabled(*key));
        if !order.is_empty() {
            let next = order
                .iter()
                .position(|&key| key == self.focus)
                .map_or(0, |index| (index + 1) % order.len());
            self.focus = order[next];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_audio_is_not_replaced_by_same_name_or_default() {
        let selected = Some("absent".to_owned());
        let p = Picker::new(
            vec![("other".into(), "USB".into())],
            &selected,
            vec![],
            None,
            vec![],
        );
        assert_eq!(p.cursor, 2);
        assert_eq!(p.row().destination, Destination::Audio(selected));
        assert!(!p.enabled(13));
        assert_eq!(p.rows[0].destination, Destination::Audio(None));
    }

    #[test]
    fn source_ports_are_kept_separate_and_channels_count_exact_notes() {
        let mut song =
            pianino_midi::parse(include_bytes!("../../../../../fixtures/neon-etude.mid")).unwrap();
        assert!(song.notes.len() >= 3);
        song.notes.truncate(3);
        song.notes[0].port = 4;
        song.notes[0].channel = 1;
        song.notes[1].port = 7;
        song.notes[1].channel = 1;
        song.notes[2].port = 4;
        song.notes[2].channel = 2;
        let source = sources(&song);
        let mut p = Picker::new(vec![], &None, vec![], None, source);
        assert!(p.source.is_none());
        p.source = p.sources.iter().position(|source| source.id == 4);
        p.channels = 1 << 1;
        assert_eq!(p.note_count(), 1);
        p.channels |= 1 << 2;
        assert_eq!(p.note_count(), 2);
        assert!(p.source_label().contains("порт 4"));
    }

    #[test]
    fn equal_names_do_not_carry_channel_reservations_to_another_identity() {
        let first = Port::diagnostic(0, 0xffff).unwrap();
        let second = Port::diagnostic(1, 0x00ff).unwrap();
        assert_eq!(first.name, second.name);
        assert_ne!(first, second);
        let mut notes = [0; 16];
        notes[0] = 2;
        let mut picker = Picker::new(
            vec![],
            &None,
            vec![first.clone(), second],
            None,
            vec![SourcePort { id: 7, notes }],
        );
        picker.select_row(1);
        assert_eq!((picker.channels, picker.source), (0, Some(0)));
        assert!(!picker.enabled(13));
        picker.toggle_channel(0).unwrap();
        let selected = picker.target().unwrap().unwrap();
        assert_eq!(selected.port, first);
        assert_eq!(selected.source_port, 7);
        assert_eq!(selected.channels.mask(), 1);
        assert_eq!(picker.note_count(), 2);
        picker.select_row(2);
        assert_eq!(picker.channels, 0);
        assert!(picker.toggle_channel(8).is_err());
        assert!(!picker.enabled(13));
        picker.select_row(1);
        assert_eq!(picker.channels, 0);
    }

    #[test]
    fn multiple_source_ports_require_an_explicit_choice_and_queries_are_read_only() {
        let mut picker = Picker::new(
            vec![],
            &None,
            vec![Port::diagnostic(0, 1).unwrap()],
            None,
            vec![
                SourcePort {
                    id: 4,
                    notes: [1; 16],
                },
                SourcePort {
                    id: 9,
                    notes: [2; 16],
                },
            ],
        );
        picker.select_row(1);
        picker.toggle_channel(0).unwrap();
        assert!(picker.source.is_none());
        assert!(picker.target().is_err());
        picker.move_source(true);
        assert_eq!(picker.target().unwrap().unwrap().source_port, 4);
        let before = (
            picker.cursor,
            picker.channels,
            picker.source,
            picker.remember,
        );
        for _ in 0..3 {
            assert!(picker.enabled(13));
            assert_eq!(picker.note_count(), 1);
            let _ = picker.source_label();
        }
        picker.next_focus();
        assert_eq!(
            (
                picker.cursor,
                picker.channels,
                picker.source,
                picker.remember
            ),
            before
        );
        picker.move_source(true);
        assert_eq!(picker.target().unwrap().unwrap().source_port, 9);
        assert_eq!(picker.note_count(), 2);
    }
}
