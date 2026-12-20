//! Bridge from the live editor to a typed operation over its applied base.
//! No candidate projection, Apply, Undo, file access or save-point mutation.
use super::{Batch, Book, PendingKind, Selection};
use pianino_midi::project_file::pending::{Operation, State};

const MIXED: &str = "Сначала завершите несовместимые режимы правки";

impl Book {
    pub fn pending_kind(&self) -> Option<PendingKind> {
        if self.rack.is_some() {
            Some(PendingKind::Tracks)
        } else if self.batch.is_some() {
            Some(PendingKind::Batch)
        } else {
            self.draft.map(|_| PendingKind::Note)
        }
    }

    /// Cheap eligibility for the UI timer. Full identity and bound checks
    /// happen only when the immutable snapshot is encoded or read.
    pub fn recovery_supported(&self) -> bool {
        if self.is_home() {
            return self.text.as_ref().is_some_and(|e| e.independent())
                && self.rack.is_none()
                && self.batch.is_none()
                && self.draft.is_none();
        }
        match self.pending_kind() {
            None => true,
            Some(PendingKind::Tracks) => {
                self.text.is_none() && self.draft.is_none() && self.batch.is_none()
            }
            Some(PendingKind::Batch) => {
                self.text.is_none()
                    && self.rack.is_none()
                    && self.draft.is_some()
                    && self.selection.is_some()
                    && !self.group
            }
            Some(PendingKind::Note) => {
                self.text.is_none() && self.rack.is_none() && self.selection.is_none()
            }
        }
    }

    pub(super) fn pending_snapshot(&self) -> Result<Option<State>, &'static str> {
        if !self.recovery_supported() {
            return Err(MIXED);
        }
        let Some(kind) = self.pending_kind() else {
            return Ok(None);
        };
        let field = u8::try_from(self.field).map_err(|_| MIXED)?;
        // Book and Selection retain original rows even when the applied view
        // reorders or omits attacks. id_at indexes that projected view instead.
        let ids = self.project.ids();
        let cursor = ids.get(self.cursor).copied().ok_or(MIXED)?;
        let operation = match kind {
            PendingKind::Note => Operation::Note {
                edit: self.draft.ok_or(MIXED)?,
                field,
                linked: self.group,
            },
            PendingKind::Batch => {
                if self.draft != Some(self.project.edit(cursor)) {
                    return Err(MIXED);
                }
                let s = self.selection.as_ref().ok_or(MIXED)?;
                let mut selected = s
                    .rows
                    .iter()
                    .map(|&row| ids.get(row).copied().ok_or(MIXED))
                    .collect::<Result<Vec<_>, _>>()?;
                if selected != self.selected_ids() {
                    return Err("Выбор групповой правки изменился после открытия");
                }
                selected.sort_unstable();
                Operation::Batch {
                    edit: self.batch.as_ref().ok_or(MIXED)?.snapshot(),
                    field,
                    selected,
                    anchor: ids.get(s.anchor).copied().ok_or(MIXED)?,
                    marks: s.marks,
                    slot: u8::try_from(s.slot).map_err(|_| MIXED)?,
                }
            }
            PendingKind::Tracks => {
                let r = self.rack.as_ref().ok_or(MIXED)?;
                let expected = self.rack_for(r.layer)?;
                if r.base.bytes() != expected.base.bytes()
                    || r.base.edits() != expected.base.edits()
                    || r.base.mix() != expected.base.mix()
                    || r.base.bookmarks() != expected.base.bookmarks()
                {
                    return Err("Основа дорожек изменилась после открытия правки");
                }
                Operation::Tracks {
                    layer: u8::try_from(r.layer).map_err(|_| MIXED)?,
                    plan: Box::new(r.plan.clone()),
                    voice: r.voices.get(r.cursor).map(|v| v.id),
                    slot: u8::try_from(r.slot).map_err(|_| MIXED)?,
                }
            }
        };
        Ok(Some(State {
            active_layer: u8::try_from(self.layers.active).map_err(|_| MIXED)?,
            cursor,
            operation,
        }))
    }

    pub(super) fn restore_pending(&mut self, state: State) -> Result<(), &'static str> {
        if usize::from(state.active_layer) != self.layers.active || self.text.is_some() {
            return Err(MIXED);
        }
        self.cursor = self.project.info(state.cursor).ok_or(MIXED)?.original;
        match state.operation {
            Operation::Note {
                edit,
                field,
                linked,
            } => {
                self.draft = Some(edit);
                self.field = usize::from(field);
                self.group = linked;
            }
            Operation::Batch {
                edit,
                field,
                selected,
                anchor,
                marks,
                slot,
            } => {
                self.selection = Some(Selection::restore_pending(
                    &self.project,
                    &selected,
                    anchor,
                    marks,
                    slot,
                )?);
                self.draft = Some(self.project.edit(state.cursor));
                self.batch = Some(Batch::restore(edit));
                self.field = usize::from(field);
            }
            Operation::Tracks {
                layer,
                plan,
                voice,
                slot,
            } => {
                let mut rack = self.rack_for(usize::from(layer))?;
                rack.cursor = if let Some(id) = voice {
                    rack.voices.iter().position(|v| v.id == id).ok_or(MIXED)?
                } else {
                    0
                };
                rack.slot = usize::from(slot);
                rack.plan = *plan;
                self.rack = Some(rack);
            }
        }
        self.open = true;
        self.pick_focus = false;
        self.track_focus = false;
        self.text_focus = false;
        self.error = false;
        self.message =
            Some("Правка восстановлена без применения. Выберите «Применить» или «Отмена».");
        Ok(())
    }
}

#[cfg(test)]
#[path = "pending/tests.rs"]
mod tests;
