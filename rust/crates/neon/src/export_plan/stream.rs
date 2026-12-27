//! E07 selected-stream publication binds the displayed archive, never the
//! edited keyboard projection or an external path named by a legacy file.
use super::{Book, Failure, Project, ProjectSnapshot, STALE};
use pianino_midi::legacy_stream;
pub(crate) use pianino_midi::legacy_stream::Stream;
use std::sync::atomic::{AtomicBool, Ordering};

fn index(stream: Stream) -> usize {
    match stream {
        Stream::MidiEvents => 0,
        Stream::SourceData => 1,
    }
}

pub(super) struct Stamp {
    root: ProjectSnapshot,
    selected: usize,
    generation: u64,
}
impl Stamp {
    pub(super) fn matches(&self, book: &Book) -> bool {
        book.open
            && book.streams
            && self.root.matches(book.root())
            && self.selected == book.archive.selected
            && self.generation == book.archive.generation
    }
}

pub(super) struct Capture {
    project: Project,
    selected: usize,
    generation: u64,
    active: bool,
}
pub(super) struct Prepared {
    pub bytes: Vec<u8>,
    pub stamp: Stamp,
    pub lines: Vec<String>,
}
impl Capture {
    pub(super) fn new(book: &Book) -> Self {
        Self {
            project: book.root().clone(),
            selected: book.archive.selected,
            generation: book.archive.generation,
            active: book.open && book.streams,
        }
    }
    pub(super) fn prepare(self, stream: Stream, cancel: &AtomicBool) -> Result<Prepared, Failure> {
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        if !self.active || self.selected != index(stream) {
            return Err(Failure::Fault(STALE.into()));
        }
        let count = legacy_stream::count(&self.project, stream);
        if self.project.sheet().is_none() || count == 0 {
            return Err(Failure::Fault(
                "В выбранном архивном потоке нет MIDI-событий. Выберите другой доступный поток."
                    .into(),
            ));
        }
        let bytes =
            legacy_stream::encode_cancellable(&self.project, stream, cancel).map_err(|why| {
                if why == legacy_stream::CANCELLED {
                    Failure::Cancelled
                } else {
                    Failure::Fault(why)
                }
            })?;
        let name = match stream {
            Stream::MidiEvents => "Партия из документа (MidiEvents)",
            Stream::SourceData => "Исходник рабочей области (MusicWorkspace.SourceData)",
        };
        let track_ids = self.project.sheet().is_some_and(|sheet| {
            let events = match stream {
                Stream::MidiEvents => sheet.events.as_slice(),
                Stream::SourceData => sheet
                    .workspace
                    .as_ref()
                    .map_or(&[][..], |workspace| workspace.source_events.as_slice()),
            };
            events.iter().any(|event| event.track_index != -1)
        });
        Ok(Prepared {
            stamp: Stamp {
                root: self.project.snapshot(),
                selected: self.selected,
                generation: self.generation,
            },
            bytes,
            lines: vec![
                format!("Выбран поток: {name}. Исходных MIDI-сообщений: {count}."),
                "Сохраняются исходные сообщения, каналы и их порядок. Правки клавишной партии, микшер и адаптация не применяются.".into(),
                "Время округляется до 20 мкс. Карта темпа и структура исходного MIDI-файла в документе отсутствуют и не восстанавливаются.".into(),
                if track_ids {
                    "Новый MIDI содержит одну дорожку. Сохранённые идентификаторы исходных дорожек переносятся в метаданные; исходное разбиение на MIDI-дорожки не восстанавливается."
                } else {
                    "Новый MIDI содержит одну дорожку. Идентификаторы исходных дорожек в потоке не сохранены; исходное разбиение на MIDI-дорожки не восстанавливается."
                }.into(),
                "Создаётся новый отдельный файл. Документ, встроенные исходники и существующие файлы не изменяются.".into(),
            ],
        })
    }
}
