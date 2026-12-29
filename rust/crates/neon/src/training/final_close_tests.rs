//! Real active-scoring and summary publication probes for ordinary close.
use super::*;
use crate::{
    runtime::{TrainingRunFixture, training_run_fixture},
    session::attempts::{
        self, Journal,
        catalog::{Catalog, Section},
    },
};
use std::{
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, mpsc},
    time::Duration,
};

pub(crate) struct Root(pub PathBuf);
impl Root {
    pub(crate) fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
            "pianino-close-{name}-{}-{}",
            std::process::id(),
            attempts::clock()
        )))
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        persistence::drain_writes_on_shutdown();
        persistence::take_write_failure();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn active(
    root: Option<&Path>,
    fixed: bool,
) -> (Training, Chart, Player, TrainingRunFixture) {
    let mut training = super::tests::fixture();
    training.length += u64::from(pianino_preview::RATE) * 3 / 5;
    if fixed {
        training.fixed(keys::Mapping::Studio, 100).unwrap();
    }
    let mut chart = Chart::new(&training.song);
    let mut player = crate::runtime::training_player_fixture(
        training.length,
        training.session.assigned().to_vec(),
    );
    training.journal = root.and_then(|root| Journal::open(root.to_owned(), || {}));
    training.apply(&mut chart, &mut player).unwrap();
    let run = training_run_fixture(&mut player);
    let index = training
        .session
        .assigned()
        .iter()
        .position(|&human| human)
        .unwrap();
    let frame = training.original[index].0;
    let pitch = training.song.notes[index].pitch;
    run.publish(Phase::Playing, frame);
    training.active = true;
    training
        .sync(&mut player, &mut chart, Phase::Playing, frame)
        .unwrap();
    training.press(&mut player, pitch, frame).unwrap();
    assert!(training.active && !training.session.events().is_empty());
    assert!(!training.history_busy() && !persistence::writes_busy());
    assert!(player.accepts_input());
    (training, chart, player, run)
}

/// Park only the notification after a real history read has completed. At
/// this point the publisher has zero pending writes. The next active summary
/// must be admitted by the actual close path, before any close guard runs.
pub(crate) struct Hold(Option<mpsc::SyncSender<()>>);
impl Hold {
    pub(crate) fn new(training: &mut Training, root: &Path) -> Self {
        let (entered, waiting) = mpsc::sync_channel(1);
        let (release, gate) = mpsc::sync_channel(1);
        training.journal = Journal::open(root.to_owned(), move || {
            entered.send(()).unwrap();
            gate.recv_timeout(Duration::from_secs(15)).unwrap();
        });
        training.clear_history();
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        training.poll_history();
        training.cancel_clear();
        assert!(!training.history_busy());
        assert!(!persistence::writes_busy() && !persistence::write_failure_pending());
        Self(Some(release))
    }

    pub(crate) fn release(mut self) {
        self.unblock();
        persistence::drain_writes_on_shutdown();
    }

    pub(crate) fn unblock(&mut self) {
        self.0.take().unwrap().send(()).unwrap();
    }
}
impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(release) = self.0.take() {
            let _ = release.send(());
        }
        persistence::drain_writes_on_shutdown();
    }
}

pub(crate) fn saved(root: &Path, attempts: usize, fixed: usize) {
    let saved = Catalog::read(root, &AtomicBool::new(false)).unwrap();
    assert_eq!(saved.count(Section::Attempts), attempts);
    assert_eq!(saved.count(Section::Records), fixed);
    assert_eq!(
        saved.count(Section::Reviews),
        0,
        "close never implicitly saves detailed events"
    );
}

#[test]
fn active_close_admits_summary_before_guard_and_never_duplicates_it() {
    let root = Root::new("active");
    let (mut training, mut chart, mut player, _run) = active(Some(&root.0), false);
    let hold = Hold::new(&mut training, &root.0);
    let events = training.session.events().to_vec();
    let before = Instant::now();
    training.prepare_close(&mut player, &mut chart).unwrap();
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "close joined a blocked writer"
    );
    assert!(!training.active && !player.accepts_input());
    assert!(persistence::writes_busy());
    assert!(!persistence::close_guard());
    assert!(persistence::close_pending());
    let detail = training.review_candidate.as_ref().unwrap();
    assert_eq!(detail.snapshot.outcome, ReviewOutcome::Interrupted);
    assert_eq!(detail.snapshot.events, events);
    training.prepare_close(&mut player, &mut chart).unwrap();
    training.close_history();
    hold.release();
    saved(&root.0, 1, 0);
}

#[test]
fn active_close_failure_is_visible_before_window_can_exit() {
    let root = Root::new("late-error");
    std::fs::create_dir_all(&root.0).unwrap();
    let invalid = root.0.join("not-a-directory");
    std::fs::write(&invalid, b"unchanged").unwrap();
    let (mut training, mut chart, mut player, _run) = active(Some(&invalid), false);
    let hold = Hold::new(&mut training, &invalid);
    training.prepare_close(&mut player, &mut chart).unwrap();
    assert!(!persistence::close_guard());
    hold.release();
    assert!(persistence::write_failure_pending());
    assert!(!persistence::take_close_ready());
    let error = persistence::take_write_failure().unwrap();
    assert!(error.contains("История не сохранена"));
    assert!(!persistence::close_pending());
    assert!(training.review_candidate.is_some());
    assert!(
        persistence::close_guard(),
        "a later explicit close remains possible"
    );
    assert_eq!(std::fs::read(invalid).unwrap(), b"unchanged");
}

fn natural_finish(fixed: bool) {
    let root = Root::new(if fixed { "fixed-eof" } else { "adaptive-eof" });
    let (mut training, mut chart, mut player, run) = active(Some(&root.0), fixed);
    run.publish(Phase::Finished, training.length);
    assert!(training.active, "the final UI refresh has not run");
    training.prepare_close(&mut player, &mut chart).unwrap();
    assert!(!training.active);
    assert_eq!(
        training.review_candidate.as_ref().unwrap().snapshot.outcome,
        ReviewOutcome::Completed
    );
    assert!(
        training.session.score().results.miss > 0,
        "unplayed tail must be settled from the terminal cursor"
    );
    training.prepare_close(&mut player, &mut chart).unwrap();
    training.close_history();
    persistence::drain_writes_on_shutdown();
    saved(&root.0, usize::from(!fixed), usize::from(fixed));
}

#[test]
fn close_preserves_natural_adaptive_completion_before_the_last_refresh() {
    natural_finish(false);
}

#[test]
fn close_preserves_natural_fixed_completion_before_the_last_refresh() {
    natural_finish(true);
}

#[test]
fn paused_close_keeps_only_played_events_and_stops_input() {
    let root = Root::new("paused");
    let (mut training, mut chart, mut player, run) = active(Some(&root.0), false);
    let (_, frame) = player.read();
    let events = training.session.events().to_vec();
    run.publish(Phase::Paused, frame);
    training.prepare_close(&mut player, &mut chart).unwrap();
    let detail = training.review_candidate.as_ref().unwrap();
    assert_eq!(detail.snapshot.outcome, ReviewOutcome::Interrupted);
    assert_eq!(detail.snapshot.events, events);
    assert!(!player.accepts_input());
    persistence::drain_writes_on_shutdown();
    saved(&root.0, 1, 0);
}

#[test]
fn close_reports_summary_admission_failure_while_retaining_completed_review() {
    for fixed in [false, true] {
        let (mut training, mut chart, mut player, run) = active(None, fixed);
        run.publish(Phase::Finished, training.length);
        assert_eq!(
            training.prepare_close(&mut player, &mut chart),
            Err("Нет папки истории")
        );
        assert!(!training.active && !player.accepts_input());
        assert_eq!(
            training.review_candidate.as_ref().unwrap().snapshot.outcome,
            ReviewOutcome::Completed
        );
        assert_eq!(training.history_status, Some("Нет папки истории"));
        assert!(!persistence::close_pending());
        assert_eq!(training.prepare_close(&mut player, &mut chart), Ok(()));
    }
}
