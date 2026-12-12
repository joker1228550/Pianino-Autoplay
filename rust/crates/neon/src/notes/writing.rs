//! Text is an independent working copy. The source Book (including all
//! tracks, undo history and bookmarks) can be restored without reparsing
//! or rebuilding it from a lossy keyboard representation.
mod composition;
use super::{Book, pad::Pad};
#[cfg(windows)]
pub use composition::Input;
use composition::Origin;
use pianino_midi::{
    Project,
    notation::{self, Issue},
    project_file::{
        self,
        writing::{self, Draft},
    },
};
use std::path::Path;

pub const OPEN: usize = 0x1400;
pub const BACK: usize = OPEN + 1;
pub const UNDO: usize = OPEN + 2;
pub const REDO: usize = OPEN + 3;
pub const CUT: usize = OPEN + 4;
pub const COPY: usize = OPEN + 5;
pub const PASTE: usize = OPEN + 6;
pub const FIND: usize = OPEN + 7;
pub const PREV: usize = OPEN + 8;
pub const NEXT: usize = OPEN + 9;
pub const PLAY: usize = OPEN + 10;
pub const SAVE: usize = OPEN + 11;
pub const APPLY: usize = OPEN + 12;
pub const BODY: usize = OPEN + 13;
pub const SELECT_ALL: usize = OPEN + 14;
pub const SAVE_AS: usize = OPEN + 15;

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
    pub suppress_scan: Option<isize>,
    pub restored_top: Option<usize>,
    baseline: String,
}
impl Editor {
    fn new(snapshot: Draft, existing: bool) -> Self {
        let mut pad = Pad::new(snapshot.text.clone());
        pad.select(snapshot.anchor, snapshot.caret);
        let error = if existing {
            notation::compile(pad.text()).err()
        } else {
            None
        };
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
            suppress_scan: None,
            restored_top: Some(snapshot.top),
            baseline: snapshot.text,
        }
    }
    pub fn snapshot(&self, resume: bool) -> Draft {
        Draft {
            text: self.pad.text().to_owned(),
            anchor: self.pad.anchor(),
            caret: self.pad.caret(),
            top: self.pad.top(),
            resume,
        }
    }
    pub fn edited(&mut self) {
        self.confirm = 0;
        self.error = None;
        self.status.clear();
        self.saved = self.baseline == self.pad.text();
        self.focused = 0;
        self.pad.reveal();
    }
    pub fn check(&mut self) -> Option<Project> {
        self.find = false;
        self.focused = 0;
        match notation::compile(self.pad.text()) {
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
                    SAVE if self.destination().is_some() => SAVE_AS,
                    SAVE_AS => PLAY,
                    _ => n - 1,
                }
            } else {
                match n {
                    0 => BACK,
                    APPLY => 0,
                    PLAY if self.destination().is_some() => SAVE_AS,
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
    pub(super) fn save_book(&mut self) -> Result<[u8; 32], &'static str> {
        if self.text.as_ref().is_some_and(Editor::independent) {
            return Err("Сохраните новый черновик отдельно");
        }
        let draft = self
            .text
            .as_ref()
            .map(|e| e.snapshot(true))
            .or_else(|| self.script.clone());
        let Some(draft) = draft else {
            return project_file::save_layers(
                &self.path,
                self.root(),
                self.extras(),
                self.layers.active,
                &self.name,
                self.disk,
            );
        };
        let original = self.original_book().layers_bytes()?;
        let playing = self
            .backup
            .as_ref()
            .map(|_| self.layers_bytes())
            .transpose()?;
        let token = writing::save(&self.path, &original, playing.as_deref(), &draft, self.disk)?;
        if let Some(e) = &mut self.text {
            e.saved = true;
            e.baseline = draft.text.clone();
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
