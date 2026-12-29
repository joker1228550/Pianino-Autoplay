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
    sync::atomic::AtomicBool,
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

#[test]
fn baseline_active_close_admits_the_first_failing_summary_only_during_cleanup() {
    let root = Root::new("late-error");
    std::fs::create_dir_all(&root.0).unwrap();
    let invalid = root.0.join("not-a-directory");
    std::fs::write(&invalid, b"unchanged").unwrap();
    let (mut training, _chart, _player, _run) = active(Some(&invalid), false);
    let close_allowed = persistence::close_guard();
    assert!(close_allowed && !persistence::writes_busy() && !persistence::write_failure_pending());
    // Ordinary WM_CLOSE currently reaches DefWindowProc at this point.
    // AppOwner calls these actual Training/publication methods only later.
    training.close_history();
    drop(training);
    persistence::drain_writes_on_shutdown();
    let late_error = persistence::take_write_failure().unwrap();
    assert!(late_error.contains("История не сохранена"));
    assert_eq!(std::fs::read(invalid).unwrap(), b"unchanged");
    eprintln!(
        "PN_ACTIVE_CLOSE_BEFORE close_allowed={close_allowed} pending_before=0 late_failure=1 physical_audio=0 native_hwnd=0"
    );
    assert!(
        !close_allowed,
        "active close must first admit/capture its own summary while the UI can still report a failure"
    );
}

#[test]
fn baseline_terminal_player_is_recorded_as_interrupted_when_close_skips_sync() {
    let root = Root::new("late-eof");
    let (mut training, _chart, player, run) = active(Some(&root.0), false);
    run.publish(Phase::Finished, training.length);
    assert_eq!(player.read(), (Phase::Finished, training.length));
    assert!(training.active, "the final UI refresh has not run yet");
    assert!(persistence::close_guard());
    training.close_history();
    let outcome = training.review_candidate.as_ref().unwrap().snapshot.outcome;
    persistence::drain_writes_on_shutdown();
    let saved = Catalog::read(&root.0, &AtomicBool::new(false)).unwrap();
    assert_eq!(saved.count(Section::Attempts), 1);
    eprintln!("PN_ACTIVE_CLOSE_EOF_BEFORE player=Finished captured={outcome:?} saved_attempts=1");
    assert_eq!(
        outcome,
        ReviewOutcome::Completed,
        "authoritative Finished must be settled before Stop/cancel"
    );
}
