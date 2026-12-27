use super::super::tests::{bank, project};
use super::*;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

fn prepared() -> Prepared {
    let project = project(&[0, 0x90, 60, 64, 48, 0x80, 60, 0]);
    Prepared::project(
        &project,
        false,
        &bank(),
        pianino_preview::Tone::Classic,
        false,
        |_| Ok(None),
    )
    .unwrap()
}
fn held(owner: &mut Owner, outcome: Result<Prepared, String>) -> mpsc::Sender<()> {
    let (entered, ready) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    owner
        .request(
            1,
            Box::new(move || {
                entered.send(()).unwrap();
                waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                outcome
            }),
        )
        .unwrap();
    owner.poll();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    release
}
fn finish(owner: &mut Owner) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while owner.work.is_some() || owner.pending.is_some() || owner.retired.is_some() {
        owner.poll();
        assert!(Instant::now() < deadline, "source owner did not finish");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn cancellation_keeps_actual_preparation_owned_and_rejects_late_success() {
    let mut owner = Owner::default();
    let release = held(&mut owner, Ok(prepared()));
    owner.cancel();
    owner.poll();
    assert!(owner.work.is_some() && owner.busy());
    assert!(owner.take_ready().is_none());
    assert_eq!(owner.which(), None);
    release.send(()).unwrap();
    finish(&mut owner);
    assert!(!owner.busy());
    assert!(owner.take_ready().is_none() && owner.failures.is_empty());
}

#[test]
fn cancelled_and_stale_preparation_failures_keep_their_original_owner() {
    for stale in [false, true] {
        let mut owner = Owner::default();
        let release = held(&mut owner, Err("late preparation failure".into()));
        let old = owner.generation();
        owner.cancel();
        if stale {
            owner.request(2, Box::new(|| Ok(prepared()))).unwrap();
        }
        release.send(()).unwrap();
        finish(&mut owner);
        assert_eq!(owner.failures.len(), 1);
        assert_eq!(owner.failures[0].generation, old);
        assert_eq!(owner.failures[0].message, "late preparation failure");
        assert!(matches!(owner.failures[0].kind, FailureKind::Preparation));
        assert_eq!(
            owner.take_ready().map(|(_, which, _)| which),
            stale.then_some(2)
        );
        owner.poll();
        assert_eq!(owner.failures.len(), 1);
    }
}

#[test]
fn rapid_replacements_keep_only_latest_request_and_never_overlap_preparation() {
    let mut owner = Owner::default();
    let release = held(&mut owner, Ok(prepared()));
    owner
        .request(
            2,
            Box::new(|| panic!("obsolete queued preparation started")),
        )
        .unwrap();
    let old_exited = Arc::new(AtomicBool::new(false));
    let checked = old_exited.clone();
    owner
        .request(
            3,
            Box::new(move || {
                assert!(checked.load(Ordering::Acquire));
                Ok(prepared())
            }),
        )
        .unwrap();
    owner.poll();
    assert!(owner.work.is_some());
    assert_eq!(owner.which(), Some(3));
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !owner.work.as_ref().unwrap().handle.is_finished() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    old_exited.store(true, Ordering::Release);
    finish(&mut owner);
    assert_eq!(owner.take_ready().unwrap().1, 3);
    assert!(owner.failures.is_empty());
}

#[test]
fn terminal_preparation_drain_joins_and_retains_panic_once() {
    let mut owner = Owner::default();
    let (entered, ready) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    owner
        .request(
            1,
            Box::new(move || {
                entered.send(()).unwrap();
                waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                panic!("late source preparation panic");
            }),
        )
        .unwrap();
    owner.poll();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    owner.cancel();
    release.send(()).unwrap();
    owner.drain();
    assert!(owner.work.is_none() && !owner.busy());
    assert_eq!(owner.failures.len(), 1);
    assert!(matches!(
        owner.failures[0].kind,
        FailureKind::PreparationPanic
    ));
    owner.drain();
    assert_eq!(owner.failures.len(), 1);
}

#[test]
fn background_preparation_preserves_original_bytes_and_full_arrangement() {
    let mut owner = Owner::default();
    let project = project(&[
        0, 0x99, 46, 90, 0, 0x90, 60, 80, 48, 0x89, 46, 0, 0, 0x80, 60, 0,
    ]);
    let original = project.bytes().to_vec();
    let captured = project.clone();
    owner
        .request(
            1,
            Box::new(move || {
                Prepared::project(
                    &captured,
                    true,
                    &bank(),
                    pianino_preview::Tone::Classic,
                    false,
                    |_| Ok(None),
                )
            }),
        )
        .unwrap();
    finish(&mut owner);
    let (_, _, ready) = owner.take_ready().unwrap();
    assert_eq!(ready.song, *project.original());
    assert_eq!(project.bytes(), original);
    assert!(owner.failures.is_empty());
}

#[test]
fn unstarted_and_active_private_output_owners_join_without_hardware() {
    for start in [false, true] {
        let mut owner = Owner::default();
        let prepared = prepared();
        assert!(prepared.range.is_none());
        let mut player = Player::new(
            prepared.song,
            Arc::new(bank()),
            true,
            prepared.duration,
            None,
        )
        .unwrap();
        if start {
            player.action(0);
        }
        owner.retire(0, player);
        finish(&mut owner);
        assert!(!owner.busy());
        assert!(owner.failures.is_empty());
        owner.drain();
    }
}

#[cfg(windows)]
#[test]
fn private_output_exit_precedes_next_preparation_and_late_fault_is_retained() {
    let mut owner = Owner::default();
    owner.generation = 1;
    let (player, release, completed) = crate::runtime::shutdown_tests::held_player(
        crate::runtime::Phase::Paused,
        Err(ShutdownError::Output("late source reset failure".into())),
    );
    owner.retire(1, player);
    let checked = completed.clone();
    owner
        .request(
            2,
            Box::new(move || {
                assert!(checked.load(Ordering::Acquire));
                Ok(prepared())
            }),
        )
        .unwrap();
    owner.poll();
    assert!(owner.retired.is_some());
    assert!(owner.work.is_none());
    release.send(()).unwrap();
    finish(&mut owner);
    assert!(completed.load(Ordering::Acquire));
    assert_eq!(owner.take_ready().unwrap().1, 2);
    assert_eq!(owner.failures.len(), 1);
    assert!(matches!(owner.failures[0].kind, FailureKind::Output));
}
