//! Actual hidden Windows controls, the same tests on the old and new source.
//! No capture, musical input or model is opened. The native test executable
//! must have its exact pianino-profile.exe beside it for companion admission.
use super::*;
use std::time::Instant;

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
                wide("Audio diagnostic lifetime owner").as_ptr(),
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
    open_panel(owner, true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let pending = PANEL.with(|slot| {
            let mut slot = slot.borrow_mut();
            let panel = slot.as_mut().unwrap();
            panel.poll();
            panel.pending.is_some()
        });
        if !pending {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    PANEL.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().unwrap();
        assert!(panel.endpoints.is_empty());
        (panel.hwnd, panel.font)
    })
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_destroy_during_audio_update_reaps_only_after_callback() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        assert_ne!(font, 0);
        assert_eq!(font_bytes(font), 92);
        let (task, release) = work::Task::deferred();
        let control = task.control.clone();
        PANEL.with(|slot| {
            let mut held = slot.borrow_mut();
            let panel = held.as_mut().unwrap();
            panel.pending = Some(Pending {
                task,
                revision: panel.revision,
                purpose: Purpose::Inspect,
            });
            let started = Instant::now();
            eprintln!("PN_AUDIO_LIFETIME_DESTROY_BOUNDARY");
            assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
            assert!(started.elapsed() < Duration::from_secs(1));
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
            assert!(panel.pending.is_some());
            assert_eq!(control.signal(), Signal::Continue);
            assert_eq!(font_bytes(font), 92);
        });
        release.send(Ok(work::Ready::Devices(Vec::new()))).unwrap();
        close_all();
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
        assert_eq!(control.signal(), Signal::Cancel);
        assert_eq!(font_bytes(font), 0);
        let (next, next_font) = opened(owner.0);
        assert_ne!(unsafe { IsWindow(next) }, 0);
        assert_eq!(font_bytes(next_font), 92);
        close_all();
        assert_eq!(unsafe { IsWindow(next) }, 0);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "isolated native executable requires exact adjacent pianino-profile.exe"]
fn native_audio_layout_during_update_does_not_reborrow_or_replace_font() {
    std::thread::spawn(|| {
        let owner = Owner::new();
        let (hwnd, font) = opened(owner.0);
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            eprintln!("PN_AUDIO_LIFETIME_LAYOUT_BOUNDARY");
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
