//! A supervised companion process owns every scan and deletion. The UI
//! holds only an immutable request and an atomic cancellation request.
use super::process::Process;
use pianino_neon::maintenance::{
    CacheManifest, CleanupOutcome, CleanupPlan, MANIFEST_LIMIT, Mode, REPORT_LIMIT, Selection,
    StorageReviewV2, Usage,
};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::Read,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const STDERR_LIMIT: usize = 2048;
const BAD: &str = "Модуль не подтвердил результат. Повторите расчёт выбранной области.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Scope {
    pub generation: u64,
    pub root: PathBuf,
    pub mode: Mode,
    pub selection: Option<Selection>,
}

#[derive(Clone, Debug)]
pub(super) struct Reviewed {
    pub scope: Scope,
    pub identity: PathBuf,
    pub plan: CleanupPlan,
    pub manifest: Arc<CacheManifest>,
}

#[derive(Clone, Debug)]
pub(super) enum Request {
    Inspect(Scope),
    Apply(Reviewed),
}

impl Request {
    pub fn scope(&self) -> &Scope {
        match self {
            Self::Inspect(scope) => scope,
            Self::Apply(plan) => &plan.scope,
        }
    }
    pub fn writes(&self) -> bool {
        matches!(self, Self::Apply(_))
    }
}

pub(super) enum Reply {
    Inspected {
        usage: Usage,
        reviewed: Option<Reviewed>,
    },
    Applied(CleanupOutcome),
    CancelledBeforeApply,
    ScanCancelled,
}

pub(super) struct Finished {
    pub request: Request,
    pub reply: Result<Reply, String>,
}

pub(super) struct Job {
    pub request: Request,
    cancel: Arc<AtomicBool>,
    work: Option<JoinHandle<Finished>>,
}

impl Job {
    pub fn spawn(exe: PathBuf, request: Request) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let task = request.clone();
        let work = thread::Builder::new()
            .name("data-maintenance".into())
            .spawn(move || {
                let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run(&exe, &task, &stop)
                }))
                .unwrap_or_else(|_| {
                    Err(
                        "Проверка данных прервана. Результат не подтверждён; пересчитайте область."
                            .into(),
                    )
                });
                Finished {
                    request: task,
                    reply,
                }
            })
            .map_err(|_| "Не удалось создать фоновую задачу обслуживания.")?;
        Ok(Self {
            request,
            cancel,
            work: Some(work),
        })
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    pub fn cancelling(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    pub fn finished(&self) -> bool {
        self.work.as_ref().is_some_and(|w| w.is_finished())
    }
    pub fn take_finished(&mut self) -> Option<Finished> {
        if !self.finished() {
            return None;
        }
        self.wait_finished()
    }
    /// Used only after the UI message loop has ended. Window callbacks
    /// must use take_finished so a writer never blocks their dispatch.
    pub fn wait_finished(&mut self) -> Option<Finished> {
        Some(self.work.take()?.join().unwrap_or_else(|_| Finished {
            request: self.request.clone(),
            reply: Err(BAD.into()),
        }))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
        // Normal Back/Close retains Job until take_finished. Even an
        // unexpected owner drop leaves the already running observer thread
        // owning and waiting for the child; it never hands a child to UI.
        if self.finished() {
            let _ = self.take_finished();
        }
    }
}

fn identity(root: &Path) -> Result<PathBuf, String> {
    if !root.is_absolute() {
        return Err("Нужна абсолютная папка выбранной области.".into());
    }
    let meta = fs::symlink_metadata(root).map_err(|_| "Выбранная папка недоступна.")?;
    use std::os::windows::fs::MetadataExt;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err("Выберите обычную папку, без перенаправления.".into());
    }
    fs::canonicalize(root).map_err(|_| "Не удалось подтвердить выбранную папку.".into())
}

fn run(exe: &Path, request: &Request, stop: &Arc<AtomicBool>) -> Result<Reply, String> {
    let scope = request.scope();
    if stop.load(Ordering::Acquire) {
        return Ok(if request.writes() {
            Reply::CancelledBeforeApply
        } else {
            Reply::ScanCancelled
        });
    }
    let root_id = identity(&scope.root)?;
    match request {
        Request::Inspect(_) => {
            let (usage, reviewed) =
                if let (Mode::LegacyPortable, Some(selection)) = (scope.mode, scope.selection) {
                    let args = vec![
                        "--review-cache-cleanup-v2".into(),
                        scope.root.clone().into_os_string(),
                        selection.argument().into(),
                    ];
                    let Some(text) = invoke(exe, &args, stop, None)? else {
                        return Ok(Reply::ScanCancelled);
                    };
                    let review = StorageReviewV2::parse(selection, &text).map_err(|_| BAD)?;
                    (
                        review.usage,
                        Some(Reviewed {
                            scope: scope.clone(),
                            identity: root_id.clone(),
                            plan: review.plan,
                            manifest: Arc::new(review.manifest),
                        }),
                    )
                } else {
                    let args = vec![
                        "--storage-usage".into(),
                        scope.root.clone().into_os_string(),
                        scope.mode.argument().into(),
                    ];
                    let Some(text) = invoke(exe, &args, stop, None)? else {
                        return Ok(Reply::ScanCancelled);
                    };
                    (Usage::parse(scope.mode, &text).map_err(|_| BAD)?, None)
                };
            if stop.load(Ordering::Acquire) {
                return Ok(Reply::ScanCancelled);
            }
            if identity(&scope.root)? != root_id {
                return Err("Выбранная область изменилась во время расчёта.".into());
            }
            Ok(Reply::Inspected { usage, reviewed })
        }
        Request::Apply(reviewed) => {
            if scope.mode != Mode::LegacyPortable
                || scope.selection != Some(reviewed.plan.selection)
                || root_id != reviewed.identity
                || reviewed.manifest.validate(&reviewed.plan).is_err()
            {
                return Err("Область плана изменилась. Очистка не запущена.".into());
            }
            let mut marker = Marker::new(&root_id)?;
            if stop.load(Ordering::Acquire) {
                return Ok(Reply::CancelledBeforeApply);
            }
            let args = vec![
                "--apply-cache-cleanup".into(),
                scope.root.clone().into_os_string(),
                reviewed.plan.selection.argument().into(),
                reviewed.plan.digest.hex().into(),
                marker.path.clone().into_os_string(),
            ];
            let Some(text) = invoke(exe, &args, stop, Some(&mut marker))? else {
                return Ok(Reply::CancelledBeforeApply);
            };
            let outcome = CleanupOutcome::parse(&reviewed.plan, &text).map_err(|_| BAD)?;
            Ok(Reply::Applied(outcome))
        }
    }
}

/// No operation directory or file is created until cancellation. The
/// unique control file is outside the installation and kernel-owned via
/// DELETE_ON_CLOSE, including when Studio is forcibly terminated.
struct Marker {
    path: PathBuf,
    file: Option<File>,
    _guard: File,
}

fn comparable(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_uppercase()
}

fn overlaps(a: &Path, b: &Path) -> bool {
    let a = comparable(a);
    let b = comparable(b);
    a == b || a.starts_with(&format!("{b}\\")) || b.starts_with(&format!("{a}\\"))
}

impl Marker {
    fn new(root: &Path) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let temp =
            fs::canonicalize(std::env::temp_dir()).map_err(|_| "Папка для отмены недоступна.")?;
        let id = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| "Исчерпан счётчик операций.")?;
        let path = temp.join(format!(
            "pianino-maintenance-{}-{id}.cancel",
            std::process::id()
        ));
        if overlaps(root, &path) {
            return Err(
                "Папка отмены пересекается с выбранной установкой. Выберите отдельную установку."
                    .into(),
            );
        }
        let guard = OpenOptions::new()
            .read(true)
            .share_mode(3)
            .custom_flags(0x02000000 | 0x00200000)
            .open(&temp)
            .map_err(|_| "Не удалось закрепить папку отмены.")?;
        if !matches!(fs::symlink_metadata(&path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        {
            return Err("Не удалось выделить отдельный путь отмены.".into());
        }
        Ok(Self {
            path,
            file: None,
            _guard: guard,
        })
    }
    fn request(&mut self) -> Result<(), String> {
        if self.file.is_some() {
            return Ok(());
        }
        // The backend checks existence, not contents. Its metadata probe
        // sees either this file or a sharing violation, both mean Stop.
        let file = OpenOptions::new()
            .write(true)
            .access_mode(0x40010000)
            .create_new(true)
            .share_mode(0)
            .custom_flags(0x04000000 | 0x00200000)
            .open(&self.path)
            .map_err(|_| "Не удалось создать запрос отмены. Дождитесь выхода модуля.")?;
        self.file = Some(file);
        Ok(())
    }
}

struct Captured {
    bytes: Vec<u8>,
    overflow: bool,
    failed: bool,
}
fn drain(mut pipe: impl Read, limit: usize) -> Captured {
    let mut result = Captured {
        bytes: Vec::with_capacity(limit),
        overflow: false,
        failed: false,
    };
    let mut block = [0u8; 2048];
    loop {
        match pipe.read(&mut block) {
            Ok(0) => return result,
            Ok(count) => {
                let keep = count.min(limit.saturating_sub(result.bytes.len()));
                result.bytes.extend_from_slice(&block[..keep]);
                result.overflow |= keep != count;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => {
                result.failed = true;
                return result;
            }
        }
    }
}

/// Only the supervisor owns this guard. Early return and unwinding request
/// cooperative cancellation and wait for a writer; they never kill it.
struct Observed<'a> {
    child: Process,
    marker: Option<&'a mut Marker>,
    exited: bool,
}
impl Observed<'_> {
    fn stop(&mut self) {
        if let Some(marker) = self.marker.as_deref_mut() {
            let _ = marker.request();
        } else {
            let _ = self.child.kill();
        }
    }
}
impl Drop for Observed<'_> {
    fn drop(&mut self) {
        if !self.exited {
            self.stop();
            self.child.stdout.take();
            self.child.stderr.take();
            let _ = self.child.wait();
        }
    }
}

fn invoke(
    exe: &Path,
    args: &[OsString],
    stop: &Arc<AtomicBool>,
    marker: Option<&mut Marker>,
) -> Result<Option<String>, String> {
    // Cancellation can arrive while the caller prepares the arguments.
    // Neither a reader nor a writer should be started when it is already
    // observable here; None means no child was created by this invocation.
    if stop.load(Ordering::Acquire) {
        return Ok(None);
    }
    let child = Process::spawn(exe, args)
        .map_err(|_| "Не удалось запустить локальный модуль обслуживания.")?;
    let mut observed = Observed {
        child,
        marker,
        exited: false,
    };
    let stdout = observed.child.stdout.take().ok_or(BAD)?;
    let stderr = observed.child.stderr.take().ok_or(BAD)?;
    let output_limit = if args
        .first()
        .is_some_and(|arg| arg == "--review-cache-cleanup-v2")
    {
        MANIFEST_LIMIT
    } else {
        REPORT_LIMIT
    };
    let out = thread::Builder::new()
        .name("data-stdout".into())
        .spawn(move || drain(stdout, output_limit));
    let err = thread::Builder::new()
        .name("data-stderr".into())
        .spawn(move || drain(stderr, STDERR_LIMIT));
    let (out, err) = match (out, err) {
        (Ok(out), Ok(err)) => (out, err),
        (out, err) => {
            observed.stop();
            observed.exited = observed.child.wait().is_ok();
            if let Ok(reader) = out {
                let _ = reader.join();
            }
            if let Ok(reader) = err {
                let _ = reader.join();
            }
            return Err("Не удалось наблюдать ответ модуля. Пересчитайте область.".into());
        }
    };
    let mut cancelled_scan = false;
    let mut cancellation_error = None;
    let status = loop {
        if stop.load(Ordering::Acquire) {
            if let Some(marker) = observed.marker.as_deref_mut() {
                if cancellation_error.is_none() {
                    cancellation_error = marker.request().err();
                }
            } else if !cancelled_scan {
                let _ = observed.child.kill();
                cancelled_scan = true;
            }
        }
        match observed.child.try_wait() {
            Ok(Some(status)) => {
                observed.exited = true;
                break Ok(status);
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                observed.stop();
                observed.exited = observed.child.wait().is_ok();
                break Err(BAD.to_owned());
            }
        }
    };
    let stdout = out.join().map_err(|_| BAD)?;
    let stderr = err.join().map_err(|_| BAD)?;
    let status = status?;
    if cancelled_scan {
        return Ok(None);
    }
    if stdout.overflow || stdout.failed || stderr.overflow || stderr.failed {
        return Err(BAD.into());
    }
    if !status.success() {
        let error = String::from_utf8_lossy(&stderr.bytes);
        let error = error.trim_start();
        let error = error
            .strip_prefix("Стенд переключения: ")
            .unwrap_or(error)
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(240)
            .collect::<String>();
        return Err(if error.is_empty() { BAD.into() } else { error });
    }
    if let Some(error) = cancellation_error {
        return Err(error);
    }
    String::from_utf8(stdout.bytes)
        .map(Some)
        .map_err(|_| BAD.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_writer_is_not_spawned_or_reported_as_a_failed_cleanup() {
        let root = std::env::temp_dir().join("pianino-maintenance-cancel-test-installation");
        let mut marker = Marker::new(&root).unwrap();
        let stop = Arc::new(AtomicBool::new(true));
        let nonexistent = root.join("missing-companion.exe");
        assert!(
            invoke(&nonexistent, &[], &stop, Some(&mut marker))
                .unwrap()
                .is_none()
        );
        assert!(marker.file.is_none());
        assert!(!marker.path.exists());
    }

    #[test]
    fn bounded_pipe_reader_drains_overflow_and_preserves_exact_short_output() {
        let short = drain(std::io::Cursor::new(b"abc"), 8);
        assert_eq!(short.bytes, b"abc");
        assert!(!short.overflow && !short.failed);
        let large = drain(std::io::Cursor::new(vec![b'x'; 100_000]), 32);
        assert_eq!(large.bytes.len(), 32);
        assert!(large.overflow && !large.failed);
        assert!(overlaps(Path::new(r"C:\App"), Path::new(r"c:\app\Temp")));
        assert!(!overlaps(
            Path::new(r"C:\App"),
            Path::new(r"C:\Application")
        ));
    }
}
