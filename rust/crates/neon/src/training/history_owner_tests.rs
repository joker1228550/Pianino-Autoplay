//! Accepted summary writes must survive replacement of the visible training.
use super::*;
use crate::session::attempts::{
    self, Journal,
    catalog::{Catalog, Section},
};
use std::{
    path::PathBuf,
    sync::{atomic::AtomicBool, mpsc},
    time::Duration,
};

struct Exited(mpsc::SyncSender<()>);
impl Drop for Exited {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

/// Shared by portable Training tests and the real Windows source activation.
/// Only notification scheduling is controlled; scoring and disk I/O are real.
pub(crate) struct PendingCompletion {
    pub root: PathBuf,
    release: Option<mpsc::SyncSender<()>>,
    exited: mpsc::Receiver<()>,
    fixed: bool,
    completed_events: usize,
}

impl PendingCompletion {
    pub fn assert_saved(mut self) {
        self.release.take().unwrap().send(()).unwrap();
        attempts::work::drain_writes_on_shutdown();
        self.exited.recv_timeout(Duration::from_secs(5)).unwrap();
        let saved = Catalog::read(&self.root, &AtomicBool::new(false)).unwrap();
        let attempts = saved.count(Section::Attempts);
        let records = saved.count(Section::Records);
        let exports = std::fs::read_dir(&self.root)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "csv"))
            .count();
        eprintln!(
            "PN_HISTORY_OWNER_REPLACED fixed={} completed_events={} accepted_csv={exports} saved_attempts={attempts} fixed_records={records}",
            self.fixed, self.completed_events
        );
        assert_eq!(exports, 1, "the preceding accepted request must run");
        assert_eq!(
            attempts,
            if self.fixed { 1 } else { 2 },
            "accepted adaptive summaries must survive their UI owner without duplication"
        );
        assert_eq!(
            records,
            usize::from(self.fixed),
            "the completed fixed result must survive its UI owner"
        );
        assert_eq!(
            saved.count(Section::Reviews),
            0,
            "summary durability never implicitly saves detailed events"
        );
        assert!(!attempts::work::writes_busy() && !attempts::work::write_failure_pending());
    }
}

impl Drop for PendingCompletion {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
        attempts::work::drain_writes_on_shutdown();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn pending_completion(fixed: bool) -> (Training, Chart, Player, PendingCompletion) {
    let root = std::env::temp_dir().join(format!(
        "pianino-history-owner-{}-{}",
        std::process::id(),
        attempts::clock()
    ));
    let mut training = super::tests::fixture();
    training.length += u64::from(pianino_preview::RATE) * 3 / 5;
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    training.journal = Journal::open(root.clone(), || {});
    let duration = training.apply(&mut chart, &mut player).unwrap();
    training.active = true;
    training
        .sync(&mut player, &mut chart, Phase::Finished, duration)
        .unwrap();
    assert!(!training.active);
    // Seed durability is explicit test setup. Ordinary close_history is now
    // nonblocking and must not be used as an implicit filesystem barrier.
    training.journal.take().unwrap().close();
    assert_eq!(
        Catalog::read(&root, &AtomicBool::new(false))
            .unwrap()
            .count(Section::Attempts),
        1
    );

    let (entered, waiting) = mpsc::sync_channel(1);
    let (release, gate) = mpsc::sync_channel(1);
    let (finished, exited) = mpsc::sync_channel(1);
    let finished = Exited(finished);
    training.journal = Journal::open(root.clone(), move || {
        let _keep_until_worker_exit = &finished;
        entered.send(()).unwrap();
        gate.recv_timeout(Duration::from_secs(10)).unwrap();
    });
    training.clear_history();
    waiting.recv_timeout(Duration::from_secs(5)).unwrap();
    training.cancel_clear();
    training.export_history();
    assert_eq!(training.history_status, Some("Сохраняем CSV…"));
    let duration = training
        .prepare_full(
            keys::Mapping::Studio,
            if fixed {
                setup::Transition::SwitchMode
            } else {
                setup::Transition::Play
            },
            &mut chart,
            &mut player,
        )
        .unwrap();
    assert_eq!(training.session.fixed_song(), fixed);
    training.active = true;
    training
        .sync(&mut player, &mut chart, Phase::Finished, duration)
        .unwrap();
    assert!(!training.active);
    assert!(training.completed_review_available());
    assert!(training.history_busy());
    if fixed {
        assert_eq!(training.history_status, Some("Сохраняем результат…"));
    }
    let completed_events = training.session.events().len();
    assert!(completed_events > 0);
    let pending = PendingCompletion {
        root,
        release: Some(release),
        exited,
        fixed,
        completed_events,
    };
    (training, chart, player, pending)
}

#[cfg(windows)]
pub(crate) fn source_project() -> pianino_midi::Project {
    super::tests::fixture_project()
}

#[test]
fn replacing_training_keeps_accepted_completion_behind_an_earlier_history_request() {
    let (training, _chart, _player, pending) = pending_completion(false);
    drop(training);
    pending.assert_saved();
}

#[test]
fn replacing_training_keeps_accepted_fixed_completion_behind_an_earlier_history_request() {
    let (training, _chart, _player, pending) = pending_completion(true);
    drop(training);
    pending.assert_saved();
}

#[test]
fn closing_completed_training_is_nonblocking_and_never_records_it_twice() {
    let (mut training, _chart, _player, pending) = pending_completion(false);
    let before = Instant::now();
    training.close_history();
    training.close_history();
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "leaving training waited for disk I/O"
    );
    assert!(!training.active && !training.history_busy());
    assert!(
        attempts::work::writes_busy(),
        "accepted writes are still blocked behind the retired notification"
    );
    drop(training);
    pending.assert_saved();
}
