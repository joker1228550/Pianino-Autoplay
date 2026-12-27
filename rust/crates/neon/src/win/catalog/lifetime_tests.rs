//! Deterministic ownership boundaries; no network and no catalog downloads.
use super::*;
use std::{sync::mpsc, time::Duration};

fn held_search(
    panel: &mut Panel,
    reply: Result<domain::Page, domain::Failure>,
) -> mpsc::Sender<()> {
    panel.change_tab(1);
    let request = panel.session.begin(panel.query.clone(), 0).unwrap();
    let (release, waiting) = mpsc::channel();
    let (entered, ready) = mpsc::channel();
    panel.job = Some(worker::Search {
        request,
        prefetch: false,
        cancel: Arc::new(AtomicBool::new(false)),
        work: std::thread::spawn(move || {
            entered.send(()).unwrap();
            waiting.recv_timeout(Duration::from_secs(5)).unwrap();
            reply
        }),
    });
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    release
}

fn finish(panel: &mut Panel) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while panel.job.is_some() {
        panel.tick();
        assert!(Instant::now() < deadline, "catalog worker did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn restored_history_joins_cancelled_search_without_publishing_old_results_or_new_work() {
    for prefetch in [false, true] {
        let mut panel = Panel::new(true, None);
        let wanted = Query::new(SourceId::VirtualPiano, "Saved letter exercise").unwrap();
        panel
            .session
            .history_mut()
            .remember(wanted.clone())
            .unwrap();
        panel.query.search = "Cancelled MIDI exercise".into();
        let mut page = domain::Page::new(&panel.query);
        if prefetch {
            page.number += 1;
        }
        let release = held_search(&mut panel, Ok(page));
        if prefetch {
            let request = panel.job.as_ref().unwrap().request.clone();
            let mut current = domain::Page::new(&request.query);
            current.has_more = true;
            panel.session.accept(&request, Ok(current), 1).unwrap();
            let request = panel.session.begin_prefetch(2).unwrap();
            let job = panel.job.as_mut().unwrap();
            job.request = request;
            job.prefetch = true;
        }
        panel.prefetch_due = Some(0);
        panel.change_tab(2);
        panel.position(1, 4);
        let history = panel.session.history().encode().unwrap();
        assert!(panel.restore_history());
        assert!(panel.job.as_ref().unwrap().cancel.load(Ordering::Acquire));
        assert!(panel.job.is_some());
        assert!(panel.pending.is_none() && panel.prefetch_due.is_none());
        assert_eq!(panel.query, wanted);
        assert_eq!(panel.rows(), 0);
        let notice = panel.note.clone();
        release.send(()).unwrap();
        finish(&mut panel);
        assert_eq!(panel.query, wanted);
        assert_eq!(panel.note, notice);
        assert_eq!(panel.rows(), 0);
        assert_eq!(panel.session.history().encode().unwrap(), history);
        assert_eq!((panel.search_started, panel.prefetch_started), (0, 0));
        assert!(!panel.polls());
    }
}

#[test]
fn cancel_keeps_live_search_owned_and_refuses_late_success() {
    let mut panel = Panel::new(true, None);
    let page = domain::Page::new(&panel.query);
    let release = held_search(&mut panel, Ok(page));
    let history = panel.session.history().encode().unwrap();
    panel.retire();
    panel.tick();
    assert!(panel.job.is_some());
    assert!(panel.draining());
    assert!(panel.polls());
    assert!(panel.job.as_ref().unwrap().cancel.load(Ordering::Acquire));
    assert!(!panel.can_search());
    assert!(!panel.can_prepare());
    let layout = canvas::Layout::new(880, 660, 96);
    for material in [false, true] {
        panel.material.open = material;
        let controls = layout.catalog_controls(&panel);
        assert!(controls.iter().any(|c| c.hit == Hit::Stop && c.enabled));
        assert!(controls.iter().all(|c| !c.enabled || c.hit == Hit::Stop));
    }
    panel.material.open = false;
    release.send(()).unwrap();
    finish(&mut panel);
    assert!(!panel.draining());
    assert!(panel.session.view().page.is_none());
    assert_eq!(panel.session.cache_len(), 0);
    assert_eq!(panel.session.history().encode().unwrap(), history);
    assert!(panel.failures.is_empty());
}

#[test]
fn obsolete_search_failure_is_recorded_without_replacing_new_query() {
    let mut panel = Panel::new(true, None);
    let release = held_search(&mut panel, Err(domain::Failure::Offline));
    panel.cancel();
    panel.query.search = "New independent request".into();
    panel.message("Current draft", false);
    let history = panel.session.history().encode().unwrap();
    release.send(()).unwrap();
    finish(&mut panel);
    assert_eq!(panel.note, "Current draft");
    assert_eq!(panel.query.search, "New independent request");
    assert_eq!(panel.session.history().encode().unwrap(), history);
    assert_eq!(
        panel.failures,
        [Fault {
            operation: Operation::CatalogSearch,
            reason: FaultReason::ReadOrDecode,
        }]
    );
    panel.tick();
    assert_eq!(panel.failures.len(), 1);
}

#[test]
fn explicit_search_cancellation_is_not_reported_as_a_fault() {
    let mut panel = Panel::new(true, None);
    let release = held_search(&mut panel, Err(domain::Failure::Cancelled));
    panel.retire();
    release.send(()).unwrap();
    finish(&mut panel);
    assert!(panel.failures.is_empty());
}

#[test]
fn panicked_retired_search_keeps_its_distinct_fault() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    let request = panel.session.begin(panel.query.clone(), 0).unwrap();
    let (release, waiting) = mpsc::channel();
    panel.job = Some(worker::Search {
        request,
        prefetch: false,
        cancel: Arc::new(AtomicBool::new(false)),
        work: std::thread::spawn(move || {
            waiting.recv_timeout(Duration::from_secs(5)).unwrap();
            panic!("catalog test failure");
        }),
    });
    panel.retire();
    release.send(()).unwrap();
    finish(&mut panel);
    assert_eq!(
        panel.failures,
        [Fault {
            operation: Operation::CatalogSearch,
            reason: FaultReason::WorkerPanic,
        }]
    );
    assert!(panel.session.view().page.is_none());
}

#[test]
fn updater_refusal_does_not_cancel_search_or_schedule_user_close() {
    let mut panel = Panel::new(true, None);
    let release = held_search(&mut panel, Err(domain::Failure::Cancelled));
    assert!(panel.request_window_close(false));
    assert!(!panel.closing);
    assert!(!panel.close_after_drain);
    assert!(!panel.job.as_ref().unwrap().cancel.load(Ordering::Acquire));
    release.send(()).unwrap();
    finish(&mut panel);
    assert!(!panel.take_window_close());
}

#[test]
fn ordinary_close_survives_updater_refusal_and_replays_only_after_join() {
    for explicit_second_close in [false, true] {
        let mut panel = Panel::new(true, None);
        let release = held_search(&mut panel, Err(domain::Failure::Cancelled));
        assert!(panel.request_window_close(true));
        assert!(panel.request_window_close(false));
        assert!(!panel.take_window_close());
        assert!(panel.close_after_drain);
        release.send(()).unwrap();
        finish(&mut panel);
        if explicit_second_close {
            assert!(!panel.request_window_close(true));
            assert!(!panel.take_window_close());
        } else {
            assert!(panel.take_window_close());
        }
        assert!(!panel.take_window_close());
        // A dirty-document refusal on the replay leaves an ordinary usable UI.
        assert!(!panel.closing);
        assert!(panel.can_search());
    }
}

#[test]
fn ordinary_message_poll_finishes_panel_close_and_local_import_once_without_timer() {
    for open_local in [false, true] {
        let mut panel = Panel::new(true, None);
        let release = held_search(&mut panel, Err(domain::Failure::Cancelled));
        panel.retire();
        panel.close_panel = true;
        panel.open_local_after_close = open_local;
        assert_eq!(panel.poll_owned_work(true), None);
        assert!(panel.close_panel);
        assert_eq!(panel.open_local_after_close, open_local);
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !panel.job.as_ref().unwrap().work.is_finished() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        // This is the common ordinary-message completion path; no TIMER
        // event or separate search join has been delivered.
        assert_eq!(panel.poll_owned_work(true), Some(open_local));
        assert!(panel.job.is_none());
        assert!(!panel.close_panel);
        assert!(!panel.open_local_after_close);
        assert_eq!(panel.poll_owned_work(true), None);
    }
}

#[test]
fn whole_window_close_supersedes_ready_local_import_before_message_replay() {
    let mut panel = Panel::new(true, None);
    let release = held_search(&mut panel, Err(domain::Failure::Cancelled));
    panel.retire();
    panel.close_panel = true;
    panel.open_local_after_close = true;
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while panel.job.is_some() {
        assert_eq!(panel.poll_owned_work(false), None);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(panel.close_panel && panel.open_local_after_close);
    assert!(!panel.request_window_close(true));
    assert!(!panel.close_panel);
    assert!(!panel.open_local_after_close);
    assert_eq!(panel.poll_owned_work(true), None);
    assert!(!panel.take_window_close());
}

#[test]
fn terminal_drain_joins_cancelled_search_before_returning() {
    let mut panel = Panel::new(true, None);
    let request = panel.session.begin(panel.query.clone(), 0).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let released = Arc::new(AtomicBool::new(false));
    let final_release = released.clone();
    panel.job = Some(worker::Search {
        request,
        prefetch: false,
        cancel,
        work: std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !flag.load(Ordering::Acquire) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            final_release.store(true, Ordering::Release);
            Err(domain::Failure::Offline)
        }),
    });
    panel.drain();
    assert!(released.load(Ordering::Acquire));
    assert!(panel.job.is_none());
    assert_eq!(panel.failures.len(), 1);
    panel.drain();
    assert_eq!(panel.failures.len(), 1);
}
