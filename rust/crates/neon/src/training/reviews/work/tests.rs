use super::super::Update;
use super::*;
use crate::session::attempt_review::Receipt;
use std::time::Duration;

fn failure(label: &'static str) -> Completion {
    Err(label)
}

fn success(id: u128) -> Completion {
    Ok(Update::Saved(Receipt {
        id,
        digest: [7; 32],
        bytes: 128,
    }))
}

fn assert_saved(result: Completion, id: u128) {
    assert!(matches!(result, Ok(Update::Saved(receipt)) if receipt.id == id));
}

#[test]
fn dropping_publisher_does_not_wait_or_abandon_accepted_work() {
    let mut owner = Writes::default();
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let first = owner
        .submit(
            move || {
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                success(31)
            },
            || {},
        )
        .unwrap();
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let second = owner.submit(|| success(32), || {}).unwrap();
    let (closed, observed) = mpsc::sync_channel(1);
    let retiring = thread::spawn(move || {
        drop(owner);
        closed.send(()).unwrap();
    });
    // The action remains blocked while owner retirement is observed. Always
    // release it before asserting, so the old synchronous Drop fails this
    // control without stranding an ordinary worker on the test's failure.
    let nonblocking = observed.recv_timeout(Duration::from_secs(2)).is_ok();
    let first_blocked = matches!(first.try_recv(), Err(TryRecvError::Empty));
    let second_queued = matches!(second.try_recv(), Err(TryRecvError::Empty));
    release.send(()).unwrap();
    retiring.join().unwrap();
    assert_saved(first.recv_timeout(Duration::from_secs(5)).unwrap(), 31);
    assert_saved(second.recv_timeout(Duration::from_secs(5)).unwrap(), 32);
    assert!(
        first_blocked && second_queued,
        "writes escaped the release barrier"
    );
    assert!(nonblocking, "publisher Drop waited for a blocked write");
}

#[cfg(windows)]
const TLS_EXIT_CHILD: &str = "training::reviews::work::tests::native_tls_writer_owner_exit_child";

#[cfg(windows)]
#[test]
#[ignore = "selected only by the bounded Windows TLS owner-exit regression"]
fn native_tls_writer_owner_exit_child() {
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let (returned, receipts) = mpsc::sync_channel(1);
    let owner = thread::spawn(move || {
        let first = WRITES.with(|owner| {
            owner
                .borrow_mut()
                .submit(
                    move || {
                        started.send(()).unwrap();
                        blocked.recv_timeout(Duration::from_secs(10)).unwrap();
                        success(41)
                    },
                    || {},
                )
                .unwrap()
        });
        let second = WRITES.with(|owner| owner.borrow_mut().submit(|| success(42), || {}).unwrap());
        returned.send((first, second)).unwrap();
        // Exit with the actual WRITES TLS owner alive. Do not explicitly
        // drain: the first accepted action is deliberately still blocked.
    });
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let (first, second) = receipts.recv_timeout(Duration::from_secs(5)).unwrap();
    owner.join().expect("actual TLS owner exit");
    assert!(matches!(first.try_recv(), Err(TryRecvError::Empty)));
    assert!(matches!(second.try_recv(), Err(TryRecvError::Empty)));
    release.send(()).unwrap();
    assert_saved(first.recv_timeout(Duration::from_secs(5)).unwrap(), 41);
    assert_saved(second.recv_timeout(Duration::from_secs(5)).unwrap(), 42);
    println!(
        "REVIEW_TLS_EXIT owner_joined=true blocked_write_retained=true queued_write_retained=true receipts=41,42"
    );
}

#[cfg(windows)]
#[test]
fn native_tls_writer_exit_is_bounded_and_keeps_accepted_receipts() {
    use std::{
        process::{Command, Stdio},
        time::Instant,
    };
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            TLS_EXIT_CHILD,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let timed_out = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if Instant::now() >= deadline {
            // A reintroduced TLS loader-lock join can hang only this owned
            // subprocess; terminate it before collecting the failure log.
            child.kill().expect("terminate owned TLS regression child");
            break true;
        }
        thread::sleep(Duration::from_millis(5));
    };
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !timed_out,
        "owned TLS-exit child exceeded 15s: {stdout}\n{stderr}"
    );
    assert!(
        output.status.success(),
        "TLS-exit child failed: {stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("running 1 test"),
        "TLS child filter did not select its test"
    );
    assert!(stdout.contains("REVIEW_TLS_EXIT owner_joined=true blocked_write_retained=true queued_write_retained=true receipts=41,42"));
}

#[test]
fn publisher_is_serial_bounded_and_keeps_accepted_writes_after_receivers_drop() {
    let mut owner = Writes::default();
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let (seen, observed) = mpsc::channel();
    let first_seen = seen.clone();
    let first = owner
        .submit(
            move || {
                first_seen.send(1).unwrap();
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                first_seen.send(2).unwrap();
                success(1)
            },
            || {},
        )
        .unwrap();
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let second = owner
        .submit(
            move || {
                seen.send(3).unwrap();
                success(2)
            },
            || {},
        )
        .unwrap();
    assert!(owner.busy());
    assert!(matches!(
        owner.submit(|| failure("must not run"), || {}),
        Err(FULL)
    ));
    // Retiring both panels does not revoke either accepted mutation.
    drop(first);
    drop(second);
    assert_eq!(observed.try_recv().unwrap(), 1);
    assert_eq!(observed.try_recv(), Err(TryRecvError::Empty));
    release.send(()).unwrap();
    owner.drain();
    assert_eq!(observed.try_iter().collect::<Vec<_>>(), [2, 3]);
    assert!(!owner.busy());
}

#[test]
fn close_intent_waits_for_all_accepted_writes_and_is_consumed_once() {
    let mut owner = Writes::default();
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let (notify, notified) = mpsc::sync_channel(1);
    let result = owner
        .submit(
            move || {
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                success(3)
            },
            move || notify.send(()).unwrap(),
        )
        .unwrap();
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!owner.close_guard());
    assert!(owner.close_requested);
    assert!(!owner.take_close_ready());
    assert!(matches!(
        owner.submit(|| failure("late write"), || {}),
        Err(CLOSING)
    ));
    release.send(()).unwrap();
    notified.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_saved(result.try_recv().unwrap(), 3);
    assert!(!owner.busy());
    assert!(owner.take_close_ready());
    assert!(!owner.take_close_ready());
    assert!(owner.close_guard());
    owner.drain();
}

#[test]
fn cancelled_close_never_becomes_a_late_exit() {
    let mut owner = Writes::default();
    let (release, blocked) = mpsc::sync_channel(1);
    let (notify, notified) = mpsc::sync_channel(1);
    let result = owner
        .submit(
            move || {
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                success(3)
            },
            move || notify.send(()).unwrap(),
        )
        .unwrap();
    assert!(!owner.close_guard());
    owner.close_requested = false;
    release.send(()).unwrap();
    notified.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!owner.take_close_ready());
    assert_saved(result.try_recv().unwrap(), 3);
    owner.drain();
}

#[test]
fn result_is_readable_while_owner_notification_is_still_blocked() {
    let mut owner = Writes::default();
    let (notifying, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let result = owner
        .submit(
            || success(4),
            move || {
                notifying.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
            },
        )
        .unwrap();
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut job = Job::Write(result);
    // Poll is nonblocking even though the worker cannot finish its callback.
    assert_saved(job.poll().unwrap(), 4);
    assert!(!owner.busy());
    release.send(()).unwrap();
    owner.drain();
}

#[test]
fn failed_action_or_wake_cannot_abandon_the_next_authorized_write() {
    let mut owner = Writes::default();
    let (notify, notified) = mpsc::sync_channel(1);
    let first = owner
        .submit(
            || panic!("controlled action failure"),
            || panic!("controlled wake failure"),
        )
        .unwrap();
    let second = owner
        .submit(|| success(5), move || notify.send(()).unwrap())
        .unwrap();
    notified.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first.try_recv().unwrap().err(), Some(FAILED));
    assert_saved(second.try_recv().unwrap(), 5);
    assert!(!owner.busy());
    owner.drain();
}

#[test]
fn failed_write_cancels_deferred_exit_even_when_following_write_succeeds() {
    let mut owner = Writes::default();
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let (notify, notified) = mpsc::sync_channel(1);
    let failed = owner
        .submit(
            move || {
                started.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                failure("original profile save failed")
            },
            || {},
        )
        .unwrap();
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let saved = owner
        .submit(|| success(6), move || notify.send(()).unwrap())
        .unwrap();
    assert!(!owner.close_guard());
    assert!(owner.close_requested);
    release.send(()).unwrap();
    notified.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        failed.try_recv().unwrap().err(),
        Some("original profile save failed")
    );
    assert_saved(saved.try_recv().unwrap(), 6);
    assert!(!owner.busy());
    assert!(owner.failure_pending());
    assert!(
        !owner.take_close_ready(),
        "failed write must not permit automatic exit"
    );
    assert!(!owner.close_requested);
    assert!(
        !owner.close_guard(),
        "unobserved failure must not disappear on close"
    );
    assert!(
        owner
            .take_failure()
            .unwrap()
            .contains("original profile save failed")
    );
    assert!(!owner.failure_pending());
    assert!(
        !owner.take_close_ready(),
        "reporting error must not restore deferred exit"
    );
    assert!(
        owner.close_guard(),
        "a later explicit close remains possible"
    );
    owner.drain();
}

#[test]
fn reporting_retired_write_failure_before_close_poll_still_cancels_auto_exit() {
    let mut owner = Writes::default();
    let (release, blocked) = mpsc::sync_channel(1);
    let (notify, notified) = mpsc::sync_channel(1);
    let result = owner
        .submit(
            move || {
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                failure("retired profile disk full")
            },
            move || notify.send(()).unwrap(),
        )
        .unwrap();
    assert!(!owner.close_guard());
    drop(result);
    release.send(()).unwrap();
    notified.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!owner.busy());
    let shown = owner
        .take_failure()
        .expect("lost receiver must not lose failure");
    assert!(shown.contains("retired profile disk full"));
    assert!(!owner.close_requested);
    assert!(!owner.take_close_ready());
    assert!(
        owner.take_failure().is_none(),
        "failure must be reported once"
    );
    assert!(owner.close_guard());
    owner.drain();
}

#[test]
fn multiple_failures_keep_first_reason_and_bounded_count_after_all_receivers_retire() {
    let mut owner = Writes::default();
    let (release, blocked) = mpsc::sync_channel(1);
    let (notify, notified) = mpsc::sync_channel(1);
    let first = owner
        .submit(
            move || {
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                failure("first exact failure")
            },
            || {},
        )
        .unwrap();
    let second = owner
        .submit(
            || failure("second failure"),
            move || notify.send(()).unwrap(),
        )
        .unwrap();
    drop(first);
    drop(second);
    release.send(()).unwrap();
    notified.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!owner.busy());
    let message = owner.take_failure().unwrap();
    assert!(message.contains("2. Первая ошибка: first exact failure"));
    assert!(!message.contains("second failure"));
    assert!(!owner.failure_pending());
    owner.drain();
}
