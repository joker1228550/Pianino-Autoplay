//! Deterministic handoff for the native CI harness, before material acquisition.
//! A release authorizes one persisted job attempt. Runtime only reads markers.
use crate::catalog_queue::Job;
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, Metadata, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAGIC: &str = "pianino-catalog-download-release-v1";
const MAX_WAIT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(15);
const BAD_DIRECTORY: &str = "Недопустимый каталог CI-разрешений загрузки.";
const BAD_MARKER: &str = "CI-маркер загрузки повреждён, подменён или недоступен.";
const CANCELED: &str = "Ожидание CI-разрешения загрузки отменено.";
const TIMEOUT: &str = "Истекло время ожидания CI-разрешения для этой попытки загрузки.";

pub(super) fn wait(job: &Job, cancel: &AtomicBool, ci: bool) -> Result<(), String> {
    // Production must not even consult test-only environment variables.
    if !ci {
        return Ok(());
    }
    let fixture = std::env::var_os("PIANINO_CATALOG_MATERIAL_FIXTURE").map(PathBuf::from);
    let gate = std::env::var_os("PIANINO_CATALOG_DOWNLOAD_GATE").map(PathBuf::from);
    if let Some(directory) = choose(ci, fixture.as_deref(), gate.as_deref())? {
        wait_at(directory, &job.id, job.attempts, cancel, MAX_WAIT)?;
    }
    Ok(())
}

fn choose<'a>(
    ci: bool,
    fixture: Option<&Path>,
    gate: Option<&'a Path>,
) -> Result<Option<&'a Path>, &'static str> {
    if !ci || !fixture.is_some_and(Path::is_absolute) {
        return Ok(None);
    }
    if gate.is_some_and(|path| !path.is_absolute()) {
        return Err(BAD_DIRECTORY);
    }
    Ok(gate)
}

fn release(id: &str, attempt: i32) -> (String, Vec<u8>) {
    let key: String = sha256(format!("{MAGIC}\0{id}\0{attempt}").as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let bytes = format!("{MAGIC}\n{key}\n").into_bytes();
    (format!("{key}.release"), bytes)
}

fn redirected(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}

fn directory(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(BAD_DIRECTORY);
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err(BAD_DIRECTORY);
        }
    }
    for parent in path.ancestors() {
        let metadata = fs::symlink_metadata(parent).map_err(|_| BAD_DIRECTORY)?;
        if !metadata.is_dir() || redirected(&metadata) {
            return Err(BAD_DIRECTORY);
        }
    }
    Ok(())
}

fn exact_file(metadata: &Metadata, length: usize) -> bool {
    metadata.is_file() && !redirected(metadata) && metadata.len() == length as u64
}

fn same_file(left: &Metadata, right: &Metadata) -> Result<bool, &'static str> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if left.dev() != right.dev() || left.ino() != right.ino() {
            return Ok(false);
        }
    }
    Ok(left.len() == right.len()
        && left.modified().map_err(|_| BAD_MARKER)? == right.modified().map_err(|_| BAD_MARKER)?)
}

fn released(root: &Path, path: &Path, expected: &[u8]) -> Result<bool, &'static str> {
    directory(root)?;
    let before = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(BAD_MARKER),
    };
    if !exact_file(&before, expected.len()) {
        return Err(BAD_MARKER);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Read-only sharing prevents replacement/writes until verification ends.
        options.share_mode(1).custom_flags(0x00200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NOFOLLOW | O_NONBLOCK: a raced link or FIFO cannot block the worker.
        options.custom_flags(0x20000 | 0x800);
    }
    let mut file = options.open(path).map_err(|_| BAD_MARKER)?;
    let opened = file.metadata().map_err(|_| BAD_MARKER)?;
    if !exact_file(&opened, expected.len()) || !same_file(&before, &opened)? {
        return Err(BAD_MARKER);
    }
    let mut bytes = Vec::with_capacity(expected.len() + 1);
    (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD_MARKER)?;
    let after = file.metadata().map_err(|_| BAD_MARKER)?;
    let current = fs::symlink_metadata(path).map_err(|_| BAD_MARKER)?;
    directory(root)?;
    if bytes != expected
        || !exact_file(&after, expected.len())
        || !exact_file(&current, expected.len())
        || !same_file(&opened, &after)?
        || !same_file(&opened, &current)?
    {
        return Err(BAD_MARKER);
    }
    Ok(true)
}

fn check(cancel: &AtomicBool, deadline: Instant) -> Result<(), &'static str> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELED)
    } else if Instant::now() >= deadline {
        Err(TIMEOUT)
    } else {
        Ok(())
    }
}

fn wait_at(
    root: &Path,
    id: &str,
    attempt: i32,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<(), &'static str> {
    let deadline = Instant::now() + timeout;
    let (name, expected) = release(id, attempt);
    let path = root.join(name);
    loop {
        check(cancel, deadline)?;
        let ready = released(root, &path, &expected)?;
        check(cancel, deadline)?;
        if ready {
            return Ok(());
        }
        std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    const ID: &str = "0123456789abcdef0123456789abcdef";
    static SERIAL: AtomicU64 = AtomicU64::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let value = Self(std::env::temp_dir().join(format!(
                "pianino-download-gate-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            )));
            fs::create_dir(&value.0).unwrap();
            value
        }
        fn put(&self, id: &str, attempt: i32) -> PathBuf {
            let (name, bytes) = release(id, attempt);
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn production_and_non_fixture_paths_ignore_gate() {
        let temp = Temp::new();
        let invalid = Some(Path::new("relative-gate"));
        assert_eq!(choose(false, Some(&temp.0), invalid), Ok(None));
        assert_eq!(choose(true, None, invalid), Ok(None));
        assert_eq!(choose(true, Some(Path::new("fixtures")), invalid), Ok(None));
        assert_eq!(choose(true, Some(&temp.0), None), Ok(None));
        assert_eq!(choose(true, Some(&temp.0), invalid), Err(BAD_DIRECTORY));
        assert_eq!(
            choose(true, Some(&temp.0), Some(&temp.0)),
            Ok(Some(temp.0.as_path()))
        );
    }

    #[test]
    fn exact_attempt_release_is_read_only() {
        let temp = Temp::new();
        let (name, bytes) = release(ID, 1);
        assert_eq!(
            name,
            "1fb8118509a56d29249912697d1467494b96439b41d536bb662d47afe45a1c97.release"
        );
        assert_eq!(bytes, b"pianino-catalog-download-release-v1\n1fb8118509a56d29249912697d1467494b96439b41d536bb662d47afe45a1c97\n");
        let path = temp.put(ID, 1);
        let cancel = AtomicBool::new(false);
        assert_eq!(
            wait_at(&temp.0, ID, 1, &cancel, Duration::from_secs(1)),
            Ok(())
        );
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn missing_or_another_attempt_times_out() {
        let temp = Temp::new();
        temp.put(ID, 1);
        temp.put("fedcba9876543210fedcba9876543210", 2);
        let cancel = AtomicBool::new(false);
        assert_eq!(
            wait_at(&temp.0, ID, 2, &cancel, Duration::from_millis(25)),
            Err(TIMEOUT)
        );
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 2);
    }

    #[test]
    fn cancellation_interrupts_a_held_attempt_and_wins_over_release() {
        let temp = Temp::new();
        let cancel = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(20));
                cancel.store(true, Ordering::Release);
            });
            assert_eq!(
                wait_at(&temp.0, ID, 1, &cancel, Duration::from_secs(5)),
                Err(CANCELED)
            );
        });
        temp.put(ID, 1);
        assert_eq!(
            wait_at(&temp.0, ID, 1, &cancel, Duration::from_secs(1)),
            Err(CANCELED)
        );
    }

    #[test]
    fn foreign_contents_oversize_and_non_regular_marker_are_errors() {
        let temp = Temp::new();
        let (name, expected) = release(ID, 1);
        let path = temp.0.join(name);
        let cancel = AtomicBool::new(false);
        let check = || wait_at(&temp.0, ID, 1, &cancel, Duration::from_secs(1));
        fs::write(&path, release(ID, 2).1).unwrap();
        assert_eq!(check(), Err(BAD_MARKER));
        fs::write(&path, [expected.as_slice(), b"\n"].concat()).unwrap();
        assert_eq!(check(), Err(BAD_MARKER));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(check(), Err(BAD_MARKER));
        fs::remove_dir(&path).unwrap();
        #[cfg(unix)]
        {
            let target = temp.0.join("other");
            fs::write(&target, expected).unwrap();
            std::os::unix::fs::symlink(&target, &path).unwrap();
            assert_eq!(check(), Err(BAD_MARKER));
            assert_eq!(fs::read(target).unwrap().len(), 101);
        }
    }
}
