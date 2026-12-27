//! E07 view state is separate from the edited keyboard score and its history.
use super::Book;
use pianino_midi::{
    Project,
    archive::{Index, Message},
    legacy::Event,
};
use std::collections::BTreeSet;

pub const DOCUMENT: usize = 0x3600;
pub const WORKSPACE: usize = 0x3601;
pub const PREVIOUS: usize = 0x3602;
pub const NEXT: usize = 0x3603;
pub const MATERIAL: usize = 0x3604;
pub const ORIGINAL: usize = 0x3605;
pub const EDITED: usize = 0x3606;
pub const PROJECT: usize = 0x3607;
pub const LISTEN: usize = 0x3608;
pub const SAVE_STREAM: usize = 0x3609;
pub const EXACT_SOURCE: usize = 0x360a;
pub const SOUND: usize = 0x360b;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceKind {
    Autoplay,
    Text,
    Sequence,
    Html,
}
impl SourceKind {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Autoplay => "autoplay",
            Self::Text => "txt",
            Self::Sequence => "sequence",
            Self::Html => "html",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Autoplay => "Точная копия исходных нот .autoplay",
            Self::Text => "Точная копия исходного TXT",
            Self::Sequence => "Точная копия исходного .sequence",
            Self::Html => "Точная копия исходной страницы HTML",
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Autoplay => "source-autoplay",
            Self::Text => "source-txt",
            Self::Sequence => "source-sequence",
            Self::Html => "source-html",
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Summary {
    pub events: usize,
    pub notes: usize,
    pub tracks: usize,
    pub channels: usize,
}
pub struct View {
    midi: Option<Index>,
    pub summaries: [Summary; 2],
    pub selected: usize,
    pub cursors: [usize; 2],
    pub menu: bool,
    pub focus: usize,
    pub generation: u64,
    pub material: &'static str,
    pub(crate) source_copy: Option<SourceKind>,
}

fn events(root: &Project, stream: usize) -> &[Event] {
    let Some(sheet) = root.sheet() else {
        return &[];
    };
    if stream == 0 {
        &sheet.events
    } else {
        sheet
            .workspace
            .as_ref()
            .map_or(&[], |workspace| workspace.source_events.as_slice())
    }
}
fn channel_name(status: u8, data2: u8) -> &'static str {
    match status & 0xf0 {
        0x80 => "Отпускание ноты",
        0x90 if data2 == 0 => "Отпускание ноты (Note On 0)",
        0x90 => "Нажатие ноты",
        0xa0 => "Полифоническое давление",
        0xb0 => "Контроллер",
        0xc0 => "Смена программы",
        0xd0 => "Давление канала",
        0xe0 => "Изменение высоты",
        _ => "Сообщение MIDI",
    }
}
impl View {
    pub fn new(root: &Project, name: &str) -> Result<Self, String> {
        let midi = if root.sheet().is_none() {
            Some(Index::read(root.bytes()).map_err(|error| error.to_string())?)
        } else {
            None
        };
        let mut summaries = [Summary::default(); 2];
        for (stream, summary) in summaries.iter_mut().enumerate() {
            let mut tracks = BTreeSet::new();
            let mut channels = [false; 16];
            if stream == 0
                && let Some(index) = &midi
            {
                summary.events = index.events().len();
                for event in index.events() {
                    tracks.insert(i32::from(event.id.track));
                    if let Message::Channel([status, _, velocity]) = event.message {
                        channels[usize::from(status & 15)] = true;
                        summary.notes += usize::from(status & 0xf0 == 0x90 && velocity != 0);
                    }
                }
            } else {
                let items = events(root, stream);
                summary.events = items.len();
                for event in items {
                    if event.track_index >= 0 {
                        tracks.insert(event.track_index);
                    }
                    channels[usize::from(event.status & 15)] = true;
                    summary.notes += usize::from(event.status & 0xf0 == 0x90 && event.data2 != 0);
                }
            }
            summary.tracks = tracks.len();
            summary.channels = channels.into_iter().filter(|present| *present).count();
        }
        let (material, source_copy) = match crate::catalog_project::original(root) {
            Ok(Some(source))
                if source.provider == pianino_neon::catalog::SourceId::VirtualPiano =>
            {
                ("HTML", Some(SourceKind::Html))
            }
            Ok(Some(_)) => (".sequence", Some(SourceKind::Sequence)),
            Err(_) => ("Встроенный исходник повреждён", None),
            _ if midi.is_some() => ("MIDI", None),
            _ if std::path::Path::new(name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("autoplay")) =>
            {
                (".autoplay", Some(SourceKind::Autoplay))
            }
            _ => ("TXT", Some(SourceKind::Text)),
        };
        Ok(Self {
            midi,
            summaries,
            selected: 0,
            cursors: [0; 2],
            menu: false,
            focus: DOCUMENT,
            generation: 1,
            material,
            source_copy,
        })
    }
    pub fn full_midi(&self) -> bool {
        self.midi.is_some()
    }
    pub fn count(&self) -> usize {
        self.summaries[self.selected].events
    }
    pub fn summary_line(&self) -> String {
        let summary = self.summaries[self.selected];
        format!(
            "Сообщений: {}   ·   Нажатий: {}   ·   Дорожек: {}   ·   Каналов: {}",
            summary.events,
            summary.notes,
            if summary.tracks == 0 && summary.events > 0 {
                "не указаны".into()
            } else {
                summary.tracks.to_string()
            },
            summary.channels
        )
    }
    pub fn material_line(&self) -> String {
        format!(
            "Исходный материал: {}. Правки клавишной партии не меняют эти события.",
            self.material
        )
    }
    pub fn notice(&self) -> &'static str {
        if self.full_midi() {
            "Все события MIDI показаны без нотных правок. Прослушивание — фортепианная проекция."
        } else {
            "Поток документа не содержит исходную карту темпа. Прослушивание — фортепиано."
        }
    }
    pub fn changed(&mut self) {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("archive view generations exhausted");
    }
    pub fn select(&mut self, stream: usize) {
        if stream < 2 && self.selected != stream {
            self.selected = stream;
            self.changed();
        }
    }
    pub fn step(&mut self, next: bool) {
        let current = self.cursors[self.selected];
        let next = if next {
            current
                .saturating_add(1)
                .min(self.count().saturating_sub(1))
        } else {
            current.saturating_sub(1)
        };
        if current != next {
            self.cursors[self.selected] = next;
            self.changed();
        }
    }
    pub fn detail(&self, root: &Project) -> [String; 3] {
        let cursor = self.cursors[self.selected];
        if self.selected == 0
            && let Some(event) = self
                .midi
                .as_ref()
                .and_then(|index| index.events().get(cursor))
        {
            let (kind, channel) = match event.message {
                Message::Channel([status, _, data2]) => (
                    channel_name(status, data2).to_owned(),
                    format!("{}", (status & 15) + 1),
                ),
                Message::Meta(kind) => (format!("Метасобытие 0x{kind:02X}"), "—".into()),
                Message::SysEx => ("Системное сообщение SysEx".into(), "—".into()),
            };
            return [
                format!("Событие {} / {}   ·   {kind}", cursor + 1, self.count()),
                format!(
                    "Позиция: {} ticks   ·   Дорожка {}   ·   Номер в дорожке {}",
                    event.tick,
                    event.id.track + 1,
                    event.id.ordinal + 1
                ),
                format!("Порт: {}   ·   Канал: {channel}", event.port),
            ];
        }
        if let Some(event) = events(root, self.selected).get(cursor) {
            let track = if event.track_index < 0 {
                "не указана".into()
            } else {
                (event.track_index + 1).to_string()
            };
            return [
                format!(
                    "Событие {} / {}   ·   {}",
                    cursor + 1,
                    self.count(),
                    channel_name(event.status, event.data2)
                ),
                format!("Позиция: {:.3} мс   ·   Дорожка {track}", event.time_ms),
                format!(
                    "Порт: не сохранён в документе   ·   Канал: {}",
                    (event.status & 15) + 1
                ),
            ];
        }
        [
            "В документе нет выбранного потока".into(),
            "Выберите другой источник событий.".into(),
            "Порт: —   ·   Канал: —".into(),
        ]
    }
    pub fn enabled(&self, key: usize, book: &Book) -> bool {
        match key {
            PREVIOUS => self.count() > 0 && self.cursors[self.selected] > 0,
            NEXT => self.cursors[self.selected] + 1 < self.count(),
            LISTEN => self.count() > 0,
            // D02 OriginalMidi reads original_book(), which can differ after
            // a text-score conversion. Never export that as this stream.
            SAVE_STREAM => self.count() > 0 && (!self.full_midi() || book.backup.is_none()),
            ORIGINAL => book.original_book().archive.full_midi(),
            EXACT_SOURCE => book.original_book().archive.source_copy.is_some(),
            // The existing D02 working Text projection supports applied
            // legacy notes. An active raw text editor has a different owner.
            EDITED => book.project.sheet().is_none() || book.text.is_none(),
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MIDI: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x14\0\xff\x21\x01\x07\0\xc2\x09\0\x92\x3c\x50\x60\x82\x3c\0\0\xff\x2f\0";

    #[test]
    fn selection_reads_full_midi_without_changing_applied_edits_or_saved_state() {
        let mut book = Book::read(std::path::Path::new("local-exercise.mid"), MIDI).unwrap();
        book.project
            .set(&[(
                book.id(),
                pianino_midi::Edit {
                    velocity: Some(55),
                    ..Default::default()
                },
            )])
            .unwrap();
        let before = book.recovery_bytes().unwrap();
        assert_eq!(book.archive.summaries[0].events, 5);
        assert!(!book.has_layer(1));
        assert_eq!(book.archive.summaries[0].notes, 1);
        book.archive.step(true);
        assert!(book.archive.detail(book.root())[0].contains("Смена программы"));
        assert!(book.archive.detail(book.root())[2].contains("Порт: 7   ·   Канал: 3"));
        let generation = book.archive.generation;
        book.archive.select(1);
        assert_eq!(book.archive.count(), 0);
        let absent = book.archive.detail(book.root());
        assert!(absent.iter().all(|line| !line.is_empty()));
        assert_eq!(absent[2], "Порт: —   ·   Канал: —");
        assert!(!book.archive.enabled(NEXT, &book));
        assert!(!book.archive.enabled(LISTEN, &book));
        book.archive.select(0);
        assert_eq!(book.archive.cursors[0], 1);
        assert!(book.archive.generation > generation);
        assert_eq!(book.recovery_bytes().unwrap(), before);
        assert_eq!(book.root().bytes(), MIDI);
        assert!(!book.saved);
    }

    #[test]
    fn legacy_event_ports_stay_unspecified_and_each_stream_keeps_its_cursor() {
        let bytes = include_bytes!("../../../../fixtures/t05-streams.autoplay");
        let mut book = Book::read(std::path::Path::new("local-exercise.autoplay"), bytes).unwrap();
        let before = book.recovery_bytes().unwrap();
        assert!(!book.archive.full_midi());
        assert!(book.archive.count() > 1);
        book.archive.step(true);
        let first = book.archive.detail(book.root());
        assert!(first[2].contains("не сохранён"));
        assert!(first[1].contains("мс"));
        book.archive.select(1);
        assert!(book.archive.count() > 0);
        assert_eq!(book.archive.cursors[1], 0);
        book.archive.select(0);
        assert_eq!(book.archive.detail(book.root()), first);
        for _ in 0..book.archive.count() + 5 {
            book.archive.step(true);
        }
        assert!(!book.archive.enabled(NEXT, &book));
        assert_eq!(book.recovery_bytes().unwrap(), before);
    }

    #[test]
    fn a_retained_other_source_is_not_substituted_for_the_selected_midi_stream() {
        let mut book = Book::read(std::path::Path::new("working.mid"), MIDI).unwrap();
        let old = Book::read(std::path::Path::new("retained.mid"), MIDI).unwrap();
        book.backup = Some(Box::new(old));
        assert!(book.archive.enabled(ORIGINAL, &book));
        assert!(book.archive.enabled(EDITED, &book));
        assert!(!book.archive.enabled(SAVE_STREAM, &book));
    }
}
