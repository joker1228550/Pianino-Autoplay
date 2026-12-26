//! Real hidden-owner regressions. Each ignored test runs in its own native
//! test process; it requires no publisher, network, installation or music.
//! The first regression also compiles against the original C5 updates.rs.
use super::*;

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
                wide("Owned update settings regression").as_ptr(),
                0x00cf0000,
                0,
                0,
                600,
                500,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        Self(hwnd)
    }

    fn open(&self) -> (Handle, Handle) {
        open(
            self.0,
            true,
            TextScale::Normal,
            Activity::Idle,
            OwnerState::Absent,
        )
        .unwrap();
        assert_eq!(unsafe { IsWindowEnabled(self.0) }, 0);
        PANEL.with(|slot| {
            let slot = slot.borrow();
            let panel = slot.as_ref().unwrap();
            (panel.hwnd, panel.font)
        })
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        close_all();
        unsafe { DestroyWindow(self.0) };
    }
}

#[test]
#[ignore = "isolated native UI executable, no update channel or musical input"]
fn forced_update_destruction_retains_font_until_callback_and_retires_consent() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = owner.open();
        assert_ne!(font, 0);
        assert_eq!(font_bytes(font), 92);
        PANEL.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .unwrap()
                .queue(OwnerAction::ShowManager)
        });
        let request = take_owner_request().unwrap();
        assert!(owner_request_current(request));
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            assert_eq!(held.as_ref().unwrap().hwnd, hwnd);
            // This is actual native destruction, not a fabricated lifecycle
            // message. The pre-fix C5 procedure panics across the FFI boundary.
            assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
            assert_eq!(font_bytes(font), 92);
            assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
            assert!(held.as_ref().unwrap().request.is_some());
            assert!(!owner_request_current(request));
        });
        close_all();
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert_eq!(font_bytes(font), 0, "retired page font was not released");
        assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
        assert!(!owner_request_current(request));

        let (next, next_font) = owner.open();
        finish_owner_request(request, "stale response must not reach the new page");
        assert!(take_owner_request().is_none());
        assert!(!owner_request_current(request));
        assert_eq!(font_bytes(next_font), 92);
        PANEL.with(|slot| {
            let slot = slot.borrow();
            let panel = slot.as_ref().unwrap();
            assert_eq!(panel.hwnd, next);
            assert!(!panel.state.notice().contains("stale response"));
        });
        close_all();
        assert_eq!(font_bytes(next_font), 0);
        assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated native UI executable, no update channel or musical input"]
fn update_layout_and_deferred_close_survive_native_callback_reentry() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        for iteration in 0..8 {
            let (hwnd, font) = owner.open();
            let identity = IDENTITY.get().unwrap();
            PANEL.with(|slot| {
                let held = slot.borrow_mut();
                // A settings callback may synchronously receive another DPI
                // notification or a shutdown request before it returns.
                unsafe { SendMessageW(hwnd, 0x2e0, 96, 0) };
                assert_eq!(LAYOUT_PENDING.get(), Some(identity));
                assert_eq!(held.as_ref().unwrap().font, font);
            });
            drain();
            let first_replacement = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
            assert_eq!(font_bytes(font), 0);
            assert_eq!(font_bytes(first_replacement), 92);
            assert!(LAYOUT_PENDING.get().is_none());
            PANEL.with(|slot| {
                let shared = slot.borrow();
                unsafe { SendMessageW(hwnd, 0x2e0, 96, 0) };
                drain();
                assert_eq!(LAYOUT_PENDING.get(), Some(identity));
                assert_eq!(shared.as_ref().unwrap().font, first_replacement);
                assert_eq!(font_bytes(first_replacement), 92);
            });
            drain();
            let font = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
            assert_eq!(font_bytes(first_replacement), 0);
            assert_eq!(font_bytes(font), 92);
            assert!(LAYOUT_PENDING.get().is_none());
            PANEL.with(|slot| {
                let held = slot.borrow_mut();
                close_all();
                assert_ne!(unsafe { IsWindow(hwnd) }, 0);
                assert_eq!(font_bytes(font), 92);
                assert_eq!(held.as_ref().unwrap().hwnd, hwnd);
                assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
            });
            close_all();
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
            assert_eq!(font_bytes(font), 0);
            assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);

            let (next, next_font) = owner.open();
            assert_ne!(IDENTITY.get().unwrap().serial, identity.serial);
            destroy_queued(identity);
            assert_ne!(unsafe { IsWindow(next) }, 0);
            assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
            layout(next, owner.0, TextScale::Larger);
            let replacement = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
            assert_eq!(font_bytes(next_font), 0);
            assert_eq!(font_bytes(replacement), 92);
            unsafe { SendMessageW(next, 0x111, CANCEL, 0) };
            assert_ne!(
                unsafe { IsWindow(next) },
                0,
                "close was not deferred: {iteration}"
            );
            assert!(!accepts(next));
            close_all();
            assert_eq!(font_bytes(replacement), 0);
            assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
            assert!(PANEL.with(|slot| slot.borrow().is_none()));
        }
    })
    .join()
    .unwrap();
}
