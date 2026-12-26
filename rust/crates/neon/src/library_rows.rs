//! Read-only, bounded metadata for the visible library page. The window never
//! opens a source to paint or publish UIA. One persistent application lane owns
//! reads; page, library revision and exact source tickets retire old replies.
use crate::{
    library::{Id, Song},
    notes::{loading, writing::Input},
};
use pianino_neon::queue_work::{Lane, Task};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) const PAGE_LIMIT: usize = 128;
const CACHE_LIMIT: usize = 256;
pub(crate) type Revision = (PathBuf, Option<[u8; 32]>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub id: Id,
    pub path: PathBuf,
    pub digest: [u8; 32],
}
impl From<&Song> for Source {
    fn from(song: &Song) -> Self {
        Self {
            id: song.id,
            path: song.path.clone(),
            digest: song.digest,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Information {
    #[default]
    Unknown,
    Pending,
    Known(u64),
    Missing,
    Changed,
    Invalid,
}
impl Information {
    pub fn duration(self) -> String {
        match self {
            Self::Known(us) => clock(us),
            Self::Pending => "проверяется…".into(),
            _ => "неизвестна".into(),
        }
    }
    pub fn source(self) -> &'static str {
        match self {
            Self::Known(_) => "прочитан; при открытии проверяется повторно",
            Self::Unknown => "ещё не проверен",
            Self::Pending => "проверяется в фоне",
            Self::Missing => "файл недоступен",
            Self::Changed => "файл изменился; требуется явное обновление",
            Self::Invalid => "не удалось прочитать партитуру",
        }
    }
    pub fn warning(self) -> bool {
        matches!(self, Self::Missing | Self::Changed | Self::Invalid)
    }
}

pub(crate) fn clock(us: u64) -> String {
    let ms = us / 1_000;
    let seconds = ms / 1_000;
    if seconds >= 3_600 {
        format!(
            "{}:{:02}:{:02}.{:03}",
            seconds / 3_600,
            seconds / 60 % 60,
            seconds % 60,
            ms % 1_000
        )
    } else {
        format!("{:02}:{:02}.{:03}", seconds / 60, seconds % 60, ms % 1_000)
    }
}

pub(crate) fn format(song: &Song) -> &'static str {
    match song.path.extension().and_then(|s| s.to_str()) {
        Some(s) if s.eq_ignore_ascii_case("mid") || s.eq_ignore_ascii_case("midi") => "MIDI",
        Some(s) if s.eq_ignore_ascii_case("pianino") => "Pianino",
        Some(s) if s.eq_ignore_ascii_case("autoplay") => "Autoplay",
        Some(s) if s.eq_ignore_ascii_case("txt") => "TXT",
        _ => "неизвестен",
    }
}

pub(crate) fn tags(tags: &[String]) -> String {
    format!(
        "Теги: {}",
        if tags.is_empty() {
            "нет".into()
        } else {
            tags.join(", ")
        }
    )
}

pub(crate) fn help(
    song: &Song,
    information: Information,
    labels: &[String],
    checked: bool,
) -> String {
    format!(
        "{}. Формат файла: {}. Длительность партитуры: {}. Источник: {}. {}. Проверено пользователем: {}. {}.",
        song.path.display(),
        format(song),
        information.duration(),
        information.source(),
        tags(labels),
        if checked { "да" } else { "нет" },
        if song.favorite {
            "Избранное"
        } else {
            "Композиция"
        }
    )
}

#[derive(Clone)]
struct Entry {
    source: Source,
    information: Information,
}

struct Answer {
    generation: u64,
    revision: Revision,
    rows: Vec<(Source, Information)>,
}

pub(crate) struct ReaderLane(Lane<Answer>);
impl Default for ReaderLane {
    fn default() -> Self {
        Self(Lane::new("library-row-information"))
    }
}

#[derive(Default)]
pub(crate) struct Rows {
    revision: Option<Revision>,
    generation: u64,
    visible: Vec<Source>,
    cache: VecDeque<Entry>,
    active: Option<Task<Answer>>,
    pending: Vec<Source>,
}

impl Rows {
    pub fn page(&mut self, revision: Revision, sources: impl IntoIterator<Item = Source>) -> bool {
        let mut visible = Vec::new();
        for source in sources.into_iter().take(PAGE_LIMIT) {
            if !visible.contains(&source) {
                visible.push(source);
            }
        }
        if self.revision.as_ref() == Some(&revision) && self.visible == visible {
            return false;
        }
        self.cancel();
        // The cache describes the exact sources in one committed index, not
        // a promise that their paths still contain those bytes. Open retains
        // its independent live digest check. An index edit starts a new visit
        // to these facts; ordinary paints never trigger periodic decoding.
        if self.revision.as_ref() != Some(&revision) {
            self.cache.clear();
        }
        self.revision = Some(revision);
        self.visible = visible;
        true
    }
    fn cancel(&mut self) {
        self.active = None;
        self.pending.clear();
        self.generation = self.generation.wrapping_add(1);
    }
    pub fn hide(&mut self) {
        self.cancel();
        self.visible.clear();
        // Subpanels retire pending publication, but returning to this same
        // library revision can reuse completed facts. Dropping Panel drops
        // the whole cache; a changed revision clears it in page().
    }
    fn entry(&self, source: &Source) -> Option<&Entry> {
        self.cache.iter().find(|entry| entry.source == *source)
    }
    pub fn information(&self, song: &Song) -> Information {
        let source = Source::from(song);
        self.entry(&source).map_or_else(
            || {
                if self.pending.contains(&source) {
                    Information::Pending
                } else {
                    Information::Unknown
                }
            },
            |entry| entry.information,
        )
    }
    fn store(&mut self, source: Source, information: Information) {
        self.cache.retain(|entry| entry.source.id != source.id);
        self.cache.push_front(Entry {
            source,
            information,
        });
        self.cache.truncate(CACHE_LIMIT);
    }
    pub fn schedule(&mut self, lane: &mut ReaderLane) -> bool {
        if self.active.is_some() {
            return false;
        }
        let Some(revision) = self.revision.clone() else {
            return false;
        };
        let due: Vec<_> = self
            .visible
            .iter()
            .filter(|source| self.entry(source).is_none())
            // Publish each completed row before admitting the next source.
            // A slow file does not hide the earlier rows in a page batch.
            .take(1)
            .cloned()
            .collect();
        if due.is_empty() {
            return false;
        }
        let generation = self.generation;
        self.pending.clone_from(&due);
        match lane.0.submit(move |cancel| {
            let mut rows = Vec::new();
            for source in due {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                let information = read(&source, cancel);
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                rows.push((source, information));
            }
            Answer {
                generation,
                revision,
                rows,
            }
        }) {
            Ok(task) => self.active = Some(task),
            Err(_) => {
                for source in std::mem::take(&mut self.pending) {
                    self.store(source, Information::Unknown);
                }
            }
        }
        true
    }
    fn receive(&mut self, answer: Answer) -> bool {
        if answer.generation != self.generation || Some(&answer.revision) != self.revision.as_ref()
        {
            return false;
        }
        let mut changed = false;
        for (source, information) in answer.rows {
            if self.visible.contains(&source) && self.pending.contains(&source) {
                self.store(source, information);
                changed = true;
            }
        }
        changed
    }
    pub fn poll(&mut self) -> bool {
        let Some(answer) = Task::take(&mut self.active) else {
            return false;
        };
        let changed = match answer {
            Ok(answer) => self.receive(answer),
            Err(_) => {
                for source in self.pending.clone() {
                    self.store(source, Information::Unknown);
                }
                true
            }
        };
        self.pending.clear();
        changed
    }
    pub fn timer_delay(&self) -> u32 {
        if self.active.is_some()
            || self
                .visible
                .iter()
                .any(|source| self.entry(source).is_none())
        {
            25
        } else {
            0
        }
    }
}

fn read(source: &Source, cancel: &AtomicBool) -> Information {
    if cancel.load(Ordering::Acquire) {
        return Information::Unknown;
    }
    if !std::fs::symlink_metadata(&source.path).is_ok_and(|m| m.is_file()) {
        return Information::Missing;
    }
    let Ok(loaded) = loading::read(&source.path, true, cancel) else {
        return Information::Invalid;
    };
    if loaded.digest != source.digest {
        return Information::Changed;
    }
    let duration = match loaded.input {
        Input::Score(book) => Some(book.project.song().duration_us),
        Input::Draft(mut editor) => editor.check().map(|project| project.song().duration_us),
    };
    if cancel.load(Ordering::Acquire) {
        return Information::Unknown;
    }
    duration.map_or(Information::Invalid, Information::Known)
}

#[cfg(test)]
#[path = "library_rows/tests.rs"]
mod tests;
