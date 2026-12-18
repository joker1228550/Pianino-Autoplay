//! Explicit recovery from the immutable archive in a verified working copy.
//! Readers and plans own their captured state. No API here loads a player,
//! changes the open document or follows a legacy Source/attachment path.
#[path = "legacy_restore/archive.rs"]
#[allow(dead_code)] // The same validation/export functions are used by the profile CLI.
pub(crate) mod archive;
#[path = "legacy_restore/owner.rs"]
mod owner;
#[path = "legacy_restore/receipt.rs"]
mod receipt;
#[cfg(test)]
#[path = "legacy_restore/tests.rs"]
mod tests;

use crate::{
    catalog_destination::{self, files::ReadSet, mapping::Mapping},
    library::{Id, Library, Song, restore},
    notes::writing::Input,
    queue::{Queue, Repeat, Store},
};
use pianino_midi::{
    Project,
    project_file::{self, sha256},
};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const CHANGED: &str = "Данные прежней корзины или библиотеки изменились. Обновите просмотр.";
const READ_ONLY: &str = "Для восстановления нужна отдельная рабочая копия. Подтверждённая исходная ревизия доступна только для просмотра.";
const CANCELLED: &str = "Восстановление отменено.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Archived,
    Restored(Id),
    Removed(Id),
    Changed(Id),
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub id: String,
    pub title: String,
    pub position: usize,
    pub favorite: bool,
    pub checked: bool,
    pub tags: Vec<String>,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkStatus {
    Ready(Id),
    NeedsRestore,
    Unavailable,
    Changed(Id),
}

#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub id: String,
    pub title: String,
    pub at_end: bool,
    pub status: LinkStatus,
}

pub(crate) struct Snapshot {
    pub rows: Vec<Row>,
    pub pending: Vec<Link>,
    pub skip_unavailable: bool,
    pub repeat: String,
    pub shuffle: bool,
    pub writable: bool,
    library: Library,
    proof: ReadSet,
    contents: archive::Contents,
    ledger: receipt::Store,
    initial_ids: HashSet<Id>,
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

fn status(library: &Library, binding: Option<&receipt::Binding>) -> Status {
    let Some(binding) = binding else {
        return Status::Archived;
    };
    match library.retained_song(binding.native) {
        Some(song) if song.digest != binding.project => Status::Changed(song.id),
        Some(song) if library.songs().iter().any(|s| s.id == song.id) => Status::Restored(song.id),
        _ => Status::Removed(binding.native),
    }
}

fn link_status(id: &str, rows: &[Row], map: &Mapping, library: &Library) -> LinkStatus {
    if let Some(row) = rows.iter().find(|row| row.id.eq_ignore_ascii_case(id)) {
        return match row.status {
            Status::Restored(id) => LinkStatus::Ready(id),
            Status::Changed(id) => LinkStatus::Changed(id),
            Status::Archived | Status::Removed(_) => LinkStatus::NeedsRestore,
        };
    }
    if let Some(mapped) = map
        .songs
        .iter()
        .find(|row| row.legacy.eq_ignore_ascii_case(id))
    {
        return match library.songs().iter().find(|song| song.id == mapped.native) {
            Some(song) if song.digest == mapped.digest => LinkStatus::Ready(song.id),
            Some(song) => LinkStatus::Changed(song.id),
            None => LinkStatus::Unavailable,
        };
    }
    LinkStatus::Unavailable
}

impl Snapshot {
    pub fn read(library: Library, cancel: &AtomicBool) -> Result<Self, String> {
        check(cancel)?;
        library.verify_current()?;
        let mut proof = ReadSet::default();
        let source = catalog_destination::preserved(library.directory(), &mut proof)?;
        check(cancel)?;
        let contents = source.archive;
        let initial_ids: HashSet<_> = source
            .mapping
            .songs
            .iter()
            .map(|song| song.native)
            .collect();
        let ledger = receipt::Store::read(library.directory(), source.archive_digest, &mut proof)?;
        for (id, binding) in &ledger.ledger.rows {
            let row = contents
                .index
                .removed
                .iter()
                .find(|row| row.track.id.eq_ignore_ascii_case(id))
                .ok_or(CHANGED)?;
            if contents.hashes.get(&row.track.id) != Some(&binding.source)
                || initial_ids.contains(&binding.native)
            {
                return Err(CHANGED.into());
            }
        }
        let mut rows = Vec::with_capacity(contents.index.removed.len());
        for row in &contents.index.removed {
            let removal = row.removal.as_ref().ok_or(CHANGED)?;
            rows.push(Row {
                id: row.track.id.clone(),
                title: row.track.title.clone(),
                position: removal.position,
                favorite: row.track.favorite,
                checked: row.track.checked,
                tags: row.track.tags.clone(),
                status: status(
                    &library,
                    ledger.ledger.rows.get(&row.track.id.to_ascii_lowercase()),
                ),
            });
        }
        let mut pending =
            Vec::with_capacity(contents.links.queue.len() + contents.links.at_end.len());
        for (at_end, ids) in [
            (false, &contents.links.queue),
            (true, &contents.links.at_end),
        ] {
            for id in ids {
                let title = contents
                    .index
                    .tracks
                    .iter()
                    .chain(&contents.index.removed)
                    .find(|row| row.track.id.eq_ignore_ascii_case(id))
                    .map(|row| row.track.title.clone())
                    .unwrap_or_else(|| id.clone());
                pending.push(Link {
                    id: id.clone(),
                    title,
                    at_end,
                    status: link_status(id, &rows, &source.mapping, &library),
                });
            }
        }
        let value = Self {
            rows,
            pending,
            skip_unavailable: contents.links.skip_unavailable,
            repeat: contents.index.repeat.clone(),
            shuffle: contents.index.shuffle,
            writable: source.writable,
            library,
            proof,
            contents,
            ledger,
            initial_ids,
        };
        value.verify()?;
        check(cancel)?;
        Ok(value)
    }

    pub fn verify(&self) -> Result<(), String> {
        self.proof.verify().map_err(|_| CHANGED)?;
        self.library.verify_current()?;
        Ok(())
    }

    fn wrapped(&self, id: &str, cancel: &AtomicBool) -> Result<(Vec<u8>, [u8; 32]), String> {
        check(cancel)?;
        let row = self
            .contents
            .index
            .removed
            .iter()
            .find(|row| row.track.id.eq_ignore_ascii_case(id))
            .ok_or(CHANGED)?;
        let original = self
            .contents
            .files
            .get(&format!("trash/{}.autoplay", row.track.id))
            .ok_or(CHANGED)?;
        let source = sha256(original);
        if self.contents.hashes.get(&row.track.id) != Some(&source) {
            return Err(CHANGED.into());
        }
        let project = Project::open(original)?;
        if project.sheet().is_none()
            || project.bytes() != original
            || project.song().notes.is_empty()
        {
            return Err("Сохранённая запись не является доступной исходной партией.".into());
        }
        check(cancel)?;
        let bytes = project_file::encode_layers(
            &project,
            [None, None],
            0,
            &format!("{}.autoplay", row.track.id),
        )?;
        check(cancel)?;
        Ok((bytes, source))
    }

    pub fn restore(
        self: &Arc<Self>,
        ids: &[String],
        cancel: &AtomicBool,
    ) -> Result<RestorePlan, String> {
        check(cancel)?;
        if !self.writable {
            return Err(READ_ONLY.into());
        }
        self.verify()?;
        if ids.is_empty() || ids.len() > 10_000 {
            return Err("Выберите записи прежней корзины.".into());
        }
        let mut selected = HashSet::new();
        let mut entries = Vec::with_capacity(ids.len());
        let mut bindings = Vec::with_capacity(ids.len());
        for id in ids {
            check(cancel)?;
            if !selected.insert(id.to_ascii_lowercase()) {
                return Err("Один прежний ID выбран повторно.".into());
            }
            let row = self
                .rows
                .iter()
                .find(|row| row.id.eq_ignore_ascii_case(id))
                .ok_or(CHANGED)?;
            let key = row.id.to_ascii_lowercase();
            let (bytes, source) = self.wrapped(&row.id, cancel)?;
            let hash = sha256(&bytes);
            let stored = self.ledger.ledger.rows.get(&key);
            if stored.is_some_and(|old| old.source != source || old.project != hash) {
                return Err(CHANGED.into());
            }
            let identity = if let Some(stored) = stored {
                Some((stored.native, stored.project))
            } else {
                // The index may have committed before the ledger. The normal
                // library codec guarantees that this exact digest is unique.
                self.library
                    .snapshot_by_digest(&hash)
                    .map(|song| (song.id, song.digest))
            };
            if identity.is_some_and(|(id, _)| self.initial_ids.contains(&id)) {
                return Err("Такая копия уже связана с другой исходной записью. Прежние ID не объединяются.".into());
            }
            if identity.is_some_and(|(id, expected)| {
                self.library
                    .retained_song(id)
                    .is_some_and(|s| s.digest != expected)
            }) {
                return Err("Восстановленная запись была изменена. Её содержимое сохранено; новая копия автоматически не создаётся.".into());
            }
            entries.push(restore::Entry {
                bytes,
                title: row.title.clone(),
                favorite: row.favorite,
                checked: row.checked,
                tags: row.tags.clone(),
                identity,
            });
            bindings.push((key, source, hash));
        }
        self.verify()?;
        check(cancel)?;
        Ok(RestorePlan {
            selected: entries.len(),
            snapshot: Arc::clone(self),
            entries,
            bindings,
        })
    }

    pub fn queue_plan(
        self: &Arc<Self>,
        shown: &Queue,
        mode: QueueMode,
        cancel: &AtomicBool,
    ) -> Result<QueuePlan, String> {
        check(cancel)?;
        if !self.writable {
            return Err(READ_ONLY.into());
        }
        self.verify()?;
        let (store, current) = Store::open(self.library.directory().to_owned())?;
        if &current != shown {
            return Err("Текущая очередь изменилась. Обновите просмотр перед заменой.".into());
        }
        let mut files = ReadSet::default();
        let mut songs = Vec::<&Song>::new();
        let mut omitted = Vec::new();
        let mut seen = HashSet::new();
        for link in &self.pending {
            check(cancel)?;
            let available = (|| -> Result<&Song, String> {
                let id = match link.status {
                    LinkStatus::Ready(id) => id,
                    LinkStatus::NeedsRestore => {
                        return Err("Сначала восстановите запись из прежней корзины.".into());
                    }
                    LinkStatus::Unavailable => {
                        return Err("Запись отсутствует в доступной библиотеке.".into());
                    }
                    LinkStatus::Changed(_) => return Err("Версия записи была изменена.".into()),
                };
                let song = self
                    .library
                    .songs()
                    .iter()
                    .find(|song| song.id == id)
                    .ok_or(CHANGED)?;
                if !seen.insert(id) {
                    return Err("Повторная ссылка на тот же прежний ID.".into());
                }
                let expected_wrapper = if self
                    .rows
                    .iter()
                    .any(|row| row.id.eq_ignore_ascii_case(&link.id))
                {
                    let (bytes, source) = self.wrapped(&link.id, cancel)?;
                    let expected = sha256(&bytes);
                    let binding = self
                        .ledger
                        .ledger
                        .rows
                        .get(&link.id.to_ascii_lowercase())
                        .ok_or(CHANGED)?;
                    if binding.native != id
                        || binding.source != source
                        || binding.project != expected
                        || song.digest != expected
                    {
                        return Err(
                            "Связь восстановленного ID не соответствует исходным байтам архива."
                                .into(),
                        );
                    }
                    Some(bytes)
                } else {
                    None
                };
                files
                    .directory(song.path.parent().ok_or(CHANGED)?)
                    .map_err(|_| CHANGED)?;
                let bytes = files
                    .read(&song.path, project_file::writing::MAX_BYTES as u64)
                    .map_err(|_| "Файл записи недоступен.")?;
                if sha256(&bytes) != song.digest {
                    return Err("Байты записи были изменены.".into());
                }
                if expected_wrapper
                    .as_ref()
                    .is_some_and(|expected| expected != &bytes)
                {
                    return Err(
                        "Проект восстановленного ID отличается от сохранённой исходной записи."
                            .into(),
                    );
                }
                check(cancel)?;
                if !matches!(Input::read(&song.path, &bytes)?, Input::Score(_)) {
                    return Err("Вместо партии сохранён текстовый черновик.".into());
                }
                check(cancel)?;
                Ok(song)
            })();
            match available {
                Ok(song) => songs.push(song),
                Err(reason) => omitted.push(Omission {
                    id: link.id.clone(),
                    reason,
                }),
            }
        }
        check(cancel)?;
        if mode == QueueMode::All && !omitted.is_empty() {
            return Err(format!(
                "Очередь не заменена: недоступно ссылок {}. {}: {}",
                omitted.len(),
                omitted[0].id,
                omitted[0].reason
            ));
        }
        if songs.is_empty() {
            return Err("Нет доступных записей для замены. Текущая очередь сохранена.".into());
        }
        let mut queue = Queue::default();
        queue.repeat = match self.repeat.as_str() {
            "None" => Repeat::Off,
            "One" => Repeat::One,
            "All" => Repeat::All,
            _ => return Err("Прежний режим повтора требует отдельного согласования.".into()),
        };
        queue.shuffle = self.shuffle;
        let inserted = queue.add(&songs, false)?;
        if inserted != songs.len() {
            return Err("Ссылки очереди нельзя объединять по одинаковому содержимому.".into());
        }
        files.verify().map_err(|_| CHANGED)?;
        self.verify()?;
        check(cancel)?;
        Ok(QueuePlan {
            replacing: shown.items.len(),
            count: queue.items.len(),
            omitted,
            snapshot: Arc::clone(self),
            files,
            store,
            queue,
        })
    }
}

pub(crate) struct RestorePlan {
    pub selected: usize,
    snapshot: Arc<Snapshot>,
    entries: Vec<restore::Entry>,
    bindings: Vec<(String, [u8; 32], [u8; 32])>,
}

pub(crate) struct RestoreOutcome {
    pub library: Library,
    pub added: usize,
    pub existing: usize,
    pub warning: Option<String>,
}

impl RestorePlan {
    pub fn apply(self, cancel: &AtomicBool) -> Result<RestoreOutcome, String> {
        self.apply_with(cancel, || Ok(()))
    }

    fn apply_with(
        self,
        cancel: &AtomicBool,
        before_receipt: impl FnOnce() -> Result<(), String>,
    ) -> Result<RestoreOutcome, String> {
        check(cancel)?;
        self.snapshot.verify()?;
        let mut library = self.snapshot.library.clone();
        let restored = library.restore_snapshots(&self.entries, cancel)?;
        // The durable index has committed. From here, neither cancellation
        // nor a receipt error may turn this into a false "nothing changed".
        let mut ledger = self.snapshot.ledger.ledger.clone();
        for ((legacy, source, project), native) in self.bindings.into_iter().zip(restored.ids) {
            ledger.rows.insert(
                legacy,
                receipt::Binding {
                    native,
                    source,
                    project,
                },
            );
        }
        let warning = before_receipt().and_then(|_| self.snapshot.ledger.save(&ledger)).err()
            .map(|reason| format!("Записи восстановлены в библиотеку. {reason} Обновите просмотр и повторите восстановление тех же ID для завершения журнала; новые копии не появятся."));
        Ok(RestoreOutcome {
            library,
            added: restored.added,
            existing: restored.existing,
            warning,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QueueMode {
    All,
    AvailableOnly,
}

#[derive(Clone, Debug)]
pub(crate) struct Omission {
    pub id: String,
    pub reason: String,
}

pub(crate) struct QueuePlan {
    pub replacing: usize,
    pub count: usize,
    pub omitted: Vec<Omission>,
    snapshot: Arc<Snapshot>,
    files: ReadSet,
    store: Store,
    queue: Queue,
}

pub(crate) struct QueueOutcome {
    pub queue: Queue,
    pub store: Store,
    pub omitted: Vec<Omission>,
}

impl QueuePlan {
    pub fn apply(mut self, cancel: &AtomicBool) -> Result<QueueOutcome, String> {
        check(cancel)?;
        self.snapshot.verify()?;
        self.files.verify().map_err(|_| CHANGED)?;
        check(cancel)?;
        self.store.save(&self.queue)?;
        Ok(QueueOutcome {
            queue: self.queue,
            store: self.store,
            omitted: self.omitted,
        })
    }
}
