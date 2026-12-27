//! A roll gesture owns one immutable applied base and the source card that
//! opened it. Pointer motion never changes Book. A completed gesture installs
//! the existing typed Batch draft; ordinary Apply still publishes it.
use super::{
    Batch, Book, Edit, NoteId, Project, Selection,
    gesture::{Gesture, Grid, Kind, Preview},
};
use pianino_midi::project_file::pending::{BatchEdit, Operation, State};
use std::{collections::BTreeSet, path::PathBuf};

#[path = "roll_edit/view.rs"]
pub mod view;

pub const OPEN: usize = 0x3400;
const PENDING: &str = "Примените текущую правку или отмените её перед пианороллом.";
const STALE: &str = "Партия или правка изменилась. Откройте пианоролл заново.";

#[derive(Clone, Copy, Debug)]
pub struct PaintNote {
    pub id: NoteId,
    pub start: u64,
    pub end: u64,
    pub pitch: u8,
    pub velocity: u8,
    pub channel: u8,
}

/// Sorted attacks and prefix ends skip expired prefixes in an ordinary view.
/// A long held note can retain an earlier prefix; this query does not promise
/// constant work for dense arrangements. Both indices are built only once.
pub struct Index {
    notes: Vec<PaintNote>,
    ends: Vec<u64>,
}
impl Index {
    fn new(mut notes: Vec<PaintNote>) -> Self {
        notes.sort_unstable_by_key(|n| (n.start, n.id));
        let mut end = 0;
        let ends = notes
            .iter()
            .map(|n| {
                end = end.max(n.end);
                end
            })
            .collect();
        Self { notes, ends }
    }
    pub fn visible(&self, start: u64, stop: u64) -> impl Iterator<Item = &PaintNote> {
        let left = self.ends.partition_point(|&end| end <= start);
        let right = self.notes.partition_point(|n| n.start < stop).max(left);
        self.notes[left..right]
            .iter()
            .filter(move |n| n.end > start)
    }
}

#[derive(Clone)]
pub(crate) struct SourceView {
    cursor: usize,
    viewport: Option<(usize, usize, usize)>,
    draft: Option<Edit>,
    selection: Option<Selection>,
    batch: Option<Batch>,
    open: bool,
    streams: bool,
    stream_phase: usize,
    field: usize,
    group: bool,
    pick_focus: bool,
    track_focus: bool,
    text_focus: bool,
    message: Option<&'static str>,
    error: bool,
    export_note: Option<String>,
}
impl SourceView {
    pub(crate) fn new(b: &Book) -> Self {
        Self {
            cursor: b.cursor,
            viewport: b.viewport,
            draft: b.draft,
            selection: b.selection.clone(),
            batch: b.batch.clone(),
            open: b.open,
            streams: b.streams,
            stream_phase: b.stream_phase,
            field: b.field,
            group: b.group,
            pick_focus: b.pick_focus,
            track_focus: b.track_focus,
            text_focus: b.text_focus,
            message: b.message,
            error: b.error,
            export_note: b.export_note.clone(),
        }
    }
    pub(crate) fn restore(&self, b: &mut Book) {
        b.cursor = self.cursor;
        b.viewport = self.viewport;
        b.draft = self.draft;
        b.selection = self.selection.clone();
        b.batch = self.batch.clone();
        b.open = self.open;
        b.streams = self.streams;
        b.stream_phase = self.stream_phase;
        b.field = self.field;
        b.group = self.group;
        b.pick_focus = self.pick_focus;
        b.track_focus = self.track_focus;
        b.text_focus = self.text_focus;
        b.message = self.message;
        b.error = self.error;
        b.export_note = self.export_note.clone();
    }
}

pub fn available(book: &Book) -> Result<(), &'static str> {
    if !book.open
        || book.is_home()
        || book.text.is_some()
        || book.rack.is_some()
        || book.streams
        || book.draft.is_none()
        || book.selecting()
    {
        return Err("Откройте карточку правки ноты или выделения.");
    }
    if book.draft != Some(book.project.edit(book.id())) {
        return Err(PENDING);
    }
    if let Some(batch) = &book.batch {
        let edit = batch.snapshot();
        if edit
            != (BatchEdit {
                grid: edit.grid,
                ..BatchEdit::default()
            })
        {
            return Err(PENDING);
        }
        if book.selected_ids().is_empty() || book.group {
            return Err("Отметьте ноты для групповой правки.");
        }
    } else if book.selection.is_some() {
        return Err(PENDING);
    }
    Ok(())
}

pub struct Session {
    layers: [Option<Project>; 3],
    active: usize,
    path: PathBuf,
    disk: Option<[u8; 32]>,
    name: String,
    view: SourceView,
    expected: State,
    ids: Vec<NoteId>,
    anchor: NoteId,
    pub notes: Index,
    pub selected: Index,
    pub initial_grid: Grid,
}
impl Session {
    pub fn new(book: &Book) -> Result<Self, &'static str> {
        available(book)?;
        let mut ids = if book.batch.is_some() {
            book.selected_ids().to_vec()
        } else if book.group {
            book.links().to_vec()
        } else {
            vec![book.id()]
        };
        ids.sort_unstable();
        ids.dedup();
        let anchor = if ids.contains(&book.id()) {
            book.id()
        } else {
            *ids.first().ok_or(PENDING)?
        };
        let step = book
            .batch
            .as_ref()
            .and_then(|b| b.snapshot().grid)
            .or_else(|| (book.edit().grid > 0).then_some(book.edit().grid))
            .unwrap_or_else(|| u32::from(book.project.original().ppq).div_ceil(4));
        let grid = Grid {
            ticks: step,
            strength: 0,
        };
        Gesture::new(&book.project, &ids, anchor, Kind::Move, grid)?;
        let selected: BTreeSet<_> = ids.iter().copied().collect();
        let notes: Vec<_> = book
            .project
            .ids()
            .iter()
            .filter_map(|&id| {
                let info = book.project.info(id)?;
                let n = &info.edited;
                (info.index.is_some() && n.end_tick > n.start_tick).then_some(PaintNote {
                    id,
                    start: n.start_tick,
                    end: n.end_tick,
                    pitch: n.pitch,
                    velocity: n.velocity,
                    channel: n.channel,
                })
            })
            .collect();
        let picked = notes
            .iter()
            .filter(|n| selected.contains(&n.id))
            .copied()
            .collect();
        Ok(Self {
            layers: std::array::from_fn(|i| book.layer(i).cloned()),
            active: book.layers.active,
            path: book.path.clone(),
            disk: book.disk,
            name: book.name.clone(),
            view: SourceView::new(book),
            expected: book.pending_snapshot()?.ok_or(PENDING)?,
            ids,
            anchor,
            notes: Index::new(notes),
            selected: Index::new(picked),
            initial_grid: grid,
        })
    }
    pub fn project(&self) -> &Project {
        self.layers[self.active].as_ref().expect("active source")
    }
    pub fn ids(&self) -> &[NoteId] {
        &self.ids
    }
    pub fn anchor(&self) -> NoteId {
        self.anchor
    }
    pub fn gesture(&self, kind: Kind, grid: Grid) -> Result<Gesture, &'static str> {
        Gesture::new(self.project(), &self.ids, self.anchor, kind, grid)
    }
    /// Constant-time guard for motion. All layers and document/save-point
    /// identity belong to this session, including equal-revision sibling forks.
    pub fn current(&self, book: &Book) -> bool {
        self.active == book.layers.active
            && self.path == book.path
            && self.disk == book.disk
            && self.name == book.name
            && book.text.is_none()
            && book.rack.is_none()
            && self
                .layers
                .iter()
                .enumerate()
                .all(|(i, p)| match (p, book.layer(i)) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.shares_snapshot(b),
                    _ => false,
                })
    }
    pub fn validate(&self, book: &Book) -> Result<(), &'static str> {
        if !self.current(book) || book.pending_snapshot()?.as_ref() != Some(&self.expected) {
            return Err(STALE);
        }
        Ok(())
    }
    /// Projection is checked once on release. No applied project, selection
    /// membership, save-point, source bytes or undo history changes here.
    pub fn pending(
        &mut self,
        book: &mut Book,
        gesture: &Gesture,
        preview: &Preview,
    ) -> Result<(), &'static str> {
        self.validate(book)?;
        if gesture.ids() != self.ids || gesture.anchor() != self.anchor {
            return Err(STALE);
        }
        let _candidate = gesture.candidate(&book.project, preview)?;
        let (marks, slot) = self
            .view
            .selection
            .as_ref()
            .map_or((false, 0), |s| (s.marks, s.slot as u8));
        let selection =
            Selection::restore_pending(&book.project, &self.ids, self.anchor, marks, slot)?;
        let cursor = book
            .project
            .ids()
            .get(self.view.cursor)
            .copied()
            .ok_or(STALE)?;
        let field = if gesture.kind() == Kind::Move { 4 } else { 3 };
        book.selection = Some(selection);
        book.batch = Some(Batch::restore(preview.operation().clone()));
        book.draft = Some(book.project.edit(cursor));
        book.cursor = self.view.cursor;
        book.field = field;
        book.group = false;
        book.pick_focus = false;
        book.track_focus = false;
        book.text_focus = false;
        book.open = true;
        book.error = false;
        book.message = Some("Перетаскивание готово. Выберите «Применить» или «Отмена».");
        self.expected = State {
            active_layer: self.active as u8,
            cursor,
            operation: Operation::Batch {
                edit: preview.operation().clone(),
                field: field as u8,
                selected: self.ids.clone(),
                anchor: self.anchor,
                marks,
                slot,
            },
        };
        Ok(())
    }
    pub fn cancel(&self, book: &mut Book) -> Result<(), &'static str> {
        self.validate(book)?;
        self.view.restore(book);
        Ok(())
    }
}

#[cfg(test)]
#[path = "roll_edit/tests.rs"]
mod tests;
