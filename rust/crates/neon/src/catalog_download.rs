//! One background queue owner per profile. Opening never starts downloads.
//! Workers never own App, HWND, playback or the user's current collection.
mod actor;
mod execution;
mod intent;
mod owner;
#[cfg(test)]
mod tests;

use crate::{
    catalog_queue::{Destination, Job, MAX_BYTES, MAX_JOBS, NewJob},
    library::Id,
};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::JoinHandle,
};

const COMMANDS: usize = 16;
const BUSY: &str = "Очередь ещё обрабатывает действия. Повторите после обновления списка.";
const CLOSED: &str = "Владелец очереди уже завершён. Откройте приложение заново.";

#[derive(Clone, Debug)]
pub(crate) struct Config {
    pub queue_directory: PathBuf,
    pub music_directory: Option<PathBuf>,
    pub ci: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Stage {
    Fetching,
    Decoding,
    Preparing,
    Prepared,
    Publishing,
    ReceiptPending,
}

impl Stage {
    pub(crate) fn caption(self) -> &'static str {
        match self {
            Self::Fetching => "Получаем исходник",
            Self::Decoding => "Читаем ноты",
            Self::Preparing => "Готовим проект",
            Self::Prepared => "Проект подготовлен",
            Self::Publishing => "Сохраняем результат",
            Self::ReceiptPending => "Сохраняем статус задания",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Active {
    pub id: String,
    pub stage: Stage,
    pub cancel_requested: bool,
    pub published_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnqueueOutcome {
    pub request: u64,
    pub accepted: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct View {
    pub loading: bool,
    pub available: bool,
    pub jobs: Arc<[Job]>,
    pub running: bool,
    pub blocked: bool,
    pub active: Option<Active>,
    pub collections: Vec<(Id, String)>,
    pub library_available: bool,
    pub library_error: Option<String>,
    pub message: String,
    pub error: bool,
    pub revision: u64,
    /// Successful publications, never library reads or collection refreshes.
    pub library_revision: u64,
    pub commands_pending: bool,
    pub last_enqueue: Option<EnqueueOutcome>,
}

#[derive(Clone, Debug)]
pub(crate) enum Command {
    Enqueue {
        request: Option<u64>,
        songs: Vec<NewJob>,
        destination: Destination,
    },
    Start,
    Pause,
    Cancel(Vec<String>),
    Retry(Vec<String>),
    ClearFinished,
    Import(PathBuf),
    Reload,
}

#[derive(Clone)]
struct Signal {
    id: String,
    cancel: Arc<AtomicBool>,
    stage: Arc<AtomicUsize>,
}

struct Shared {
    view: Mutex<Arc<View>>,
    /// A later successful command cannot acknowledge an earlier failed write.
    /// The next explicit close reports this failure before allowing exit.
    command_failure: Mutex<Option<String>>,
    active: Mutex<Option<Signal>>,
    cancellations: Mutex<HashSet<String>>,
    /// Remains set if the owner exits after taking cancellation IDs but before
    /// publishing their disk outcome. Such an action is not an idle queue.
    cancelling: AtomicBool,
    running: AtomicBool,
    blocked: AtomicBool,
    stop: AtomicBool,
    pending: AtomicUsize,
    wake: AtomicU64,
    seen: AtomicU64,
}

impl Shared {
    fn new() -> Self {
        Self {
            view: Mutex::new(Arc::new(View {
                loading: true,
                ..View::default()
            })),
            command_failure: Mutex::new(None),
            active: Mutex::new(None),
            cancellations: Mutex::new(HashSet::new()),
            cancelling: AtomicBool::new(false),
            running: AtomicBool::new(false),
            blocked: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            pending: AtomicUsize::new(0),
            wake: AtomicU64::new(0),
            seen: AtomicU64::new(0),
        }
    }
    fn wake(&self) {
        self.wake.fetch_add(1, Ordering::AcqRel);
    }
    fn remember_command_failure(&self, message: String) {
        self.command_failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(message);
    }
    fn cancel_active(&self) {
        if let Some(signal) = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            signal.cancel.store(true, Ordering::Release);
        }
    }
}

pub(crate) struct Runner {
    tx: SyncSender<Command>,
    shared: Arc<Shared>,
    work: Option<JoinHandle<()>>,
}

impl Runner {
    pub(crate) fn spawn(config: Config) -> Result<Self, String> {
        Self::spawn_using(config, Arc::new(execution::prepare))
    }

    fn spawn_using(config: Config, prepare: actor::Prepare) -> Result<Self, String> {
        if !config.queue_directory.is_absolute()
            || config
                .music_directory
                .as_ref()
                .is_some_and(|p| !p.is_absolute())
        {
            return Err("Для очереди нужны полные пути профиля и библиотеки.".into());
        }
        let shared = Arc::new(Shared::new());
        let owner = shared.clone();
        let (tx, rx) = mpsc::sync_channel(COMMANDS);
        let work = std::thread::Builder::new()
            .name("catalog-download-owner".into())
            .spawn(move || actor::run(config, owner, rx, prepare))
            .map_err(|_| "Не удалось создать владельца очереди загрузки.".to_owned())?;
        Ok(Self {
            tx,
            shared,
            work: Some(work),
        })
    }

    pub(crate) fn view(&self) -> Arc<View> {
        // The actor publishes its view and acknowledges wake under this same
        // mutex. Keep it through the atomic samples: a newer acknowledgement
        // must never make an older idle snapshot appear settled to the UI.
        let slot = self.shared.view.lock().unwrap_or_else(|e| e.into_inner());
        let view = slot.clone();
        let pending = self.shared.pending.load(Ordering::Acquire) != 0
            || self.shared.cancelling.load(Ordering::Acquire)
            || self.shared.wake.load(Ordering::Acquire) != self.shared.seen.load(Ordering::Acquire);
        let starting = self.shared.running.load(Ordering::Acquire) && !view.running;
        if pending && !view.commands_pending || starting {
            Arc::new(View {
                commands_pending: view.commands_pending || pending,
                running: view.running || starting,
                ..view.as_ref().clone()
            })
        } else {
            view
        }
    }

    /// Includes commands accepted since the last published snapshot.
    pub(crate) fn polls(&self) -> bool {
        let view = self.view();
        view.loading
            || view.running
            || view.active.is_some()
            || self.shared.pending.load(Ordering::Acquire) != 0
            || self.shared.wake.load(Ordering::Acquire) != self.shared.seen.load(Ordering::Acquire)
    }

    pub(crate) fn set_blocked(&self, blocked: bool) {
        if self.shared.blocked.swap(blocked, Ordering::AcqRel) != blocked {
            self.shared.wake();
        }
    }

    /// WM_CLOSE is allowed only after accepted disk actions have a published
    /// outcome. A concrete failure is shown once; closing again is an explicit
    /// decision after seeing it, never an automatic continuation after success.
    pub(crate) fn close_blocker(&self) -> Option<String> {
        let view = self.view();
        if self.work.as_ref().is_none_or(JoinHandle::is_finished) {
            let pending = self.shared.pending.swap(0, Ordering::AcqRel) != 0;
            let cancelling = self.shared.cancelling.swap(false, Ordering::AcqRel);
            let cancellations = {
                let mut ids = self
                    .shared
                    .cancellations
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let accepted = !ids.is_empty();
                ids.clear();
                accepted
            };
            if pending || cancelling || cancellations {
                self.shared.remember_command_failure(if view.error {
                    view.message.clone()
                } else {
                    CLOSED.into()
                });
            }
        } else if view.commands_pending
            || view
                .active
                .as_ref()
                .is_some_and(|active| active.stage == Stage::Publishing)
        {
            return Some(
                "Сохраняем действия очереди. Дождитесь результата и повторите закрытие.".into(),
            );
        }
        self.shared
            .command_failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .map(|message| {
                // Both Studio and catalog show a single status line. Keep the
                // required action ahead of the potentially long failure reason.
                format!(
                    "Для выхода повторите закрытие. Ошибка очереди: {message} Проверьте очередь."
                )
            })
    }

    pub(crate) fn send(&self, command: Command) -> Result<(), String> {
        if self.shared.stop.load(Ordering::Acquire)
            || self.work.as_ref().is_none_or(JoinHandle::is_finished)
        {
            return Err(CLOSED.into());
        }
        validate(&command)?;
        match command {
            Command::Start => {
                self.shared.running.store(true, Ordering::Release);
                self.shared.wake();
                return Ok(());
            }
            Command::Pause => {
                self.shared.running.store(false, Ordering::Release);
                self.shared.wake();
                return Ok(());
            }
            Command::Cancel(ids) => {
                // Cancellation is independent of the bounded disk-command FIFO.
                // An already published result can only finish its receipt.
                let active = self.shared.active.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(signal) = active.as_ref().filter(|s| ids.contains(&s.id)) {
                    if signal.stage.load(Ordering::Acquire) == Stage::ReceiptPending as usize {
                        return Err("Результат уже опубликован. Повторите сохранение статуса; песня останется в библиотеке.".into());
                    }
                    signal.cancel.store(true, Ordering::Release);
                }
                let view = self.view();
                let mut pending = self
                    .shared
                    .cancellations
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                for id in ids {
                    if view
                        .jobs
                        .iter()
                        .any(|job| job.id == id && job.state.active())
                    {
                        pending.insert(id);
                    }
                }
                self.shared.wake();
                return Ok(());
            }
            _ => {}
        }
        self.shared.pending.fetch_add(1, Ordering::AcqRel);
        match self.tx.try_send(command) {
            Ok(()) => {
                self.shared.wake();
                Ok(())
            }
            Err(error) => {
                self.shared.pending.fetch_sub(1, Ordering::AcqRel);
                Err(match error {
                    TrySendError::Full(_) => BUSY,
                    TrySendError::Disconnected(_) => CLOSED,
                }
                .into())
            }
        }
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.shared.running.store(false, Ordering::Release);
        self.shared.stop.store(true, Ordering::Release);
        self.shared.cancel_active();
        if let Some(work) = self.work.take() {
            let _ = work.join();
        }
    }
}

/// The same strict provider identity is used before enqueue and execution.
pub(crate) fn provider(url: &str) -> Result<crate::catalog::SourceId, String> {
    execution::provider(url)
}

fn validate(command: &Command) -> Result<(), String> {
    let bad = || "Слишком большая или неизвестная команда очереди.".to_owned();
    match command {
        Command::Enqueue {
            songs, destination, ..
        } => {
            if songs.len() > MAX_JOBS
                || destination.id.encode_utf16().count() > 128
                || destination.name.encode_utf16().count() > 512
                || songs
                    .iter()
                    .try_fold(0usize, |size, song| {
                        size.checked_add(song.url.len())?
                            .checked_add(song.title.len())
                    })
                    .is_none_or(|size| size > MAX_BYTES)
            {
                return Err(bad());
            }
            let mut source = None;
            for song in songs {
                let current = provider(&song.url)?;
                if source.is_some_and(|previous| previous != current)
                    || song.title.encode_utf16().count() > 8192
                {
                    return Err(bad());
                }
                source = Some(current);
            }
        }
        Command::Cancel(ids) | Command::Retry(ids) => {
            if ids.len() > MAX_JOBS || ids.iter().any(|id| id.encode_utf16().count() > 64) {
                return Err(bad());
            }
        }
        Command::Import(path) => {
            if !path.is_absolute() || path.as_os_str().len() > 32_768 {
                return Err(bad());
            }
        }
        _ => {}
    }
    Ok(())
}
