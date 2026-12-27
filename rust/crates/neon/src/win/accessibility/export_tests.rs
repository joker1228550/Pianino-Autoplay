//! D02 checks the current semantic identity at queued UIA dispatch.
use super::*;
use crate::export_plan::{Format, Version};
use workspace::export::{self, Control};

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}
struct Owner {
    hwnd: Handle,
    // The real Studio UI retains this STA through shutdown. These isolated
    // tests must establish the same prerequisite before publishing providers.
    _apartment: browser::Apartment,
}
impl Owner {
    fn new() -> Self {
        let apartment = browser::Apartment::enter().expect("D02 UIA owner requires an STA");
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("D02 UIA authority").as_ptr(),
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
        Self {
            hwnd,
            _apartment: apartment,
        }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        closing(self.hwnd);
        shutdown();
        unsafe { DestroyWindow(self.hwnd) };
    }
}
fn ticket(prefix: &str) -> Ticket {
    RUNTIME.with(|slot| {
        let runtime = slot.borrow();
        let runtime = runtime.as_ref().expect("STA provider attached");
        // Publication moves the scene into the bridge. The retained frame
        // contains dispatch commands, not a second copy of the live nodes.
        let state = runtime.bridge.lock();
        let node = state
            .scene()
            .nodes
            .iter()
            .find(|node| node.id.starts_with(prefix))
            .unwrap_or_else(|| panic!("published export control missing: {prefix}"));
        state
            .ticket(&node.id)
            .expect("live published export ticket")
    })
}
fn invoke(hwnd: Handle, app: &mut App, ticket: Ticket) -> i32 {
    execute_request(
        hwnd,
        app,
        Request {
            ticket,
            operation: actions::Operation::Invoke,
            announced: false,
        },
    )
}

#[test]
#[ignore = "isolated native HWND and queued UIA authority"]
fn native_export_uia_rejects_revised_and_reopened_visit_commands() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    export::open(&mut app);
    attach(owner.hwnd, initial_frame(owner.hwnd, &app));
    let old_format = ticket("export.format.wav:");
    let old_save = ticket("export.save:");
    assert_eq!(invoke(owner.hwnd, &mut app, old_format), ffi::OK);
    assert_eq!(app.workspace.export.as_ref().unwrap().format, Format::Wav);
    assert_eq!(invoke(owner.hwnd, &mut app, old_save), ffi::UNAVAILABLE);
    let old_version = ticket("export.version.original:");
    export::activate(owner.hwnd, &mut app, Control::Cancel);
    export::open(&mut app);
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    assert_eq!(invoke(owner.hwnd, &mut app, old_version), ffi::UNAVAILABLE);
    assert_eq!(
        app.workspace.export.as_ref().unwrap().format,
        Format::Project
    );
    assert_eq!(
        app.workspace.export.as_ref().unwrap().version,
        Version::Working
    );
    let frame = scene::build(owner.hwnd, &app);
    assert!(!frame.commands.values().any(|command| matches!(
        command,
        scene::Command::Transport(_) | scene::Command::GameEntry | scene::Command::Source(_)
    )));
}

#[test]
#[ignore = "isolated native HWND and queued UIA preview authority"]
fn native_export_uia_cannot_save_before_review_or_after_destination_change() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    export::open(&mut app);
    attach(owner.hwnd, initial_frame(owner.hwnd, &app));
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("export.save:")),
        ffi::NOT_ENABLED
    );
    let path = std::env::temp_dir().join(format!(
        "pianino-uia-preview-{}.pianino",
        std::process::id()
    ));
    assert!(!path.exists());
    app.workspace.export.as_mut().unwrap().path = Some(path.clone());
    export::activate(owner.hwnd, &mut app, Control::Preview);
    let deadline = Instant::now() + Duration::from_secs(5);
    while export::busy(&app) {
        export::poll_completed(owner.hwnd, &mut app);
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    let old_save = ticket("export.save:");
    export::activate(owner.hwnd, &mut app, Control::Format(Format::Text));
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    assert_eq!(invoke(owner.hwnd, &mut app, old_save), ffi::UNAVAILABLE);
    assert!(!path.exists());
    assert!(!export::busy(&app));
}
