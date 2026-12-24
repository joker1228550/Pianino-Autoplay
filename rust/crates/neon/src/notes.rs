//! The source cursor follows the original event, even after reordering or
//! exclusion. A draft is a sparse change set. Opening a card costs no reprojection.
#[path = "notes/batch.rs"]
mod batch;
#[path = "notes/gesture.rs"]
pub mod gesture;
#[cfg(any(windows, test))]
#[path = "notes/loading.rs"]
pub(crate) mod loading;
#[path = "notes/pad.rs"]
pub mod pad;
#[path = "notes/pending.rs"]
mod pending;
#[path = "notes/roll_edit.rs"]
pub mod roll_edit;
#[path = "notes/selection.rs"]
pub mod selection;
#[path = "notes/tracks.rs"]
pub mod tracks;
#[path = "notes/writing.rs"]
pub mod writing;
use batch::Batch;
pub use pianino_midi::project_file::pending::Kind as PendingKind;
use pianino_midi::{Edit, Note, NoteId, Project, SourceInfo, project_file};
use selection::Selection;
use std::path::{Path, PathBuf};

pub const FIELDS: [&str; 8] = [
    "Привязка",
    "Шаг сетки",
    "Сила нажатия",
    "Длина",
    "Смещение",
    "Перенос",
    "В партии",
    "Микроритм",
];
pub const FIELD: usize = 0x1000;
pub const SELECT: usize = 0x10000;

pub struct StreamStats {
    pub bars: [u8; 64],
    pub notes: usize,
}
impl StreamStats {
    fn summarize(events: &[pianino_midi::legacy::Event]) -> Self {
        let mut bars = [0; 64];
        let end = events.last().map_or(0., |e| e.time_ms).max(1.);
        let mut notes = 0;
        for e in events
            .iter()
            .filter(|e| e.status & 0xf0 == 0x90 && e.data2 != 0)
        {
            let idx = ((e.time_ms / end * 64.) as usize).min(63);
            bars[idx] = bars[idx].max(e.data2);
            notes += 1;
        }
        Self { bars, notes }
    }
}
pub struct Book {
    // Only the internal home constructor may have no source notes.
    // It is not an opened or savable document.
    home: bool,
    pub text: Option<writing::Editor>,
    pub text_focus: bool,
    pub backup: Option<Box<Book>>,
    script: Option<project_file::writing::Draft>,
    switched: bool,
    pub stream_stats: [StreamStats; 2],
    pub project: Project,
    name: String,
    path: PathBuf,
    disk: Option<[u8; 32]>,
    saved_edits: tracks::Stamp,
    pub layers: tracks::Layers,
    pub rack: Option<tracks::Rack>,
    pub track_focus: bool,
    pub saved: bool,
    pub open: bool,
    pub streams: bool,
    pub stream_phase: usize,
    pub cursor: usize,
    /// View-only scrolling is invalidated by navigation or a new source root.
    viewport: Option<(usize, usize, usize)>,
    pub draft: Option<Edit>,
    pub selection: Option<Selection>,
    pub batch: Option<Batch>,
    pub pick_focus: bool,
    pub field: usize,
    pub group: bool,
    pub message: Option<&'static str>,
    pub error: bool,
    pub export_note: Option<String>,
}
fn midi_open_error(why: String) -> String {
    match why.as_str() {
        "truncated chunk or event" => "Файл MIDI обрывается. Выберите полную копию.",
        "only SMF 0 and 1 are supported" => "Выберите файл MIDI в формате 0 или 1.",
        "expected nonzero PPQ (SMPTE unsupported)" => {
            "Для MIDI нужна ненулевая сетка PPQ. Разметка SMPTE не поддерживается."
        }
        "file size limit" => "Файл MIDI слишком большой. Выберите файл меньшего размера.",
        "note count limit" | "event count limit" | "tempo event limit" => {
            "Слишком много событий MIDI. Сократите партию или разделите её."
        }
        "note off without note on" => "В MIDI есть отпускание ноты без нажатия.",
        "unterminated note" => "В MIDI есть нота без отпускания.",
        "missing End of Track" | "invalid or non-final End of Track" => {
            "Повреждено окончание дорожки MIDI."
        }
        "zero tempo" | "invalid tempo length" => "В файле MIDI неверно задан темп.",
        "invalid track count" | "missing MTrk chunk" | "excess MTrk chunk" => {
            "Число дорожек MIDI не совпадает с заголовком."
        }
        _ if !why.is_ascii() => return why,
        _ => "Не удалось прочитать MIDI. Проверьте структуру файла.",
    }
    .into()
}

#[test]
fn opening_a_damaged_midi_explains_the_cause_in_russian() {
    let path = Path::new("Копия.mid");
    for (bytes, detail) in [
        (&b"MThd\0\0\0\x06\0"[..], "обрывается"),
        (&b"MThd\0\0\0\x06\0\x02\0\x01\0\x60"[..], "формате 0 или 1"),
        (&b"MThd\0\0\0\x06\0\0\0\x01\0\0"[..], "PPQ"),
    ] {
        let Err(why) = Book::read(path, bytes) else {
            panic!("accepted malformed input")
        };
        assert!(why.contains(detail), "{why}");
    }
}

#[test]
fn registration_pins_original_midi_and_refuses_home_or_relative_paths() {
    let path = std::env::temp_dir().join("pianino-registration.mid");
    let bytes = include_bytes!("../../../fixtures/neon-etude.mid");
    let book = Book::read(&path, bytes).unwrap();
    assert_eq!(
        book.registration_source(&path),
        Some((path.as_path(), None))
    );
    assert_eq!(book.registration_source(Path::new("relative.mid")), None);
    assert_eq!(
        Book::empty_home(&path).unwrap().registration_source(&path),
        None
    );
}

impl Book {
    #[cfg(any(windows, test))]
    pub fn empty_home(path: &Path) -> Result<Self, String> {
        // A valid zero-event SMF container keeps the existing project data
        // structures initialized. There are no placeholder notes or sound.
        Self::plain_mode(
            path,
            b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x04\0\xff\x2f\0",
            true,
        )
    }
    pub fn is_home(&self) -> bool {
        self.home
    }

    /// Registration names the saved project when it exists, not the raw
    /// MIDI that was originally opened. The optional token is the internal
    /// project revision, NOT the SHA-256 of the complete on-disk file.
    #[cfg(any(windows, test))]
    pub(crate) fn registration_source<'a>(
        &'a self,
        opened: &'a Path,
    ) -> Option<(&'a Path, Option<[u8; 32]>)> {
        if self.home
            || self.dirty()
            || self.open
            || self.text.is_some()
            || self.pending_kind().is_some()
            || !opened.is_absolute()
        {
            return None;
        }
        if let Some(revision) = self.disk {
            (self.saved
                && self.path.is_absolute()
                && loading::supported(&self.path)
                && (self.path == opened || self.path == opened.with_extension("pianino")))
            .then_some((self.path.as_path(), Some(revision)))
        } else {
            (loading::supported(opened)
                && self.path == opened.with_extension("pianino")
                && self.root().bytes().starts_with(b"MThd"))
            .then_some((opened, None))
        }
    }
    fn plain(path: &Path, bytes: &[u8]) -> Result<Self, String> {
        Self::plain_mode(path, bytes, false)
    }
    fn plain_mode(path: &Path, bytes: &[u8], home: bool) -> Result<Self, String> {
        let (root, extra, active, name, path, disk) = if project_file::is_project(bytes) {
            let (file, extra, active) = project_file::decode_layers(bytes)?;
            (
                file.project,
                extra,
                active,
                file.name,
                path.to_owned(),
                Some(file.revision),
            )
        } else {
            let name = path
                .file_name()
                .ok_or("Нет имени файла")?
                .to_string_lossy()
                .into_owned();
            let out = path.with_extension("pianino");
            (
                Project::open(bytes).map_err(|why| {
                    if bytes.starts_with(b"MThd") {
                        midi_open_error(why)
                    } else {
                        why
                    }
                })?,
                [None, None],
                0,
                name,
                out,
                None,
            )
        };
        let stream_stats = [
            StreamStats::summarize(root.sheet().map_or(&[], |s| s.events.as_slice())),
            StreamStats::summarize(
                root.sheet()
                    .and_then(|s| s.workspace.as_ref())
                    .map_or(&[], |ws| ws.source_events.as_slice()),
            ),
        ];
        let [events, source] = extra;
        let mut layers = tracks::Layers::new([Some(root), events, source], active);
        let project = layers.pool[active].take().ok_or("Нет активной партии")?;
        if project.song().notes.is_empty() && !home {
            return Err("В партии нет звучащих нот".into());
        }
        let mut book = Self {
            home,
            text: None,
            text_focus: false,
            backup: None,
            script: None,
            switched: false,
            stream_stats,
            layers,
            rack: None,
            track_focus: false,
            saved_edits: Default::default(),
            project,
            name,
            path,
            disk,
            saved: disk.is_some(),
            open: false,
            streams: false,
            stream_phase: 0,
            cursor: 0,
            viewport: None,
            draft: None,
            selection: None,
            batch: None,
            pick_focus: false,
            field: 0,
            group: false,
            message: None,
            error: false,
            export_note: None,
        };
        book.saved_edits = book.stamp();
        Ok(book)
    }
    pub fn id(&self) -> NoteId {
        self.project.ids()[self.cursor]
    }
    pub fn info(&self) -> &SourceInfo {
        self.project.info(self.id()).expect("original cursor")
    }
    pub fn original(&self) -> &Note {
        &self.project.original().notes[self.cursor]
    }
    pub fn links(&self) -> &[NoteId] {
        self.info().index.map_or(&[], |i| self.project.sources(i))
    }
    pub fn edit(&self) -> Edit {
        self.draft.unwrap_or_else(|| self.project.edit(self.id()))
    }
    pub fn dirty(&self) -> bool {
        self.switched
            || self.text.as_ref().is_some_and(|e| !e.saved)
            || self
                .rack
                .as_ref()
                .is_some_and(|rack| rack.dirty() || rack.layer != self.layers.active)
            || self.batch.as_ref().is_some_and(Batch::dirty)
            || self
                .draft
                .is_some_and(|draft| draft != self.project.edit(self.id()))
            || (!self.saved && !self.matches_saved())
    }
    pub fn audition_start(&self) -> Result<u64, &'static str> {
        if self.home {
            return Err("Сначала откройте или создайте композицию.");
        }
        let tick = self.original().start_tick;
        let onset = tick.min(self.edit().position(tick)?);
        Ok(self
            .project
            .original()
            .tempo_map
            .tick_to_frame(onset, pianino_preview::RATE)
            .ok_or("Слишком длинная партия")?
            .saturating_sub(u64::from(pianino_preview::RATE) / 3))
    }
    pub fn changed(&mut self) {
        self.saved = !self.switched && self.disk.is_some() && self.matches_saved();
    }
    pub fn save(&mut self) -> Result<(), &'static str> {
        if self.home {
            return Err("Сначала откройте или создайте композицию.");
        }
        self.save_to(&self.path.clone(), self.disk)?;
        self.message = Some("Проект .pianino сохранён. Для продолжения откройте его.");
        Ok(())
    }
    pub fn export(&mut self) -> Result<(), &'static str> {
        if self.home {
            return Err("Сначала откройте или создайте композицию.");
        }
        if let Some(original) = crate::catalog_project::original(self.original_book().root())
            .map_err(|_| "Встроенный исходный материал повреждён. Проект сохранён без изменений.")?
        {
            let (extension, message) = match original.provider {
                pianino_neon::catalog::SourceId::VirtualPiano => (
                    "original.html",
                    "Сохранена исходная страница .original.html без изменений.",
                ),
                _ => (
                    "original.sequence",
                    "Сохранён исходный .original.sequence без изменений.",
                ),
            };
            project_file::export_source_bytes(
                &self.path.with_extension(extension),
                &original.bytes,
            )?;
            self.message = Some(message);
            return Ok(());
        }
        let ext = if self.original_book().root().sheet().is_none() {
            "original.mid"
        } else if Path::new(&self.name)
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("autoplay"))
        {
            "original.autoplay"
        } else {
            "original.txt"
        };
        project_file::export_original(&self.path.with_extension(ext), self.original_book().root())?;
        self.message = Some(match ext {
            "original.mid" => "Сохранена точная копия исходника .original.mid без правок",
            "original.autoplay" => "Сохранена точная копия .original.autoplay без правок",
            _ => "Сохранена точная копия .original.txt без правок",
        });
        Ok(())
    }
    pub fn stream_path(&self, stream: pianino_midi::legacy_stream::Stream) -> Option<PathBuf> {
        use pianino_midi::legacy_stream::Stream;
        if self.home {
            return None;
        }
        let tag = match stream {
            Stream::MidiEvents => "events",
            Stream::SourceData => "workspace",
        };
        (1..=1000)
            .map(|n| {
                self.path.with_extension(if n == 1 {
                    format!("{tag}.mid")
                } else {
                    format!("{tag}-{n}.mid")
                })
            })
            .find(|p| !p.exists())
    }
    pub fn export_edits(&mut self) {
        if self.home {
            return;
        }
        for n in 1..=1000 {
            let ext = if n == 1 {
                "edited.autoplay".to_owned()
            } else {
                format!("edited-{n}.autoplay")
            };
            let path = self.path.with_extension(ext);
            if path.exists() {
                continue;
            }
            match pianino_midi::legacy_export::save(&path, &self.project) {
                Ok(()) => {
                    self.export_note = Some(format!(
                        "Сохранено · {}   /   Правки в клавишной партии, исходные MIDI-события сохранены",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                }
                Err(e) => {
                    self.error = true;
                    self.export_note = Some(e)
                }
            }
            return;
        }
        self.error = true;
        self.export_note = Some("Слишком много копий в папке".into());
    }
    pub fn begin(&mut self) {
        self.follow_cursor();
        self.draft = Some(self.project.edit(self.id()));
        self.field = 0;
        self.group = false;
    }
    pub fn jump(&mut self, k: usize) {
        self.follow_cursor();
        let last = self.project.ids().len() - 1;
        let current = self.cursor;
        self.cursor = match k {
            0x24 => 0,
            0x23 => last,
            0x21 => current.saturating_sub(5),
            0x22 => (current + 5).min(last),
            0x25 | 0x26 => current.saturating_sub(1),
            0x27 | 0x28 => (current + 1).min(last),
            9 if self.links().len() > 1 => {
                let ids = self.links();
                let i = ids.iter().position(|&v| v == self.id()).unwrap_or(0);
                self.project
                    .info(ids[(i + 1) % ids.len()])
                    .unwrap()
                    .original
            }
            SELECT..=usize::MAX => (k - SELECT).min(last),
            _ => current,
        };
    }
    /// The inspector can scroll without moving the editable note cursor. Normal
    /// navigation or another source layer resumes the centered cursor viewport.
    pub fn first_row(&self, visible: usize) -> usize {
        self.visible_first(visible, self.cursor.saturating_sub(visible.max(1) / 2))
    }
    /// The group picker keeps its paged keyboard layout, while UIA scrolling
    /// can move only the viewport. Neither route changes the marked note IDs.
    pub fn selection_first_row(&self, visible: usize) -> usize {
        let visible = visible.max(1);
        self.visible_first(visible, self.cursor / visible * visible)
    }
    fn visible_first(&self, visible: usize, fallback: usize) -> usize {
        let visible = visible.max(1);
        self.viewport
            .filter(|(cursor, document, _)| {
                *cursor == self.cursor && *document == self.project.bytes().as_ptr() as usize
            })
            .map_or(fallback, |(_, _, first)| first)
            .min(self.project.ids().len().saturating_sub(visible))
    }
    pub fn scroll_to(&mut self, first: usize, visible: usize) {
        self.viewport = Some((
            self.cursor,
            self.project.bytes().as_ptr() as usize,
            first.min(self.project.ids().len().saturating_sub(visible.max(1))),
        ));
    }
    pub fn follow_cursor(&mut self) {
        self.viewport = None;
    }
    pub fn grid(&self) -> u32 {
        let e = self.edit();
        if e.grid == 0 {
            u32::from(self.project.original().ppq).div_ceil(4)
        } else {
            e.grid
        }
    }
    pub fn value(&self, field: usize) -> String {
        if let Some(op) = &self.batch {
            return op.value(field, self.project.original().ppq);
        }
        let e = self.edit();
        let n = self.original();
        match field {
            0 => format!("{}%", e.strength),
            1 => format!("{} тик.", self.grid()),
            2 => e.velocity.unwrap_or(n.velocity).to_string(),
            3 => format!("{} тик.", e.length.unwrap_or(n.end_tick - n.start_tick)),
            4 => format!("{:+} тик.", e.offset),
            5 => format!("{:+} пт.", e.transpose),
            6 => if e.excluded { "Нет" } else { "Да" }.into(),
            _ => if e.free {
                "Свободный"
            } else {
                "По сетке"
            }
            .into(),
        }
    }
    pub fn adjust(&mut self, k: usize) {
        if self.batch.is_none() && k == 0x47 && self.links().len() > 1 {
            self.group = !self.group;
            return;
        }
        let mut e = self.edit();
        if k == 0x26 || k == 0x28 || k == 9 {
            self.field = (self.field + if k == 0x26 { 7 } else { 1 }) % 8;
            return;
        }
        let (field, up) = match k {
            0x51 => (0, true),
            0x56 => (2, true),
            0x4c => (3, true),
            0x44 => (4, true),
            0x4f => (5, true),
            0x58 => (6, true),
            0x46 => (7, true),
            0x25 | 0xbd => (self.field, false),
            0x27 | 0xbb => (self.field, true),
            FIELD..=0x100f => ((k - FIELD) / 2, k % 2 == 1),
            _ => return,
        };
        self.field = field;
        if let Some(op) = &mut self.batch {
            op.adjust(field, up, self.project.original().ppq);
            return;
        }
        let n = self.original();
        let delta = if up { 1 } else { -1 };
        match field {
            0 => {
                e.strength = if k == 0x51 {
                    match e.strength {
                        0..50 => 50,
                        50..100 => 100,
                        _ => 0,
                    }
                } else {
                    e.strength.saturating_add_signed(delta * 5).min(100)
                };
                if e.strength > 0 {
                    e.grid = self.grid()
                }
            }
            1 => {
                let base = u32::from(self.project.original().ppq);
                let steps = [
                    1,
                    base.div_ceil(16),
                    base.div_ceil(8),
                    base.div_ceil(6),
                    base.div_ceil(4),
                    base.div_ceil(3),
                    base.div_ceil(2),
                    base,
                    base * 2,
                    base * 4,
                ];
                e.grid = if up {
                    steps
                        .into_iter()
                        .find(|&v| v > self.grid())
                        .unwrap_or(base * 4)
                } else {
                    steps
                        .into_iter()
                        .rev()
                        .find(|&v| v < self.grid())
                        .unwrap_or(1)
                };
            }
            2 => {
                e.velocity = Some(
                    e.velocity
                        .unwrap_or(n.velocity)
                        .saturating_add_signed(delta)
                        .clamp(1, 127),
                )
            }
            3 => {
                e.length = Some(
                    e.length
                        .unwrap_or(n.end_tick - n.start_tick)
                        .saturating_add_signed(i64::from(delta))
                        .max(1),
                )
            }
            4 => e.offset = e.offset.saturating_add(i64::from(delta)),
            5 => e.transpose = (e.transpose + delta * 12).clamp(-36, 36),
            6 => e.excluded = !e.excluded,
            _ => e.free = !e.free,
        }
        self.draft = Some(e);
    }
    // Only fields touched on this card propagate to the other original
    // voices. Their independent overrides, release and identity survive.
    pub fn candidate(&self, k: usize) -> Result<Project, &'static str> {
        if k == 13
            && let Some(op) = &self.batch
        {
            return op.apply(&self.project, self.selected_ids());
        }
        let mut next = self.project.clone();
        match k {
            0x5a => {
                next.undo()?;
            }
            0x59 => {
                next.redo()?;
            }
            0x52 => {
                next.reset()?;
            }
            13 => {
                let e = self.draft.ok_or("Сначала откройте правку")?;
                let old = self.project.edit(self.id());
                let mut changes = vec![(self.id(), e)];
                if self.group {
                    for &id in self.links().iter().filter(|&&id| id != self.id()) {
                        let mut v = self.project.edit(id);
                        if e.strength != old.strength || e.grid != old.grid {
                            v.strength = e.strength;
                            v.grid = e.grid
                        }
                        if e.velocity != old.velocity {
                            v.velocity = e.velocity
                        }
                        if e.length != old.length {
                            v.length = e.length
                        }
                        if e.offset != old.offset {
                            v.offset = e.offset
                        }
                        if e.transpose != old.transpose {
                            v.transpose = e.transpose
                        }
                        if e.excluded != old.excluded {
                            v.excluded = e.excluded
                        }
                        if e.free != old.free {
                            v.free = e.free
                        }
                        changes.push((id, v));
                    }
                }
                next.set(&changes)?;
            }
            _ => {}
        }
        Ok(next)
    }
    pub fn metric(&self, k: usize) -> isize {
        if self.home {
            return match k {
                30 => isize::from(self.open),
                37 | 38 | 39 | 42 | 64 | 70 | 80 => 0,
                _ => -1,
            };
        }
        let e = self.edit();
        let n = self.original();
        match k {
            64..=77 | 84..=87 => self.track_metric(k),
            83 => self
                .selection
                .as_ref()
                .map_or(-1, |s| s.rows.range(..31).fold(0, |m, i| m | (1 << i))),
            78 => self.selection.as_ref().map_or(-1, |s| s.marks as isize),
            79 => self.selection.as_ref().map_or(-1, |s| s.slot as isize + 1),
            80 => self.project.bookmarks().len() as isize,
            81 => self
                .selection
                .as_ref()
                .map_or(-1, |s| self.project.bookmarks().count(s.slot) as isize),
            82 => self
                .selection
                .as_ref()
                .map_or(-1, |s| (s.confirm != 0) as isize),
            60 => self
                .selection
                .as_ref()
                .map_or(-1, |s| s.rows.len() as isize),
            61 => isize::from(self.batch.is_some()),
            62 => self.selection.as_ref().map_or(-1, |s| s.anchor as isize),
            63 => isize::from(self.error),
            30 => isize::from(self.open) + isize::from(self.draft.is_some()),
            31 => self.cursor as isize,
            32 => e.position(n.start_tick).map_or(-1, |v| v as isize),
            33 => e.velocity.unwrap_or(n.velocity) as isize,
            34 => e.length.unwrap_or(n.end_tick - n.start_tick) as isize,
            35 => isize::from(e.excluded),
            36 => self.links().len() as isize,
            37 => isize::from(self.saved),
            38 => isize::from(self.can_undo()),
            39 => isize::from(self.can_redo()),
            40 => e.transpose as isize,
            41 => e.offset as isize,
            42 => self.project.edits().len() as isize,
            46 => self.project.sheet().map_or(-1, |s| s.events.len() as isize),
            47 => n.pitch as isize,
            48 => self
                .project
                .sheet()
                .map_or(-1, |s| s.notes[self.cursor].character as isize),
            _ => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_home_has_no_notes_and_is_not_an_external_document() {
        let path = Path::new("untitled.mid");
        let mut home = Book::empty_home(path).unwrap();
        assert!(home.is_home());
        assert!(home.project.song().notes.is_empty());
        assert_eq!(home.project.song().duration_ticks, 0);
        assert!(!home.dirty());
        assert_eq!(home.metric(70), 0);
        assert_eq!(home.metric(31), -1);
        assert!(Book::read(path, home.project.bytes()).is_err());
        assert!(home.save().is_err());
        assert!(home.export().is_err());
        assert!(home.recovery_bytes().is_err());
        assert!(home.open_text().is_err());
        home.begin_composition(writing::Editor::blank()).unwrap();
        assert!(home.text.as_ref().unwrap().independent());
        assert!(home.open);
        home.close_text();
        assert!(home.is_home() && !home.open && !home.dirty());
    }

    fn opened() -> Book {
        Book::read(
            Path::new("fixture.mid"),
            include_bytes!("../../../fixtures/neon-etude.mid"),
        )
        .unwrap()
    }
    #[test]
    fn scrolling_does_not_edit_notes_or_move_cursor_and_navigation_follows_again() {
        let mut b = opened();
        let total = b.project.ids().len();
        assert!(total > 6);
        b.jump(SELECT + 1);
        let cursor = b.cursor;
        let id = b.id();
        let bytes = b.project.bytes().to_vec();
        let edits = b.project.edits().clone();
        let dirty = b.dirty();
        b.scroll_to(usize::MAX, 3);
        assert_eq!(b.first_row(3), total - 3);
        assert_eq!(b.first_row(6), total - 6);
        assert_eq!((b.cursor, b.id(), b.dirty()), (cursor, id, dirty));
        assert_eq!(b.project.bytes(), bytes);
        assert_eq!(b.project.edits(), &edits);
        b.jump(SELECT + cursor);
        assert_eq!(b.first_row(3), 0);
        b.scroll_to(total - 3, 3);
        b.cursor += 1;
        assert_eq!(b.first_row(3), b.cursor - 1);
        b.scroll_to(total - 3, 3);
        b.project = opened().project;
        assert_eq!(b.first_row(3), b.cursor - 1);
        b.scroll_to(total - 3, 3);
        b.begin();
        assert_eq!(b.first_row(3), b.cursor - 1);
        assert!(!b.dirty());
    }
    #[test]
    fn selection_viewport_preserves_group_recovery_and_history() {
        let mut b = opened();
        b.pick();
        b.select(selection::CHECK + 2).unwrap();
        let cursor = b.cursor;
        let rows = b.selection.as_ref().unwrap().rows.clone();
        let before = b.recovery_bytes().unwrap();
        for visible in [1, 3, 6, usize::MAX] {
            b.scroll_to(usize::MAX, visible);
            assert_eq!(
                b.selection_first_row(visible),
                b.project.ids().len().saturating_sub(visible)
            );
            assert_eq!(b.cursor, cursor);
            assert_eq!(b.selection.as_ref().unwrap().rows, rows);
            assert!(!b.dirty() && !b.can_undo() && !b.can_redo());
            assert_eq!(b.recovery_bytes().unwrap(), before);
        }
        b.select(selection::APPLY).unwrap();
        b.adjust(FIELD + 5);
        let pending = b.recovery_bytes().unwrap();
        b.scroll_to(usize::MAX, 3);
        assert_eq!(b.recovery_bytes().unwrap(), pending);
        b.discard_draft();
        b.follow_cursor();
        assert_eq!(b.selection_first_row(3), cursor / 3 * 3);
        assert_eq!(b.selection.as_ref().unwrap().rows, rows);
        assert!(!b.dirty());
    }
    #[test]
    fn cancelling_or_undoing_a_draft_has_no_pending_changes() {
        let mut b = opened();
        assert!(!b.dirty());
        b.begin();
        assert!(!b.dirty());
        b.adjust(0x44);
        assert!(b.dirty());
        b.draft = None;
        assert!(!b.dirty());
        b.begin();
        b.adjust(0x44);
        b.project = b.candidate(13).unwrap();
        b.draft = None;
        b.changed();
        assert!(b.dirty());
        b.project = b.candidate(0x5a).unwrap();
        b.changed();
        assert!(!b.dirty());
        assert!(b.project.can_redo());
    }
    #[test]
    fn shared_audition_cursor_accounts_for_a_pending_earlier_onset() {
        let mut b = opened();
        b.cursor = b.project.ids().len() - 1;
        let prior = b.audition_start().unwrap();
        b.begin();
        b.field = 4;
        b.adjust(0x25);
        let preview = b.audition_start().unwrap();
        assert!(preview < prior);
        b.project = b.candidate(13).unwrap();
        b.draft = None;
        assert_eq!(b.audition_start(), Ok(preview));
    }
}
