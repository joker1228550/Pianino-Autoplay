//! Local music index. Paths and titles are metadata, never an identity.
//! The caller validates selected files and hashes the exact bytes it opened.
//! Opening the index never follows any song path or launches playback.
//! IDs increase in insertion order and are not recycled after deletion.
//! One removal group survives restart. Explicitly adding a removed digest
//! restores that entry's identity and leaves the rest available to undo.
use crate::queue::transaction::Scope;
use pianino_midi::project_file::{Sha256, sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[path = "library/metadata.rs"]
mod metadata;
#[allow(dead_code)]
#[path = "library/migration.rs"]
pub(crate) mod migration;
#[path = "library/restore.rs"]
pub(crate) mod restore;
pub type MetadataDraft = metadata::MetadataDraft;

#[cfg(test)]
#[path = "library/tests.rs"]
mod tests;

pub type Id = u64;
pub(crate) const WRITE_BUSY: &str =
    "В папке есть незавершённая запись music.pnlib.writing. Индекс не изменён.";
type Digest = [u8; 32];

const MAGIC: &[u8; 8] = b"PNMUSIC1";
const ANNOTATED: &[u8; 8] = b"PNMUSIC2";
const WITH_SETS: &[u8; 8] = b"PNMUSIC3";
const ORDERED: &[u8; 8] = b"PNMUSIC4";
const PORTABLE: &[u8; 8] = b"PNMUSIC5";
const SET_LIMIT: usize = 256;
const LINK_LIMIT: usize = 100_000;
const NO_SET: &str = "Выберите существующую подборку.";
const SET_FULL: &str = "Можно создать до 256 подборок.";
const LINK_FULL: &str = "В подборках суммарно помещается до 100 000 записей.";
const TAG_LIMIT: usize = 16;
const TAG_CHARS: usize = 32;
const BAD_TAG: &str =
    "До 16 тегов на композицию, в каждом до 32 символов. Разделяйте теги запятыми.";
const LIMIT: usize = 10_000;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_TITLE: usize = 1024;
const BAD: &str = "Индекс «Моя музыка» повреждён или имеет неизвестную версию.";
const ACCESS: &str = "Проверьте доступ к папке «Моя музыка» и свободное место.";
const CONFLICT: &str = "Библиотека изменилась. Закройте и снова откройте «Моя музыка».";
const FULL: &str = "В библиотеке помещается до 10 000 композиций. Уменьшите группу.";
const SIZE: &str = "Индекс превышает 32 МиБ. Уменьшите группу или сократите пути.";
const UNKNOWN: &str = "Выберите существующие записи библиотеки.";
const CHANGED: &str =
    "Содержимое файла изменилось. Откройте его отдельно и подтвердите обновление.";
const DUPLICATE: &str = "Эта версия уже есть в библиотеке или в группе для восстановления.";
const INVALID_PATH: &str = "Выберите локальный файл музыки с полным путём.";
const BUNDLED: &str = "Путь записи из ZIP связан со сведениями, обложкой и оригиналом MIDI. Чтобы не потерять их, сохраните отдельную копию проекта.";
const OLD_SOURCE: &str = "Исходный файл изменился или недоступен. Восстановите связь с прежней версией или откройте изменённый файл заново.";
const MERGE_CANCELLED: &str = "Проверка библиотеки отменена.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub id: Id,
    pub title: String,
    pub path: PathBuf,
    pub favorite: bool,
    pub digest: Digest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    pub id: Id,
    pub title: String,
    /// Includes temporarily removed songs. Intersect with songs() for display.
    pub members: BTreeSet<Id>,
}

// Record only the destination links created by this move. Pre-existing
// membership must survive undo, as must all unrelated edits.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Exclusion {
    from: Id,
    to: Option<Id>,
    removed: BTreeSet<Id>,
    added: BTreeSet<Id>,
}

fn valid_set_title(s: &str) -> bool {
    valid_title(s) && s == s.trim() && s.chars().count() <= 64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagEdit {
    Add,
    Remove,
    Replace,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Details {
    checked: bool,
    tags: Vec<String>,
}

fn valid_tag(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && !s.contains(',')
        && s.chars().take(TAG_CHARS + 1).count() <= TAG_CHARS
        && !s.chars().any(char::is_control)
}

// Compare Unicode text without regard to case. Keep the first spelling
// and the user's order for display. Commas are separators, never tag data.
fn parse_tags(text: &str) -> Result<Vec<String>, &'static str> {
    let mut keys = HashSet::new();
    let mut out = Vec::new();
    for tag in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !valid_tag(tag) {
            return Err(BAD_TAG);
        }
        if keys.insert(tag.to_lowercase()) {
            if keys.len() > TAG_LIMIT {
                return Err(BAD_TAG);
            }
            out.push(tag.into());
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Index {
    next: Id,
    songs: Vec<Song>,
    removed: Vec<Song>,
    // Sparse and ordered so the same edits produce byte-identical files.
    details: BTreeMap<Id, Details>,
    next_set: Id,
    sets: Vec<Set>,
    exclusion: Option<Exclusion>,
    // Zero is the library. A missing key means ascending ID, independently
    // for each set. Invisible slots survive both kinds of undo.
    orders: BTreeMap<Id, Vec<Id>>,
}

impl Index {
    fn set_mut(&mut self, id: Id) -> Result<&mut Set, &'static str> {
        self.sets.iter_mut().find(|s| s.id == id).ok_or(NO_SET)
    }

    fn forget_exclusions(&mut self, ids: &HashSet<Id>) {
        if let Some(undo) = &mut self.exclusion {
            undo.removed.retain(|id| !ids.contains(id));
            undo.added.retain(|id| !ids.contains(id));
            if undo.removed.is_empty() {
                self.exclusion = None;
            }
        }
    }

    /// Canonical order of every slot, including the ones temporarily hidden.
    fn slots(&self, owner: Id) -> Option<Vec<Id>> {
        if owner == 0 {
            let mut ids: Vec<_> = self
                .songs
                .iter()
                .chain(&self.removed)
                .map(|s| s.id)
                .collect();
            if !self.removed.is_empty() {
                ids.sort_unstable();
            }
            return Some(ids);
        }
        let set = self.sets.iter().find(|s| s.id == owner)?;
        if let Some(undo) = self.exclusion.as_ref().filter(|u| u.from == owner) {
            return Some(set.members.union(&undo.removed).copied().collect());
        }
        Some(set.members.iter().copied().collect())
    }

    /// Drop expired slots and append new members. Returning to insertion
    /// order removes the override and restores the previous on-disk format.
    fn reconcile_orders(&mut self) {
        for (owner, mut order) in std::mem::take(&mut self.orders) {
            let Some(slots) = self.slots(owner) else {
                continue;
            };
            let mut remaining: HashSet<_> = slots.iter().copied().collect();
            order.retain(|id| remaining.remove(id));
            order.extend(slots.iter().filter(|id| remaining.contains(id)).copied());
            if order != slots {
                self.orders.insert(owner, order);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Library {
    path: PathBuf,
    revision: Option<Digest>,
    index: Index,
}

/// An immutable, short-lived lookup for archive metadata. Small requests
/// keep the original allocation-free scan; large batches index the existing
/// snapshot once. No persistent cache, stale IDs or filesystem access.
pub(crate) struct KnownSongs<'a> {
    library: &'a Library,
    by_digest: Option<HashMap<Digest, Id>>,
}

impl KnownSongs<'_> {
    pub(crate) fn get(&self, digest: Digest) -> Option<Id> {
        match &self.by_digest {
            Some(index) => index.get(&digest).copied(),
            None => self.library.known_song_id(digest),
        }
    }

    pub(crate) fn song(&self, digest: &Digest) -> Option<&Song> {
        match &self.by_digest {
            Some(index) => self.library.retained_song(*index.get(digest)?),
            None => self.library.snapshot_by_digest(digest),
        }
    }
}

/// The importer supplies a fresh local destination and a digest of validated
/// bytes. Neither filenames nor ordinal numbers from the archive are IDs.
#[derive(Clone, Debug)]
pub struct Incoming {
    pub path: PathBuf,
    pub digest: [u8; 32],
    pub title: String,
    pub favorite: bool,
    pub checked: bool,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Membership {
    pub name: String,
    pub rows: Vec<usize>,
}

#[derive(Debug)]
pub struct Merge {
    /// New and restored active songs. Reconnecting an active song keeps its ID.
    pub added: usize,
    pub existing: usize,
    pub created_sets: usize,
    pub conflicts: usize,
    /// Indexed by incoming row. Install each true row exclusively before apply.
    pub install: Vec<bool>,
    path: PathBuf,
    revision: Option<Digest>,
    next: Index,
    encoded: Vec<u8>,
    retained: Vec<Id>,
}

impl Incoming {
    fn validate(&self) -> Result<(), &'static str> {
        if !valid_title(&self.title) {
            return Err("Проверьте название композиции в архиве.");
        }
        let mut seen = HashSet::new();
        if self.tags.len() > TAG_LIMIT
            || self
                .tags
                .iter()
                .any(|t| !valid_tag(t) || !seen.insert(t.to_lowercase()))
        {
            return Err(BAD_TAG);
        }
        Ok(())
    }
}

// File verification is shared by ZIP preflight, pending groups, relink,
// snapshot recovery and rollback. Do not allocate another complete project
// while the caller already owns a restoration batch.
const SOURCE_BLOCK: usize = 64 * 1024;

fn source_cancel(cancel: Option<&AtomicBool>) -> io::Result<()> {
    if cancel.is_some_and(|stop| stop.load(Ordering::Acquire)) {
        Err(io::ErrorKind::Interrupted.into())
    } else {
        Ok(())
    }
}

/// Keep large immutable snapshot writes responsive to the restoration owner.
/// The caller owns closing and removing a partial exclusive file on failure.
#[derive(Debug)]
enum SnapshotWriteError {
    Cancelled,
    Failed,
}

fn snapshot_cancel(cancel: Option<&AtomicBool>) -> Result<(), SnapshotWriteError> {
    source_cancel(cancel).map_err(|_| SnapshotWriteError::Cancelled)
}

fn write_snapshot(
    mut output: impl Write,
    bytes: &[u8],
    cancel: Option<&AtomicBool>,
) -> Result<(), SnapshotWriteError> {
    snapshot_cancel(cancel)?;
    for chunk in bytes.chunks(SOURCE_BLOCK) {
        snapshot_cancel(cancel)?;
        output
            .write_all(chunk)
            .map_err(|_| SnapshotWriteError::Failed)?;
        snapshot_cancel(cancel)?;
    }
    Ok(())
}

fn hash_source(
    mut input: impl Read,
    mut remaining: u64,
    cancel: Option<&AtomicBool>,
) -> io::Result<Digest> {
    use pianino_midi::project_file::writing::MAX_BYTES as MAX_SONG;
    if remaining > MAX_SONG as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut hash = Sha256::new();
    let mut scratch = [0; SOURCE_BLOCK];
    while remaining != 0 {
        source_cancel(cancel)?;
        let count = remaining.min(SOURCE_BLOCK as u64) as usize;
        input.read_exact(&mut scratch[..count])?;
        hash.update(&scratch[..count])?;
        remaining -= count as u64;
    }
    source_cancel(cancel)?;
    // An extended or shortened file must not authenticate a prefix.
    if input.read(&mut scratch[..1])? != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    source_cancel(cancel)?;
    Ok(hash.finish())
}

fn ordinary_source(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_file()
}

fn check_source(song: &Song, cancel: Option<&AtomicBool>) -> io::Result<bool> {
    use pianino_midi::project_file::writing::MAX_BYTES as MAX_SONG;
    source_cancel(cancel)?;
    let before = fs::symlink_metadata(&song.path)?;
    if !ordinary_source(&before) || before.len() > MAX_SONG as u64 {
        return Ok(false);
    }
    let mut file = File::open(&song.path)?;
    let opened = file.metadata()?;
    if !ordinary_source(&opened)
        || opened.len() != before.len()
        || opened.modified().ok() != before.modified().ok()
    {
        return Ok(false);
    }
    let hash = hash_source(&mut file, before.len(), cancel)?;
    let after = file.metadata()?;
    let named = fs::symlink_metadata(&song.path)?;
    source_cancel(cancel)?;
    Ok(ordinary_source(&named)
        && after.len() == before.len()
        && named.len() == before.len()
        && after.modified().ok() == before.modified().ok()
        && named.modified().ok() == before.modified().ok()
        && hash == song.digest)
}

pub(crate) fn source_matches(song: &Song) -> bool {
    check_source(song, None).unwrap_or(false)
}

fn source_matches_cancellable(song: &Song, cancel: &AtomicBool) -> Result<bool, String> {
    let result = check_source(song, Some(cancel));
    // Cancellation is distinct from a missing or changed file. In
    // particular it cannot authorize repairing a source from a snapshot.
    source_cancel(Some(cancel)).map_err(|_| "Восстановление отменено.".to_owned())?;
    Ok(result.unwrap_or(false))
}

impl Index {
    fn merge_sets(&mut self, groups: &[Membership], ids: &[Id]) -> Result<(), &'static str> {
        let first_new = self.next_set;
        let mut names: HashMap<_, _> = self
            .sets
            .iter()
            .enumerate()
            .map(|(i, s)| (s.title.to_lowercase(), i))
            .collect();
        let mut budget = LINK_LIMIT;
        for group in groups {
            budget = budget.checked_sub(group.rows.len()).ok_or(LINK_FULL)?;
            if !valid_set_title(&group.name) {
                return Err("Проверьте название подборки в архиве.");
            }
            let key = group.name.to_lowercase();
            let i = if let Some(&i) = names.get(&key) {
                i
            } else {
                if self.sets.len() == SET_LIMIT {
                    return Err(SET_FULL);
                }
                let id = self.next_set;
                self.next_set = id.checked_add(1).ok_or(SET_FULL)?;
                let i = self.sets.len();
                self.sets.push(Set {
                    id,
                    title: group.name.clone(),
                    members: BTreeSet::new(),
                });
                names.insert(key, i);
                i
            };
            let set = &mut self.sets[i];
            for &row in &group.rows {
                let &id = ids.get(row).ok_or(UNKNOWN)?;
                if set.members.insert(id) && set.id >= first_new {
                    // On first import, preserve the order inside this set even
                    // when it differs from the order of the exported songs.
                    self.orders.entry(set.id).or_default().push(id);
                }
                if let Some(undo) = &mut self.exclusion {
                    // An explicit import of a link supersedes only that link.
                    // Undoing an earlier move must not erase imported membership.
                    if undo.from == set.id {
                        undo.removed.remove(&id);
                        undo.added.remove(&id);
                    } else if undo.to == Some(set.id) {
                        undo.added.remove(&id);
                    }
                }
            }
        }
        if self
            .exclusion
            .as_ref()
            .is_some_and(|undo| undo.removed.is_empty())
        {
            self.exclusion = None;
        }
        Ok(())
    }
}

impl Library {
    pub fn directory(&self) -> &Path {
        self.path.parent().expect("library filename")
    }

    // A ZIP import's manifest and optional assets are resolved relative to
    // the original digest-named file. Moving only the song would orphan them.
    fn bundled(&self, song: &Song) -> bool {
        song.path.parent().is_some_and(|dir| {
            dir.parent() == Some(self.directory())
                && dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|s| s.starts_with("pn-import-"))
                && song
                    .path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| {
                        let base: String = song.digest.iter().map(|b| format!("{b:02x}")).collect();
                        s.eq_ignore_ascii_case(&base)
                    })
        })
    }

    /// The caller supplies a validated Book recovery image. Titles are
    /// metadata only, never part of a path. Reusing a digest keeps local edits.
    pub fn save_snapshot(
        &mut self,
        bytes: &[u8],
        title: &str,
        associated: Option<(Id, [u8; 32])>,
        set: Option<Id>,
    ) -> Result<Id, String> {
        use pianino_midi::project_file;
        if bytes.len() > project_file::writing::MAX_BYTES || !project_file::is_project(bytes) {
            return Err("Для сохранения в библиотеке нужен проект Pianino.".into());
        }
        let digest = sha256(bytes);
        let same = self
            .songs()
            .iter()
            .chain(&self.index.removed)
            .find(|s| s.digest == digest);
        let old = if let Some((id, expected)) = associated {
            let song = self
                .songs()
                .iter()
                .find(|s| s.id == id && s.digest == expected)
                .ok_or(CONFLICT)?;
            if same.is_some_and(|s| s.id != id) {
                return Err(DUPLICATE.into());
            }
            Some(song)
        } else {
            same
        };
        let mut next = self.index.clone();
        let mut song = if let Some(s) = old {
            s.clone()
        } else {
            let title = title.trim();
            if !valid_title(title) {
                return Err("Введите название от 1 до 1 024 байт UTF-8 в одну строку.".into());
            }
            let id = next.next;
            next.next = id.checked_add(1).ok_or(FULL)?;
            Song {
                id,
                title: title.into(),
                path: PathBuf::new(),
                favorite: false,
                digest,
            }
        };
        let id = song.id;
        let position = next.songs.binary_search_by_key(&id, |s| s.id);
        if position.is_err() && next.songs.len() == LIMIT {
            return Err(FULL.into());
        }
        if let Some(set) = set {
            next.set_mut(set)?.members.insert(id);
            if next.exclusion.as_ref().is_some_and(|u| u.from == set) {
                next.forget_exclusions(&HashSet::from([id]));
            }
        }
        let changed = song.digest != digest;
        let mut write = old.is_none() || changed;
        if let Some(old) = old {
            if !source_matches(old) {
                // Only an unbound exact duplicate may repair a missing file.
                // Never silently redirect an edited song or a live association.
                if associated.is_some()
                    || !matches!(fs::symlink_metadata(&old.path),
                    Err(e) if e.kind() == io::ErrorKind::NotFound)
                {
                    return Err(OLD_SOURCE.into());
                }
                write = true;
            }
            if write && self.bundled(old) {
                return Err(BUNDLED.into());
            }
            if position.is_err() && !write {
                let key = path_key(&old.path)?;
                if self
                    .songs()
                    .iter()
                    .any(|s| path_key(&s.path).as_ref() == Ok(&key))
                {
                    return Err(CHANGED.into());
                }
            }
        }
        if changed && let Some(details) = next.details.get_mut(&id) {
            details.checked = false;
        }
        song.digest = digest;
        if write {
            song.path = self.store_snapshot(id, bytes)?;
        }
        match position {
            Ok(i) => next.songs[i] = song.clone(),
            Err(i) => {
                next.removed.retain(|s| s.id != id);
                next.songs.insert(i, song.clone());
            }
        }
        if let Err(error) = self.commit(next) {
            // Another window can have adopted the newly written path while
            // this writer was preparing its index. Check its committed owner
            // before unlinking anything, and retain changed replacements too.
            if write
                && !self.rollback_unclaimed(std::iter::once(song.path.as_path()), || {
                    source_matches(&song) && fs::remove_file(&song.path).is_ok()
                })
            {
                return Err(format!(
                    "{error} Не удалось удалить созданную копию проекта."
                ));
            }
            return Err(error);
        }
        Ok(id)
    }

    fn snapshot_paths(&self) -> Result<HashSet<String>, &'static str> {
        self.songs()
            .iter()
            .chain(&self.index.removed)
            .map(|s| path_key(&s.path))
            .collect()
    }

    /// Destructive rollback is allowed only while no cooperating writer can
    /// publish a new owner for these paths. The latest active AND removed rows
    /// are authoritative, even when this attempt's in-memory revision is old.
    /// If any member was adopted, retain the complete group and its sidecars.
    /// A busy lease or unreadable index also preserves every prepared file.
    pub(crate) fn rollback_unclaimed<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a Path>,
        cleanup: impl FnOnce() -> bool,
    ) -> bool {
        let Ok(paths) = paths
            .into_iter()
            .map(path_key)
            .collect::<Result<Vec<_>, _>>()
        else {
            return false;
        };
        if paths.is_empty() {
            return cleanup();
        }
        let Ok(_lease) = Scope::Library(MAX_BYTES).acquire(self.directory()) else {
            return false;
        };
        let Ok(current) = Self::open(self.directory().to_owned()) else {
            return false;
        };
        let Ok(retained) = current.snapshot_paths() else {
            return false;
        };
        if paths.iter().any(|path| retained.contains(path)) {
            return false;
        }
        cleanup()
    }

    fn store_snapshot(&self, id: Id, bytes: &[u8]) -> Result<PathBuf, String> {
        self.store_snapshot_with_paths(id, bytes, &self.snapshot_paths()?, None)
    }

    fn store_snapshot_with_paths(
        &self,
        id: Id,
        bytes: &[u8],
        reserved: &HashSet<String>,
        cancel: Option<&AtomicBool>,
    ) -> Result<PathBuf, String> {
        use std::time::{SystemTime, UNIX_EPOCH};
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut opts = File::options();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        for n in 0..64 {
            source_cancel(cancel).map_err(|_| "Восстановление отменено.")?;
            let path = self
                .directory()
                .join(format!("pn-song-{id}-{stamp:x}-{n}.pianino"));
            if reserved.contains(&path_key(&path)?) {
                continue;
            }
            fs::create_dir_all(self.directory()).map_err(|_| ACCESS)?;
            let mut file = match opts.open(&path) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(ACCESS.into()),
            };
            let written = write_snapshot(&mut file, bytes, cancel)
                .and_then(|_| file.sync_all().map_err(|_| SnapshotWriteError::Failed))
                .and_then(|_| snapshot_cancel(cancel));
            drop(file);
            if let Err(error) = written {
                let reason = match error {
                    SnapshotWriteError::Cancelled => "Восстановление отменено.",
                    SnapshotWriteError::Failed => {
                        // Preserve the write/sync failure even when Stop was
                        // requested while that operation returned its error.
                        ACCESS
                    }
                };
                if !self.rollback_unclaimed(std::iter::once(path.as_path()), || {
                    fs::remove_file(&path).is_ok()
                }) {
                    return Err(format!(
                        "{reason} Не удалось удалить незавершённую копию проекта; индекс не изменён."
                    ));
                }
                return Err(reason.into());
            }
            return Ok(path);
        }
        Err(ACCESS.into())
    }

    /// A move changes only the path. The selected file must be the same
    /// kind and contain exactly the bytes last accepted for this ID.
    pub fn relink(&mut self, id: Id, path: PathBuf) -> Result<(), String> {
        let key = path_key(&path)?;
        let mut next = self.index.clone();
        let song = next.songs.iter_mut().find(|s| s.id == id).ok_or(UNKNOWN)?;
        for other in self.songs().iter().chain(&self.index.removed) {
            if other.id != id && path_key(&other.path)? == key {
                return Err("Этот путь уже занят другой записью библиотеки.".into());
            }
        }
        let kind = |p: &Path| match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "mid" | "midi" => Some("mid"),
            "pianino" => Some("pianino"),
            "autoplay" => Some("autoplay"),
            "txt" => Some("txt"),
            _ => None,
        };
        if kind(&path).is_none() || kind(&path) != kind(&song.path) {
            return Err("Выберите файл того же формата, что и исходная композиция.".into());
        }
        if path != song.path && self.bundled(song) {
            return Err(BUNDLED.into());
        }
        song.path = path;
        if !source_matches(song) {
            return Err(
                "Файл недоступен или его содержимое отличается от исходной композиции.".into(),
            );
        }
        self.commit(next)
    }

    /// May run on a worker's clone. No directories or files are created here.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn plan_merge(&self, entries: &[Incoming], groups: &[Membership]) -> Result<Merge, String> {
        self.plan_merge_cancellable(entries, groups, &AtomicBool::new(false))
    }

    /// The archive preview owns its cancellation token through source checks,
    /// not only while reading or inflating the archive. A cancelled source is
    /// never treated as a missing file which authorizes a replacement.
    pub fn plan_merge_cancellable(
        &self,
        entries: &[Incoming],
        groups: &[Membership],
        cancel: &AtomicBool,
    ) -> Result<Merge, String> {
        let check = || source_cancel(Some(cancel)).map_err(|_| MERGE_CANCELLED);
        check()?;
        if entries.len() > LIMIT {
            return Err(FULL.into());
        }
        if groups.len() > SET_LIMIT {
            return Err(SET_FULL.into());
        }
        let mut next = self.index.clone();
        let mut live = HashMap::new();
        let mut paths = HashMap::new();
        for (i, song) in self.songs().iter().enumerate() {
            check()?;
            live.insert(song.digest, i);
            paths.insert(path_key(&song.path)?, song.digest);
        }
        let removed: HashMap<_, _> = self.index.removed.iter().map(|s| (s.digest, s)).collect();
        let mut ids = Vec::with_capacity(entries.len());
        let mut install = vec![false; entries.len()];
        let mut retained = Vec::new();
        let mut seen = HashMap::new();
        let mut conflicts = 0;
        let mut budget = MAX_BYTES;
        for (row, entry) in entries.iter().enumerate() {
            check()?;
            entry.validate()?;
            let key = path_key(&entry.path)?;
            if let Some(&id) = seen.get(&entry.digest) {
                ids.push(id);
                continue;
            }
            let pos = live.get(&entry.digest).copied();
            if pos.is_none() && next.songs.len() == LIMIT {
                return Err(FULL.into());
            }
            let known = pos
                .map(|i| &self.songs()[i])
                .or_else(|| removed.get(&entry.digest).copied());
            let mut song = if let Some(old) = known {
                if old.title != entry.title
                    || old.favorite != entry.favorite
                    || self.checked(old.id) != entry.checked
                    || self.tags(old.id) != entry.tags
                {
                    conflicts += 1;
                }
                old.clone()
            } else {
                let id = next.next;
                next.next = id.checked_add(1).ok_or(FULL)?;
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
                    path: entry.path.clone(),
                    digest: entry.digest,
                }
            };
            let available = if let Some(old) = known {
                let available = check_source(old, Some(cancel));
                check()?;
                available.unwrap_or(false)
            } else {
                false
            };
            if !available {
                budget = budget
                    .checked_sub(entry.path.as_os_str().len())
                    .ok_or(SIZE)?;
                if paths
                    .insert(key, entry.digest)
                    .is_some_and(|old| old != entry.digest)
                {
                    return Err(CHANGED.into());
                }
                song.path.clone_from(&entry.path);
                install[row] = true;
            } else {
                if pos.is_none() && paths.insert(path_key(&song.path)?, song.digest).is_some() {
                    return Err(CHANGED.into());
                }
                retained.push(song.id);
            }
            seen.insert(song.digest, song.id);
            ids.push(song.id);
            if let Some(i) = pos {
                next.songs[i] = song;
            } else {
                next.songs.push(song);
            }
        }
        check()?;
        next.removed.retain(|s| !seen.contains_key(&s.digest));
        next.songs.sort_unstable_by_key(|s| s.id);
        next.merge_sets(groups, &ids)?;
        check()?;
        next.reconcile_orders();
        let encoded = next.encode(self.directory())?;
        check()?;
        let added = next.songs.len() - self.songs().len();
        Ok(Merge {
            added,
            existing: entries.len() - added,
            conflicts,
            install,
            created_sets: next.sets.len() - self.sets().len(),
            path: self.path.clone(),
            revision: self.revision,
            next,
            encoded,
            retained,
        })
    }

    /// Retry only the pending archive groups. The report supplies local IDs
    /// and the hashes accepted at import time, never paths or replacement songs.
    pub fn merge_pending_sets(
        &mut self,
        expected: &[(Id, [u8; 32])],
        groups: &[Membership],
    ) -> Result<usize, String> {
        if expected.len() > LIMIT {
            return Err(FULL.into());
        }
        if groups.len() > SET_LIMIT {
            return Err(SET_FULL.into());
        }
        self.verify_current()?;
        if groups.is_empty() {
            return Ok(0);
        }
        // Validate row ranges, names and link limits on a private copy before
        // opening any source. Keep each row so repeated IDs preserve ZIP order.
        let ids: Vec<_> = expected.iter().map(|&(id, _)| id).collect();
        let mut next = self.index.clone();
        next.merge_sets(groups, &ids)?;
        let mut members = HashSet::new();
        for &row in groups.iter().flat_map(|g| &g.rows) {
            let &(id, hash) = expected.get(row).ok_or(UNKNOWN)?;
            let i = self
                .songs()
                .binary_search_by_key(&id, |s| s.id)
                .map_err(|_| "Композиция удалена. Состав подборок не изменён.")?;
            // Even an alias of an already checked ID must have its own valid
            // digest. Unreferenced rows may have been changed or removed.
            if self.songs()[i].digest != hash {
                return Err(
                    "После импорта композиция изменилась. Состав подборок не изменён.".into(),
                );
            }
            members.insert(i);
        }
        if members
            .into_iter()
            .any(|i| !source_matches(&self.songs()[i]))
        {
            return Err("Исходный файл изменён или недоступен. Состав подборок не изменён.".into());
        }
        let created = next.sets.len() - self.sets().len();
        // commit rechecks the revision while it owns the publication stage.
        self.commit(next)?;
        Ok(created)
    }

    fn check_merge(&self, plan: &Merge) -> Result<(), String> {
        if plan.path != self.path || plan.revision != self.revision {
            return Err(CONFLICT.into());
        }
        Ok(())
    }

    /// Keep the staged songs and their IDs when the sidecars need a retry.
    /// Restore the complete pre-import group state, including hidden undo slots.
    /// Do not re-read any sources or reassign rows after staging.
    pub fn without_pending_sets(&self, mut plan: Merge) -> Result<Merge, String> {
        self.check_merge(&plan)?;
        plan.next.sets.clone_from(&self.index.sets);
        plan.next.next_set = self.index.next_set;
        plan.next.exclusion.clone_from(&self.index.exclusion);
        plan.next.orders.clone_from(&self.index.orders);
        plan.next.reconcile_orders();
        plan.created_sets = 0;
        plan.encoded = plan.next.encode(self.directory())?;
        Ok(plan)
    }

    /// Revalidate only sources that the reviewed archive plan will reuse.
    /// Newly installed bytes are checked by the archive's exclusive writer.
    /// No unrelated library row is opened or added to the transaction.
    #[allow(dead_code)]
    pub(crate) fn verify_retained_merge_sources(&self, plan: &Merge) -> Result<(), String> {
        self.check_merge(plan)?;
        self.verify_current()?;
        for id in &plan.retained {
            let row = plan
                .next
                .songs
                .binary_search_by_key(id, |song| song.id)
                .map_err(|_| CONFLICT)?;
            if !source_matches(&plan.next.songs[row]) {
                return Err(OLD_SOURCE.into());
            }
        }
        self.verify_current()
    }

    /// Publish only the index. The caller owns staging and rollback of files.
    pub fn apply_merge(&mut self, plan: Merge) -> Result<(), String> {
        self.check_merge(&plan)?;
        self.publish(plan.next, Some(plan.encoded))
    }
}

fn valid_title(title: &str) -> bool {
    !title.trim().is_empty() && title.len() <= MAX_TITLE && !title.chars().any(char::is_control)
}

fn path_key(path: &Path) -> Result<String, &'static str> {
    let s = path.to_str().ok_or(INVALID_PATH)?;
    if !path.is_absolute()
        || path.file_name().is_none()
        || s.starts_with("//")
        || s.chars().any(char::is_control)
        || s.encode_utf16().count() > 32767
        || path.components().any(|p| p == Component::ParentDir)
    {
        return Err(INVALID_PATH);
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err(INVALID_PATH);
        }
        let key = s.strip_prefix(r"\\?\").unwrap_or(s).replace('/', "\\");
        if key[2..].contains(':') {
            return Err(INVALID_PATH);
        }
        Ok(key.to_lowercase())
    }
    #[cfg(not(windows))]
    Ok(path
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned())
}

// Only names generated by store_snapshot or the ZIP importer are portable.
// Parse the untrusted serialized bytes before joining anything to the root.
// No arbitrary relative paths, path normalization, or filesystem searches.
fn managed_name(name: &str, id: Id, digest: &Digest) -> bool {
    fn hex(s: &str) -> bool {
        (1..=32).contains(&s.len())
            && (s.len() == 1 || !s.starts_with('0'))
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
    if let Some(stem) = name
        .strip_prefix("pn-song-")
        .and_then(|s| s.strip_suffix(".pianino"))
    {
        let Some((owner, tail)) = stem.split_once('-') else {
            return false;
        };
        let Some((stamp, n)) = tail.split_once('-') else {
            return false;
        };
        return owner == id.to_string()
            && hex(stamp)
            && n.parse::<u8>()
                .is_ok_and(|value| value < 64 && value.to_string() == n);
    }
    let Some((token, file)) = name
        .strip_prefix("pn-import-")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    let mut parts = token.split('-');
    if !(0..3).all(|_| parts.next().is_some_and(hex)) || parts.next().is_some() {
        return false;
    }
    let Some((base, ext)) = file.split_once('.') else {
        return false;
    };
    matches!(ext, "mid" | "midi" | "txt" | "autoplay" | "pianino")
        && base.len() == 64
        && base
            .bytes()
            .zip(digest.iter().flat_map(|b| [b >> 4, b & 15]))
            .all(|(byte, n)| byte == b"0123456789abcdef"[n as usize])
}

fn managed_path(song: &Song, dir: &Path) -> Option<String> {
    let local = song.path.strip_prefix(dir).ok()?.to_str()?;
    let name = local.replace(std::path::MAIN_SEPARATOR, "/");
    managed_name(&name, song.id, &song.digest).then_some(name)
}

impl Library {
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        let path = dir.join("music.pnlib");
        let (index, revision) = match read(&path)? {
            Some(data) => (
                Index::decode(&data[..data.len() - 32], &dir).ok_or(BAD)?,
                Some(digest(&data)),
            ),
            None => (
                Index {
                    next: 1,
                    songs: Vec::new(),
                    removed: Vec::new(),
                    details: BTreeMap::new(),
                    next_set: 1,
                    sets: Vec::new(),
                    exclusion: None,
                    orders: BTreeMap::new(),
                },
                None,
            ),
        };
        Ok(Self {
            path,
            revision,
            index,
        })
    }

    pub fn songs(&self) -> &[Song] {
        &self.index.songs
    }

    /// Identity of this immutable in-memory library snapshot. The path
    /// matters for portable relative members. A failed or no-op commit does
    /// not advance the identity; a successful publication replaces it.
    #[allow(dead_code)]
    pub(crate) fn view_stamp(&self) -> (&Path, Option<Digest>) {
        (&self.path, self.revision)
    }

    /// The identity reused by plan_merge, including a removed entry that can
    /// be restored. Per-song local preferences outlive removal from the list.
    pub fn known_song_id(&self, digest: [u8; 32]) -> Option<Id> {
        self.index
            .songs
            .iter()
            .chain(&self.index.removed)
            .find(|song| song.digest == digest)
            .map(|song| song.id)
    }

    /// Resolve the current live row by its stable identity, never a
    /// persisted row position or a temporarily removed record.
    pub(crate) fn live_song(&self, id: Id) -> Option<&Song> {
        self.songs()
            .binary_search_by_key(&id, |s| s.id)
            .ok()
            .map(|row| &self.songs()[row])
    }

    pub(crate) fn known_songs(&self, requests: usize) -> KnownSongs<'_> {
        let size = self.index.songs.len() + self.index.removed.len();
        let by_digest = (requests >= 16 && size >= 64).then(|| {
            let mut index = HashMap::with_capacity(size);
            for song in self.index.songs.iter().chain(&self.index.removed) {
                // Match the original live-first, first-occurrence scan,
                // including restored/removed IDs and any equal digest.
                index.entry(song.digest).or_insert(song.id);
            }
            index
        });
        KnownSongs {
            library: self,
            by_digest,
        }
    }

    /// Visible order before applying search, favorites or title sorting.
    /// songs() itself always remains in ID order for binary search.
    pub fn ordered_ids(&self, set: Option<Id>) -> Vec<Id> {
        let scope = match set {
            None => None,
            Some(id) => match self.sets().iter().find(|s| s.id == id) {
                Some(s) => Some(s),
                None => return Vec::new(),
            },
        };
        let live = |id: &Id| self.songs().binary_search_by_key(id, |s| s.id).is_ok();
        if let Some(order) = self.index.orders.get(&set.unwrap_or(0)) {
            return order
                .iter()
                .copied()
                .filter(|id| scope.is_none_or(|s| s.members.contains(id)) && live(id))
                .collect();
        }
        match scope {
            None => self.songs().iter().map(|s| s.id).collect(),
            Some(s) => s.members.iter().copied().filter(live).collect(),
        }
    }

    /// Visit live row indices in the exact same manual order as ordered_ids.
    /// The visitor cannot mutate the index. Removed songs keep their slots
    /// for Undo but are never delivered to the view. The full unarranged
    /// library needs no search or temporary ID vector.
    #[allow(dead_code)]
    pub fn for_each_ordered_row(&self, set: Option<Id>, mut visit: impl FnMut(usize)) {
        let scope = match set {
            None => None,
            Some(id) => match self.sets().iter().find(|s| s.id == id) {
                Some(s) => Some(s),
                None => return,
            },
        };
        let songs = self.songs();
        let mut emit = |slot: usize, id: Id| {
            if songs.get(slot).is_some_and(|s| s.id == id) {
                visit(slot);
            } else if let Ok(row) = songs.binary_search_by_key(&id, |s| s.id) {
                visit(row);
            }
        };
        if let Some(order) = self.index.orders.get(&set.unwrap_or(0)) {
            for (slot, &id) in order.iter().enumerate() {
                if scope.is_none_or(|s| s.members.contains(&id)) {
                    emit(slot, id);
                }
            }
        } else if let Some(set) = scope {
            if set.members.len() >= 16 && set.members.len() >= songs.len() / 8 {
                // Both inputs are sorted by ID. A dense, unarranged set
                // can intersect the live table in a single pass, without
                // repeated searches or an allocated row/digest map.
                let mut members = set.members.iter().copied().peekable();
                for (row, song) in songs.iter().enumerate() {
                    while members.peek().is_some_and(|&id| id < song.id) {
                        members.next();
                    }
                    if members.peek() == Some(&song.id) {
                        visit(row);
                        members.next();
                    }
                    if members.peek().is_none() {
                        break;
                    }
                }
            } else {
                for (slot, &id) in set.members.iter().enumerate() {
                    emit(slot, id);
                }
            }
        } else {
            for row in 0..songs.len() {
                visit(row);
            }
        }
    }

    pub fn shift_song(&mut self, set: Option<Id>, id: Id, down: bool) -> Result<(), String> {
        let visible = self.ordered_ids(set);
        let pos = visible.iter().position(|&song| song == id).ok_or(UNKNOWN)?;
        let neighbor = if down {
            *visible
                .get(pos + 1)
                .ok_or("Композиция уже последняя в списке.")?
        } else {
            visible[pos
                .checked_sub(1)
                .ok_or("Композиция уже первая в списке.")?]
        };
        let owner = set.unwrap_or(0);
        let mut next = self.index.clone();
        let order = next
            .orders
            .entry(owner)
            .or_insert_with(|| self.index.slots(owner).expect("visible song"));
        // Swap two live slots, never move an entry that is awaiting undo.
        let a = order.iter().position(|&song| song == id).ok_or(BAD)?;
        let b = order.iter().position(|&song| song == neighbor).ok_or(BAD)?;
        order.swap(a, b);
        self.commit(next)
    }

    pub fn sets(&self) -> &[Set] {
        &self.index.sets
    }

    fn set_title(&self, title: &str, skip: Id) -> Result<String, &'static str> {
        let title = title.trim();
        if !valid_set_title(title) {
            return Err("Введите название подборки в одну строку от 1 до 64 символов.");
        }
        let key = title.to_lowercase();
        if self
            .sets()
            .iter()
            .any(|s| s.id != skip && s.title.to_lowercase() == key)
        {
            return Err("Подборка с таким названием уже есть.");
        }
        Ok(title.into())
    }

    pub fn create_set(&mut self, title: &str, ids: &[Id]) -> Result<Id, String> {
        self.create_set_inner(title, ids, false)
    }

    /// Save the shown repertoire in its actual display order, regardless of
    /// the current search, alphabetical view or manual source arrangement.
    /// The ordinary empty/unordered collection constructor is unchanged.
    pub fn create_set_from_visible(&mut self, title: &str, ids: &[Id]) -> Result<Id, String> {
        self.create_set_inner(title, ids, true)
    }

    fn create_set_inner(
        &mut self,
        title: &str,
        ids: &[Id],
        preserve_order: bool,
    ) -> Result<Id, String> {
        if self.sets().len() == SET_LIMIT {
            return Err(SET_FULL.into());
        }
        let title = self.set_title(title, 0)?;
        if !ids.is_empty() {
            self.selected(ids)?;
        }
        let mut next = self.index.clone();
        let id = next.next_set;
        next.next_set = id.checked_add(1).ok_or(SET_FULL)?;
        next.sets.push(Set {
            id,
            title,
            members: ids.iter().copied().collect(),
        });
        if preserve_order {
            let mut seen = HashSet::with_capacity(ids.len());
            let order = ids.iter().copied().filter(|&id| seen.insert(id)).collect();
            next.orders.insert(id, order);
        }
        // Membership and ordering share a single durable write. Reconciliation
        // discards a redundant canonical order and retains the old schema.
        self.commit(next)?;
        Ok(id)
    }

    pub fn rename_set(&mut self, set: Id, title: &str) -> Result<(), String> {
        let title = self.set_title(title, set)?;
        let mut next = self.index.clone();
        next.set_mut(set)?.title = title;
        self.commit(next)
    }

    pub fn delete_set(&mut self, set: Id) -> Result<(), String> {
        let mut next = self.index.clone();
        let pos = next.sets.iter().position(|s| s.id == set).ok_or(NO_SET)?;
        next.sets.remove(pos);
        if let Some(undo) = &mut next.exclusion {
            if undo.from == set {
                next.exclusion = None;
            } else if undo.to == Some(set) {
                undo.to = None;
                undo.added.clear();
            }
        }
        // Queue destinations keep these IDs after the set disappears. Never
        // recycle the last ID for a different set, including after restart.
        self.commit(next)
    }

    pub fn add_to_set(&mut self, set: Id, ids: &[Id]) -> Result<(), String> {
        let selected = self.selected(ids)?;
        let mut next = self.index.clone();
        next.set_mut(set)?.members.extend(&selected);
        // Match explicit ZIP membership import: a later explicit addition
        // supersedes only the affected link. Undo still restores the source,
        // but must not erase a destination link the owner explicitly kept.
        if next.exclusion.as_ref().is_some_and(|u| u.from == set) {
            next.forget_exclusions(&selected);
        } else if let Some(undo) = &mut next.exclusion
            && undo.to == Some(set)
        {
            undo.added.retain(|id| !selected.contains(id));
        }
        self.commit(next)
    }

    pub fn exclude(&mut self, set: Id, ids: &[Id]) -> Result<(), String> {
        self.transfer(set, None, ids)
    }

    pub fn move_between(&mut self, from: Id, to: Id, ids: &[Id]) -> Result<(), String> {
        if from == to {
            return Err("Выберите другую подборку для переноса.".into());
        }
        self.transfer(from, Some(to), ids)
    }

    fn transfer(&mut self, from: Id, to: Option<Id>, ids: &[Id]) -> Result<(), String> {
        let selected = self.selected(ids)?;
        let mut next = self.index.clone();
        let source = next.set_mut(from)?;
        if !selected.iter().all(|id| source.members.remove(id)) {
            return Err("В исходной подборке нет всех выбранных записей.".into());
        }
        let mut added = BTreeSet::new();
        if let Some(id) = to {
            let dest = next.set_mut(id)?;
            added.extend(
                selected
                    .iter()
                    .copied()
                    .filter(|&id| dest.members.insert(id)),
            );
        }
        next.exclusion = Some(Exclusion {
            from,
            to,
            removed: selected.into_iter().collect(),
            added,
        });
        self.commit(next)
    }

    pub fn can_undo_exclude(&self) -> bool {
        self.index.exclusion.is_some()
    }

    pub fn undo_exclude(&mut self) -> Result<(), String> {
        let mut next = self.index.clone();
        let undo = next
            .exclusion
            .take()
            .ok_or("Нет исключённых записей для восстановления.")?;
        next.set_mut(undo.from)?.members.extend(undo.removed);
        if let Some(to) = undo.to {
            let dest = next.set_mut(to)?;
            for id in undo.added {
                dest.members.remove(&id);
            }
        }
        self.commit(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.index.removed.is_empty()
    }

    pub fn tags(&self, id: Id) -> &[String] {
        self.index
            .details
            .get(&id)
            .map_or(&[], |m| m.tags.as_slice())
    }

    pub fn checked(&self, id: Id) -> bool {
        self.index.details.get(&id).is_some_and(|m| m.checked)
    }

    #[cfg(test)]
    pub fn verify(&mut self, ids: &[Id], yes: bool) -> Result<(), String> {
        let selected = self.selected(ids)?;
        let mut next = self.index.clone();
        for id in selected {
            next.details.entry(id).or_default().checked = yes;
        }
        self.commit(next)
    }

    #[cfg(test)]
    pub fn edit_tags(&mut self, ids: &[Id], text: &str, op: TagEdit) -> Result<(), String> {
        let selected = self.selected(ids)?;
        let tags = parse_tags(text)?;
        if tags.is_empty() && (op != TagEdit::Replace || !text.trim().is_empty()) {
            return Err("Введите хотя бы один тег.".into());
        }
        let keys: HashSet<_> = tags.iter().map(|s| s.to_lowercase()).collect();
        let mut next = self.index.clone();
        for id in selected {
            let dst = &mut next.details.entry(id).or_default().tags;
            match op {
                TagEdit::Replace => dst.clone_from(&tags),
                TagEdit::Remove => dst.retain(|s| !keys.contains(&s.to_lowercase())),
                TagEdit::Add => {
                    let present: HashSet<_> = dst.iter().map(|s| s.to_lowercase()).collect();
                    dst.extend(
                        tags.iter()
                            .filter(|s| !present.contains(&s.to_lowercase()))
                            .cloned(),
                    );
                    if dst.len() > TAG_LIMIT {
                        return Err(BAD_TAG.into());
                    }
                }
            }
        }
        self.commit(next)
    }

    /// Use the caller's visible order, independently of insertion order.
    #[cfg(test)]
    pub fn rename_group(&mut self, ids: &[Id], base: &str) -> Result<(), String> {
        if self.selected(ids)?.len() != ids.len() {
            return Err(UNKNOWN.into());
        }
        let base = base.trim();
        let width = ids.len().to_string().len().max(2);
        if !valid_title(base) || base.len() + 1 + width > MAX_TITLE {
            return Err(
                "Введите непустое название в одну строку и оставьте место для номера.".into(),
            );
        }
        let mut next = self.index.clone();
        for (i, &id) in ids.iter().enumerate() {
            let row = next
                .songs
                .binary_search_by_key(&id, |s| s.id)
                .map_err(|_| UNKNOWN)?;
            next.songs[row].title = format!("{base} {:0width$}", i + 1);
        }
        self.commit(next)
    }

    /// Return the number of new, explicitly restored or reconnected entries.
    /// An already available source wins over another copy of identical music.
    pub fn add(&mut self, files: Vec<(PathBuf, Digest)>) -> Result<usize, String> {
        if files.len() > LIMIT {
            return Err(FULL.into());
        }
        let mut next = self.index.clone();
        let mut paths = HashMap::new();
        let mut live = HashMap::new();
        for (i, song) in next.songs.iter().enumerate() {
            paths.insert(path_key(&song.path)?, song.digest);
            live.insert(song.digest, i);
        }
        let removed: HashMap<_, _> = self.index.removed.iter().map(|s| (s.digest, s)).collect();
        let mut seen = HashSet::new();
        let mut changed = 0;
        let mut budget = MAX_BYTES;
        for (path, digest) in files {
            budget = budget.checked_sub(path.as_os_str().len()).ok_or(SIZE)?;
            let key = path_key(&path)?;
            if paths.insert(key, digest).is_some_and(|old| old != digest) {
                return Err(CHANGED.into());
            }
            if !seen.insert(digest) {
                continue;
            }
            if let Some(&i) = live.get(&digest) {
                let song = &mut next.songs[i];
                if song.path != path && matches!(song.path.try_exists(), Ok(false)) {
                    // A plain folder import cannot transfer the sidecars
                    // of an existing ZIP-owned song to another directory.
                    if self.bundled(song) {
                        return Err(BUNDLED.into());
                    }
                    song.path = path;
                    changed += 1;
                }
                continue;
            }
            if next.songs.len() == LIMIT {
                return Err(FULL.into());
            }
            let song = if let Some(old) = removed.get(&digest) {
                if self.bundled(old) {
                    // Restore its exact archive location, not just the
                    // matching MIDI/project bytes. If that source is
                    // gone, refuse the entire ordinary import group.
                    if path != old.path && !source_matches(old) {
                        return Err(BUNDLED.into());
                    }
                    if paths
                        .insert(path_key(&old.path)?, digest)
                        .is_some_and(|other| other != digest)
                    {
                        return Err(CHANGED.into());
                    }
                    (*old).clone()
                } else {
                    Song {
                        path,
                        ..(*old).clone()
                    }
                }
            } else {
                let title = path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .ok_or(INVALID_PATH)?
                    .trim();
                if !valid_title(title) {
                    return Err(INVALID_PATH.into());
                }
                let id = next.next;
                next.next = id.checked_add(1).ok_or(FULL)?;
                Song {
                    id,
                    title: title.into(),
                    path,
                    favorite: false,
                    digest,
                }
            };
            next.songs.push(song);
            changed += 1;
        }
        next.removed.retain(|s| !seen.contains(&s.digest));
        next.songs.sort_unstable_by_key(|s| s.id);
        self.commit(next)?;
        Ok(changed)
    }

    pub fn remove(&mut self, ids: &[Id]) -> Result<(), String> {
        let selected = self.selected(ids)?;
        let mut next = self.index.clone();
        // Only the previous, now superseded undo group expires here.
        for song in &next.removed {
            next.details.remove(&song.id);
        }
        if !next.removed.is_empty() && !next.sets.is_empty() {
            let expired = next.removed.iter().map(|s| s.id).collect();
            next.forget_exclusions(&expired);
            for set in &mut next.sets {
                set.members.retain(|id| !expired.contains(id));
            }
        }
        (next.removed, next.songs) = next
            .songs
            .into_iter()
            .partition(|s| selected.contains(&s.id));
        self.commit(next)
    }

    pub fn undo(&mut self) -> Result<(), String> {
        if !self.can_undo() {
            return Err("Нет удалённых записей для восстановления.".into());
        }
        let mut next = self.index.clone();
        if next.songs.len() + next.removed.len() > LIMIT {
            return Err(FULL.into());
        }
        let mut paths = HashSet::new();
        for s in next.songs.iter().chain(&next.removed) {
            if !paths.insert(path_key(&s.path)?) {
                return Err(
                    "Путь занят другой версией. Добавьте прежний файл из новой папки.".into(),
                );
            }
        }
        next.songs.append(&mut next.removed);
        next.songs.sort_unstable_by_key(|s| s.id);
        self.commit(next)
    }

    pub fn favorite(&mut self, ids: &[Id], yes: bool) -> Result<(), String> {
        let selected = self.selected(ids)?;
        let mut next = self.index.clone();
        for s in &mut next.songs {
            if selected.contains(&s.id) {
                s.favorite = yes;
            }
        }
        self.commit(next)
    }

    pub fn rename(&mut self, id: Id, title: &str) -> Result<(), String> {
        let title = title.trim();
        if !valid_title(title) {
            return Err("Введите название от 1 до 1 024 байт UTF-8 в одну строку.".into());
        }
        let mut next = self.index.clone();
        next.songs
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(UNKNOWN)?
            .title = title.into();
        self.commit(next)
    }

    /// Called only after confirmation for a particular validated file.
    pub fn refresh(&mut self, id: Id, digest: Digest) -> Result<(), String> {
        if self
            .songs()
            .iter()
            .chain(&self.index.removed)
            .any(|s| s.id != id && s.digest == digest)
        {
            return Err(DUPLICATE.into());
        }
        let mut next = self.index.clone();
        let song = next.songs.iter_mut().find(|s| s.id == id).ok_or(UNKNOWN)?;
        if song.digest != digest {
            song.digest = digest;
            if let Some(details) = next.details.get_mut(&id) {
                details.checked = false;
            }
        }
        self.commit(next)
    }

    fn selected(&self, ids: &[Id]) -> Result<HashSet<Id>, String> {
        if ids.is_empty() || ids.len() > LIMIT {
            return Err(UNKNOWN.into());
        }
        let selected: HashSet<_> = ids.iter().copied().collect();
        let valid = if selected.len() <= self.songs().len() / 16 {
            // Single-card actions and sparse selections need only their
            // own IDs, not a full walk of the library's 10,000 records.
            selected.iter().all(|&id| self.live_song(id).is_some())
        } else {
            self.songs()
                .iter()
                .filter(|s| selected.contains(&s.id))
                .count()
                == selected.len()
        };
        if !valid {
            return Err(UNKNOWN.into());
        }
        Ok(selected)
    }

    fn commit(&mut self, mut next: Index) -> Result<(), String> {
        next.details.retain(|_, m| m.checked || !m.tags.is_empty());
        next.reconcile_orders();
        self.publish(next, None)
    }

    /// Viewing a library never recovers, moves or publishes a candidate.
    #[allow(dead_code)]
    pub fn interrupted_notice(&self) -> Option<&'static str> {
        Scope::Library(MAX_BYTES).notice(&self.path.with_extension("pnlib.writing"))
    }

    /// Check the bounded, checksummed on-disk revision without writing.
    pub fn verify_current(&self) -> Result<(), String> {
        if read(&self.path)?.as_deref().map(digest) != self.revision {
            return Err(CONFLICT.into());
        }
        Ok(())
    }

    fn publish(&mut self, next: Index, encoded: Option<Vec<u8>>) -> Result<(), String> {
        if next == self.index {
            return self.verify_current();
        }
        let data = match encoded {
            Some(data) => data,
            None => next.encode(self.directory())?,
        };
        self.verify_current()?;
        let parent = self.path.parent().ok_or(ACCESS)?;
        let stage = self.path.with_extension("pnlib.writing");
        let scope = Scope::Library(MAX_BYTES);
        let map = |error| scope.error(error);
        scope.check_stage(&stage).map_err(map)?;
        fs::create_dir_all(parent).map_err(|_| ACCESS)?;
        let _lease = scope.acquire(parent).map_err(map)?;
        self.verify_current()?;
        scope.preserve(parent, &stage).map_err(map)?;
        let pending = scope.pending(&stage).map_err(map)?;
        let result: Result<(), String> = (|| {
            pending.write(&data).map_err(map)?;
            self.verify_current()?;
            pending.verify(&data).map_err(map)?;
            if self.revision.is_some()
                && fs::metadata(&self.path)
                    .map_err(|_| ACCESS)?
                    .permissions()
                    .readonly()
            {
                return Err(ACCESS.into());
            }
            pending
                .publish(&self.path, self.revision.is_none())
                .map_err(map)?;
            Ok(())
        })();
        pending.retire_matching(&data);
        result?;
        self.revision = Some(digest(&data));
        self.index = next;
        Ok(())
    }
}

// Little endian header, ordered live and removed records, SHA-256 of all
// preceding bytes. Each title and path is prefixed with its UTF-8 byte count.
// PNMUSIC2 appends a sparse block before the digest (u32 row count,
// u64 ID, u8 checked, u8 tag count, then tags prefixed by u8 byte lengths).
// PNMUSIC3 allows an empty metadata block and appends sets in ID order,
// then one optional exclusion/move. ID 0 denotes an absent source or target.
// PNMUSIC4 permits zero sets and adds a nonempty table of overrides:
// u32 count, then u64 owner and u32 length followed by u64 song IDs.
// PNMUSIC5 prefixes one of these four layouts only if a managed path
// occurs. Its path fields may contain exact, slash-separated local names.
// External-only indexes keep their original encoding. Opening an index
// never probes its targets or rewrites an older revision.
fn digest(data: &[u8]) -> Digest {
    *data.last_chunk().expect("encoded or verified library")
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    match fs::symlink_metadata(path) {
        Ok(m) if ordinary_source(&m) && m.len() <= MAX_BYTES as u64 => (),
        Ok(_) => return Err(BAD),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ACCESS),
    }
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut data))
        .map_err(|_| ACCESS)?;
    if !(56..=MAX_BYTES).contains(&data.len()) || digest(&data) != sha256(&data[..data.len() - 32])
    {
        return Err(BAD);
    }
    Ok(Some(data))
}

fn field<'a, const N: usize>(r: &mut &'a [u8]) -> Option<&'a [u8; N]> {
    let (v, tail) = r.split_first_chunk()?;
    *r = tail;
    Some(v)
}
fn text<'a>(r: &mut &'a [u8]) -> Option<&'a str> {
    let len = u32::from_le_bytes(*field(r)?) as usize;
    let (v, tail) = r.split_at_checked(len)?;
    *r = tail;
    std::str::from_utf8(v).ok()
}

fn write_links(out: &mut Vec<u8>, links: &BTreeSet<Id>) {
    out.extend((links.len() as u32).to_le_bytes());
    for id in links {
        out.extend(id.to_le_bytes());
    }
}

fn read_links(data: &mut &[u8], ids: &HashSet<Id>, limit: usize) -> Option<BTreeSet<Id>> {
    let count = u32::from_le_bytes(*field(data)?) as usize;
    if count > limit || count > ids.len() {
        return None;
    }
    let mut links = BTreeSet::new();
    let mut previous = 0;
    for _ in 0..count {
        let id = u64::from_le_bytes(*field(data)?);
        if id <= previous || !ids.contains(&id) {
            return None;
        }
        previous = id;
        links.insert(id);
    }
    Some(links)
}

impl Index {
    fn write_sets(&self, out: &mut Vec<u8>) -> Result<(), &'static str> {
        out.extend(self.next_set.to_le_bytes());
        out.extend((self.sets.len() as u32).to_le_bytes());
        let mut budget = LINK_LIMIT;
        for set in &self.sets {
            budget = budget.checked_sub(set.members.len()).ok_or(LINK_FULL)?;
            out.extend(set.id.to_le_bytes());
            out.extend((set.title.len() as u32).to_le_bytes());
            out.extend(set.title.as_bytes());
            write_links(out, &set.members);
        }
        if let Some(undo) = &self.exclusion {
            out.extend(undo.from.to_le_bytes());
            out.extend(undo.to.unwrap_or(0).to_le_bytes());
            write_links(out, &undo.removed);
            write_links(out, &undo.added);
        } else {
            out.extend(0u64.to_le_bytes());
        }
        if out.len() + 32 > MAX_BYTES {
            return Err(SIZE);
        }
        Ok(())
    }

    fn read_sets(&mut self, data: &mut &[u8], ids: &HashSet<Id>, ordered: bool) -> Option<()> {
        self.next_set = u64::from_le_bytes(*field(data)?);
        let count = u32::from_le_bytes(*field(data)?) as usize;
        if count > SET_LIMIT || self.next_set == 0 || count == 0 && !ordered && self.next_set == 1 {
            return None;
        }
        let mut titles = HashSet::new();
        let mut previous = 0;
        let mut budget = LINK_LIMIT;
        for _ in 0..count {
            let id = u64::from_le_bytes(*field(data)?);
            let title = text(data)?;
            if id <= previous
                || id >= self.next_set
                || !valid_set_title(title)
                || !titles.insert(title.to_lowercase())
            {
                return None;
            }
            previous = id;
            let members = read_links(data, ids, budget)?;
            budget -= members.len();
            self.sets.push(Set {
                id,
                title: title.into(),
                members,
            });
        }
        let from = u64::from_le_bytes(*field(data)?);
        if from == 0 {
            return Some(());
        }
        let dest = u64::from_le_bytes(*field(data)?);
        let to = (dest != 0).then_some(dest);
        let removed = read_links(data, ids, LIMIT)?;
        let added = read_links(data, ids, removed.len())?;
        let source = self.sets.iter().find(|s| s.id == from)?;
        if removed.is_empty() || !source.members.is_disjoint(&removed) || !added.is_subset(&removed)
        {
            return None;
        }
        if let Some(id) = to {
            let target = self.sets.iter().find(|s| s.id == id)?;
            if !removed.is_subset(&target.members) {
                return None;
            }
        } else if !added.is_empty() {
            return None;
        }
        self.exclusion = Some(Exclusion {
            from,
            to,
            removed,
            added,
        });
        Some(())
    }

    fn read_orders(&mut self, data: &mut &[u8]) -> Option<()> {
        let count = u32::from_le_bytes(*field(data)?) as usize;
        if count == 0 || count > self.sets.len() + 1 {
            return None;
        }
        let mut previous = None;
        for _ in 0..count {
            let owner = u64::from_le_bytes(*field(data)?);
            if previous.is_some_and(|id| id >= owner) {
                return None;
            }
            previous = Some(owner);
            let length = u32::from_le_bytes(*field(data)?) as usize;
            let slots = self.slots(owner)?;
            if length != slots.len() {
                return None;
            }
            let mut order = Vec::with_capacity(length);
            for _ in 0..length {
                order.push(u64::from_le_bytes(*field(data)?));
            }
            if order == slots {
                return None;
            }
            let mut sorted = order.clone();
            sorted.sort_unstable();
            if sorted != slots {
                return None;
            }
            self.orders.insert(owner, order);
        }
        Some(())
    }

    fn encode(&self, dir: &Path) -> Result<Vec<u8>, &'static str> {
        let mut portable = false;
        let mut expanded = 0usize;
        let mut data = if !self.orders.is_empty() {
            ORDERED
        } else if !self.sets.is_empty() || self.next_set > 1 {
            WITH_SETS
        } else if self.details.is_empty() {
            MAGIC
        } else {
            ANNOTATED
        }
        .to_vec();
        data.extend(self.next.to_le_bytes());
        data.extend((self.songs.len() as u32).to_le_bytes());
        data.extend((self.removed.len() as u32).to_le_bytes());
        for song in self.songs.iter().chain(&self.removed) {
            data.extend(song.id.to_le_bytes());
            data.push(song.favorite as u8);
            data.extend(song.digest);
            let local = managed_path(song, dir);
            portable |= local.is_some();
            let full = song.path.to_str().ok_or(INVALID_PATH)?;
            expanded = expanded
                .checked_add(full.len())
                .filter(|n| *n <= MAX_BYTES)
                .ok_or(SIZE)?;
            for s in [song.title.as_str(), local.as_deref().unwrap_or(full)] {
                if data.len() + 4 + s.len() + 32 > MAX_BYTES {
                    return Err(SIZE);
                }
                data.extend((s.len() as u32).to_le_bytes());
                data.extend(s.as_bytes());
            }
        }
        if !self.details.is_empty()
            || !self.sets.is_empty()
            || self.next_set > 1
            || !self.orders.is_empty()
        {
            data.extend((self.details.len() as u32).to_le_bytes());
            for (id, m) in &self.details {
                data.extend(id.to_le_bytes());
                data.extend([m.checked as u8, m.tags.len() as u8]);
                for tag in &m.tags {
                    data.push(tag.len() as u8);
                    data.extend(tag.as_bytes());
                }
                if data.len() + 32 > MAX_BYTES {
                    return Err(SIZE);
                }
            }
        }
        if !self.sets.is_empty() || self.next_set > 1 || !self.orders.is_empty() {
            self.write_sets(&mut data)?;
        }
        if !self.orders.is_empty() {
            data.extend((self.orders.len() as u32).to_le_bytes());
            for (owner, order) in &self.orders {
                data.extend(owner.to_le_bytes());
                data.extend((order.len() as u32).to_le_bytes());
                for id in order {
                    data.extend(id.to_le_bytes());
                }
            }
            if data.len() + 32 > MAX_BYTES {
                return Err(SIZE);
            }
        }
        if portable {
            if data.len() + PORTABLE.len() + 32 > MAX_BYTES {
                return Err(SIZE);
            }
            data.splice(..0, *PORTABLE);
        }
        data.extend(sha256(&data));
        Ok(data)
    }

    fn decode(mut data: &[u8], dir: &Path) -> Option<Self> {
        let portable = data.starts_with(PORTABLE);
        if portable {
            data = &data[PORTABLE.len()..];
        }
        let mut saw_local = false;
        let mut remaining = MAX_BYTES;
        let schema = field::<8>(&mut data)?;
        if schema != MAGIC && schema != ANNOTATED && schema != WITH_SETS && schema != ORDERED {
            return None;
        }
        let next = u64::from_le_bytes(*field(&mut data)?);
        let active = u32::from_le_bytes(*field(&mut data)?) as usize;
        let removed = u32::from_le_bytes(*field(&mut data)?) as usize;
        if next == 0 || active > LIMIT || removed > LIMIT {
            return None;
        }
        let mut ids = HashSet::new();
        let mut digests = HashSet::new();
        let mut group = |count| {
            let mut songs = Vec::with_capacity(count);
            let mut paths = HashSet::new();
            let mut previous = 0;
            for _ in 0..count {
                let id = u64::from_le_bytes(*field(&mut data)?);
                let favorite = match field(&mut data)? {
                    [0] => false,
                    [1] => true,
                    _ => return None,
                };
                let digest = *field(&mut data)?;
                let title = text(&mut data)?;
                let raw = text(&mut data)?;
                let path = if portable && !Path::new(raw).is_absolute() {
                    if !managed_name(raw, id, &digest) {
                        return None;
                    }
                    saw_local = true;
                    // Push validated components individually, including on verbatim Windows roots.
                    dir.join(raw.split('/').collect::<PathBuf>())
                } else {
                    PathBuf::from(raw)
                };
                remaining = remaining.checked_sub(path.to_str()?.len())?;
                if id <= previous
                    || id >= next
                    || !ids.insert(id)
                    || !digests.insert(digest)
                    || !valid_title(title)
                    || !paths.insert(path_key(&path).ok()?)
                {
                    return None;
                }
                previous = id;
                songs.push(Song {
                    id,
                    favorite,
                    digest,
                    title: title.into(),
                    path,
                });
            }
            Some(songs)
        };
        let songs = group(active)?;
        let removed = group(removed)?;
        if portable != saw_local {
            return None;
        }
        let mut details = BTreeMap::new();
        if schema != MAGIC {
            let count = u32::from_le_bytes(*field(&mut data)?) as usize;
            if (count == 0 && schema == ANNOTATED) || count > ids.len() {
                return None;
            }
            let mut previous = 0;
            for _ in 0..count {
                let id = u64::from_le_bytes(*field(&mut data)?);
                let [checked, n] = *field(&mut data)?;
                if id <= previous
                    || !ids.contains(&id)
                    || checked > 1
                    || n as usize > TAG_LIMIT
                    || (n == 0 && checked == 0)
                {
                    return None;
                }
                previous = id;
                let mut tags = Vec::with_capacity(n as usize);
                let mut keys = HashSet::new();
                for _ in 0..n {
                    let [len] = *field(&mut data)?;
                    let (raw, rest) = data.split_at_checked(len as usize)?;
                    data = rest;
                    let tag = std::str::from_utf8(raw).ok()?;
                    if !valid_tag(tag) || !keys.insert(tag.to_lowercase()) {
                        return None;
                    }
                    tags.push(tag.to_owned());
                }
                details.insert(
                    id,
                    Details {
                        checked: checked == 1,
                        tags,
                    },
                );
            }
        }
        let mut index = Self {
            next,
            songs,
            removed,
            details,
            next_set: 1,
            sets: Vec::new(),
            exclusion: None,
            orders: BTreeMap::new(),
        };
        if schema == WITH_SETS || schema == ORDERED {
            index.read_sets(&mut data, &ids, schema == ORDERED)?;
        }
        if schema == ORDERED {
            index.read_orders(&mut data)?;
        }
        data.is_empty().then_some(index)
    }
}
