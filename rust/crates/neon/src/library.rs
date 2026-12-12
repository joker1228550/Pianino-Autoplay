//! Local music index. Paths and titles are metadata, never an identity.
//! The caller validates selected files and hashes the exact bytes it opened.
//! Opening the index never follows any song path or launches playback.
//! IDs increase in insertion order and are not recycled after deletion.
//! One removal group survives restart. Explicitly adding a removed digest
//! restores that entry's identity and leaves the rest available to undo.
use pianino_midi::project_file::sha256;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

#[cfg(test)]
mod tests;

pub type Id = u64;
type Digest = [u8; 32];

const MAGIC: &[u8; 8] = b"PNMUSIC1";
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub id: Id,
    pub title: String,
    pub path: PathBuf,
    pub favorite: bool,
    pub digest: Digest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Index {
    next: Id,
    songs: Vec<Song>,
    removed: Vec<Song>,
}

#[derive(Debug)]
pub struct Library {
    path: PathBuf,
    revision: Option<Digest>,
    index: Index,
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

impl Library {
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        let path = dir.join("music.pnlib");
        let (index, revision) = match read(&path)? {
            Some(data) => (
                Index::decode(&data[..data.len() - 32]).ok_or(BAD)?,
                Some(digest(&data)),
            ),
            None => (
                Index {
                    next: 1,
                    songs: Vec::new(),
                    removed: Vec::new(),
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

    pub fn can_undo(&self) -> bool {
        !self.index.removed.is_empty()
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
                    song.path = path;
                    changed += 1;
                }
                continue;
            }
            if next.songs.len() == LIMIT {
                return Err(FULL.into());
            }
            let song = if let Some(old) = removed.get(&digest) {
                Song {
                    path,
                    ..(*old).clone()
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
        next.songs
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(UNKNOWN)?
            .digest = digest;
        self.commit(next)
    }

    fn selected(&self, ids: &[Id]) -> Result<HashSet<Id>, String> {
        if ids.is_empty() || ids.len() > LIMIT {
            return Err(UNKNOWN.into());
        }
        let selected: HashSet<_> = ids.iter().copied().collect();
        if self
            .songs()
            .iter()
            .filter(|s| selected.contains(&s.id))
            .count()
            != selected.len()
        {
            return Err(UNKNOWN.into());
        }
        Ok(selected)
    }

    fn commit(&mut self, next: Index) -> Result<(), String> {
        let verify = || {
            if read(&self.path)?.as_deref().map(digest) != self.revision {
                return Err(CONFLICT);
            }
            Ok(())
        };
        if next == self.index {
            return verify().map_err(Into::into);
        }
        let data = next.encode()?;
        fs::create_dir_all(self.path.parent().ok_or(ACCESS)?).map_err(|_| ACCESS)?;
        // An exclusive same-directory stage serializes cooperating writers.
        // Keep pre-existing stages, even if left behind by a crashed process.
        let stage = self.path.with_extension("pnlib.writing");
        let mut opts = File::options();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&stage).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => {
                "В папке есть незавершённая запись music.pnlib.writing. Индекс не изменён."
            }
            _ => ACCESS,
        })?;
        let result = (|| {
            file.write_all(&data)
                .and_then(|_| file.sync_all())
                .map_err(|_| ACCESS)?;
            drop(file);
            verify()?;
            if self.revision.is_none() {
                fs::hard_link(&stage, &self.path).map_err(|_| ACCESS)
            } else {
                if fs::metadata(&self.path)
                    .map_err(|_| ACCESS)?
                    .permissions()
                    .readonly()
                {
                    return Err(ACCESS);
                }
                fs::rename(&stage, &self.path).map_err(|_| ACCESS)
            }
        })();
        if result.is_err() || self.revision.is_none() {
            let _ = fs::remove_file(stage);
        }
        result?;
        self.revision = Some(digest(&data));
        self.index = next;
        Ok(())
    }
}

// Little endian header, ordered live and removed records, SHA-256 of all
// preceding bytes. Each title and path is prefixed with its UTF-8 byte count.
fn digest(data: &[u8]) -> Digest {
    *data.last_chunk().expect("encoded or verified library")
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= MAX_BYTES as u64 => (),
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

impl Index {
    fn encode(&self) -> Result<Vec<u8>, &'static str> {
        let mut data = MAGIC.to_vec();
        data.extend(self.next.to_le_bytes());
        data.extend((self.songs.len() as u32).to_le_bytes());
        data.extend((self.removed.len() as u32).to_le_bytes());
        for song in self.songs.iter().chain(&self.removed) {
            data.extend(song.id.to_le_bytes());
            data.push(song.favorite as u8);
            data.extend(song.digest);
            for s in [song.title.as_str(), song.path.to_str().ok_or(INVALID_PATH)?] {
                if data.len() + 4 + s.len() + 32 > MAX_BYTES {
                    return Err(SIZE);
                }
                data.extend((s.len() as u32).to_le_bytes());
                data.extend(s.as_bytes());
            }
        }
        data.extend(sha256(&data));
        Ok(data)
    }

    fn decode(mut data: &[u8]) -> Option<Self> {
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
        if field(&mut data)? != MAGIC {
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
                let path = PathBuf::from(text(&mut data)?);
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
        data.is_empty().then_some(Self {
            next,
            songs,
            removed,
        })
    }
}
