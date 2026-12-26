//! Bounded local preparation in the existing private Windows process job.
//! The window retains only cancellation and completion; pipes, decoding and
//! process waits belong to background threads. Publication must be atomic.
use super::{Result, Work};
use crate::recognition_ui::TransferProgress;
use crate::win::data::process::Process;
use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const OUTPUT_LIMIT: usize = 16 * 1024 * 1024;
const ERROR_LIMIT: usize = 256 * 1024;
const CANCELLED: &str = "Операция остановлена. Повторно проверьте исходные данные и результат.";
const TIMEOUT: &str = "Операция превысила допустимое время и остановлена. Повторно проверьте исходные данные и результат.";
const BAD: &str = "Локальный модуль не подтвердил результат подготовки.";
const WAV_UNCONFIRMED: &str = "Остановка WAV не подтверждена. Проверьте итоговый и временный файлы; автоматически ничего не удалено.";
const WAV_GRACE: Duration = Duration::from_secs(30);
const LINK_CANCELLED: &str = "Получение исходника отменено до публикации.";
const LINK_UNCONFIRMED: &str = "Остановка загрузки не подтверждена. Проверьте выбранный файл; автоматически ничего не удалено.";

#[derive(Clone, Copy)]
enum Mode<'a> {
    Hard,
    Wav,
    Link(&'a [u8], &'a Arc<Mutex<TransferProgress>>),
    Model(&'a Arc<Mutex<TransferProgress>>),
}

impl Mode<'_> {
    fn cooperative(self) -> bool {
        !matches!(self, Self::Hard)
    }

    fn cancelled(self) -> &'static str {
        match self {
            Self::Hard => CANCELLED,
            Self::Wav => pianino_preview::wav::CANCELLED,
            Self::Link(..) => LINK_CANCELLED,
            Self::Model(_) => "Получение пакета моделей отменено до публикации.",
        }
    }

    fn unconfirmed(self) -> &'static str {
        match self {
            Self::Link(..) | Self::Model(_) => LINK_UNCONFIRMED,
            _ => WAV_UNCONFIRMED,
        }
    }
}

pub(in crate::win) struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub(in crate::win) fn request(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub(in crate::win) fn requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

impl Drop for Cancel {
    fn drop(&mut self) {
        self.request();
    }
}

/// Own cancellation across a sequence of bounded local commands. In
/// particular, retiring the MIDI export cannot leave its verification child
/// running after the queue window has released the export owner.
pub(super) fn spawn_operation(
    name: &str,
    operation: impl FnOnce(&AtomicBool) -> Result<String> + Send + 'static,
) -> Result<(Work, Cancel)> {
    let cancel = Cancel(Arc::new(AtomicBool::new(false)));
    let stop = Arc::clone(&cancel.0);
    let work = thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            if stop.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            operation(&stop)
        })
        .map_err(|_| "Не удалось создать фоновую задачу подготовки.")?;
    Ok((work, cancel))
}

pub(in crate::win) fn spawn(
    exe: PathBuf,
    args: Vec<OsString>,
    budget: Duration,
) -> Result<(Work, Cancel)> {
    let cancel = Cancel(Arc::new(AtomicBool::new(false)));
    let stop = Arc::clone(&cancel.0);
    let work = thread::Builder::new()
        .name("local-preparation".into())
        .spawn(move || run(&exe, &args, &stop, budget, OUTPUT_LIMIT, ERROR_LIMIT))
        .map_err(|_| "Не удалось создать фоновую задачу подготовки.")?;
    Ok((work, cancel))
}

pub(in crate::win) fn spawn_cooperative(
    exe: PathBuf,
    args: Vec<OsString>,
    budget: Duration,
) -> Result<(Work, Cancel)> {
    let cancel = Cancel(Arc::new(AtomicBool::new(false)));
    let stop = Arc::clone(&cancel.0);
    let work = thread::Builder::new()
        .name("recognition-wav-export".into())
        .spawn(move || {
            run_mode(
                &exe,
                &args,
                &stop,
                budget,
                OUTPUT_LIMIT,
                ERROR_LIMIT,
                Mode::Wav,
            )
        })
        .map_err(|_| "Не удалось создать фоновый экспорт WAV.")?;
    Ok((work, cancel))
}

pub(super) fn spawn_link(
    exe: PathBuf,
    args: Vec<OsString>,
    packet: Vec<u8>,
    budget: Duration,
) -> Result<(Work, Cancel, Arc<Mutex<TransferProgress>>)> {
    let cancel = Cancel(Arc::new(AtomicBool::new(false)));
    let stop = Arc::clone(&cancel.0);
    let progress = Arc::new(Mutex::new(TransferProgress::default()));
    let observed = Arc::clone(&progress);
    let work = thread::Builder::new()
        .name("recognition-link-download".into())
        .spawn(move || {
            run_mode(
                &exe,
                &args,
                &stop,
                budget,
                OUTPUT_LIMIT,
                ERROR_LIMIT,
                Mode::Link(&packet, &observed),
            )
        })
        .map_err(|_| "Не удалось создать задачу получения аудио.")?;
    Ok((work, cancel, progress))
}

pub(in crate::win) fn spawn_model_download(
    exe: PathBuf,
    args: Vec<OsString>,
    budget: Duration,
) -> Result<(Work, Cancel, Arc<Mutex<TransferProgress>>)> {
    let cancel = Cancel(Arc::new(AtomicBool::new(false)));
    let stop = Arc::clone(&cancel.0);
    let progress = Arc::new(Mutex::new(TransferProgress::default()));
    let observed = Arc::clone(&progress);
    let work = thread::Builder::new()
        .name("signed-model-download".into())
        .spawn(move || {
            run_mode(
                &exe,
                &args,
                &stop,
                budget,
                OUTPUT_LIMIT,
                ERROR_LIMIT,
                Mode::Model(&observed),
            )
        })
        .map_err(|_| "Не удалось начать получение пакета моделей.")?;
    Ok((work, cancel, progress))
}

/// Only tagged, bounded progress lines reach the live UI. The ordinary
/// error text remains intact for the existing cancellation/result checks.
fn drain_link(
    pipe: impl Read,
    limit: usize,
    failed: &AtomicBool,
    progress: &Mutex<TransferProgress>,
    model: bool,
) -> Vec<u8> {
    let mut reader = BufReader::new(pipe);
    let mut errors = Vec::new();
    let mut line = Vec::with_capacity(256);
    loop {
        line.clear();
        let count = match reader.by_ref().take(4097).read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => {
                failed.store(true, Ordering::Release);
                break;
            }
        };
        if count > 4096 {
            failed.store(true, Ordering::Release);
            break;
        }
        if line.starts_with(b"link-progress=") {
            if let Ok(mut state) = progress.lock() {
                match std::str::from_utf8(&line) {
                    Ok(text) if text.ends_with('\n') => {
                        let text = text.trim_end_matches(['\r', '\n']);
                        if model {
                            state.observe_bounded(text, pianino_neon::model_package::ARCHIVE_LIMIT);
                        } else {
                            state.observe(text);
                        }
                    }
                    _ => *state = TransferProgress::Invalid,
                }
            }
        } else {
            let keep = count.min(limit.saturating_sub(errors.len()));
            errors.extend_from_slice(&line[..keep]);
            if keep != count {
                failed.store(true, Ordering::Release);
            }
        }
    }
    errors
}

fn drain(mut pipe: impl Read, limit: usize, failed: &AtomicBool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(limit.min(8192));
    let mut block = [0u8; 8192];
    loop {
        match pipe.read(&mut block) {
            Ok(0) => break,
            Ok(count) => {
                let keep = count.min(limit.saturating_sub(bytes.len()));
                bytes.extend_from_slice(&block[..keep]);
                if keep != count {
                    failed.store(true, Ordering::Release);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => {
                failed.store(true, Ordering::Release);
                break;
            }
        }
    }
    bytes
}

pub(in crate::win) fn run(
    exe: &Path,
    args: &[OsString],
    stop: &AtomicBool,
    budget: Duration,
    output_limit: usize,
    error_limit: usize,
) -> Result<String> {
    run_mode(
        exe,
        args,
        stop,
        budget,
        output_limit,
        error_limit,
        Mode::Hard,
    )
}

fn run_mode(
    exe: &Path,
    args: &[OsString],
    stop: &AtomicBool,
    budget: Duration,
    output_limit: usize,
    error_limit: usize,
    mode: Mode<'_>,
) -> Result<String> {
    let cooperative = mode.cooperative();
    if stop.load(Ordering::Acquire) {
        return Err(mode.cancelled().into());
    }
    let mut child = if cooperative {
        Process::spawn_cancellable(exe, args)
    } else {
        Process::spawn(exe, args)
    }
    .map_err(|_| "Не удалось запустить локальную подготовку.")?;
    let stdout = child.stdout.take().ok_or(BAD)?;
    let stderr = child.stderr.take().ok_or(BAD)?;
    let failed = Arc::new(AtomicBool::new(false));
    let out_failed = Arc::clone(&failed);
    let err_failed = Arc::clone(&failed);
    let out = thread::Builder::new()
        .name("preparation-stdout".into())
        .spawn(move || drain(stdout, output_limit, &out_failed));
    let observed = match mode {
        Mode::Link(_, progress) | Mode::Model(progress) => Some(Arc::clone(progress)),
        _ => None,
    };
    let model = matches!(mode, Mode::Model(_));
    let err = thread::Builder::new()
        .name("preparation-stderr".into())
        .spawn(move || match observed {
            Some(progress) => drain_link(stderr, error_limit, &err_failed, &progress, model),
            None => drain(stderr, error_limit, &err_failed),
        });
    let (out, err) = match (out, err) {
        (Ok(out), Ok(err)) => (out, err),
        (out, err) => {
            let _ = child.kill();
            // Close the last job handle even if explicit termination or
            // observing the process failed, before waiting for pipe EOF.
            drop(child);
            if let Ok(reader) = out {
                let _ = reader.join();
            }
            if let Ok(reader) = err {
                let _ = reader.join();
            }
            return Err(BAD.into());
        }
    };
    let start = Instant::now();
    let mut refusal = None;
    let mut cancellation_sent = None;
    if cooperative
        && (stop.load(Ordering::Acquire)
            || match mode {
                Mode::Link(packet, _) => child.authorize_cancellable_packet(packet).is_err(),
                _ => child.authorize_cancellable().is_err(),
            })
    {
        child.request_cooperative_cancel();
        cancellation_sent = Some(Instant::now());
    }
    let status = loop {
        if cooperative {
            if cancellation_sent.is_none()
                && (stop.load(Ordering::Acquire)
                    || start.elapsed() >= budget
                    || failed.load(Ordering::Acquire))
            {
                child.request_cooperative_cancel();
                cancellation_sent = Some(Instant::now());
            }
            if cancellation_sent.is_some_and(|sent| sent.elapsed() >= WAV_GRACE) {
                refusal = Some(mode.unconfirmed());
                if child.kill().is_err() {
                    break Err(mode.unconfirmed());
                }
            }
        } else if refusal.is_none() {
            refusal = if stop.load(Ordering::Acquire) {
                Some(CANCELLED)
            } else if start.elapsed() >= budget {
                Some(TIMEOUT)
            } else if failed.load(Ordering::Acquire) {
                Some(BAD)
            } else {
                None
            };
            if refusal.is_some() && child.kill().is_err() {
                break Err(BAD);
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                let _ = child.kill();
                break Err(BAD);
            }
        }
    };
    // Process closes the private job before a successful wait returns, so an
    // inherited descendant cannot hold either reader open after parent exit.
    // The error path must close it too before either reader is joined.
    drop(child);
    // Observe both owners even if the first reader panicked. Returning via
    // `?` before the second join would detach a still-live pipe reader.
    let stdout = out.join();
    let stderr = err.join();
    let stdout = stdout.map_err(|_| BAD)?;
    let stderr = stderr.map_err(|_| BAD)?;
    let status = status?;
    if let Some(reason) = refusal {
        return Err(reason.into());
    }
    // If atomic publication won the race, accept the actual successful
    // receipt even after Cancel was requested. Never label a saved WAV as
    // cancelled simply because the UI has set its flag.
    if !cooperative && stop.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    if failed.load(Ordering::Acquire) {
        return Err(BAD.into());
    }
    if !status.success() {
        if cooperative
            && String::from_utf8_lossy(&stderr).trim()
                == format!("Стенд переключения: {}", mode.cancelled())
        {
            return Err(mode.cancelled().into());
        }
        let reason: String = String::from_utf8_lossy(&stderr)
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(240)
            .collect();
        return Err(if reason.is_empty() {
            BAD.into()
        } else {
            reason
        });
    }
    String::from_utf8(stdout).map_err(|_| BAD.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_pipe_bound_is_enforced_and_short_bytes_remain_exact() {
        let failed = AtomicBool::new(false);
        assert_eq!(
            drain(std::io::Cursor::new(b"exact\n"), 6, &failed),
            b"exact\n"
        );
        assert!(!failed.load(Ordering::Acquire));
        assert_eq!(
            drain(std::io::Cursor::new(vec![b'x'; 100_000]), 31, &failed),
            vec![b'x'; 31]
        );
        assert!(failed.load(Ordering::Acquire));
    }

    #[test]
    fn link_pipe_separates_live_progress_from_the_exact_cancellation_error() {
        let flag = AtomicBool::new(false);
        let progress = Mutex::new(TransferProgress::default());
        let raw = format!(
            "link-progress=receive;bytes=0;total=42\r\nlink-progress=receive;bytes=42;total=42\r\nlink-progress=validate;bytes=42\r\nСтенд переключения: {LINK_CANCELLED}\r\n"
        );
        let actual = drain_link(raw.as_bytes(), 1024, &flag, &progress, false);
        assert_eq!(
            String::from_utf8_lossy(&actual).trim(),
            format!("Стенд переключения: {LINK_CANCELLED}")
        );
        assert_eq!(*progress.lock().unwrap(), TransferProgress::Validating(42));
        assert!(!flag.load(Ordering::Acquire));
    }

    #[test]
    fn cancelled_preparation_never_launches_a_companion() {
        let cancelled = AtomicBool::new(true);
        assert_eq!(
            run(
                Path::new("absent.exe"),
                &[],
                &cancelled,
                Duration::ZERO,
                8,
                8
            )
            .unwrap_err(),
            CANCELLED
        );
        let request = Cancel(Arc::new(AtomicBool::new(false)));
        let observed = Arc::clone(&request.0);
        drop(request);
        assert!(observed.load(Ordering::Acquire));
    }

    #[test]
    #[ignore = "child fixture selected only by the bounded supervisor test"]
    fn preparation_timeout_fixture() {
        thread::sleep(Duration::from_secs(30));
    }

    #[test]
    fn native_preparation_timeout_reaps_its_owned_process() {
        let exe = std::env::current_exe().unwrap();
        let args = [
            "--exact",
            "win::recognition::command::tests::preparation_timeout_fixture",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ]
        .map(OsString::from);
        let started = Instant::now();
        let result = run(
            &exe,
            &args,
            &AtomicBool::new(false),
            Duration::from_millis(200),
            8192,
            8192,
        );
        assert_eq!(result.unwrap_err(), TIMEOUT);
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
