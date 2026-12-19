//! Legacy text timing is an explicit document dialect. A panel edits a
//! detached rule candidate and commits exactly one entry in the text history.
use super::{Book, Dialect, Draft, Editor, Issue, Project};
use pianino_midi::legacy::{self, timing::Rules};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(test)]
#[path = "timing/tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorRevision {
    editor: u64,
    change: u64,
}

pub(super) fn next_identity() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .expect("editor identities exhausted")
}

impl Editor {
    pub fn dialect(&self) -> &Dialect {
        self.pad.dialect()
    }
    pub fn is_legacy(&self) -> bool {
        matches!(self.dialect(), Dialect::LegacyTextV1(_))
    }
    pub fn legacy_rules(&self) -> Option<&Rules> {
        match self.dialect() {
            Dialect::LegacyTextV1(rules) => Some(rules),
            Dialect::StudioV1 => None,
        }
    }
    pub fn semantic_revision(&self) -> EditorRevision {
        EditorRevision {
            editor: self.identity,
            change: self.pad.revision(),
        }
    }
    /// This is the same preflight as Apply, with no mutation or I/O. The
    /// owner can persist its separate preference after this check and then
    /// commit synchronously, without pumping any intervening window messages.
    pub fn can_apply_legacy_rules(
        &self,
        expected: EditorRevision,
        rules: &Rules,
    ) -> Result<(), String> {
        if self.semantic_revision() != expected || !self.is_legacy() {
            return Err("Текст или правила уже изменились. Откройте панель пауз заново.".into());
        }
        rules.validate()
    }
    pub fn apply_legacy_rules(
        &mut self,
        expected: EditorRevision,
        rules: Rules,
    ) -> Result<bool, String> {
        self.can_apply_legacy_rules(expected, &rules)?;
        let changed = self.pad.set_legacy_rules(rules)?;
        if changed {
            // Rules have no text cursor movement. Preserve an offscreen caret
            // and any pending viewport restored before the first layout.
            self.changed_snapshot();
        }
        Ok(changed)
    }
    pub fn undo(&mut self) -> bool {
        let changed = self.pad.undo();
        if changed {
            self.restored_top = None;
            self.changed_snapshot();
        }
        changed
    }
    pub fn redo(&mut self) -> bool {
        let changed = self.pad.redo();
        if changed {
            self.restored_top = None;
            self.changed_snapshot();
        }
        changed
    }
    pub fn compile(&self) -> Result<Project, Issue> {
        self.dialect().compile(self.pad.text())
    }
}

impl Book {
    /// The bounded source reader records notation-only eligibility once.
    /// Drawing this action never reparses the archived document.
    pub fn can_open_legacy_text(&self) -> bool {
        !self.home
            && self.text.is_none()
            && match &self.script {
                Some(draft) => matches!(draft.dialect, Dialect::LegacyTextV1(_)),
                None => self
                    .original_book()
                    .root()
                    .sheet()
                    .is_some_and(|sheet| sheet.notation_only),
            }
    }
    pub fn open_legacy_text(&mut self) -> Result<(), String> {
        if !self.can_open_legacy_text() {
            return Err("Паузы доступны для исходной текстовой записи без точных MIDI-нот. Существующий черновик сохранён.".into());
        }
        if self.script.is_some() {
            return self.open_text();
        }
        let original = self.original_book().root();
        let editable = legacy::editable_text(original.bytes())?
            .ok_or("В исходной партии нет редактируемой старой текстовой записи")?;
        // The reader also enforces this bound. Keep the editor boundary
        // explicit: no Unicode truncation and no partial installation.
        if editable.text.len() > super::super::pad::MAX_BYTES {
            return Err("Текст длиннее 2 000 000 байт. Исходная партия остаётся доступна.".into());
        }
        let mut editor = Editor::new(
            Draft {
                text: editable.text,
                anchor: 0,
                caret: 0,
                top: 0,
                resume: false,
                dialect: Dialect::LegacyTextV1(editable.rules),
            },
            false,
        );
        editor.status = "Старая текстовая запись: паузы задаются её таблицей. «Применить» создаст партию; исходник сохранится.".into();
        self.text = Some(editor);
        self.open = true;
        self.text_focus = false;
        self.error = false;
        self.export_note = None;
        self.message = None;
        Ok(())
    }
}
