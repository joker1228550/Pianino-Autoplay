//! Completion is independent of a later UI Stop. Both pipe owners must finish.
use std::thread::JoinHandle;

pub(super) const CANCELLED: &str =
    "Операция остановлена. Повторно проверьте исходные данные и результат.";
pub(super) const BAD: &str = "Локальный модуль не подтвердил результат подготовки.";
pub(super) const TIMEOUT: &str = "Операция превысила допустимое время и остановлена. Повторно проверьте исходные данные и результат.";

pub(super) fn join_readers<T, U>(
    output: JoinHandle<T>,
    errors: JoinHandle<U>,
) -> Result<(T, U), String> {
    let output = output.join();
    let errors = errors.join();
    Ok((output.map_err(|_| BAD)?, errors.map_err(|_| BAD)?))
}

pub(super) fn hard_refusal(
    pipe_failed: bool,
    stopped: bool,
    timed_out: bool,
) -> Option<&'static str> {
    if pipe_failed {
        Some(BAD)
    } else if stopped {
        Some(CANCELLED)
    } else if timed_out {
        Some(TIMEOUT)
    } else {
        None
    }
}

pub(super) fn joined_refusal(refusal: Option<&str>, pipe_failed: bool) -> Result<(), String> {
    if pipe_failed {
        return Err(BAD.into());
    }
    if let Some(reason) = refusal {
        return Err(reason.into());
    }
    Ok(())
}

pub(super) fn complete(
    success: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    pipe_failed: bool,
    cooperative_cancel: Option<&str>,
    stopped: bool,
) -> Result<String, String> {
    if pipe_failed {
        return Err(BAD.into());
    }
    if !success {
        if let Some(cancelled) = cooperative_cancel
            && String::from_utf8_lossy(&stderr).trim() == format!("Стенд переключения: {cancelled}")
        {
            return Err(cancelled.into());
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
    let output = String::from_utf8(stdout).map_err(|_| BAD)?;
    if cooperative_cancel.is_none() && stopped {
        return Err(CANCELLED.into());
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread, time::Duration};

    #[test]
    fn observed_pipe_failure_precedes_a_concurrent_stop_or_timeout() {
        assert_eq!(hard_refusal(true, true, true), Some(BAD));
        assert_eq!(hard_refusal(false, true, true), Some(CANCELLED));
        assert_eq!(hard_refusal(false, false, true), Some(TIMEOUT));
        assert_eq!(hard_refusal(false, false, false), None);
    }

    #[test]
    fn a_pipe_failure_observed_during_join_survives_the_earlier_stop_decision() {
        assert_eq!(joined_refusal(Some(CANCELLED), true), Err(BAD.into()));
        assert_eq!(joined_refusal(Some(TIMEOUT), true), Err(BAD.into()));
        assert_eq!(
            joined_refusal(Some(CANCELLED), false),
            Err(CANCELLED.into())
        );
        assert_eq!(joined_refusal(Some(TIMEOUT), false), Err(TIMEOUT.into()));
        assert_eq!(joined_refusal(None, false), Ok(()));
    }

    #[test]
    fn late_stop_preserves_the_childs_returned_failure() {
        for stopped in [false, true] {
            assert_eq!(
                complete(
                    false,
                    Vec::new(),
                    b"source changed".to_vec(),
                    false,
                    None,
                    stopped
                ),
                Err("source changed".into())
            );
        }
    }

    #[test]
    fn late_stop_preserves_failed_pipes_and_invalid_utf8() {
        assert_eq!(
            complete(true, b"ready".to_vec(), Vec::new(), true, None, true),
            Err(BAD.into())
        );
        assert_eq!(
            complete(true, vec![0xff], Vec::new(), false, None, true),
            Err(BAD.into())
        );
    }

    #[test]
    fn hard_stop_discards_success_but_cooperative_publication_stays_confirmed() {
        assert_eq!(
            complete(true, b"receipt".to_vec(), Vec::new(), false, None, true),
            Err(CANCELLED.into())
        );
        for stopped in [false, true] {
            assert_eq!(
                complete(
                    true,
                    b"receipt".to_vec(),
                    Vec::new(),
                    false,
                    Some("cancelled"),
                    stopped
                ),
                Ok("receipt".into())
            );
        }
    }

    #[test]
    fn cooperative_cancellation_requires_its_actual_terminal_response() {
        assert_eq!(
            complete(
                false,
                Vec::new(),
                "Стенд переключения: отменено\r\n".as_bytes().to_vec(),
                false,
                Some("отменено"),
                true
            ),
            Err("отменено".into())
        );
        assert_eq!(
            complete(
                false,
                Vec::new(),
                b"decoder failure".to_vec(),
                false,
                Some("отменено"),
                true
            ),
            Err("decoder failure".into())
        );
        assert_eq!(
            complete(false, Vec::new(), Vec::new(), false, None, false),
            Err(BAD.into())
        );
    }

    #[test]
    fn failed_stdout_still_joins_the_owned_stderr_reader() {
        let output = thread::spawn(|| -> Vec<u8> { panic!("injected stdout failure") });
        while !output.is_finished() {
            thread::yield_now();
        }
        let (release, blocked) = mpsc::channel();
        let (entered, ready) = mpsc::channel();
        let errors = thread::spawn(move || {
            entered.send(()).unwrap();
            blocked.recv().unwrap();
            b"diagnostics drained".to_vec()
        });
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        let (finished, done) = mpsc::channel();
        let owner = thread::spawn(move || finished.send(join_readers(output, errors)).unwrap());
        let early = done.recv_timeout(Duration::from_millis(100));
        let returned_early = early.is_ok();
        release.send(()).unwrap();
        let result = match early {
            Ok(result) => result,
            Err(_) => done.recv_timeout(Duration::from_secs(2)).unwrap(),
        };
        owner.join().unwrap();
        assert!(
            !returned_early,
            "completion detached the still-owned stderr reader"
        );
        assert_eq!(result, Err(BAD.into()));
    }
}
