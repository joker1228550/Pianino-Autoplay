//! Native message deferral and failed standalone construction ownership.
use super::lifetime_tests::{Owner, font_bytes, opened};
use super::*;

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(object: Handle, bytes: i32, value: *mut std::ffi::c_void) -> i32;
}

fn font_height(font: Handle) -> i32 {
    let mut value = [0i32; 23];
    assert_eq!(
        unsafe {
            GetObjectW(
                font,
                std::mem::size_of_val(&value) as i32,
                value.as_mut_ptr().cast(),
            )
        },
        92
    );
    value[0]
}

#[test]
#[ignore = "isolated native invocation requires exact adjacent pianino-profile.exe"]
fn native_recognition_borrowed_dpi_retries_latest_layout_on_outer_pump() {
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    struct PreviewReset;
    impl Drop for PreviewReset {
        fn drop(&mut self) {
            PREVIEW_DPI.set(None);
        }
    }
    let _preview = PreviewReset;
    eprintln!("PN_RECOGNITION_DEFERRED_DPI");
    PANEL.with(|slot| {
        let held = slot.borrow_mut();
        for dpi in [120, 144] {
            PREVIEW_DPI.set(Some(dpi));
            let rect = Rect {
                l: 0,
                t: 0,
                r: 1400,
                b: 1000,
            };
            unsafe {
                SendMessageW(
                    hwnd,
                    0x2e0,
                    (dpi | dpi << 16) as usize,
                    (&rect as *const Rect) as isize,
                )
            };
            assert_eq!(held.as_ref().unwrap().font, font);
            assert_eq!(font_bytes(font), 92);
        }
    });
    // A real outer-pump entry must complete the latest request on its own.
    assert!(!translate(&mut Msg::default()));
    let current = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
    assert_eq!(font_bytes(font), 0);
    assert_eq!(font_height(current), -21);
    let mut rect = Rect::default();
    assert_ne!(unsafe { GetWindowRect(item(hwnd, ROOT), &mut rect) }, 0);
    assert_eq!([rect.r - rect.l, rect.b - rect.t], [735, 39]);
    close_all();
    assert_eq!(font_bytes(current), 0);
    assert!(PENDING_LAYOUT.get().is_none());
}

#[test]
#[ignore = "isolated native invocation requires exact adjacent pianino-profile.exe"]
fn native_recognition_failed_standalone_open_joins_installed_pending() {
    let joined = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&joined);
    let mut font = 0;
    let started = Instant::now();
    eprintln!("PN_RECOGNITION_FAILED_OPEN_JOIN");
    let error = launch_with(|| {
        let hwnd = create_window(&[], 0, true)?;
        let args = [
            "--exact",
            "win::recognition::command::tests::preparation_timeout_fixture",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ]
        .map(OsString::from)
        .to_vec();
        let (work, cancel) = command::spawn(
            std::env::current_exe().map_err(|e| e.to_string())?,
            args,
            Duration::from_secs(30),
        )?;
        let work = thread::spawn(move || {
            let result = work.join().map_err(|_| "pending worker panicked")?;
            observed.store(true, Ordering::Release);
            result
        });
        PANEL.with(|slot| {
            let mut slot = slot.borrow_mut();
            let panel = slot.as_mut().unwrap();
            font = panel.font;
            panel.pending = Some(Pending {
                task: Task::List,
                work,
                cancel: Some(cancel),
            });
        });
        // Emulate an observed native construction failure after the real
        // panel has installed its resources and actual command owner.
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
        Err("fixture opening failed after worker installation".into())
    })
    .unwrap_err();
    let joined_at_return = joined.load(Ordering::Acquire);
    let retained_at_return = PANEL.with(|slot| slot.borrow().is_some());
    // Also clean up when run against a regressing implementation.
    close_all();
    assert_eq!(error, "fixture opening failed after worker installation");
    assert!(
        joined_at_return,
        "launch returned before its pending owner joined"
    );
    assert!(!retained_at_return);
    assert!(IDENTITY.get().is_none());
    assert!(RETIRED.get().is_none());
    assert_eq!(REAP_TIMER.get(), 0);
    assert_eq!(font_bytes(font), 0);
    assert!(started.elapsed() < Duration::from_secs(5));
}
