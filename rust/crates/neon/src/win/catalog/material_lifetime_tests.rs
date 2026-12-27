use super::*;
use std::{sync::mpsc, time::Duration};

const URL: &str = "https://onlinesequencer.net/318701";

fn item() -> domain::Item {
    domain::Item::new(SourceId::OnlineSequencer, URL, "Local ownership fixture").unwrap()
}

fn ready() -> Ready {
    let original: Arc<[u8]> = Arc::from(&b"opaque local ownership fixture"[..]);
    Ready {
        digest: project_file::sha256(&original),
        original,
        requested_url: URL.into(),
        prepared: None,
        duration_ms: None,
        issue: None,
    }
}

fn completed() -> Completed {
    Completed::with_library(ready(), None)
}

fn request() -> Request {
    Request {
        generation: 1,
        item: item(),
        directory: None,
        ci: true,
        captured: None,
    }
}

fn held_work(state: &mut State, outcome: Result<Completed, PreparationError>) -> mpsc::Sender<()> {
    held_work_with(state, move || outcome)
}

fn held_work_with(
    state: &mut State,
    complete: impl FnOnce() -> Result<Completed, PreparationError> + Send + 'static,
) -> mpsc::Sender<()> {
    let (release, waiting) = mpsc::channel();
    let (entered, ready) = mpsc::channel();
    state.generation = 1;
    state.item = Some(item());
    state.work = Some(Work {
        request: request(),
        cancel: Arc::new(AtomicBool::new(false)),
        handle: std::thread::spawn(move || {
            entered.send(()).unwrap();
            waiting.recv_timeout(Duration::from_secs(5)).unwrap();
            complete()
        }),
    });
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    release
}

fn finish(state: &mut State) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while state.work.is_some()
        || state.writer.is_some()
        || state.retired_listening.is_some()
        || (state.retiring && state.listening.is_some())
    {
        state.finish_listening(false);
        state.finish_work(false);
        state.finish_writer(false);
        assert!(
            Instant::now() < deadline,
            "catalog material owner did not finish"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn listening(player: Player) -> Listening {
    Listening {
        item: item(),
        digest: ready().digest,
        player,
    }
}

#[test]
fn material_close_retains_idle_playing_and_paused_audition_owners_until_exit() {
    for phase in [Phase::Ready, Phase::Playing, Phase::Paused] {
        let (player, release, completed) =
            crate::runtime::shutdown_tests::held_player(phase, Ok(()));
        let mut state = State::default();
        state.listening = Some(listening(player));
        state.retire_for_close();
        state.tick();
        assert!(state.listening.is_some());
        assert!(state.polls());
        assert!(!completed.load(Ordering::Acquire));
        release.send(()).unwrap();
        finish(&mut state);
        assert!(state.listening.is_none());
        assert!(!state.polls());
        assert!(completed.load(Ordering::Acquire));
        assert!(state.failures.is_empty());
        state.resume_after_drain();
        assert!(!state.retiring);
    }
}

#[test]
fn retired_audition_preserves_late_output_failure_and_worker_panic_once() {
    for reason in [FaultReason::OutputStream, FaultReason::WorkerPanic] {
        let outcome = Err(if reason == FaultReason::WorkerPanic {
            crate::runtime::ShutdownError::WorkerPanic
        } else {
            crate::runtime::ShutdownError::Output("Late private reset failure".into())
        });
        let (player, release, _) =
            crate::runtime::shutdown_tests::held_player(Phase::Playing, outcome);
        let mut state = State::default();
        state.listening = Some(listening(player));
        state.retire_for_close();
        state.tick();
        assert!(state.failures.is_empty());
        release.send(()).unwrap();
        finish(&mut state);
        assert!(state.error);
        assert_eq!(
            state.failures,
            [Fault {
                operation: Operation::CatalogAudition,
                reason,
            }]
        );
        if reason == FaultReason::OutputStream {
            assert_eq!(state.note, "Late private reset failure");
        }
        state.tick();
        state.drain();
        assert_eq!(state.failures.len(), 1);
    }
}

#[test]
fn replacement_audition_waits_for_old_owner_and_obeys_stop_or_focus_loss() {
    for interrupted in [0, 1, 2] {
        for later_card in [0, 1, 2] {
            let (player, release, completed) = crate::runtime::shutdown_tests::held_player(
                Phase::Playing,
                Err(crate::runtime::ShutdownError::Output(
                    "Obsolete private reset failure".into(),
                )),
            );
            let mut state = State::default();
            state.item = Some(item());
            state.data = Some(Arc::new(ready()));
            state.listening = Some(listening(player));
            state.install_listening(listening(crate::runtime::idle_player_fixture()));
            state.tick();
            assert!(state.retired_listening.is_some());
            assert!(state.polls());
            assert!(!completed.load(Ordering::Acquire));
            assert_eq!(
                state.listening.as_ref().unwrap().player.read().0,
                Phase::Ready
            );
            let waiting_note = state.note.clone();
            match later_card {
                1 => {
                    state.item = Some(
                        domain::Item::new(
                            SourceId::OnlineSequencer,
                            "https://onlinesequencer.net/318702",
                            "Later selected card",
                        )
                        .unwrap(),
                    );
                }
                2 => {
                    let mut data = ready();
                    data.original = Arc::from(&b"changed opaque local fixture"[..]);
                    data.digest = project_file::sha256(&data.original);
                    state.data = Some(Arc::new(data));
                }
                _ => {}
            }
            if later_card != 0 {
                state.message("Current preparation draft", false);
            }
            match interrupted {
                1 => state.stop(),
                2 => state.pause_for_focus(),
                _ => {}
            }
            if interrupted != 0 {
                assert!(!state.pending_listen_start);
                assert_ne!(state.note, waiting_note);
            }
            release.send(()).unwrap();
            finish(&mut state);
            assert!(state.retired_listening.is_none());
            assert!(completed.load(Ordering::Acquire));
            assert_eq!(
                state.listening.as_ref().unwrap().player.read().0.busy(),
                interrupted == 0
            );
            assert!(!state.error);
            assert!(!state.note.contains("Obsolete"));
            assert_ne!(state.note, waiting_note);
            if later_card != 0 {
                assert_eq!(state.note, "Current preparation draft");
            }
            assert_eq!(
                state.failures,
                [Fault {
                    operation: Operation::CatalogAudition,
                    reason: FaultReason::OutputStream,
                }]
            );
        }
    }
}

#[test]
fn terminal_material_drain_joins_current_and_replaced_auditions() {
    let (old, release_old, old_done) =
        crate::runtime::shutdown_tests::held_player(Phase::Paused, Ok(()));
    let (next, release_next, next_done) =
        crate::runtime::shutdown_tests::held_player(Phase::Ready, Ok(()));
    let mut state = State::default();
    state.listening = Some(listening(old));
    state.install_listening(listening(next));
    state.retire_for_close();
    state.tick();
    assert!(state.retired_listening.is_some());
    assert!(state.listening.is_some());
    release_old.send(()).unwrap();
    release_next.send(()).unwrap();
    state.drain();
    assert!(old_done.load(Ordering::Acquire));
    assert!(next_done.load(Ordering::Acquire));
    assert!(state.retired_listening.is_none());
    assert!(state.listening.is_none());
    assert!(!state.polls());
    assert!(state.failures.is_empty());
}

#[test]
fn cancellation_retains_worker_and_never_publishes_its_late_success() {
    let mut state = State::default();
    let release = held_work(&mut state, Ok(completed()));
    state.cancel();
    state.tick();
    assert!(!state.loading());
    assert!(state.polls());
    assert!(state.work.is_some());
    assert!(!state.can_save());
    assert!(state.data.is_none());
    release.send(()).unwrap();
    finish(&mut state);
    assert!(!state.polls());
    assert!(state.data.is_none());
    assert!(state.library.is_none());
    assert!(state.failures.is_empty());
}

#[test]
fn cancelled_preparation_retains_late_fault_and_exact_owner_message() {
    let mut state = State::default();
    let release = held_work(
        &mut state,
        Err(PreparationError::Fault("Decoder fault".into())),
    );
    state.cancel();
    release.send(()).unwrap();
    finish(&mut state);
    assert!(state.error);
    assert_eq!(state.note, "Decoder fault");
    assert_eq!(
        state.failures,
        [Fault {
            operation: Operation::CatalogPreparation,
            reason: FaultReason::Preparation,
        }]
    );
    state.cancel();
    assert_eq!(state.note, "Decoder fault");
    assert_eq!(state.failures.len(), 1);
}

#[test]
fn cancelled_library_open_failure_survives_but_absent_configuration_stays_benign() {
    let directory = std::env::temp_dir().join(format!(
        "pianino-catalog-library-fault-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(
        directory.join("music.pnlib"),
        b"malformed local library fixture",
    )
    .unwrap();
    let actual_error = Library::open(directory.clone()).unwrap_err();
    for configured in [false, true] {
        for stale in [false, true] {
            let mut state = State::default();
            let selected_directory = configured.then(|| directory.clone());
            let release = held_work_with(&mut state, move || {
                // The actual production library-open boundary runs after
                // cancellation, while the retired worker is still owned.
                Ok(Completed::with_library(ready(), selected_directory))
            });
            state.cancel();
            if stale {
                state.generation = 2;
                state.item = Some(
                    domain::Item::new(
                        SourceId::OnlineSequencer,
                        "https://onlinesequencer.net/318702",
                        "New card",
                    )
                    .unwrap(),
                );
                state.message("New card draft", false);
            }
            assert!(state.failures.is_empty());
            release.send(()).unwrap();
            finish(&mut state);
            assert!(state.data.is_none());
            assert!(state.library.is_none());
            assert_eq!(state.failures.len(), usize::from(configured));
            if configured {
                assert_eq!(
                    state.failures[0],
                    Fault {
                        operation: Operation::CatalogPreparation,
                        reason: FaultReason::Preparation,
                    }
                );
            }
            if stale {
                assert_eq!(state.note, "New card draft");
                assert!(!state.error);
            } else if configured {
                assert_eq!(state.note, actual_error);
                assert!(state.error);
            } else {
                assert!(!state.error);
            }
            state.tick();
            assert_eq!(state.failures.len(), usize::from(configured));
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn stale_preparation_fault_does_not_replace_new_card_or_message() {
    let mut state = State::default();
    let release = held_work(
        &mut state,
        Err(PreparationError::Fault("Old decoder fault".into())),
    );
    state.retire();
    state.generation = 2;
    let next = domain::Item::new(
        SourceId::OnlineSequencer,
        "https://onlinesequencer.net/318702",
        "Next",
    )
    .unwrap();
    state.item = Some(next.clone());
    state.message("Current draft", false);
    release.send(()).unwrap();
    finish(&mut state);
    assert_eq!(state.item.as_ref(), Some(&next));
    assert_eq!(state.note, "Current draft");
    assert!(!state.error);
    assert_eq!(state.failures.len(), 1);
    assert!(state.data.is_none());
}

#[test]
fn explicit_preparation_cancellation_has_no_fault_and_nearby_text_is_not_cancellation() {
    let mut state = State::default();
    let release = held_work(&mut state, Err(PreparationError::Cancelled));
    state.cancel();
    release.send(()).unwrap();
    finish(&mut state);
    assert!(state.failures.is_empty());
    assert!(!state.error);
    for message in [
        "Поиск отменён.",
        "Подготовка Virtual Piano отменена.",
        "Подготовка композиции отменена.",
        "Подготовка нот Virtual Piano отменена.",
    ] {
        assert_eq!(
            PreparationError::from_message(message.into()),
            PreparationError::Cancelled
        );
        let changed = format!("{message} Storage failed");
        assert_eq!(
            PreparationError::from_message(changed.clone()),
            PreparationError::Fault(changed)
        );
    }
}

#[test]
fn material_close_retains_pending_writer_and_preserves_its_published_bytes() {
    let directory = std::env::temp_dir().join(format!(
        "pianino-catalog-write-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("source.bin");
    let saved = path.clone();
    let (release, waiting) = mpsc::channel();
    let mut state = State::default();
    state.writer = Some(std::thread::spawn(move || {
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        project_file::export_source_bytes(&saved, b"original bytes")?;
        Ok(Written::Original(saved))
    }));
    state.retire_for_close();
    state.tick();
    assert!(state.writing());
    assert!(state.polls());
    assert!(!path.exists());
    assert!(state.export_original(directory.join("second.bin")).is_err());
    release.send(()).unwrap();
    finish(&mut state);
    assert_eq!(std::fs::read(&path).unwrap(), b"original bytes");
    assert!(!state.writing());
    assert!(!state.error);
    assert!(state.failures.is_empty());
    drop(state);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn late_writer_error_and_panic_are_retained_after_close() {
    for panic in [false, true] {
        let mut state = State::default();
        let (release, waiting) = mpsc::channel();
        state.writer = Some(std::thread::spawn(move || {
            waiting.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(!panic, "writer test panic");
            Err("Destination changed".into())
        }));
        state.retire_for_close();
        state.tick();
        assert!(state.writer.is_some());
        release.send(()).unwrap();
        finish(&mut state);
        assert!(state.error);
        assert_eq!(
            state.failures,
            [Fault {
                operation: Operation::CatalogWrite,
                reason: if panic {
                    FaultReason::WorkerPanic
                } else {
                    FaultReason::Publication
                },
            }]
        );
        state.tick();
        assert_eq!(state.failures.len(), 1);
    }
}

#[test]
fn new_preparation_waits_for_old_join_and_close_rejects_further_requests() {
    let mut state = State::default();
    let release = held_work(&mut state, Err(PreparationError::Cancelled));
    state.cancel();
    let next = domain::Item::new(
        SourceId::OnlineSequencer,
        "https://onlinesequencer.net/318702",
        "Next",
    )
    .unwrap();
    state.request(next.clone(), None, true);
    assert_eq!(state.work.as_ref().unwrap().request.generation, 1);
    assert_eq!(state.pending.as_ref().unwrap().generation, 2);
    state.retire_for_close();
    assert!(state.pending.is_none());
    state.request(item(), None, true);
    assert_eq!(state.item.as_ref(), Some(&next));
    assert!(state.pending.is_none());
    release.send(()).unwrap();
    finish(&mut state);
    assert!(state.work.is_none());
    assert!(state.failures.is_empty());
}

#[test]
fn terminal_material_drain_joins_before_return_and_retains_panic() {
    let mut state = State::default();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    state.work = Some(Work {
        request: request(),
        cancel,
        handle: std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !flag.load(Ordering::Acquire) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            panic!("material test panic");
        }),
    });
    state.drain();
    assert!(state.work.is_none());
    assert!(state.writer.is_none());
    assert_eq!(
        state.failures,
        [Fault {
            operation: Operation::CatalogPreparation,
            reason: FaultReason::WorkerPanic,
        }]
    );
    state.drain();
    assert_eq!(state.failures.len(), 1);
}
