//! U03 keyboard visibility uses the real draft, provider and score geometry.
use super::*;
use crate::appearance_settings::{KeyboardVisibility, NAME, State};
use pianino_preview::RATE;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut std::ffi::c_void, flags: u32) -> i32;
    fn CoUninitialize();
}
#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}

struct Owner {
    hwnd: Handle,
    root: PathBuf,
    previous: Option<std::ffi::OsString>,
}
impl Owner {
    fn new() -> Self {
        assert!(unsafe { CoInitializeEx(null_mut(), 2) } >= 0);
        let root = std::env::temp_dir().join(format!(
            "pianino-keyboard-visibility-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let previous = std::env::var_os("LOCALAPPDATA");
        // This ignored test runs alone in its dedicated native process.
        unsafe { std::env::set_var("LOCALAPPDATA", &root) };
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("U03 keyboard visibility").as_ptr(),
                0x00cf0000,
                0,
                0,
                1000,
                700,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        Self {
            hwnd,
            root,
            previous,
        }
    }
    fn profile(&self) -> PathBuf {
        self.root.join("PianinoStudio/NeonPreview").join(NAME)
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        closing(self.hwnd);
        shutdown();
        unsafe {
            DestroyWindow(self.hwnd);
            CoUninitialize();
            if let Some(value) = &self.previous {
                std::env::set_var("LOCALAPPDATA", value);
            } else {
                std::env::remove_var("LOCALAPPDATA");
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn ticket(id: &str) -> Ticket {
    RUNTIME.with(|slot| {
        slot.borrow()
            .as_ref()
            .unwrap()
            .bridge
            .lock()
            .ticket(id)
            .unwrap()
    })
}
fn run(hwnd: Handle, app: &mut App, ticket: Ticket) -> i32 {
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
fn invoke(hwnd: Handle, app: &mut App, id: &str) {
    assert_eq!(run(hwnd, app, ticket(id)), ffi::OK);
    publish(hwnd, initial_frame(hwnd, app));
}
fn open(hwnd: Handle, app: &mut App) {
    app.appearance.open().unwrap();
    publish(hwnd, initial_frame(hwnd, app));
}

#[test]
#[ignore = "isolated native STA and private appearance profile"]
fn native_keyboard_visibility_requires_save_restores_on_cancel_and_preserves_source_transport() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.focused = true;
    app.book.open = false;
    app.frame = u64::from(RATE) / 2;
    let source = app.book.project.bytes().to_vec();
    let frame = app.frame;
    let keys = app.keys.bytes();
    let mapping = app.keyboard;
    attach(owner.hwnd, initial_frame(owner.hwnd, &app));
    open(owner.hwnd, &mut app);
    let stale_hide = ticket("appearance.keyboard.hidden");
    invoke(owner.hwnd, &mut app, "appearance.keyboard.hidden");
    assert_eq!(app.appearance.applied.keyboard, KeyboardVisibility::Shown);
    assert!(!owner.profile().exists());
    RUNTIME.with(|slot| {
        let runtime = slot.borrow();
        let state = runtime.as_ref().unwrap().bridge.lock();
        let nodes = &state.scene().nodes;
        let group = nodes
            .iter()
            .find(|node| node.id == "appearance.keyboard")
            .unwrap();
        assert!(group.selection_required);
        for (id, selected) in [
            ("appearance.keyboard.shown", false),
            ("appearance.keyboard.hidden", true),
        ] {
            let node = nodes.iter().find(|node| node.id == id).unwrap();
            assert_eq!(node.parent, "appearance.keyboard");
            assert_eq!(node.selected, Some(selected));
            assert!(node.enabled && node.invoke && node.bounds.width > 0.0);
        }
    });
    invoke(owner.hwnd, &mut app, "appearance.cancel");
    assert!(!owner.profile().exists());
    assert_eq!(app.appearance.applied.keyboard, KeyboardVisibility::Shown);
    open(owner.hwnd, &mut app);
    assert_eq!(run(owner.hwnd, &mut app, stale_hide), ffi::UNAVAILABLE);
    invoke(owner.hwnd, &mut app, "appearance.keyboard.hidden");
    invoke(owner.hwnd, &mut app, "appearance.save");
    assert_eq!(
        std::fs::read(owner.profile()).unwrap(),
        b"PNAPPR4\0\x64\x00\x00\x01"
    );
    assert_eq!(app.appearance.applied.keyboard, KeyboardVisibility::Hidden);
    assert_eq!(State::new().applied.keyboard, KeyboardVisibility::Hidden);
    for (w, h) in [(850, 500), (1024, 768), (1366, 768), (1920, 1080)] {
        for dpi in [96, 120, 192] {
            let hidden = canvas::Layout::new(w, h, dpi)
                .with_app(&app)
                .fragment_surface(&app);
            app.appearance.applied.keyboard = KeyboardVisibility::Shown;
            let shown = canvas::Layout::new(w, h, dpi)
                .with_app(&app)
                .fragment_surface(&app);
            app.appearance.applied.keyboard = KeyboardVisibility::Hidden;
            assert_eq!(
                (
                    hidden.left,
                    hidden.right,
                    hidden.top,
                    hidden.start,
                    hidden.stop
                ),
                (shown.left, shown.right, shown.top, shown.start, shown.stop)
            );
            assert!(hidden.bottom >= shown.bottom + 79);
        }
    }
    // A hidden keyboard cannot retain its former invisible click targets.
    // At this compact 96-DPI size logical and client coordinates coincide.
    app.appearance.applied.keyboard = KeyboardVisibility::Shown;
    let shown_layout = canvas::Layout::new(850, 500, 96).with_app(&app);
    let keyboard_y = shown_layout.fragment_surface(&app).bottom + 34;
    let keyboard_x = (54..796)
        .find(|&x| shown_layout.note_hit(&app, x, keyboard_y) == Some(crate::notes::SELECT))
        .expect("visible C4 keyboard target");
    app.appearance.applied.keyboard = KeyboardVisibility::Hidden;
    let hidden_layout = canvas::Layout::new(850, 500, 96).with_app(&app);
    assert_eq!(hidden_layout.note_hit(&app, keyboard_x, keyboard_y), None);
    let surface = hidden_layout.fragment_surface(&app);
    assert!(
        (surface.top..surface.bottom).any(
            |y| hidden_layout.note_hit(&app, surface.left + 3, y) == Some(crate::notes::SELECT)
        )
    );
    open(owner.hwnd, &mut app);
    invoke(owner.hwnd, &mut app, "appearance.reset");
    invoke(owner.hwnd, &mut app, "appearance.cancel");
    assert_eq!(app.appearance.applied.keyboard, KeyboardVisibility::Hidden);
    open(owner.hwnd, &mut app);
    invoke(owner.hwnd, &mut app, "appearance.reset");
    invoke(owner.hwnd, &mut app, "appearance.save");
    assert_eq!(std::fs::read(owner.profile()).unwrap(), b"PNAPPR1\0\x64");
    assert_eq!(State::new().applied.keyboard, KeyboardVisibility::Shown);
    assert_eq!(app.book.project.bytes(), source);
    assert_eq!(app.frame, frame);
    assert_eq!(app.keys.bytes(), keys);
    assert_eq!(app.keyboard, mapping);
    assert!(!app.book.dirty());
    assert!(matches!(app.state, Phase::Ready));
}
