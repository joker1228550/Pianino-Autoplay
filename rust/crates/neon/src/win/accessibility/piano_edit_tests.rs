//! Native STA dispatch keeps viewport operations separate from musical edits.
use super::*;
use crate::win::piano_edit::{self, Action};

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
                wide("E02 pitch zoom").as_ptr(),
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
fn ticket(id: &str) -> Ticket {
    RUNTIME.with(|slot| {
        slot.borrow()
            .as_ref()
            .unwrap()
            .bridge
            .lock()
            .ticket(id)
            .unwrap_or_else(|| panic!("missing current piano control {id}"))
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
fn invoke(hwnd: Handle, app: &mut App, action: Action) {
    assert_eq!(run(hwnd, app, ticket(action.id())), ffi::OK);
    publish(hwnd, initial_frame(hwnd, app));
}
fn view(app: &App) -> crate::notes::roll_edit::view::View {
    app.piano_edit.as_ref().unwrap().view
}
fn pending(app: &App) -> Vec<u8> {
    app.book.recovery_bytes().unwrap()
}
fn open(hwnd: Handle, app: &mut App) {
    app.book.open = true;
    app.book.begin();
    piano_edit::open(hwnd, app);
    assert!(app.piano_edit.is_some());
    publish(hwnd, initial_frame(hwnd, app));
}

#[test]
#[ignore = "isolated native STA piano-roll viewport and pending ownership"]
fn native_pitch_zoom_preserves_pending_edit_cancel_and_single_undo_and_rejects_stale_provider() {
    let owner = Owner::new();
    let hwnd = owner.0;
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.focused = true;
    let source = app.book.project.bytes().to_vec();
    let applied = app.book.project.clone();
    let keys = app.keys.bytes();
    let mapping = app.keyboard;
    attach(hwnd, initial_frame(hwnd, &app));
    open(hwnd, &mut app);
    let initial = view(&app);
    let original_draft = pending(&app);
    assert_eq!(piano_edit::route(hwnd, &mut app, 0x100, 0x26, 0), Some(0));
    publish(hwnd, initial_frame(hwnd, &app));
    let edited_draft = pending(&app);
    assert_ne!(edited_draft, original_draft);
    assert!(!app.book.can_undo());
    let old_zoom = ticket(Action::PitchZoomOut.id());
    let old_apply = ticket(Action::Apply.id());
    invoke(hwnd, &mut app, Action::PitchZoomIn);
    assert_eq!(view(&app).pitch_span(), 12);
    assert_eq!(pending(&app), edited_draft);
    assert_eq!(run(hwnd, &mut app, old_zoom), ffi::UNAVAILABLE);
    assert_eq!(run(hwnd, &mut app, old_apply), ffi::UNAVAILABLE);
    assert_eq!(
        run(hwnd, &mut app, ticket(Action::PitchZoomIn.id())),
        ffi::NOT_ENABLED
    );
    invoke(hwnd, &mut app, Action::PitchZoomOut);
    assert_eq!(view(&app), initial);
    invoke(hwnd, &mut app, Action::PitchZoomOut);
    assert_eq!(view(&app).pitch_span(), 48);
    let before_pan = view(&app);
    invoke(hwnd, &mut app, Action::Higher);
    assert_eq!(view(&app).pitch_span(), 48);
    assert_eq!(view(&app).low, before_pan.low + 12);
    invoke(hwnd, &mut app, Action::Lower);
    assert_eq!(view(&app), before_pan);
    invoke(hwnd, &mut app, Action::PitchZoomOut);
    invoke(hwnd, &mut app, Action::PitchZoomOut);
    assert_eq!((view(&app).low, view(&app).high), (0, 127));
    for action in [Action::PitchZoomOut, Action::Higher, Action::Lower] {
        assert_eq!(run(hwnd, &mut app, ticket(action.id())), ffi::NOT_ENABLED);
    }
    assert_eq!(pending(&app), edited_draft);
    for action in [Action::ZoomIn, Action::ZoomOut] {
        invoke(hwnd, &mut app, action);
        assert_eq!((view(&app).low, view(&app).high), (0, 127));
        assert_eq!(pending(&app), edited_draft);
    }
    for _ in 0..3 {
        invoke(hwnd, &mut app, Action::PitchZoomIn);
    }
    assert_eq!(view(&app), initial);
    assert_eq!(pending(&app), edited_draft);
    assert!(applied.shares_snapshot(&app.book.project));
    invoke(hwnd, &mut app, Action::Cancel);
    assert!(app.piano_edit.is_none());
    assert_eq!(pending(&app), original_draft);
    assert!(applied.shares_snapshot(&app.book.project));
    assert!(!app.book.can_undo());

    // An actual Apply after zoom remains one ordinary musical transaction.
    open(hwnd, &mut app);
    assert_eq!(piano_edit::route(hwnd, &mut app, 0x100, 0x26, 0), Some(0));
    publish(hwnd, initial_frame(hwnd, &app));
    invoke(hwnd, &mut app, Action::PitchZoomIn);
    invoke(hwnd, &mut app, Action::Apply);
    assert!(app.piano_edit.is_none() && app.book.can_undo());
    assert_eq!(app.book.project.song().notes[0].pitch, 61);
    source::handle(hwnd, &mut app, 0x5a);
    assert_eq!(app.book.project.edits(), applied.edits());
    assert!(!app.book.can_undo() && app.book.can_redo());
    assert_eq!(app.book.project.bytes(), source);
    assert_eq!(app.keys.bytes(), keys);
    assert_eq!(app.keyboard, mapping);
    assert!(matches!(app.state, Phase::Ready));
}

#[test]
#[ignore = "isolated native STA piano-roll shared geometry"]
fn native_pitch_zoom_uses_current_note_hit_and_delta_geometry_at_every_size_and_dpi() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.focused = true;
    attach(owner.0, initial_frame(owner.0, &app));
    open(owner.0, &mut app);
    for span in [12, 24, 48, 96, 127] {
        let panel = app.piano_edit.as_mut().unwrap();
        while panel.view.pitch_span() > span {
            panel.view = panel.view.zoom_pitch(true).unwrap();
        }
        while panel.view.pitch_span() < span {
            panel.view = panel.view.zoom_pitch(false).unwrap();
        }
        for (width, height) in [(850, 500), (880, 520), (1024, 768), (1920, 1080)] {
            for dpi in [96, 120, 144, 192] {
                let layout = canvas::Layout::new(width, height, dpi).with_app(&app);
                let panel = app.piano_edit.as_ref().unwrap();
                let surface = layout.piano_edit_surface();
                let selected = layout.piano_edit_selected(panel);
                assert_eq!(selected.len(), 1);
                let note = selected[0].bounds;
                assert!(note.x >= surface.x && note.y >= surface.y);
                assert!(note.x + note.width <= surface.x + surface.width);
                assert!(note.y + note.height <= surface.y + surface.height);
                assert!(layout.piano_edit_note_hit(
                    panel,
                    (note.x + note.width / 2.0) as i32,
                    (note.y + note.height / 2.0) as i32,
                ));
                assert!(!layout.piano_edit_note_hit(panel, 0, 0));
                let (_, y1) = layout.logical_point(surface.x as i32, surface.y as i32);
                let (_, y2) =
                    layout.logical_point(surface.x as i32, (surface.y + surface.height) as i32);
                // Ten logical pixels are reserved above and below the grid.
                let pitch_delta = layout.piano_edit_delta(panel, 0, y2 - y1 - 20).1;
                assert!((i32::from(pitch_delta) + span).abs() <= 1);
                assert_eq!(layout.piano_edit_delta(panel, 0, 0), (0, 0));
            }
        }
    }
}
