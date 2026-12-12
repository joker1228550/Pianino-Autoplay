//! The visible order and group selection never reorder the stored collection.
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
                        && (!self.unchecked || !lib.checked(songs[i].id))
                        && members.is_none_or(|set| set.members.contains(&songs[i].id))
                        && terms.iter().all(|word| self.normalized[i].contains(word))
                }),
        );
        let pos = keep
            .and_then(|id| self.rows.iter().position(|&i| songs[i].id == id))
            .unwrap_or(0);
        self.select(lib, pos, false, false);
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
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn sort_retains_reverse_range_and_all_is_limited_to_visible_rows() {
        let dir = std::env::temp_dir().join(format!("pn-view-sort-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut lib = Library::open(dir.clone()).unwrap();
        let mut v = View::default();
        v.rebuild(&lib, None);
        v.toggle_all(&lib);
        v.resort(&lib);
        v.reset_filters(&lib);
        assert!(!v.all_marked() && v.ids().is_empty() && v.selected(&lib).is_none());
        v.resort(&lib);
        lib.add(
            ["Я 🎹", "Б 🎹", "Г 🎹", "А 🎹", "Д 🎹", "В"]
                .into_iter()
                .enumerate()
                .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
                .collect(),
        )
        .unwrap();
        let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
        lib.favorite(&[ids[0], ids[1], ids[2], ids[3], ids[5]], true)
            .unwrap();
        v.favorites = true;
        v.query = "🎹".into();
        v.rebuild(&lib, Some(ids[3]));
        v.select(&lib, 1, false, true);
        assert_eq!(v.ids(), ids[1..=3]);
        v.resort(&lib);
        assert_eq!(v.rows, [3, 1, 2, 0]);
        assert_eq!(v.ids(), ids[1..=3]);
        assert_eq!((v.anchor, v.current), (0, 1));
        v.select(&lib, 3, false, true);
        v.resort(&lib);
        assert_eq!((v.anchor, v.current), (3, 0));
        assert_eq!(v.selected(&lib), Some(ids[0]));
        assert!(v.all_marked());
        v.resort(&lib);
        v.select(&lib, 2, false, true);
        assert_eq!(v.ids(), ids[1..=3]);
        v.toggle_all(&lib);
        assert!(v.all_marked());
        assert_eq!(v.ids(), ids[..4]);
        v.toggle_all(&lib);
        v.resort(&lib);
        assert!(v.ids().is_empty() && !v.all_marked());
        assert_eq!(v.selected(&lib), Some(ids[2]));
        v.resort(&lib);
        v.toggle_all(&lib);
        v.reset_filters(&lib);
        assert!(v.query.is_empty() && !v.favorites && v.alphabetical);
        assert_eq!(v.rows, [3, 1, 5, 2, 4, 0]);
        assert_eq!(v.ids(), [ids[2]]);
        assert_eq!((v.current, v.anchor), (3, 3));
        v.query = "нет совпадений".into();
        v.filter(&lib, None);
        v.toggle_all(&lib);
        assert!(!v.all_marked());
        v.reset_filters(&lib);
        assert_eq!(v.ids(), [ids[3]]);
        fs::remove_dir_all(dir).unwrap();
    }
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

    #[test]
    fn metadata_selection_follows_visible_order_and_reapplies_all_filters() {
        let dir = std::env::temp_dir().join(format!("pn-view-details-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add(
            ["Январь", "Июнь", "Май", "Март"]
                .into_iter()
                .enumerate()
                .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
                .collect(),
        )
        .unwrap();
        let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
        lib.edit_tags(&ids, "Концерт, Полночь", crate::library::TagEdit::Add)
            .unwrap();
        lib.verify(&ids[1..2], true).unwrap();
        lib.favorite(&ids[..3], true).unwrap();
        let mut v = View {
            query: "ПОЛНОЧЬ Концерт mid".into(),
            favorites: true,
            unchecked: true,
            ..View::default()
        };
        v.rebuild(&lib, None);
        v.resort(&lib);
        v.toggle_all(&lib);
        let order: Vec<_> = v.marked_songs(&lib).iter().map(|s| s.id).collect();
        assert_eq!(order, [ids[2], ids[0]]);
        lib.rename_group(&order, "Вальс").unwrap();
        v.rebuild(&lib, Some(ids[0]));
        assert_eq!(v.current, 1);
        assert_eq!(v.song(&lib, 0).unwrap().title, "Вальс 01");
        lib.verify(&order, true).unwrap();
        v.rebuild(&lib, Some(ids[0]));
        assert!(v.rows.is_empty() && v.marked.is_empty());
        v.reset_filters(&lib);
        assert!(!v.unchecked && v.rows.len() == 4 && v.marked.len() == 1);
        v.query = "02 январь концерт".into();
        v.filter(&lib, None);
        assert_eq!(v.ids(), [ids[0]]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn active_set_intersects_tags_favorites_review_and_keeps_hidden_rows_out() {
        let dir = std::env::temp_dir().join(format!("pn-view-sets-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add(
            ["Я", "А", "Б", "Ж", "К", "М"]
                .into_iter()
                .enumerate()
                .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
                .collect(),
        )
        .unwrap();
        let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
        let set = lib.create_set("Концерт", &ids[..5]).unwrap();
        lib.edit_tags(
            &[ids[0], ids[1], ids[2], ids[3], ids[5]],
            "Сцена",
            crate::library::TagEdit::Add,
        )
        .unwrap();
        lib.favorite(&[ids[0], ids[1], ids[2], ids[4], ids[5]], true)
            .unwrap();
        lib.verify(&[ids[2]], true).unwrap();
        let mut v = View {
            query: "СЦЕНА".into(),
            favorites: true,
            unchecked: true,
            set: Some(set),
            ..View::default()
        };
        v.rebuild(&lib, None);
        v.toggle_all(&lib);
        v.resort(&lib);
        assert_eq!(v.rows, [1, 0]);
        assert_eq!(v.ids(), ids[..2]);
        lib.exclude(set, &v.ids()).unwrap();
        v.filter(&lib, None);
        assert!(v.rows.is_empty() && v.ids().is_empty());
        assert_eq!(v.set, Some(set));
        lib.undo_exclude().unwrap();
        v.filter(&lib, Some(ids[0]));
        assert_eq!(v.rows, [1, 0]);
        assert_eq!(v.ids(), [ids[0]]);
        lib.delete_set(set).unwrap();
        v.filter(&lib, Some(ids[0]));
        assert_eq!(v.set, None);
        assert_eq!(v.rows, [1, 5, 0]);
        assert_eq!(v.ids(), [ids[0]]);
        v.reset_filters(&lib);
        assert_eq!(v.rows.len(), 6);
        assert!(v.alphabetical);
        fs::remove_dir_all(dir).unwrap();
    }
}
