//! The version browser shares one focus, selection and viewport model between
//! painting, ordinary keyboard input and UI Automation. No operation here writes
//! a version or changes the current project.
use super::Entry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Back,
    Name,
    NameField,
    Refresh,
    Restore,
    Row(usize),
}

pub struct Panel {
    pub rows: Vec<Entry>,
    pub selected: usize,
    pub focus: Action,
    pub name: Option<String>,
    pub error: bool,
    pub message: String,
    pub(crate) surrogate: Option<u16>,
    pub(crate) composing: bool,
    viewport: Option<(usize, usize)>,
}

impl Panel {
    pub fn new(rows: Vec<Entry>, error: Option<String>) -> Self {
        let focus = if rows.is_empty() {
            Action::Refresh
        } else {
            Action::Row(0)
        };
        Self {
            rows,
            selected: 0,
            focus,
            name: None,
            error: error.is_some(),
            message: error.unwrap_or_default(),
            surrogate: None,
            composing: false,
            viewport: None,
        }
    }

    pub fn first(&self, visible: usize) -> usize {
        let visible = visible.max(1);
        self.viewport
            .filter(|(selected, _)| *selected == self.selected)
            .map_or(self.selected / visible * visible, |(_, first)| first)
            .min(self.rows.len().saturating_sub(visible))
    }

    pub fn scroll_to(&mut self, first: usize, visible: usize) {
        self.viewport = Some((
            self.selected,
            first.min(self.rows.len().saturating_sub(visible.max(1))),
        ));
    }

    pub fn notice(&mut self, message: impl Into<String>, error: bool) {
        self.message = message.into();
        self.error = error;
    }

    pub fn select(&mut self, index: usize) {
        self.viewport = None;
        self.selected = index.min(self.rows.len().saturating_sub(1));
        self.focus = if self.rows.is_empty() {
            Action::Refresh
        } else {
            Action::Row(self.selected)
        };
        self.notice("", false);
    }

    /// Resolve a displayed snapshot, including its serial and header. Equal
    /// payload digests do not make two versions the same item.
    pub fn index_of(&self, entry: &Entry) -> Option<usize> {
        self.rows.iter().position(|row| row == entry)
    }

    pub fn replace_rows(&mut self, rows: Vec<Entry>, selected: Option<&Entry>) {
        self.rows = rows;
        self.select(selected.and_then(|entry| self.index_of(entry)).unwrap_or(0));
    }

    pub fn begin_name(&mut self) {
        self.name = Some(String::new());
        self.focus = Action::NameField;
        self.surrogate = None;
        self.composing = false;
        self.notice("", false);
    }

    pub fn cancel_name(&mut self) {
        self.name = None;
        self.surrogate = None;
        self.composing = false;
        self.select(self.selected);
    }

    pub fn set_name(&mut self, value: &str) -> bool {
        if self.name.is_none() || value.chars().count() > 64 || value.chars().any(char::is_control)
        {
            return false;
        }
        self.name = Some(value.into());
        if self.focus == Action::Name && value.trim().is_empty() {
            self.focus = Action::NameField;
        }
        self.surrogate = None;
        self.composing = false;
        self.notice("", false);
        true
    }

    pub fn character(&mut self, unit: u16) {
        if self.focus != Action::NameField {
            return;
        }
        let Some(name) = self.name.as_mut() else {
            return;
        };
        let previous = self.surrogate.take();
        let character = match unit {
            0xd800..=0xdbff => {
                self.surrogate = Some(unit);
                return;
            }
            0xdc00..=0xdfff => {
                previous.and_then(|high| char::decode_utf16([high, unit]).next()?.ok())
            }
            _ => char::from_u32(u32::from(unit)),
        };
        if let Some(character) = character.filter(|c| !c.is_control())
            && name.chars().count() < 64
        {
            name.push(character);
            self.notice("", false);
        }
    }

    pub fn enabled(&self, action: Action, can_name: bool) -> bool {
        match action {
            Action::Back => true,
            Action::NameField => self.name.is_some(),
            Action::Name => self
                .name
                .as_ref()
                .map_or(can_name, |name| !name.trim().is_empty()),
            Action::Refresh => self.name.is_none(),
            Action::Restore => self.name.is_none() && self.selected < self.rows.len(),
            Action::Row(index) => self.name.is_none() && index < self.rows.len(),
        }
    }

    pub fn tab_order(&self, can_name: bool) -> Vec<Action> {
        let actions: &[_] = if self.name.is_some() {
            &[Action::NameField, Action::Name, Action::Back]
        } else {
            &[
                Action::Row(self.selected),
                Action::Restore,
                Action::Name,
                Action::Refresh,
                Action::Back,
            ]
        };
        actions
            .iter()
            .copied()
            .filter(|action| self.enabled(*action, can_name))
            .collect()
    }

    pub fn key(
        &mut self,
        key: usize,
        page: usize,
        backwards: bool,
        can_name: bool,
    ) -> Option<Action> {
        if key == 27 {
            return Some(Action::Back);
        }
        if key == 9 {
            let actions = self.tab_order(can_name);
            let at = actions
                .iter()
                .position(|action| *action == self.focus)
                .unwrap_or(0);
            let step = if backwards { actions.len() - 1 } else { 1 };
            self.focus = actions[(at + step) % actions.len()];
            return None;
        }
        if let Some(name) = &mut self.name {
            if key == 8 && self.focus == Action::NameField {
                name.pop();
                self.surrogate = None;
                self.notice("", false);
            }
            return (key == 13).then_some(if self.focus == Action::NameField {
                Action::Name
            } else {
                self.focus
            });
        }
        let selected = self.selected;
        Some(match key {
            0x26 => Action::Row(selected.saturating_sub(1)),
            0x28 => Action::Row(
                selected
                    .saturating_add(1)
                    .min(self.rows.len().saturating_sub(1)),
            ),
            0x24 => Action::Row(0),
            0x23 => Action::Row(self.rows.len().saturating_sub(1)),
            0x21 => Action::Row(selected.saturating_sub(page.max(1))),
            0x22 => Action::Row(
                selected
                    .saturating_add(page.max(1))
                    .min(self.rows.len().saturating_sub(1)),
            ),
            13 if matches!(self.focus, Action::Row(_)) => Action::Restore,
            13 => self.focus,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recovery::Reason;

    fn entries(count: usize) -> Vec<Entry> {
        (0..count)
            .map(|index| Entry {
                title: format!("Версия {index:02}"),
                reason: Reason::Manual,
                timestamp_ms: 1_700_000_000_000 + index as u64,
                serial: 100 + index as u64,
                size: 12,
                digest: [7; 32],
            })
            .collect()
    }

    #[test]
    fn viewport_never_changes_selected_snapshot_or_focus_and_navigation_resets_it() {
        let mut panel = Panel::new(entries(24), None);
        panel.select(2);
        panel.notice("Точное состояние", true);
        let original = panel.rows[panel.selected].clone();
        panel.scroll_to(usize::MAX, 7);
        assert_eq!(
            (panel.first(7), panel.selected, panel.focus),
            (17, 2, Action::Row(2))
        );
        assert_eq!(panel.rows[panel.selected], original);
        assert_eq!(
            (panel.message.as_str(), panel.error),
            ("Точное состояние", true)
        );
        assert_eq!(panel.first(12), 12);
        panel.select(2);
        assert_eq!(panel.first(7), 0);
        panel.scroll_to(17, 7);
        panel.replace_rows(entries(1), None);
        assert_eq!((panel.first(7), panel.selected), (0, 0));
        panel.replace_rows(Vec::new(), None);
        panel.scroll_to(usize::MAX, 0);
        assert_eq!((panel.first(0), panel.focus), (0, Action::Refresh));
    }

    #[test]
    fn equal_payloads_remain_distinct_and_refresh_never_aliases_an_old_snapshot() {
        let mut panel = Panel::new(entries(2), None);
        let first = panel.rows[0].clone();
        let second = panel.rows[1].clone();
        assert_eq!(first.digest, second.digest);
        assert_ne!(first.name(), second.name());
        assert_eq!(panel.index_of(&first), Some(0));
        assert_eq!(panel.index_of(&second), Some(1));
        panel.replace_rows(vec![second.clone(), first.clone()], Some(&first));
        assert_eq!(panel.selected, 1);
        let mut replacement = first.clone();
        replacement.title = "Другой заголовок при том же имени файла".into();
        panel.replace_rows(vec![second, replacement.clone()], None);
        assert_eq!(replacement.name(), first.name());
        assert_eq!(panel.index_of(&first), None);
        assert_eq!(panel.index_of(&replacement), Some(1));
    }

    #[test]
    fn unicode_value_is_atomic_bounded_and_cancel_keeps_the_same_selected_version() {
        let mut panel = Panel::new(entries(24), None);
        panel.select(19);
        let rows = panel.rows.clone();
        panel.begin_name();
        let value = "я🎹".repeat(32);
        assert!(panel.set_name(&value));
        for bad in [format!("{value}x"), "другая\nверсия".into(), "\t".into()] {
            assert!(!panel.set_name(&bad));
            assert_eq!(panel.name.as_deref(), Some(value.as_str()));
        }
        panel.cancel_name();
        assert_eq!(panel.rows, rows);
        assert_eq!(
            (panel.selected, panel.focus, panel.first(7)),
            (19, Action::Row(19), 14)
        );
        assert!(!panel.set_name("Без открытого черновика"));
    }

    #[test]
    fn keyboard_tab_and_reverse_tab_share_enabled_controls_and_a_distinct_name_field() {
        let mut panel = Panel::new(Vec::new(), None);
        assert_eq!(panel.tab_order(false), [Action::Refresh, Action::Back]);
        panel.key(9, 7, true, false);
        assert_eq!(panel.focus, Action::Back);
        panel.key(9, 7, false, false);
        assert_eq!(panel.focus, Action::Refresh);
        panel.replace_rows(entries(24), None);
        panel.begin_name();
        assert_eq!(panel.tab_order(true), [Action::NameField, Action::Back]);
        assert!(panel.set_name("Версия 🎹"));
        panel.key(9, 7, false, true);
        assert_eq!(panel.focus, Action::Name);
        panel.character(u16::from(b'x'));
        assert_eq!(panel.name.as_deref(), Some("Версия 🎹"));
        panel.key(9, 7, true, true);
        assert_eq!(panel.focus, Action::NameField);
        assert_eq!(panel.key(13, 7, false, true), Some(Action::Name));
        assert_eq!(panel.key(27, 7, false, true), Some(Action::Back));
        panel.cancel_name();
        assert_eq!(panel.key(0x23, 7, false, true), Some(Action::Row(23)));
        panel.select(23);
        assert_eq!(panel.first(7), 17);
        assert_eq!(panel.key(0x24, 7, false, true), Some(Action::Row(0)));
        panel.select(20);
        assert_eq!(panel.key(0x22, 7, false, true), Some(Action::Row(23)));
    }
}
