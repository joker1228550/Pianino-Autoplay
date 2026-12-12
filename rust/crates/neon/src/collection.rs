//! The visible order and group selection never reorder the stored collection.
//! Keep the current song attached to its ID while searching or sorting.
use crate::library::{Id, Library, Song};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct View {
    pub query: String,
    pub favorites: bool,
    pub alphabetical: bool,
    pub marked: BTreeSet<Id>,
    pub current: usize,
    pub rows: Vec<usize>,
    anchor: usize,
    normalized: Vec<String>,
    order: Vec<usize>,
}
impl View {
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
                format!("{} {name}", s.title).to_lowercase()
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
        self.rows.clear();
        self.rows.extend(
            (0..songs.len())
                .map(|pos| {
                    if self.alphabetical {
                        self.order[pos]
                    } else {
                        pos
                    }
                })
                .filter(|&i| {
                    (!self.favorites || songs[i].favorite)
                        && terms.iter().all(|word| self.normalized[i].contains(word))
                }),
        );
        let pos = keep
            .and_then(|id| self.rows.iter().position(|&i| songs[i].id == id))
            .unwrap_or(0);
        self.select(lib, pos, false, false);
    }
    pub fn select(&mut self, lib: &Library, i: usize, toggle: bool, range: bool) {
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
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn filter_sort_and_group_actions_track_ids_and_clear_hidden_targets() {
        let dir = std::env::temp_dir().join(format!("pn-view-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut lib = Library::open(dir.clone()).unwrap();
        let files = ["Янтарь 🎹", "Альт", "Бас", "Голос"]
            .into_iter()
            .enumerate()
            .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
            .collect();
        lib.add(files).unwrap();
        let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
        let mut v = View::default();
        v.rebuild(&lib, None);
        v.alphabetical = true;
        v.filter(&lib, Some(ids[0]));
        assert_eq!(v.current, 3);
        v.select(&lib, 1, false, true);
        assert_eq!(v.marked.len(), 3);
        assert!(!v.marked.contains(&ids[1]));
        v.query = "🎹 ЯНТ".into();
        v.filter(&lib, None);
        assert_eq!(v.ids(), [ids[0]]);
        lib.favorite(&v.ids(), true).unwrap();
        v.favorites = true;
        v.query.clear();
        v.rebuild(&lib, None);
        assert_eq!(v.rows.len(), 1);
        v.query = "Другое".into();
        v.filter(&lib, None);
        assert!(v.marked.is_empty() && v.unique(&lib).is_err());
        v.query.clear();
        v.favorites = false;
        v.alphabetical = false;
        v.filter(&lib, None);
        assert_eq!(v.rows, [0, 1, 2, 3]);
        v.select(&lib, 1, true, false);
        v.select(&lib, 0, true, false);
        assert_eq!(v.unique(&lib).unwrap().id, ids[1]);
        fs::remove_dir_all(dir).unwrap();
    }
}
