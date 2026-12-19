//! Search and alphabetical sorting never change manual order. An explicit
//! move applies only to the full library or the current named collection.
//! Keep the current song attached to its ID while searching or sorting.
use crate::library::{Id, Library, Song};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct View {
    pub query: String,
    pub favorites: bool,
    pub unchecked: bool,
    pub set: Option<Id>,
    pub alphabetical: bool,
    pub marked: BTreeSet<Id>,
    pub current: usize,
    pub rows: Vec<usize>,
    /// A temporary viewport is anchored to the keyboard cursor. A direct
    /// navigation change therefore resumes the existing page-follow behavior.
    viewport: Option<(usize, usize)>,
    anchor: usize,
    normalized: Vec<String>,
    order: Vec<usize>,
}
impl View {
    pub fn first_row(&self, visible: usize) -> usize {
        let visible = visible.max(1);
        self.viewport
            .filter(|(cursor, _)| *cursor == self.current)
            .map_or(self.current / visible * visible, |(_, first)| first)
            .min(self.rows.len().saturating_sub(visible))
    }
    pub fn scroll_to(&mut self, first: usize, visible: usize) {
        self.viewport = Some((
            self.current,
            first.min(self.rows.len().saturating_sub(visible.max(1))),
        ));
    }
    pub fn follow_cursor(&mut self) {
        self.viewport = None;
    }
    pub fn song<'a>(&self, lib: &'a Library, i: usize) -> Option<&'a Song> {
        lib.songs().get(*self.rows.get(i)?)
    }
    pub fn selected(&self, lib: &Library) -> Option<Id> {
        Some(self.song(lib, self.current)?.id)
    }
    pub fn rebuild(&mut self, lib: &Library, keep: Option<Id>) {
        let songs = lib.songs();
        self.normalized = songs
            .iter()
            .map(|s| {
                let name = s.path.file_name().unwrap_or_default().to_string_lossy();
                let mut words = format!("{} {name}", s.title);
                for tag in lib.tags(s.id) {
                    words.push(' ');
                    words.push_str(tag);
                }
                words.to_lowercase()
            })
            .collect();
        self.order = (0..songs.len()).collect();
        self.order
            .sort_by_cached_key(|&i| songs[i].title.to_lowercase());
        self.filter(lib, keep)
    }
    pub fn filter(&mut self, lib: &Library, keep: Option<Id>) {
        let words = self.query.to_lowercase();
        let terms: Vec<_> = words.split_whitespace().collect();
        let songs = lib.songs();
        let members = self
            .set
            .and_then(|id| lib.sets().iter().find(|s| s.id == id));
        if members.is_none() {
            self.set = None;
        }
        let matches = |&i: &usize| {
            (!self.favorites || songs[i].favorite)
                && (!self.unchecked || !lib.checked(songs[i].id))
                && terms.iter().all(|word| self.normalized[i].contains(word))
        };
        self.rows.clear();
        if self.alphabetical {
            self.rows.extend(
                self.order
                    .iter()
                    .copied()
                    .filter(|&i| members.is_none_or(|set| set.members.contains(&songs[i].id)))
                    .filter(matches),
            );
        } else {
            // The song table stays in ID order. Unmoved rows in the full
            // library already match their slot, so searches can skip a lookup.
            self.rows.extend(
                lib.ordered_ids(self.set)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, id)| {
                        if songs[i].id == id {
                            Some(i)
                        } else {
                            songs.binary_search_by_key(&id, |s| s.id).ok()
                        }
                    })
                    .filter(matches),
            );
        }
        let pos = keep
            .and_then(|id| self.rows.iter().position(|&i| songs[i].id == id))
            .unwrap_or(0);
        self.select(lib, pos, false, false);
    }
    /// Every page of the current selection, in display order, independent of marks.
    pub fn visible_ids(&self, lib: &Library) -> Vec<Id> {
        self.rows.iter().map(|&i| lib.songs()[i].id).collect()
    }
    pub fn reorder(&mut self, lib: &mut Library, down: bool) -> Result<(), String> {
        if self.alphabetical || self.favorites || self.unchecked || !self.query.is_empty() {
            return Err(
                "Для перемещения выключите сортировку по алфавиту и очистите поиск и фильтры."
                    .into(),
            );
        }
        let id = self.unique(lib)?.id;
        if !self.rows.iter().any(|&i| lib.songs()[i].id == id) {
            return Err("Выберите композицию в текущем списке.".into());
        }
        lib.shift_song(self.set, id, down)?;
        self.filter(lib, Some(id));
        Ok(())
    }
    pub fn all_marked(&self) -> bool {
        !self.rows.is_empty() && self.marked.len() == self.rows.len()
    }
    pub fn toggle_all(&mut self, lib: &Library) {
        let clear = self.all_marked();
        self.marked.clear();
        if !clear {
            self.marked
                .extend(self.rows.iter().map(|&i| lib.songs()[i].id));
        }
    }
    pub fn resort(&mut self, lib: &Library) {
        // A range may have been extended backwards. Its anchor and the
        // keyboard cursor are independent, including when neither is marked.
        let current = self.selected(lib);
        let anchor = self.song(lib, self.anchor).map(|s| s.id);
        let marked = std::mem::take(&mut self.marked);
        self.alphabetical = !self.alphabetical;
        self.filter(lib, current);
        self.anchor = anchor
            .and_then(|id| self.rows.iter().position(|&i| lib.songs()[i].id == id))
            .unwrap_or(self.current);
        self.marked = marked;
    }
    pub fn reset_filters(&mut self, lib: &Library) {
        let current = self.selected(lib);
        self.query.clear();
        self.favorites = false;
        self.unchecked = false;
        self.set = None;
        self.filter(lib, current);
    }
    pub fn select(&mut self, lib: &Library, i: usize, toggle: bool, range: bool) {
        self.follow_cursor();
        if self.rows.is_empty() {
            self.current = 0;
            self.anchor = 0;
            self.marked.clear();
            return;
        }
        self.current = i.min(self.rows.len() - 1);
        if !toggle {
            self.marked.clear()
        }
        if range {
            for &index in &self.rows[self.anchor.min(self.current)..=self.anchor.max(self.current)]
            {
                self.marked.insert(lib.songs()[index].id);
            }
        } else {
            self.anchor = self.current;
            let id = lib.songs()[self.rows[self.current]].id;
            if !toggle || !self.marked.remove(&id) {
                self.marked.insert(id);
            }
        }
    }
    pub fn marked_songs<'a>(&self, lib: &'a Library) -> Vec<&'a Song> {
        self.rows
            .iter()
            .map(|&i| &lib.songs()[i])
            .filter(|s| self.marked.contains(&s.id))
            .collect()
    }
    pub fn ids(&self) -> Vec<Id> {
        self.marked.iter().copied().collect()
    }
    pub fn unique<'a>(&self, lib: &'a Library) -> Result<&'a Song, &'static str> {
        if self.marked.len() != 1 {
            return Err("Выберите одну композицию");
        }
        lib.songs()
            .iter()
            .find(|s| self.marked.contains(&s.id))
            .ok_or("Выберите композицию")
    }
}

#[cfg(test)]
mod tests;
