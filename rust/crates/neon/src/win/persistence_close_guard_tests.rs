//! Actual WM_CLOSE replay after one of two durable publishers completes.
//! A real settings window refuses the first replay. The remaining success
//! must not carry the earlier close through that refusal.
use super::*;
use crate::{
    session::{
        attempt_review::Store,
        attempts::{
            self, Journal,
            catalog::{Catalog, Section},
        },
    },
    training::{persistence, reviews::close_test_support::HeldReview},
};
use modal_lifetime_test_support::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindow(hwnd: Handle) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
}

thread_local! {
    static CLOSES: Cell<usize> = const { Cell::new(0) };
}

extern "system" fn close_dispatch(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _data: usize,
) -> isize {
    if msg == 0x10 {
        CLOSES.set(CLOSES.get() + 1);
        return window_proc(hwnd, msg, wp, lp);
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, close_dispatch, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

struct Owner(modal_lifetime_test_support::Owner);
impl Owner {
    fn new() -> Self {
        let owner = modal_lifetime_test_support::Owner::new();
        APP.with(|slot| {
            assert!(
                slot.replace(Some(modal_lifetime_test_support::app()))
                    .is_none()
            );
        });
        CLOSES.set(0);
        assert_ne!(
            unsafe { SetWindowSubclass(owner.0, close_dispatch, 0x504e4347, 0) },
            0
        );
        Self(owner)
    }

    fn hwnd(&self) -> Handle {
        self.0.0
    }

    fn close(&self) {
        unsafe { SendMessageW(self.hwnd(), 0x10, 0, 0) };
    }

    fn live(&self) -> bool {
        unsafe { IsWindow(self.hwnd()) != 0 }
    }

    fn replay_ready(&self) -> bool {
        // This is the application's outer-loop handoff, after every native
        // callback and App borrow unwound, with no bypass of any close guard.
        if persistence::take_close_ready() {
            self.close();
            true
        } else {
            false
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        playback_settings::close_all();
        modal_owner::drain();
        APP.with(|slot| slot.replace(None));
        accessibility::shutdown();
        unsafe { KillTimer(self.hwnd(), 1) };
    }
}

struct Profile(PathBuf);
impl Profile {
    fn new(history_first: bool) -> Self {
        Self(std::env::temp_dir().join(format!(
            "pianino-close-guard-{}-{}-{history_first}",
            std::process::id(),
            attempts::clock(),
        )))
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        persistence::drain_writes_on_shutdown();
        persistence::take_write_failure();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct HeldHistory {
    journal: Journal,
    release: Option<mpsc::SyncSender<()>>,
}
impl HeldHistory {
    fn new(root: &Path) -> Self {
        let (started, entered) = mpsc::sync_channel(1);
        let (release, blocked) = mpsc::sync_channel(1);
        let notified = AtomicBool::new(false);
        let mut journal = Journal::open(root.to_owned(), move || {
            // Only the first Preview owns this scheduling gate. Any later
            // notification must not use receivers retired by new()/finish().
            if notified.swap(true, Ordering::AcqRel) {
                return;
            }
            started.send(()).unwrap();
            blocked.recv_timeout(Duration::from_secs(15)).unwrap();
        })
        .unwrap();
        // Preview has already published its reply and decremented pending
        // before invoking this notification. Only its worker scheduling is
        // held; the following accepted append performs real disk I/O.
        journal.request_clear(None).unwrap();
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(
            journal.poll(),
            (false, Some(Ok(attempts::Update::Confirm(..))))
        ));
        assert!(!attempts::work::writes_busy());
        journal
            .append(
                [
                    "Synthetic close guard",
                    "Пьеса",
                    "Завершено",
                    "100",
                    "Лёгкий",
                    "Лёгкий",
                    "0",
                    "100",
                    "0",
                    "1",
                    "1",
                    "1",
                    "0",
                    "0",
                    "0",
                    "0",
                    "100",
                    "1",
                    "100.00",
                    "S",
                    "accepted summary",
                ]
                .map(str::to_owned)
                .to_vec(),
                Vec::new(),
            )
            .unwrap();
        assert!(attempts::work::writes_busy());
        Self {
            journal,
            release: Some(release),
        }
    }

    fn finish(&mut self) {
        self.release.take().unwrap().send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while attempts::work::writes_busy() {
            assert!(
                Instant::now() < deadline,
                "history publication did not finish"
            );
            std::thread::park_timeout(Duration::from_millis(1));
        }
        // Successful appends deliberately produce no visible status in
        // Journal::poll(). Completion is observed here; assert_publications
        // independently checks the actual summary and review on disk.
        assert!(matches!(self.journal.poll(), (false, None)));
        assert!(!attempts::work::write_failure_pending());
    }
}
impl Drop for HeldHistory {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
        attempts::work::drain_writes_on_shutdown();
    }
}

fn assert_publications(root: &Path) {
    let saved = Catalog::read(root, &AtomicBool::new(false)).unwrap();
    assert_eq!(saved.count(Section::Attempts), 1);
    assert_eq!(saved.count(Section::Records), 0);
    assert_eq!(saved.count(Section::Reviews), 1);
    assert_eq!(
        Store::open(root.join("AttemptReviews"))
            .unwrap()
            .list()
            .unwrap()
            .len(),
        1
    );
}

fn refused_replay(history_first: bool) {
    let profile = Profile::new(history_first);
    let mut history = HeldHistory::new(&profile.0);
    let mut review = HeldReview::new(&profile.0);
    let owner = Owner::new();
    owner.close();
    assert!(owner.live());
    assert!(attempts::work::close_pending() && training::reviews::close_pending());
    assert_eq!(CLOSES.get(), 1);

    playback_settings::open(owner.hwnd(), true).unwrap();
    assert!(!modal_owner::close_guard());
    assert_eq!(unsafe { IsWindowEnabled(owner.hwnd()) }, 0);
    if history_first {
        history.finish();
        assert!(training::reviews::writes_busy());
    } else {
        review.finish();
        assert!(attempts::work::writes_busy());
    }
    assert!(
        owner.replay_ready(),
        "first publisher did not request its close replay"
    );
    assert!(owner.live(), "a real modal must refuse the first replay");
    assert_eq!(CLOSES.get(), 2);
    assert!(!modal_owner::close_guard());
    let remaining_pending = if history_first {
        training::reviews::close_pending()
    } else {
        attempts::work::close_pending()
    };

    playback_settings::close_all();
    modal_owner::drain();
    assert!(modal_owner::close_guard());
    assert_ne!(unsafe { IsWindowEnabled(owner.hwnd()) }, 0);
    if history_first {
        review.finish();
    } else {
        history.finish();
    }
    let second_auto_close = owner.replay_ready();
    eprintln!(
        "PN_PERSISTENCE_MODAL_REFUSAL_OBSERVED history_first={history_first} remaining_pending={remaining_pending} second_auto_close={second_auto_close} live={} closes={}",
        owner.live(),
        CLOSES.get(),
    );
    assert!(
        !remaining_pending && !second_auto_close && owner.live(),
        "PN_PERSISTENCE_MODAL_REFUSAL_REPLAYED_CLOSE"
    );
    assert_eq!(CLOSES.get(), 2);
    assert!(!persistence::close_pending() && !persistence::take_close_ready());
    assert_publications(&profile.0);

    // A fresh explicit close remains possible, without admitting another
    // summary, replaying a saved review action or restoring a Start request.
    owner.close();
    assert!(!owner.live());
    assert_eq!(CLOSES.get(), 3);
    assert!(!persistence::writes_busy());
    assert_publications(&profile.0);
}

#[test]
#[ignore = "isolated native C37/candidate before/after process"]
fn native_modal_refusal_revokes_remaining_publisher_close() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    eprintln!("PN_PERSISTENCE_MODAL_REFUSAL_BOUNDARY");
    refused_replay(true);
    refused_replay(false);
    eprintln!(
        "PN_PERSISTENCE_MODAL_REFUSAL_AFTER orderings=2 first_auto_close=1 second_auto_close=0 explicit_close=1 summaries=1 reviews=1"
    );
}
