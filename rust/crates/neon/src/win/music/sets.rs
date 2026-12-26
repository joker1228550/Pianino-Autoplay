//! The picker changes membership independently of the library selection.
//! The active filter is the source. The highlighted set is the destination.
use super::{Action, GetKeyState, Library, Panel};
use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetAction {
    Back,
    Create,
    Save,
    Rename,
    Name,
    Delete,
    Restore,
    Open,
    AddMarked,
    AddVisible,
    Move,
    Exclude,
    Row(usize),
}
use SetAction::*;

pub struct Picker {
    pub current: usize,
    pub focus: SetAction,
    pub editing: Option<SetAction>,
    pub deleting: bool,
    pub counts: Vec<usize>,
    owner: u64,
    revision: u64,
}

impl Picker {
    fn new(lib: &Library, index: usize) -> Self {
        // A removed group is retained for undo but not shown or counted.
        let visible: HashSet<_> = lib.songs().iter().map(|s| s.id).collect();
        let counts: Vec<_> = lib
            .sets()
            .iter()
            .map(|s| s.members.iter().filter(|id| visible.contains(*id)).count())
            .collect();
        let current = index.min(counts.len().saturating_sub(1));
        Self {
            current,
            focus: if counts.is_empty() {
                Create
            } else {
                Row(current)
            },
            editing: None,
            deleting: false,
            counts,
            owner: NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
            revision: 0,
        }
    }
}
impl Panel {
    pub(crate) fn set_enabled(&self, action: SetAction) -> bool {
        let Some(picker) = &self.picker else {
            return false;
        };
        if self.accessibility_writing()
            || self.busy()
            || self.composing
            || !self.view.snapshot_current(&self.lib)
        {
            return false;
        }
        if let Some(editing) = picker.editing {
            return match action {
                Back | Name => true,
                action if action == editing => self.name.as_ref().is_some_and(|s| {
                    let title = s.trim();
                    !title.is_empty()
                        && title.chars().count() <= 64
                        && !title.chars().any(char::is_control)
                }),
                _ => false,
            };
        }
        let selected = self.lib.sets().get(picker.current);
        let same = selected.is_some_and(|s| Some(s.id) == self.view.set);
        let marked = !self.view.marked().is_empty();
        let shown = !self.view.rows().is_empty();
        match action {
            Back | Create => true,
            Name => false,
            Row(i) => i < self.lib.sets().len(),
            Save => shown,
            Restore => self.lib.can_undo_exclude(),
            AddMarked => selected.is_some() && !same && marked,
            AddVisible => selected.is_some() && !same && shown,
            Move => self.view.set.is_some() && selected.is_some() && !same && marked,
            Exclude => same && marked,
            _ => selected.is_some(),
        }
    }

    /// Bind contextual operations to this exact collection owner and current
    /// persisted library, source filter, marks, destination and confirmation.
    /// Only the save action depends on name bytes; editing the field does not
    /// invalidate its own Value provider.
    pub(super) fn set_stamp(&self, action: SetAction) -> Option<String> {
        let p = self.picker.as_ref()?;
        let visible = self.view.visible_digest(&self.lib)?;
        let (path, library) = self.lib.view_stamp();
        let target = self.lib.sets().get(p.current).map(|s| s.id);
        let draft = (p.editing == Some(action)).then(|| {
            pianino_midi::project_file::sha256(self.name.as_deref().unwrap_or("").as_bytes())
        });
        Some(format!(
            "{}:{}:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}",
            p.owner,
            p.revision,
            path,
            library,
            self.view.set,
            self.view.selected_digest(),
            visible,
            target,
            p.editing,
            p.deleting,
            draft
        ))
    }

    pub(super) fn open_sets(&mut self) {
        let index = self
            .lib
            .sets()
            .iter()
            .position(|s| self.view.set == Some(s.id))
            .unwrap_or(0);
        self.picker = Some(Picker::new(&self.lib, index));
        self.focus = Action::Sets;
    }
    pub(super) fn set_metric(&self, k: usize) -> isize {
        let picker = self.picker.as_ref();
        match k {
            240 => picker.is_some() as isize,
            241 => picker.is_some_and(|s| s.editing.is_some()) as isize,
            242 => self.lib.sets().len() as isize,
            243 => picker
                .filter(|s| !s.counts.is_empty())
                .map_or(-1, |s| s.current as isize),
            244 => picker
                .and_then(|s| s.counts.get(s.current))
                .map_or(-1, |&n| n as isize),
            245 => self.view.set.is_some() as isize,
            246 => self.lib.can_undo_exclude() as isize,
            247 => (picker.is_some() && self.error) as isize,
            248 => self.view.marked().len() as isize,
            249 => self.view.rows().len() as isize,
            _ => -1,
        }
    }
    pub(super) fn set_key(&mut self, wp: usize, page: usize) -> Option<SetAction> {
        if wp == 8 {
            if self.set_enabled(Name) {
                self.edit(8);
            }
            return None;
        }
        if self.accessibility_writing() || self.busy() || self.composing {
            return None;
        }
        let p = self.picker.as_mut()?;
        if wp == 27 {
            if p.deleting {
                p.deleting = false;
                self.notice("", false);
                return None;
            }
            return Some(Back);
        }
        let i = p.current;
        if wp == 9 {
            p.deleting = false;
            let buttons: &[_] = if let Some(op) = p.editing {
                &[Name, Back, op]
            } else {
                &[
                    Create,
                    Save,
                    Rename,
                    Delete,
                    Restore,
                    Row(i),
                    Back,
                    Open,
                    AddMarked,
                    AddVisible,
                    Move,
                    Exclude,
                ]
            };
            let pos = buttons.iter().position(|&a| a == p.focus).unwrap_or(0);
            // SAFETY: read only the modifier state for this foreground key.
            let step = if unsafe { GetKeyState(16) } < 0 {
                buttons.len() - 1
            } else {
                1
            };
            // Disabled controls are not keyboard destinations. Evaluate the
            // same authority used by canvas and UIA after cancelling delete.
            let next = (1..=buttons.len())
                .map(|n| buttons[(pos + n * step) % buttons.len()])
                .find(|&action| self.set_enabled(action));
            if let Some(action) = next
                && let Some(picker) = self.picker.as_mut()
            {
                picker.focus = action;
            }
            self.notice("", false);
            return None;
        }
        if p.editing.is_some() {
            return (wp == 13).then_some(if p.focus == Name {
                p.editing.unwrap_or(Back)
            } else {
                p.focus
            });
        }
        let last = p.counts.len().checked_sub(1);
        Some(match wp {
            13 if matches!(p.focus, Row(i) if i != p.current) => p.focus,
            13 if matches!(p.focus, Row(_)) => Open,
            13 => p.focus,
            0x24 => last.map(|_| Row(0))?,
            0x23 => Row(last?),
            0x26 => Row(i.saturating_sub(1).min(last?)),
            0x28 => Row(i.saturating_add(1).min(last?)),
            0x21 => Row(i.saturating_sub(page).min(last?)),
            0x22 => Row(i.saturating_add(page).min(last?)),
            _ => return None,
        })
    }
    pub(super) fn set_action(&mut self, op: SetAction) -> Result<(), String> {
        // Native mouse, keyboard and UIA must enforce the same enablement.
        // Disabled clicks cannot edit the index, cancel a confirmation or
        // invalidate a retained provider. The accessibility layer separately
        // returns NOT_ENABLED to its caller.
        if !self.set_enabled(op) {
            return Ok(());
        }
        self.surrogate = None;
        self.notice("", false);
        let picker = self.picker.as_mut().unwrap();
        if op == Name && picker.editing.is_some() {
            picker.focus = Name;
            return Ok(());
        }
        picker.revision = picker.revision.wrapping_add(1);
        let confirmed = std::mem::take(&mut picker.deleting);
        let mut index = picker.current;
        let target = self
            .lib
            .sets()
            .get(index)
            .map(|s| s.id)
            .ok_or("Сначала выберите подборку.");
        let keep = self.view.selected(&self.lib);
        let note = match op {
            Name => return Err("Поле названия сейчас недоступно.".into()),
            Back => {
                self.name = None;
                if let Some(active) = picker.editing.take() {
                    picker.focus = active;
                } else {
                    self.picker = None;
                    self.focus = Action::Row(self.view.current);
                }
                return Ok(());
            }
            Row(i) => {
                picker.current = i.min(picker.counts.len().saturating_sub(1));
                picker.focus = if picker.counts.is_empty() {
                    Create
                } else {
                    Row(picker.current)
                };
                return Ok(());
            }
            Open => {
                self.view.set = Some(target?);
                self.view.query.clear();
                self.view.unchecked = false;
                self.view.favorites = false;
                self.view.filter(&self.lib, keep);
                self.picker = None;
                self.focus = Action::Row(self.view.current);
                return Ok(());
            }
            Save | Create | Rename => {
                if op == Rename {
                    target?;
                }
                if op == Save && self.view.rows().is_empty() {
                    return Err("Список пуст. Можно создать пустую подборку.".into());
                }
                if picker.editing != Some(op) {
                    picker.editing = Some(op);
                    picker.focus = Name;
                    self.name = Some(String::new());
                    return Ok(());
                }
                let title = self.name.as_deref().unwrap_or_default().trim();
                if op == Rename {
                    self.lib.rename_set(target?, title)?;
                    "Название подборки изменено."
                } else {
                    let id = if op == Save {
                        let ids = self.view.visible_ids(&self.lib);
                        self.lib.create_set_from_visible(title, &ids)?
                    } else {
                        self.lib.create_set(title, &[])?
                    };
                    index = self.lib.sets().iter().position(|s| s.id == id).unwrap();
                    "Подборка создана. Нажмите «Открыть», чтобы перейти к её композициям."
                }
            }
            Delete => {
                let id = target?;
                if !confirmed {
                    picker.deleting = true;
                    picker.focus = Delete;
                    self.notice(
                        "Удалить подборку? Нажмите ещё раз. Песни останутся в библиотеке.",
                        false,
                    );
                    return Ok(());
                }
                self.lib.delete_set(id)?;
                "Подборка удалена. Все композиции остались в библиотеке."
            }
            Restore => {
                self.lib.undo_exclude()?;
                "Отменено последнее исключение или перемещение."
            }
            AddVisible | AddMarked | Move | Exclude => {
                let id = target?;
                let ids = if op == AddVisible {
                    self.view.visible_ids(&self.lib)
                } else {
                    self.view.ids()
                };
                if ids.is_empty() {
                    return Err("Вернитесь к списку и выберите композиции.".into());
                }
                if op == Move {
                    let source = self
                        .view
                        .set
                        .ok_or("Откройте исходную подборку и выделите композиции.")?;
                    self.lib.move_between(source, id, &ids)?;
                    "Композиции перенесены. «Вернуть в подборку» отменяет перенос."
                } else if op == Exclude {
                    if self.view.set != Some(id) {
                        return Err(
                            "Выберите открытую подборку, чтобы исключить из неё песни.".into()
                        );
                    }
                    self.lib.exclude(id, &ids)?;
                    "Песни исключены из подборки. «Вернуть в подборку» отменяет исключение."
                } else {
                    if self.view.set == Some(id) {
                        return Err("Эти композиции уже входят в открытую подборку.".into());
                    }
                    self.lib.add_to_set(id, &ids)?;
                    "Композиции добавлены. Повторные записи пропущены."
                }
            }
        };
        self.name = None;
        self.view.filter(&self.lib, keep);
        self.picker = Some(Picker::new(&self.lib, index));
        self.notice(note, false);
        Ok(())
    }
}
