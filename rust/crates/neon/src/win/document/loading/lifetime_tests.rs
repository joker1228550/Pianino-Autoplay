//! The real retained document worker, including local decode and on-disk
//! library/session identity. No audio endpoint, foreground or HWND is needed.
use super::*;
use reader::OperationError;
use std::{
    fs,
    sync::{atomic::AtomicU64, mpsc},
    thread,
    time::{Duration, Instant},
};

const SCORE: &[u8] = include_bytes!("../../../../../../fixtures/neon-etude.mid");
const CORRUPT: &[u8] = b"MThd\0\0\0\x06\0";

struct Fixture {
    directory: PathBuf,
    library: Library,
    song: Song,
    current: pianino_midi::Project,
    source: Vec<u8>,
    index: Vec<u8>,
    session: Vec<u8>,
}

impl Fixture {
    fn new(corrupt: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "pianino-document-close-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("local.mid");
        let source = if corrupt { CORRUPT } else { SCORE }.to_vec();
        fs::write(&path, &source).unwrap();
        let mut library = Library::open(directory.clone()).unwrap();
        library
            .add(vec![(path, pianino_midi::project_file::sha256(&source))])
            .unwrap();
        let song = library.songs()[0].clone();
        crate::session::Store::open(directory.clone())
            .unwrap()
            .save(
                Some(Choice {
                    id: song.id,
                    digest: song.digest,
                    frame: 0,
                }),
                None,
            )
            .unwrap();
        Self {
            index: fs::read(directory.join("music.pnlib")).unwrap(),
            session: fs::read(directory.join("studio.pns")).unwrap(),
            directory,
            library,
            song,
            current: pianino_midi::Project::new(SCORE).unwrap(),
            source,
        }
    }

    fn request(&self) -> selection::Request {
        selection::Request::Saved {
            library: self.library.clone(),
            song: self.song.clone(),
        }
    }

    fn owner(&self, task: reader::Task<Ready>) -> Loading {
        Loading {
            epoch: 1,
            kind: 2,
            task: Some(task),
            pending: Some(Pending {
                epoch: 1,
                before: Guard {
                    project: self.current.snapshot(),
                    editor: None,
                    link: None,
                    assist: None,
                },
                destination: Destination::Library {
                    song: self.song.clone(),
                    accepted: None,
                    performance: false,
                },
            }),
            ..Loading::default()
        }
    }

    fn unchanged(&self) {
        assert_eq!(self.current.bytes(), SCORE);
        assert_eq!(fs::read(&self.song.path).unwrap(), self.source);
        assert_eq!(
            fs::read(self.directory.join("music.pnlib")).unwrap(),
            self.index
        );
        assert_eq!(
            fs::read(self.directory.join("studio.pns")).unwrap(),
            self.session
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn ready(snapshot: selection::Snapshot) -> Ready {
    Ready {
        snapshot,
        prepared: None,
        imported: None,
    }
}

fn finish(owner: &mut Loading) -> (Option<Pending>, Result<Ready, OperationError>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(result) = owner.poll() {
            return result;
        }
        assert!(Instant::now() < deadline, "document owner did not join");
        thread::yield_now();
    }
}

#[test]
fn document_close_retains_busy_owner_and_real_fault_until_join_then_replays_only_ordinary_intent() {
    for outcome in 0..3 {
        for requests in [&[false][..], &[true], &[false, true], &[true, false]] {
            let fixture = Fixture::new(outcome == 1);
            let request = fixture.request();
            let (observed, read) = mpsc::channel();
            let (release, wait) = mpsc::channel();
            let task = reader::Task::spawn_typed(move |cancel| {
                let result = request.read_typed(cancel).map(ready);
                observed.send(result.as_ref().err().cloned()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                assert_ne!(outcome, 2, "held document preparation panic");
                result
            })
            .unwrap();
            let original_fault = read.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(original_fault.is_some(), outcome == 1);
            let mut owner = fixture.owner(task);
            assert_eq!(owner.status(), Some(OPENING));
            for (index, ordinary) in requests.iter().enumerate() {
                // The WM_CLOSE route owns these exact operations: cancellation
                // revokes publication but leaves the update/busy owner alive.
                assert!(owner.request_close(*ordinary));
                assert_eq!(owner.cancel(), index == 0);
                assert!(owner.pending.is_none());
                assert!(owner.active());
                assert_eq!(owner.status(), Some(CANCELLING));
                assert!(!owner.take_window_close(false));
                assert!(owner.poll().is_none());
                assert_eq!((owner.cancelled, owner.installed), (1, 0));
                fixture.unchanged();
            }
            release.send(()).unwrap();
            let (pending, result) = finish(&mut owner);
            assert!(
                pending.is_none(),
                "cancelled document retained a publication route"
            );
            let expected = match outcome {
                0 => OperationError::Cancelled,
                1 => original_fault.unwrap(),
                _ => OperationError::Fault("Подготовка композиции прервалась.".into()),
            };
            assert_eq!(result.err().unwrap(), expected);
            assert_eq!(
                owner.failure_reason,
                if outcome == 2 {
                    Reason::WorkerPanic
                } else {
                    Reason::ReadOrDecode
                }
            );
            assert!(!owner.active());
            assert!(owner.task.is_none());
            // Even a prior user intent cannot post a nested close while the
            // updater owns its synchronous close. It remains available once.
            assert!(!owner.take_window_close(true));
            assert_eq!(owner.take_window_close(false), requests.contains(&true));
            assert!(!owner.take_window_close(false));
            assert!(owner.poll().is_none());
            assert_eq!(owner.installed, 0);
            fixture.unchanged();
        }
    }
}

#[test]
fn document_post_pump_shutdown_joins_the_retained_reader_and_revokes_all_close_intents() {
    for corrupt in [false, true] {
        let fixture = Fixture::new(corrupt);
        let request = fixture.request();
        let (observed, read) = mpsc::channel();
        let (stopped, cancellation) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let task = reader::Task::spawn_typed(move |cancel| {
            let result = request.read_typed(cancel).map(ready);
            observed.send(result.as_ref().err().cloned()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !cancel.load(Ordering::Acquire) {
                assert!(Instant::now() < deadline, "shutdown did not cancel reader");
                thread::yield_now();
            }
            stopped.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            result
        })
        .unwrap();
        let original_fault = read.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut owner = fixture.owner(task);
        assert!(owner.request_close(true));
        let shutdown = thread::spawn(move || {
            let fault = owner.drain();
            assert!(!owner.active());
            assert!(owner.task.is_none() && owner.pending.is_none());
            assert!(!owner.take_window_close(false));
            assert!(owner.drain().is_none(), "shutdown joined twice");
            assert_eq!(owner.installed, 0);
            fault
        });
        cancellation.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            !shutdown.is_finished(),
            "shutdown detached the document reader"
        );
        release.send(()).unwrap();
        assert_eq!(
            shutdown.join().unwrap(),
            Some(original_fault.unwrap_or(OperationError::Cancelled))
        );
        fixture.unchanged();
    }
}

#[test]
fn late_document_fault_is_durable_after_shutdown_but_cancelled_success_is_not_a_failure() {
    use crate::diagnostics::{Kind, Logger, Snapshot, faults};
    for corrupt in [false, true] {
        let fixture = Fixture::new(corrupt);
        let request = fixture.request();
        let (observed, read) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let task = reader::Task::spawn_typed(move |cancel| {
            let result = request.read_typed(cancel).map(ready);
            observed.send(result.is_err()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            result
        })
        .unwrap();
        assert_eq!(read.recv_timeout(Duration::from_secs(5)).unwrap(), corrupt);
        let mut owner = fixture.owner(task);
        let directory = fixture.directory.join("Diagnostics/runtime");
        let mut logger = Logger::start(directory.clone()).unwrap();
        owner.cancel();
        release.send(()).unwrap();
        let result = owner.drain_logged(Some(&mut logger)).unwrap();
        assert_eq!(matches!(result, OperationError::Fault(_)), corrupt);
        assert!(
            owner.drain_logged(Some(&mut logger)).is_none(),
            "shutdown logged the same outcome twice"
        );
        assert!(logger.finish(Kind::Closed, Snapshot::default()));
        let sidecars = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "pnfault"))
            .collect::<Vec<_>>();
        assert_eq!(sidecars.len(), usize::from(corrupt));
        if corrupt {
            let sidecar = &sidecars[0];
            let journal = fs::read(sidecar.with_extension("pndiag")).unwrap();
            let summary = faults::report(&fs::read(sidecar).unwrap(), &[&journal]).unwrap();
            assert_eq!(
                summary.last,
                Some(Fault {
                    operation: Operation::Library,
                    reason: Reason::ReadOrDecode
                })
            );
            assert!(summary.text.contains("failures=1;partial-tail=false"));
        }
        fixture.unchanged();
    }
}

#[test]
fn queued_startup_cancellation_cannot_create_a_reader_or_a_deferred_close() {
    let mut owner = Loading::for_startup();
    assert!(owner.active());
    assert!(!owner.request_close(true));
    assert!(owner.cancel());
    assert!(!owner.active());
    assert!(!owner.cancel());
    assert!(!owner.take_window_close(false));
    assert_eq!(
        (owner.cancelled, owner.installed, owner.terminal),
        (1, 0, 2)
    );
}
