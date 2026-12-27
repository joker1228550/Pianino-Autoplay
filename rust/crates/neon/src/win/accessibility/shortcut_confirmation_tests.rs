//! Consent belongs to one exact shortcut draft and proposal in a real STA.
use super::*;
use crate::shortcuts::{Bindings, Control, Editor};

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut std::ffi::c_void, flags: u32) -> i32;
    fn CoUninitialize();
}
#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn GetKeyboardState(state: *mut u8) -> i32;
    fn SetKeyboardState(state: *const u8) -> i32;
}
struct Owner {
    hwnd: Handle,
    keys: [u8; 256],
}
impl Owner {
    fn new() -> Self {
        assert!(unsafe { CoInitializeEx(null_mut(), 2) } >= 0);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("U02 shortcut consent").as_ptr(),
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
        let mut keys = [0; 256];
        assert_ne!(unsafe { GetKeyboardState(keys.as_mut_ptr()) }, 0);
        assert_ne!(unsafe { SetKeyboardState([0; 256].as_ptr()) }, 0);
        Self { hwnd, keys }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        closing(self.hwnd);
        shutdown();
        unsafe {
            SetKeyboardState(self.keys.as_ptr());
            DestroyWindow(self.hwnd);
            CoUninitialize();
        }
    }
}
fn editor() -> App {
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.keys = Bindings::extended();
    app.preferences = Some(Editor::new(app.keys));
    app
}
fn ticket(id: &str) -> Ticket {
    RUNTIME.with(|slot| {
        slot.borrow()
            .as_ref()
            .expect("STA provider attached")
            .bridge
            .lock()
            .ticket(id)
            .unwrap()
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
fn invoke(hwnd: Handle, app: &mut App, id: &str) {
    assert_eq!(
        command(hwnd, app, ticket(id), actions::Operation::Invoke),
        ffi::OK
    );
}
fn focus(hwnd: Handle, app: &mut App, id: &str) {
    assert_eq!(
        command(hwnd, app, ticket(id), actions::Operation::Focus),
        ffi::OK
    );
}
fn key(hwnd: Handle, app: &mut App, key: usize) {
    let layout = app_layout(hwnd, app);
    assert!(shortcuts::panel(hwnd, app, &layout, 0x100, key, 0));
    publish(hwnd, initial_frame(hwnd, app));
}
fn draft(app: &App) -> Bindings {
    app.preferences.as_ref().unwrap().draft
}
fn absent(id: &str) {
    RUNTIME.with(|slot| {
        assert!(
            !slot
                .borrow()
                .as_ref()
                .unwrap()
                .bridge
                .lock()
                .scene()
                .nodes
                .iter()
                .any(|node| node.id == id)
        );
    });
}

#[test]
#[ignore = "isolated native STA shortcut swap authority"]
fn native_shortcut_swap_ticket_cannot_confirm_a_new_pair_or_changed_draft() {
    let owner = Owner::new();
    let mut app = editor();
    let original = app.keys;
    attach(owner.hwnd, initial_frame(owner.hwnd, &app));
    invoke(owner.hwnd, &mut app, "controls.bind.0");
    key(owner.hwnd, &mut app, 0x72);
    let first_pair = ticket("controls.swap");
    key(owner.hwnd, &mut app, 0x73);
    assert_eq!(
        command(owner.hwnd, &mut app, first_pair, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    assert_eq!(draft(&app).bytes(), original.bytes());
    RUNTIME.with(|slot| {
        let runtime = slot.borrow();
        let state = runtime.as_ref().unwrap().bridge.lock();
        let node = state
            .scene()
            .nodes
            .iter()
            .find(|node| node.id == "controls.swap")
            .unwrap();
        assert!(node.help.contains("«Стоп»: F4 → F2"));
        assert!(node.help.contains("Общий контекст: Студия · HUD"));
    });
    invoke(owner.hwnd, &mut app, "controls.swap");
    let expected = original.exchanged(0, 2).unwrap();
    assert_eq!(draft(&app).bytes(), expected.bytes());
    assert_eq!(app.keys.bytes(), original.bytes());
    invoke(owner.hwnd, &mut app, "controls.undo");
    assert_eq!(draft(&app).bytes(), original.bytes());

    invoke(owner.hwnd, &mut app, "controls.bind.0");
    key(owner.hwnd, &mut app, 0x72);
    let changed = ticket("controls.swap");
    app.preferences
        .as_mut()
        .unwrap()
        .draft
        .set(2, 0x7b)
        .unwrap();
    let before = draft(&app);
    assert_eq!(
        command(owner.hwnd, &mut app, changed, actions::Operation::Invoke),
        ffi::NOT_ENABLED
    );
    assert_eq!(draft(&app).bytes(), before.bytes());
}

#[test]
#[ignore = "isolated native STA shortcut clear consent and retained draft"]
fn native_shortcut_clear_requires_exact_current_consent_and_preserves_active_profile() {
    let owner = Owner::new();
    let mut app = editor();
    let original = app.keys;
    attach(owner.hwnd, initial_frame(owner.hwnd, &app));
    invoke(owner.hwnd, &mut app, "controls.empty");
    assert_eq!(draft(&app).bytes(), original.bytes());
    assert_eq!(app.preferences.as_ref().unwrap().focus, Control::KeepEmpty);
    absent("controls.save");
    absent("controls.find");
    absent("controls.empty");
    let cancelled = ticket("controls.empty.confirm");
    key(owner.hwnd, &mut app, 13);
    assert_eq!(draft(&app).bytes(), original.bytes());
    assert!(!app.preferences.as_ref().unwrap().can_undo());
    invoke(owner.hwnd, &mut app, "controls.empty");
    assert_eq!(
        command(owner.hwnd, &mut app, cancelled, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    let prior_visit = ticket("controls.empty.confirm");
    app.preferences = Some(Editor::new(app.keys));
    app.preferences.as_mut().unwrap().request_empty();
    assert_eq!(
        command(
            owner.hwnd,
            &mut app,
            prior_visit,
            actions::Operation::Invoke
        ),
        ffi::UNAVAILABLE
    );

    let prior_draft = ticket("controls.empty.confirm");
    app.preferences
        .as_mut()
        .unwrap()
        .draft
        .set(2, 0x7b)
        .unwrap();
    let revised = draft(&app);
    assert_eq!(
        command(
            owner.hwnd,
            &mut app,
            prior_draft,
            actions::Operation::Invoke
        ),
        ffi::NOT_ENABLED
    );
    assert_eq!(draft(&app).bytes(), revised.bytes());
    invoke(owner.hwnd, &mut app, "controls.empty.keep");
    invoke(owner.hwnd, &mut app, "controls.empty");
    focus(owner.hwnd, &mut app, "controls.empty.confirm");
    key(owner.hwnd, &mut app, 13);
    assert_eq!(draft(&app), Bindings::empty());
    assert_eq!(app.keys.bytes(), original.bytes());
    invoke(owner.hwnd, &mut app, "controls.undo");
    assert_eq!(draft(&app).bytes(), revised.bytes());
    assert!(!app.preferences.as_ref().unwrap().can_undo());
}

#[test]
#[ignore = "isolated native STA shortcut focus and keyboard parity"]
fn native_shortcut_keep_focus_enter_space_and_escape_do_not_confirm_swap() {
    let owner = Owner::new();
    let mut app = editor();
    let original = app.keys;
    attach(owner.hwnd, initial_frame(owner.hwnd, &app));
    for cancel in [13, 32, 27] {
        invoke(owner.hwnd, &mut app, "controls.bind.0");
        key(owner.hwnd, &mut app, 0x72);
        focus(owner.hwnd, &mut app, "controls.keep");
        assert_eq!(app.preferences.as_ref().unwrap().focus, Control::Keep);
        key(owner.hwnd, &mut app, cancel);
        assert_eq!(draft(&app).bytes(), original.bytes());
        assert!(!app.preferences.as_ref().unwrap().can_undo());
        assert!(app.preferences.as_ref().unwrap().swap.is_none());
    }
    invoke(owner.hwnd, &mut app, "controls.empty");
    key(owner.hwnd, &mut app, 9);
    assert_eq!(
        app.preferences.as_ref().unwrap().focus,
        Control::ConfirmEmpty
    );
    key(owner.hwnd, &mut app, 9);
    assert_eq!(app.preferences.as_ref().unwrap().focus, Control::KeepEmpty);
    key(owner.hwnd, &mut app, 32);
    assert_eq!(draft(&app).bytes(), original.bytes());
}

#[test]
#[ignore = "isolated native shortcut consent pointer and accessibility geometry"]
fn native_shortcut_confirmation_only_exposes_two_nonoverlapping_current_actions() {
    let owner = Owner::new();
    let mut app = editor();
    attach(owner.hwnd, initial_frame(owner.hwnd, &app));
    for (width, height, dpi) in [
        (850, 500, 96),
        (880, 520, 96),
        (1160, 680, 96),
        (1275, 750, 144),
    ] {
        app.preferences = Some(Editor::new(app.keys));
        let layout = canvas::Layout::new(width, height, dpi).with_app(&app);
        let empty = layout
            .accessible_shortcut_controls(app.preferences.as_ref().unwrap())
            .into_iter()
            .find(|(c, _)| *c == Control::Empty)
            .unwrap()
            .1;
        for clearing in [true, false] {
            let panel = app.preferences.as_mut().unwrap();
            panel.cancel_capture();
            if clearing {
                panel.request_empty();
            } else {
                panel.listening = Some(0);
                panel.bind(0, 0x72);
            }
            let controls = layout.accessible_shortcut_controls(panel);
            assert_eq!(controls.len(), 2);
            assert_eq!(
                controls[0].0,
                if clearing {
                    Control::ConfirmEmpty
                } else {
                    Control::Swap
                }
            );
            assert_eq!(
                controls[1].0,
                if clearing {
                    Control::KeepEmpty
                } else {
                    Control::Keep
                }
            );
            let (first, second) = (controls[0].1, controls[1].1);
            assert!(first.x + first.width <= second.x);
            for (action, bounds) in controls {
                assert!(bounds.x >= 0.0 && bounds.y >= 0.0);
                assert!(bounds.width > 0.0 && bounds.height > 0.0);
                assert!(bounds.x + bounds.width <= f64::from(width));
                assert!(bounds.y + bounds.height <= f64::from(height));
                let center = (
                    (bounds.x + bounds.width / 2.0) as i32,
                    (bounds.y + bounds.height / 2.0) as i32,
                );
                assert_eq!(layout.shortcut_hit(panel, center.0, center.1), Some(action));
            }
            assert_ne!(
                layout.shortcut_hit(
                    panel,
                    (empty.x + empty.width / 2.0) as i32,
                    (empty.y + empty.height / 2.0) as i32
                ),
                Some(Control::ConfirmEmpty)
            );
        }
    }
}
