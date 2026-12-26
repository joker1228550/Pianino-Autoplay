//! Real owned HWNDs and process jobs. No model, recording or device is opened.
//! Window tests run in separate native invocations with the exact adjacent
//! pianino-profile.exe; a failed callback cannot poison a later scenario.
use super::*;
use std::sync::mpsc;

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

pub(super) fn font_bytes(font: Handle) -> i32 {
    let mut value = [0u32; 23];
    unsafe {
        GetObjectW(
            font,
            std::mem::size_of_val(&value) as i32,
            value.as_mut_ptr().cast(),
        )
    }
}

pub(super) struct Owner(pub(super) Handle);
impl Owner {
    pub(super) fn new() -> Self {
        let hwnd = native_window(
            0,
            unsafe { GetModuleHandleW(null()) },
            &wide("STATIC"),
            &wide("Recognition lifetime owner"),
        );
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

pub(super) fn opened(owner: Handle) -> (Handle, Handle) {
    let hwnd = create_window(&[], owner, true).unwrap();
    unsafe { ShowWindow(hwnd, 0) };
    let font = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
    assert_ne!(font, 0);
    assert_eq!(font_bytes(font), 92);
    (hwnd, font)
}

fn deferred() -> (Pending, mpsc::Sender<()>) {
    let (rejected, cancel) = command::spawn(
        PathBuf::from("relative-fixture-must-not-start.exe"),
        Vec::new(),
        Duration::ZERO,
    )
    .unwrap();
    assert!(rejected.join().unwrap().is_err());
    let (release, held) = mpsc::channel();
    let work = thread::spawn(move || {
        held.recv_timeout(Duration::from_secs(8))
            .map_err(|e| e.to_string())?;
        Ok("late completion must not populate a new queue".into())
    });
    (
        Pending {
            task: Task::List,
            work,
            cancel: Some(cancel),
        },
        release,
    )
}

#[test]
#[ignore = "isolated native invocation requires exact adjacent pianino-profile.exe"]
fn native_recognition_destroy_during_update_retains_pending_and_font_until_join() {
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let (pending, release) = deferred();
    PANEL.with(|slot| {
        let mut held = slot.borrow_mut();
        let panel = held.as_mut().unwrap();
        panel.pending = Some(pending);
        let started = Instant::now();
        eprintln!("PN_RECOGNITION_DESTROY_DURING_UPDATE");
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert!(panel.pending.is_some());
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
    });
    let started = Instant::now();
    assert!(!translate(&mut Msg::default()));
    assert!(started.elapsed() < Duration::from_secs(1));
    PANEL.with(|slot| {
        let held = slot.borrow();
        let pending = held.as_ref().unwrap().pending.as_ref().unwrap();
        assert!(pending.cancel.as_ref().unwrap().requested());
        assert!(!pending.work.is_finished());
    });
    assert!(!close_guard(owner.0));
    assert!(create_window(&[], owner.0, true).is_err());
    assert_eq!(font_bytes(font), 92);
    release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    while PANEL.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|p| !p.pending.as_ref().unwrap().work.is_finished())
    }) {
        assert!(Instant::now() < until);
        thread::yield_now();
    }
    assert!(!translate(&mut Msg::default()));
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    assert!(HANDOFF.with(|slot| slot.borrow().is_none()));
    let (next, next_font) = opened(owner.0);
    assert_ne!(unsafe { IsWindow(next) }, 0);
    close_all();
    assert_eq!(font_bytes(next_font), 0);
}

#[test]
#[ignore = "isolated native invocation requires exact adjacent pianino-profile.exe"]
fn native_recognition_layout_during_borrow_keeps_font_and_repeated_close_releases_it() {
    let owner = Owner::new();
    for _ in 0..8 {
        let (hwnd, font) = opened(owner.0);
        PANEL.with(|slot| {
            let held = slot.borrow_mut();
            eprintln!("PN_RECOGNITION_LAYOUT_DURING_UPDATE");
            layout(hwnd, 96);
            assert_eq!(held.as_ref().unwrap().font, font);
            assert_eq!(font_bytes(font), 92);
        });
        layout(hwnd, 120);
        let current = PANEL.with(|slot| slot.borrow().as_ref().unwrap().font);
        assert_eq!(font_bytes(font), 0);
        assert_eq!(font_bytes(current), 92);
        close_all();
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(font_bytes(current), 0);
        assert!(PANEL.with(|slot| slot.borrow().is_none()));
    }
}

thread_local! {
    static OBSERVED_FONT: Cell<Handle> = const { Cell::new(0) };
}

extern "system" fn destroy_on_font(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    parent: usize,
) -> isize {
    if msg == 0x30 {
        OBSERVED_FONT.set(wp as Handle);
        unsafe {
            RemoveWindowSubclass(hwnd, destroy_on_font, id);
            DestroyWindow(parent as Handle);
        }
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native invocation requires exact adjacent pianino-profile.exe"]
fn native_recognition_destroy_during_font_adoption_releases_unadopted_font() {
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let child = item(hwnd, controls()[0].id);
    assert_ne!(
        unsafe { SetWindowSubclass(child, destroy_on_font, 1, hwnd) },
        0
    );
    eprintln!("PN_RECOGNITION_DESTROY_DURING_FONT_ADOPTION");
    layout(hwnd, 120);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    let unadopted = OBSERVED_FONT.get();
    assert_ne!(unadopted, 0);
    assert_ne!(unadopted, font);
    assert_eq!(font_bytes(unadopted), 0);
    assert!(!translate(&mut Msg::default()));
    assert!(PANEL.with(|slot| slot.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
}
