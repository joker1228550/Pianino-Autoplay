use pianino_output::OperationError;
use std::{sync::atomic::{AtomicBool,Ordering},panic::{catch_unwind,AssertUnwindSafe}};
fn guarded(operation: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока аудио P09.".into()))
}

fn guarded_cancellable(
    operation: impl FnOnce() -> Result<(), OperationError>,
) -> Result<(), OperationError> {
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока аудио P09.".into()))
}

fn finish_playback(
    result: Result<(), OperationError>,
    cleanup: Result<(), String>,
    source: Result<(), String>,
) -> Result<(), String> {
    // Only a cancellation returned by the interrupted operation is normal.
    // A later Stop cannot reclassify a decoder, endpoint or worker fault.
    match result {
        Err(OperationError::Fault(error)) => Err(error),
        Ok(()) | Err(OperationError::Cancelled) => cleanup.and(source),
    }
}

fn confirm_cleanup(
    confirmed: &AtomicBool,
    mut reset: impl FnMut() -> Result<(), String>,
    mut retry: impl FnMut(),
) -> Result<(), String> {
    let mut first = None;
    for i in 0..4 {
        if i != 0 {
            retry();
        }
        match guarded(&mut reset) {
            Ok(()) => {
                confirmed.store(true, Ordering::Release);
                return first.map_or(Ok(()), Err);
            }
            Err(error) => {
                first.get_or_insert(error);
            }
        }
    }
    Err(first.expect("at least one reset attempt"))
}

#[test]
fn cleanup_retries_transient_error_and_unwind_without_inventing_success() {
        let flag = AtomicBool::new(false);
        let mut attempts = 0;
        let mut waits = 0;
        let result = confirm_cleanup(
            &flag,
            || {
                attempts += 1;
                match attempts {
                    1 => Err("fixture error".into()),
                    2 => panic!("fixture unwind"),
                    _ => Ok(()),
                }
            },
            || {
                waits += 1;
                assert!(!flag.load(Ordering::Acquire));
            },
        );
        assert_eq!(result, Err("fixture error".into()));
        assert_eq!((attempts, waits), (3, 2));
        assert!(flag.load(Ordering::Acquire));

        flag.store(false, Ordering::Release);
        assert!(confirm_cleanup(&flag, || Err("persistent failure".into()), || {}).is_err());
        assert!(!flag.load(Ordering::Acquire));
    }

#[test]
fn cleanup_reports_first_failure_when_every_retry_fails() {
        let flag = AtomicBool::new(false);
        let mut attempts = 0;
        let result = confirm_cleanup(
            &flag,
            || {
                attempts += 1;
                Err(format!("reset {attempts}"))
            },
            || {},
        );
        assert_eq!(attempts, 4);
        assert_eq!(result, Err("reset 1".into()));
        assert!(!flag.load(Ordering::Acquire));
    }

#[test]
fn preview_finalization_keeps_operational_failure_separate_from_cleanup() {
        assert_eq!(
            finish_playback(
                Err(OperationError::Fault("first read fault".into())),
                Err("reset fault".into()),
                Err("late source fault".into())
            ),
            Err("first read fault".into())
        );
        assert_eq!(
            finish_playback(Err(OperationError::Cancelled), Ok(()), Ok(())),
            Ok(())
        );
        assert_eq!(
            finish_playback(
                Err(OperationError::Cancelled),
                Err("reset fault".into()),
                Err("late source fault".into())
            ),
            Err("reset fault".into())
        );
        assert_eq!(
            finish_playback(
                Err(OperationError::Cancelled),
                Ok(()),
                Err("late source fault".into())
            ),
            Err("late source fault".into())
        );
        assert_eq!(
            finish_playback(Ok(()), Ok(()), Err("late source fault".into())),
            Err("late source fault".into())
        );
        let stopped = AtomicBool::new(false);
        let fault = guarded_cancellable(|| {
            stopped.store(true, Ordering::Release);
            Err(OperationError::Fault("endpoint failed before Stop".into()))
        });
        assert!(stopped.load(Ordering::Acquire));
        assert_eq!(
            finish_playback(fault, Ok(()), Ok(())),
            Err("endpoint failed before Stop".into())
        );
    }