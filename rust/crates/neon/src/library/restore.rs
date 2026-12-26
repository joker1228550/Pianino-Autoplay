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
        self.live_song(id).or_else(|| {
            self.index
                .removed
                .binary_search_by_key(&id, |s| s.id)
                .ok()
                .map(|row| &self.index.removed[row])
        })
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
        let mut additions = Vec::new();
        let known = self.known_songs(entries.len());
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
            let digest = pianino_midi::project_file::sha256_reader(&entry.bytes[..], cancel)
                .map_err(|_| "Восстановление отменено.")?;
            if !seen.insert(digest) {
                return Err(DUPLICATE.into());
            }
            let same = known.song(&digest);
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
            if position.is_err() && next.songs.len() + additions.len() == LIMIT {
                return Err(FULL.into());
            }
            let write = if let Some(old) = old {
                if source_matches_cancellable(old, cancel)? {
                    false
                } else if matches!(
                    fs::symlink_metadata(&old.path),
                    Err(e) if e.kind() == io::ErrorKind::NotFound
                ) {
                    if self.bundled(old) {
                        return Err(BUNDLED.into());
                    }
                    true
                } else {
                    return Err(OLD_SOURCE.into());
                }
            } else {
                true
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
                Err(_) => additions.push(song),
            }
        }
        let added = additions.len();
        if added != 0 {
            // Validate each original identity in caller order, but merge
            // new and restored rows only once. Assigned IDs are unique.
            next.removed.retain(|s| !assigned.contains(&s.id));
            next.songs.append(&mut additions);
            next.songs.sort_unstable_by_key(|s| s.id);
        }
        next.encode(self.directory())?;
        self.verify_current()?;
        check(cancel)?;
        // The original index remains immutable throughout this transaction.
        // Reserve its live/removed paths once instead of once per file.
        // Distinct assigned IDs and exclusive create_new still prevent
        // newly created paths from overwriting anything.
        let reserved = plans
            .iter()
            .any(|(_, write, _)| *write)
            .then(|| self.snapshot_paths())
            .transpose()?;
        let mut created = Vec::new();
        let result = (|| {
            for (id, write, bytes) in plans {
                check(cancel)?;
                if write {
                    let row = next
                        .songs
                        .binary_search_by_key(&id, |s| s.id)
                        .map_err(|_| CONFLICT)?;
                    let song = &mut next.songs[row];
                    song.path = self.store_snapshot_with_paths(
                        id,
                        bytes,
                        reserved.as_ref().ok_or(CONFLICT)?,
                        Some(cancel),
                    )?;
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
            let complete =
                self.rollback_unclaimed(created.iter().map(|song| song.path.as_path()), || {
                    let mut complete = true;
                    for song in &created {
                        // Rollback deliberately ignores the cancellation that
                        // caused it, but never removes a changed replacement.
                        if !source_matches(song) || fs::remove_file(&song.path).is_err() {
                            complete = false;
                        }
                    }
                    complete
                });
            return if !complete {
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
