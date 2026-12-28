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
