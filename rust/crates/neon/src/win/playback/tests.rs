//! Actual native focus/capture transitions through the studio window route.
//! An idle fixture player never starts a worker or opens an audio endpoint.
use super::*;
use crate::win::modal_lifetime_test_support::{
    DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass,
};
use std::cell::Cell;

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn GetCapture() -> Handle;
    fn GetFocus() -> Handle;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn SetActiveWindow(hwnd: Handle) -> Handle;
}

thread_local! {
    // WM_KILLFOCUS, WM_CAPTURECHANGED, WM_LBUTTONUP observed at the ABI.
    static OBSERVED: Cell<[usize; 3]> = const { Cell::new([0; 3]) };
}

extern "system" fn dispatch(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _data: usize,
) -> isize {
    if matches!(msg, 0x07 | 0x08 | 0x200..=0x202 | 0x215) {
        if let Some(index) = match msg {
            0x08 => Some(0),
            0x215 => Some(1),
            0x202 => Some(2),
            _ => None,
        } {
            let mut counts = OBSERVED.get();
            counts[index] += 1;
            OBSERVED.set(counts);
        }
        return crate::win::window_proc(hwnd, msg, wp, lp);
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, dispatch, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

struct Host {
    hwnd: Handle,
    child: Handle,
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Host {
    fn new() -> Self {
        let guard = crate::win::NATIVE_HWND_TEST_GUARD
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Studio scrub focus fixture").as_ptr(),
                0x00cf0000,
                40,
                40,
                1100,
                800,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        let child = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Owned focus destination").as_ptr(),
                0x50000000,
                0,
                0,
                20,
                20,
                hwnd,
                10,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(child, 0);
        let mut app = crate::win::modal_lifetime_test_support::app();
        // Match the detached ten-second player. No new Player is constructed.
        app.duration = 10 * u64::from(pianino_preview::RATE);
        assert!(seek_visible(&app));
        APP.with(|slot| assert!(slot.replace(Some(app)).is_none()));
        OBSERVED.set([0; 3]);
        assert_ne!(
            unsafe { SetWindowSubclass(hwnd, dispatch, 0x504e5343, 0) },
            0
        );
        unsafe {
            ShowWindow(hwnd, 4);
            SetActiveWindow(hwnd);
        }
        let host = Self {
            hwnd,
            child,
            _guard: guard,
        };
        host.focus();
        host
    }

    fn focus(&self) {
        unsafe { SetFocus(self.hwnd) };
        assert_eq!(unsafe { GetFocus() }, self.hwnd);
    }

    fn begin(&self) {
        let point = APP.with(|slot| {
            let slot = slot.borrow();
            let app = slot.as_ref().unwrap();
            let layout = crate::win::app_layout(self.hwnd, app);
            let mut client = Rect::default();
            unsafe { GetClientRect(self.hwnd, &mut client) };
            let x = client.r / 2;
            let y = (0..client.b)
                .find(|&y| layout.scrub_at(x, y, app.duration, false).is_some())
                .expect("the actual studio layout must expose its seek bar");
            ((y << 16) | x) as isize
        });
        unsafe { SendMessageW(self.hwnd, 0x201, 1, point) };
        assert_eq!(unsafe { GetCapture() }, self.hwnd);
        assert!(self.state().1.is_some());
    }

    fn state(&self) -> (bool, Option<u64>, (Phase, u64)) {
        APP.with(|slot| {
            let slot = slot.borrow();
            let app = slot.as_ref().unwrap();
            (app.focused, app.scrub_frame, app.player.read())
        })
    }

    fn release_at_end(&self) {
        let mut client = Rect::default();
        unsafe {
            GetClientRect(self.hwnd, &mut client);
            // Captured dragging clamps an out-of-client pointer to the end.
            SendMessageW(self.hwnd, 0x202, 0, (client.r + 100) as isize);
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        APP.with(|slot| slot.replace(None));
        crate::win::accessibility::shutdown();
        unsafe {
            if [self.hwnd, self.child].contains(&GetCapture()) {
                ReleaseCapture();
            }
            KillTimer(self.hwnd, 1);
            DestroyWindow(self.hwnd);
        }
    }
}

#[test]
#[ignore = "isolated native baseline/candidate before/after process"]
fn native_studio_scrub_focus_loss_releases_capture_without_seeking() {
    let host = Host::new();
    let before = host.state().2;
    host.begin();
    eprintln!("PN_STUDIO_SCRUB_FOCUS_BOUNDARY");
    unsafe { SetFocus(host.child) };
    assert_eq!(unsafe { GetFocus() }, host.child);
    assert_eq!(host.state(), (false, None, before));
    assert_eq!(OBSERVED.get()[0], 1, "native focus callback did not route");
    assert_eq!(
        unsafe { GetCapture() },
        0,
        "studio scrub retained mouse capture after focus loss"
    );
    assert_eq!(OBSERVED.get()[1], 1, "native capture release did not occur");
    host.release_at_end();
    assert_eq!(host.state().2, before, "cancelled mouse-up changed the cue");
    assert_eq!(unsafe { GetCapture() }, 0);

    host.focus();
    host.begin();
    host.release_at_end();
    assert_eq!(host.state().1, None);
    assert_eq!(
        host.state().2,
        (Phase::Ready, 10 * u64::from(pianino_preview::RATE) - 1)
    );
    assert_eq!(unsafe { GetCapture() }, 0);
    assert_eq!(OBSERVED.get()[2], 2);
    eprintln!("PN_STUDIO_SCRUB_FOCUS_RELEASED capture=0 stale_up=ignored next_seek=1");
}

#[test]
#[ignore = "isolated native baseline/candidate before/after process"]
fn native_studio_scrub_capture_transfer_preserves_new_owner() {
    let host = Host::new();
    eprintln!("PN_STUDIO_SCRUB_TRANSFER_BOUNDARY");
    for borrowed in [false, true] {
        host.focus();
        let before = host.state().2;
        host.begin();
        if borrowed {
            APP.with(|slot| {
                let _borrow = slot.borrow_mut();
                unsafe { SetCapture(host.child) };
            });
        } else {
            unsafe { SetCapture(host.child) };
        }
        assert_eq!(unsafe { GetCapture() }, host.child);
        assert_eq!(host.state().1.is_some(), borrowed);
        unsafe { SetFocus(host.child) };
        assert_eq!(host.state(), (false, None, before));
        assert_eq!(unsafe { GetCapture() }, host.child);
        host.release_at_end();
        assert_eq!(host.state().2, before);
        assert_eq!(unsafe { GetCapture() }, host.child);
        unsafe { ReleaseCapture() };
    }
    assert_eq!(OBSERVED.get()[0], 2);
    assert_eq!(OBSERVED.get()[1], 2);
    eprintln!("PN_STUDIO_SCRUB_TRANSFER_PRESERVED normal=1 borrowed_callback=1 stale_up=ignored");
}
