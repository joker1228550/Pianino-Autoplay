//! Durable legacy catalogue jobs. Loading never starts a worker, opens a URL,
//! imports a score, or changes the caller's current library selection.
#[path = "catalog_queue/codec.rs"]
mod codec;
#[path = "catalog_queue/combined.rs"]
mod combined;
#[path = "catalog_queue/storage.rs"]
mod storage;
pub use combined::{Queues, QueuesError};
#[cfg(test)]
#[path = "catalog_queue/combined_tests.rs"]
mod combined_tests;
#[cfg(test)]
#[path = "catalog_queue/tests.rs"]
mod tests;

use crate::catalog::SourceId;
use pianino_midi::project_file::sha256;
use std::{
    collections::HashSet,
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

pub const FILE_NAME: &str = "catalog-download-queue.json";
pub const VP_FILE_NAME: &str = "virtual-piano-download-queue.json";
pub const MAX_JOBS: usize = 500;
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    OnlineSequencer,
    VirtualPiano,
}

impl Kind {
    fn file_name(self) -> &'static str {
        match self {
            Self::OnlineSequencer => FILE_NAME,
            Self::VirtualPiano => VP_FILE_NAME,
        }
    }
    fn accepts(self, url: &str) -> bool {
        match self {
            Self::OnlineSequencer => codec::sequence_id(url).is_some(),
            Self::VirtualPiano => SourceId::VirtualPiano
                .page_url(url)
                .is_ok_and(|canonical| canonical == url),
        }
    }
    fn of(url: &str) -> Option<Self> {
        [Self::OnlineSequencer, Self::VirtualPiano]
            .into_iter()
            .find(|kind| kind.accepts(url))
    }
    fn index(self) -> usize {
        match self {
            Self::OnlineSequencer => 0,
            Self::VirtualPiano => 1,
        }
    }
    fn fallback_title(self, url: &str) -> String {
        match self {
            Self::OnlineSequencer => format!(
                "Композиция №{}",
                codec::sequence_id(url).expect("validated OS URL")
            ),
            Self::VirtualPiano => url.to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Io,
    Changed,
    Busy,
    Cancelled,
    Full,
    Duplicate,
    Exhausted,
    BackupAvailable,
    DestinationExists,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "Очередь загрузки повреждена или имеет неизвестный формат. Исходный файл сохранён.",
            Self::Io => "Не удалось прочитать или сохранить очередь загрузки. Проверьте доступ и свободное место.",
            Self::Changed => "Очередь изменена другим процессом. Откройте её заново; действие не сохранено.",
            Self::Busy => "Сохранение очереди уже выполняется или осталось незавершённым. Исходная очередь сохранена.",
            Self::Cancelled => "Действие с очередью отменено.",
            Self::Full => "Очередь заполнена: максимум 500 заданий. Очистите завершённые записи.",
            Self::Duplicate => "Для этой композиции и подборки уже есть активное задание.",
            Self::Exhausted => "Достигнут предел попыток задания. Создайте новое задание.",
            Self::BackupAvailable => "Основная очередь отсутствует; найдена резервная копия. Её восстановление требует отдельного выбора.",
            Self::DestinationExists => "Для восстановления очереди выберите новый отдельный каталог.",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    #[default]
    Waiting = 0,
    Downloading = 1,
    Complete = 2,
    Failed = 3,
    Canceled = 4,
}

impl State {
    pub fn caption(self) -> &'static str {
        match self {
            Self::Waiting => "Ожидает",
            Self::Downloading => "Загружается",
            Self::Complete => "Готово",
            Self::Failed => "Ошибка",
            Self::Canceled => "Отменено",
        }
    }

    pub fn active(self) -> bool {
        matches!(self, Self::Waiting | Self::Downloading)
    }

    pub fn retryable(self) -> bool {
        matches!(self, Self::Failed | Self::Canceled)
    }

    fn removable(self) -> bool {
        matches!(self, Self::Complete | Self::Canceled)
    }
}

/// All persisted Version 1 fields, including nullable legacy text and exact
/// .NET ticks. IDs and entry IDs are data, never filesystem paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub collection_id: Option<String>,
    pub collection_name: Option<String>,
    pub state: State,
    pub message: Option<String>,
    pub entry_id: Option<String>,
    pub attempts: i32,
    pub created_utc_ticks: i64,
    pub updated_utc_ticks: i64,
    // Keep valid foreign JSON instead of discarding future metadata on Save.
    extensions: Vec<(String, String)>,
}

impl Job {
    pub fn title(&self) -> &str {
        self.title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.url)
    }

    pub fn destination_name(&self) -> &str {
        self.collection_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Все композиции")
    }

    pub fn message(&self) -> &str {
        self.message.as_deref().unwrap_or("")
    }

    fn destination_id(&self) -> &str {
        self.collection_id.as_deref().unwrap_or("")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewJob {
    pub url: String,
    pub title: String,
}

/// Captured when enqueue begins. Later UI selection changes cannot redirect it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Destination {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    job: Job,
    owner: u64,
    generation: u64,
}

impl Lease {
    pub fn job(&self) -> &Job {
        &self.job
    }
}

#[derive(Clone, Debug, Default)]
struct Document {
    jobs: Arc<[Job]>,
    extensions: Vec<(String, String)>,
}

/// A UI may retain its Arc snapshot while the owner commits another revision.
/// The old snapshot is immutable and does not wait for disk I/O.
pub struct Queue {
    kind: Kind,
    store: storage::Store,
    document: Document,
    expected: Option<storage::Fingerprint>,
    owner: u64,
    generation: u64,
    active: Option<Lease>,
    warning: Option<&'static str>,
}

const RECOVERED: &str =
    "Незавершённые задания возвращены в ожидание. Загрузка автоматически не запускается.";

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn owner() -> Result<u64> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| Error::Exhausted)
}

fn recovered(document: &Document) -> Option<Document> {
    if !document.jobs.iter().any(|j| j.state == State::Downloading) {
        return None;
    }
    let mut next = document.clone();
    for job in Arc::make_mut(&mut next.jobs) {
        if job.state == State::Downloading {
            job.state = State::Waiting;
            job.message = Some("Продолжение после перезапуска".into());
        }
    }
    Some(next)
}

impl Queue {
    pub fn open(directory: impl AsRef<Path>) -> Result<Self> {
        Self::open_kind(directory.as_ref(), Kind::OnlineSequencer)
    }

    /// A native Version 2 store, disjoint from the legacy OS Version 1 file.
    /// No empty file is created merely by opening it.
    pub fn open_virtual(directory: impl AsRef<Path>) -> Result<Self> {
        Self::open_kind(directory.as_ref(), Kind::VirtualPiano)
    }

    fn open_kind(directory: &Path, kind: Kind) -> Result<Self> {
        let mut queue = Self::load(directory, kind)?;
        if let Some(next) = recovered(&queue.document) {
            queue.commit(next, &AtomicBool::new(false))?;
            queue.warning = Some(RECOVERED);
        }
        Ok(queue)
    }

    // Shared opening reads both stores before performing either recovery write.
    fn load(directory: &Path, kind: Kind) -> Result<Self> {
        let store = storage::Store::for_kind(directory, kind);
        let bytes = store.read()?;
        if bytes.is_none() && store.backup_exists()? {
            return Err(Error::BackupAvailable);
        }
        let document = bytes
            .as_deref()
            .map(|bytes| codec::parse_kind(bytes, kind))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            kind,
            store,
            document,
            expected: bytes.as_deref().map(storage::Fingerprint::of),
            owner: owner()?,
            generation: 0,
            active: None,
            warning: None,
        })
    }

    pub fn path(&self) -> &Path {
        self.store.path()
    }
    pub fn snapshot(&self) -> Arc<[Job]> {
        self.document.jobs.clone()
    }
    pub fn warning(&self) -> Option<&'static str> {
        self.warning
    }

    /// Read-only optimistic check used immediately before an external
    /// transaction. It never performs Downloading recovery or opens an owner.
    pub fn verify_current(&self) -> Result<()> {
        if self.store.read()?.as_deref().map(storage::Fingerprint::of) != self.expected {
            return Err(Error::Changed);
        }
        Ok(())
    }

    fn commit(&mut self, next: Document, cancel: &AtomicBool) -> Result<()> {
        check(cancel)?;
        let bytes = codec::encode_kind(&next, self.kind)?;
        let fingerprint = self.store.commit(&bytes, self.expected, cancel)?;
        // No visible state changes precede the successful atomic replacement.
        self.expected = Some(fingerprint);
        self.document = next;
        Ok(())
    }

    pub fn enqueue(
        &mut self,
        songs: &[NewJob],
        destination: Destination,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<usize> {
        let (next, added) = self.planned_enqueue(songs, destination, now_ticks, cancel)?;
        if added != 0 {
            self.commit(next, cancel)?;
        }
        Ok(added)
    }

    fn planned_enqueue(
        &self,
        songs: &[NewJob],
        destination: Destination,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<(Document, usize)> {
        check(cancel)?;
        if songs.len() > MAX_JOBS {
            return Err(Error::Full);
        }
        if songs.is_empty() {
            return Ok((self.document.clone(), 0));
        }
        if now_ticks < 0
            || codec::units(&destination.id) > 128
            || codec::units(&destination.name) > 512
        {
            return Err(Error::Invalid);
        }
        let mut next = self.document.clone();
        let mut jobs = self.document.jobs.to_vec();
        let mut added = 0;
        for song in songs {
            check(cancel)?;
            if !self.kind.accepts(&song.url) {
                return Err(Error::Invalid);
            }
            if codec::units(&song.title) > 8192 {
                return Err(Error::Invalid);
            }
            if jobs.iter().any(|j| {
                j.state.active() && j.url == song.url && j.destination_id() == destination.id
            }) {
                continue;
            }
            if jobs.len() >= MAX_JOBS {
                return Err(Error::Full);
            }
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| Error::Io)?
                .as_nanos();
            let seed = format!(
                "{}:{}:{}:{}:{}:{}",
                std::process::id(),
                now,
                self.owner,
                now_ticks,
                added,
                song.url
            );
            let id = sha256(seed.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            if jobs.iter().any(|j| j.id == id) {
                return Err(Error::Exhausted);
            }
            jobs.push(Job {
                id,
                url: song.url.clone(),
                title: Some(if song.title.trim().is_empty() {
                    self.kind.fallback_title(&song.url)
                } else {
                    song.title.clone()
                }),
                collection_id: Some(destination.id.clone()),
                collection_name: Some(if destination.name.is_empty() {
                    "Все композиции".into()
                } else {
                    destination.name.clone()
                }),
                message: Some("Ожидает загрузки".into()),
                created_utc_ticks: now_ticks,
                updated_utc_ticks: now_ticks,
                ..Job::default()
            });
            added += 1;
        }
        if added != 0 {
            next.jobs = jobs.into();
        } else {
            check(cancel)?;
        }
        Ok((next, added))
    }

    /// Explicit worker acquisition; opening the queue never calls this method.
    pub fn start_next(&mut self, now_ticks: i64, cancel: &AtomicBool) -> Result<Option<Lease>> {
        check(cancel)?;
        if now_ticks < 0 {
            return Err(Error::Invalid);
        }
        if self
            .document
            .jobs
            .iter()
            .any(|j| j.state == State::Downloading)
        {
            return Ok(None);
        }
        let Some(at) = self
            .document
            .jobs
            .iter()
            .position(|j| j.state == State::Waiting)
        else {
            return Ok(None);
        };
        let generation = self.generation.checked_add(1).ok_or(Error::Exhausted)?;
        let mut next = self.document.clone();
        let job = &mut Arc::make_mut(&mut next.jobs)[at];
        job.attempts = job.attempts.checked_add(1).ok_or(Error::Exhausted)?;
        job.state = State::Downloading;
        job.message = Some("Загрузка композиции".into());
        job.updated_utc_ticks = now_ticks;
        let lease = Lease {
            job: job.clone(),
            owner: self.owner,
            generation,
        };
        self.commit(next, cancel)?;
        self.generation = generation;
        self.active = Some(lease.clone());
        Ok(Some(lease))
    }

    pub fn complete(
        &mut self,
        lease: &Lease,
        entry_id: &str,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<bool> {
        check(cancel)?;
        if entry_id.trim().is_empty() || entry_id.len() > MAX_BYTES {
            return Err(Error::Invalid);
        }
        self.finish(
            lease,
            State::Complete,
            "Готово",
            Some(entry_id.into()),
            now_ticks,
            cancel,
        )
    }

    /// Reacquire exactly one already prepared attempt after process recovery.
    /// The caller must bind its durable snapshot to this complete immutable
    /// job snapshot first. No attempt is added and no other waiting job moves.
    pub fn resume_prepared(
        &mut self,
        expected: &Job,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<Lease> {
        check(cancel)?;
        if now_ticks < 0 || expected.attempts <= 0 || expected.state != State::Waiting {
            return Err(Error::Invalid);
        }
        if self.active.is_some()
            || self
                .document
                .jobs
                .iter()
                .any(|job| job.state == State::Downloading)
        {
            return Err(Error::Busy);
        }
        let at = self
            .document
            .jobs
            .iter()
            .position(|job| job == expected)
            .ok_or(Error::Changed)?;
        let generation = self.generation.checked_add(1).ok_or(Error::Exhausted)?;
        let mut next = self.document.clone();
        let job = &mut Arc::make_mut(&mut next.jobs)[at];
        job.state = State::Downloading;
        job.message = Some("Завершение подготовленного задания".into());
        job.updated_utc_ticks = now_ticks;
        let lease = Lease {
            job: job.clone(),
            owner: self.owner,
            generation,
        };
        self.commit(next, cancel)?;
        self.generation = generation;
        self.active = Some(lease.clone());
        Ok(lease)
    }

    pub fn fail(
        &mut self,
        lease: &Lease,
        message: &str,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<bool> {
        self.finish(lease, State::Failed, message, None, now_ticks, cancel)
    }

    fn finish(
        &mut self,
        lease: &Lease,
        state: State,
        message: &str,
        entry_id: Option<String>,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<bool> {
        check(cancel)?;
        if now_ticks < 0 {
            return Err(Error::Invalid);
        }
        if self.active.as_ref() != Some(lease) || lease.owner != self.owner {
            return Ok(false);
        }
        let Some(at) = self.document.jobs.iter().position(|j| {
            j.id == lease.job.id
                && j.state == State::Downloading
                && j.attempts == lease.job.attempts
        }) else {
            return Ok(false);
        };
        let mut next = self.document.clone();
        let job = &mut Arc::make_mut(&mut next.jobs)[at];
        job.state = state;
        job.message = Some(codec::limit(message, 4096));
        job.entry_id = entry_id;
        job.updated_utc_ticks = now_ticks;
        self.commit(next, cancel)?;
        self.active = None;
        Ok(true)
    }

    pub fn cancel(&mut self, ids: &[&str], now_ticks: i64, cancel: &AtomicBool) -> Result<usize> {
        self.change_selected(ids, now_ticks, cancel, false)
    }

    pub fn retry(&mut self, ids: &[&str], now_ticks: i64, cancel: &AtomicBool) -> Result<usize> {
        self.change_selected(ids, now_ticks, cancel, true)
    }

    fn change_selected(
        &mut self,
        ids: &[&str],
        now_ticks: i64,
        cancel: &AtomicBool,
        retry: bool,
    ) -> Result<usize> {
        let (next, count) = self.planned_change(ids, now_ticks, cancel, retry)?;
        if count != 0 {
            self.commit(next, cancel)?;
            let selected: HashSet<_> = ids.iter().copied().collect();
            if self
                .active
                .as_ref()
                .is_some_and(|lease| selected.contains(lease.job.id.as_str()))
            {
                self.active = None;
            }
        }
        Ok(count)
    }

    fn planned_change(
        &self,
        ids: &[&str],
        now_ticks: i64,
        cancel: &AtomicBool,
        retry: bool,
    ) -> Result<(Document, usize)> {
        check(cancel)?;
        if now_ticks < 0 || ids.len() > MAX_JOBS {
            return Err(Error::Invalid);
        }
        let selected: HashSet<_> = ids.iter().copied().collect();
        let matches = |j: &Job| {
            selected.contains(j.id.as_str())
                && if retry {
                    j.state.retryable()
                } else {
                    j.state.active()
                }
        };
        let count = self.document.jobs.iter().filter(|j| matches(j)).count();
        if count == 0 {
            return Ok((self.document.clone(), 0));
        }
        let mut next = self.document.clone();
        for job in Arc::make_mut(&mut next.jobs)
            .iter_mut()
            .filter(|j| matches(j))
        {
            job.state = if retry {
                State::Waiting
            } else {
                State::Canceled
            };
            job.message = Some(
                if retry {
                    "Ожидает повторной загрузки"
                } else {
                    "Отменено"
                }
                .into(),
            );
            job.updated_utc_ticks = now_ticks;
        }
        if retry {
            let mut active = HashSet::new();
            if next
                .jobs
                .iter()
                .filter(|j| j.state.active())
                .any(|j| !active.insert((&j.url, j.destination_id())))
            {
                return Err(Error::Duplicate);
            }
        }
        Ok((next, count))
    }

    /// Preserve failures for an explicit retry, matching the legacy clear action.
    pub fn clear_finished(&mut self, cancel: &AtomicBool) -> Result<usize> {
        check(cancel)?;
        let (next, count) = self.planned_clear();
        if count != 0 {
            self.commit(next, cancel)?;
        }
        Ok(count)
    }

    fn planned_clear(&self) -> (Document, usize) {
        let count = self
            .document
            .jobs
            .iter()
            .filter(|j| j.state.removable())
            .count();
        if count == 0 {
            return (self.document.clone(), 0);
        }
        let mut next = self.document.clone();
        next.jobs = next
            .jobs
            .iter()
            .filter(|j| !j.state.removable())
            .cloned()
            .collect();
        (next, count)
    }
}

/// Explicitly selected backup, pinned together with its original primary.
/// Recovery creates a new queue in a new directory and leaves both inputs alone.
pub struct BackupPreview {
    store: storage::Store,
    primary: Option<storage::Fingerprint>,
    backup: storage::Fingerprint,
    document: Document,
}

impl BackupPreview {
    pub fn snapshot(&self) -> Arc<[Job]> {
        self.document.jobs.clone()
    }
    pub fn source(&self) -> PathBuf {
        self.store.backup_path()
    }
}

impl Queue {
    pub fn preview_backup(directory: impl AsRef<Path>) -> Result<BackupPreview> {
        let store = storage::Store::new(directory.as_ref());
        let primary = store.read()?.as_deref().map(storage::Fingerprint::of);
        let bytes = storage::read(&store.backup_path())?.ok_or(Error::Invalid)?;
        Ok(BackupPreview {
            store,
            primary,
            backup: storage::Fingerprint::of(&bytes),
            document: codec::parse(&bytes)?,
        })
    }

    pub fn restore_backup_to(
        preview: &BackupPreview,
        directory: impl AsRef<Path>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        check(cancel)?;
        let verify = || {
            if preview
                .store
                .read()?
                .as_deref()
                .map(storage::Fingerprint::of)
                != preview.primary
                || storage::read(&preview.store.backup_path())?
                    .as_deref()
                    .map(storage::Fingerprint::of)
                    != Some(preview.backup)
            {
                return Err(Error::Changed);
            }
            Ok(())
        };
        verify()?;
        let bytes = storage::read(&preview.store.backup_path())?.ok_or(Error::Changed)?;
        Self::copy_to(
            preview.document.clone(),
            bytes,
            directory.as_ref(),
            cancel,
            verify,
        )
    }

    /// Copy only the selected legacy primary into a new independent directory.
    /// Original collection GUIDs are retained as data and are not resolved to
    /// current library IDs. No backup fallback or background work is implied.
    pub fn import_from(
        source_directory: impl AsRef<Path>,
        destination_directory: impl AsRef<Path>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        check(cancel)?;
        let source = storage::Store::new(source_directory.as_ref());
        let bytes = source.read()?.ok_or(Error::Invalid)?;
        let fingerprint = storage::Fingerprint::of(&bytes);
        let document = codec::parse(&bytes)?;
        Self::copy_to(
            document,
            bytes,
            destination_directory.as_ref(),
            cancel,
            || {
                if source.read()?.as_deref().map(storage::Fingerprint::of) != Some(fingerprint) {
                    return Err(Error::Changed);
                }
                Ok(())
            },
        )
    }

    fn copy_to(
        document: Document,
        bytes: Vec<u8>,
        directory: &Path,
        cancel: &AtomicBool,
        verify_source: impl FnOnce() -> Result<()>,
    ) -> Result<Self> {
        check(cancel)?;
        let owner = owner()?;
        let (document, bytes) = if let Some(next) = recovered(&document) {
            let encoded = codec::encode(&next)?;
            (next, encoded)
        } else {
            (document, bytes)
        };
        std::fs::create_dir(directory).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Error::DestinationExists
            } else {
                Error::Io
            }
        })?;
        let store = storage::Store::new(directory);
        let result = store.commit_with_hook(&bytes, None, cancel, verify_source);
        match result {
            Ok(fingerprint) => Ok(Self {
                kind: Kind::OnlineSequencer,
                store,
                document,
                expected: Some(fingerprint),
                owner,
                generation: 0,
                active: None,
                warning: Some(
                    "Очередь скопирована отдельно. Старые подборки сохранены; загрузка автоматически не запускается.",
                ),
            }),
            Err(error) => {
                let _ = std::fs::remove_dir(directory);
                Err(error)
            }
        }
    }
}
