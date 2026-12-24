//! A bounded local-file read and a pollable, cancelable preparation job.
//! Workers own their captured bytes and never access the studio or its stores.
#[path = "loading/selection.rs"]
pub(crate) mod selection;

use super::writing::Input;
use pianino_midi::project_file::{sha256, writing::MAX_BYTES};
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

pub(crate) fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

/// Library paths retain their existing local/regular-file restrictions.
/// A direct open remains content-based, including files with another suffix.
pub(crate) fn read(path: &Path, library: bool, cancel: &AtomicBool) -> Result<Loaded, String> {
    check(cancel)?;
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
        check(cancel)?;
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
        if bytes.len() > MAX_BYTES {
            return Err("Файл изменён во время чтения".into());
        }
    }
    check(cancel)?;
    let input = Input::read(path, &bytes)?;
    check(cancel)?;
    let digest = sha256(&bytes);
    check(cancel)?;
    Ok(Loaded { input, digest })
}

/// Validate on the reader lane. Saved projects use a checksum of the
/// authenticated payload as their edit token, while the library binds the
/// SHA-256 of the whole file including its checksum. Never conflate them.
pub(crate) fn registration_read(
    path: &Path,
    revision: Option<[u8; 32]>,
    captured: &pianino_midi::Project,
    cancel: &AtomicBool,
) -> Result<[u8; 32], String> {
    let loaded = read(path, true, cancel)?;
    let exact = match &loaded.input {
        Input::Score(book) if book.pending_kind().is_none() && book.text.is_none() => {
            match revision {
                Some(token) => book.disk == Some(token),
                None => book.disk.is_none() && loaded.digest == sha256(captured.bytes()),
            }
        }
        _ => false,
    };
    check(cancel)?;
    if !exact {
        return Err("Файл или открытая редакция изменились. Повторите добавление.".into());
    }
    Ok(loaded.digest)
}

pub(crate) struct Task<T> {
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<T, String>>>,
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl<T> Task<T> {
    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    /// A finished cancelled job is drained, never delivered as a success.
    /// No caller waits for a running reader or decoder on the UI thread.
    pub(crate) fn poll(&mut self) -> Option<Result<T, String>> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        let result = self
            .worker
            .take()?
            .join()
            .unwrap_or_else(|_| Err("Подготовка композиции прервалась.".into()));
        Some(check(&self.cancel).and(result))
    }
}

impl<T: Send + 'static> Task<T> {
    pub(crate) fn spawn(
        prepare: impl FnOnce(&AtomicBool) -> Result<T, String> + Send + 'static,
    ) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let worker = Builder::new()
            .name("document-reader".into())
            .spawn(move || {
                check(&flag)?;
                let result = prepare(&flag)?;
                check(&flag)?;
                Ok(result)
            })
            .map_err(|_| "Не удалось начать чтение композиции.")?;
        Ok(Self {
            cancel,
            worker: Some(worker),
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
    fn registration_distinguishes_saved_revision_from_whole_file_digest() {
        let bytes = include_bytes!("../../../../fixtures/neon-etude.mid");
        let original = Fixture::new("mid", bytes);
        let mut book = super::super::Book::read(&original.0, bytes).unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(
            registration_read(&original.0, None, &book.project, &cancel).unwrap(),
            sha256(bytes)
        );
        let saved = Fixture(original.0.with_extension("pianino"));
        book.save().unwrap();
        let (path, revision) = book.registration_source(&original.0).unwrap();
        assert_eq!(path, saved.0);
        let disk = fs::read(path).unwrap();
        let digest = registration_read(path, revision, &book.project, &cancel).unwrap();
        assert_eq!(digest, sha256(&disk));
        assert_ne!(Some(digest), revision);
        let reopened = super::super::Book::read(path, &disk).unwrap();
        assert_eq!(reopened.registration_source(path).unwrap().1, revision);
        assert!(registration_read(path, Some(digest), &book.project, &cancel).is_err());
        assert!(registration_read(path, None, &book.project, &cancel).is_err());
        let other = Fixture::new("mid", include_bytes!("../../../../fixtures/p06-dusk.mid"));
        assert!(registration_read(&other.0, None, &book.project, &cancel).is_err());
        assert!(registration_read(path, revision, &book.project, &AtomicBool::new(true)).is_err());
        assert_eq!(fs::read(&original.0).unwrap(), bytes);
        assert_eq!(fs::read(&saved.0).unwrap(), disk);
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
    fn dropping_pending_task_cancels_without_waiting_for_worker() {
        let (started, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (done, result) = mpsc::channel();
        let task = Task::spawn(move |cancel| {
            started.send(()).unwrap();
            wait.recv().unwrap();
            done.send(cancel.load(Ordering::Acquire)).unwrap();
            Ok(())
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(task);
        release.send(()).unwrap();
        assert!(result.recv_timeout(Duration::from_secs(5)).unwrap());
    }
}
