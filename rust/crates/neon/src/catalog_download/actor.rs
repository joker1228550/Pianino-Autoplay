use super::{
    Active, Command, Config, EnqueueOutcome, Shared, Signal, Stage, View, execution,
    intent::{Record, Saved, Store},
    owner::Owner,
};
use crate::{
    catalog_queue::{Job, Lease, Queues as Queue, QueuesError, State},
    library::{Id, Library},
};
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread::JoinHandle,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(super) type Prepare =
    Arc<dyn Fn(&Job, &Signal, bool) -> Result<Arc<[u8]>, String> + Send + Sync>;
const MISMATCH: &str = "Подготовленный проект не соответствует текущему заданию или библиотеке. Файлы сохранены; публикация остановлена.";

#[cfg(test)]
#[path = "actor_tests.rs"]
mod tests;

enum CommandError {
    Message(String),
    Queue(QueuesError),
}

impl From<&str> for CommandError {
    fn from(message: &str) -> Self {
        Self::Message(message.into())
    }
}

impl CommandError {
    fn message(&self) -> String {
        match self {
            Self::Message(message) => message.clone(),
            Self::Queue(error) => error.to_string(),
        }
    }
}

pub(super) fn path_key(path: &Path) -> Result<String, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err("Для профиля нужен однозначный полный путь без переходов к родителю.".into());
    }
    let mut existing = path;
    let mut suffix = Vec::new();
    loop {
        match fs::symlink_metadata(existing) {
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                suffix.push(existing.file_name().ok_or(MISMATCH)?.to_os_string());
                existing = existing.parent().ok_or(MISMATCH)?;
            }
            Err(_) => return Err("Папка профиля недоступна.".into()),
        }
    }
    let mut resolved = fs::canonicalize(existing).map_err(|_| "Папка профиля недоступна.")?;
    for part in suffix.into_iter().rev() {
        resolved.push(part);
    }
    let value = resolved
        .to_str()
        .ok_or("Путь библиотеки не представим в UTF-8.")?;
    #[cfg(windows)]
    let value = value.to_lowercase();
    #[cfg(not(windows))]
    let value = value.to_owned();
    Ok(value)
}

fn ticks() -> i64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (elapsed.as_nanos() / 100 + 621_355_968_000_000_000).min(i64::MAX as u128) as i64
}

fn never() -> AtomicBool {
    AtomicBool::new(false)
}

struct Flight {
    lease: Lease,
    signal: Signal,
    destination: Option<Id>,
    work: Option<JoinHandle<Result<Arc<[u8]>, String>>>,
}

struct Actor {
    config: Config,
    shared: Arc<Shared>,
    queue: Option<Queue>,
    store: Store,
    saved: Option<Saved>,
    published: Option<Id>,
    flight: Option<Flight>,
    prepare: Prepare,
    view: View,
    recovery_error: bool,
    advance: bool,
    previously_running: bool,
    publication_notified: bool,
}

pub(super) fn run(config: Config, shared: Arc<Shared>, rx: Receiver<Command>, prepare: Prepare) {
    let _owner = match Owner::acquire(&config.queue_directory) {
        Ok(owner) => owner,
        Err(error) => {
            *shared.view.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(View {
                error: true,
                message: error,
                revision: 1,
                ..View::default()
            });
            shared.stop.store(true, Ordering::Release);
            return;
        }
    };
    let store = Store::new(&config.queue_directory);
    let mut actor = Actor {
        config,
        shared,
        queue: None,
        store,
        saved: None,
        published: None,
        flight: None,
        prepare,
        view: View::default(),
        recovery_error: false,
        advance: false,
        previously_running: false,
        publication_notified: false,
    };
    actor.reload();
    actor.publish();
    loop {
        if actor.shared.stop.load(Ordering::Acquire) {
            break;
        }
        actor.controls();
        actor.finish_worker();
        actor.progress();
        actor.publish();
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(command) => {
                // Admission already succeeded. Stop cancels acquisition; it
                // does not revoke an explicit disk action received from UI.
                actor.accepted_command(command);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // Drop owns the sender exclusively, so no new command can be admitted.
    // Drain the bounded FIFO and accepted cancellation intents without calling
    // progress(): closing must not start a fetch or publish a prepared song.
    actor.controls();
    for command in rx.try_iter() {
        actor.accepted_command(command);
    }
    actor.publish();
    // Closing a panel does not drop Runner. Process shutdown cancels only the
    // acquisition; an unfinished durable intent remains recoverable.
    if let Some(mut flight) = actor.flight.take()
        && let Some(work) = flight.work.take()
    {
        flight.signal.cancel.store(true, Ordering::Release);
        let _ = work.join();
    }
    *actor
        .shared
        .active
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
}

impl Actor {
    fn accepted_command(&mut self, command: Command) {
        self.command(command);
        // Publish the durable success/failure before making the action idle.
        self.publish();
        self.shared.pending.fetch_sub(1, Ordering::AcqRel);
    }

    fn note(&mut self, text: impl Into<String>, error: bool) {
        self.view.message = text.into();
        self.view.error = error;
    }

    fn stop_with(&mut self, text: impl Into<String>) {
        self.shared.running.store(false, Ordering::Release);
        self.advance = false;
        self.note(text, true);
    }

    fn refresh_library(&mut self) {
        self.view.collections.clear();
        let result = self
            .config
            .music_directory
            .as_ref()
            .ok_or_else(|| {
                "Папка «Моя музыка» не выбрана. Чтение очереди доступно; загрузка не запускается."
                    .to_owned()
            })
            .and_then(|path| Library::open(path.clone()))
            .and_then(|library| {
                library.verify_current()?;
                Ok(library)
            });
        match result {
            Ok(library) => {
                self.view.collections = library
                    .sets()
                    .iter()
                    .map(|set| (set.id, set.title.clone()))
                    .collect();
                self.view.library_available = true;
                self.view.library_error = None;
            }
            Err(error) => {
                self.view.library_available = false;
                self.view.library_error = Some(error);
            }
        }
    }

    fn reload(&mut self) {
        self.view.loading = true;
        self.recovery_error = false;
        self.note("Читаем очередь…", false);
        self.queue = match Queue::open(&self.config.queue_directory) {
            Ok(queue) => {
                self.note(
                    queue
                        .warning()
                        .unwrap_or("Очередь открыта. Запуск загрузки — отдельное действие."),
                    false,
                );
                Some(queue)
            }
            Err(error) => {
                self.note(error.to_string(), true);
                None
            }
        };
        self.refresh_library();
        self.saved = None;
        self.published = None;
        self.publication_notified = false;
        match self.store.load() {
            Ok(Some(saved)) => {
                if let Err(error) = self.restore(saved) {
                    self.recovery_error = self.saved.is_none();
                    self.stop_with(error);
                }
            }
            Ok(None) => {}
            Err(error) => {
                self.recovery_error = true;
                self.stop_with(error);
            }
        }
        self.view.loading = false;
    }

    fn restore(&mut self, saved: Saved) -> Result<(), String> {
        let job = self
            .queue
            .as_ref()
            .and_then(|queue| {
                queue
                    .snapshot()
                    .iter()
                    .find(|job| job.id == saved.record.id)
                    .cloned()
            })
            .ok_or(MISMATCH)?;
        if !saved.record.matches(&job) {
            return Err(MISMATCH.into());
        }
        if let Some(music) = self.config.music_directory.as_ref()
            && path_key(music)? != saved.record.music
        {
            return Err(MISMATCH.into());
        }
        if saved.record.canceled {
            if !matches!(job.state, State::Waiting | State::Canceled) {
                return Err(MISMATCH.into());
            }
            let saved = self.store.adopt(saved)?;
            self.saved = Some(saved.clone());
            return self.cancel_prepared(&saved);
        }
        if job.state == State::Complete {
            let id = saved.record.published.ok_or(MISMATCH)?;
            if job.entry_id.as_deref() != Some(format!("neon:{id}").as_str()) {
                return Err(MISMATCH.into());
            }
            self.verify_published(&saved.record, id)?;
            let saved = self.store.adopt(saved)?;
            self.store.clear(&saved)?;
            self.note(
                "Ранее сохранённый результат подтверждён; временный проект очищен.",
                false,
            );
            return Ok(());
        }
        if job.state != State::Waiting {
            return Err(MISMATCH.into());
        }
        if let Some(id) = saved.record.published {
            self.verify_published(&saved.record, id)?;
        }
        let saved = self.store.adopt(saved)?;
        self.published = saved.record.published;
        self.saved = Some(saved.clone());
        if self.published.is_none()
            && self.config.music_directory.is_some()
            && let Some(id) = self.find_published(&saved.record)?
        {
            self.published = Some(id);
            self.saved = Some(self.store.published(&saved, id)?);
        }
        self.note("Восстановлен подготовленный проект. Запустите очередь или повторите сохранение статуса; новая загрузка не нужна.", false);
        Ok(())
    }

    fn controls(&mut self) {
        let running = self.shared.running.load(Ordering::Acquire);
        if running && !self.previously_running {
            self.advance = self.saved.is_some();
            self.note(
                "Очередь запущена. При активной музыке ожидаем её остановки.",
                false,
            );
        } else if !running && self.previously_running && !self.view.error {
            self.note(
                "Очередь приостановлена. Текущее задание завершится; следующее не выбирается.",
                false,
            );
        }
        self.previously_running = running;
        let ids: Vec<String> = self
            .shared
            .cancellations
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .collect();
        if ids.is_empty() {
            return;
        }
        self.shared.cancelling.store(true, Ordering::Release);
        self.cancel_commands(ids);
        if self.view.error {
            self.shared
                .remember_command_failure(self.view.message.clone());
        }
        self.publish();
        self.shared.cancelling.store(false, Ordering::Release);
    }

    fn cancel_commands(&mut self, ids: Vec<String>) {
        if self.recovery_error {
            self.stop_with("Сначала проверьте сохранённый проект и перечитайте очередь. Состояния заданий не изменены.");
            return;
        }
        let mut rest = ids;
        let mut first_error = None;
        if let Some(saved) = self
            .saved
            .as_ref()
            .filter(|saved| rest.contains(&saved.record.id))
            .cloned()
        {
            rest.retain(|id| id != &saved.record.id);
            if self.published.is_some() {
                let message = "Результат уже сохранён. Осталось подтвердить статус задания.";
                first_error = Some(message.to_owned());
                self.note(message, true);
            } else if let Err(error) = self.cancel_prepared(&saved) {
                first_error = Some(error.clone());
                self.stop_with(error);
            }
        }
        if rest.is_empty() {
            return;
        }
        if let Some(queue) = self.queue.as_mut() {
            let refs: Vec<_> = rest.iter().map(String::as_str).collect();
            match queue.cancel(&refs, ticks(), &never()) {
                Ok(count) => self.note(format!("Отменено заданий: {count}."), false),
                Err(error) => self.stop_with(error.to_string()),
            }
        }
        if let Some(error) = first_error {
            // Other rows may have been cancelled successfully. Preserve the
            // first refusal and stop scheduling instead of presenting this
            // partially applied action as a complete success.
            self.stop_with(error);
        }
    }

    fn cancel_prepared(&mut self, saved: &Saved) -> Result<(), String> {
        self.store.verify(saved)?;
        if !saved.record.canceled
            && let Some(id) = self.find_published(&saved.record)?
        {
            self.published = Some(id);
            if let Some(flight) = &self.flight {
                flight.signal.cancel.store(false, Ordering::Release);
                flight
                    .signal
                    .stage
                    .store(Stage::ReceiptPending as usize, Ordering::Release);
            }
            self.saved = Some(self.store.published(saved, id)?);
            return Err("Этот результат уже опубликован. Отмена не изменила библиотеку; повторите сохранение статуса задания.".into());
        }
        let marked = if saved.record.canceled {
            saved.clone()
        } else {
            self.store.canceled(saved)?
        };
        self.saved = Some(marked.clone());
        let id = marked.record.id.as_str();
        self.queue
            .as_mut()
            .ok_or(MISMATCH)?
            .cancel(&[id], ticks(), &never())
            .map_err(|error| error.to_string())?;
        self.flight = None;
        *self.shared.active.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.store.clear(&marked)?;
        self.saved = None;
        self.published = None;
        self.advance = false;
        self.note(
            "Подготовленное задание отменено. Библиотека не изменена.",
            false,
        );
        Ok(())
    }

    fn command(&mut self, command: Command) {
        let request = match &command {
            Command::Enqueue { request, .. } => *request,
            _ => None,
        };
        if self.recovery_error && !matches!(command, Command::Reload) {
            if let Some(request) = request {
                self.view.last_enqueue = Some(EnqueueOutcome { request, accepted: false,
                    message: "Сначала проверьте сохранённый проект и перечитайте очередь. Файлы не изменены.".into() });
            }
            self.note(
                "Сначала проверьте сохранённый проект и перечитайте очередь. Файлы не изменены.",
                true,
            );
            self.shared
                .remember_command_failure(self.view.message.clone());
            return;
        }
        let result: Result<String, CommandError> = match command {
            Command::Enqueue { songs, destination, .. } => {
                if !execution::native_destination(&destination.id) {
                    Err("Для нового задания выберите явный адресат neon:all или neon:<ID>.".into())
                } else if let Some(music) = self.config.music_directory.as_ref() {
                    let checked = crate::catalog_destination::resolve(&destination.id, music);
                    match checked {
                        Ok(_) => self.queue.as_mut().ok_or_else(|| CommandError::from("Очередь недоступна."))
                            .and_then(|queue| queue.enqueue(&songs, destination, ticks(), &never()).map_err(CommandError::Queue))
                            .map(|count| format!("Добавлено в очередь: {count}. Запуск — отдельное действие.")),
                        Err(error) => Err(CommandError::Message(error)),
                    }
                } else { Err("Папка «Моя музыка» не выбрана. Новое задание не добавлено.".into()) }
            }
            Command::Retry(ids) => {
                if self.saved.as_ref().is_some_and(|saved| ids.contains(&saved.record.id)) {
                    if let Some(flight) = &self.flight { flight.signal.cancel.store(false, Ordering::Release); }
                    self.advance = true;
                    Ok("Повторяем сохранение подготовленного результата без новой загрузки.".into())
                } else if self.flight.as_ref().is_some_and(|flight| ids.contains(&flight.lease.job().id)) {
                    Err("Дождитесь завершения отмены текущего задания.".into())
                } else {
                    let refs: Vec<_> = ids.iter().map(String::as_str).collect();
                    self.queue.as_mut().ok_or_else(|| CommandError::from("Очередь недоступна."))
                        .and_then(|queue| queue.retry(&refs, ticks(), &never()).map_err(CommandError::Queue))
                        .map(|count| format!("Возвращено в ожидание: {count}."))
                }
            }
            Command::ClearFinished => {
                if self.flight.is_some() || self.saved.is_some() {
                    Err("Сначала завершите текущее задание и сохранение его статуса.".into())
                } else {
                    self.queue.as_mut().ok_or_else(|| CommandError::from("Очередь недоступна."))
                        .and_then(|queue| queue.clear_finished(&never()).map_err(CommandError::Queue))
                        .map(|count| format!("Удалено завершённых записей: {count}."))
                }
            }
            Command::Reload | Command::Import(_) if self.flight.is_some() || self.saved.is_some() || self.shared.running.load(Ordering::Acquire) => {
                Err("Приостановите очередь и завершите активное задание перед повторным открытием или импортом.".into())
            }
            Command::Reload => {
                self.reload();
                if self.view.error {
                    self.shared.remember_command_failure(self.view.message.clone());
                }
                return;
            }
            Command::Import(source) => {
                let parent = self.config.queue_directory.parent().ok_or_else(|| CommandError::from("Папка профиля недоступна."));
                parent.and_then(|parent| fs::create_dir_all(parent).map_err(|_| CommandError::from("Папка профиля недоступна.")))
                    .and_then(|()| Queue::import_from(source, &self.config.queue_directory, &never()).map_err(CommandError::Queue))
                    .map(|queue| { self.queue = Some(queue); "Очередь скопирована отдельно. Исходник сохранён; автоматического запуска нет.".into() })
            }
            Command::Start | Command::Pause | Command::Cancel(_) => unreachable!("immediate controls never enter FIFO"),
        };
        self.finish_command(request, result);
    }

    fn finish_command(&mut self, request: Option<u64>, result: Result<String, CommandError>) {
        if let Err(error) = &result {
            self.shared.remember_command_failure(error.message());
        }
        if let Some(request) = request {
            self.view.last_enqueue = Some(EnqueueOutcome {
                request,
                accepted: result.is_ok(),
                message: match &result {
                    Ok(message) => message.clone(),
                    Err(error) => error.message(),
                },
            });
        }
        match result {
            Ok(message) => self.note(message, false),
            // A committed first store must remain visible with its failure.
            // Stop scheduling before the next progress()/publish() can start
            // another job and replace this partial outcome. Retain any saved
            // publication and its receipt for explicit retry.
            Err(CommandError::Queue(error @ QueuesError::Partial { .. })) => {
                self.stop_with(error.to_string());
            }
            Err(error) => self.note(error.message(), true),
        }
        self.refresh_library();
    }

    fn finish_worker(&mut self) {
        if self.shared.stop.load(Ordering::Acquire) {
            return;
        }
        if !self
            .flight
            .as_ref()
            .and_then(|flight| flight.work.as_ref())
            .is_some_and(JoinHandle::is_finished)
        {
            return;
        }
        let mut flight = self.flight.take().expect("finished owned worker");
        let result = flight
            .work
            .take()
            .expect("finished owned worker")
            .join()
            .unwrap_or_else(|_| {
                Err("Подготовка задания завершилась неожиданно. Повторите попытку.".into())
            });
        if flight.signal.cancel.load(Ordering::Acquire) || !self.lease_current(&flight.lease) {
            *self.shared.active.lock().unwrap_or_else(|e| e.into_inner()) = None;
            if !self.shared.stop.load(Ordering::Acquire)
                && self.lease_current(&flight.lease)
                && let Some(queue) = self.queue.as_mut()
                && let Err(error) = queue.cancel(&[&flight.lease.job().id], ticks(), &never())
            {
                self.stop_with(error.to_string());
            }
            return;
        }
        match result {
            Ok(snapshot) => {
                let music = self
                    .config
                    .music_directory
                    .as_ref()
                    .ok_or_else(|| MISMATCH.to_owned())
                    .and_then(|path| path_key(path));
                let saved = music.and_then(|music| {
                    self.store.install(
                        Record::new(flight.lease.job(), flight.destination, music, snapshot),
                        &flight.signal.cancel,
                    )
                });
                match saved {
                    Ok(saved) => {
                        self.saved = Some(saved);
                        self.advance = true;
                        flight
                            .signal
                            .stage
                            .store(Stage::Prepared as usize, Ordering::Release);
                        self.flight = Some(flight);
                    }
                    Err(error) => self.fail_flight(flight, error),
                }
            }
            Err(error) => self.fail_flight(flight, error),
        }
    }

    fn fail_flight(&mut self, flight: Flight, message: String) {
        if self.shared.stop.load(Ordering::Acquire) {
            *self.shared.active.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return;
        }
        if flight.signal.cancel.load(Ordering::Acquire) {
            if self.shared.stop.load(Ordering::Acquire) {
                return;
            }
            if let Some(queue) = self.queue.as_mut() {
                match queue.cancel(&[&flight.lease.job().id], ticks(), &never()) {
                    Ok(_) => self.note("Задание отменено до публикации.", false),
                    Err(error) => self.stop_with(error.to_string()),
                }
            }
            *self.shared.active.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return;
        }
        let result = self
            .queue
            .as_mut()
            .ok_or_else(|| MISMATCH.to_owned())
            .and_then(|queue| {
                queue
                    .fail(&flight.lease, &message, ticks(), &never())
                    .map_err(|error| error.to_string())
            });
        *self.shared.active.lock().unwrap_or_else(|e| e.into_inner()) = None;
        match result {
            Ok(true) => self.note(message, true),
            Ok(false) => self.stop_with(MISMATCH),
            Err(error) => self.stop_with(format!("{message} {error}")),
        }
    }

    fn lease_current(&self, lease: &Lease) -> bool {
        self.queue.as_ref().is_some_and(|queue| {
            queue.snapshot().iter().any(|job| {
                job.id == lease.job().id
                    && job.state == State::Downloading
                    && job.attempts == lease.job().attempts
                    && job.url == lease.job().url
                    && job.collection_id == lease.job().collection_id
            })
        })
    }

    fn progress(&mut self) {
        if self.shared.stop.load(Ordering::Acquire) {
            return;
        }
        if self.recovery_error {
            if self.shared.running.load(Ordering::Acquire) {
                self.stop_with(
                    "Сначала устраните ошибку подготовленного задания и перечитайте очередь.",
                );
            }
            return;
        }
        if self.saved.is_some() {
            if !self.advance {
                return;
            }
            if let Some(saved) = self
                .saved
                .as_ref()
                .filter(|saved| saved.record.canceled)
                .cloned()
            {
                if let Err(error) = self.cancel_prepared(&saved) {
                    self.stop_with(error);
                }
                return;
            }
            match self.cleanup_completed() {
                Ok(true) => {
                    self.advance = false;
                    return;
                }
                Err(error) => {
                    self.stop_with(error);
                    return;
                }
                Ok(false) => {}
            }
            if self.published.is_none() && self.shared.blocked.load(Ordering::Acquire) {
                return;
            }
            if self.flight.is_none() {
                if let Err(error) = self.resume() {
                    self.stop_with(error);
                    return;
                }
            }
            self.advance = false;
            if let Err(error) = self.publish_result() {
                self.stop_with(error);
            }
            return;
        }
        if self.flight.is_some()
            || !self.shared.running.load(Ordering::Acquire)
            || self.shared.blocked.load(Ordering::Acquire)
        {
            return;
        }
        if self.config.music_directory.is_none() {
            self.stop_with("Выберите доступную папку «Моя музыка» перед запуском очереди.");
            return;
        }
        let lease = match self.queue.as_mut() {
            Some(queue) => match queue.start_next(ticks(), &never()) {
                Ok(Some(lease)) => lease,
                Ok(None) => {
                    self.shared.running.store(false, Ordering::Release);
                    self.note("В очереди нет ожидающих заданий.", false);
                    return;
                }
                Err(error) => {
                    self.stop_with(error.to_string());
                    return;
                }
            },
            None => {
                self.stop_with("Очередь недоступна. Перечитайте её после устранения ошибки.");
                return;
            }
        };
        let destination = execution::resolve(
            lease.job(),
            self.config.music_directory.as_ref().expect("checked music"),
        );
        let signal = Signal {
            id: lease.job().id.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            stage: Arc::new(AtomicUsize::new(Stage::Fetching as usize)),
        };
        let mut flight = Flight {
            lease,
            signal: signal.clone(),
            destination: None,
            work: None,
        };
        let destination = match destination {
            Ok(value) => value,
            Err(error) => {
                self.fail_flight(flight, error);
                return;
            }
        };
        flight.destination = destination;
        let prepare = self.prepare.clone();
        let job = flight.lease.job().clone();
        let worker_signal = signal.clone();
        let ci = self.config.ci;
        match std::thread::Builder::new()
            .name("catalog-download-prepare".into())
            .spawn(move || prepare(&job, &worker_signal, ci))
        {
            Ok(work) => {
                flight.work = Some(work);
                self.flight = Some(flight);
                *self.shared.active.lock().unwrap_or_else(|e| e.into_inner()) = Some(signal);
                self.note("Получаем и готовим следующее задание очереди.", false);
            }
            Err(_) => self.fail_flight(
                flight,
                "Не удалось создать поток подготовки. Повторите задание.".into(),
            ),
        }
    }

    fn resume(&mut self) -> Result<(), String> {
        let saved = self.saved.as_ref().ok_or(MISMATCH)?;
        self.store.verify(saved)?;
        let music = self
            .config
            .music_directory
            .as_ref()
            .ok_or("Папка «Моя музыка» не выбрана.")?;
        if path_key(music)? != saved.record.music {
            return Err(MISMATCH.into());
        }
        let queue = self.queue.as_mut().ok_or(MISMATCH)?;
        let job = queue
            .snapshot()
            .iter()
            .find(|job| saved.record.matches(job))
            .cloned()
            .ok_or(MISMATCH)?;
        let lease = queue
            .resume_prepared(&job, ticks(), &never())
            .map_err(|error| error.to_string())?;
        let stage = if self.published.is_some() {
            Stage::ReceiptPending
        } else {
            Stage::Prepared
        };
        let signal = Signal {
            id: job.id,
            cancel: Arc::new(AtomicBool::new(false)),
            stage: Arc::new(AtomicUsize::new(stage as usize)),
        };
        self.flight = Some(Flight {
            lease,
            signal: signal.clone(),
            destination: saved.record.destination,
            work: None,
        });
        *self.shared.active.lock().unwrap_or_else(|e| e.into_inner()) = Some(signal);
        Ok(())
    }

    fn verify_published(&self, record: &Record, id: Id) -> Result<(), String> {
        let music = self
            .config
            .music_directory
            .as_ref()
            .ok_or("Для подтверждения результата нужна исходная библиотека.")?;
        if path_key(music)? != record.music {
            return Err(MISMATCH.into());
        }
        let library = Library::open(music.clone())?;
        let digest = record.digest();
        let song = library
            .songs()
            .iter()
            .find(|song| song.id == id && song.digest == digest)
            .ok_or(MISMATCH)?;
        verify_source(&song.path, &record.snapshot)?;
        library.verify_current()
    }

    fn find_published(&self, record: &Record) -> Result<Option<Id>, String> {
        let music = self
            .config
            .music_directory
            .as_ref()
            .ok_or("Для проверки возможной публикации нужна исходная библиотека.")?;
        if path_key(music)? != record.music {
            return Err(MISMATCH.into());
        }
        let library = Library::open(music.clone())?;
        let digest = record.digest();
        let song = library.songs().iter().find(|song| song.digest == digest);
        let Some(song) = song else {
            library.verify_current()?;
            return Ok(None);
        };
        if record.destination.is_some_and(|id| {
            !library
                .sets()
                .iter()
                .any(|set| set.id == id && set.members.contains(&song.id))
        }) {
            return Err("Найден такой же проект, но назначение публикации не подтверждено. Библиотека и подготовленное задание сохранены.".into());
        }
        verify_source(&song.path, &record.snapshot)?;
        library.verify_current()?;
        Ok(Some(song.id))
    }

    fn publish_result(&mut self) -> Result<(), String> {
        let saved = self.saved.as_ref().ok_or(MISMATCH)?.clone();
        self.store.verify(&saved)?;
        let flight = self.flight.as_ref().ok_or(MISMATCH)?;
        if !self.lease_current(&flight.lease) || !saved.record.matches(flight.lease.job()) {
            return Err(MISMATCH.into());
        }
        let signal = flight.signal.clone();
        let lease = flight.lease.clone();
        if self.published.is_none() {
            if self.shared.stop.load(Ordering::Acquire) {
                return Err("Подготовленный проект сохранён для следующего запуска.".into());
            }
            if self.shared.blocked.load(Ordering::Acquire) {
                self.advance = true;
                return Ok(());
            }
            if signal.cancel.load(Ordering::Acquire) {
                return self.cancel_prepared(&saved);
            }
            let music = self.config.music_directory.as_ref().ok_or(MISMATCH)?;
            if path_key(music)? != saved.record.music {
                return Err(MISMATCH.into());
            }
            if execution::resolve(lease.job(), music)? != saved.record.destination {
                return Err(MISMATCH.into());
            }
            let mut library = Library::open(music.clone())?;
            execution::destination_exists(&library, saved.record.destination)?;
            self.store.verify(&saved)?;
            // Last cancellable boundary. An accepted library publication wins
            // over a later flag and is never relabeled Canceled or deleted.
            if self.shared.stop.load(Ordering::Acquire) {
                return Err("Подготовленный проект сохранён для следующего запуска.".into());
            }
            if signal.cancel.load(Ordering::Acquire) {
                return self.cancel_prepared(&saved);
            }
            if !self.lease_current(&lease) {
                return Err(MISMATCH.into());
            }
            self.queue
                .as_ref()
                .ok_or(MISMATCH)?
                .verify_current()
                .map_err(|error| error.to_string())?;
            if self.shared.blocked.load(Ordering::Acquire) {
                self.advance = true;
                return Ok(());
            }
            signal
                .stage
                .store(Stage::Publishing as usize, Ordering::Release);
            self.publish();
            if self.shared.stop.load(Ordering::Acquire) {
                signal
                    .stage
                    .store(Stage::Prepared as usize, Ordering::Release);
                return Err("Подготовленный проект сохранён для следующего запуска.".into());
            }
            if self.shared.blocked.load(Ordering::Acquire) {
                signal
                    .stage
                    .store(Stage::Prepared as usize, Ordering::Release);
                self.advance = true;
                return Ok(());
            }
            if signal.cancel.load(Ordering::Acquire) {
                return self.cancel_prepared(&saved);
            }
            // A crash after the earlier publication reaches the existing
            // digest here. Library's verified no-op preserves that song/file.
            let id = match library.save_snapshot(
                &saved.record.snapshot,
                saved.record.title(),
                None,
                saved.record.destination,
            ) {
                Ok(id) => id,
                Err(error) => {
                    signal
                        .stage
                        .store(Stage::Prepared as usize, Ordering::Release);
                    return Err(error);
                }
            };
            self.published = Some(id);
            self.view.library_revision = self.view.library_revision.saturating_add(1);
            self.publication_notified = true;
            signal.cancel.store(false, Ordering::Release);
            signal
                .stage
                .store(Stage::ReceiptPending as usize, Ordering::Release);
            self.refresh_library();
        }
        let id = self.published.ok_or(MISMATCH)?;
        self.verify_published(&saved.record, id)?;
        if !self.publication_notified {
            self.view.library_revision = self.view.library_revision.saturating_add(1);
            self.publication_notified = true;
            self.refresh_library();
        }
        let marked = if saved.record.published == Some(id) {
            saved
        } else {
            self.store.published(&saved, id)?
        };
        self.saved = Some(marked.clone());
        if !self
            .queue
            .as_mut()
            .ok_or(MISMATCH)?
            .complete(&lease, &format!("neon:{id}"), ticks(), &never())
            .map_err(|error| error.to_string())?
        {
            return Err(MISMATCH.into());
        }
        // Complete is durable even if cleanup fails. Keep its exact receipt
        // and finish only verified cleanup on the next explicit retry/restart.
        self.flight = None;
        *self.shared.active.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.store.clear(&marked)?;
        self.saved = None;
        self.published = None;
        self.publication_notified = false;
        self.note(format!("Результат очереди сохранён: neon:{id}."), false);
        Ok(())
    }

    fn cleanup_completed(&mut self) -> Result<bool, String> {
        let saved = self.saved.as_ref().ok_or(MISMATCH)?;
        let job = self
            .queue
            .as_ref()
            .and_then(|queue| {
                queue
                    .snapshot()
                    .iter()
                    .find(|job| job.id == saved.record.id)
                    .cloned()
            })
            .ok_or(MISMATCH)?;
        if job.state != State::Complete {
            return Ok(false);
        }
        let id = self.published.ok_or(MISMATCH)?;
        if !saved.record.matches(&job)
            || job.entry_id.as_deref() != Some(format!("neon:{id}").as_str())
        {
            return Err(MISMATCH.into());
        }
        self.verify_published(&saved.record, id)?;
        self.store.clear(saved)?;
        self.saved = None;
        self.published = None;
        self.publication_notified = false;
        self.note(
            "Статус сохранённого результата подтверждён; временный проект очищен.",
            false,
        );
        Ok(true)
    }

    fn publish(&mut self) {
        let observed = self.shared.wake.load(Ordering::Acquire);
        self.view.available = self.queue.is_some();
        self.view.jobs = self.queue.as_ref().map(Queue::snapshot).unwrap_or_default();
        self.view.running = self.shared.running.load(Ordering::Acquire);
        self.view.blocked = self.shared.blocked.load(Ordering::Acquire);
        self.view.commands_pending = self.shared.pending.load(Ordering::Acquire) != 0
            || self.shared.cancelling.load(Ordering::Acquire)
            || !self
                .shared
                .cancellations
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty();
        self.view.active = self
            .flight
            .as_ref()
            .map(|flight| Active {
                id: flight.lease.job().id.clone(),
                stage: stage(flight.signal.stage.load(Ordering::Acquire)),
                cancel_requested: flight.signal.cancel.load(Ordering::Acquire),
                published_id: self.published,
            })
            .or_else(|| {
                self.saved.as_ref().map(|saved| Active {
                    id: saved.record.id.clone(),
                    stage: if self.published.is_some() {
                        Stage::ReceiptPending
                    } else {
                        Stage::Prepared
                    },
                    cancel_requested: false,
                    published_id: self.published,
                })
            });
        let mut slot = self.shared.view.lock().unwrap_or_else(|e| e.into_inner());
        self.view.revision = slot.revision;
        if slot.as_ref() != &self.view {
            self.view.revision = self.view.revision.saturating_add(1);
            *slot = Arc::new(self.view.clone());
        }
        self.shared.seen.store(observed, Ordering::Release);
    }
}

fn stage(value: usize) -> Stage {
    match value {
        0 => Stage::Fetching,
        1 => Stage::Decoding,
        2 => Stage::Preparing,
        3 => Stage::Prepared,
        4 => Stage::Publishing,
        _ => Stage::ReceiptPending,
    }
}

fn verify_source(path: &Path, expected: &[u8]) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| MISMATCH)?;
    if !metadata.is_file() || metadata.len() != expected.len() as u64 {
        return Err(MISMATCH.into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| MISMATCH)?
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| MISMATCH)?;
    if bytes.len() != expected.len() || sha256(&bytes) != sha256(expected) {
        return Err(MISMATCH.into());
    }
    Ok(())
}
