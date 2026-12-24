//! Playback order is independent of library membership. Persist IDs and
//! the expected content hashes, never paths or a command to resume playback.
//! Removing a song from the library does not implicitly remove it here.
use crate::library::Song;
use pianino_midi::project_file::sha256;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

#[cfg(test)]
#[path = "queue/tests.rs"]
mod tests;

#[path = "queue/transaction.rs"]
pub(crate) mod transaction;

const LIMIT: usize = 10_000;
const MAGIC: &[u8; 8] = b"PNQUEUE1";
const HEADER: usize = 8 + 4 + 8 + 8 + 1 + 1;
const ITEM: usize = 8 + 32 + 1;
const MAX_BYTES: usize = HEADER + LIMIT * (ITEM + 8) + 32;
const BAD: &str = "Очередь повреждена или имеет неизвестную версию.";
const FULL: &str = "В очереди помещается до 10 000 композиций.";
const IO: &str = "Проверьте доступ к папке очереди и свободное место.";
const CONFLICT: &str = "Очередь изменена в другом окне. Откройте её заново.";
const CHANGED: &str = "Версия композиции изменилась. Уберите её из очереди и добавьте заново.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: u64,
    pub digest: [u8; 32],
    pub speed: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Repeat {
    #[default]
    Off = 0,
    One = 1,
    All = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Play,
    Next,
    Previous,
    Ended,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    pub items: Vec<Item>,
    pub current: Option<u64>,
    /// Original source frames, independent of the requested playback speed.
    pub position: u64,
    pub repeat: Repeat,
    pub shuffle: bool,
    // Order alone is sufficient. Speed changes always belong to the item.
    original: Vec<u64>,
}

fn speed_ok(speed: u8) -> bool {
    (50..=150).contains(&speed) && speed.is_multiple_of(5)
}

impl Queue {
    /// The old library's playback switches, not its active queue. A newly
    /// imported profile starts with no items, cursor, position or old order.
    #[allow(dead_code)]
    pub(crate) fn migration_preferences(
        repeat: Repeat,
        shuffle: bool,
    ) -> Result<Vec<u8>, &'static str> {
        Self {
            repeat,
            shuffle,
            ..Self::default()
        }
        .encode()
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.items.len() > LIMIT {
            return Err(FULL);
        }
        let mut ids = HashSet::new();
        let mut digests = HashSet::new();
        for item in &self.items {
            if item.id == 0
                || !ids.insert(item.id)
                || !digests.insert(item.digest)
                || !speed_ok(item.speed)
            {
                return Err(BAD);
            }
        }
        if self
            .current
            .map_or(self.position != 0, |id| !ids.contains(&id))
        {
            return Err(BAD);
        }
        if self.shuffle {
            if self.original.len() != ids.len() || !self.original.iter().all(|id| ids.remove(id)) {
                return Err(BAD);
            }
        } else if !self.original.is_empty() {
            return Err(BAD);
        }
        Ok(())
    }

    /// The caller supplies the displayed selection order. A request to
    /// play next also moves queued songs, retaining their individual speeds.
    pub fn add(&mut self, songs: &[&Song], next: bool) -> Result<usize, String> {
        self.validate()?;
        let mut by_id: HashMap<_, _> = self.items.iter().map(|i| (i.id, i.clone())).collect();
        let mut digests: HashSet<_> = self.items.iter().map(|i| i.digest).collect();
        let mut marked = HashSet::new();
        let mut group = Vec::new();
        for song in songs {
            if song.id == 0 {
                return Err(BAD.into());
            }
            if let Some(old) = by_id.get(&song.id) {
                if old.digest != song.digest {
                    return Err(CHANGED.into());
                }
                if !next || self.current == Some(song.id) {
                    continue;
                }
            } else {
                if !digests.insert(song.digest) {
                    continue;
                }
                if by_id.len() == LIMIT {
                    return Err(FULL.into());
                }
                by_id.insert(
                    song.id,
                    Item {
                        id: song.id,
                        digest: song.digest,
                        speed: 100,
                    },
                );
            }
            if marked.insert(song.id) {
                group.push(song.id);
            }
        }
        if group.is_empty() {
            return Ok(0);
        }
        let current = self.current;
        let place = |order: &mut Vec<u64>| {
            if next {
                order.retain(|id| !marked.contains(id));
                let at = order
                    .iter()
                    .position(|&id| Some(id) == current)
                    .map_or(0, |i| i + 1);
                order.splice(at..at, group.iter().copied());
            } else {
                order.extend_from_slice(&group);
            }
        };
        let mut order = self.items.iter().map(|i| i.id).collect();
        place(&mut order);
        if self.shuffle {
            place(&mut self.original);
        }
        self.items = order
            .into_iter()
            .map(|id| by_id.remove(&id).expect("validated ID"))
            .collect();
        Ok(group.len())
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
        self.original.retain(|&i| i != id);
        if self.current == Some(id) {
            self.current = None;
            self.position = 0;
        }
    }

    pub fn set_speed(&mut self, id: u64, speed: u8) -> Result<(), String> {
        if !speed_ok(speed) {
            return Err("Выберите темп от 50 до 150 % с шагом 5 %.".into());
        }
        self.items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or("Выберите композицию в очереди.")?
            .speed = speed;
        Ok(())
    }

    /// Produce a finite attempt list even if the entire library is offline.
    /// Only an automatic advance respects the repeat boundary.
    pub fn candidates(&self, step: Step, selected: Option<u64>) -> Vec<u64> {
        let n = self.items.len();
        if n == 0 {
            return Vec::new();
        }
        let index = |id| self.items.iter().position(|item| item.id == id);
        let current = self.current.and_then(index);
        let start = match step {
            Step::Play => match selected.or(self.current) {
                Some(id) => match index(id) {
                    Some(i) => i,
                    None => return Vec::new(),
                },
                None => 0,
            },
            Step::Next => current.map_or(0, |i| (i + 1) % n),
            Step::Previous => current.map_or(n - 1, |i| (i + n - 1) % n),
            Step::Ended => {
                let Some(i) = current else { return Vec::new() };
                match self.repeat {
                    Repeat::Off => return self.items[i + 1..].iter().map(|t| t.id).collect(),
                    Repeat::One => return vec![self.items[i].id],
                    Repeat::All => (i + 1) % n,
                }
            }
        };
        (0..n)
            .map(|offset| {
                let i = if step == Step::Previous {
                    (start + n - offset) % n
                } else {
                    (start + offset) % n
                };
                self.items[i].id
            })
            .collect()
    }

    pub fn toggle_shuffle(&mut self, mut seed: u64) {
        if self.shuffle {
            let ranks: HashMap<_, _> = self
                .original
                .drain(..)
                .enumerate()
                .map(|(i, id)| (id, i))
                .collect();
            self.items
                .sort_by_key(|t| ranks.get(&t.id).copied().unwrap_or(usize::MAX));
        } else {
            self.original = self.items.iter().map(|t| t.id).collect();
            // One Fisher-Yates permutation per activation. Keep the current
            // song at the head so every other song is reachable with repeat off.
            if seed == 0 {
                seed = 0x243f6a8885a308d3;
            }
            for i in (1..self.items.len()).rev() {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                self.items.swap(i, (seed % (i as u64 + 1)) as usize);
            }
            if let Some(i) = self.items.iter().position(|t| Some(t.id) == self.current) {
                self.items.rotate_left(i);
            }
            // A random draw can reproduce the old order. If there are two
            // movable songs, make shuffle visible without moving the playing one.
            let start = usize::from(self.current.is_some());
            if self.items.len() >= start + 2
                && self
                    .items
                    .iter()
                    .map(|t| t.id)
                    .eq(self.original.iter().copied())
            {
                self.items[start..].rotate_left(1);
            }
        }
        self.shuffle = !self.shuffle;
    }

    fn encode(&self) -> Result<Vec<u8>, &'static str> {
        self.validate()?;
        let mut bytes = MAGIC.to_vec();
        bytes.extend((self.items.len() as u32).to_le_bytes());
        bytes.extend(self.current.unwrap_or(0).to_le_bytes());
        bytes.extend(self.position.to_le_bytes());
        bytes.extend([self.repeat as u8, self.shuffle as u8]);
        for item in &self.items {
            bytes.extend(item.id.to_le_bytes());
            bytes.extend(item.digest);
            bytes.push(item.speed);
        }
        for id in &self.original {
            bytes.extend(id.to_le_bytes());
        }
        bytes.extend(sha256(&bytes));
        Ok(bytes)
    }

    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        if !(HEADER + 32..=MAX_BYTES).contains(&bytes.len()) {
            return None;
        }
        let (data, hash) = bytes.split_last_chunk::<32>()?;
        if &data[..8] != MAGIC || sha256(data) != *hash {
            return None;
        }
        let count = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
        let id = u64::from_le_bytes(data[12..20].try_into().ok()?);
        let position = u64::from_le_bytes(data[20..28].try_into().ok()?);
        let repeat = match data[28] {
            0 => Repeat::Off,
            1 => Repeat::One,
            2 => Repeat::All,
            _ => return None,
        };
        let shuffle = match data[29] {
            0 => false,
            1 => true,
            _ => return None,
        };
        if count > LIMIT || data.len() != HEADER + count * (ITEM + usize::from(shuffle) * 8) {
            return None;
        }
        let (records, order) = data[HEADER..].split_at(count * ITEM);
        let mut items = Vec::with_capacity(count);
        for row in records.chunks_exact(ITEM) {
            items.push(Item {
                id: u64::from_le_bytes(row[..8].try_into().ok()?),
                digest: row[8..40].try_into().ok()?,
                speed: row[40],
            });
        }
        let mut original = Vec::new();
        for row in order.chunks_exact(8) {
            original.push(u64::from_le_bytes(row.try_into().ok()?));
        }
        let q = Self {
            items,
            current: (id != 0).then_some(id),
            position,
            repeat,
            shuffle,
            original,
        };
        q.validate().ok()?;
        Some(q)
    }
}

#[derive(Debug)]
pub struct Store {
    path: PathBuf,
    // An exact revision is bounded by 490,062 bytes.
    previous: Option<Vec<u8>>,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    match fs::symlink_metadata(path) {
        Ok(meta) if transaction::ordinary_file(&meta) && meta.len() <= MAX_BYTES as u64 => (),
        Ok(_) => return Err(BAD),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO),
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| IO)?;
    Ok(Some(bytes))
}

impl Store {
    pub fn open(dir: PathBuf) -> Result<(Self, Queue), String> {
        let path = dir.join("queue.pnq");
        let previous = read(&path)?;
        let queue = match &previous {
            Some(bytes) => Queue::decode(bytes).ok_or(BAD)?,
            None => Queue::default(),
        };
        Ok((Self { path, previous }, queue))
    }

    /// Read-only notice. Do not acquire a writer lease, move an interrupted
    /// attempt or change the restored queue just by opening the panel.
    pub fn interrupted_notice(&self) -> Option<&'static str> {
        transaction::notice(&self.path.with_extension("pnq.writing"))
    }

    pub fn save(&mut self, q: &Queue) -> Result<(), String> {
        let bytes = q.encode()?;
        let verify = || {
            if read(&self.path)? == self.previous {
                Ok(())
            } else {
                Err(CONFLICT)
            }
        };
        if self.previous.as_ref() == Some(&bytes) {
            return verify().map_err(Into::into);
        }
        // Refuse a known stale revision before creating even a lease file.
        // The second check under the writer lease is still mandatory.
        verify()?;
        let parent = self.path.parent().ok_or(IO)?;
        fs::create_dir_all(parent).map_err(|_| IO)?;
        let _lease = transaction::Lease::acquire(parent)?;
        verify()?;
        let stage = self.path.with_extension("pnq.writing");
        // The old protocol used a regular file. New versions reserve the
        // same name with a directory, so old writers still refuse to race.
        // Preserve an interrupted new directory before a new explicit write.
        transaction::preserve_interrupted(parent, &stage)?;
        let pending = transaction::Pending::create(&stage)?;
        let result = (|| {
            pending.write(&bytes)?;
            verify()?;
            pending.verify(&bytes)?;
            if self.previous.is_some()
                && fs::metadata(&self.path)
                    .map_err(|_| IO)?
                    .permissions()
                    .readonly()
            {
                return Err(IO);
            }
            pending.publish(&self.path, self.previous.is_none())
        })();
        // Cleanup is limited to our new directory. A hard process exit
        // retains it for the next explicit save. Publication is authoritative
        // even if retiring an empty stage fails.
        pending.retire_matching(&bytes);
        result?;
        self.previous = Some(bytes);
        Ok(())
    }
}
