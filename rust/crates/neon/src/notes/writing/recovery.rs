//! Recovery reuses the ordinary .pianino formats. Taking a snapshot does
//! not change a save point, the undo stack, or any path in the live book.
use super::{Book, Path, composition, project_file, writing};
use composition::Input;

impl Book {
    pub fn recovery_bytes(&self) -> Result<Vec<u8>, &'static str> {
        let pending = self.pending_snapshot()?;
        let base = self.applied_recovery_bytes()?;
        if let Some(state) = pending {
            project_file::pending::encode(&base, &state)
        } else {
            Ok(base)
        }
    }

    pub(in crate::notes) fn applied_recovery_bytes(&self) -> Result<Vec<u8>, &'static str> {
        let Some(draft) = self.draft_snapshot() else {
            if self.is_home() {
                return Err("Нет открытой композиции.");
            }
            return self.layers_bytes();
        };
        if self.text.as_ref().is_some_and(|e| e.independent()) {
            // The previous score is only the cancellation target, never
            // part of the independent composition.
            return writing::encode_loose(&draft);
        }
        let source = self.original_book().layers_bytes()?;
        let active = self.active_bytes()?;
        writing::encode(&source, active.as_deref(), &draft)
    }

    /// Prepare the candidate using the *new* project path. Only install
    /// it after audio preflight and publish_recovery(path, bytes) succeed.
    pub fn recover_copy(path: &Path, bytes: &[u8]) -> Result<Input, String> {
        composition::check_path(path)?;
        if !project_file::is_project(bytes) {
            return Err("В копии для восстановления нет проекта Pianino".into());
        }
        Input::read(path, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{selection, tracks, writing::Editor};
    use std::{fs, path::PathBuf};

    const SOURCE: &[u8] = include_bytes!("../../../../../fixtures/t05-streams.autoplay");
    const MIDI: &[u8] = include_bytes!("../../../../../fixtures/neon-etude.mid");

    fn folder(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("pianino-recovery-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        path
    }
    fn apply(book: &mut Book, command: usize) {
        let update = book.prepare_update(command).unwrap().unwrap();
        book.publish(update);
        book.finish_draft();
    }
    fn velocity(book: &mut Book) {
        book.begin();
        book.adjust(0x56);
        apply(book, 13);
    }

    #[test]
    fn raw_draft_active_edits_and_source_layers_survive_recovery_to_a_new_file() {
        let dir = folder("layers");
        let old = dir.join("Исходная.pianino");
        let copy = dir.join("Версия 🎹.pianino");
        let mut book = Book::read(&old.with_extension("autoplay"), SOURCE).unwrap();
        book.open_rack().unwrap();
        book.rack_action(tracks::SOURCE + 2, 6).unwrap();
        book.rack_action(tracks::DOWN, 6).unwrap();
        book.rack_action(tracks::STORE, 6).unwrap();
        apply(&mut book, tracks::APPLY);
        velocity(&mut book);
        book.save().unwrap();
        let original = fs::read(&old).unwrap();
        let old_disk = book.disk;
        assert_eq!(book.recovery_bytes().unwrap(), original);
        book.open_text().unwrap();
        let e = book.text.as_mut().unwrap();
        e.pad.select_all();
        e.pad.replace("[tu] i o").unwrap();
        e.edited();
        let part = e.check().unwrap();
        book.apply_text(&part).unwrap();
        velocity(&mut book);
        book.pick();
        book.select(selection::MARKS).unwrap();
        book.select(selection::STORE).unwrap();
        book.finish_draft();
        let edited = book.layers_bytes().unwrap();
        let closed = book.recovery_bytes().unwrap();
        let Input::Score(scored) = Book::recover_copy(&copy, &closed).unwrap() else {
            panic!()
        };
        assert!(scored.text.is_none());
        assert_eq!(scored.layers_bytes().unwrap(), edited);
        assert_eq!(scored.original_book().layers_bytes().unwrap(), original);
        drop(scored);

        book.open_text().unwrap();
        let e = book.text.as_mut().unwrap();
        e.pad.layout(14, 3);
        e.pad.select_all();
        let text = "; Тема 🎹\r\n".repeat(30) + "[tu";
        e.pad.replace(&text).unwrap();
        e.edited();
        assert!(e.check().is_none());
        e.pad.select(text.len(), text.len() - 3);
        let draft = e.snapshot(true);
        assert!(draft.top > 0 && draft.anchor > draft.caret);
        let bytes = book.recovery_bytes().unwrap();
        let Input::Score(mut restored) = Book::recover_copy(&copy, &bytes).unwrap() else {
            panic!()
        };
        assert!(!copy.exists());
        assert_eq!(restored.path, copy);
        assert_eq!(restored.original_book().path, copy);
        assert_eq!(restored.recovery_bytes().unwrap(), bytes);
        assert_eq!(restored.layers_bytes().unwrap(), edited);
        assert_eq!(restored.original_book().layers_bytes().unwrap(), original);
        let resumed = restored.text.as_ref().unwrap();
        assert!(resumed.error.is_some());
        assert_eq!(resumed.snapshot(true), draft);
        assert_eq!(restored.disk, bytes.last_chunk().copied());
        assert!(!restored.dirty());

        writing::publish_recovery(&copy, &bytes).unwrap();
        restored.save().unwrap();
        assert_eq!(fs::read(&copy).unwrap(), bytes);
        restored.close_text();
        restored.return_source();
        restored.save().unwrap();
        let again = Book::read(&copy, &fs::read(&copy).unwrap()).unwrap();
        assert_eq!(again.layers.active, 2);
        assert_eq!(again.layers_bytes().unwrap(), original);
        assert_eq!(again.script.unwrap().text, text);
        assert_eq!(fs::read(&old).unwrap(), original);

        // None of the steps above acknowledged the pending changes in the old book.
        assert_eq!(book.disk, old_disk);
        assert_eq!(book.path, old);
        assert!(book.dirty() && book.can_undo());
        let e = book.text.as_mut().unwrap();
        assert_eq!(e.snapshot(true), draft);
        assert!(e.pad.undo());
        assert_eq!(e.pad.text(), "[tu] i o");
        assert!(e.pad.redo());
        assert_eq!(e.pad.text(), text);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn independent_draft_ignores_previous_music_and_promotes_only_the_new_copy() {
        let dir = folder("independent");
        let old = dir.join("Черновик.pianino");
        let copy = dir.join("Продолжение.PIANINO");
        let mut book = Book::read(&dir.join("music.mid"), MIDI).unwrap();
        book.begin_composition(Editor::blank()).unwrap();
        let empty = book.recovery_bytes().unwrap();
        assert_eq!(writing::open_loose(&empty).unwrap().unwrap().0.text, "");
        let e = book.text.as_mut().unwrap();
        e.save_draft(&old).unwrap();
        e.pad.replace("; Черновик 🎹\r\n[q").unwrap();
        e.edited();
        let raw = e.snapshot(true);
        let bytes = book.recovery_bytes().unwrap();
        assert_eq!(writing::open_loose(&bytes).unwrap().unwrap().0, raw);
        let Input::Draft(mut e) = Book::recover_copy(&copy, &bytes).unwrap() else {
            panic!()
        };
        assert_eq!(e.destination(), Some(copy.as_path()));
        assert_eq!(e.snapshot(true), raw);
        assert!(!copy.exists());
        writing::publish_recovery(&copy, &bytes).unwrap();
        e.pad.replace("e]").unwrap();
        e.edited();
        e.save_draft(&copy).unwrap();
        let project = e.check().unwrap();
        let created = e.create_score(&copy, &project).unwrap();
        assert_eq!(created.project.song().notes.len(), 2);
        assert_eq!(created.path, copy);
        assert_eq!(fs::read(&old).unwrap(), empty);
        assert!(book.dirty());
        assert_eq!(
            book.text.as_ref().unwrap().destination(),
            Some(old.as_path())
        );
        assert_eq!(book.project.bytes(), MIDI);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn plain_midi_and_history_stay_intact_while_modal_edits_are_separate() {
        let mut b = Book::read(Path::new("etude.mid"), MIDI).unwrap();
        let clean = b.recovery_bytes().unwrap();
        b.begin();
        b.adjust(0x56);
        assert!(
            project_file::pending::open(&b.recovery_bytes().unwrap())
                .unwrap()
                .is_some()
        );
        apply(&mut b, 13);
        let edited = b.recovery_bytes().unwrap();
        assert_ne!(edited, clean);
        assert!(b.can_undo() && b.dirty());
        apply(&mut b, 0x5a);
        assert_eq!(b.recovery_bytes().unwrap(), clean);
        assert!(b.can_redo() && !b.dirty());
        apply(&mut b, 0x59);
        assert_eq!(b.recovery_bytes().unwrap(), edited);
        let Input::Score(restored) = Book::recover_copy(Path::new("new.pianino"), &edited).unwrap()
        else {
            panic!()
        };
        assert_eq!(restored.project.edits(), b.project.edits());
        assert_eq!(restored.project.bytes(), MIDI);

        b.pick();
        b.select(selection::ALL).unwrap();
        b.select(selection::APPLY).unwrap();
        b.adjust(0x56);
        assert!(
            project_file::pending::open(&b.recovery_bytes().unwrap())
                .unwrap()
                .is_some()
        );
        b.finish_draft();
        b.open_rack().unwrap();
        b.rack_action(tracks::DOWN, 6).unwrap();
        assert!(
            project_file::pending::open(&b.recovery_bytes().unwrap())
                .unwrap()
                .is_some()
        );
        b.rack = None;
        assert_eq!(b.recovery_bytes().unwrap(), edited);
    }

    #[test]
    fn never_publish_raw_inputs_corruption_or_replace_an_existing_file() {
        let dir = folder("invalid");
        let path = dir.join("Recovered.pianino");
        let book = Book::read(Path::new("etude.mid"), MIDI).unwrap();
        let bytes = book.recovery_bytes().unwrap();
        let mut broken = bytes.clone();
        broken[28] ^= 1;
        let last = broken.len() - 32;
        let digest = project_file::sha256(&broken[..last]);
        broken[last..].copy_from_slice(&digest);
        for bad in [
            MIDI,
            SOURCE,
            b"[tu] i",
            b"PNPROJ77",
            &bytes[..last],
            &broken,
        ] {
            assert!(Book::recover_copy(&path, bad).is_err());
            assert!(writing::publish_recovery(&path, bad).is_err());
        }
        let wrong = path.with_extension("txt");
        assert!(Book::recover_copy(&wrong, &bytes).is_err());
        assert!(writing::publish_recovery(&wrong, &bytes).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let stage = path.with_extension("pianino.writing");
        fs::write(&stage, b"pending").unwrap();
        assert!(writing::publish_recovery(&path, &bytes).is_err());
        assert!(!path.exists());
        assert_eq!(fs::read(&stage).unwrap(), b"pending");
        fs::remove_file(&stage).unwrap();
        // A concurrent write between preflight and publication must win.
        assert!(Book::recover_copy(&path, &bytes).is_ok());
        fs::write(&path, b"other process").unwrap();
        assert!(writing::publish_recovery(&path, &bytes).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"other process");
        assert!(!stage.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
