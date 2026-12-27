use super::*;
use crate::export_plan::{Stream, Version};
use std::sync::atomic::{AtomicU64, Ordering};

const ARCHIVE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/e07-archived-streams.autoplay"
));

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pianino-e07-stream-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create isolated stream fixture: {error}"),
            }
        }
    }
    fn app(&self, bytes: &[u8]) -> App {
        let original = self.0.join("original.autoplay");
        std::fs::write(&original, bytes).unwrap();
        let mut app = calibrate::lifetime_tests::fixture_app();
        app.book = crate::notes::Book::read(&original, bytes).unwrap();
        app
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn done(hwnd: Handle, app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while export::busy(app) {
        export::poll_completed(hwnd, app);
        assert!(
            Instant::now() < deadline,
            "selected-stream export did not join"
        );
        std::thread::yield_now();
    }
    publish(hwnd, initial_frame(hwnd, app));
}
fn state(app: &App) -> (usize, [usize; 2], bool, usize, u64) {
    let view = &app.book.archive;
    (
        view.selected,
        view.cursors,
        view.menu,
        view.focus,
        view.generation,
    )
}
fn open_review(owner: &Owner, app: &mut App, path: &std::path::Path) {
    if !app.book.archive.menu {
        source::handle(owner.hwnd, app, a::MATERIAL);
    }
    publish(owner.hwnd, initial_frame(owner.hwnd, app));
    assert_eq!(
        invoke(owner.hwnd, app, ticket("source.archive.save-stream")),
        ffi::OK
    );
    assert!(!export::busy(app));
    assert!(app.workspace.export.as_ref().unwrap().path.is_none());
    app.workspace.export.as_mut().unwrap().path = Some(path.to_owned());
    export::activate(owner.hwnd, app, Control::Preview);
    assert!(export::busy(app));
}

#[test]
#[ignore = "isolated native E07 selected archived MIDI publication through reviewed D02"]
fn native_archive_selected_stream_uses_reviewed_d02_and_preserves_source_events() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = dir.app(ARCHIVE);
    let before = app.book.recovery_bytes().unwrap();
    enter(&owner, &mut app);
    for (index, stream) in [(0, Stream::MidiEvents), (1, Stream::SourceData)] {
        source::handle(owner.hwnd, &mut app, a::DOCUMENT + index);
        source::handle(owner.hwnd, &mut app, a::NEXT);
        if !app.book.archive.menu {
            source::handle(owner.hwnd, &mut app, a::MATERIAL);
        }
        let view = state(&app);
        let expected = pianino_midi::legacy_stream::encode(app.book.root(), stream).unwrap();
        let target = dir.0.join(format!("reviewed-{index}.mid"));
        open_review(&owner, &mut app, &target);
        let panel = app.workspace.export.as_ref().unwrap();
        assert!(panel.contextual());
        assert_eq!(panel.formats(), &[Format::Stream(stream)]);
        assert_eq!(panel.version, Version::Original);
        assert!(!panel.enabled(Control::Replacement));
        assert!(!panel.enabled(Control::Format(Format::Project)));
        assert!(!panel.enabled(Control::Version(Version::Working)));
        assert!(!target.exists());
        done(owner.hwnd, &mut app);
        assert!(!target.exists());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), index + 1);
        let old_save = ticket("export.save");
        assert_eq!(
            invoke(owner.hwnd, &mut app, old_save.clone()),
            ffi::NOT_ENABLED
        );
        assert_eq!(
            invoke(owner.hwnd, &mut app, ticket("export.acknowledge")),
            ffi::OK
        );
        assert_eq!(invoke(owner.hwnd, &mut app, old_save), ffi::UNAVAILABLE);
        assert_eq!(invoke(owner.hwnd, &mut app, ticket("export.save")), ffi::OK);
        done(owner.hwnd, &mut app);
        assert_eq!(std::fs::read(&target).unwrap(), expected);
        assert_eq!(
            std::fs::read(dir.0.join("original.autoplay")).unwrap(),
            ARCHIVE
        );
        assert_eq!(app.book.recovery_bytes().unwrap(), before);
        assert_eq!(
            invoke(owner.hwnd, &mut app, ticket("export.cancel")),
            ffi::OK
        );
        assert!(app.book.open && app.book.streams);
        assert_eq!(state(&app), view);
        assert!(scene::build(owner.hwnd, &app).scene.valid());
    }
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 3);
}

#[test]
#[ignore = "isolated native E07 stale selected-stream refusal and cancellation join"]
fn native_archive_selected_stream_refuses_stale_selection_and_joins_cancel() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = dir.app(ARCHIVE);
    let before = app.book.recovery_bytes().unwrap();
    enter(&owner, &mut app);
    let target = dir.0.join("must-not-be-published.mid");
    open_review(&owner, &mut app, &target);
    done(owner.hwnd, &mut app);
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("export.acknowledge")),
        ffi::OK
    );
    let stale_save = ticket("export.save");
    app.book.archive.select(1);
    export::poll_completed(owner.hwnd, &mut app);
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    assert_eq!(invoke(owner.hwnd, &mut app, stale_save), ffi::UNAVAILABLE);
    assert!(!export::enabled(&app, Control::Save));
    assert_eq!(
        app.workspace.export.as_ref().unwrap().status,
        crate::export_plan::STALE
    );
    assert!(!target.exists());
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("export.cancel")),
        ffi::OK
    );
    assert!(app.book.open && app.book.streams);
    source::handle(owner.hwnd, &mut app, a::DOCUMENT);
    let view = state(&app);
    open_review(&owner, &mut app, &target);
    export::activate(owner.hwnd, &mut app, Control::Cancel);
    done(owner.hwnd, &mut app);
    assert!(app.workspace.export.is_none());
    assert_eq!(state(&app), view);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    assert_eq!(
        std::fs::read(dir.0.join("original.autoplay")).unwrap(),
        ARCHIVE
    );
    assert!(!target.exists());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
#[ignore = "isolated native E07 absent stream cannot export another source"]
fn native_archive_absent_selected_stream_cannot_open_export() {
    let owner = Owner::new();
    let dir = Directory::new();
    let text = std::str::from_utf8(ARCHIVE).unwrap();
    let missing = format!("{}}}", text.split_once(",\n\"MusicWorkspace\"").unwrap().0);
    let mut app = dir.app(missing.as_bytes());
    let before = app.book.recovery_bytes().unwrap();
    enter(&owner, &mut app);
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.workspace")),
        ffi::OK
    );
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.material")),
        ffi::OK
    );
    assert_eq!(app.book.archive.count(), 0);
    assert!(scene::build(owner.hwnd, &app).scene.valid());
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.save-stream")),
        ffi::NOT_ENABLED
    );
    assert!(app.workspace.export.is_none());
    source::handle(owner.hwnd, &mut app, sc::SAVE_B);
    assert!(app.workspace.export.is_none());
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
#[ignore = "isolated native E07 applied legacy edits use existing reviewed Text projection"]
fn native_archive_legacy_edits_open_reviewed_working_text_and_keep_original() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = dir.app(ARCHIVE);
    app.book
        .project
        .set(&[(
            app.book.project.ids()[0],
            pianino_midi::Edit {
                transpose: 12,
                ..Default::default()
            },
        )])
        .unwrap();
    let before = app.book.recovery_bytes().unwrap();
    enter(&owner, &mut app);
    source::handle(owner.hwnd, &mut app, a::MATERIAL);
    let view = state(&app);
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.edited-text")),
        ffi::OK
    );
    let panel = app.workspace.export.as_ref().unwrap();
    assert_eq!(panel.format, Format::Text);
    assert_eq!(panel.version, Version::Working);
    assert!(panel.path.is_none());
    let target = dir.0.join("working-applied-notes.txt");
    app.workspace.export.as_mut().unwrap().path = Some(target.clone());
    export::activate(owner.hwnd, &mut app, Control::Preview);
    done(owner.hwnd, &mut app);
    assert!(!target.exists());
    assert!(
        app.workspace
            .export
            .as_ref()
            .unwrap()
            .lines()
            .iter()
            .any(|line| line.contains("Это не полный MIDI"))
    );
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("export.save")),
        ffi::NOT_ENABLED
    );
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("export.acknowledge")),
        ffi::OK
    );
    assert_eq!(invoke(owner.hwnd, &mut app, ticket("export.save")), ffi::OK);
    done(owner.hwnd, &mut app);
    let text = std::fs::read_to_string(target).unwrap();
    let projected = pianino_midi::notation::compile(&text).unwrap();
    assert_eq!(projected.song().notes[0].pitch, 72);
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("export.cancel")),
        ffi::OK
    );
    assert!(app.book.open && app.book.streams);
    assert_eq!(state(&app), view);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    assert_eq!(
        std::fs::read(dir.0.join("original.autoplay")).unwrap(),
        ARCHIVE
    );
    app.book.open_text().unwrap();
    assert!(!app.book.archive.enabled(a::EDITED, &app.book));
    assert!(!source::archive_enabled(&app, a::EDITED));
    assert!(app.workspace.export.is_none());
}
