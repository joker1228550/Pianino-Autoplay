//! Identical native regressions can be attached to the preceding production
//! source. No model, network, audio or child process is opened. The executable
//! needs its exact pianino-profile.exe beside it for companion admission.
use super::*;
use std::{sync::mpsc, time::Instant};

#[link(name = "user32")]
unsafe extern "system" {
    fn PeekMessageW(message: *mut Msg, hwnd: Handle, first: u32, last: u32, remove: u32) -> i32;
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
                wide("Model manager lifetime owner").as_ptr(),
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
    open(
        owner,
        ModelHistory::default(),
        ModelHistory::default(),
        None,
        true,
    )
    .unwrap();
    assert_eq!(unsafe { IsWindowEnabled(owner) }, 0);
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert!(panel.pending.is_none());
        (panel.hwnd, panel.font)
    })
}

pub(super) fn deferred() -> (Pending, mpsc::Sender<()>, PathBuf) {
    // A relative executable is rejected before Process creates any handles.
    // Retain the actual production cancellation token for the deferred work.
    let (rejected, cancel) = recognition::command::spawn(
        PathBuf::from("relative-fixture-must-not-start.exe"),
        Vec::new(),
        Duration::ZERO,
    )
    .unwrap();
    assert!(rejected.join().unwrap().is_err());
    assert!(!cancel.requested());
    let root = std::env::temp_dir().join(format!(
        "pianino-model-lifetime-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let (release, blocked) = mpsc::channel();
    let work = std::thread::spawn(move || {
        blocked
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| "Deferred model fixture was not released.".to_owned())?;
        // This deliberately late reply must never become a selected model.
        Ok("late fixture result".into())
    });
    (
        Pending {
            action: Action::Install,
            root: root.clone(),
            work,
            cancel,
            cancel_folder: Some(CancelFolder(root.clone())),
            archive_preview: false,
            expected: None,
            expected_offer: None,
            transfer: None,
        },
        release,
        root,
    )
}

fn pump_once() {
    // Both the hosted Studio and standalone recognition loop call this
    // outside native dispatch. There are no native messages in this fixture.
    assert!(!dialog_message(&mut Msg::default()));
}

fn finish_retired(
    owner: Handle,
    owner_live: bool,
    font: Handle,
    root: PathBuf,
    release: mpsc::Sender<()>,
) {
    let started = Instant::now();
    pump_once();
    assert!(started.elapsed() < Duration::from_secs(1));
    PANEL.with(|slot| {
        let held = slot.borrow();
        let panel = held.as_ref().expect("pending model worker was detached");
        let pending = panel.pending.as_ref().unwrap();
        assert!(pending.cancel.requested());
        assert!(!pending.work.is_finished());
        assert!(panel.history.active().is_none());
        assert!(panel.saved.active().is_none());
    });
    assert!(!close_guard());
    if owner_live {
        assert_eq!(unsafe { IsWindowEnabled(owner) }, 0);
    } else {
        assert_eq!(unsafe { IsWindow(owner) }, 0);
    }
    assert_eq!(font_bytes(font), 92);
    assert_eq!(std::fs::read(root.join("cancel")).unwrap(), b"cancel\n");
    assert!(
        open(
            owner,
            ModelHistory::default(),
            ModelHistory::default(),
            None,
            true
        )
        .is_err()
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let mut message = Msg::default();
        if unsafe { PeekMessageW(&mut message, 0, 0x113, 0x113, 1) } != 0 && message.hwnd == 0 {
            assert!(dialog_message(&mut message));
            eprintln!("PN_MODEL_LIFETIME_THREAD_TIMER_OBSERVED");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "retired worker received no thread timer"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        pump_once();
        if PANEL.with(|slot| slot.borrow().is_none()) {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(!root.exists());
    assert_eq!(font_bytes(font), 0);
    assert!(close_guard());
    let replacement_owner = (!owner_live).then(Owner::new);
    let live_owner = replacement_owner.as_ref().map_or(owner, |owner| owner.0);
    assert_ne!(unsafe { IsWindowEnabled(live_owner) }, 0);
    let (next, next_font) = opened(live_owner);
    assert_ne!(unsafe { IsWindow(next) }, 0);
    assert_eq!(font_bytes(next_font), 92);
    close_all();
    assert_eq!(unsafe { IsWindow(next) }, 0);
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_destroy_during_model_update_retains_worker_until_callback_returns() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        assert_ne!(font, 0);
        assert_eq!(font_bytes(font), 92);
        let (pending, release, root) = deferred();
        PANEL.with(|slot| {
            let mut held = slot.borrow_mut();
            let panel = held.as_mut().unwrap();
            panel.pending = Some(pending);
            let started = Instant::now();
            eprintln!("PN_MODEL_LIFETIME_DESTROY_BOUNDARY");
            assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
            assert!(started.elapsed() < Duration::from_secs(1));
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
            assert!(!panel.pending.as_ref().unwrap().cancel.requested());
            assert_eq!(font_bytes(font), 92);
            assert!(root.is_dir());
            assert!(!root.join("cancel").exists());
        });
        finish_retired(owner.0, true, font, root, release);
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_forced_model_close_keeps_cancel_folder_until_worker_finishes() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        let (pending, release, root) = deferred();
        PANEL.with(|slot| slot.borrow_mut().as_mut().unwrap().pending = Some(pending));
        eprintln!("PN_MODEL_LIFETIME_PENDING_BOUNDARY");
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
        assert!(
            PANEL.with(|slot| slot.borrow().as_ref().is_some_and(|p| p.pending.is_some())),
            "pending model worker was detached during native destruction"
        );
        assert!(root.is_dir(), "live model control folder was deleted");
        assert_ne!(unsafe { DestroyWindow(owner.0) }, 0);
        assert_eq!(unsafe { IsWindow(owner.0) }, 0);
        finish_retired(owner.0, false, font, root, release);
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_model_layout_during_update_preserves_live_font() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            eprintln!("PN_MODEL_LIFETIME_LAYOUT_BOUNDARY");
            layout(hwnd);
            assert_eq!(held.as_ref().unwrap().font, font);
            assert_eq!(font_bytes(font), 92);
        });
        layout(hwnd);
        let current = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
        assert_eq!(font_bytes(current), 92);
        close_all();
        assert_eq!(font_bytes(current), 0);
    })
    .join()
    .unwrap();
}
