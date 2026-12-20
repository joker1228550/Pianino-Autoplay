//! Bounded local preparation in the existing private Windows process job.
//! The window retains only cancellation and completion; pipes, decoding and
//! process waits belong to background threads. Publication must be atomic.
use super::{Result, Work};
use crate::win::data::process::Process;
use std::{
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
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
    if stop.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    let mut child =
        Process::spawn(exe, args).map_err(|_| "Не удалось запустить локальную подготовку.")?;
    let stdout = child.stdout.take().ok_or(BAD)?;
    let stderr = child.stderr.take().ok_or(BAD)?;
    let failed = Arc::new(AtomicBool::new(false));
    let out_failed = Arc::clone(&failed);
    let err_failed = Arc::clone(&failed);
    let out = thread::Builder::new()
        .name("preparation-stdout".into())
        .spawn(move || drain(stdout, output_limit, &out_failed));
    let err = thread::Builder::new()
        .name("preparation-stderr".into())
        .spawn(move || drain(stderr, error_limit, &err_failed));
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
    let status = loop {
        if refusal.is_none() {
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
    let stdout = out.join().map_err(|_| BAD)?;
    let stderr = err.join().map_err(|_| BAD)?;
    let status = status?;
    if let Some(reason) = refusal {
        return Err(reason.into());
    }
    if stop.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    if failed.load(Ordering::Acquire) {
        return Err(BAD.into());
    }
    if !status.success() {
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
