//! One owned, cancellable local group reader. Completion never writes the
//! library: the window must admit the entire group after joining the reader.
use crate::notes::loading;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{Builder, JoinHandle},
};

pub(crate) type Files = Vec<(PathBuf, [u8; 32])>;
pub(crate) const CANCELLED: &str = "Импорт отменён. Список не изменился.";
const LIMIT: usize = 10_000;

fn check(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

pub(crate) fn prepare(
    paths: Vec<PathBuf>,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, usize),
) -> Result<Files, String> {
    let mut files = Vec::new();
    for path in paths {
        check(cancelled)?;
        if path.is_absolute() && fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            let start = files.len();
            for item in fs::read_dir(path).map_err(|_| "Нет доступа к выбранной папке")?
            {
                check(cancelled)?;
                let item = item.map_err(|_| "Не удалось прочитать список файлов")?;
                if item
                    .file_type()
                    .map_err(|_| "Не удалось проверить файл")?
                    .is_file()
                    && loading::supported(&item.path())
                {
                    files.push(item.path());
                    if files.len() > LIMIT {
                        return Err("В одной группе можно добавить до 10 000 файлов".into());
                    }
                }
            }
            files[start..].sort();
        } else {
            files.push(path);
        }
        if files.len() > LIMIT {
            return Err("В одной группе можно добавить до 10 000 файлов".into());
        }
    }
    if files.is_empty() {
        return Err("В папке нет MIDI, TXT или проектов Pianino".into());
    }
    let total = files.len();
    progress(0, total);
    let mut valid = Vec::with_capacity(total);
    for path in files {
        check(cancelled)?;
        let loaded = loading::read(&path, true, cancelled).map_err(|why| {
            if why == loading::CANCELLED {
                CANCELLED.into()
            } else {
                format!(
                    "{} — {why}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )
            }
        })?;
        check(cancelled)?;
        valid.push((path, loaded.digest));
        progress(valid.len(), total);
    }
    check(cancelled)?;
    Ok(valid)
}

#[derive(Default)]
struct Counts {
    done: AtomicUsize,
    total: AtomicUsize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Exit {
    #[default]
    Stay,
    Library,
    Window,
}

pub(crate) struct Completion {
    pub result: Result<Files, String>,
    pub exit: Exit,
}

pub(crate) struct Scan {
    counts: Arc<Counts>,
    displayed: (usize, usize),
    cancelled: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<Files, String>>>,
    exit: Exit,
}

impl Scan {
    pub(crate) fn spawn(paths: Vec<PathBuf>, pause_at_first: bool) -> Result<Self, String> {
        Self::spawn_with(move |flag, counts| {
            prepare(paths, flag, |done, total| {
                if done == 0 {
                    counts.total.store(total, Ordering::Relaxed);
                }
                counts.done.store(done, Ordering::Release);
                // The existing private CI fixture can hold the real reader at
                // a file boundary. Cancellation is still observed promptly.
                if pause_at_first && done == 1 {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                    while !flag.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
            })
        })
    }

    fn spawn_with(
        work: impl FnOnce(&AtomicBool, &Counts) -> Result<Files, String> + Send + 'static,
    ) -> Result<Self, String> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let counts = Arc::new(Counts::default());
        let progress = counts.clone();
        let worker = Builder::new()
            .name("music-import".into())
            .spawn(move || work(&flag, &progress))
            .map_err(|_| "Не удалось начать проверку файлов")?;
        Ok(Self {
            counts,
            displayed: (0, 0),
            cancelled,
            worker: Some(worker),
            exit: Exit::Stay,
        })
    }

    pub(crate) fn progress(&self) -> (usize, usize) {
        (
            self.counts.done.load(Ordering::Acquire),
            self.counts.total.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn progress_changed(&mut self) -> bool {
        let next = self.progress();
        let changed = next != self.displayed;
        self.displayed = next;
        changed
    }

    pub(crate) fn cancelling(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub(crate) fn cancel(&mut self, exit: Exit) {
        self.exit = self.exit.max(exit);
        self.cancelled.store(true, Ordering::Release);
    }

    pub(crate) fn request_window_close(&mut self, ordinary: bool) {
        // Refusing a stale updater permit may stop work, but cannot turn that
        // refusal into a deferred ordinary exit after the permit is cancelled.
        self.cancel(if ordinary { Exit::Window } else { Exit::Stay });
    }

    /// No UI callback joins a running reader. Retain the owner until this
    /// method returns, including cancellation after the worker has finished.
    pub(crate) fn poll(&mut self) -> Option<Completion> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        let result = self.join();
        Some(Completion {
            result,
            exit: self.exit,
        })
    }

    fn join(&mut self) -> Result<Files, String> {
        let result = self
            .worker
            .take()
            .expect("one owned library reader")
            .join()
            .unwrap_or_else(|_| Err("Проверка файлов прервалась".into()));
        // A late Cancel revokes a successful batch, but must not overwrite
        // a real decode/read failure which the worker has already observed.
        match result {
            Ok(_) if self.cancelling() => Err(CANCELLED.into()),
            result => result,
        }
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel(Exit::Stay);
        // Normal UI paths retain Scan until poll joins. This final fallback
        // is used only by the outer application teardown, outside callbacks.
        if self.worker.is_some() {
            let _ = self.join();
        }
    }
}

pub(crate) fn paused_fixture(paths: &[PathBuf], ci: bool) -> bool {
    ci && paths.len() == 1
        && std::env::var_os("PIANINO_PAUSE_SCAN")
            .is_some_and(|name| paths[0].file_name() == Some(name.as_os_str()))
}

#[cfg(test)]
mod tests;
