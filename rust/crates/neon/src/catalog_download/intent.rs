//! A single bounded prepared project, written before the library transaction.
//! Online Sequencer retains PNCDL001 byte-for-byte; Virtual Piano uses the
//! provider-bound PNCDL002 with longer canonical URLs. Both share one file
//! and owner. This journal is never imported as queue metadata and no
//! unverified file is removed during recovery.
use super::execution;
use crate::{catalog_queue::Job, library::Id};
use pianino_midi::project_file::sha256;
use pianino_neon::catalog::SourceId;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) const FILE_NAME: &str = "catalog-download-prepared.bin";
const STAGE_NAME: &str = "catalog-download-prepared.writing";
const MAGIC: &[u8; 8] = b"PNCDL001";
const VIRTUAL_MAGIC: &[u8; 8] = b"PNCDL002";
// A stable wire tag, independent of SourceId's UI ordering.
const VIRTUAL_PROVIDER: u8 = 2;
const VIRTUAL_URL_UNITS: usize = 1024;
// The bridge emits one unedited PNPROJ01 around at most 32 MiB of JSON.
pub(super) const MAX_SNAPSHOT: usize = 32 * 1024 * 1024 + 1024;
const MAX_BYTES: usize = MAX_SNAPSHOT + 128 * 1024;
const BAD: &str = "Подготовленное задание повреждено или изменено. Исходные файлы сохранены; публикация остановлена.";
const IO: &str = "Не удалось сохранить подготовленное задание. Проверьте доступ и свободное место.";
const CHANGED: &str =
    "Подготовленное задание изменено другим процессом. Файлы сохранены; публикация остановлена.";

#[cfg(test)]
#[path = "intent_tests.rs"]
mod tests;

#[derive(Clone, Debug)]
pub(super) struct Record {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub collection_id: Option<String>,
    pub collection_name: Option<String>,
    pub attempts: i32,
    pub created_ticks: i64,
    pub destination: Option<Id>,
    pub music: String,
    pub snapshot: Arc<[u8]>,
    pub published: Option<Id>,
    pub canceled: bool,
}

impl Record {
    pub(super) fn new(
        job: &Job,
        destination: Option<Id>,
        music: String,
        snapshot: Arc<[u8]>,
    ) -> Self {
        Self {
            id: job.id.clone(),
            url: job.url.clone(),
            title: job.title.clone(),
            collection_id: job.collection_id.clone(),
            collection_name: job.collection_name.clone(),
            attempts: job.attempts,
            created_ticks: job.created_utc_ticks,
            destination,
            music,
            snapshot,
            published: None,
            canceled: false,
        }
    }

    pub(super) fn matches(&self, job: &Job) -> bool {
        self.id == job.id
            && self.url == job.url
            && self.title == job.title
            && self.collection_id == job.collection_id
            && self.collection_name == job.collection_name
            && self.attempts == job.attempts
            && self.created_ticks == job.created_utc_ticks
    }

    pub(super) fn title(&self) -> &str {
        self.title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.url)
    }

    pub(super) fn digest(&self) -> [u8; 32] {
        sha256(&self.snapshot)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Saved {
    pub record: Record,
    fingerprint: [u8; 32],
    staged: bool,
    prior: Option<[u8; 32]>,
}

pub(super) struct Store {
    path: PathBuf,
    stage: PathBuf,
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("Подготовка задания отменена.".into())
    } else {
        Ok(())
    }
}

fn raw(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO.into()),
    };
    if !metadata.is_file() || metadata.len() > MAX_BYTES as u64 {
        return Err(BAD.into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| IO)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.len() > MAX_BYTES {
        return Err(BAD.into());
    }
    Ok(Some(bytes))
}

impl Store {
    pub(super) fn new(directory: &Path) -> Self {
        Self {
            path: directory.join(FILE_NAME),
            stage: directory.join(STAGE_NAME),
        }
    }

    pub(super) fn load(&self) -> Result<Option<Saved>, String> {
        let current = raw(&self.path)?;
        if let Some(bytes) = raw(&self.stage)? {
            let record = decode(&bytes)?;
            let prior = if let Some(previous) = current {
                if !transition(&decode(&previous)?, &record) {
                    return Err(CHANGED.into());
                }
                Some(sha256(&previous))
            } else {
                None
            };
            return Ok(Some(Saved {
                record,
                fingerprint: sha256(&bytes),
                staged: true,
                prior,
            }));
        }
        current
            .map(|bytes| {
                let record = decode(&bytes)?;
                Ok(Saved {
                    record,
                    fingerprint: sha256(&bytes),
                    staged: false,
                    prior: None,
                })
            })
            .transpose()
    }

    /// The owner validates the exact queue identity before promoting a stage.
    pub(super) fn adopt(&self, mut saved: Saved) -> Result<Saved, String> {
        if saved.staged {
            self.verify(&saved)?;
            fs::rename(&self.stage, &self.path).map_err(|_| IO)?;
            saved.staged = false;
            saved.prior = None;
        }
        Ok(saved)
    }

    pub(super) fn verify(&self, saved: &Saved) -> Result<(), String> {
        let path = if saved.staged {
            &self.stage
        } else {
            &self.path
        };
        if raw(path)?.is_none_or(|bytes| sha256(&bytes) != saved.fingerprint)
            || saved.staged && raw(&self.path)?.as_deref().map(sha256) != saved.prior
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub(super) fn install(&self, record: Record, cancel: &AtomicBool) -> Result<Saved, String> {
        execution::validate_with_cancel(&record.snapshot, &record.url, cancel)?;
        self.write(record, None, cancel)
    }

    pub(super) fn published(&self, saved: &Saved, id: Id) -> Result<Saved, String> {
        if id == 0
            || saved.record.canceled
            || saved.staged
            || saved
                .record
                .published
                .is_some_and(|previous| previous != id)
        {
            return Err(BAD.into());
        }
        let mut record = saved.record.clone();
        record.published = Some(id);
        self.write(record, Some(saved.fingerprint), &AtomicBool::new(false))
    }

    pub(super) fn canceled(&self, saved: &Saved) -> Result<Saved, String> {
        if saved.record.published.is_some() || saved.staged {
            return Err(BAD.into());
        }
        let mut record = saved.record.clone();
        record.canceled = true;
        self.write(record, Some(saved.fingerprint), &AtomicBool::new(false))
    }

    fn write(
        &self,
        record: Record,
        expected: Option<[u8; 32]>,
        cancel: &AtomicBool,
    ) -> Result<Saved, String> {
        check(cancel)?;
        let bytes = encode(&record)?;
        let fingerprint = sha256(&bytes);
        if raw(&self.path)?.as_deref().map(sha256) != expected {
            return Err(CHANGED.into());
        }
        fs::create_dir_all(self.path.parent().ok_or(IO)?).map_err(|_| IO)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.stage)
            .map_err(|_| {
                "Подготовленное задание уже записывается. Существующая копия сохранена.".to_owned()
            })?;
        let result = (|| {
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|_| IO)?;
            drop(file);
            check(cancel)?;
            if raw(&self.path)?.as_deref().map(sha256) != expected {
                return Err(CHANGED.into());
            }
            if raw(&self.stage)?.as_deref().map(sha256) != Some(fingerprint) {
                return Err(CHANGED.into());
            }
            fs::rename(&self.stage, &self.path).map_err(|_| IO)?;
            Ok(Saved {
                record,
                fingerprint,
                staged: false,
                prior: None,
            })
        })();
        if result.is_err()
            && raw(&self.stage).ok().flatten().as_deref().map(sha256) == Some(fingerprint)
        {
            let _ = fs::remove_file(&self.stage);
        }
        result
    }

    pub(super) fn clear(&self, saved: &Saved) -> Result<(), String> {
        if saved.staged {
            return Err(BAD.into());
        }
        self.verify(saved)?;
        fs::remove_file(&self.path).map_err(|_| IO.into())
    }
}

fn string(out: &mut Vec<u8>, value: &str, units: usize) -> Result<(), String> {
    if value.encode_utf16().count() > units {
        return Err(BAD.into());
    }
    let length = u32::try_from(value.len()).map_err(|_| BAD)?;
    out.extend(length.to_le_bytes());
    out.extend(value.as_bytes());
    Ok(())
}

fn optional(out: &mut Vec<u8>, value: Option<&str>, units: usize) -> Result<(), String> {
    match value {
        Some(value) => {
            out.push(1);
            string(out, value, units)?;
        }
        None => out.push(0),
    }
    Ok(())
}

fn encode(record: &Record) -> Result<Vec<u8>, String> {
    if record.id.trim().is_empty()
        || record.attempts <= 0
        || record.created_ticks < 0
        || record.destination == Some(0)
        || record.published == Some(0)
        || record.canceled && record.published.is_some()
        || record.snapshot.is_empty()
        || record.snapshot.len() > MAX_SNAPSHOT
        || !Path::new(&record.music).is_absolute()
    {
        return Err(BAD.into());
    }
    let mut bytes = Vec::new();
    let url_units = match execution::provider(&record.url)? {
        SourceId::OnlineSequencer => {
            bytes.extend(MAGIC);
            128
        }
        SourceId::VirtualPiano => {
            bytes.extend(VIRTUAL_MAGIC);
            bytes.push(VIRTUAL_PROVIDER);
            VIRTUAL_URL_UNITS
        }
        _ => return Err(BAD.into()),
    };
    string(&mut bytes, &record.id, 64)?;
    string(&mut bytes, &record.url, url_units)?;
    optional(&mut bytes, record.title.as_deref(), 8192)?;
    optional(&mut bytes, record.collection_id.as_deref(), 128)?;
    optional(&mut bytes, record.collection_name.as_deref(), 512)?;
    string(&mut bytes, &record.music, 32768)?;
    bytes.extend(record.attempts.to_le_bytes());
    bytes.extend(record.created_ticks.to_le_bytes());
    bytes.extend(record.destination.unwrap_or(0).to_le_bytes());
    bytes.extend(record.published.unwrap_or(0).to_le_bytes());
    bytes.push(u8::from(record.canceled));
    bytes.extend((record.snapshot.len() as u32).to_le_bytes());
    bytes.extend(record.digest());
    bytes.extend(record.snapshot.as_ref());
    let digest = sha256(&bytes);
    bytes.extend(digest);
    if bytes.len() > MAX_BYTES {
        return Err(BAD.into());
    }
    Ok(bytes)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(size).ok_or(BAD)?;
        let value = self.bytes.get(self.at..end).ok_or(BAD)?;
        self.at = end;
        Ok(value)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| BAD)?,
        ))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| BAD)?,
        ))
    }
    fn text(&mut self, maximum: usize) -> Result<String, String> {
        let size = self.u32()? as usize;
        if size > maximum * 4 {
            return Err(BAD.into());
        }
        let value = std::str::from_utf8(self.take(size)?).map_err(|_| BAD)?;
        if value.encode_utf16().count() > maximum {
            return Err(BAD.into());
        }
        Ok(value.into())
    }
    fn optional(&mut self, maximum: usize) -> Result<Option<String>, String> {
        match self.take(1)?[0] {
            0 => Ok(None),
            1 => self.text(maximum).map(Some),
            _ => Err(BAD.into()),
        }
    }
}

fn decode(bytes: &[u8]) -> Result<Record, String> {
    if bytes.len() < 40 || bytes.len() > MAX_BYTES {
        return Err(BAD.into());
    }
    let end = bytes.len() - 32;
    if sha256(&bytes[..end]) != bytes[end..] {
        return Err(BAD.into());
    }
    let mut input = Reader {
        bytes: &bytes[..end],
        at: MAGIC.len(),
    };
    let (expected, url_units) = if bytes.starts_with(MAGIC) {
        (SourceId::OnlineSequencer, 128)
    } else if bytes.starts_with(VIRTUAL_MAGIC) && input.take(1)? == [VIRTUAL_PROVIDER] {
        (SourceId::VirtualPiano, VIRTUAL_URL_UNITS)
    } else {
        return Err(BAD.into());
    };
    let id = input.text(64)?;
    let url = input.text(url_units)?;
    if execution::provider(&url)? != expected {
        return Err(BAD.into());
    }
    let title = input.optional(8192)?;
    let collection_id = input.optional(128)?;
    let collection_name = input.optional(512)?;
    let music = input.text(32768)?;
    let attempts = i32::from_le_bytes(input.take(4)?.try_into().map_err(|_| BAD)?);
    let created_ticks = i64::from_le_bytes(input.take(8)?.try_into().map_err(|_| BAD)?);
    let destination = match input.u64()? {
        0 => None,
        id => Some(id),
    };
    let published = match input.u64()? {
        0 => None,
        id => Some(id),
    };
    let canceled = match input.take(1)?[0] {
        0 => false,
        1 => true,
        _ => return Err(BAD.into()),
    };
    let size = input.u32()? as usize;
    if size == 0 || size > MAX_SNAPSHOT {
        return Err(BAD.into());
    }
    let digest: [u8; 32] = input.take(32)?.try_into().map_err(|_| BAD)?;
    let snapshot: Arc<[u8]> = input.take(size)?.into();
    if input.at != end || sha256(&snapshot) != digest {
        return Err(BAD.into());
    }
    let record = Record {
        id,
        url,
        title,
        collection_id,
        collection_name,
        attempts,
        created_ticks,
        destination,
        music,
        snapshot,
        published,
        canceled,
    };
    if record.id.trim().is_empty()
        || attempts <= 0
        || created_ticks < 0
        || canceled && published.is_some()
        || !Path::new(&record.music).is_absolute()
    {
        return Err(BAD.into());
    }
    // Validate the actual existing project and its embedded original identity
    // only after cheap format, digest and captured-metadata checks have passed.
    execution::validate_snapshot(&record.snapshot, &record.url)?;
    Ok(record)
}

fn transition(previous: &Record, next: &Record) -> bool {
    if previous.id != next.id
        || previous.url != next.url
        || previous.title != next.title
        || previous.collection_id != next.collection_id
        || previous.collection_name != next.collection_name
        || previous.attempts != next.attempts
        || previous.created_ticks != next.created_ticks
        || previous.destination != next.destination
        || previous.music != next.music
        || previous.digest() != next.digest()
    {
        return false;
    }
    match (previous.published, previous.canceled) {
        (Some(id), false) => next.published == Some(id) && !next.canceled,
        (None, true) => next.published.is_none() && next.canceled,
        (None, false) => true,
        _ => false,
    }
}
