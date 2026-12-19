//! One selected Virtual Piano material prepares a detached candidate for an
//! explicit legacy editor. The worker owns parsing/compilation; publication
//! rechecks the editor, active source and selected material before one undo.
use super::{Book, EditorRevision};
use crate::notes::pad::MAX_BYTES;
use pianino_midi::legacy::timing::Rules;
use pianino_neon::catalog_virtual::Converted;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
#[path = "catalog_transfer/tests.rs"]
mod tests;

const STALE: &str = "Текст, правила или исходная партия изменились. Подготовьте перенос заново.";
const SOURCE_CHANGED: &str = "Материал каталога изменился. Подготовьте выбранную карточку заново.";
const ONLY_LEGACY: &str = "Откройте старую текстовую запись с паузами перед переносом карточки.";
const TOO_LARGE: &str = "После переноса текст превышает 2 000 000 байт UTF-8. Черновик сохранён.";
const CANCELLED: &str = "Подготовка переноса отменена. Черновик сохранён.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogMode {
    Replace,
    Append,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Active {
    // Identity only; no worker ever dereferences this address. It follows
    // document/loading's captured-source guard and also binds its revision.
    source: usize,
    length: usize,
    revision: u64,
}
impl Active {
    fn capture(book: &Book) -> Self {
        Self {
            source: book.project.bytes().as_ptr() as usize,
            length: book.project.bytes().len(),
            revision: book.project.revision(),
        }
    }
}

/// A bounded text/rules snapshot, not a Pad/history clone. Capture performs
/// no parsing or compilation. It may be moved to a cancelled/replaced worker.
#[derive(Clone, Debug)]
pub struct CatalogTarget {
    expected: EditorRevision,
    active: Active,
    text: String,
    rules: Rules,
    has_previous: bool,
}

/// Only preview can create this validated image. Private fields prevent a
/// caller from changing the rules/text after validation or rebinding a stale
/// proposal to another editor. The UI still owns its material generation.
#[derive(Clone, Debug)]
pub struct CatalogTransfer {
    expected: EditorRevision,
    active: Active,
    source_digest: [u8; 32],
    mode: CatalogMode,
    has_previous: bool,
    before_rules: Rules,
    text: String,
    rules: Rules,
}
impl CatalogTransfer {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn rules(&self) -> &Rules {
        &self.rules
    }
    pub fn before_rules(&self) -> &Rules {
        &self.before_rules
    }
    pub fn mode(&self) -> CatalogMode {
        self.mode
    }
    pub fn has_previous(&self) -> bool {
        self.has_previous
    }
    pub fn source_digest(&self) -> [u8; 32] {
        self.source_digest
    }
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

impl CatalogTarget {
    /// The caller verifies Converted against the selected material's exact
    /// archived HTML/snapshot in its production worker. This prepares only
    /// the editable result, never an active Project or a playback command.
    pub fn preview(
        &self,
        source_digest: [u8; 32],
        converted: &Converted,
        mode: CatalogMode,
        cancel: &AtomicBool,
    ) -> Result<CatalogTransfer, String> {
        check(cancel)?;
        let append = mode == CatalogMode::Append;
        let previous_bytes = if append { self.text.len() } else { 0 };
        let bytes = previous_bytes
            .checked_add(converted.notation.len())
            .filter(|&bytes| bytes <= MAX_BYTES)
            .ok_or(TOO_LARGE)?;
        if converted.notation.is_empty() {
            return Err("В выбранной карточке нет текста нот для переноса.".into());
        }
        let mut text = String::with_capacity(bytes);
        if append {
            text.push_str(&self.text);
        }
        // No implicit newline or pause: preserve the converter's exact body.
        text.push_str(&converted.notation);
        let mut rules = self.rules.clone();
        let recommended = converted.speed_suggestion_applied;
        if recommended && (!append || !self.has_previous) {
            rules.normal_ms = converted.normal_ms;
            rules.fast_ms = converted.fast_ms;
        }
        for (character, milliseconds) in [
            (';', converted.short_ms),
            (':', converted.long_ms),
            (',', converted.extended_ms),
        ] {
            // Executable 200/100 and their derived pauses are defaults, not
            // a recommendation when the page had no timing metadata.
            rules.suggest_pause(
                character,
                recommended.then_some(milliseconds),
                false,
                append,
                self.has_previous,
            )?;
        }
        check(cancel)?;
        // Append validates the combined text. Replace may intentionally
        // repair a broken prior draft; its raw bytes remain in the one Undo.
        rules.compile(&text).map_err(|issue| issue.message)?;
        check(cancel)?;
        Ok(CatalogTransfer {
            expected: self.expected,
            active: self.active,
            source_digest,
            mode,
            has_previous: self.has_previous,
            before_rules: self.rules.clone(),
            text,
            rules,
        })
    }
}

impl Book {
    pub fn capture_catalog_transfer(&self) -> Result<CatalogTarget, String> {
        let editor = self.text.as_ref().ok_or(ONLY_LEGACY)?;
        let rules = editor.legacy_rules().ok_or(ONLY_LEGACY)?;
        if editor.composing || editor.playing {
            return Err("Завершите ввод и остановите прослушивание текста перед переносом.".into());
        }
        if editor.pad.text().len() > MAX_BYTES {
            return Err(TOO_LARGE.into());
        }
        Ok(CatalogTarget {
            expected: editor.semantic_revision(),
            active: Active::capture(self),
            text: editor.pad.text().to_owned(),
            rules: rules.clone(),
            // A dirty/empty raw editor does not redefine the captured active
            // musical state. This is the old import snapshot's hasPrevious.
            has_previous: !self.project.song().notes.is_empty(),
        })
    }

    /// No parse, compile, file access or message pump. The owner checks its
    /// selected card/generation first, then commits on the same UI thread.
    pub fn can_apply_catalog_transfer(
        &self,
        proposal: &CatalogTransfer,
        current_source_digest: [u8; 32],
    ) -> Result<(), String> {
        if current_source_digest != proposal.source_digest() {
            return Err(SOURCE_CHANGED.into());
        }
        let editor = self.text.as_ref().ok_or(STALE)?;
        if editor.semantic_revision() != proposal.expected
            || !editor.is_legacy()
            || editor.composing
            || editor.playing
            || Active::capture(self) != proposal.active
        {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub fn apply_catalog_transfer(
        &mut self,
        proposal: CatalogTransfer,
        current_source_digest: [u8; 32],
    ) -> Result<bool, String> {
        self.can_apply_catalog_transfer(&proposal, current_source_digest)?;
        let editor = self.text.as_mut().expect("checked editor");
        let text_changed = editor.pad.text() != proposal.text;
        let changed = editor
            .pad
            .replace_legacy_snapshot(proposal.text, proposal.rules)?;
        if changed {
            if text_changed {
                editor.restored_top = None;
            }
            editor.changed_snapshot();
            editor.status = "Карточка перенесена в черновик одной правкой. Сохраните проект; партия изменится только после применения текста.".into();
        }
        Ok(changed)
    }
}
