//! Run each native regression in an isolated process on original and fixed code.
use super::*;
use std::time::{Duration, Instant};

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
                wide("Help lifetime owner").as_ptr(),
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
    open(owner, true, sc::Bindings::default(), 100, true).unwrap();
    let hwnd = PANEL.with(|s| s.borrow().as_ref().unwrap().hwnd);
    let deadline = Instant::now() + Duration::from_secs(5);
    while PANEL.with(|s| s.borrow().as_ref().unwrap().pending.is_some()) {
        assert!(
            Instant::now() < deadline,
            "help preference reader did not finish"
        );
        poll(hwnd);
        std::thread::yield_now();
    }
    PANEL.with(|s| {
        let s = s.borrow();
        let p = s.as_ref().unwrap();
        assert_eq!(p.owner, owner);
        assert_eq!(unsafe { IsWindowEnabled(owner) }, 0);
        assert_eq!(font_bytes(p.font), 92);
        (hwnd, p.font)
    })
}

thread_local! {
    static CALLBACK: Cell<[usize; 4]> = const { Cell::new([0; 4]) };
    static RESTORE_CLOSE: Cell<bool> = const { Cell::new(false) };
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
        let before = CALLBACK.get();
        let destroyed = unsafe { DestroyWindow(panel) };
        drain();
        CALLBACK.set([
            destroyed as usize,
            unsafe { IsWindowEnabled(before[1]) } as usize,
            font_bytes(before[2]) as usize,
            1,
        ]);
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_text, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_help_destroy_during_update_keeps_owner_until_reap() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    CALLBACK.set([0, owner.0, font, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, CONTENT), destroy_during_text, 0x504e4844, hwnd) },
        0
    );
    eprintln!("PN_HELP_UPDATE_DESTROY_BOUNDARY");
    PANEL.with(|s| s.borrow_mut().as_mut().unwrap().update(true));
    assert_eq!(CALLBACK.get(), [1, 0, 92, 1]);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert!(PANEL.with(|s| s.borrow().is_some()));
    drain();
    assert!(PANEL.with(|s| s.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_HELP_UPDATE_REAP font=0 owner_enabled=1");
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
        let before = CALLBACK.get();
        let destroyed = unsafe { DestroyWindow(panel) };
        drain();
        CALLBACK.set([
            wp,
            destroyed as usize,
            unsafe { IsWindowEnabled(before[2]) } as usize,
            1,
        ]);
        return 0;
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, destroy_during_font, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

extern "system" fn close_during_font(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0x30 {
        CALLBACK.set([wp, 0, 0, 1]);
        unsafe { SendMessageW(panel, 0x10, 0, 0) };
    }
    if msg == 0x82 {
        unsafe { RemoveWindowSubclass(hwnd, close_during_font, id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_help_destroy_during_layout_releases_new_font() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, old_font) = opened(owner.0);
    PANEL.with(|s| s.borrow_mut().as_mut().unwrap().dpi = 0);
    CALLBACK.set([0, 0, owner.0, 0]);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, FIRST), destroy_during_font, 0x504e4846, hwnd) },
        0
    );
    eprintln!("PN_HELP_LAYOUT_DESTROY_BOUNDARY");
    layout(hwnd);
    let observed = CALLBACK.get();
    assert_ne!(observed[0], 0);
    assert_ne!(observed[0], old_font);
    assert_eq!(observed[1], 1);
    assert_eq!(observed[3], 1);
    assert_eq!(font_bytes(observed[0]), 0, "PN_HELP_UNADOPTED_FONT_LEAK");
    assert_eq!(observed[2], 0, "owner restored inside layout");
    assert_eq!(font_bytes(old_font), 92);
    drain();
    assert_eq!(font_bytes(old_font), 0);
    assert!(PANEL.with(|s| s.borrow().is_none()));
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_HELP_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1");

    let (next, previous_font) = opened(owner.0);
    PANEL.with(|s| s.borrow_mut().as_mut().unwrap().dpi = 0);
    assert_ne!(
        unsafe { SetWindowSubclass(child(next, FIRST), close_during_font, 0x504e4843, next) },
        0
    );
    layout(next);
    let current = CALLBACK.get()[0];
    assert_ne!(current, previous_font);
    assert_eq!(font_bytes(current), 92);
    assert_eq!(font_bytes(previous_font), 0);
    assert_ne!(unsafe { IsWindow(next) }, 0);
    assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
    drain();
    assert_eq!(unsafe { IsWindow(next) }, 0);
    assert_eq!(font_bytes(current), 0);
    eprintln!("PN_HELP_LAYOUT_DEFERRED_CLOSE font_retained_until_destroy=1");
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_help_close_during_borrow_is_retained_by_outer_pump() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    eprintln!("PN_HELP_BORROW_CLOSE_BOUNDARY");
    PANEL.with(|s| {
        let held = s.borrow_mut();
        unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
        drain();
        assert_ne!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(font_bytes(font), 92);
        assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
        assert!(held.is_some());
    });
    drain();
    assert_eq!(unsafe { IsWindow(hwnd) }, 0, "PN_HELP_CLOSE_REQUEST_LOST");
    assert!(PANEL.with(|s| s.borrow().is_none()));
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    eprintln!("PN_HELP_BORROW_CLOSE_REAP font=0 owner_enabled=1");
}

extern "system" fn size_during_text(
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    panel: usize,
) -> isize {
    if msg == 0xc {
        // One nested resize while the read-only update owns its shared borrow.
        unsafe {
            RemoveWindowSubclass(hwnd, size_during_text, id);
            SendMessageW(panel, 0x05, 0, 0);
        }
        CALLBACK.set([1, 0, 0, 0]);
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_help_nested_shared_update_keeps_assigned_font_owned() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    PANEL.with(|s| s.borrow_mut().as_mut().unwrap().dpi = 0);
    assert_ne!(
        unsafe { SetWindowSubclass(child(hwnd, CONTENT), size_during_text, 0x504e4853, hwnd) },
        0
    );
    eprintln!("PN_HELP_SHARED_RESIZE_BOUNDARY");
    PANEL.with(|s| s.borrow().as_ref().unwrap().update(true));
    assert_eq!(CALLBACK.get()[0], 1);
    assert_eq!(font_bytes(font), 92, "PN_HELP_SHARED_FONT_RELEASED");
    let assigned = unsafe { SendMessageW(child(hwnd, CONTENT), 0x31, 0, 0) } as usize;
    assert_eq!(assigned, font);
    close_all();
    assert_eq!(font_bytes(font), 0);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    eprintln!("PN_HELP_SHARED_RESIZE_REAP font=0 owner_enabled=1");
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PeekMessageW(msg: *mut Msg, hwnd: Handle, low: u32, high: u32, remove: u32) -> i32;
}
extern "system" fn guarded_owner_proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == 0x0a && wp != 0 && RESTORE_CLOSE.replace(false) {
        unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
    }
    if msg == 0x10 && !close_guard(hwnd) {
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

#[test]
#[ignore = "isolated native before/after process"]
fn native_help_owner_close_during_borrow_reaches_owner_after_reap() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let name = wide("Pianino.Help.Test.OwnerClose");
    let definition = Class {
        size: size_of::<Class>() as u32,
        style: 0,
        proc: guarded_owner_proc,
        cls: 0,
        extra: 0,
        module: unsafe { GetModuleHandleW(null()) },
        icon: 0,
        cursor: 0,
        background: 0,
        menu: null(),
        name: name.as_ptr(),
        small: 0,
    };
    assert_ne!(unsafe { RegisterClassExW(&definition) }, 0);
    let owner = Owner(unsafe {
        CreateWindowExW(
            0,
            name.as_ptr(),
            wide("Owner close").as_ptr(),
            0x00cf0000,
            0,
            0,
            400,
            300,
            0,
            0,
            definition.module,
            0,
        )
    });
    assert_ne!(owner.0, 0);
    let (hwnd, font) = opened(owner.0);
    eprintln!("PN_HELP_OWNER_CLOSE_BOUNDARY");
    PANEL.with(|s| {
        let held = s.borrow_mut();
        unsafe { SendMessageW(owner.0, 0x10, 0, 0) };
        drain();
        assert!(held.is_some());
        assert_ne!(unsafe { IsWindow(hwnd) }, 0);
        assert_ne!(unsafe { IsWindow(owner.0) }, 0);
        assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
    });
    drain();
    assert_eq!(
        unsafe { IsWindow(hwnd) },
        0,
        "PN_HELP_OWNER_CLOSE_REQUEST_LOST"
    );
    assert_eq!(font_bytes(font), 0);
    assert!(PANEL.with(|s| s.borrow().is_none()));
    let mut message = Msg::default();
    assert_ne!(
        unsafe { PeekMessageW(&mut message, owner.0, 0x10, 0x10, 1) },
        0
    );
    assert_eq!(message.hwnd, owner.0);
    assert_eq!(message.msg, 0x10);
    unsafe { DispatchMessageW(&message) };
    assert_eq!(unsafe { IsWindow(owner.0) }, 0);
    eprintln!("PN_HELP_OWNER_CLOSE_REAP font=0 owner_close_delivered=1");
}

#[test]
#[ignore = "isolated native accepted I/O and close regression"]
fn native_help_pending_save_finishes_before_deferred_close() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let path = std::env::temp_dir().join(format!(
        "pianino-help-close-save-{}.json",
        std::process::id()
    ));
    assert!(!path.exists(), "owned temporary save path already exists");
    let snapshot = Store::new(path.clone()).load().unwrap();
    let output = path.clone();
    let (release, accepted) = std::sync::mpsc::channel();
    PANEL.with(|s| {
        s.borrow_mut()
            .as_mut()
            .unwrap()
            .begin(2, move || {
                accepted
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|e| e.to_string())?;
                Store::new(output)
                    .save(
                        Settings {
                            show_start_hints: false,
                        },
                        &snapshot,
                    )
                    .map(Completed::Saved)
                    .map_err(str::to_owned)
            })
            .unwrap();
    });
    unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
    drain();
    assert_ne!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(font_bytes(font), 92);
    assert_eq!(unsafe { IsWindowEnabled(owner.0) }, 0);
    assert!(!path.exists());
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while PANEL.with(|s| s.borrow().as_ref().unwrap().pending.is_some()) {
        assert!(Instant::now() < deadline);
        poll(hwnd);
        std::thread::yield_now();
    }
    assert!(
        !Store::new(path.clone())
            .load()
            .unwrap()
            .settings
            .show_start_hints
    );
    drain();
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindowEnabled(owner.0) }, 0);
    std::fs::remove_file(&path).unwrap();
    eprintln!("PN_HELP_PENDING_SAVE_CLOSE accepted_save=1 font=0 owner_enabled=1");
}

#[test]
#[ignore = "isolated native owner restore and reentrant close regression"]
fn native_help_owner_close_during_enable_is_delivered_after_restore() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let name = wide("Pianino.Help.Test.OwnerRestore");
    let definition = Class {
        size: size_of::<Class>() as u32,
        style: 0,
        proc: guarded_owner_proc,
        cls: 0,
        extra: 0,
        module: unsafe { GetModuleHandleW(null()) },
        icon: 0,
        cursor: 0,
        background: 0,
        menu: null(),
        name: name.as_ptr(),
        small: 0,
    };
    assert_ne!(unsafe { RegisterClassExW(&definition) }, 0);
    let owner = Owner(unsafe {
        CreateWindowExW(
            0,
            name.as_ptr(),
            wide("Owner restore").as_ptr(),
            0x00cf0000,
            0,
            0,
            400,
            300,
            0,
            0,
            definition.module,
            0,
        )
    });
    assert_ne!(owner.0, 0);
    let (hwnd, font) = opened(owner.0);
    RESTORE_CLOSE.set(true);
    unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
    drain();
    assert!(
        !RESTORE_CLOSE.get(),
        "native WM_ENABLE restore callback was not reached"
    );
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(font_bytes(font), 0);
    assert_ne!(unsafe { IsWindow(owner.0) }, 0);
    let mut message = Msg::default();
    assert_ne!(
        unsafe { PeekMessageW(&mut message, owner.0, 0x10, 0x10, 1) },
        0
    );
    assert_eq!(message.hwnd, owner.0);
    unsafe { DispatchMessageW(&message) };
    assert_eq!(unsafe { IsWindow(owner.0) }, 0);
    eprintln!("PN_HELP_OWNER_RESTORE_CLOSE font=0 owner_close_delivered=1");
}

#[test]
#[ignore = "isolated native queued Stop priority regression"]
fn native_help_deferred_diagnostics_preserves_queued_stop() {
    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = Owner::new();
    let (hwnd, font) = opened(owner.0);
    let key = PANEL.with(|s| s.borrow().as_ref().unwrap().bindings.0[2]);
    assert_ne!(key, 0);
    assert!(
        key <= 255,
        "owned proof needs the ordinary unmodified Stop shortcut"
    );
    let content = child(hwnd, CONTENT);
    assert_ne!(
        unsafe { PostMessageW(content, 0x100, usize::from(key), 0) },
        0
    );
    let mut message = Msg::default();
    assert_ne!(
        unsafe { PeekMessageW(&mut message, content, 0x100, 0x100, 1) },
        0
    );
    assert!(dialog_message(&mut message));
    assert!(matches!(INTENT.get(), Some((id, Intent::Stop)) if id == owner.0));
    // Before the owner consumes ACTION, a normal native command requests
    // navigation. The later deferred close must not overwrite that Stop.
    unsafe { SendMessageW(hwnd, 0x111, DIAGNOSTICS, 0) };
    drain();
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(font_bytes(font), 0);
    assert!(matches!(INTENT.take(), Some((id, Intent::Stop)) if id == owner.0));
    assert!(INTENT.take().is_none());
    assert_ne!(
        unsafe { PeekMessageW(&mut message, owner.0, ACTION, ACTION, 1) },
        0
    );
    assert_eq!(message.hwnd, owner.0);
    assert_eq!(
        unsafe { PeekMessageW(&mut message, owner.0, ACTION, ACTION, 1) },
        0
    );
    eprintln!("PN_HELP_STOP_PRIORITY queued_stop=1 diagnostics_discarded=1 owner_message=1");
}
