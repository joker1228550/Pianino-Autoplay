//! The same test can be attached to the pre-fix source: it uses only its
//! existing panel API. Run an isolated copy of the native test executable
//! beside the exact pianino-profile.exe; no musical input is required.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(object: Handle, bytes: i32, value: *mut std::ffi::c_void) -> i32;
}

fn font_object_bytes(font: Handle) -> i32 {
    // LOGFONTW is 92 bytes with four-byte alignment. The native observation
    // proved GetObjectType still reports OBJ_FONT after a successful delete,
    // while GetObjectW stops reading the object and the GDI count drops.
    let mut logfont = [0u32; 23];
    // SAFETY: initialized storage has the exact size and alignment of the
    // LOGFONTW output. A released handle is a supported failure query.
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
        // SAFETY: a standard, hidden owner on this test's private UI thread.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Diagnostic lifetime owner").as_ptr(),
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
        // Also clean the deliberately failing baseline after its assertion.
        // These fallback releases are never counted as a successful drain.
        PANEL.with(|slot| {
            slot.replace(None);
        });
        MODAL_OWNER.set(0);
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[test]
fn native_diagnostic_layout_keeps_live_child_fonts_when_panel_is_borrowed() {
    // This regression needs only real hidden Win32 controls. It neither
    // starts the companion nor depends on a packaged executable or input.
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    std::thread::spawn(|| {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn UnregisterClassW(name: *const u16, module: Handle) -> i32;
        }

        struct Fixture {
            _owner: Owner,
            hwnd: Handle,
            name: Vec<u16>,
            module: Handle,
        }
        impl Drop for Fixture {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.hwnd) };
                drain();
                unsafe { UnregisterClassW(self.name.as_ptr(), self.module) };
            }
        }

        let owner = Owner::new();
        let name = wide("Pianino.Neon.Diagnostics.LayoutLifetimeFixture");
        let module = unsafe { GetModuleHandleW(null()) };
        let class = Class {
            size: size_of::<Class>() as u32,
            style: 3,
            proc,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: 0,
            background: 0,
            menu: null(),
            name: name.as_ptr(),
            small: 0,
        };
        assert_ne!(unsafe { RegisterClassExW(&class) }, 0);
        let hwnd = unsafe {
            CreateWindowExW(
                EX,
                name.as_ptr(),
                wide("Layout lifetime").as_ptr(),
                STYLE,
                0,
                0,
                WIDTH,
                HEIGHT,
                owner.0,
                0,
                module,
                0,
            )
        };
        assert_ne!(hwnd, 0);
        let fixture = Fixture {
            _owner: owner,
            hwnd,
            name,
            module,
        };
        let panel = Panel {
            hwnd,
            owner: fixture._owner.0,
            serial: 1,
            destroy_queued: false,
            font: 0,
            exe: PathBuf::new(),
            ci: true,
            review: Review::default(),
            pending: None,
            closing: false,
            stage: 0,
            manual_status: String::new(),
            last_manual: None,
        };
        IDENTITY.set(Some(panel.identity()));
        PANEL.with(|slot| slot.replace(Some(panel)));
        for control in controls() {
            let child = unsafe {
                CreateWindowExW(
                    0,
                    wide(control.class).as_ptr(),
                    wide(control.text).as_ptr(),
                    0x50000000 | control.style,
                    0,
                    0,
                    0,
                    0,
                    hwnd,
                    control.id,
                    module,
                    0,
                )
            };
            assert_ne!(child, 0);
        }
        layout(hwnd);
        let original = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
        assert_ne!(original, 0);
        assert_eq!(font_object_bytes(original), 92);
        for exclusive in [false, true] {
            PANEL.with(|slot| {
                let shared = (!exclusive).then(|| slot.borrow());
                let mutable = exclusive.then(|| slot.borrow_mut());
                layout(hwnd);
                for control in controls() {
                    assert_eq!(
                        unsafe { SendMessageW(child(hwnd, control.id), 0x31, 0, 0) } as Handle,
                        original,
                        "borrowed panel replaced the live font of control {}",
                        control.id,
                    );
                }
                assert_eq!(font_object_bytes(original), 92);
                drop(mutable);
                drop(shared);
            });
        }
        // The unborrowed path still applies a real replacement and releases
        // the previous font only after every child points at the new owner.
        layout(hwnd);
        let current = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
        assert_ne!(current, original);
        assert_eq!(font_object_bytes(original), 0);
        assert_eq!(font_object_bytes(current), 92);
        for control in controls() {
            assert_eq!(
                unsafe { SendMessageW(child(hwnd, control.id), 0x31, 0, 0) } as Handle,
                current,
            );
        }
        drop(fixture);
        assert_eq!(font_object_bytes(current), 0);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert_eq!(IDENTITY.get(), None);
        assert_eq!(RETIRED.get(), None);
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated native executable requires its exact adjacent pianino-profile.exe"]
fn forced_native_destruction_during_borrow_reaps_worker_font_and_modal_owner() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        open(owner.0, true).unwrap();
        assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
        assert!(!close_guard());
        let exe = std::env::current_exe().unwrap();
        let args = [
            "--exact",
            "win::recognition::command::tests::preparation_timeout_fixture",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ]
        .map(OsString::from);
        let (work, cancel) =
            recognition::command::spawn(exe, args.to_vec(), Duration::from_secs(20)).unwrap();
        let joined = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&joined);
        let work = std::thread::spawn(move || {
            let result = work.join().expect("owned supervisor must not panic");
            observed.store(true, Ordering::Release);
            result
        });
        let (hwnd, font, serial) = PANEL.with(|slot| {
            let mut slot = slot.borrow_mut();
            let panel = slot.as_mut().unwrap();
            panel.pending = Some(Pending {
                action: Action::Preview,
                selection: Selection {
                    profile: std::env::temp_dir(),
                    output: std::env::temp_dir().join("unused-diagnostic-lifetime-output"),
                    attempt: None,
                    recognition: None,
                },
                revision: panel.review.revision(),
                work,
                cancel,
            });
            (panel.hwnd, panel.font, panel.serial)
        });
        assert_ne!(font, 0);
        assert_eq!(font_object_bytes(font), 92);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!joined.load(Ordering::Acquire));
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            assert!(held.as_ref().unwrap().pending.is_some());
            // A real WM_NCDESTROY reenters the native procedure while its
            // ordinary command/update borrow is still alive.
            assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
            assert!(held.as_ref().unwrap().pending.is_some());
            assert!(!joined.load(Ordering::Acquire));
            assert_eq!(font_object_bytes(font), 92);
            assert!(!close_guard());
        });
        let started = Instant::now();
        close_all();
        assert!(
            PANEL.with(|slot| slot.borrow().is_none()),
            "destroyed diagnostic panel must be reaped after its borrow ends"
        );
        assert!(
            joined.load(Ordering::Acquire),
            "owned worker was not joined"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(font_object_bytes(font), 0, "owned font leaked");
        assert_eq!(MODAL_OWNER.get(), 0);
        assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
        assert!(close_guard());

        open(owner.0, true).unwrap();
        let (next_hwnd, next_serial) = PANEL.with(|slot| {
            let slot = slot.borrow();
            let panel = slot.as_ref().unwrap();
            (panel.hwnd, panel.serial)
        });
        assert_ne!(next_serial, serial);
        // Even when a native HWND is recycled, a previous queued Close is
        // not authorized to destroy the new panel generation.
        destroy_queued(next_hwnd, serial);
        assert_ne!(unsafe { IsWindow(next_hwnd) }, 0);
        assert_eq!(MODAL_OWNER.get(), owner.0);
        close_all();
        assert_eq!(unsafe { IsWindow(next_hwnd) }, 0);
        assert!(close_guard());
    })
    .join()
    .unwrap();
}
