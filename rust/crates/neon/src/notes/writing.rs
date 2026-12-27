//! Text is an independent working copy. The source Book (including all
//! tracks, undo history and bookmarks) can be restored without reparsing
//! or rebuilding it from a lossy keyboard representation.
#[path = "writing/catalog_transfer.rs"]
mod catalog_transfer;
#[path = "writing/composition.rs"]
mod composition;
#[path = "writing/recovery.rs"]
mod recovery;
#[path = "writing/timing.rs"]
mod timing;
use super::{Book, pad::Pad};
// The shared pianino-profile importer has no catalog window.
#[allow(unused_imports)]
pub use catalog_transfer::{CatalogMode, CatalogTarget, CatalogTransfer};
pub use composition::Input;
use composition::Origin;
use pianino_midi::{
    Project,
    notation::{self, Issue},
    project_file::{
        self,
        writing::{self, Dialect, Draft},
    },
};
use std::path::Path;

pub use crate::text_commands::*;
#[allow(unused_imports)]
pub use timing::EditorRevision;

pub struct Editor {
    pub pad: Pad,
    pub find: bool,
    pub error: Option<Issue>,
    pub status: String,
    pub saved: bool,
    pub focused: usize,
    pub playing: bool,
    pub confirm: usize,
    pub dragging: bool,
    pub surrogate: Option<u16>,
    pub skip_enter: bool,
    pub composing: bool,
    origin: Origin,
    source_path: Option<std::path::PathBuf>,
    source_identity: Option<[u64; 3]>,
    pub suppress_scan: Option<isize>,
    pub restored_top: Option<usize>,
    baseline: String,
    baseline_dialect: Dialect,
    identity: u64,
}
impl Editor {
    fn new(snapshot: Draft, existing: bool) -> Self {
        let error = if existing {
            snapshot.compile().err()
        } else {
            None
        };
        let mut pad = Pad::with_dialect(snapshot.text.clone(), snapshot.dialect.clone());
        pad.select(snapshot.anchor, snapshot.caret);
        Self {
            pad,
            find: false,
            error,
            status: if existing {
                "Открыт сохранённый текст. «Назад» вернёт к партии без применения."
            } else {
                "Текстовая копия для фортепиано. Оригинал с дорожками останется в проекте."
            }
            .into(),
            saved: true,
            focused: 0,
            playing: false,
            confirm: 0,
            dragging: false,
            surrogate: None,
            skip_enter: false,
            composing: false,
            origin: Origin::Projection,
            source_path: None,
            source_identity: None,
            suppress_scan: None,
            restored_top: Some(snapshot.top),
            baseline: snapshot.text,
            baseline_dialect: snapshot.dialect,
            identity: timing::next_identity(),
        }
    }
    pub fn snapshot(&self, resume: bool) -> Draft {
        Draft {
            text: self.pad.text().to_owned(),
            anchor: self.pad.anchor(),
            caret: self.pad.caret(),
            // Before the first layout the pad has only one visible row.
            // A recovery snapshot must retain the pending real viewport.
            top: self.restored_top.unwrap_or_else(|| self.pad.top()),
            resume,
            dialect: self.pad.dialect().clone(),
        }
    }
    pub fn edited(&mut self) {
        self.restored_top = None;
        self.changed_snapshot();
        self.pad.reveal();
    }
    fn changed_snapshot(&mut self) {
        self.confirm = 0;
        self.error = None;
        self.status.clear();
        self.saved =
            self.baseline == self.pad.text() && &self.baseline_dialect == self.pad.dialect();
        self.focused = 0;
    }
    pub fn check(&mut self) -> Option<Project> {
        self.find = false;
        self.focused = 0;
        match self.compile() {
            Ok(p) => {
                self.error = None;
                Some(p)
            }
            Err(e) => {
                self.pad.select(e.start, e.end);
                self.pad.reveal();
                self.status.clear();
                self.error = Some(e);
                None
            }
        }
    }
    pub fn char_unit(&mut self, u: u16) -> Option<char> {
        let prev = self.surrogate.take();
        match u {
            0xd800..=0xdbff => {
                self.surrogate = Some(u);
                None
            }
            0xdc00..=0xdfff => char::decode_utf16([prev?, u]).next()?.ok(),
            _ => char::from_u32(u.into()),
        }
    }
    pub fn tab(&mut self, backwards: bool) {
        self.find = false;
        let mut n = self.focused;
        loop {
            n = if backwards {
                match n {
                    0 => APPLY,
                    BACK => 0,
                    SAVE if self.can_save_as() => SAVE_AS,
                    SAVE if self.is_legacy() => CATALOG,
                    SAVE_AS if self.is_legacy() => CATALOG,
                    CATALOG => TIMING,
                    SAVE_AS | TIMING => PLAY,
                    _ => n - 1,
                }
            } else {
                match n {
                    0 => BACK,
                    APPLY => 0,
                    PLAY if self.is_legacy() => TIMING,
                    TIMING => CATALOG,
                    PLAY | CATALOG if self.can_save_as() => SAVE_AS,
                    CATALOG => SAVE,
                    SAVE_AS => SAVE,
                    _ => n + 1,
                }
            };
            if !matches!(n, PREV | NEXT) || !self.pad.matches().is_empty() {
                break;
            }
        }
        self.focused = n;
    }
}

impl Book {
    pub fn read(path: &Path, bytes: &[u8]) -> Result<Self, String> {
        if let Some(doc) = project_file::pending::open(bytes)? {
            let mut book = Self::read(path, doc.base)?;
            book.restore_pending(doc.state)?;
            book.disk = Some(doc.revision);
            return Ok(book);
        }
        let Some(doc) = writing::open(bytes)? else {
            return Self::plain(path, bytes);
        };
        let mut book = Self::plain(path, doc.source)?;
        if let Some(active) = doc.active {
            let mut projected = Self::plain(path, active)?;
            projected.backup = Some(Box::new(book));
            book = projected;
        }
        book.disk = Some(doc.revision);
        if doc.draft.resume {
            book.text = Some(Editor::new(doc.draft.clone(), true));
            book.open = true;
        }
        book.script = Some(doc.draft);
        Ok(book)
    }
    pub fn open_text(&mut self) -> Result<(), String> {
        if self.home {
            return Err("Сначала откройте композицию или создайте новую.".into());
        }
        let saved = self.script.is_some();
        let draft = if let Some(d) = &self.script {
            d.clone()
        } else {
            Draft {
                text: notation::project_text(&self.project)?,
                anchor: 0,
                caret: 0,
                top: 0,
                resume: false,
                dialect: Dialect::StudioV1,
            }
        };
        self.text = Some(Editor::new(draft, saved));
        self.open = true;
        self.text_focus = false;
        self.error = false;
        self.export_note = None;
        self.message = None;
        Ok(())
    }
    pub fn close_text(&mut self) {
        if self.text.take().is_some_and(|e| e.independent()) {
            self.open = false;
            return;
        }
        if let Some(d) = &mut self.script {
            d.resume = false;
        }
    }
    pub fn apply_text(&mut self, p: &Project) -> Result<(), String> {
        let text = self.text.as_ref().ok_or("Откройте текст нот")?;
        if text.independent() {
            return Err("Создайте отдельный проект".into());
        }
        let draft = text.snapshot(false);
        let mut next = Self::plain(&self.path, p.bytes())?;
        next.name = self.name.clone();
        next.path = self.path.clone();
        next.source_path.clone_from(&self.source_path);
        next.source_identity = self.source_identity;
        next.disk = self.disk;
        next.script = Some(draft);
        next.switched = true;
        next.open = true;
        next.message =
            Some("Текст применён. Сохраните проект, чтобы продолжить после перезапуска.");
        self.text = None;
        self.script = None;
        let backup = self.backup.take();
        let old = std::mem::replace(self, next);
        self.backup = Some(backup.unwrap_or_else(|| Box::new(old)));
        Ok(())
    }
    pub fn return_source(&mut self) {
        if let Some(mut original) = self.backup.take() {
            original.disk = self.disk;
            original.path.clone_from(&self.path);
            original.saved = false;
            original.switched = true;
            original.open = true;
            original.script = self.script.take();
            original.message = Some("Исходная партия восстановлена. Текст доступен в редакторе.");
            original.error = false;
            original.export_note = None;
            *self = *original;
        }
    }
    pub fn original_book(&self) -> &Self {
        self.backup.as_deref().unwrap_or(self)
    }
    fn layers_bytes(&self) -> Result<Vec<u8>, &'static str> {
        project_file::encode_layers(self.root(), self.extras(), self.layers.active, &self.name)
    }
    fn draft_snapshot(&self) -> Option<Draft> {
        self.text
            .as_ref()
            .map(|e| e.snapshot(true))
            .or_else(|| self.script.clone())
    }
    fn active_bytes(&self) -> Result<Option<Vec<u8>>, &'static str> {
        self.backup
            .as_ref()
            .map(|_| self.layers_bytes())
            .transpose()
    }
    pub(super) fn extras(&self) -> [Option<&Project>; 2] {
        [1, 2].map(|i| {
            self.layer(i).filter(|p| {
                self.layers.active == i
                    || !p.edits().is_empty()
                    || !p.mix().is_empty()
                    || !p.bookmarks().is_empty()
            })
        })
    }
    /// Only switch to the new file after publication. The active project,
    /// source layers, undo and editor stay in memory throughout the operation.
    pub fn save_as(&mut self, path: &Path) -> Result<(), &'static str> {
        if self.home {
            return Err("Сохраните новый черновик отдельно.");
        }
        composition::check_path(path)?;
        self.save_to(path, None)?;
        self.path = path.to_owned();
        self.message = Some("Копия проекта сохранена. Дальнейшие правки сохранятся в ней.");
        Ok(())
    }
    pub(super) fn save_to(
        &mut self,
        path: &Path,
        expected: Option<[u8; 32]>,
    ) -> Result<(), &'static str> {
        let token = self.save_book(path, expected)?;
        self.disk = Some(token);
        self.switched = false;
        self.saved_edits = self.stamp();
        self.saved = true;
        Ok(())
    }
    fn save_book(
        &mut self,
        path: &Path,
        expected: Option<[u8; 32]>,
    ) -> Result<[u8; 32], &'static str> {
        if let Some(state) = self.pending_snapshot()? {
            return project_file::pending::save(
                path,
                &self.applied_recovery_bytes()?,
                &state,
                expected,
            );
        }
        if self.text.as_ref().is_some_and(Editor::independent) {
            return Err("Сохраните новый черновик отдельно");
        }
        let Some(draft) = self.draft_snapshot() else {
            return project_file::save_layers(
                path,
                self.root(),
                self.extras(),
                self.layers.active,
                &self.name,
                expected,
            );
        };
        let original = self.original_book().layers_bytes()?;
        let playing = self.active_bytes()?;
        let token = writing::save(path, &original, playing.as_deref(), &draft, expected)?;
        if let Some(e) = &mut self.text {
            e.saved = true;
            e.baseline = draft.text.clone();
            e.baseline_dialect = draft.dialect.clone();
            e.confirm = 0;
        }
        self.script = Some(draft);
        Ok(token)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tracks;
    use super::*;
    use std::fs;
    const SOURCE: &[u8] = include_bytes!("../../../../fixtures/t05-streams.autoplay");
    fn run(b: &mut Book, k: usize) {
        let v = b.prepare_update(k).unwrap().unwrap();
        b.publish(v);
        b.finish_draft();
    }
    fn reopen(b: &Book) -> Book {
        Book::read(&b.path, &fs::read(&b.path).unwrap()).unwrap()
    }

    #[test]
    fn save_as_recovers_both_layers_after_conflict_and_never_reuses_the_old_path() {
        let dir = std::env::temp_dir().join(format!("pianino-branch-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("Утро.autoplay");
        let old = source.with_extension("pianino");
        let copy = dir.join("Утро 🎹.pianino");
        let mut book = Book::read(&source, SOURCE).unwrap();
        book.open_rack().unwrap();
        book.rack_action(tracks::SOURCE + 2, 6).unwrap();
        book.rack_action(tracks::DOWN, 6).unwrap();
        book.rack_action(tracks::STORE, 6).unwrap();
        run(&mut book, tracks::APPLY);
        book.begin();
        book.adjust(0x56);
        run(&mut book, 13);
        let root = book.layers_bytes().unwrap();
        book.open_text().unwrap();
        let editor = book.text.as_mut().unwrap();
        assert!(editor.can_save_as());
        editor.focused = PLAY;
        editor.tab(false);
        assert_eq!(editor.focused, SAVE_AS);
        editor.pad.select_all();
        editor.pad.replace("t u i").unwrap();
        editor.edited();
        let song = editor.check().unwrap();
        book.apply_text(&song).unwrap();
        book.save().unwrap();
        let token = book.disk;
        book.open_text().unwrap();
        let e = book.text.as_mut().unwrap();
        e.pad.select_all();
        e.pad.replace("; Эскиз 🎹\r\n[tu").unwrap();
        e.edited();
        assert!(e.check().is_none());
        let snapshot = e.snapshot(true);
        fs::write(&old, b"external revision").unwrap();
        assert!(book.save().unwrap_err().contains("Сохраните копию"));
        assert!(book.save_as(&source).is_err());
        fs::write(&copy, b"occupied").unwrap();
        assert!(book.save_as(&copy).is_err());
        assert_eq!(fs::read(&copy).unwrap(), b"occupied");
        assert_eq!(book.path, old);
        assert_eq!(book.disk, token);
        assert!(book.dirty());
        assert_eq!(book.text.as_ref().unwrap().snapshot(true), snapshot);
        fs::remove_file(&copy).unwrap();
        let stage = copy.with_extension("pianino.writing");
        fs::write(&stage, b"recovery").unwrap();
        assert!(book.save_as(&copy).is_err());
        assert_eq!(fs::read(&stage).unwrap(), b"recovery");
        fs::remove_file(&stage).unwrap();
        book.save_as(&copy).unwrap();
        assert!(!book.dirty());
        assert_eq!(book.path, copy);
        let resumed = reopen(&book);
        assert_eq!(resumed.project.song(), song.song());
        assert_eq!(resumed.original_book().layers_bytes().unwrap(), root);
        assert_eq!(resumed.text.as_ref().unwrap().snapshot(true), snapshot);
        let e = book.text.as_mut().unwrap();
        assert!(e.pad.undo());
        e.edited();
        assert!(!e.saved);
        assert!(e.pad.redo());
        e.edited();
        assert!(e.saved);
        book.close_text();
        book.return_source();
        assert!(book.can_undo());
        assert_eq!(book.path, copy);
        book.save().unwrap();
        book.export().unwrap();
        assert_eq!(
            fs::read(copy.with_extension("original.autoplay")).unwrap(),
            SOURCE
        );
        assert_eq!(reopen(&book).layers_bytes().unwrap(), root);
        assert_eq!(fs::read(&old).unwrap(), b"external revision");
        assert!(!source.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn error_across_pages_resume_edit_and_return_to_the_exact_active_layer() {
        let dir = std::env::temp_dir().join(format!("pianino-pages-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut b = Book::read(&dir.join("text.autoplay"), SOURCE).unwrap();
        b.open_rack().unwrap();
        b.rack_action(tracks::SOURCE + 2, 6).unwrap();
        b.rack_action(tracks::DOWN, 6).unwrap();
        b.rack_action(tracks::STORE, 6).unwrap();
        run(&mut b, tracks::APPLY);
        b.begin();
        b.adjust(0x56);
        run(&mut b, 13);
        b.save().unwrap();
        let song = b.project.song().clone();
        let old = b.layers_bytes().unwrap();
        b.open_text().unwrap();
        let e = b.text.as_mut().unwrap();
        e.pad.layout(20, 4);
        let prefix = "; Секция 🎹\r\n".repeat(25);
        e.pad.select_all();
        e.pad.replace(&(prefix.clone() + "[tu\n")).unwrap();
        e.edited();
        assert!(e.check().is_none());
        assert_eq!(e.error.as_ref().unwrap().start, prefix.len());
        assert_eq!(e.pad.selected(), "[");
        let top = e.pad.top();
        assert!(top >= 20);
        assert!(b.dirty());
        b.save().unwrap();
        assert!(!b.dirty());
        let mut b = reopen(&b);
        assert_eq!(b.project.song(), &song);
        let e = b.text.as_mut().unwrap();
        assert_eq!(e.restored_top, Some(top));
        assert_eq!(e.pad.selected(), "[");
        assert!(e.check().is_none());
        let n = e.pad.text().len() - 1;
        e.pad.select(n, n);
        e.pad.replace("]").unwrap();
        e.edited();
        assert_eq!(e.check().unwrap().song().notes.len(), 2);
        assert!(e.pad.undo());
        assert!(e.check().is_none());
        assert!(e.pad.redo());
        let projected = e.check().unwrap();
        b.apply_text(&projected).unwrap();
        assert!(b.dirty());
        assert!(b.text.is_none());
        b.save().unwrap();
        let mut b = reopen(&b);
        assert_eq!(b.project.song(), projected.song());
        assert!(b.backup.is_some());
        assert!(b.text.is_none());
        b.open_text().unwrap();
        let e = b.text.as_mut().unwrap();
        e.pad.select_all();
        e.pad.replace("[").unwrap();
        e.edited();
        assert!(e.check().is_none());
        b.save().unwrap();
        let mut b = reopen(&b);
        assert_eq!(b.project.song(), projected.song());
        assert_eq!(b.text.as_ref().unwrap().pad.text(), "[");
        b.close_text();
        b.export().unwrap();
        assert_eq!(
            fs::read(dir.join("text.original.autoplay")).unwrap(),
            SOURCE
        );
        b.return_source();
        assert_eq!(b.layers.active, 2);
        assert_eq!(b.project.song(), &song);
        assert_eq!(b.layers_bytes().unwrap(), old);
        assert!(b.dirty());
        b.save().unwrap();
        let mut returned = reopen(&b);
        assert_eq!(returned.layers_bytes().unwrap(), old);
        assert!(returned.text.is_none());
        returned.open_text().unwrap();
        assert_eq!(returned.text.unwrap().pad.text(), "[");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unicode_char_messages_keep_one_scalar_and_do_not_pair_across_a_regular_key() {
        let mut b = Book::read(Path::new("abc.autoplay"), SOURCE).unwrap();
        b.open_text().unwrap();
        let e = b.text.as_mut().unwrap();
        assert_eq!(e.char_unit(0xd83c), None);
        assert_eq!(e.char_unit(0xdfb9), Some('🎹'));
        assert_eq!(e.char_unit(0xd83c), None);
        assert_eq!(e.char_unit(0x416), Some('Ж'));
        assert_eq!(e.char_unit(0xdfb9), None);
        assert!(!b.dirty());
    }
    #[test]
    fn typed_long_note_survives_a_project_restart_and_majestic_repreparation() {
        use crate::keys::Mapping;
        use pianino_assist::majestic::{Clock, Profile, Tempo, prepare, prepare_with_tails};
        let raw = include_bytes!("../../../../fixtures/t08-tail.autoplay");
        let dir = std::env::temp_dir().join(format!("pianino-text-tail-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut book = Book::read(&dir.join("long.autoplay"), raw).unwrap();
        book.open_text().unwrap();
        let editor = book.text.as_mut().unwrap();
        let generated = editor.check().unwrap();
        editor.pad.select_all();
        editor
            .pad
            .replace(
                "; Две ноты. Держать клавишу в игре не нужно.\r\nt<1000,7000,81> u<6000,250,72>",
            )
            .unwrap();
        editor.edited();
        let typed = editor.check().unwrap();
        assert_eq!(generated.bytes(), typed.bytes());
        book.apply_text(&typed).unwrap();
        book.save().unwrap();
        let mut book = reopen(&book);
        assert!(book.backup.is_some());
        let original = book.original_book().root();
        assert_eq!(original.bytes(), raw);
        let active = &book.project;
        assert_eq!(active.bytes(), typed.bytes());
        for mapping in [Mapping::Studio, Mapping::Virtual] {
            let layout = mapping.preparation();
            let classic = prepare(active, &layout, Tempo::Keep).unwrap();
            assert_eq!(classic.report.clock, Clock::Onsets);
            assert_eq!(classic.generated, [false, false]);
            for extra in [false, true] {
                let arrange = |p: &Project| {
                    prepare_with_tails(p, &layout, Tempo::Keep, Profile::Preparation, Some(extra))
                        .unwrap()
                };
                let expected = arrange(original);
                let got = arrange(active);
                assert_eq!(expected.generated, got.generated);
                assert_eq!(expected.midi().unwrap(), got.midi().unwrap());
                assert_eq!(got.report.added, if extra { 2 } else { 0 });
                let mut copy = Project::new(got.midi().unwrap()).unwrap();
                for _ in 0..5 {
                    let again = prepare(&copy, &layout, Tempo::Keep).unwrap();
                    assert_eq!(again.report.restored, got.report.added);
                    assert_eq!(again.midi().unwrap(), got.midi().unwrap());
                    copy = Project::new(again.midi().unwrap()).unwrap();
                }
            }
        }
        book.return_source();
        book.save().unwrap();
        assert_eq!(reopen(&book).root().bytes(), raw);
        fs::remove_dir_all(dir).unwrap();
    }
}
