//! Accepted summary writes must survive replacement of the visible training.
use super::*;
use crate::session::attempts::{Journal, catalog::{Catalog, Section}};
use std::{sync::{atomic::AtomicBool, mpsc}, time::Duration};

struct Exited(mpsc::SyncSender<()>);
impl Drop for Exited {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

fn replacement(fixed: bool) {
    let root = std::env::temp_dir().join(format!(
        "pianino-history-owner-{}-{}", std::process::id(), crate::session::attempts::clock()
    ));
    let mut training = super::tests::fixture();
    training.length += u64::from(pianino_preview::RATE) * 3 / 5;
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length, training.session.assigned().to_vec()
    );
    training.journal = Journal::open(root.clone(), || {});
    let duration = training.apply(&mut chart, &mut player).unwrap();
    training.active = true;
    training.sync(&mut player, &mut chart, Phase::Finished, duration).unwrap();
    training.close_history();
    assert_eq!(Catalog::read(&root, &AtomicBool::new(false)).unwrap().count(Section::Attempts), 1);

    // Pause only delivery of a real history notification. All queued work,
    // including CSV and the next scored completion, uses production I/O.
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
    let duration = training.prepare_full(
        keys::Mapping::Studio, if fixed { setup::Transition::SwitchMode } else { setup::Transition::Play }, &mut chart, &mut player
    ).unwrap();
    training.active = true;
    training.sync(&mut player, &mut chart, Phase::Finished, duration).unwrap();
    assert!(training.completed_review_available());
    assert!(training.history_busy());
    let completed_events = training.session.events().len();
    assert!(completed_events > 0);

    // source::Take::activate replaces App.practice with this exact Drop.
    drop(training);
    release.send(()).unwrap();
    exited.recv_timeout(Duration::from_secs(5)).unwrap();
    let saved = Catalog::read(&root, &AtomicBool::new(false)).unwrap();
    let count = saved.count(Section::Attempts);
    let records = saved.count(Section::Records);
    let exports = std::fs::read_dir(&root).unwrap().filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "csv")).count();
    std::fs::remove_dir_all(root).unwrap();
    eprintln!("PN_HISTORY_OWNER_REPLACED fixed={fixed} completed_events={completed_events} accepted_csv={exports} saved_attempts={count} fixed_records={records}");
    assert_eq!(exports, 1, "the preceding accepted request must run");
    assert_eq!(count, if fixed { 1 } else { 2 }, "the newly completed, accepted adaptive attempt must survive its UI owner");
    assert_eq!(records, usize::from(fixed), "the newly completed, accepted fixed result must survive its UI owner");
}

#[test]
fn adaptive_completion_survives_replacement() { replacement(false); }
#[test]
fn fixed_completion_survives_replacement() { replacement(true); }
