//! A Learning visit hides this source view without editing or reopening its
//! document. Retained projects keep source identity alive until the return.
use super::{Book, Selection};
use pianino_midi::Project;

pub struct LearningSelection {
    root: Project,
    document: Project,
    active: usize,
    cursor: usize,
    viewport: Option<(usize, usize, usize)>,
    selection: Selection,
    pick_focus: bool,
    track_focus: bool,
    text_focus: bool,
}

impl LearningSelection {
    pub fn matches(&self, book: &Book) -> bool {
        self.root.bytes().as_ptr() == book.root().bytes().as_ptr()
            && self.document.bytes().as_ptr() == book.project.bytes().as_ptr()
            && self.document.revision() == book.project.revision()
            && self.active == book.layers.active
    }
}

impl Book {
    /// Cheap display guard. The command independently checks every marked
    /// source ID before preparing an exercise.
    pub fn learning_selection_available(&self) -> bool {
        self.open
            && self.selecting()
            && !self.is_home()
            && !self.dirty()
            && self.draft.is_none()
            && self.rack.is_none()
            && self.text.is_none()
            && !self.streams
            && self
                .selection
                .as_ref()
                .is_some_and(|selection| !selection.rows.is_empty() && selection.confirm == 0)
    }

    pub fn suspend_learning_selection(&mut self) -> Result<LearningSelection, &'static str> {
        if !self.learning_selection_available() {
            return Err("Отметьте звучащие ноты и сохраните правки перед обучением");
        }
        let selection = self.selection.as_ref().unwrap();
        for &row in &selection.rows {
            let info = self
                .project
                .ids()
                .get(row)
                .and_then(|&id| self.project.info(id))
                .ok_or("Выделенная нота больше не принадлежит открытой композиции")?;
            if info.index.is_none() {
                return Err("В выделении есть исключённые ноты. Выберите звучащие ноты");
            }
        }
        let saved = LearningSelection {
            root: self.root().clone(),
            document: self.project.clone(),
            active: self.layers.active,
            cursor: self.cursor,
            viewport: self.viewport,
            selection: selection.clone(),
            pick_focus: self.pick_focus,
            track_focus: self.track_focus,
            text_focus: self.text_focus,
        };
        self.open = false;
        Ok(saved)
    }

    pub fn restore_learning_selection(&mut self, saved: LearningSelection) -> bool {
        if !saved.matches(self)
            || self.open
            || self.dirty()
            || self.draft.is_some()
            || self.batch.is_some()
            || self.rack.is_some()
            || self.text.is_some()
            || self.streams
        {
            return false;
        }
        self.cursor = saved.cursor;
        self.viewport = saved.viewport;
        self.selection = Some(saved.selection);
        self.pick_focus = saved.pick_focus;
        self.track_focus = saved.track_focus;
        self.text_focus = saved.text_focus;
        self.open = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::selection::{ALL, LEARN, MARKS};
    use std::path::Path;

    fn book() -> Book {
        let mut book = Book::read(
            Path::new("selection.mid"),
            include_bytes!("../../../../../fixtures/neon-etude.mid"),
        )
        .unwrap();
        book.open = true;
        book.pick();
        book
    }

    #[test]
    fn learning_return_restores_marks_cursor_scroll_and_action_without_editing() {
        let mut book = book();
        book.select(ALL).unwrap();
        book.select(MARKS).unwrap();
        book.selection.as_mut().unwrap().focus_action(LEARN);
        book.cursor = 5;
        book.scroll_to(12, 5);
        let rows = book.selection.as_ref().unwrap().rows.clone();
        let viewport = book.viewport;
        let bytes = book.project.bytes().to_vec();
        let revision = book.project.revision();
        let saved = book.suspend_learning_selection().unwrap();
        assert!(!book.open);
        assert!(saved.matches(&book));
        assert!(book.restore_learning_selection(saved));
        assert_eq!(book.cursor, 5);
        assert_eq!(book.viewport, viewport);
        let selection = book.selection.as_ref().unwrap();
        assert_eq!(selection.rows, rows);
        assert!(selection.marks);
        assert_eq!(selection.action(), LEARN);
        assert_eq!(book.project.bytes(), bytes);
        assert_eq!(book.project.revision(), revision);
        assert!(!book.dirty());
    }

    #[test]
    fn same_bytes_reopened_as_another_document_cannot_receive_the_old_selection() {
        let mut source = book();
        let saved = source.suspend_learning_selection().unwrap();
        let mut replacement = book();
        replacement.open = false;
        replacement.selection = None;
        assert_eq!(source.project.bytes(), replacement.project.bytes());
        assert!(!saved.matches(&replacement));
        assert!(!replacement.restore_learning_selection(saved));
        assert!(!replacement.open);
        assert!(replacement.selection.is_none());
    }

    #[test]
    fn empty_or_pending_selection_does_not_hide_the_source() {
        let mut book = book();
        book.selection.as_mut().unwrap().rows.clear();
        assert!(book.suspend_learning_selection().is_err());
        assert!(book.open);
        book.selection.as_mut().unwrap().rows.insert(0);
        book.selection.as_mut().unwrap().confirm = crate::notes::selection::STORE;
        assert!(book.suspend_learning_selection().is_err());
        assert!(book.open);
    }

    #[test]
    fn an_already_open_source_view_is_not_overwritten_on_return() {
        let mut book = book();
        let saved = book.suspend_learning_selection().unwrap();
        book.open = true;
        book.cursor = 7;
        assert!(!book.restore_learning_selection(saved));
        assert_eq!(book.cursor, 7);
    }
}
