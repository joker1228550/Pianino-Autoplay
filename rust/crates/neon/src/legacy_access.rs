//! Read-only authority for the existing preserved-data pane. A UIA request
//! names the viewed visit, revision, phase and exact row, never a bare index.
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Trash,
    Queue,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Loading,
    Ready,
    Planning,
    Confirm,
    Writing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Back,
    Trash,
    Queue,
    Refresh,
    Prev,
    Next,
    Mode,
    Apply,
    Row(usize),
    Mark(usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub status: String,
    pub detail: String,
    pub eligible: bool,
    pub marked: bool,
    pub native_id: u64,
    pub state: usize,
    pub segment: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    owner: u64,
    revision: u64,
}
impl Default for Scope {
    fn default() -> Self {
        Self::new()
    }
}
impl Scope {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            owner: NEXT
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .expect("preserved-data visit identity exhausted"),
            revision: 1,
        }
    }
    pub fn advance(&mut self) {
        if let Some(revision) = self.revision.checked_add(1) {
            self.revision = revision;
        } else {
            *self = Self::new();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    scope: Scope,
    tab: Tab,
    phase: Phase,
    action: Action,
    row: Option<RowIdentity>,
    available_only: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct RowIdentity {
    id: String,
    native_id: u64,
    state: usize,
    segment: usize,
    eligible: bool,
    marked: bool,
}
impl From<&Row> for RowIdentity {
    fn from(row: &Row) -> Self {
        Self {
            id: row.id.clone(),
            native_id: row.native_id,
            state: row.state,
            segment: row.segment,
            eligible: row.eligible,
            marked: row.marked,
        }
    }
}
impl Access {
    pub fn action(&self) -> Action {
        self.action
    }
    pub fn toggles(&self) -> bool {
        matches!(self.action, Action::Mark(_))
            || self.action == Action::Mode && self.tab == Tab::Queue
    }
    pub fn id(&self) -> String {
        use Action::*;
        let tail = match self.action {
            Back => "back",
            Trash => "trash",
            Queue => "queue",
            Refresh => "refresh",
            Prev => "previous",
            Next => "next",
            Mode if self.tab == Tab::Trash => "select-all",
            Mode => "available-only",
            Apply => match (self.phase, self.tab) {
                (Phase::Confirm, Tab::Trash) => "confirm-restore",
                (Phase::Confirm, Tab::Queue) => "confirm-queue",
                (_, Tab::Trash) => "prepare-restore",
                (_, Tab::Queue) => "prepare-queue",
            },
            Row(index) | Mark(index) => {
                return format!(
                    "library.preserved.{}.{index}.{}",
                    if matches!(self.action, Mark(_)) {
                        "mark"
                    } else {
                        "row"
                    },
                    self.row.as_ref().expect("captured preserved row").id,
                );
            }
        };
        format!("library.preserved.{tail}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Disabled,
    InvalidSelection,
    Unsupported,
}

/// This view borrows already loaded product state. Constructing it cannot read
/// a file, start an archive task, prepare a plan, or write any saved data.
pub struct View<'a> {
    pub scope: Scope,
    pub tab: Tab,
    pub phase: Phase,
    pub rows: &'a [Row],
    pub current: usize,
    pub available_only: bool,
    pub can_apply: bool,
}
impl View<'_> {
    pub fn first(&self, page: usize) -> usize {
        let page = page.max(1);
        self.current.min(self.rows.len().saturating_sub(1)) / page * page
    }
    pub fn enabled(&self, action: Action, page: usize) -> bool {
        use Action::*;
        match self.phase {
            Phase::Writing => return false,
            Phase::Loading | Phase::Planning => return action == Back,
            Phase::Confirm => return action == Back || action == Apply && self.can_apply,
            Phase::Ready => {}
        }
        match action {
            Prev => self.first(page) > 0,
            Next => self.first(page) + page.max(1) < self.rows.len(),
            Mode if self.tab == Tab::Trash => self.rows.iter().any(|row| row.eligible),
            Mode => !self.rows.is_empty(),
            Apply => self.can_apply,
            Row(index) => index < self.rows.len(),
            Mark(index) => {
                self.tab == Tab::Trash && self.rows.get(index).is_some_and(|row| row.eligible)
            }
            _ => true,
        }
    }
    pub fn access(&self, action: Action) -> Option<Access> {
        let row = match action {
            Action::Row(index) | Action::Mark(index) => Some(self.rows.get(index)?.into()),
            _ => None,
        };
        Some(Access {
            scope: self.scope,
            tab: self.tab,
            phase: self.phase,
            action,
            row,
            available_only: self.available_only,
        })
    }
    pub fn resolve(&self, request: &Access, page: usize) -> Result<Action, Error> {
        let action = request.action();
        if self.scope != request.scope
            || self.tab != request.tab
            || self.phase != request.phase
            || self.available_only != request.available_only
        {
            return Err(Error::Unavailable);
        }
        if let Action::Row(index) | Action::Mark(index) = action {
            // Duplicate GUIDs are allowed, even within one queue segment.
            // A different position or replaced row is not the captured target.
            if self.rows.get(index).map(RowIdentity::from) != request.row
                || !(self.first(page)..self.first(page) + page.max(1)).contains(&index)
            {
                return Err(Error::Unavailable);
            }
        }
        if !self.enabled(action, page) {
            return Err(Error::Disabled);
        }
        Ok(action)
    }
    pub fn selected(&self, action: Action) -> Option<bool> {
        match action {
            Action::Trash => Some(self.tab == Tab::Trash),
            Action::Queue => Some(self.tab == Tab::Queue),
            Action::Row(index) => Some(self.current == index),
            _ => None,
        }
    }
    pub fn selection(&self, action: Action, mode: u8) -> Result<(), Error> {
        let selected = self.selected(action).ok_or(Error::Unsupported)?;
        match mode {
            0 => Ok(()),
            1 if selected => Ok(()),
            1 | 2 => Err(Error::InvalidSelection),
            _ => Err(Error::Unsupported),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        (0..6)
            .map(|index| Row {
                // The first two deliberately have identical legacy IDs and data.
                id: if index < 2 {
                    "a".repeat(32)
                } else {
                    format!("{index:032x}")
                },
                title: "Сохранённая запись".into(),
                status: "В старой корзине".into(),
                detail: "Далее".into(),
                eligible: index != 2,
                marked: false,
                native_id: 0,
                state: 1,
                segment: 1,
            })
            .collect()
    }
    fn view(rows: &[Row]) -> View<'_> {
        View {
            scope: Scope::new(),
            tab: Tab::Trash,
            phase: Phase::Ready,
            rows,
            current: 0,
            available_only: false,
            can_apply: true,
        }
    }

    #[test]
    fn duplicate_saved_guids_still_address_exact_positions_and_viewports() {
        let rows = rows();
        let mut view = view(&rows);
        view.tab = Tab::Queue;
        let first = view.access(Action::Row(0)).unwrap();
        let duplicate = view.access(Action::Row(1)).unwrap();
        assert_ne!(first.id(), duplicate.id());
        assert_eq!(view.resolve(&first, 4), Ok(Action::Row(0)));
        assert_eq!(view.resolve(&duplicate, 4), Ok(Action::Row(1)));
        view.current = 4;
        assert_eq!(view.resolve(&first, 4), Err(Error::Unavailable));
        view.current = 0;
        view.scope.advance(); // Refresh, even if the archive bytes are identical.
        assert_eq!(view.resolve(&duplicate, 4), Err(Error::Unavailable));
        view.scope = Scope::new(); // Close and reopen never resurrects a row.
        assert_eq!(view.resolve(&first, 4), Err(Error::Unavailable));
    }

    #[test]
    fn preparation_request_cannot_confirm_a_later_or_repeated_plan() {
        let rows = rows();
        let mut view = view(&rows);
        let prepare = view.access(Action::Apply).unwrap();
        assert!(prepare.id().ends_with("prepare-restore"));
        view.phase = Phase::Planning;
        assert_eq!(view.resolve(&prepare, 4), Err(Error::Unavailable));
        view.phase = Phase::Confirm;
        let confirm = view.access(Action::Apply).unwrap();
        assert!(confirm.id().ends_with("confirm-restore"));
        assert_eq!(view.resolve(&prepare, 4), Err(Error::Unavailable));
        view.scope.advance(); // Cancel, then prepare the same marked entries.
        assert_eq!(view.resolve(&confirm, 4), Err(Error::Unavailable));
        view.phase = Phase::Writing;
        let writing = view.access(Action::Apply).unwrap();
        assert_eq!(view.resolve(&writing, 4), Err(Error::Disabled));
    }

    #[test]
    fn retained_mark_rejects_a_second_toggle_and_changed_row_authority() {
        let mut rows = rows();
        let scope = Scope::new();
        let mark = View {
            scope,
            ..view(&rows)
        }
        .access(Action::Mark(0))
        .unwrap();
        rows[0].marked = true;
        assert_eq!(
            View {
                scope,
                ..view(&rows)
            }
            .resolve(&mark, 4),
            Err(Error::Unavailable)
        );
        rows[0].marked = false;
        rows[0].native_id = 19;
        rows[0].state = 4;
        rows[0].eligible = false;
        assert_eq!(
            View {
                scope,
                ..view(&rows)
            }
            .resolve(&mark, 4),
            Err(Error::Unavailable)
        );
        let unavailable = View {
            scope,
            ..view(&rows)
        }
        .access(Action::Mark(0))
        .unwrap();
        assert_eq!(
            View {
                scope,
                ..view(&rows)
            }
            .resolve(&unavailable, 4),
            Err(Error::Disabled)
        );
    }

    #[test]
    fn current_row_selection_is_independent_of_restore_marks_and_single_required() {
        let mut rows = rows();
        rows[1].marked = true;
        let mut view = view(&rows);
        assert_eq!(view.selected(Action::Row(0)), Some(true));
        assert_eq!(view.selected(Action::Row(1)), Some(false));
        assert_eq!(view.selection(Action::Row(1), 0), Ok(()));
        assert_eq!(
            view.selection(Action::Row(1), 1),
            Err(Error::InvalidSelection)
        );
        assert_eq!(
            view.selection(Action::Row(0), 2),
            Err(Error::InvalidSelection)
        );
        view.current = 1;
        assert_eq!(view.selection(Action::Row(1), 1), Ok(()));
        assert_eq!(view.selection(Action::Mark(1), 0), Err(Error::Unsupported));
        assert_eq!(rows.iter().filter(|row| row.marked).count(), 1);
        assert!(rows[1].marked);
    }

    #[test]
    fn all_input_paths_share_loading_confirmation_and_writer_availability() {
        let rows = rows();
        let mut view = view(&rows);
        let actions = [
            Action::Back,
            Action::Trash,
            Action::Queue,
            Action::Refresh,
            Action::Prev,
            Action::Next,
            Action::Mode,
            Action::Apply,
            Action::Row(0),
            Action::Mark(0),
        ];
        for phase in [
            Phase::Loading,
            Phase::Planning,
            Phase::Confirm,
            Phase::Writing,
        ] {
            view.phase = phase;
            let enabled = actions
                .into_iter()
                .filter(|action| view.enabled(*action, 4))
                .collect::<Vec<_>>();
            assert_eq!(
                enabled,
                match phase {
                    Phase::Loading | Phase::Planning => vec![Action::Back],
                    Phase::Confirm => vec![Action::Back, Action::Apply],
                    Phase::Writing => vec![],
                    Phase::Ready => unreachable!(),
                }
            );
        }
        view.phase = Phase::Ready;
        let filter = view.access(Action::Mode).unwrap();
        view.available_only = true;
        assert_eq!(view.resolve(&filter, 4), Err(Error::Unavailable));
    }
}
