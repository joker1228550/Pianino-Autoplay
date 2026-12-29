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
    fn GetClassNameW(hwnd: Handle, class: *mut u16, capacity: i32) -> i32;
    fn GetWindow(hwnd: Handle, command: u32) -> Handle;
    fn PostMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> i32;
    fn GetKeyboardState(state: *mut u8) -> i32;
    fn SetKeyboardState(state: *const u8) -> i32;
    fn SetWindowsHookExW(
        kind: i32,
        callback: extern "system" fn(i32, usize, isize) -> isize,
        module: Handle,
        thread: u32,
    ) -> Handle;
    fn CallNextHookEx(hook: Handle, code: i32, wp: usize, lp: isize) -> isize;
    fn UnhookWindowsHookEx(hook: Handle) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

thread_local! {
    // WM_KILLFOCUS, WM_CAPTURECHANGED, WM_LBUTTONUP observed at the ABI.
    static OBSERVED: Cell<[usize; 3]> = const { Cell::new([0; 3]) };
    static BORROWED_CANCELS: Cell<[usize; 2]> = const { Cell::new([0; 2]) };
    static DIALOG_OWNER: Cell<Handle> = const { Cell::new(0) };
    // Native dialog HWND and whether posting its own Cancel succeeded.
    static DIALOG_CANCEL: Cell<[usize; 2]> = const { Cell::new([0; 2]) };
}

extern "system" fn dispatch(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _data: usize,
) -> isize {
    if matches!(msg, 0x07 | 0x08 | 0x100 | 0x200..=0x202 | 0x215) {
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
        if matches!(msg, 0x08 | 0x215) && APP.with(|slot| slot.try_borrow_mut().is_err()) {
            let mut counts = BORROWED_CANCELS.get();
            counts[usize::from(msg == 0x215)] += 1;
            BORROWED_CANCELS.set(counts);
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
        BORROWED_CANCELS.set([0; 2]);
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

extern "system" fn cancel_owned_file_dialog(code: i32, wp: usize, lp: isize) -> isize {
    // A thread-local CBT hook observes only this test's activation. It posts
    // Cancel to its own native file dialog; no keyboard or mouse is injected.
    if code == 5 && DIALOG_OWNER.get() != 0 && unsafe { GetWindow(wp, 4) } == DIALOG_OWNER.get() {
        let mut class = [0_u16; 16];
        let count = unsafe { GetClassNameW(wp, class.as_mut_ptr(), class.len() as i32) };
        if count == 6 && class[..6] == [35, 51, 50, 55, 55, 48] {
            DIALOG_CANCEL.set([wp, unsafe { PostMessageW(wp, 0x111, 2, 0) } as usize]);
        }
    }
    unsafe { CallNextHookEx(0, code, wp, lp) }
}

struct CancelFileDialog {
    hook: Handle,
    keyboard: [u8; 256],
}
impl CancelFileDialog {
    fn new(owner: Handle) -> Self {
        DIALOG_OWNER.set(owner);
        DIALOG_CANCEL.set([0; 2]);
        let mut keyboard = [0; 256];
        assert_ne!(unsafe { GetKeyboardState(keyboard.as_mut_ptr()) }, 0);
        let hook =
            unsafe { SetWindowsHookExW(5, cancel_owned_file_dialog, 0, GetCurrentThreadId()) };
        let fixture = Self { hook, keyboard };
        assert_ne!(
            fixture.hook, 0,
            "cannot observe the owned native file dialog"
        );
        // SetKeyboardState is confined to this thread's key-state table. The
        // actual product dispatcher still resolves the supported Ctrl+O binding.
        let mut local = [0; 256];
        local[17] = 0x80;
        assert_ne!(unsafe { SetKeyboardState(local.as_ptr()) }, 0);
        fixture
    }
}
impl Drop for CancelFileDialog {
    fn drop(&mut self) {
        DIALOG_OWNER.set(0);
        unsafe {
            UnhookWindowsHookEx(self.hook);
            SetKeyboardState(self.keyboard.as_ptr());
        }
    }
}

#[test]
#[ignore = "isolated native original/candidate proof for the real Ctrl+O and Cancel route"]
fn native_studio_scrub_cancelled_file_dialog_does_not_replay_late_mouse_up() {
    let host = Host::new();
    let original = APP.with(|slot| {
        let mut slot = slot.borrow_mut();
        let app = slot.as_mut().unwrap();
        // Ctrl+O belongs to the explicitly selectable extended profile. The
        // minimal default profile intentionally enables only F2/F3/F4.
        app.keys = sc::Bindings::extended();
        assert_eq!(
            app.keys.resolve(sc::STUDIO, sc::CTRL + 0x4f),
            Some(sc::FILE)
        );
        assert!(crate::win::document::can_open_drop(app));
        assert!(seek_to(
            host.hwnd,
            app,
            2 * u64::from(pianino_preview::RATE)
        ));
        (
            app.title.clone(),
            app.midi.path.clone(),
            app.book.project.bytes().to_vec(),
            app.book.dirty(),
            app.book.saved,
        )
    });
    let before = host.state().2;
    host.begin();
    eprintln!("PN_STUDIO_SCRUB_FILE_CANCEL_BOUNDARY");
    let cancel = CancelFileDialog::new(host.hwnd);
    unsafe { SendMessageW(host.hwnd, 0x100, 0x4f, 0) };
    drop(cancel);
    let dialog = DIALOG_CANCEL.get();
    assert_ne!(
        dialog[0], 0,
        "Ctrl+O did not open its owned native file dialog"
    );
    assert_eq!(dialog[1], 1, "native file dialog Cancel was not posted");
    let borrowed = BORROWED_CANCELS.get();
    assert!(
        borrowed[0] > 0,
        "native focus loss did not occur under the App borrow"
    );
    let pending = host.state().1.is_some();
    let capture = unsafe { GetCapture() };
    APP.with(|slot| {
        let slot = slot.borrow();
        let app = slot.as_ref().unwrap();
        assert!(app.hud_error.is_none());
        assert_eq!(
            (
                app.title.clone(),
                app.midi.path.clone(),
                app.book.project.bytes().to_vec(),
                app.book.dirty(),
                app.book.saved,
            ),
            original
        );
    });
    host.release_at_end();
    let after = host.state().2;
    eprintln!(
        "PN_STUDIO_SCRUB_FILE_CANCEL_OBSERVED pending={pending} capture={capture} borrowed_focus={} borrowed_capture={} before={} after={}",
        borrowed[0], borrowed[1], before.1, after.1
    );
    assert_eq!(
        after, before,
        "cancelled native file dialog replayed a stale scrub on mouse-up"
    );
    assert!(
        !pending,
        "cancelled native file dialog retained a scrub gesture"
    );
    assert_eq!(unsafe { GetCapture() }, 0);
    eprintln!(
        "PN_STUDIO_SCRUB_FILE_CANCEL_AFTER source=unchanged cue=unchanged dirty=unchanged capture=0"
    );
}
