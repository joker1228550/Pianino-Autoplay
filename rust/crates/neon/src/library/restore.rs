//! Explicit restoration of already validated project snapshots. The ordinary
//! digest uniqueness rules and on-disk index format remain unchanged.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) struct Entry {
    pub bytes: Vec<u8>,
    pub title: String,
    pub favorite: bool,
    pub checked: bool,
    pub tags: Vec<String>,
    /// A durable restoration receipt may retain an ID after its undo group
    /// expires. It must still be below next and must never replace another song.
    pub identity: Option<(Id, Digest)>,
}

pub(crate) struct Restored {
    pub ids: Vec<Id>,
    pub added: usize,
    pub existing: usize,
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("Восстановление отменено.".into())
    } else {
        Ok(())
    }
}

impl Library {
    pub(crate) fn retained_song(&self, id: Id) -> Option<&Song> {
        self.index
            .songs
            .iter()
            .chain(&self.index.removed)
            .find(|s| s.id == id)
    }

    pub(crate) fn snapshot_by_digest(&self, hash: &Digest) -> Option<&Song> {
        self.index
            .songs
            .iter()
            .chain(&self.index.removed)
            .find(|s| &s.digest == hash)
    }

    /// A whole displayed selection has one atomic index publication. All
    /// project files are exclusive, immutable additions before that commit.
    /// Existing exact rows retain the user's later title/favorite/tag edits.
    pub(crate) fn restore_snapshots(
        &mut self,
        entries: &[Entry],
        cancel: &AtomicBool,
    ) -> Result<Restored, String> {
        check(cancel)?;
        self.verify_current()?;
        if entries.is_empty() || entries.len() > LIMIT {
            return Err(FULL.into());
        }
        let mut next = self.index.clone();
        let mut ids = Vec::with_capacity(entries.len());
        let mut plans = Vec::with_capacity(entries.len());
        let mut seen = HashSet::new();
        let mut assigned = HashSet::new();
        let mut added = 0;
        for entry in entries {
            check(cancel)?;
            if entry.bytes.len() > pianino_midi::project_file::writing::MAX_BYTES
                || !pianino_midi::project_file::is_project(&entry.bytes)
                || !valid_title(&entry.title)
                || parse_tags(&entry.tags.join(","))? != entry.tags
            {
                return Err(
                    "Метаданные сохранённой записи требуют отдельного согласования.".into(),
                );
            }
            let digest = sha256(&entry.bytes);
            if !seen.insert(digest) {
                return Err(DUPLICATE.into());
            }
            let same = self.snapshot_by_digest(&digest);
            let old = if let Some((id, expected)) = entry.identity {
                if expected != digest
                    || id == 0
                    || id >= next.next
                    || same.is_some_and(|song| song.id != id)
                {
                    return Err(CONFLICT.into());
                }
                let known = self.retained_song(id);
                if known.is_some_and(|song| song.digest != digest) {
                    return Err(CHANGED.into());
                }
                known
            } else {
                same
            };
            let mut song = if let Some(old) = old {
                old.clone()
            } else {
                let id = if let Some((id, _)) = entry.identity {
                    id
                } else {
                    let id = next.next;
                    next.next = id.checked_add(1).ok_or(FULL)?;
                    id
                };
                if entry.checked || !entry.tags.is_empty() {
                    next.details.insert(
                        id,
                        Details {
                            checked: entry.checked,
                            tags: entry.tags.clone(),
                        },
                    );
                }
                Song {
                    id,
                    title: entry.title.clone(),
                    favorite: entry.favorite,
                    path: PathBuf::new(),
                    digest,
                }
            };
            let position = next.songs.binary_search_by_key(&song.id, |s| s.id);
            if !assigned.insert(song.id) {
                return Err(CONFLICT.into());
            }
            if position.is_err() && next.songs.len() == LIMIT {
                return Err(FULL.into());
            }
            let write = match old {
                Some(old) if source_matches(old) => false,
                Some(old) if matches!(fs::symlink_metadata(&old.path), Err(e) if e.kind() == io::ErrorKind::NotFound) =>
                {
                    if self.bundled(old) {
                        return Err(BUNDLED.into());
                    }
                    true
                }
                Some(_) => return Err(OLD_SOURCE.into()),
                None => true,
            };
            if write {
                // The real path is supplied after every row passes preflight.
                song.path = self
                    .directory()
                    .join(format!("pn-song-{}-0-0.pianino", song.id));
            }
            ids.push(song.id);
            plans.push((song.id, write, &entry.bytes));
            match position {
                Ok(i) => next.songs[i] = song,
                Err(i) => {
                    next.removed.retain(|s| s.id != song.id);
                    next.songs.insert(i, song);
                    added += 1;
                }
            }
        }
        next.encode(self.directory())?;
        self.verify_current()?;
        check(cancel)?;
        let mut created = Vec::new();
        let result = (|| {
            for (id, write, bytes) in plans {
                check(cancel)?;
                if write {
                    let path = self.store_snapshot(id, bytes)?;
                    let song = next.songs.iter_mut().find(|s| s.id == id).ok_or(CONFLICT)?;
                    song.path = path;
                    created.push(song.clone());
                }
            }
            check(cancel)?;
            let mut paths = HashSet::new();
            for song in &next.songs {
                if !paths.insert(path_key(&song.path)?) {
                    return Err(CHANGED.into());
                }
            }
            self.commit(next)
        })();
        if let Err(reason) = result {
            let mut incomplete = false;
            for song in created {
                if source_matches(&song) && fs::remove_file(&song.path).is_err() {
                    incomplete = true;
                }
            }
            return if incomplete {
                Err(format!(
                    "{reason} Созданные копии проекта не удалось убрать полностью; индекс не изменён."
                ))
            } else {
                Err(reason)
            };
        }
        Ok(Restored {
            ids,
            added,
            existing: entries.len() - added,
        })
    }
}
