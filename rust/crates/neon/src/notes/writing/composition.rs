//! A composition has no source until the first successful Apply. Keep
//! it entirely outside the active score, including the on-disk revision.
use super::{Book, Dialect, Draft, Editor, Path, Project, writing};
use std::path::PathBuf;

pub(super) enum Origin {
    Projection,
    New,
    Imported(PathBuf),
    Draft(PathBuf, [u8; 32]),
}

pub enum Input {
    Score(Box<Book>),
    Draft(Box<Editor>),
}
impl Input {
    pub fn read(path: &Path, bytes: &[u8]) -> Result<Self, String> {
        if let Some((draft, token)) = writing::open_loose(bytes)? {
            check_path(path)?;
            let mut editor = Editor::new(draft, true);
            editor.origin = Origin::Draft(path.to_owned(), token);
            editor.source_path = Some(path.to_owned());
            editor.status =
                "Открыт отдельный черновик. «Создать» сохранит партию в этом проекте.".into();
            return Ok(Self::Draft(Box::new(editor)));
        }
        // A plain .txt is an independent draft, even when its syntax
        // is incomplete. Reserved containers keep their original reader.
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
            && let Some(text) = pianino_midi::notation::plain_text(bytes)?
        {
            let mut editor = Editor::new(
                Draft {
                    text,
                    anchor: 0,
                    caret: 0,
                    top: 0,
                    resume: true,
                    dialect: Dialect::StudioV1,
                },
                true,
            );
            editor.origin = Origin::Imported(path.to_owned());
            editor.source_path = Some(path.to_owned());
            editor.status =
                "Открыта текстовая запись. «Создать» сохранит отдельный проект .pianino.".into();
            return Ok(Self::Draft(Box::new(editor)));
        }
        Book::read(path, bytes).map(Box::new).map(Self::Score)
    }
    pub(crate) fn retain_source_identity(&mut self, identity: [u64; 3]) {
        match self {
            Self::Score(book) => {
                let mut current = book.as_mut();
                loop {
                    current.source_identity = Some(identity);
                    let Some(backup) = current.backup.as_deref_mut() else {
                        break;
                    };
                    current = backup;
                }
            }
            Self::Draft(editor) => editor.source_identity = Some(identity),
        }
    }
}

pub(super) fn check_path(path: &Path) -> Result<(), &'static str> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pianino"))
    {
        return Err("Выберите файл с расширением .pianino");
    }
    Ok(())
}
impl Editor {
    pub(crate) fn export_protected_files(&self) -> Vec<(PathBuf, Option<[u64; 3]>)> {
        let mut files = Vec::new();
        if let Some(path) = &self.source_path {
            files.push((path.clone(), self.source_identity));
        }
        if let Some(path) = self.destination() {
            files.push((path.to_owned(), None));
        }
        files
    }
    pub fn blank() -> Self {
        let mut editor = Self::new(
            Draft {
                text: String::new(),
                anchor: 0,
                caret: 0,
                top: 0,
                resume: true,
                dialect: Dialect::StudioV1,
            },
            false,
        );
        editor.origin = Origin::New;
        editor.status =
            "Введите ноты или нажмите «Вставить». При сохранении выберите новый файл .pianino."
                .into();
        editor
    }
    pub fn independent(&self) -> bool {
        !matches!(self.origin, Origin::Projection)
    }
    pub fn can_save_as(&self) -> bool {
        !self.independent() || self.destination().is_some()
    }
    pub fn filename(&self) -> Option<&str> {
        let path = match &self.origin {
            Origin::Imported(p) | Origin::Draft(p, _) => p,
            _ => return None,
        };
        path.file_name()?.to_str()
    }
    pub fn destination(&self) -> Option<&Path> {
        if let Origin::Draft(path, _) = &self.origin {
            Some(path)
        } else {
            None
        }
    }
    fn revision(&self, path: &Path) -> Result<Option<[u8; 32]>, &'static str> {
        check_path(path)?;
        match &self.origin {
            Origin::New | Origin::Imported(_) => Ok(None),
            Origin::Draft(previous, token) if previous == path => Ok(Some(*token)),
            _ => Err("Откройте отдельный черновик или создайте новую композицию"),
        }
    }
    pub fn save_draft(&mut self, path: &Path) -> Result<(), &'static str> {
        let expected = if self.destination().is_some_and(|p| p != path) {
            // Save As always requires a new file, with no old revision.
            check_path(path)?;
            None
        } else {
            self.revision(path)?
        };
        let token = writing::save_loose(path, &self.snapshot(true), expected)?;
        self.origin = Origin::Draft(path.to_owned(), token);
        self.baseline = self.pad.text().to_owned();
        self.baseline_dialect = self.pad.dialect().clone();
        self.saved = true;
        self.confirm = 0;
        self.status =
            "Черновик сохранён отдельно. «Создать» запишет партию в этот же проект.".into();
        Ok(())
    }
    /// Caller preflights playback first. The last fallible operation
    /// publishes the file. No changes to the previous book on any failure.
    pub fn create_score(&self, path: &Path, project: &Project) -> Result<Book, String> {
        let disk = self.revision(path)?;
        let mut score = Book::plain(&path.with_extension("mid"), project.bytes())?;
        score.path = path.to_owned();
        // This project was rendered from text, not read from a sibling .mid.
        score.source_path.clone_from(&self.source_path);
        score.source_identity = self.source_identity;
        score.disk = disk;
        score.script = Some(self.snapshot(false));
        score.open = true;
        score.save()?;
        score.message = Some("Композиция сохранена. «Как текст…» откроет вашу запись.");
        Ok(score)
    }
}

impl Book {
    pub fn begin_composition(&mut self, editor: Editor) -> Result<(), &'static str> {
        if self.open || self.dirty() || self.text.is_some() || !editor.independent() {
            return Err("Сначала сохраните правки текущей партии или отмените их");
        }
        self.text = Some(editor);
        self.open = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    const ORIGINAL: &[u8] = include_bytes!("../../../../../fixtures/neon-etude.mid");
    fn home() -> Book {
        Book::read(Path::new("etude.mid"), ORIGINAL).unwrap()
    }
    fn work(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("composition-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    #[test]
    fn cancellation_preserves_the_original_script_position_and_history() {
        let mut book = home();
        book.cursor = 7;
        book.begin();
        book.adjust(0x56);
        let next = book.prepare_update(13).unwrap().unwrap();
        book.publish(next);
        book.finish_draft();
        assert!(book.dirty());
        assert!(book.begin_composition(Editor::blank()).is_err());
        let next = book.prepare_update(0x5a).unwrap().unwrap();
        book.publish(next);
        assert!(book.can_redo());
        let script = Draft {
            text: "; Не терять 🎹\r\n[qt]".into(),
            caret: 2,
            anchor: 0,
            top: 0,
            resume: false,
            dialect: Dialect::StudioV1,
        };
        book.script = Some(script.clone());
        let selection = book.cursor;
        book.begin_composition(Editor::blank()).unwrap();
        let e = book.text.as_mut().unwrap();
        e.pad.replace("t [u").unwrap();
        e.edited();
        assert!(e.check().is_none());
        assert!(book.dirty());
        assert!(book.save().is_err());
        book.close_text();
        assert!(!book.dirty() && !book.open && book.can_redo());
        assert_eq!(book.script, Some(script));
        assert_eq!(book.cursor, selection);
        assert_eq!(book.project.bytes(), ORIGINAL);
    }
    #[test]
    fn incomplete_score_survives_restart_conflict_and_promotion() {
        let dir = work("loose");
        let path = dir.join("Новая 🎹.pianino");
        let mut e = Editor::blank();
        assert!(e.check().is_none());
        e.pad.replace("; Куплет 🎹\r\n[t").unwrap();
        e.edited();
        assert!(e.check().is_none());
        assert!(e.save_draft(&dir.join("invalid.mid")).is_err());
        assert!(!e.saved && e.destination().is_none());
        e.save_draft(&path).unwrap();
        let raw = fs::read(&path).unwrap();
        assert!(raw.len() < ORIGINAL.len());
        let Input::Draft(mut resumed) = Input::read(&path, &raw).unwrap() else {
            panic!("expected draft")
        };
        assert_eq!(e.snapshot(true), resumed.snapshot(true));
        assert_eq!(resumed.pad.selected(), "[");
        let n = resumed.pad.text().len();
        resumed.pad.select(n, n);
        resumed.pad.replace("u] - t").unwrap();
        resumed.edited();
        let project = resumed.check().unwrap();
        let expected = resumed.snapshot(false);
        fs::write(&path, b"another version").unwrap();
        assert!(resumed.create_score(&path, &project).is_err());
        assert!(resumed.save_draft(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"another version");
        assert_eq!(expected, resumed.snapshot(false));
        assert!(!resumed.saved && resumed.pad.can_undo());
        fs::write(&path, raw).unwrap();
        let mut saved = resumed.create_score(&path, &project).unwrap();
        assert!(saved.saved && saved.open && !saved.dirty());
        assert!(saved.backup.is_none());
        assert_eq!(saved.project.song().notes.len(), 3);
        assert!(e.save_draft(&path).is_err());
        let bytes = fs::read(&path).unwrap();
        let Input::Score(mut again) = Input::read(&path, &bytes).unwrap() else {
            panic!("expected score")
        };
        assert_eq!(again.project.bytes(), project.bytes());
        assert_eq!(again.script, Some(expected));
        again.open_text().unwrap();
        assert!(!again.text.as_ref().unwrap().independent());
        saved.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn direct_creation_and_initial_save_are_byte_identical() {
        let dir = work("direct");
        let path = dir.join("Пример.pianino");
        let mut e = Editor::blank();
        e.pad.replace("t<1000,7000,81> u<6000,250,72>").unwrap();
        e.edited();
        let project = e.check().unwrap();
        e.create_score(&path, &project).unwrap();
        let direct = fs::read(&path).unwrap();
        assert!(e.create_score(&path, &project).is_err());
        assert!(e.save_draft(&path).is_err());
        assert!(!e.saved && e.destination().is_none());
        fs::remove_file(&path).unwrap();
        e.save_draft(&path).unwrap();
        e.create_score(&path, &project).unwrap();
        assert_eq!(fs::read(&path).unwrap(), direct);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn plain_reader_only_takes_text_and_keeps_a_failed_save_as_in_place() {
        use super::super::{PLAY, SAVE, SAVE_AS};
        let dir = work("plain");
        let input = dir.join("Своя.TXT");
        let first = dir.join("Своя.pianino");
        let second = dir.join("Копия.pianino");
        let original = "; Пауза 🎹\r\n[tu";
        fs::write(&input, original.as_bytes()).unwrap();
        assert!(matches!(Input::read(&input, ORIGINAL), Ok(Input::Score(_))));
        assert!(matches!(
            Input::read(
                &input,
                include_bytes!("../../../../../fixtures/t08-tail.autoplay")
            ),
            Ok(Input::Score(_))
        ));
        assert!(Input::read(&input, b"Version: 9.9\nunrecognized").is_err());
        assert!(Input::read(Path::new("other.mid"), original.as_bytes()).is_err());
        let Input::Draft(mut e) = Input::read(&input, original.as_bytes()).unwrap() else {
            panic!("plain editor")
        };
        assert!(e.error.is_some() && e.saved);
        assert_eq!(e.filename(), Some("Своя.TXT"));
        assert!(e.save_draft(&input).is_err());
        e.focused = PLAY;
        e.tab(false);
        assert_eq!(e.focused, SAVE);
        e.save_draft(&first).unwrap();
        e.tab(true);
        assert_eq!(e.focused, SAVE_AS);
        e.tab(true);
        assert_eq!(e.focused, PLAY);
        e.tab(false);
        assert_eq!(e.focused, SAVE_AS);
        e.tab(false);
        assert_eq!(e.focused, SAVE);
        let length = original.len();
        e.pad.select(length, length);
        e.pad.replace("]").unwrap();
        e.edited();
        fs::write(&first, b"another process").unwrap();
        fs::write(&second, b"occupied").unwrap();
        assert!(e.save_draft(&first).is_err());
        assert!(e.save_draft(&second).is_err());
        assert_eq!(fs::read(&second).unwrap(), b"occupied");
        assert_eq!(e.destination(), Some(first.as_path()));
        assert!(!e.saved);
        fs::remove_file(&second).unwrap();
        e.save_draft(&second).unwrap();
        assert_eq!(e.destination(), Some(second.as_path()));
        assert!(e.pad.undo());
        e.edited();
        assert!(!e.saved);
        assert_eq!(e.pad.text(), original);
        assert!(e.pad.redo());
        e.edited();
        assert!(e.saved);
        let score = e.check().unwrap();
        e.create_score(&second, &score).unwrap();
        assert_eq!(fs::read(&first).unwrap(), b"another process");
        assert_eq!(fs::read(&input).unwrap(), original.as_bytes());
        assert!(matches!(
            Input::read(&second, &fs::read(&second).unwrap()),
            Ok(Input::Score(_))
        ));
        fs::remove_dir_all(dir).unwrap()
    }
}
