//! Real HWND/control callbacks over an empty detached recognition panel. No
//! companion, inference model, network, recording or audio endpoint is used.
use super::*;

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindow(hwnd: Handle) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(object: Handle, bytes: i32, value: *mut std::ffi::c_void) -> i32;
}
type Subclass = extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: Handle, proc: Subclass, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(hwnd: Handle, proc: Subclass, id: usize) -> i32;
    fn DefSubclassProc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
}

thread_local! {
    static CLASS_READY: Cell<bool> = const { Cell::new(false) };
    // old font, new font, DestroyWindow result, old/new font bytes in callback.
    static OBSERVED: Cell<[usize; 5]> = const { Cell::new([0; 5]) };
}

fn font_bytes(font: Handle) -> usize {
    let mut logfont = [0u32; 23];
    unsafe { GetObjectW(font, 92, logfont.as_mut_ptr().cast()).max(0) as usize }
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
        outer();
        unsafe { DestroyWindow(self.0) };
    }
}

fn opened(owner: Handle) -> (Handle, Handle) {
    let class = wide("Pianino.CI.Recognition.Lifetime");
    let module = unsafe { GetModuleHandleW(null()) };
    if !CLASS_READY.get() {
        let window_class = Class {
            size: size_of::<Class>() as u32,
            style: 3,
            proc,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: unsafe { LoadCursorW(0, 32512) },
            background: 0,
            menu: null(),
            name: class.as_ptr(),
            small: 0,
        };
        assert_ne!(unsafe { RegisterClassExW(&window_class) }, 0);
        CLASS_READY.set(true);
    }
    let hwnd = native_window(owner, module, &class, &wide("Recognition lifetime"));
    assert_ne!(hwnd, 0);
    let panel = Panel {
        hwnd,
        owner,
        ci: true,
        exe: std::env::temp_dir().join("absent-recognition-lifetime-helper.exe"),
        root: None,
        engine: None,
        rows: Vec::new(),
        fresh: false,
        pending: None,
        worker: None,
        progress: None,
        font: 0,
        needs_refresh: false,
        proposal: None,
        verified: None,
        checked_cache: None,
        last_poll: Instant::now(),
        options: Options::default(),
        listening: None,
        audition_epoch: 0,
        model_history: pianino_neon::model_package::ModelHistory::default(),
        model_store: None,
        model_snapshot: None,
    };
    PANEL.with(|slot| assert!(slot.replace(Some(panel)).is_none()));
    lifetime::adopt(hwnd, owner);
    for control in controls() {
        assert_ne!(
            unsafe {
                CreateWindowExW(
                    0,
                    wide(control.class).as_ptr(),
                    wide(control.label).as_ptr(),
                    BASE | control.style,
                    0,
                    0,
                    10,
                    10,
                    hwnd,
                    control.id,
                    module,
                    0,
                )
            },
            0
        );
    }
    layout(hwnd, 96);
    let font = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
    assert_eq!(font_bytes(font), 92);
    assert_ne!(unsafe { IsWindowEnabled(owner) }, 0);
    (hwnd, font)
}

fn outer() {
    assert!(!translate(&mut Msg::default()));
}

extern "system" fn destroy_during_text(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0xc {
        let mut observed = OBSERVED.get();
        observed[2] = unsafe { DestroyWindow(panel) } as usize;
        observed[3] = font_bytes(observed[0]);
        OBSERVED.set(observed);
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_text, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native C38/candidate before/after process"]
fn native_recognition_destroy_during_update_reaps_after_borrow() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    put(hwnd, 201, "before native update");
    OBSERVED.set([font, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(item(hwnd, 201), destroy_during_text, 0x504e5231, hwnd) },
        0
    );
    eprintln!("PN_RECOGNITION_UPDATE_DESTROY_BOUNDARY");
    PANEL.with(|slot| slot.borrow_mut().as_mut().unwrap().update(hwnd));
    let observed = OBSERVED.get();
    assert_eq!(observed[2], 1);
    assert_eq!(observed[3], 92, "font released inside recognition callback");
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert!(PANEL.with(|slot| slot.borrow().is_some()));
    outer();
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    let (next, next_font) = opened(owner.0);
    unsafe { SendMessageW(next, 0x10, 0, 0) };
    outer();
    assert_eq!(unsafe { IsWindow(next) }, 0);
    assert_eq!(font_bytes(next_font), 0);
    eprintln!("PN_RECOGNITION_UPDATE_REAP font=0 reopen=1");
}

extern "system" fn destroy_during_font(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0x30 {
        let mut observed = OBSERVED.get();
        observed[1] = wp;
        observed[2] = unsafe { DestroyWindow(panel) } as usize;
        observed[3] = font_bytes(observed[0]);
        observed[4] = font_bytes(wp);
        OBSERVED.set(observed);
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_font, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native C38/candidate before/after process"]
fn native_recognition_destroy_during_layout_retains_both_fonts() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, old_font) = opened(owner.0);
    OBSERVED.set([old_font, 0, 0, 0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(item(hwnd, ROOT), destroy_during_font, 0x504e5232, hwnd) },
        0
    );
    eprintln!("PN_RECOGNITION_LAYOUT_DESTROY_BOUNDARY");
    layout(hwnd, 120);
    let observed = OBSERVED.get();
    assert_eq!(observed[2], 1);
    assert_ne!(observed[1], 0);
    assert_ne!(observed[1], old_font);
    assert_eq!(
        observed[3], 92,
        "recognition old font released inside layout"
    );
    assert_eq!(
        observed[4], 92,
        "recognition new font released inside layout"
    );
    assert_eq!(font_bytes(observed[1]), 0);
    assert_eq!(font_bytes(old_font), 92);
    outer();
    assert_eq!(font_bytes(old_font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    eprintln!("PN_RECOGNITION_LAYOUT_REAP old_font=0 new_font=0");
}

#[test]
#[ignore = "isolated native C38/candidate before/after process"]
fn native_recognition_close_intent_survives_borrowed_panel() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    eprintln!("PN_RECOGNITION_CLOSE_BORROW_BOUNDARY");
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
        assert!(held.is_some());
        assert_ne!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(font_bytes(font), 92);
    });
    outer();
    assert_eq!(
        unsafe { IsWindow(hwnd) },
        0,
        "recognition close intent was lost"
    );
    assert_eq!(font_bytes(font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    // A deferred request still follows the ordinary busy guard. Finishing
    // the pending command cannot replay a close the guard already refused.
    let (busy, busy_font) = opened(owner.0);
    let (release, wait) = std::sync::mpsc::channel();
    PANEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        slot.as_mut().unwrap().pending = Some(Pending {
            task: Task::List,
            work: std::thread::spawn(move || {
                wait.recv_timeout(Duration::from_secs(5))
                    .map(|()| String::new())
                    .map_err(|error| error.to_string())
            }),
            cancel: None,
        });
        unsafe { SendMessageW(busy, 0x10, 0, 0) };
    });
    outer();
    assert_ne!(unsafe { IsWindow(busy) }, 0);
    assert!(
        field_text(busy, STATUS)
            .unwrap()
            .to_string_lossy()
            .contains("Дождитесь команды")
    );
    release.send(()).unwrap();
    let pending = PANEL.with(|slot| slot.borrow_mut().as_mut().unwrap().pending.take().unwrap());
    assert!(pending.work.join().unwrap().is_ok());
    outer();
    assert_ne!(
        unsafe { IsWindow(busy) },
        0,
        "busy refusal replayed close after completion"
    );
    unsafe { SendMessageW(busy, 0x10, 0, 0) };
    outer();
    assert_eq!(unsafe { IsWindow(busy) }, 0);
    assert_eq!(font_bytes(busy_font), 0);
    eprintln!("PN_RECOGNITION_CLOSE_RETAINED window=0 font=0 busy_guard=1");
}

#[test]
#[ignore = "isolated native C38/candidate before/after process"]
fn native_recognition_close_all_survives_borrowed_panel() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    eprintln!("PN_RECOGNITION_CLOSE_ALL_BORROW_BOUNDARY");
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        close_all();
        assert!(held.is_some());
        assert_ne!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(font_bytes(font), 92);
    });
    outer();
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(font_bytes(font), 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    eprintln!("PN_RECOGNITION_CLOSE_ALL_RETAINED window=0 font=0");
}

#[test]
#[ignore = "isolated native C38/candidate before/after process"]
fn native_recognition_audition_intents_survive_borrowed_panel() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, _font) = opened(owner.0);
    let mut player = crate::runtime::idle_player_fixture();
    player.rehearse = true;
    player.action(0);
    assert_eq!(player.read().0, Phase::CountIn);
    PANEL.with(|slot| {
        slot.borrow_mut().as_mut().unwrap().listening = Some(Listening {
            root: std::env::temp_dir(),
            job: Job {
                id: "a".repeat(32),
                attempt: Some(1),
                phase: protocol::Phase::Ready,
            },
            verified: VerifiedResult {
                digest: "1".repeat(64),
                outcome: None,
                studio: protocol::StudioResult::Original,
                settings: None,
            },
            player,
        });
    });
    eprintln!("PN_RECOGNITION_AUDITION_BORROW_BOUNDARY");
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        pause_audition(owner.0);
        assert!(held.is_some());
    });
    outer();
    PANEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        let panel = slot.as_mut().unwrap();
        let listening = panel.listening.as_mut().unwrap();
        assert_eq!(
            listening.player.read().0,
            Phase::CountPaused,
            "recognition pause intent was lost"
        );
        listening.player.action(1);
        assert_eq!(listening.player.read().0, Phase::CountIn);
        stop_audition(owner.0);
        pause_audition(owner.0);
        assert_eq!(panel.audition_epoch, 0);
    });
    outer();
    PANEL.with(|slot| {
        let panel = slot.borrow();
        let panel = panel.as_ref().unwrap();
        assert_eq!(panel.audition_epoch, 1, "recognition stop epoch was lost");
        assert_eq!(
            panel.listening.as_ref().unwrap().player.read().0,
            Phase::Stopped
        );
    });
    // The actual native Stop button uses the same retained intent even when
    // a synchronous callback still owns the recognition state.
    PANEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        let panel = slot.as_mut().unwrap();
        panel.listening.as_mut().unwrap().player.action(0);
        panel.update(hwnd);
        assert_ne!(unsafe { IsWindowEnabled(item(hwnd, STOP_LISTEN)) }, 0);
        unsafe { SendMessageW(item(hwnd, STOP_LISTEN), 0xf5, 0, 0) };
        assert_eq!(panel.audition_epoch, 1);
    });
    outer();
    PANEL.with(|slot| {
        let panel = slot.borrow();
        let panel = panel.as_ref().unwrap();
        assert_eq!(panel.audition_epoch, 2);
        assert_eq!(
            panel.listening.as_ref().unwrap().player.read().0,
            Phase::Stopped
        );
    });
    close_all();
    outer();
    let (next, _) = opened(owner.0);
    outer();
    PANEL.with(|slot| {
        let panel = slot.borrow();
        let panel = panel.as_ref().unwrap();
        assert_eq!(panel.hwnd, next);
        assert_eq!(panel.audition_epoch, 0);
        assert!(panel.listening.is_none());
    });
    eprintln!("PN_RECOGNITION_AUDITION_RETAINED pause=1 stop=2 next_epoch=0");
}

#[test]
#[ignore = "isolated native C38/candidate before/after process"]
fn native_recognition_handoff_survives_borrowed_receiver() {
    let _serial = NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, _) = opened(owner.0);
    let (training, chart, player, _run) = crate::training::final_close_tests::active(None, false);
    let mut app = crate::win::source::history_owner_tests::app(
        training,
        chart,
        player,
        std::env::temp_dir().join("recognition-lifetime-no-file.mid"),
    );
    let original_title = app.title.clone();
    let root = std::env::temp_dir().join("recognition-lifetime-no-queue");
    HANDOFF.with(|slot| {
        assert!(
            slot.replace(Some(Transfer {
                owner: owner.0,
                window: hwnd,
                root: root.clone(),
                job: Job {
                    id: "a".repeat(32),
                    attempt: Some(1),
                    phase: protocol::Phase::Ready,
                },
                verified: VerifiedResult {
                    digest: "1".repeat(64),
                    outcome: None,
                    studio: protocol::StudioResult::Original,
                    settings: None,
                },
                path: root.join("absent.mid"),
                digest: [0; 32],
                audition: false,
                epoch: 7,
            }))
            .is_none()
        );
    });
    eprintln!("PN_RECOGNITION_HANDOFF_BORROW_BOUNDARY");
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        receive(owner.0, &mut app);
        assert!(held.is_some());
        HANDOFF.with(|slot| {
            let slot = slot.borrow();
            let transfer = slot
                .as_ref()
                .expect("recognition accepted handoff was lost");
            assert_eq!(transfer.owner, owner.0);
            assert_eq!(transfer.window, hwnd);
            assert_eq!(transfer.root, root);
            assert_eq!(transfer.epoch, 7);
        });
    });
    outer();
    // Retention is not permission to import an obsolete result. The empty
    // queue does not match this receipt, so ordinary revalidation consumes
    // and refuses it without opening its path or changing the Studio source.
    receive(owner.0, &mut app);
    assert!(HANDOFF.with(|slot| slot.borrow().is_none()));
    assert_eq!(app.title, original_title);
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert!(panel.pending.is_none() && panel.worker.is_none() && panel.listening.is_none());
    });
    eprintln!("PN_RECOGNITION_HANDOFF_RETAINED pending=1 stale_refused=1 source_unchanged=1");
}
