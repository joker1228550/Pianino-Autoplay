//! Real STA/UIA tickets cannot carry overwrite consent into a new revision.
use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use workspace::export::{self, Control};

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut std::ffi::c_void, flags: u32) -> i32;
    fn CoUninitialize();
}
#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}
struct Owner(Handle);
impl Owner {
    fn new() -> Self {
        assert!(unsafe { CoInitializeEx(null_mut(), 2) } >= 0);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("D02 replacement UIA").as_ptr(),
                0x00cf0000,
                0,
                0,
                900,
                600,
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
        closing(self.0);
        shutdown();
        unsafe {
            DestroyWindow(self.0);
            CoUninitialize();
        }
    }
}
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let path = std::env::temp_dir().join(format!(
            "pianino-replace-uia-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ticket(prefix: &str) -> Ticket {
    RUNTIME.with(|slot| {
        let runtime = slot.borrow();
        let runtime = runtime.as_ref().expect("STA provider attached");
        // Use the same Published scene as the provider. attach/publish move
        // these nodes out of runtime.frame while retaining its commands.
        let state = runtime.bridge.lock();
        let node = state
            .scene()
            .nodes
            .iter()
            .find(|node| node.id.starts_with(prefix))
            .unwrap_or_else(|| panic!("published replacement control missing: {prefix}"));
        state
            .ticket(&node.id)
            .expect("live published replacement ticket")
    })
}
fn command(hwnd: Handle, app: &mut App, ticket: Ticket, operation: actions::Operation) -> i32 {
    execute_request(
        hwnd,
        app,
        Request {
            ticket,
            operation,
            announced: false,
        },
    )
}
fn invoke(hwnd: Handle, app: &mut App, prefix: &str) {
    assert_eq!(
        command(hwnd, app, ticket(prefix), actions::Operation::Invoke),
        ffi::OK
    );
    publish(hwnd, initial_frame(hwnd, app));
}
fn wait(hwnd: Handle, app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while export::busy(app) {
        export::poll_completed(hwnd, app);
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    publish(hwnd, initial_frame(hwnd, app));
    assert!(!app.workspace.export.as_ref().unwrap().error);
}
fn preview(hwnd: Handle, app: &mut App) {
    invoke(hwnd, app, "export.replace.select:");
    invoke(hwnd, app, "export.preview:");
    wait(hwnd, app);
}

#[test]
#[ignore = "isolated native STA UIA replacement authority"]
fn native_replacement_uia_consent_expires_on_mode_cancel_and_reopened_visit() {
    let owner = Owner::new();
    let dir = Directory::new();
    let path = dir.0.join("existing.pianino");
    fs::write(&path, b"old user document").unwrap();
    let mut app = calibrate::lifetime_tests::fixture_app();
    export::open(&mut app);
    app.workspace.export.as_mut().unwrap().path = Some(path.clone());
    attach(owner.0, initial_frame(owner.0, &app));
    preview(owner.0, &mut app);
    invoke(owner.0, &mut app, "export.replace:");
    let old = ticket("export.replace.confirm:");
    invoke(owner.0, &mut app, "export.replace.select:");
    assert_eq!(
        command(owner.0, &mut app, old, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    preview(owner.0, &mut app);
    invoke(owner.0, &mut app, "export.replace:");
    let cancelled = ticket("export.replace.confirm:");
    invoke(owner.0, &mut app, "export.cancel:");
    assert_eq!(
        command(owner.0, &mut app, cancelled, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    assert!(!app.workspace.export.as_ref().unwrap().confirming);
    // After cancelling consent a fresh preview is required, even in the
    // retained replacement mode. The cancelled ticket also cannot cross visits.
    invoke(owner.0, &mut app, "export.preview:");
    wait(owner.0, &mut app);
    invoke(owner.0, &mut app, "export.replace:");
    let prior_visit = ticket("export.replace.confirm:");
    invoke(owner.0, &mut app, "export.cancel:");
    invoke(owner.0, &mut app, "export.cancel:");
    export::open(&mut app);
    publish(owner.0, initial_frame(owner.0, &app));
    assert_eq!(
        command(owner.0, &mut app, prior_visit, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    assert!(!app.workspace.export.as_ref().unwrap().replacement);
    assert_eq!(fs::read(&path).unwrap(), b"old user document");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
#[ignore = "isolated native STA UIA replacement focus and actual publication"]
fn native_replacement_uia_focus_then_enter_confirms_current_file_and_keeps_backup() {
    let owner = Owner::new();
    let dir = Directory::new();
    let path = dir.0.join("existing.pianino");
    fs::write(&path, b"old user document").unwrap();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let expected = app.book.recovery_bytes().unwrap();
    export::open(&mut app);
    app.workspace.export.as_mut().unwrap().path = Some(path.clone());
    attach(owner.0, initial_frame(owner.0, &app));
    preview(owner.0, &mut app);
    invoke(owner.0, &mut app, "export.replace:");
    assert_eq!(
        app.workspace.focus,
        Some(workspace::Action::ExportControl(Control::Cancel))
    );
    assert_eq!(
        command(
            owner.0,
            &mut app,
            ticket("export.replace.confirm:"),
            actions::Operation::Focus
        ),
        ffi::OK
    );
    assert_eq!(
        app.workspace.focus,
        Some(workspace::Action::ExportControl(Control::ConfirmReplace))
    );
    let layout = app_layout(owner.0, &app);
    assert!(export::route(owner.0, &mut app, &layout, 0x100, 13, 0));
    wait(owner.0, &mut app);
    assert_eq!(fs::read(&path).unwrap(), expected);
    let backup = fs::read_dir(&dir.0)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.is_dir())
        .unwrap()
        .join("previous.pianino");
    assert_eq!(fs::read(&backup).unwrap(), b"old user document");
    assert!(
        app.workspace
            .export
            .as_ref()
            .unwrap()
            .status
            .contains(&backup.display().to_string())
    );
}
