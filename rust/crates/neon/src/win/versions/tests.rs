use super::*;
use crate::{
    library::Library,
    session::{
        Choice, Pin,
        view::{Action as ResumeAction, Origin, Pane},
    },
};
use pianino_midi::project_file::sha256;
use std::{fs, sync::atomic::AtomicUsize};

struct Fixture {
    root: PathBuf,
    directory: PathBuf,
    history: History,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let root = std::env::temp_dir().join(format!(
            "pianino-versions-return-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let source = root.join("owned-original.mid");
        let bytes = include_bytes!("../../../../../fixtures/neon-etude.mid");
        fs::write(&source, bytes).unwrap();
        let directory = root.join("Music");
        let mut library = Library::open(directory.clone()).unwrap();
        library.add(vec![(source.clone(), sha256(bytes))]).unwrap();
        let row = &library.songs()[0];
        let choice = Choice {
            id: row.id,
            digest: row.digest,
            frame: 55_125,
        };
        let store = Store::new(root.join("Versions"));
        let image = Book::read(&source, bytes)
            .unwrap()
            .recovery_bytes()
            .unwrap();
        for index in 0..8 {
            store
                .put(&image, Reason::Manual, &format!("Версия {index}"))
                .unwrap();
        }
        let rows = store.list().unwrap();
        let pin = Pin {
            digest: rows[0].digest,
            link: Some((choice.id, choice.digest)),
        };
        let mut session = crate::session::Store::open(directory.clone()).unwrap();
        session.save(Some(choice), Some(pin)).unwrap();
        let mut panel = Panel::new(rows, None);
        panel.select(1);
        panel.scroll_to(4, 3);
        panel.notice("Сохранённая версия", false);
        panel.focus = Action::Resume;
        let history = History {
            store: Some(store),
            session: Some(Ok(session)),
            panel: Some(panel),
            resume: None,
            warning: Some("Прежнее сообщение".into()),
            worker: None,
            idle: None,
            timer: false,
            saved: 0,
            guard: checkpoint::Guard::default(),
            hold: None,
            failure: None,
            close_after_drain: false,
        };
        Self {
            root,
            directory,
            history,
        }
    }
    fn pane(&self) -> Pane {
        Pane::load(
            Origin::Versions,
            self.directory.clone(),
            self.history.store(),
            None,
        )
        .unwrap()
        .0
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn versions_nested_resume_back_restores_the_same_browser_owner_and_viewport() {
    let mut fixture = Fixture::new();
    let panel = fixture.history.panel.as_mut().unwrap();
    let owner = panel.rows.as_ptr();
    let selected = panel.rows[panel.selected].clone();
    assert_eq!(panel.key(13, 3, false, true), Some(Action::Resume));
    let session_before = fs::read(fixture.directory.join("studio.pns")).unwrap();
    let source_before = fs::read(fixture.root.join("owned-original.mid")).unwrap();
    let pane = fixture.pane();
    let leave = pane.access(ResumeAction::Leave);
    fixture.history.enter_resume(pane).unwrap();
    assert!(fixture.history.resume.is_some());
    assert!(fixture.history.return_resume(leave));
    assert!(fixture.history.resume.is_none());
    let panel = fixture.history.panel.as_ref().unwrap();
    assert_eq!(panel.rows.as_ptr(), owner);
    assert_eq!(panel.rows[panel.selected], selected);
    assert_eq!(
        (panel.selected, panel.first(3), panel.focus),
        (1, 4, Action::Resume)
    );
    assert_eq!(panel.message, "Сохранённая версия");
    assert_eq!(
        fixture.history.warning.as_deref(),
        Some("Прежнее сообщение")
    );
    assert_eq!(
        fs::read(fixture.directory.join("studio.pns")).unwrap(),
        session_before
    );
    assert_eq!(
        fs::read(fixture.root.join("owned-original.mid")).unwrap(),
        source_before
    );
    assert!(
        !fixture.history.return_resume(leave),
        "closed visits do not accept Back twice"
    );
}

#[test]
fn versions_nested_resume_rejects_stale_back_reopened_owner_and_name_draft() {
    let mut fixture = Fixture::new();
    let first = fixture.pane();
    let stale = first.access(ResumeAction::Leave);
    fixture.history.enter_resume(first).unwrap();
    let refreshed = fixture.pane();
    let live = refreshed.access(ResumeAction::Leave);
    fixture.history.enter_resume(refreshed).unwrap();
    assert!(!fixture.history.return_resume(stale));
    assert!(fixture.history.resume.as_ref().unwrap().accepts(live));
    assert!(fixture.history.return_resume(live));
    let reopened = fixture.pane();
    let reopened_back = reopened.access(ResumeAction::Leave);
    fixture.history.enter_resume(reopened).unwrap();
    assert!(!fixture.history.return_resume(live));
    fixture.history.reset();
    assert!(!fixture.history.return_resume(reopened_back));
    let next = fixture.pane();
    let panel = fixture.history.panel.as_mut().unwrap();
    panel.begin_name();
    assert!(panel.set_name("Не потерять имя"));
    assert!(!panel.enabled(Action::Resume, true));
    assert!(fixture.history.enter_resume(next).is_err());
    assert_eq!(
        fixture.history.panel.as_ref().unwrap().name.as_deref(),
        Some("Не потерять имя")
    );
    assert!(fixture.history.resume.is_none());
}

fn wait_for_writer(history: &History) {
    let until = Instant::now() + Duration::from_secs(5);
    while history
        .worker
        .as_ref()
        .is_some_and(|w| !w.thread.is_finished())
    {
        assert!(
            Instant::now() < until,
            "bounded version worker did not finish"
        );
        std::thread::yield_now();
    }
}

struct Release(Option<std::sync::mpsc::Sender<()>>);
impl Release {
    fn release(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}
impl Drop for Release {
    fn drop(&mut self) {
        self.release();
    }
}

#[test]
fn versions_write_owner_survives_pending_poll_and_user_close_until_join() {
    let mut fixture = Fixture::new();
    let bytes = Book::read(
        &fixture.root.join("owned-original.mid"),
        include_bytes!("../../../../../fixtures/neon-etude.mid"),
    )
    .unwrap()
    .recovery_bytes()
    .unwrap();
    let store = fixture.history.store().unwrap().clone();
    let session = fixture.history.session.clone();
    let stamp = fixture.history.guard.stamp();
    let (started, arrived) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    fixture.history.worker = Some(Write {
        stamp,
        thread: std::thread::spawn(move || {
            let entry = store.put(&bytes, Reason::Idle, "Проверка завершения")?;
            started.send(entry.clone()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(Checkpoint {
                entry,
                session,
                link: None,
                pending: false,
            })
        }),
    });
    // Release is dropped before Fixture even if an assertion fails.
    let mut release = Release(Some(release));
    let entry = arrived.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(fixture.history.store().unwrap().load(&entry).is_ok());
    for _ in 0..3 {
        assert!(!fixture.history.poll());
        assert!(fixture.history.worker.is_some());
        assert_eq!(fixture.history.saved, 0);
        assert!(fixture.history.request_window_close(true));
        assert!(fixture.history.request_window_close(false));
        assert!(!fixture.history.take_window_close());
    }
    release.release();
    wait_for_writer(&fixture.history);
    assert!(fixture.history.poll());
    assert!(fixture.history.worker.is_none());
    assert_eq!(fixture.history.saved, 1);
    assert!(fixture.history.failure.is_none());
    assert!(!fixture.history.request_window_close(false));
    assert!(fixture.history.take_window_close());
    assert!(!fixture.history.take_window_close());
    assert!(!fixture.history.poll());
    assert_eq!(fixture.history.saved, 1);
}

#[test]
fn versions_stale_failed_write_retains_error_without_replacing_the_session() {
    let mut fixture = Fixture::new();
    let before = fs::read(fixture.directory.join("studio.pns")).unwrap();
    let blocked = fixture.root.join("occupied-version-directory");
    fs::write(&blocked, b"unrelated file survives").unwrap();
    let store = Store::new(blocked.clone());
    let source = fixture.root.join("owned-original.mid");
    let original = fs::read(&source).unwrap();
    let bytes = Book::read(&source, &original)
        .unwrap()
        .recovery_bytes()
        .unwrap();
    fixture.history.worker = Some(Write {
        stamp: fixture.history.guard.stamp(),
        thread: std::thread::spawn(move || {
            store
                .put(&bytes, Reason::Idle, "Несохранённая версия")
                .map(|entry| Checkpoint {
                    entry,
                    session: None,
                    link: None,
                    pending: false,
                })
        }),
    });
    fixture.history.guard.changed();
    wait_for_writer(&fixture.history);
    assert!(!fixture.history.poll());
    assert_eq!(fixture.history.saved, 0);
    assert!(fixture.history.warning.is_some());
    assert_eq!(
        fixture.history.failure.take(),
        Some(Fault {
            operation: Operation::Autosave,
            reason: FaultReason::VersionWrite,
        })
    );
    assert!(!fixture.history.poll());
    assert!(fixture.history.failure.is_none());
    assert_eq!(
        fs::read(fixture.directory.join("studio.pns")).unwrap(),
        before
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(blocked).unwrap(), b"unrelated file survives");
}

#[test]
fn versions_shutdown_retains_panicked_writer_once_even_after_document_change() {
    let mut fixture = Fixture::new();
    let before = fs::read(fixture.directory.join("studio.pns")).unwrap();
    fixture.history.worker = Some(Write {
        stamp: fixture.history.guard.stamp(),
        thread: std::thread::spawn(|| panic!("controlled version owner failure")),
    });
    fixture.history.guard.changed();
    // The same blocking boundary is used only by post-pump shutdown and Drop.
    assert!(!fixture.history.finish());
    assert!(fixture.history.worker.is_none());
    assert_eq!(
        fixture.history.failure.take(),
        Some(Fault {
            operation: Operation::Autosave,
            reason: FaultReason::WorkerPanic,
        })
    );
    assert!(!fixture.history.finish());
    assert!(fixture.history.failure.is_none());
    assert_eq!(
        fs::read(fixture.directory.join("studio.pns")).unwrap(),
        before
    );
}

#[test]
fn versions_drop_waits_for_the_actual_writer_to_finish_its_file() {
    let fixture = Fixture::new();
    let store = fixture.history.store().unwrap().clone();
    let source = fixture.root.join("owned-original.mid");
    let bytes = Book::read(&source, &fs::read(&source).unwrap())
        .unwrap()
        .recovery_bytes()
        .unwrap();
    let mut history = History::new(true);
    let (release, wait) = std::sync::mpsc::channel();
    let (started, entered) = std::sync::mpsc::channel();
    let (finished, done) = std::sync::mpsc::channel();
    let (published, result) = std::sync::mpsc::channel();
    history.worker = Some(Write {
        stamp: history.guard.stamp(),
        thread: std::thread::spawn(move || {
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            let entry = store.put(&bytes, Reason::Idle, "Завершение владельца")?;
            published.send(entry.clone()).unwrap();
            Ok(Checkpoint {
                entry,
                session: None,
                link: None,
                pending: false,
            })
        }),
    });
    let closing = std::thread::spawn(move || {
        started.send(()).unwrap();
        drop(history);
        finished.send(()).unwrap();
    });
    let mut release = Release(Some(release));
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        matches!(
            done.recv_timeout(Duration::from_millis(100)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ),
        "History was dropped while its disk owner was still held"
    );
    release.release();
    done.recv_timeout(Duration::from_secs(5)).unwrap();
    closing.join().unwrap();
    let entry = result.try_recv().unwrap();
    assert!(fixture.history.store().unwrap().load(&entry).is_ok());
}

#[test]
fn versions_session_failure_keeps_written_copy_and_reports_the_distinct_stage() {
    let mut fixture = Fixture::new();
    let session_path = fixture.directory.join("studio.pns");
    fs::write(&session_path, b"damaged existing session").unwrap();
    let broken = crate::session::Store::open(fixture.directory.clone());
    assert!(broken.is_err());
    fixture.history.session = Some(broken.clone());
    let original = fs::read(fixture.root.join("owned-original.mid")).unwrap();
    let bytes = Book::read(&fixture.root.join("owned-original.mid"), &original)
        .unwrap()
        .recovery_bytes()
        .unwrap();
    let store = fixture.history.store().unwrap().clone();
    let entry = store
        .put(&bytes, Reason::Idle, "Сохранённая копия")
        .unwrap();
    let retained = entry.clone();
    fixture.history.worker = Some(Write {
        stamp: fixture.history.guard.stamp(),
        thread: std::thread::spawn(move || {
            Ok(Checkpoint {
                entry,
                session: Some(broken),
                link: None,
                pending: false,
            })
        }),
    });
    wait_for_writer(&fixture.history);
    assert!(!fixture.history.poll());
    assert_eq!(fixture.history.saved, 1);
    assert_eq!(
        fixture.history.failure.take(),
        Some(Fault {
            operation: Operation::Autosave,
            reason: FaultReason::SessionPublication,
        })
    );
    assert_eq!(
        fixture.history.store().unwrap().load(&retained).unwrap(),
        bytes
    );
    assert_eq!(fs::read(session_path).unwrap(), b"damaged existing session");
    assert_eq!(
        fs::read(fixture.root.join("owned-original.mid")).unwrap(),
        original
    );
}
