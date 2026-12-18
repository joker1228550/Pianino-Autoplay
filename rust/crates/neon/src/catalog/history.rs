//! Bounded, versioned catalog state. The legacy download queue and browser
//! profiles are never read or overwritten by this independent history store.
use super::{Query, SourceId};
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const FILE_NAME: &str = "catalog-history.bin";
pub const MAX_HISTORY: usize = 10;
pub const MAX_BYTES: usize = 192 * 1024;
const MAGIC: &[u8; 8] = b"PNCAT001";
const BAD: &str = "История каталога повреждена. Исходный файл сохранён.";
const IO: &str = "Не удалось прочитать или сохранить историю каталога.";
const CHANGED: &str = "История каталога уже изменена. Откройте каталог снова.";
const BUSY: &str = "История каталога уже сохраняется. Повторите позже.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedView {
    pub query: Query,
    pub selected: Option<String>,
    pub top: Option<String>,
}

impl SavedView {
    fn validate(&self) -> Result<(), &'static str> {
        self.query.validate()?;
        for id in [&self.selected, &self.top].into_iter().flatten() {
            if self.query.source.page_url(id)? != *id {
                return Err(BAD);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    entries: Vec<Query>,
    views: [Option<SavedView>; 8],
}

impl History {
    pub fn entries(&self) -> &[Query] {
        &self.entries
    }

    pub fn get(&self, index: usize) -> Option<&Query> {
        self.entries.get(index)
    }

    pub fn remember(&mut self, mut query: Query) -> Result<(), &'static str> {
        query.search = query.search.trim().to_owned();
        query.validate()?;
        self.entries
            .retain(|previous| !previous.same_search(&query));
        self.entries.insert(0, query);
        self.entries.truncate(MAX_HISTORY);
        Ok(())
    }

    pub fn view(&self, source: SourceId) -> Option<&SavedView> {
        self.views[source.index()].as_ref()
    }

    pub fn set_view(
        &mut self,
        query: Query,
        selected: Option<String>,
        top: Option<String>,
    ) -> Result<(), &'static str> {
        let source = query.source;
        let view = SavedView {
            query,
            selected,
            top,
        };
        view.validate()?;
        self.views[source.index()] = Some(view);
        Ok(())
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.views.fill(None);
    }

    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        if self.entries.len() > MAX_HISTORY {
            return Err(BAD);
        }
        let mut bytes = MAGIC.to_vec();
        bytes.push(self.entries.len() as u8);
        for (index, query) in self.entries.iter().enumerate() {
            if self.entries[..index]
                .iter()
                .any(|previous| previous.same_search(query))
            {
                return Err(BAD);
            }
            put_query(&mut bytes, query)?;
        }
        bytes.push(self.views.iter().flatten().count() as u8);
        for view in self.views.iter().flatten() {
            view.validate()?;
            put_query(&mut bytes, &view.query)?;
            for id in [&view.selected, &view.top] {
                bytes.push(u8::from(id.is_some()));
                if let Some(id) = id {
                    put_text(&mut bytes, id)?;
                }
            }
        }
        if bytes.len() > MAX_BYTES - 32 {
            return Err(BAD);
        }
        bytes.extend_from_slice(&sha256(&bytes));
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if !(42..=MAX_BYTES).contains(&bytes.len()) || !bytes.starts_with(MAGIC) {
            return Err(BAD);
        }
        let (body, checksum) = bytes.split_at(bytes.len() - 32);
        if sha256(body).as_slice() != checksum {
            return Err(BAD);
        }
        let mut reader = Reader(&body[8..]);
        let count = usize::from(reader.byte()?);
        if count > MAX_HISTORY {
            return Err(BAD);
        }
        let mut history = Self::default();
        for _ in 0..count {
            let query = reader.query()?;
            if history
                .entries
                .iter()
                .any(|previous| previous.same_search(&query))
            {
                return Err(BAD);
            }
            history.entries.push(query);
        }
        let count = usize::from(reader.byte()?);
        if count > SourceId::ALL.len() {
            return Err(BAD);
        }
        for _ in 0..count {
            let query = reader.query()?;
            let source = query.source;
            if history.views[source.index()].is_some() {
                return Err(BAD);
            }
            let mut position = || match reader.byte()? {
                0 => Ok(None),
                1 => Ok(Some(reader.text()?)),
                _ => Err(BAD),
            };
            let selected = position()?;
            let top = position()?;
            history.set_view(query, selected, top).map_err(|_| BAD)?;
        }
        if !reader.0.is_empty() {
            return Err(BAD);
        }
        Ok(history)
    }
}

fn put_text(bytes: &mut Vec<u8>, text: &str) -> Result<(), &'static str> {
    let len = u16::try_from(text.len()).map_err(|_| BAD)?;
    bytes.extend_from_slice(&len.to_le_bytes());
    bytes.extend_from_slice(text.as_bytes());
    Ok(())
}

fn put_query(bytes: &mut Vec<u8>, query: &Query) -> Result<(), &'static str> {
    query.validate()?;
    if query.search.trim() != query.search {
        return Err(BAD);
    }
    bytes.extend_from_slice(&[query.source as u8, query.sort, query.period, query.filter]);
    bytes.extend_from_slice(&query.page.to_le_bytes());
    put_text(bytes, &query.search)
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, &'static str> {
        let (&value, tail) = self.0.split_first().ok_or(BAD)?;
        self.0 = tail;
        Ok(value)
    }

    fn word(&mut self) -> Result<u16, &'static str> {
        Ok(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    fn text(&mut self) -> Result<String, &'static str> {
        let len = usize::from(self.word()?);
        let value = std::str::from_utf8(self.0.get(..len).ok_or(BAD)?).map_err(|_| BAD)?;
        self.0 = &self.0[len..];
        Ok(value.to_owned())
    }

    fn query(&mut self) -> Result<Query, &'static str> {
        let query = Query {
            source: SourceId::from_index(usize::from(self.byte()?)).ok_or(BAD)?,
            sort: self.byte()?,
            period: self.byte()?,
            filter: self.byte()?,
            page: self.word()?,
            search: self.text()?,
        };
        query.validate().map_err(|_| BAD)?;
        if query.search.trim() != query.search {
            return Err(BAD);
        }
        Ok(query)
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO),
    };
    if !metadata.is_file() || metadata.len() > MAX_BYTES as u64 {
        return Err(BAD);
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| IO)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.len() > MAX_BYTES {
        return Err(BAD);
    }
    Ok(Some(bytes))
}

/// A loaded store owns an exact read token. A second process/window cannot
/// overwrite changes published since that read; failed writes retain history.
pub struct Store {
    path: PathBuf,
    expected: Option<Vec<u8>>,
}

impl Store {
    pub fn load(path: PathBuf) -> Result<(Self, History), &'static str> {
        let expected = read(&path)?;
        let history = expected
            .as_deref()
            .map(History::decode)
            .transpose()?
            .unwrap_or_default();
        Ok((Self { path, expected }, history))
    }

    pub fn save(&mut self, history: &History) -> Result<(), &'static str> {
        let bytes = history.encode()?;
        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or(IO)?;
        fs::create_dir_all(parent).map_err(|_| IO)?;
        let mut staged = self.path.as_os_str().to_owned();
        staged.push(".catalog-writing");
        let staged = PathBuf::from(staged);
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    BUSY
                } else {
                    IO
                }
            })?;
        let result = (|| {
            if read(&self.path)? != self.expected {
                return Err(CHANGED);
            }
            if self.expected.as_deref() == Some(bytes.as_slice()) {
                drop(output);
                fs::remove_file(&staged).map_err(|_| IO)?;
                return Ok(());
            }
            output
                .write_all(&bytes)
                .and_then(|()| output.sync_all())
                .map_err(|_| IO)?;
            drop(output);
            if read(&self.path)? != self.expected {
                return Err(CHANGED);
            }
            fs::rename(&staged, &self.path).map_err(|_| IO)?;
            self.expected = Some(bytes);
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(staged);
        }
        result
    }
}
