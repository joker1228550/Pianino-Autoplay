//! A bounded local-file read and a pollable, cancelable preparation job.
//! Workers own their captured bytes and never access the studio or its stores.
#[cfg(test)]
#[path = "loading/observation.rs"]
pub(crate) mod observation;
#[path = "loading/selection.rs"]
pub(crate) mod selection;

use super::writing::Input;
use pianino_midi::project_file::{sha256, writing::MAX_BYTES};
pub(crate) use pianino_output::OperationError;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{Builder, JoinHandle},
};

pub(crate) const CANCELLED: &str = "Открытие отменено. Текущая композиция сохранена.";
const CHUNK: usize = 64 * 1024;

pub(crate) struct Loaded {
    pub input: Input,
    pub digest: [u8; 32],
}

impl Loaded {
    /// The source bytes, digest and saved documents remain authoritative.
    /// Only a raw SMF decoded for an explicit local import can get defaults.
    pub(super) fn apply_import(
        &mut self,
        settings: Result<crate::midi_import_settings::Settings, &'static str>,
    ) -> Result<Option<crate::midi_import_settings::Applied>, String> {
        let Input::Score(book) = &mut self.input else {
            return Ok(None);
        };
        if book.home
            || book.disk.is_some()
            || book.script.is_some()
            || book.backup.is_some()
            || !book.project.bytes().starts_with(b"MThd")
        {
            return Ok(None);
        }
        let mut next = book.project.clone();
        let applied = settings?.arrange(&mut next)?;
        // Project keeps the edit itself; Book owns the user-visible Undo/Redo
        // route. Publish only after the complete new arrangement is valid.
        book.publish_import(next);
        if let Some(applied) = applied {
            book.export_note = Some(applied.notice());
        }
        Ok(applied)
    }
}

pub(crate) fn supported(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        ["midi", "mid", "pianino", "autoplay", "txt"]
            .iter()
            .any(|v| s.eq_ignore_ascii_case(v))
    })
}

pub(crate) fn check_typed(cancel: &AtomicBool) -> Result<(), OperationError> {
    OperationError::check_stop(cancel)
}

fn message(error: OperationError) -> String {
    match error {
        OperationError::Cancelled => CANCELLED.into(),
        OperationError::Fault(error) => error,
    }
}

/// Library paths retain their existing local/regular-file restrictions.
/// A direct open remains content-based, including files with another suffix.
pub(crate) fn read(path: &Path, library: bool, cancel: &AtomicBool) -> Result<Loaded, String> {
    read_typed(path, library, cancel).map_err(message)
}

pub(crate) fn read_typed(
    path: &Path,
    library: bool,
    cancel: &AtomicBool,
) -> Result<Loaded, OperationError> {
    check_typed(cancel)?;
    if library
        && (!path.is_absolute()
            || !supported(path)
            || !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()))
    {
        return Err("Файл недоступен. Проверьте путь или добавьте его из новой папки.".into());
    }
    let mut file = File::open(path).map_err(|e| format!("Не удалось открыть файл. {e}"))?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES as u64)
    {
        return Err("Недопустимый размер файла".into());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0; CHUNK];
    loop {
        check_typed(cancel)?;
        let remaining = (MAX_BYTES + 1).saturating_sub(bytes.len());
        if remaining == 0 {
            return Err("Файл изменён во время чтения".into());
        }
        let capacity = remaining.min(CHUNK);
        let count = file
            .read(&mut chunk[..capacity])
            .map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..count]);
        #[cfg(test)]
        observation::record(path, observation::Stage::Read(count));
        if bytes.len() > MAX_BYTES {
            return Err("Файл изменён во время чтения".into());
        }
    }
    check_typed(cancel)?;
    #[cfg(test)]
    observation::record(path, observation::Stage::Decoding);
    let mut input = Input::read(path, &bytes)?;
    // Unsupported network/file-ID providers still permit ordinary reads.
    // Destructive export has its own stronger identity requirements.
    if let Ok(identity) = pianino_neon::file_identity::object_id(&file) {
        input.retain_source_identity(identity);
    }
    check_typed(cancel)?;
    #[cfg(test)]
    observation::record(path, observation::Stage::Hashing);
    let digest = sha256(&bytes);
    check_typed(cancel)?;
    Ok(Loaded { input, digest })
}

pub(crate) struct Task<T> {
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<T, OperationError>>>,
    panicked: bool,
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl<T> Task<T> {
    pub(crate) fn panicked(&self) -> bool {
        self.panicked
    }

    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    /// A finished cancelled job is drained, never delivered as a success.
    /// No caller waits for a running reader or decoder on the UI thread.
    pub(crate) fn poll(&mut self) -> Option<Result<T, String>> {
        self.poll_typed().map(|result| result.map_err(message))
    }

    pub(crate) fn poll_typed(&mut self) -> Option<Result<T, OperationError>> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        self.join_worker()
    }

    /// Only a retained owner after its UI callback/message pump may wait here.
    /// Other views deliberately keep the nonblocking cancellation-only Drop.
    pub(crate) fn cancel_and_join(&mut self) -> Option<Result<T, OperationError>> {
        self.cancel();
        self.join_worker()
    }

    fn join_worker(&mut self) -> Option<Result<T, OperationError>> {
        let result = match self.worker.take()?.join() {
            Ok(result) => result,
            Err(_) => {
                self.panicked = true;
                Err("Подготовка композиции прервалась.".into())
            }
        };
        // A later cancellation revokes publication of a successful document.
        // It cannot replace the first actual reader/preparation failure.
        Some(result.and_then(|ready| check_typed(&self.cancel).map(|()| ready)))
    }
}

impl<T: Send + 'static> Task<T> {
    pub(crate) fn spawn(
        prepare: impl FnOnce(&AtomicBool) -> Result<T, String> + Send + 'static,
    ) -> Result<Self, String> {
        Self::spawn_typed(move |cancel| prepare(cancel).map_err(OperationError::Fault))
    }

    pub(crate) fn spawn_typed(
        prepare: impl FnOnce(&AtomicBool) -> Result<T, OperationError> + Send + 'static,
    ) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let worker = Builder::new()
            .name("document-reader".into())
            .spawn(move || {
                check_typed(&flag)?;
                let result = prepare(&flag)?;
                check_typed(&flag)?;
                Ok(result)
            })
            .map_err(|_| "Не удалось начать чтение композиции.")?;
        Ok(Self {
            cancel,
            worker: Some(worker),
            panicked: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, sync::mpsc, time::Duration};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(extension: &str, bytes: &[u8]) -> Self {
            use std::sync::atomic::AtomicU64;
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "pianino-local-read-{}-{}.{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
                extension
            ));
            fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    fn finish<T>(task: &mut Task<T>) -> Result<T, String> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(result) = task.poll() {
                return result;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "worker did not finish"
            );
            std::thread::yield_now();
        }
    }

    fn finish_typed<T>(task: &mut Task<T>) -> Result<T, OperationError> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(result) = task.poll_typed() {
                return result;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "worker did not finish"
            );
            std::thread::yield_now();
        }
    }

    #[test]
    fn reader_preserves_the_captured_bytes_digest_and_note_identities() {
        let bytes = include_bytes!("../../../../fixtures/neon-etude.mid");
        let fixture = Fixture::new("mid", bytes);
        let Loaded { input, digest } = read(&fixture.0, true, &AtomicBool::new(false)).unwrap();
        let Input::Score(book) = input else {
            panic!("lost score")
        };
        let expected = pianino_midi::Project::open(bytes).unwrap();
        assert_eq!(digest, sha256(bytes));
        assert_eq!(book.project.bytes(), bytes);
        assert_eq!(book.project.ids(), expected.ids());
        assert_eq!(book.project.song(), expected.song());
    }

    #[test]
    fn direct_reader_keeps_content_detection_and_library_keeps_path_checks() {
        let bytes = include_bytes!("../../../../fixtures/neon-etude.mid");
        let fixture = Fixture::new("renamed", bytes);
        let cancel = AtomicBool::new(false);
        assert!(read(&fixture.0, false, &cancel).is_ok());
        assert!(read(&fixture.0, true, &cancel).is_err());
        assert!(read(Path::new("relative.mid"), true, &cancel).is_err());
        let bad = Fixture::new("mid", b"MThd\0\0\0\x06\0");
        assert!(
            read(&bad.0, true, &cancel)
                .err()
                .unwrap()
                .contains("обрывается")
        );
    }

    #[test]
    fn cancelled_read_never_opens_even_a_missing_path() {
        assert_eq!(
            read(Path::new("not-present.mid"), true, &AtomicBool::new(true))
                .err()
                .unwrap(),
            CANCELLED
        );
    }

    #[test]
    fn blocked_decoder_does_not_block_poll_and_cancel_discards_a_late_success() {
        let caller = std::thread::current().id();
        let (started, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let mut task = Task::spawn(move |_| {
            started.send(std::thread::current().id()).unwrap();
            wait.recv().unwrap();
            Ok(42)
        })
        .unwrap();
        assert_ne!(ready.recv_timeout(Duration::from_secs(5)).unwrap(), caller);
        assert!(task.poll().is_none());
        task.cancel();
        release.send(()).unwrap();
        assert_eq!(finish(&mut task).unwrap_err(), CANCELLED);
    }

    #[test]
    fn actual_reader_fault_survives_cancel_before_or_after_worker_completion() {
        for finished_before_cancel in [false, true] {
            let fixture = Fixture::new("mid", b"MThd\0\0\0\x06\0");
            let bytes = fs::read(&fixture.0).unwrap();
            let expected = read(&fixture.0, true, &AtomicBool::new(false))
                .err()
                .unwrap();
            let path = fixture.0.clone();
            let (observed, fault) = mpsc::channel();
            let (release, wait) = mpsc::channel();
            let mut task = Task::spawn(move |cancel| {
                let error = read(&path, true, cancel)
                    .err()
                    .expect("the actual local decoder must reject this truncated SMF");
                observed.send(error.clone()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                Err::<(), _>(error)
            })
            .unwrap();
            assert_eq!(
                fault.recv_timeout(Duration::from_secs(5)).unwrap(),
                expected
            );
            if finished_before_cancel {
                release.send(()).unwrap();
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                while !task.worker.as_ref().unwrap().is_finished() {
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::yield_now();
                }
            }
            task.cancel();
            if !finished_before_cancel {
                release.send(()).unwrap();
            }
            assert_eq!(finish(&mut task).unwrap_err(), expected);
            assert!(task.worker.is_none(), "fault was not joined");
            assert_eq!(fs::read(&fixture.0).unwrap(), bytes);
        }
    }

    #[test]
    fn worker_panic_survives_a_late_cancellation() {
        let (started, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let mut task = Task::<()>::spawn(move |_| {
            started.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            panic!("document preparation test panic");
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        task.cancel();
        release.send(()).unwrap();
        assert_eq!(
            finish(&mut task).unwrap_err(),
            "Подготовка композиции прервалась."
        );
        assert!(task.worker.is_none(), "panicked worker was not joined");
        assert!(task.panicked());
    }

    #[test]
    fn typed_reader_cancellation_is_distinct_from_a_fault_with_the_same_message() {
        for real_cancellation in [false, true] {
            let (started, ready) = mpsc::channel();
            let (release, wait) = mpsc::channel();
            let mut task = Task::<()>::spawn_typed(move |cancel| {
                started.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                if real_cancellation {
                    read_typed(Path::new("not-present.mid"), true, cancel).map(|_| ())
                } else {
                    Err(OperationError::Fault(CANCELLED.into()))
                }
            })
            .unwrap();
            ready.recv_timeout(Duration::from_secs(5)).unwrap();
            task.cancel();
            release.send(()).unwrap();
            assert_eq!(
                finish_typed(&mut task),
                Err(if real_cancellation {
                    OperationError::Cancelled
                } else {
                    OperationError::Fault(CANCELLED.into())
                })
            );
            assert!(!task.panicked(), "typed failure was relabelled as a panic");
        }
    }

    #[test]
    fn explicit_shutdown_joins_actual_reader_and_retains_fault_without_publishing_success() {
        for corrupt in [false, true] {
            let fixture = Fixture::new(
                "mid",
                if corrupt {
                    b"MThd\0\0\0\x06\0"
                } else {
                    include_bytes!("../../../../fixtures/neon-etude.mid")
                },
            );
            let before = fs::read(&fixture.0).unwrap();
            let path = fixture.0.clone();
            let (observed, read_result) = mpsc::channel();
            let (release, wait) = mpsc::channel();
            let mut task = Task::spawn_typed(move |cancel| {
                let result = read_typed(&path, true, cancel).map(|loaded| loaded.digest);
                observed.send(result.clone()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                result
            })
            .unwrap();
            let original = read_result.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(original.is_err(), corrupt);
            let stop = task.cancel.clone();
            let owner = std::thread::spawn(move || {
                let result = task.cancel_and_join();
                assert!(task.worker.is_none());
                assert!(task.cancel_and_join().is_none(), "worker joined twice");
                result.unwrap()
            });
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !stop.load(Ordering::Acquire) {
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert!(!owner.is_finished(), "shutdown detached the held reader");
            release.send(()).unwrap();
            assert_eq!(
                owner.join().unwrap(),
                if corrupt {
                    original
                } else {
                    Err(OperationError::Cancelled)
                }
            );
            assert_eq!(fs::read(&fixture.0).unwrap(), before);
        }
    }

    #[test]
    fn dropping_pending_task_cancels_without_waiting_for_worker() {
        let (started, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (done, result) = mpsc::channel();
        let task = Task::spawn(move |cancel| {
            started.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            done.send(cancel.load(Ordering::Acquire)).unwrap();
            Ok(())
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let before = std::time::Instant::now();
        drop(task);
        assert!(
            before.elapsed() < Duration::from_secs(1),
            "Drop blocked the UI owner"
        );
        release.send(()).unwrap();
        assert!(result.recv_timeout(Duration::from_secs(5)).unwrap());
    }
}
