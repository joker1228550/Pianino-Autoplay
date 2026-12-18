//! One logical queue over two disjoint on-disk formats. The OS Version 1 file
//! remains readable by the pinned application; VP never enters that file.
use super::{
    Destination, Document, Error, Job, Kind, Lease, MAX_JOBS, NewJob, Queue, RECOVERED, State,
    check, codec, recovered,
};
use std::{
    collections::HashSet,
    fmt,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

/// A multi-store action can commit its first file before a later I/O or CAS
/// failure. The successful file remains visible and is never silently undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueuesError {
    Queue(Error),
    /// Number of store writes already committed, not the number of jobs.
    Partial {
        committed: usize,
        cause: Error,
    },
}

impl From<Error> for QueuesError {
    fn from(error: Error) -> Self {
        Self::Queue(error)
    }
}
impl fmt::Display for QueuesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Queue(error) => error.fmt(f),
            Self::Partial { committed, cause } => write!(
                f,
                "Действие выполнено частично: сохранено частей очереди — {committed}. Ошибка следующей части: {cause} Уже сохранённые изменения остаются в списке; перечитайте очередь перед повтором."
            ),
        }
    }
}
impl std::error::Error for QueuesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Queue(error) => error,
            Self::Partial { cause, .. } => cause,
        })
    }
}
type Result<T> = std::result::Result<T, QueuesError>;

struct Change {
    kind: Kind,
    document: Document,
    count: usize,
}

pub struct Queues {
    queues: [Queue; 2],
    snapshot: Arc<[Job]>,
}

impl Queues {
    pub fn open(directory: impl AsRef<Path>) -> Result<Self> {
        // Parsing, provider checks, cross-store IDs and the combined limit all
        // precede recovery. A corrupt VP file cannot rewrite a valid OS file.
        let online = Queue::load(directory.as_ref(), Kind::OnlineSequencer)?;
        let virtual_piano = Queue::load(directory.as_ref(), Kind::VirtualPiano)?;
        let mut queues = Self::from_queues([online, virtual_piano])?;
        let changes: Vec<_> = queues
            .queues
            .iter()
            .filter_map(|queue| {
                recovered(&queue.document).map(|document| Change {
                    kind: queue.kind,
                    count: queue
                        .document
                        .jobs
                        .iter()
                        .filter(|job| job.state == State::Downloading)
                        .count(),
                    document,
                })
            })
            .collect();
        let recovered_kinds: Vec<_> = changes.iter().map(|change| change.kind).collect();
        queues.apply(changes, &AtomicBool::new(false), |_| {})?;
        for kind in recovered_kinds {
            queues.queues[kind.index()].warning = Some(RECOVERED);
        }
        Ok(queues)
    }

    fn from_queues(queues: [Queue; 2]) -> super::Result<Self> {
        Self::validate_combined([&queues[0].document, &queues[1].document])?;
        let mut value = Self {
            queues,
            snapshot: Arc::from([]),
        };
        value.refresh();
        Ok(value)
    }

    fn validate_combined(documents: [&Document; 2]) -> super::Result<()> {
        if documents
            .iter()
            .map(|document| document.jobs.len())
            .sum::<usize>()
            > MAX_JOBS
        {
            return Err(Error::Full);
        }
        let mut ids = HashSet::new();
        if documents
            .into_iter()
            .flat_map(|document| document.jobs.iter())
            .any(|job| !ids.insert(&job.id))
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    fn refresh(&mut self) {
        let (online, virtual_piano) = self.queues.split_at_mut(1);
        online[0]
            .store
            .guard_peer(virtual_piano[0].path(), virtual_piano[0].expected);
        virtual_piano[0]
            .store
            .guard_peer(online[0].path(), online[0].expected);
        let a = &online[0].document.jobs;
        let b = &virtual_piano[0].document.jobs;
        let mut merged = Vec::with_capacity(a.len() + b.len());
        let (mut left, mut right) = (0, 0);
        // Merge stream heads; never sort/reorder an existing provider's jobs.
        // Equal creation times choose OS, giving a stable cross-provider tie.
        while left < a.len() || right < b.len() {
            if right == b.len()
                || left < a.len() && a[left].created_utc_ticks <= b[right].created_utc_ticks
            {
                merged.push(a[left].clone());
                left += 1;
            } else {
                merged.push(b[right].clone());
                right += 1;
            }
        }
        self.snapshot = merged.into();
    }

    pub fn snapshot(&self) -> Arc<[Job]> {
        self.snapshot.clone()
    }
    pub fn warning(&self) -> Option<&'static str> {
        self.queues.iter().find_map(Queue::warning)
    }
    pub fn verify_current(&self) -> Result<()> {
        self.verify_both().map_err(Into::into)
    }
    fn verify_both(&self) -> super::Result<()> {
        for queue in &self.queues {
            queue.verify_current()?;
        }
        Ok(())
    }
    fn occupied(&self) -> bool {
        self.queues.iter().any(|queue| queue.active.is_some())
            || self
                .snapshot
                .iter()
                .any(|job| job.state == State::Downloading)
    }

    pub fn enqueue(
        &mut self,
        songs: &[NewJob],
        destination: Destination,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<usize> {
        check(cancel)?;
        if songs.len() > MAX_JOBS {
            return Err(Error::Full.into());
        }
        let Some(first) = songs.first() else {
            self.verify_both()?;
            return Ok(0);
        };
        let kind = Kind::of(&first.url).ok_or(Error::Invalid)?;
        // A single enqueue operation is one provider. Reject mixed batches
        // before either store receives even a staging file.
        if songs.iter().any(|song| Kind::of(&song.url) != Some(kind)) {
            return Err(Error::Invalid.into());
        }
        let (document, count) =
            self.queues[kind.index()].planned_enqueue(songs, destination, now_ticks, cancel)?;
        self.apply(
            vec![Change {
                kind,
                document,
                count,
            }],
            cancel,
            |_| {},
        )
    }

    pub fn start_next(&mut self, now_ticks: i64, cancel: &AtomicBool) -> Result<Option<Lease>> {
        check(cancel)?;
        if now_ticks < 0 {
            return Err(Error::Invalid.into());
        }
        self.verify_both()?;
        if self.occupied() {
            return Ok(None);
        }
        let Some(job) = self.snapshot.iter().find(|job| job.state == State::Waiting) else {
            return Ok(None);
        };
        let kind = Kind::of(&job.url).ok_or(Error::Invalid)?;
        let lease = self.queues[kind.index()].start_next(now_ticks, cancel)?;
        if lease.is_some() {
            self.refresh();
        }
        Ok(lease)
    }

    pub fn resume_prepared(
        &mut self,
        expected: &Job,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<Lease> {
        check(cancel)?;
        self.verify_both()?;
        if self.occupied() {
            return Err(Error::Busy.into());
        }
        let kind = Kind::of(&expected.url).ok_or(Error::Invalid)?;
        let lease = self.queues[kind.index()].resume_prepared(expected, now_ticks, cancel)?;
        self.refresh();
        Ok(lease)
    }

    pub fn complete(
        &mut self,
        lease: &Lease,
        entry_id: &str,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<bool> {
        check(cancel)?;
        self.verify_both()?;
        let kind = Kind::of(&lease.job.url).ok_or(Error::Invalid)?;
        let changed = self.queues[kind.index()].complete(lease, entry_id, now_ticks, cancel)?;
        if changed {
            self.refresh();
        }
        Ok(changed)
    }

    pub fn fail(
        &mut self,
        lease: &Lease,
        message: &str,
        now_ticks: i64,
        cancel: &AtomicBool,
    ) -> Result<bool> {
        check(cancel)?;
        self.verify_both()?;
        let kind = Kind::of(&lease.job.url).ok_or(Error::Invalid)?;
        let changed = self.queues[kind.index()].fail(lease, message, now_ticks, cancel)?;
        if changed {
            self.refresh();
        }
        Ok(changed)
    }

    pub fn cancel(&mut self, ids: &[&str], now_ticks: i64, cancel: &AtomicBool) -> Result<usize> {
        let changes = self.selected_changes(ids, now_ticks, cancel, false)?;
        self.apply(changes, cancel, |_| {})
    }
    pub fn retry(&mut self, ids: &[&str], now_ticks: i64, cancel: &AtomicBool) -> Result<usize> {
        let changes = self.selected_changes(ids, now_ticks, cancel, true)?;
        self.apply(changes, cancel, |_| {})
    }
    fn selected_changes(
        &self,
        ids: &[&str],
        now_ticks: i64,
        cancel: &AtomicBool,
        retry: bool,
    ) -> super::Result<Vec<Change>> {
        self.queues
            .iter()
            .map(|queue| {
                let (document, count) = queue.planned_change(ids, now_ticks, cancel, retry)?;
                Ok(Change {
                    kind: queue.kind,
                    document,
                    count,
                })
            })
            .collect()
    }
    pub fn clear_finished(&mut self, cancel: &AtomicBool) -> Result<usize> {
        check(cancel)?;
        let changes = self
            .queues
            .iter()
            .map(|queue| {
                let (document, count) = queue.planned_clear();
                Change {
                    kind: queue.kind,
                    document,
                    count,
                }
            })
            .collect();
        self.apply(changes, cancel, |_| {})
    }

    fn apply(
        &mut self,
        mut changes: Vec<Change>,
        cancel: &AtomicBool,
        mut committed: impl FnMut(Kind),
    ) -> Result<usize> {
        check(cancel)?;
        self.verify_both()?;
        changes.retain(|change| change.count != 0);
        changes.sort_by_key(|change| change.kind.index());
        for change in &changes {
            // Both complete new documents must be encodable before the first
            // replacement; duplicate retries and size failures cannot partially
            // mutate a multi-provider selection.
            codec::encode_kind(&change.document, change.kind)?;
            self.queues[change.kind.index()].store.available()?;
        }
        let documents = std::array::from_fn(|i| {
            changes
                .iter()
                .find(|change| change.kind.index() == i)
                .map_or(&self.queues[i].document, |change| &change.document)
        });
        Self::validate_combined(documents)?;
        let (mut count, mut writes) = (0, 0);
        for change in changes {
            let queue = &mut self.queues[change.kind.index()];
            if let Err(cause) = queue.commit(change.document, cancel) {
                return Err(if writes == 0 {
                    cause.into()
                } else {
                    QueuesError::Partial {
                        committed: writes,
                        cause,
                    }
                });
            }
            // Cancel invalidates only an actually changed active attempt. A
            // retry of another job must not discard the current worker lease.
            if queue.active.as_ref().is_some_and(|lease| {
                !queue.document.jobs.iter().any(|job| {
                    job.id == lease.job.id
                        && job.state == State::Downloading
                        && job.attempts == lease.job.attempts
                })
            }) {
                queue.active = None;
            }
            count += change.count;
            writes += 1;
            self.refresh();
            committed(change.kind);
        }
        Ok(count)
    }

    /// Import only the selected OS primary into a new directory. A VP file in
    /// the source is not copied, and an existing destination of either kind is
    /// refused by the original create-directory transaction.
    pub fn import_from(
        source_directory: impl AsRef<Path>,
        destination_directory: impl AsRef<Path>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        check(cancel)?;
        let online = Queue::import_from(source_directory, destination_directory.as_ref(), cancel)?;
        let virtual_piano = Queue::load(destination_directory.as_ref(), Kind::VirtualPiano)
            .map_err(|cause| QueuesError::Partial {
                committed: 1,
                cause,
            })?;
        if virtual_piano.expected.is_some() {
            return Err(QueuesError::Partial {
                committed: 1,
                cause: Error::Changed,
            });
        }
        Self::from_queues([online, virtual_piano]).map_err(|cause| QueuesError::Partial {
            committed: 1,
            cause,
        })
    }
}

#[cfg(test)]
#[path = "combined_transaction_tests.rs"]
mod transaction_tests;
