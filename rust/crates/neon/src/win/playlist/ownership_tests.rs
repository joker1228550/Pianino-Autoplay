//! Real retained threads and queue publication. Native cases also exercise
//! the production HWND routes; no physical endpoint or external source is used.
use super::tests::Fixture;
use super::*;
use std::{sync::mpsc, time::Duration};

fn finish(deck: &mut Deck) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        deck.reap(false);
        if deck.stopped_owners() {
            return;
        }
        assert!(Instant::now() < deadline, "queue owners did not terminate");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn stop_retires_pending_source_and_retains_late_fault_without_newer_message_changes() {
    let mut fixture = Fixture::new();
    let failures = fixture.deck.ownership.reader_failures.clone();
    let generation = fixture.deck.ownership.advance().unwrap();
    let (entered, ready) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    fixture.deck.loading = Some(
        fixture
            .deck
            .play_lane
            .submit(move |_| {
                entered.send(()).unwrap();
                waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                failures.record(
                    generation,
                    FailureKind::Read,
                    "Actual failed source after Stop".into(),
                );
                None
            })
            .unwrap(),
    );
    fixture.deck.ownership.loading_generation = Some(generation);
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    fixture.deck.halt();
    fixture.deck.notice("A newer independent message", false);
    fixture.deck.reap(false);
    assert!(fixture.deck.busy());
    assert!(fixture.deck.loading.is_none() && fixture.deck.active.is_none());
    assert!(fixture.deck.ownership.failures.is_empty());
    release.send(()).unwrap();
    fixture.deck.play_lane.request_shutdown();
    finish(&mut fixture.deck);
    assert_eq!(fixture.deck.message, "A newer independent message");
    assert!(!fixture.deck.error);
    assert_eq!(fixture.deck.ownership.failures.len(), 1);
    let failure = fixture.deck.ownership.failures.pop().unwrap();
    assert_eq!(failure.generation, generation);
    assert_eq!(failure.kind, FailureKind::Read);
    fixture.deck.reap(false);
    assert!(fixture.deck.ownership.failures.is_empty());
    assert_eq!(fixture.deck.ownership.starts, 0);
}

#[test]
fn saved_replacement_keeps_retired_reader_and_never_restores_old_cursor() {
    let mut fixture = Fixture::new();
    let failures = fixture.deck.ownership.reader_failures.clone();
    let (entered, ready) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    fixture.deck.loading = Some(
        fixture
            .deck
            .play_lane
            .submit(move |stop| {
                entered.send(()).unwrap();
                waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                assert!(stop.load(Ordering::Acquire));
                failures.record(1, FailureKind::Verification, "Old source changed".into());
                None
            })
            .unwrap(),
    );
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    fixture.deck.position = 999;
    let (mut store, mut replacement) = Store::open(fixture.directory.clone()).unwrap();
    replacement.items.reverse();
    replacement.current = Some(11);
    replacement.position = 123;
    store.save(&replacement).unwrap();
    let saved = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();
    assert!(fixture.deck.adopt_saved(replacement.clone(), store, true));
    assert!(fixture.deck.play_lane.busy());
    assert!(fixture.deck.loading.is_none());
    assert_eq!(fixture.deck.position, 123);
    release.send(()).unwrap();
    fixture.deck.request_shutdown();
    finish(&mut fixture.deck);
    fixture.deck.remember().unwrap();
    assert_eq!(fixture.deck.queue, replacement);
    assert_eq!(
        std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
        saved
    );
    assert_eq!(fixture.deck.ownership.failures.len(), 1);
    assert_eq!(fixture.deck.ownership.starts, 0);
}

#[test]
fn stop_and_close_revoke_prepared_success_and_shut_both_reader_lanes() {
    let mut fixture = Fixture::new();
    let track = fixture.prepared(2, 0);
    fixture.deck.ownership.ready = Some((0, track));
    fixture.deck.halt();
    assert!(fixture.deck.ownership.ready.is_none());
    let (entered, ready) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    fixture.deck.info = Some(
        fixture
            .deck
            .info_lane
            .submit(move |stop| {
                entered.send(()).unwrap();
                waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                assert!(stop.load(Ordering::Acquire));
                HashMap::from([(2, 1234)])
            })
            .unwrap(),
    );
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    fixture.deck.request_shutdown();
    assert!(fixture.deck.closing() && fixture.deck.busy());
    assert!(fixture.deck.info.is_none() && fixture.deck.ownership.ready.is_none());
    for action in [Play, Next, Previous, Pause, Stop, Back, Remove] {
        assert!(!fixture.deck.enabled(action));
    }
    assert!(!fixture.deck.stopped_owners());
    release.send(()).unwrap();
    finish(&mut fixture.deck);
    assert!(fixture.deck.stopped_owners());
    assert!(fixture.deck.times.is_none());
    assert!(fixture.deck.ownership.failures.is_empty());
    assert_eq!(fixture.deck.ownership.starts, 0);
}

#[test]
fn changed_source_speed_or_bank_refuses_prepared_playback_without_queue_commit() {
    let mut fixture = Fixture::new();
    let saved = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();
    let track = fixture.prepared(2, 0);
    fixture.deck.queue.items[1].speed = 125;
    assert!(
        fixture
            .deck
            .start(track, fixture.bank.clone(), true, Tone::Classic, 65)
            .is_err()
    );
    fixture.deck.queue.items[1].speed = 100;
    let mut track = fixture.prepared(2, 0);
    track.digest[0] ^= 1;
    assert!(
        fixture
            .deck
            .start(track, fixture.bank.clone(), true, Tone::Classic, 65)
            .is_err()
    );
    let track = fixture.prepared(2, 0);
    assert!(
        fixture
            .deck
            .start(
                track,
                Arc::new(super::tests::bank()),
                true,
                Tone::Classic,
                65
            )
            .is_err()
    );
    let track = fixture.prepared(2, 0);
    assert!(
        fixture
            .deck
            .start(track, fixture.bank.clone(), true, Tone::Expressive, 65)
            .is_err()
    );
    assert!(fixture.deck.active.is_none());
    assert_eq!(fixture.deck.ownership.starts, 0);
    assert_eq!(
        std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
        saved
    );
}

#[test]
#[cfg(windows)]
fn queue_idle_playing_and_paused_stop_keeps_actual_output_until_join() {
    for phase in [Phase::Ready, Phase::Playing, Phase::Paused] {
        let mut fixture = Fixture::new();
        let (player, release, completed) =
            crate::runtime::shutdown_tests::held_player(phase, Ok(()));
        fixture.deck.active = Some(Active {
            generation: 1,
            player,
            start: 10,
            speed: 100,
            frames: 1000,
        });
        fixture.deck.halt();
        fixture.deck.reap(false);
        assert!(fixture.deck.ownership.retired.is_some());
        assert!(fixture.deck.busy());
        assert!(!completed.load(Ordering::Acquire));
        let next = fixture.prepared(2, 0);
        assert!(
            fixture
                .deck
                .start(next, fixture.bank.clone(), true, Tone::Classic, 65)
                .is_err()
        );
        release.send(()).unwrap();
        finish(&mut fixture.deck);
        assert!(completed.load(Ordering::Acquire));
        assert!(fixture.deck.ownership.retired.is_none());
        assert!(fixture.deck.ownership.failures.is_empty());
    }
}

#[test]
#[cfg(windows)]
fn queue_late_output_error_and_panic_survive_retirement_once() {
    for outcome in [
        crate::runtime::ShutdownError::Output("Late queue reset failure".into()),
        crate::runtime::ShutdownError::WorkerPanic,
    ] {
        let mut fixture = Fixture::new();
        let (player, release, _) =
            crate::runtime::shutdown_tests::held_player(Phase::Playing, Err(outcome));
        fixture.deck.active = Some(Active {
            generation: 0,
            player,
            start: 0,
            speed: 100,
            frames: 1000,
        });
        fixture.deck.halt();
        fixture.deck.reap(false);
        assert!(fixture.deck.ownership.failures.is_empty());
        release.send(()).unwrap();
        finish(&mut fixture.deck);
        assert_eq!(fixture.deck.phase, Phase::Error);
        assert_eq!(fixture.deck.ownership.failures.len(), 1);
        assert!(matches!(
            fixture.deck.ownership.failures[0].kind,
            FailureKind::Output | FailureKind::OutputPanic
        ));
        fixture.deck.ownership.failures.clear();
        fixture.deck.reap(false);
        assert!(fixture.deck.ownership.failures.is_empty());
    }
}
