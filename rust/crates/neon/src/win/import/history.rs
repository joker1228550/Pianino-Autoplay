//! The index, selected version and proposal have one owner generation.
//! Paging changes only the view; a row number is never a source identity.
use super::*;
use pianino_neon::history_transfer::{Entry, Index, IndexKind, Selection};

pub(super) const PAGE_SIZE: usize = 3;

#[derive(Default)]
pub(super) struct State {
    pub(super) kind: IndexKind,
    pub(super) index: Option<Index>,
    pub(super) selected: Option<Selection>,
    pub(super) page: usize,
}

impl State {
    pub(super) fn clear(&mut self) {
        self.index = None;
        self.selected = None;
        self.page = 0;
    }

    fn entry(&self, key: usize) -> Option<&Entry> {
        if !(19..=21).contains(&key) {
            return None;
        }
        self.index
            .as_ref()?
            .entries
            .get(self.page * PAGE_SIZE + key - 19)
    }

    pub(super) fn capture(&self) -> Result<Selection, String> {
        let selected = self
            .selected
            .as_ref()
            .ok_or("Выберите версию из прочитанного списка.")?;
        let index = self.index.as_ref().ok_or(BAD)?;
        if self.kind != index.kind || index.select(&selected.entry.id).as_ref() != Some(selected) {
            return Err("Выбор версии изменился. Повторите просмотр списка.".into());
        }
        Ok(selected.clone())
    }

    fn count(&self) -> usize {
        self.index.as_ref().map_or(0, |index| index.entries.len())
    }

    fn selected_position(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.index
            .as_ref()?
            .entries
            .iter()
            .position(|entry| entry.id == selected.entry.id)
    }
}

fn hex(value: &[u8; 32]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Panel {
    pub(super) fn advance_focus(&mut self, reverse: bool) {
        let keys: Vec<usize> = if self.batch_mode() {
            vec![
                0, 1, 2, 12, 16, 25, 26, 4, 5, 27, 42, 3, 34, 28, 29, 30, 31, 32, 33, 35, 36, 37,
                38, 39, 41, 40, 9, 11, 10,
            ]
        } else if self.music_mode() {
            vec![0, 1, 2, 13, 14, 15, 27, 28, 3, 4, 5, 9, 11, 10]
        } else if self.history_mode() {
            vec![
                0, 1, 2, 12, 16, 25, 26, 3, 4, 5, 17, 18, 24, 19, 20, 21, 22, 23, 6, 7, 8, 13, 14,
                15, 9, 11, 10,
            ]
        } else if self.draft {
            vec![
                0, 1, 2, 12, 16, 25, 26, 3, 4, 5, 6, 7, 8, 13, 14, 15, 17, 18, 19, 20, 21, 22, 23,
                24, 9, 11, 10,
            ]
        } else {
            (0..27).collect()
        };
        let position = keys.iter().position(|key| *key == self.focus).unwrap_or(0);
        for offset in 1..=keys.len() {
            let next = if reverse {
                (position + keys.len() - offset) % keys.len()
            } else {
                (position + offset) % keys.len()
            };
            if self.enabled(keys[next]) {
                self.focus = keys[next];
                break;
            }
        }
    }

    pub fn history_mode(&self) -> bool {
        self.draft && self.history && !self.archived
    }

    pub fn history_browsing(&self) -> bool {
        self.history_mode() && self.drafts.plan.is_none()
    }

    pub fn history_page_summary(&self) -> String {
        let state = &self.history_state;
        let count = state.count();
        if state.index.is_none() {
            "Список ещё не прочитан".into()
        } else if count == 0 {
            "В выбранном индексе нет версий".into()
        } else {
            format!(
                "{}–{} из {} · страница {}/{}",
                state.page * PAGE_SIZE + 1,
                ((state.page + 1) * PAGE_SIZE).min(count),
                count,
                state.page + 1,
                count.div_ceil(PAGE_SIZE),
            )
        }
    }

    pub fn history_selected_summary(&self) -> String {
        match &self.history_state.selected {
            Some(selection) => {
                format!("{} · версия {}", selection.kind.label(), selection.entry.id,)
            }
            None => format!("{} · версия не выбрана", self.history_state.kind.label()),
        }
    }

    /// Full identities remain available to UI Automation even when a compact
    /// canvas must ellipsize the display line. No unverified row is openable.
    pub fn history_summaries(&self) -> Vec<String> {
        if !self.history_mode() {
            return Vec::new();
        }
        let mut out = vec![self.history_page_summary(), self.history_selected_summary()];
        if let Some(index) = &self.history_state.index {
            out.push(format!(
                "{} · {} · {} байт · SHA-256 {}",
                index.kind.label(),
                index.kind.filename(),
                index.bytes,
                hex(&index.digest),
            ));
        }
        if let Some(selection) = &self.history_state.selected {
            out.push(format!(
                "ID {} · DocumentKey {} · Signature {} · Bytes {} · {}",
                selection.entry.id,
                hex(&selection.entry.document_key),
                hex(&selection.entry.signature),
                selection.entry.bytes,
                if self.drafts.archive.is_some() {
                    "архив проверен; копия для открытия выбирается отдельно"
                } else if self.drafts.plan.is_some() {
                    "план проверен; архив ещё не создан"
                } else {
                    "содержимое версии ещё не проверено"
                },
            ));
        }
        out
    }

    pub(super) fn history_visible(&self, key: usize) -> bool {
        if key == 16 {
            return self.draft;
        }
        if !self.history_mode() {
            return false;
        }
        match key {
            17 | 18 => true,
            19..=21 => self.history_browsing() && self.history_state.entry(key).is_some(),
            22..=24 => self.history_browsing(),
            _ => false,
        }
    }

    pub(super) fn history_enabled(&self, key: usize) -> bool {
        match key {
            10 if self.done => true,
            10 if self.drafts.plan.is_some() => self.from.is_some() && self.to.is_some(),
            10 => {
                self.from.is_some()
                    && (self.history_state.index.is_none()
                        || (self.to.is_some() && self.history_state.capture().is_ok()))
            }
            19..=21 => self.history_state.entry(key).is_some(),
            22 => self.history_state.page > 0,
            23 => (self.history_state.page + 1) * PAGE_SIZE < self.history_state.count(),
            24 => self.from.is_some(),
            _ => true,
        }
    }

    pub(super) fn history_chosen(&self, key: usize) -> bool {
        match key {
            16 => self.history_mode(),
            17 => self.history_state.kind == IndexKind::Primary,
            18 => self.history_state.kind == IndexKind::Backup,
            19..=21 => self.history_state.entry(key).is_some_and(|entry| {
                self.history_state
                    .selected
                    .as_ref()
                    .is_some_and(|selected| selected.entry.id == entry.id)
            }),
            _ => false,
        }
    }

    pub(super) fn history_title(&self, key: usize) -> Option<String> {
        if key == 16 {
            return Some(if self.history_mode() {
                "История версий ✓".into()
            } else {
                "История версий".into()
            });
        }
        if !self.history_mode() {
            return None;
        }
        let text = match key {
            3 => "Папка истории",
            5 => "Папка архива",
            9 if !self.busy() && self.drafts.plan.is_some() => "К списку   Esc",
            10 if self.busy() => "Подождите…",
            10 if self.done => "К списку версий",
            10 if self.drafts.plan.is_some() => "Создать архив",
            10 if self.history_state.index.is_none() => "Прочитать историю",
            10 if self.history_state.selected.is_some() => "Проверить версию",
            10 => "Выберите версию",
            17 => "Основной индекс",
            18 => "Резервный индекс",
            19..=21 => {
                let entry = self.history_state.entry(key)?;
                return Some(format!(
                    "{} · {} байт · документ {} · содержимое ещё не проверено",
                    entry.id,
                    entry.bytes,
                    hex(&entry.document_key),
                ));
            }
            22 => "Предыдущие",
            23 => "Следующие",
            24 => "Обновить список",
            _ => return None,
        };
        Some(text.into())
    }

    pub(super) fn toggle_history(&mut self) {
        self.reset();
        self.history = !self.history;
        self.archived = false;
        self.history_state = State::default();
        self.from = None;
        self.focus = 3;
        self.note = if self.history {
            "Выберите папку истории и основной либо резервный индекс.".into()
        } else {
            "Выберите папку с previous-studio.json и резервом .bak.".into()
        };
    }

    pub(super) fn choose_history_index(&mut self, key: usize) {
        self.reset();
        self.history_state.clear();
        self.history_state.kind = if key == 18 {
            IndexKind::Backup
        } else {
            IndexKind::Primary
        };
        self.note = format!(
            "Выбран {}. Прочитайте список перед выбором версии.",
            self.history_state.kind.filename(),
        );
        self.focus = 10;
    }

    pub(super) fn choose_history_entry(&mut self, key: usize) {
        let selected = self
            .history_state
            .entry(key)
            .and_then(|entry| self.history_state.index.as_ref()?.select(&entry.id));
        if let Some(selected) = selected {
            self.reset();
            self.history_state.selected = Some(selected);
            self.note = "Версия выбрана. Проверьте её содержимое перед созданием архива.".into();
            self.detail = self.history_selected_summary();
            self.focus = key;
        }
    }

    pub(super) fn page_history(&mut self, key: usize) {
        let page = match key {
            22 if self.history_state.page > 0 => self.history_state.page - 1,
            23 if (self.history_state.page + 1) * PAGE_SIZE < self.history_state.count() => {
                self.history_state.page + 1
            }
            _ => return,
        };
        self.reset();
        self.history_state.page = page;
        self.history_state.selected = None;
        self.note = "Выберите версию на этой странице. Её содержимое ещё не проверено.".into();
        self.focus = 19;
    }

    pub(super) fn back_history(&mut self) {
        self.reset();
        self.note = "Список сохранён. Можно проверить другую версию или обновить индекс.".into();
        self.detail = self.history_selected_summary();
        self.focus = self
            .history_state
            .selected_position()
            .filter(|position| position / PAGE_SIZE == self.history_state.page)
            .map_or(10, |position| 19 + position % PAGE_SIZE);
    }

    pub(super) fn accept_history_index(&mut self, index: Index) -> Result<(), String> {
        if !self.history_mode() || index.kind != self.history_state.kind {
            return Err("Выбранный индекс истории изменился. Повторите просмотр.".into());
        }
        let empty = index.entries.is_empty();
        self.history_state.index = Some(index);
        self.history_state.selected = None;
        self.history_state.page = 0;
        self.note = if empty {
            "В выбранном индексе нет версий. Можно отдельно выбрать другой индекс.".into()
        } else {
            "Список прочитан. Выберите одну версию для отдельной проверки.".into()
        };
        self.detail = "Документы списка ещё не читались; исходные файлы не изменены.".into();
        self.focus = if empty { 24 } else { 19 };
        Ok(())
    }
}

pub(super) fn metric(app: &App, key: usize) -> isize {
    let Some(panel) = &app.import else {
        return if key == 863 { -1 } else { 0 };
    };
    match key {
        860 => panel.history_mode() as isize,
        861 => (panel.history_state.kind == IndexKind::Backup) as isize,
        862 => panel.history_state.count() as isize,
        863 => panel
            .history_state
            .selected_position()
            .map_or(-1, |i| i as isize),
        864 => panel.history_state.page as isize,
        865 => panel.history_browsing() as isize,
        866 => panel.history_state.index.is_some() as isize,
        _ => -1,
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
