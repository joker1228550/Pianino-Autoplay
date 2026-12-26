//! Native queue lifecycle checks without any model or audio input. The
//! hidden-window tests require the exact adjacent pianino-profile.exe for
//! normal companion admission. The child-process test runs this test binary.
use super::*;
use std::{io::Write, sync::mpsc};

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindow(hwnd: Handle) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(object: Handle, bytes: i32, value: *mut std::ffi::c_void) -> i32;
}

fn font_bytes(font: Handle) -> i32 {
    let mut logfont = [0u32; 23];
    unsafe {
        GetObjectW(
            font,
            std::mem::size_of_val(&logfont) as i32,
            logfont.as_mut_ptr().cast(),
        )
    }
}

struct Owner(Handle);
impl Owner {
    fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Recognition lifetime owner").as_ptr(),
                0x00cf0000,
                0,
                0,
                400,
                300,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        Self(hwnd)
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        close_all();
        unsafe { DestroyWindow(self.0) };
    }
}

fn opened(owner: Handle) -> (Handle, Handle) {
    let hwnd = create_window(&[], owner, true).unwrap();
    unsafe { ShowWindow(hwnd, 0) };
    PANEL.with(|slot| {
        let panel = slot.borrow();
        let panel = panel.as_ref().unwrap();
        assert_eq!(panel.hwnd, hwnd);
        assert!(panel.pending.is_none());
        assert!(panel.worker.is_none());
        (hwnd, panel.font)
    })
}

fn deferred_pending() -> (Pending, mpsc::Sender<()>) {
    let (release, blocked) = mpsc::channel();
    let (started, ready) = mpsc::channel();
    let (work, cancel) = command::spawn_operation("queue-lifetime-fixture", move |_| {
        started.send(()).unwrap();
        blocked
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| "Deferred queue fixture was not released.".to_owned())?;
        Err("Late queue command failure retained".into())
    })
    .unwrap();
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    (
        Pending {
            task: Task::Export,
            work,
            cancel: Some(cancel),
        },
        release,
    )
}

fn settle() {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        drain();
        if PANEL.with(|slot| slot.borrow().is_none()) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "retired queue owner was not reaped"
        );
        thread::yield_now();
    }
    assert!(RETIRED.get().is_none());
    assert_eq!(REAP_TIMER.get(), 0);
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_recognition_destroy_during_update_retains_pending_until_completion() {
    thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        assert_eq!(font_bytes(font), 92);
        let (pending, release) = deferred_pending();
        PANEL.with(|slot| {
            let mut held = slot.borrow_mut();
            let panel = held.as_mut().unwrap();
            panel.pending = Some(pending);
            eprintln!("PN_RECOGNITION_LIFETIME_DESTROY_BOUNDARY");
            let started = Instant::now();
            assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
            assert!(started.elapsed() < Duration::from_secs(1));
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
            assert!(
                !panel
                    .pending
                    .as_ref()
                    .unwrap()
                    .cancel
                    .as_ref()
                    .unwrap()
                    .requested()
            );
            assert_eq!(font_bytes(font), 92);
            drain(); // Must not reborrow this callback or free its resources.
            assert!(panel.pending.is_some());
        });
        let started = Instant::now();
        drain();
        assert!(started.elapsed() < Duration::from_secs(1));
        PANEL.with(|slot| {
            let held = slot.borrow();
            let panel = held.as_ref().expect("live command was detached");
            let pending = panel.pending.as_ref().unwrap();
            assert!(pending.cancel.as_ref().unwrap().requested());
            assert!(!pending.work.is_finished());
        });
        assert!(!close_guard(owner.0));
        assert!(create_window(&[], owner.0, true).is_err());
        assert_eq!(font_bytes(font), 92);
        assert_ne!(REAP_TIMER.get(), 0);
        release.send(()).unwrap();
        settle();
        assert_eq!(font_bytes(font), 0);
        let (next, _) = opened(owner.0);
        let notice = field_text(next, STATUS)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            notice.contains("Late queue command failure retained"),
            "{notice}"
        );
        assert!(PANEL.with(|slot| slot.borrow().as_ref().unwrap().verified.is_none()));
        close_all();
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_recognition_forced_close_retains_worker_and_terminal_failure() {
    thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        let (pending, release_pending) = deferred_pending();
        let (release, blocked) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let work = thread::spawn(move || {
            blocked.recv_timeout(Duration::from_secs(8)).unwrap();
            assert!(stop.load(Ordering::Acquire));
            Err("Late inference failure retained".into())
        });
        PANEL.with(|slot| {
            let mut held = slot.borrow_mut();
            let panel = held.as_mut().unwrap();
            panel.pending = Some(pending);
            panel.worker = Some(Worker {
                job: Job {
                    id: "a".repeat(32),
                    attempt: Some(1),
                    phase: protocol::Phase::Running,
                },
                work,
                progress: Arc::new(Mutex::new(Progress::for_worker(
                    Engine::BasicPitch,
                    Action::Run,
                ))),
                cancel: Arc::clone(&cancel),
            });
        });
        eprintln!("PN_RECOGNITION_LIFETIME_WORKER_BOUNDARY");
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
        assert_ne!(unsafe { DestroyWindow(owner.0) }, 0);
        let started = Instant::now();
        drain();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(cancel.load(Ordering::Acquire));
        assert!(PANEL.with(|slot| slot.borrow().as_ref().unwrap().worker.is_some()));
        assert_eq!(font_bytes(font), 92);
        release_pending.send(()).unwrap();
        release.send(()).unwrap();
        settle();
        assert_eq!(font_bytes(font), 0);
        assert!(CLOSED_WORK.with(|slot| {
            slot.borrow()
                .as_ref()
                .unwrap()
                .contains("Late inference failure retained")
        }));
        assert!(CLOSED_WORK.with(|slot| {
            slot.borrow()
                .as_ref()
                .unwrap()
                .contains("Late queue command failure retained")
        }));
        let next_owner = Owner::new();
        let (next, _) = opened(next_owner.0);
        assert_ne!(unsafe { IsWindow(next) }, 0);
        close_all();
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_recognition_layout_during_update_preserves_live_font() {
    thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            eprintln!("PN_RECOGNITION_LIFETIME_LAYOUT_BOUNDARY");
            layout(hwnd, 144);
            assert_eq!(held.as_ref().unwrap().font, font);
            assert_eq!(font_bytes(font), 92);
        });
        layout(hwnd, 96);
        let current = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
        assert_eq!(font_bytes(current), 92);
        close_all();
        assert_eq!(font_bytes(current), 0);
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "child fixture selected only by native_recognition_owner_cancel_reaps_actual_process"]
fn queue_owned_process_fixture() {
    println!("\nstage=inference;done=1;total=2");
    std::io::stdout().flush().unwrap();
    thread::sleep(Duration::from_secs(30));
}

#[test]
fn native_recognition_owner_cancel_reaps_actual_process() {
    let args = [
        "--exact",
        "win::recognition::lifetime_tests::queue_owned_process_fixture",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ]
    .map(OsString::from)
    .to_vec();
    let worker = spawn_worker(
        std::env::current_exe().unwrap(),
        args,
        Job {
            id: "b".repeat(32),
            attempt: Some(1),
            phase: protocol::Phase::Running,
        },
        Engine::BasicPitch,
        Action::Run,
    )
    .unwrap();
    struct CancelOnDrop(Arc<AtomicBool>);
    impl Drop for CancelOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let _cancel_on_unwind = CancelOnDrop(Arc::clone(&worker.cancel));
    let deadline = Instant::now() + Duration::from_secs(10);
    while worker.progress.lock().unwrap().done != 1 {
        assert!(
            !worker.work.is_finished(),
            "child exited before its ready line"
        );
        assert!(
            Instant::now() < deadline,
            "child did not reach its ready line"
        );
        thread::sleep(Duration::from_millis(5));
    }
    eprintln!("PN_RECOGNITION_LIFETIME_PROCESS_BOUNDARY");
    worker.cancel.store(true, Ordering::Release);
    let started = Instant::now();
    while !worker.work.is_finished() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "owned process or pipe reader remained live"
        );
        thread::sleep(Duration::from_millis(5));
    }
    let failure = worker.work.join().unwrap().unwrap_err();
    assert!(failure.contains("процесс остановлен"), "{failure}");
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_recognition_shutdown_after_quit_joins_pending_and_process() {
    thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        let (started, ready) = mpsc::channel();
        let completed = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&completed);
        let (work, cancel) = command::spawn_operation("queue-shutdown-fixture", move |stop| {
            started.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !stop.load(Ordering::Acquire) {
                assert!(
                    Instant::now() < deadline,
                    "shutdown failed to cancel pending command"
                );
                thread::sleep(Duration::from_millis(5));
            }
            observed.store(true, Ordering::Release);
            Err("Shutdown command failure retained".into())
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        let args = [
            "--exact",
            "win::recognition::lifetime_tests::queue_owned_process_fixture",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ]
        .map(OsString::from)
        .to_vec();
        let worker = spawn_worker(
            std::env::current_exe().unwrap(),
            args,
            Job {
                id: "c".repeat(32),
                attempt: Some(1),
                phase: protocol::Phase::Running,
            },
            Engine::BasicPitch,
            Action::Run,
        )
        .unwrap();
        let stopped = Arc::clone(&worker.cancel);
        let progress = Arc::clone(&worker.progress);
        PANEL.with(|slot| {
            let mut held = slot.borrow_mut();
            let panel = held.as_mut().unwrap();
            panel.pending = Some(Pending {
                task: Task::Export,
                work,
                cancel: Some(cancel),
            });
            panel.worker = Some(worker);
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while progress.lock().unwrap().done != 1 {
            assert!(
                Instant::now() < deadline,
                "child did not reach its ready line"
            );
            thread::sleep(Duration::from_millis(5));
        }
        eprintln!("PN_RECOGNITION_LIFETIME_QUIT_BOUNDARY");
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
        assert_ne!(unsafe { DestroyWindow(owner.0) }, 0);
        // Reproduce the main-owner edge: WM_QUIT ends the pump before the
        // retired queue's next cancellation/join timer can be dispatched.
        unsafe { PostQuitMessage(0) };
        let mut message = Msg::default();
        loop {
            let status = unsafe { GetMessageW(&mut message, 0, 0, 0) };
            assert!(status >= 0);
            if status == 0 {
                break;
            }
            // Deliberately do not run a retirement timer after WM_DESTROY.
        }
        assert!(!completed.load(Ordering::Acquire));
        assert!(!stopped.load(Ordering::Acquire));
        assert_eq!(font_bytes(font), 92);
        let start = Instant::now();
        shutdown();
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(completed.load(Ordering::Acquire));
        assert!(stopped.load(Ordering::Acquire));
        assert_eq!(Arc::strong_count(&completed), 1);
        assert_eq!(Arc::strong_count(&stopped), 1);
        assert_eq!(Arc::strong_count(&progress), 1);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert!(RETIRED.get().is_none());
        assert!(IDENTITY.get().is_none());
        assert_eq!(REAP_TIMER.get(), 0);
        assert_eq!(font_bytes(font), 0);
        CLOSED_WORK.with(|slot| {
            let held = slot.borrow();
            let result = held.as_ref().unwrap();
            assert!(
                result.contains("Shutdown command failure retained"),
                "{result}"
            );
            assert!(result.contains("процесс остановлен"), "{result}");
        });
    })
    .join()
    .unwrap();
}
