use super::*;
use crate::library::Library;
use std::{
    sync::{atomic::AtomicU64, mpsc},
    time::{Duration, Instant},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pianino-library-import-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn song(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, include_bytes!("../../../../fixtures/neon-etude.mid")).unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn complete(scan: &mut Scan) -> Completion {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(done) = scan.poll() {
            assert!(scan.worker.is_none(), "completion must already be joined");
            return done;
        }
        assert!(Instant::now() < deadline, "library reader did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn library_import_prepares_the_entire_real_group_before_index_publication() {
    let fixture = Fixture::new("group");
    let a = fixture.song("A.mid");
    let b = fixture.song("B.MIDI");
    fs::write(fixture.0.join("ignored.bin"), b"not a score").unwrap();
    fs::create_dir(fixture.0.join("nested")).unwrap();
    fs::write(fixture.0.join("nested/ignored.mid"), b"not recursive").unwrap();
    let mut library = Library::open(fixture.0.join("index")).unwrap();
    let mut scan = Scan::spawn(vec![fixture.0.clone()], false).unwrap();
    assert!(library.songs().is_empty());
    let output = complete(&mut scan);
    assert_eq!(output.exit, Exit::Stay);
    let files = output.result.unwrap();
    assert_eq!(files.iter().map(|(p, _)| p).collect::<Vec<_>>(), [&a, &b]);
    assert!(
        library.songs().is_empty(),
        "readers cannot write the library"
    );
    library.add(files).unwrap();
    assert_eq!(
        library.songs().len(),
        1,
        "ordinary duplicate policy retained"
    );
    assert_eq!(scan.progress(), (2, 2));
}

#[test]
fn library_import_cancel_at_a_real_file_boundary_discards_the_whole_group() {
    let fixture = Fixture::new("prefix");
    let a = fixture.song("A.mid");
    let b = fixture.song("B.mid");
    let cancelled = AtomicBool::new(false);
    let mut progress = Vec::new();
    let result = prepare(vec![a, b], &cancelled, |done, total| {
        progress.push((done, total));
        if done == 1 {
            cancelled.store(true, Ordering::Release);
        }
    });
    assert_eq!(result.unwrap_err(), CANCELLED);
    assert_eq!(progress, [(0, 2), (1, 2)]);
}

#[test]
fn library_import_invalid_late_file_does_not_publish_an_accepted_prefix() {
    let fixture = Fixture::new("invalid");
    let a = fixture.song("A.mid");
    let bad = fixture.0.join("B.mid");
    fs::write(&bad, b"broken SMF").unwrap();
    let library = Library::open(fixture.0.join("index")).unwrap();
    let mut scan = Scan::spawn(vec![a, bad], false).unwrap();
    let error = complete(&mut scan).result.unwrap_err();
    assert!(error.starts_with("B.mid — "), "{error}");
    assert_eq!(scan.progress(), (1, 2));
    assert!(library.songs().is_empty());
    assert!(
        Library::open(fixture.0.join("index"))
            .unwrap()
            .songs()
            .is_empty()
    );
}

#[test]
fn library_import_cancel_retains_the_running_owner_and_defers_window_close() {
    let (started, wait_started) = mpsc::sync_channel(1);
    let (release, wait_release) = mpsc::sync_channel(1);
    let mut scan = Scan::spawn_with(move |_, _| {
        started.send(()).unwrap();
        wait_release.recv_timeout(Duration::from_secs(5)).unwrap();
        Ok(Vec::new())
    })
    .unwrap();
    wait_started.recv_timeout(Duration::from_secs(5)).unwrap();
    scan.cancel(Exit::Stay);
    scan.cancel(Exit::Window);
    scan.cancel(Exit::Library);
    assert!(scan.poll().is_none(), "running reader must remain owned");
    assert!(scan.worker.is_some());
    release.send(()).unwrap();
    let done = complete(&mut scan);
    assert_eq!(done.result.unwrap_err(), CANCELLED);
    assert_eq!(
        done.exit,
        Exit::Window,
        "later Back cannot cancel a window close"
    );
}

#[test]
fn library_import_cancel_after_finished_read_revokes_unpublished_success() {
    let fixture = Fixture::new("late-cancel");
    let mut scan = Scan::spawn(vec![fixture.song("one.mid")], false).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !scan.worker.as_ref().unwrap().is_finished() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    scan.cancel(Exit::Stay);
    assert_eq!(complete(&mut scan).result.unwrap_err(), CANCELLED);
}

#[test]
fn library_import_updater_refusal_cancels_and_joins_without_replaying_window_close() {
    for ordinary in [false, true] {
        let fixture = Fixture::new(if ordinary {
            "ordinary-close"
        } else {
            "updater-close"
        });
        let mut scan = Scan::spawn(vec![fixture.song("one.mid")], true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while scan.progress() != (1, 1) {
            assert!(
                Instant::now() < deadline,
                "real reader did not reach its boundary"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(scan.poll().is_none());
        scan.request_window_close(ordinary);
        let done = complete(&mut scan);
        assert_eq!(done.result.unwrap_err(), CANCELLED);
        assert_eq!(done.exit, if ordinary { Exit::Window } else { Exit::Stay });
    }
}

#[test]
fn library_import_cancel_preserves_a_real_late_reader_failure() {
    let (release, wait_release) = mpsc::sync_channel(1);
    let mut scan = Scan::spawn_with(move |_, _| {
        wait_release.recv_timeout(Duration::from_secs(5)).unwrap();
        Err("B.mid — device read failed".into())
    })
    .unwrap();
    scan.cancel(Exit::Stay);
    release.send(()).unwrap();
    assert_eq!(
        complete(&mut scan).result.unwrap_err(),
        "B.mid — device read failed"
    );
}

#[test]
fn library_import_owner_drop_cancels_and_joins_the_final_reader() {
    let exited = Arc::new(AtomicBool::new(false));
    let worker_exit = exited.clone();
    let scan = Scan::spawn_with(move |cancel, _| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cancel.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        worker_exit.store(true, Ordering::Release);
        Err(CANCELLED.into())
    })
    .unwrap();
    drop(scan);
    assert!(
        exited.load(Ordering::Acquire),
        "teardown cannot detach the reader"
    );
}

#[test]
fn library_import_retains_an_observed_failure_when_cancel_arrives_after_completion() {
    let fixture = Fixture::new("late-failure");
    let missing = fixture.0.join("missing.mid");
    let mut scan = Scan::spawn(vec![missing], false).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !scan.worker.as_ref().unwrap().is_finished() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    scan.cancel(Exit::Stay);
    let error = complete(&mut scan).result.unwrap_err();
    assert!(error.starts_with("missing.mid — "), "{error}");
    assert_ne!(error, CANCELLED);
}
