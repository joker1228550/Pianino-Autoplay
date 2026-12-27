//! E07 uses actual UIA tickets, shared layout and the existing D02 owner.
use super::*;
use crate::{export_plan::Format, notes::archive as a};
use workspace::export::{self, Control};

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}
struct Owner {
    hwnd: Handle,
    _apartment: browser::Apartment,
}
impl Owner {
    fn new() -> Self {
        let apartment = browser::Apartment::enter().expect("E07 UIA owner requires STA");
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("E07 event source").as_ptr(),
                0x00cf0000,
                0,
                0,
                920,
                620,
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
fn ticket(id: &str) -> Ticket {
    RUNTIME.with(|slot| {
        let runtime = slot.borrow();
        let runtime = runtime.as_ref().expect("STA source provider attached");
        let state = runtime.bridge.lock();
        let contextual = format!("{id}:");
        let mut matches = state.scene().nodes.iter().filter(|node| {
            node.id == id || (id.starts_with("export.") && node.id.starts_with(&contextual))
        });
        let node = matches
            .next()
            .unwrap_or_else(|| panic!("live E07 ticket missing: {id}"));
        assert!(matches.next().is_none(), "ambiguous E07 control: {id}");
        state.ticket(&node.id).expect("live E07 contextual ticket")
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
fn enter(owner: &Owner, app: &mut App) {
    app.book.open = true;
    source::handle(owner.hwnd, app, sc::STREAMS);
    attach(owner.hwnd, initial_frame(owner.hwnd, app));
}

#[test]
#[ignore = "isolated native E07 UIA selection and archive identity"]
fn native_archive_selection_rejects_old_tickets_and_preserves_the_source() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let before = app.book.recovery_bytes().unwrap();
    enter(&owner, &mut app);
    let next = ticket("source.archive.next");
    assert_eq!(invoke(owner.hwnd, &mut app, next.clone()), ffi::OK);
    assert_eq!(app.book.archive.cursors[0], 1);
    assert_eq!(invoke(owner.hwnd, &mut app, next), ffi::UNAVAILABLE);
    let old_listen = ticket("source.archive.listen");
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.workspace")),
        ffi::OK
    );
    assert_eq!(app.book.archive.count(), 0);
    assert!(scene::build(owner.hwnd, &app).scene.valid());
    assert_eq!(invoke(owner.hwnd, &mut app, old_listen), ffi::UNAVAILABLE);
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.listen")),
        ffi::NOT_ENABLED
    );
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.next")),
        ffi::NOT_ENABLED
    );
    source::handle(owner.hwnd, &mut app, 0x26);
    source::handle(owner.hwnd, &mut app, 0x25);
    assert_eq!(app.book.archive.cursors[0], 0);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    let frame = scene::build(owner.hwnd, &app);
    assert!(
        frame
            .scene
            .nodes
            .iter()
            .any(|node| node.id == "source.archive.event.1" && node.name.contains("ticks"))
    );
    assert!(
        frame
            .scene
            .nodes
            .iter()
            .any(|node| node.id == "source.archive.event.2" && node.name.contains("Канал: 1"))
    );
}

#[path = "source_archive/material_tests.rs"]
mod material_tests;
#[path = "source_archive/stream_tests.rs"]
mod stream_tests;

#[test]
#[ignore = "isolated native E07 layout, D02 entry and return"]
fn native_archive_export_uses_shared_bounds_and_returns_to_the_same_view() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    enter(&owner, &mut app);
    source::handle(owner.hwnd, &mut app, a::NEXT);
    for menu in [false, true] {
        if app.book.archive.menu != menu {
            source::handle(owner.hwnd, &mut app, a::MATERIAL);
        }
        for (width, height) in [(880, 520), (850, 500), (1200, 800)] {
            let layout = canvas::Layout::new(width, height, 96).with_app(&app);
            let controls = layout.accessible_archive(&app);
            for (key, bounds, _) in &controls {
                assert!(
                    bounds.x >= 0.
                        && bounds.y >= 0.
                        && bounds.x + bounds.width <= f64::from(width)
                        && bounds.y + bounds.height <= f64::from(height)
                );
                if app.book.archive.enabled(*key, &app.book) {
                    assert_eq!(
                        layout.note_hit(
                            &app,
                            (bounds.x + bounds.width / 2.) as i32,
                            (bounds.y + bounds.height / 2.) as i32
                        ),
                        Some(*key)
                    );
                }
            }
            for (i, (_, left, _)) in controls.iter().enumerate() {
                for (_, right, _) in controls.iter().skip(i + 1) {
                    assert!(
                        !(left.x < right.x + right.width
                            && right.x < left.x + left.width
                            && left.y < right.y + right.height
                            && right.y < left.y + left.height)
                    );
                }
            }
        }
    }
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    let before = app.book.recovery_bytes().unwrap();
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.edited-midi")),
        ffi::OK
    );
    assert_eq!(
        app.workspace.export.as_ref().unwrap().format,
        Format::EditedMidi
    );
    assert!(!export::busy(&app));
    assert!(app.workspace.export.as_ref().unwrap().path.is_none());
    export::activate(owner.hwnd, &mut app, Control::Cancel);
    assert!(app.book.open && app.book.streams && app.book.archive.menu);
    assert_eq!(app.book.archive.cursors[0], 1);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    source::handle(owner.hwnd, &mut app, 27);
    source::handle(owner.hwnd, &mut app, 27);
    assert!(app.book.open && !app.book.streams);
    source::handle(owner.hwnd, &mut app, sc::EXPORT);
    assert_eq!(
        app.workspace.export.as_ref().unwrap().format,
        Format::EditedMidi
    );
    export::activate(owner.hwnd, &mut app, Control::Cancel);
    assert!(app.book.open && !app.book.streams);
}

#[test]
#[ignore = "isolated native E07 actual full MIDI publication through D02"]
fn native_archive_edited_midi_preview_and_save_keep_metadata_and_original_bytes() {
    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let dir = Directory(std::env::temp_dir().join(format!("pianino-e07-{}", std::process::id())));
    std::fs::create_dir(&dir.0).unwrap();
    let original = dir.0.join("one-local-exercise.mid");
    let bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x14\0\xff\x21\x01\x07\0\xc2\x09\0\x92\x3c\x50\x60\x82\x3c\0\0\xff\x2f\0";
    std::fs::write(&original, bytes).unwrap();
    app.book = crate::notes::Book::read(&original, bytes).unwrap();
    app.book
        .project
        .set(&[(
            app.book.id(),
            pianino_midi::Edit {
                velocity: Some(55),
                ..Default::default()
            },
        )])
        .unwrap();
    let before = app.book.recovery_bytes().unwrap();
    let project_path = app.book.document_path().to_owned();
    enter(&owner, &mut app);
    source::handle(owner.hwnd, &mut app, a::MATERIAL);
    source::handle(owner.hwnd, &mut app, a::EDITED);
    let target = dir.0.join("reviewed-edited.mid");
    app.workspace.export.as_mut().unwrap().path = Some(target.clone());
    let wait = |app: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while export::busy(app) {
            export::poll_completed(owner.hwnd, app);
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    };
    export::activate(owner.hwnd, &mut app, Control::Preview);
    wait(&mut app);
    assert!(!target.exists());
    assert!(!export::enabled(&app, Control::Save));
    export::activate(owner.hwnd, &mut app, Control::Acknowledge);
    assert!(export::enabled(&app, Control::Save));
    export::activate(owner.hwnd, &mut app, Control::Save);
    wait(&mut app);
    let saved = std::fs::read(&target).unwrap();
    let reopened = pianino_midi::Project::new(&saved).unwrap();
    assert_eq!(reopened.original().notes[0].velocity, 55);
    let index = pianino_midi::archive::Index::read(&saved).unwrap();
    assert!(
        index
            .events()
            .iter()
            .any(|event| event.message == pianino_midi::archive::Message::Meta(0x21))
    );
    assert!(index.events().iter().any(|event| event.port == 7
        && event.message == pianino_midi::archive::Message::Channel([0xc2, 9, 0])));
    assert_eq!(std::fs::read(&original).unwrap(), bytes);
    assert_eq!(app.book.root().bytes(), bytes);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    assert_eq!(app.book.document_path(), project_path);
    assert!(!app.book.saved);
    assert!(
        app.workspace
            .export
            .as_ref()
            .unwrap()
            .status
            .starts_with("Сохранено:")
    );
    export::activate(owner.hwnd, &mut app, Control::Cancel);
    assert!(app.book.open && app.book.streams && app.book.archive.menu);
}
