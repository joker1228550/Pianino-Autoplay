//! Search and alphabetical sorting never change manual order. An explicit
//! move applies only to the full library or the current named collection.
//! Keep the current song attached to its ID while searching or sorting.
use crate::library::{Id, Library, Song};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    set: Option<Id>,
    alphabetical: bool,
}

/// The exact displayed result approved for removal. A collection limits
/// membership changes; it never expands a filtered result to hidden songs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClearPlan {
    set: Option<Id>,
    ids: Vec<Id>,
    library: PathBuf,
    revision: Option<[u8; 32]>,
    complete_scope: bool,
}

impl ClearPlan {
    pub(crate) fn len(&self) -> usize {
        self.ids.len()
    }

    pub(crate) fn description(&self) -> String {
        let count = self.len();
        if self.set.is_some() {
            format!(
                "Исключить из подборки показанные записи ({count})? Скрытые записи, библиотека и файлы сохранятся. Доступна отмена."
            )
        } else if self.complete_scope {
            format!("Очистить всю библиотеку ({count})? Файлы останутся на диске. Доступна отмена.")
        } else {
            format!(
                "Убрать из библиотеки показанные записи ({count})? Остальные записи и файлы сохранятся. Доступна отмена."
            )
        }
    }

    pub(crate) fn apply(&self, lib: &mut Library) -> Result<(), String> {
        let (path, revision) = lib.view_stamp();
        if path != self.library || revision != self.revision {
            return Err(
                "Библиотека изменилась. Проверьте показанный список и подтвердите его заново."
                    .into(),
            );
        }
        lib.verify_current()?;
        if let Some(id) = self.set {
            lib.exclude(id, &self.ids)
        } else {
            lib.remove(&self.ids)
        }
    }
}

/// Exact case-insensitive AND substring matching for both library views.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SearchTerms(Vec<String>);

impl SearchTerms {
    fn new(query: &str) -> Self {
        let mut terms: Vec<_> = query
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        terms.sort_unstable();
        terms.dedup();
        Self(terms)
    }

    fn matches(&self, normalized: &str) -> bool {
        self.0.iter().all(|term| normalized.contains(term))
    }

    fn refines(&self, previous: &Self) -> bool {
        // Every old substring must be implied by at least one new one.
        // Backspacing or changing a term may broaden the search instead.
        previous
            .0
            .iter()
            .all(|old| self.0.iter().any(|new| new.contains(old)))
    }
}

/// The compact studio has title-only search and its own manual order.
/// Keep those semantics, but reuse the exact term/refinement policy of
/// the full collection. The internal indices never escape the owner.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(crate) struct CompactTitleIndex {
    titles: Vec<(Id, String)>,
    matched: Vec<usize>,
    previous: Option<SearchTerms>,
}

#[cfg(any(windows, test))]
impl CompactTitleIndex {
    pub(crate) fn reset(&mut self, titles: Vec<(Id, String)>) {
        self.titles = titles;
        self.matched.clear();
        self.previous = None;
    }

    /// Return false for an equivalent query on the same library revision.
    /// The caller can then retain both its row vector and reverse row map.
    pub(crate) fn filter(&mut self, query: &str, rows: &mut Vec<Id>) -> bool {
        let terms = SearchTerms::new(query);
        if self.previous.as_ref() == Some(&terms) {
            return false;
        }
        let titles = &self.titles;
        if self.previous.as_ref().is_some_and(|old| terms.refines(old)) {
            self.matched.retain(|&i| terms.matches(&titles[i].1));
        } else {
            self.matched.clear();
            self.matched.extend(
                titles
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, title))| terms.matches(title))
                    .map(|(i, _)| i),
            );
        }
        rows.clear();
        rows.extend(self.matched.iter().map(|&i| titles[i].0));
        self.previous = Some(terms);
        true
    }
}

#[derive(Clone, Debug)]
struct FilterKey {
    scope: Scope,
    favorites: bool,
    unchecked: bool,
    terms: SearchTerms,
}

impl FilterKey {
    fn refines(&self, previous: &Self) -> bool {
        self.scope == previous.scope
            && (!previous.favorites || self.favorites)
            && (!previous.unchecked || self.unchecked)
            && self.terms.refines(&previous.terms)
    }
}

#[derive(Default)]
struct SearchIndex {
    stamp: Option<(PathBuf, Option<[u8; 32]>)>,
    normalized: Vec<String>,
    alphabetical: Vec<usize>,
    flags: Vec<(bool, bool)>,
    scope: Option<Scope>,
    ordered: Vec<usize>,
    previous: Option<FilterKey>,
}

impl SearchIndex {
    fn refresh(&mut self, lib: &Library) {
        let (path, revision) = lib.view_stamp();
        if self
            .stamp
            .as_ref()
            .is_some_and(|(old, hash)| old.as_path() == path && *hash == revision)
        {
            return;
        }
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
        self.alphabetical = (0..songs.len()).collect();
        self.alphabetical
            .sort_by_cached_key(|&i| songs[i].title.to_lowercase());
        self.flags = songs
            .iter()
            .map(|s| (s.favorite, lib.checked(s.id)))
            .collect();
        self.stamp = Some((path.to_owned(), revision));
        self.scope = None;
        self.ordered.clear();
        self.previous = None;
    }

    fn order(&mut self, lib: &Library, scope: &Scope) {
        if self.scope.as_ref() == Some(scope) {
            return;
        }
        self.ordered.clear();
        if scope.alphabetical {
            let members = scope
                .set
                .and_then(|id| lib.sets().iter().find(|s| s.id == id));
            self.ordered.extend(
                self.alphabetical.iter().copied().filter(|&i| {
                    members.is_none_or(|set| set.members.contains(&lib.songs()[i].id))
                }),
            );
        } else {
            lib.for_each_ordered_row(scope.set, |i| self.ordered.push(i));
        }
        self.scope = Some(scope.clone());
        self.previous = None;
    }

    fn filter(&mut self, lib: &Library, key: FilterKey, rows: &mut Vec<usize>) {
        self.refresh(lib);
        self.order(lib, &key.scope);
        let matches = |&i: &usize| {
            let (favorite, checked) = self.flags[i];
            (!key.favorites || favorite)
                && (!key.unchecked || !checked)
                && key.terms.matches(&self.normalized[i])
        };
        if self.previous.as_ref().is_some_and(|old| key.refines(old)) {
            rows.retain(matches);
        } else {
            rows.clear();
            rows.extend(self.ordered.iter().copied().filter(matches));
        }
        self.previous = Some(key);
    }
}

// Exact semantic authority used by UIA for destructive batch commands.
// Preserve the old concatenated little-endian byte hash without allocating
// an ID vector and a second byte vector on every semantic publication.
#[cfg(any(windows, test))]
pub(crate) fn digest_ids(ids: impl IntoIterator<Item = Id>) -> [u8; 32] {
    use pianino_midi::project_file::Sha256;

    let mut hash = Sha256::new();
    let mut block = [0u8; 64];
    let mut used = 0;
    for id in ids {
        block[used..used + 8].copy_from_slice(&id.to_le_bytes());
        used += 8;
        if used == block.len() {
            hash.update(&block).expect("bounded library IDs");
            used = 0;
        }
    }
    hash.update(&block[..used]).expect("bounded library IDs");
    hash.finish()
}

#[derive(Default)]
pub struct View {
    pub query: String,
    pub favorites: bool,
    pub unchecked: bool,
    pub set: Option<Id>,
    pub alphabetical: bool,
    marked: BTreeSet<Id>,
    pub current: usize,
    rows: Vec<usize>,
    #[cfg(any(windows, test))]
    marked_authority: std::cell::Cell<Option<[u8; 32]>>,
    #[cfg(any(windows, test))]
    visible_authority: std::cell::Cell<Option<[u8; 32]>>,
    /// A temporary viewport is anchored to the keyboard cursor. A direct
    /// navigation change therefore resumes the existing page-follow behavior.
    viewport: Option<(usize, usize)>,
    anchor: usize,
    search: SearchIndex,
}
impl View {
    #[cfg(any(windows, test))]
    pub(crate) fn rows(&self) -> &[usize] {
        &self.rows
    }

    #[cfg(any(windows, test))]
    pub(crate) fn marked(&self) -> &BTreeSet<Id> {
        &self.marked
    }

    #[cfg(any(windows, test))]
    pub(crate) fn set_mark(&mut self, id: Id, selected: bool) {
        let changed = if selected {
            self.marked.insert(id)
        } else {
            self.marked.remove(&id)
        };
        if changed {
            self.marked_authority.set(None);
        }
    }

    #[cfg(any(windows, test))]
    pub(crate) fn selected_digest(&self) -> [u8; 32] {
        if let Some(digest) = self.marked_authority.get() {
            return digest;
        }
        let digest = digest_ids(self.marked.iter().copied());
        self.marked_authority.set(Some(digest));
        digest
    }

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
        // A failed writer or unchanged snapshot need not lowercase and sort
        // the whole library again. Successful edits automatically invalidate
        // the index, including metadata, removal, undo and manual order.
        self.filter(lib, keep);
    }
    /// Metadata can reorder or filter rows, but it does not replace the user's
    /// group with the first edited song. Retain every still-visible mark and
    /// the independent cursor/anchor by stable library ID.
    pub fn metadata_saved(&mut self, lib: &Library) {
        let current = self.selected(lib);
        let anchor = self.song(lib, self.anchor).map(|song| song.id);
        let viewport = self.viewport.map(|(_, first)| first);
        let marked = std::mem::take(&mut self.marked);
        self.filter(lib, current);
        self.anchor = anchor
            .and_then(|id| self.rows.iter().position(|&row| lib.songs()[row].id == id))
            .unwrap_or(self.current);
        let visible: BTreeSet<_> = self.rows.iter().map(|&row| lib.songs()[row].id).collect();
        self.marked = marked
            .into_iter()
            .filter(|id| visible.contains(id))
            .collect();
        self.viewport = viewport.map(|first| (self.current, first));
        #[cfg(any(windows, test))]
        self.marked_authority.set(None);
    }
    pub fn filter(&mut self, lib: &Library, keep: Option<Id>) {
        if self
            .set
            .is_some_and(|id| !lib.sets().iter().any(|s| s.id == id))
        {
            self.set = None;
        }
        let key = FilterKey {
            scope: Scope {
                set: self.set,
                alphabetical: self.alphabetical,
            },
            favorites: self.favorites,
            unchecked: self.unchecked,
            terms: SearchTerms::new(&self.query),
        };
        self.search.filter(lib, key, &mut self.rows);
        #[cfg(any(windows, test))]
        self.visible_authority.set(None);
        let songs = lib.songs();
        let pos = keep
            .and_then(|id| self.rows.iter().position(|&i| songs[i].id == id))
            .unwrap_or(0);
        self.select(lib, pos, false, false);
    }
    /// Every page of the current selection, in display order, independent of marks.
    pub fn visible_ids(&self, lib: &Library) -> Vec<Id> {
        self.rows.iter().map(|&i| lib.songs()[i].id).collect()
    }
    #[cfg(any(windows, test))]
    pub(crate) fn clear_plan(&self, lib: &Library) -> Result<ClearPlan, String> {
        if !self.snapshot_current(lib) {
            return Err("Библиотека изменилась. Обновите показанный список перед очисткой.".into());
        }
        let ids = self.visible_ids(lib);
        if ids.is_empty() {
            return Err("Показанный список уже пуст.".into());
        }
        let (path, revision) = lib.view_stamp();
        Ok(ClearPlan {
            set: self.set,
            complete_scope: ids.len() == lib.songs().len(),
            ids,
            library: path.to_path_buf(),
            revision,
        })
    }
    #[cfg(any(windows, test))]
    pub(crate) fn snapshot_current(&self, lib: &Library) -> bool {
        let (path, revision) = lib.view_stamp();
        self.search
            .stamp
            .as_ref()
            .is_some_and(|(old, hash)| old.as_path() == path && *hash == revision)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn visible_digest(&self, lib: &Library) -> Option<[u8; 32]> {
        // Positional rows belong to one exact library revision. Even an
        // equally sized replacement may assign those positions other IDs.
        // A shortened replacement could make an index out of bounds.
        // Never synthesize command authority until the view is rebuilt.
        if !self.snapshot_current(lib) {
            self.visible_authority.set(None);
            return None;
        }
        if let Some(digest) = self.visible_authority.get() {
            return Some(digest);
        }
        let digest = digest_ids(self.rows.iter().map(|&i| lib.songs()[i].id));
        self.visible_authority.set(Some(digest));
        Some(digest)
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
        #[cfg(any(windows, test))]
        self.marked_authority.set(None);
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
        #[cfg(any(windows, test))]
        self.marked_authority.set(None);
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
        #[cfg(any(windows, test))]
        self.marked_authority.set(None);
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
        self.marked
            .first()
            .and_then(|&id| lib.live_song(id))
            .ok_or("Выберите композицию")
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod semantic_digest_tests {
    use super::*;
    use pianino_midi::project_file::sha256;

    #[test]
    fn streamed_semantic_digest_is_exact_at_all_block_boundaries_and_library_limit() {
        for len in [0, 1, 7, 8, 9, 15, 16, 17, 9999, 10000] {
            let ids: Vec<Id> = (0..len).map(|i| u64::MAX.wrapping_sub(i * 65539)).collect();
            for order in [ids.clone(), ids.into_iter().rev().collect()] {
                let bytes: Vec<_> = order.iter().flat_map(|id| id.to_le_bytes()).collect();
                assert_eq!(digest_ids(order), sha256(&bytes));
            }
        }
        assert_ne!(digest_ids([1, 2, 3]), digest_ids([3, 2, 1]));
    }
}
