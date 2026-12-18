use super::*;
use crate::catalog_queue::{
    FILE_NAME, VP_FILE_NAME,
    combined_tests::{Temp, flag, job, seed},
    storage,
};
use std::{fs, sync::atomic::Ordering};

#[test]
fn cancellation_after_first_commit_reports_partial_and_keeps_committed_snapshot() {
    let temp = Temp::new();
    let dir = temp.dir("partial-cancel");
    seed(
        &dir,
        Kind::OnlineSequencer,
        vec![job(Kind::OnlineSequencer, 1, State::Waiting, 1)],
    );
    let vp = seed(
        &dir,
        Kind::VirtualPiano,
        vec![job(Kind::VirtualPiano, 1, State::Waiting, 2)],
    );
    let mut queues = Queues::open(&dir).unwrap();
    let old = queues.snapshot();
    let cancel = flag();
    let changes = queues
        .selected_changes(&["0-1", "1-1"], 3, &cancel, false)
        .unwrap();
    let result = queues.apply(changes, &cancel, |kind| {
        assert_eq!(kind, Kind::OnlineSequencer);
        cancel.store(true, Ordering::Release);
    });
    assert_eq!(
        result,
        Err(QueuesError::Partial {
            committed: 1,
            cause: Error::Cancelled
        })
    );
    assert_eq!(old[0].state, State::Waiting);
    assert_eq!(queues.snapshot()[0].state, State::Canceled);
    assert_eq!(queues.snapshot()[1].state, State::Waiting);
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), vp);
    assert!(!queues.queues[1].store.stage_path().exists());
    let mut reopened = Queues::open(&dir).unwrap();
    assert_eq!(reopened.cancel(&["0-1", "1-1"], 4, &flag()), Ok(1));
    assert!(
        reopened
            .snapshot()
            .iter()
            .all(|job| job.state == State::Canceled)
    );
}

#[test]
fn external_second_write_after_first_commit_is_reported_without_overwriting_it() {
    let temp = Temp::new();
    let dir = temp.dir("partial-changed");
    seed(
        &dir,
        Kind::OnlineSequencer,
        vec![job(Kind::OnlineSequencer, 1, State::Canceled, 1)],
    );
    let mut external = seed(
        &dir,
        Kind::VirtualPiano,
        vec![job(Kind::VirtualPiano, 1, State::Canceled, 2)],
    );
    external.push(b' ');
    let mut queues = Queues::open(&dir).unwrap();
    let changes = queues
        .queues
        .iter()
        .map(|queue| {
            let (document, count) = queue.planned_clear();
            Change {
                kind: queue.kind,
                document,
                count,
            }
        })
        .collect();
    let result = queues.apply(changes, &flag(), |kind| {
        assert_eq!(kind, Kind::OnlineSequencer);
        fs::write(dir.join(VP_FILE_NAME), &external).unwrap();
    });
    assert_eq!(
        result,
        Err(QueuesError::Partial {
            committed: 1,
            cause: Error::Changed
        })
    );
    assert_eq!(queues.snapshot().len(), 1);
    assert_eq!(queues.snapshot()[0].id, "1-1");
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), external);
    assert!(queues.queues[0].snapshot().is_empty());
    assert!(queues.verify_current().is_err());
    let mut reopened = Queues::open(&dir).unwrap();
    assert_eq!(reopened.clear_finished(&flag()), Ok(1));
    assert!(reopened.snapshot().is_empty());
}

#[test]
fn peer_fingerprint_is_rechecked_after_staging_before_replacement() {
    let temp = Temp::new();
    let dir = temp.dir("final-peer-cas");
    let mut os = seed(
        &dir,
        Kind::OnlineSequencer,
        vec![job(Kind::OnlineSequencer, 1, State::Canceled, 1)],
    );
    let vp = seed(
        &dir,
        Kind::VirtualPiano,
        vec![job(Kind::VirtualPiano, 1, State::Waiting, 2)],
    );
    let queues = Queues::open(&dir).unwrap();
    let virtual_piano = &queues.queues[1];
    os.push(b' ');
    let result = virtual_piano
        .store
        .commit_with_hook(&vp, virtual_piano.expected, &flag(), || {
            fs::write(dir.join(FILE_NAME), &os).unwrap();
            Ok(())
        });
    assert_eq!(result, Err(Error::Changed));
    assert_eq!(fs::read(virtual_piano.path()).unwrap(), vp);
    assert_eq!(
        storage::Fingerprint::of(&vp),
        virtual_piano.expected.unwrap()
    );
    assert!(!virtual_piano.store.stage_path().exists());
}
