use super::*;
use crate::export_plan::{SourceKind, Version};

const ONE: &[u8] = b"Version: 3.0\r\nDELAYS\r\n0\r\nCUSTOM NOTES\r\n0\r\nSPEEDS\r\n120\r\n60\r\nNOTES\r\n1\r\nt\r\n";

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "pianino-e07-material-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn export_done(hwnd: Handle, app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while export::busy(app) {
        export::poll_completed(hwnd, app);
        assert!(
            Instant::now() < deadline,
            "source export worker did not join"
        );
        std::thread::yield_now();
    }
    publish(hwnd, initial_frame(hwnd, app));
}
fn source_state(app: &App) -> (usize, [usize; 2], bool, usize, u64) {
    let archive = &app.book.archive;
    (
        archive.selected,
        archive.cursors,
        archive.menu,
        archive.focus,
        archive.generation,
    )
}

#[test]
#[ignore = "isolated native E07 exact retained source publication and contextual UIA"]
fn native_archive_exact_source_keeps_context_and_requires_new_file_review() {
    let owner = Owner::new();
    let dir = Directory::new();
    let original = dir.0.join("one-original.txt");
    std::fs::write(&original, ONE).unwrap();
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.book = crate::notes::Book::read(&original, ONE).unwrap();
    let before = app.book.recovery_bytes().unwrap();
    enter(&owner, &mut app);
    assert!(scene::build(owner.hwnd, &app).scene.valid());
    source::handle(owner.hwnd, &mut app, a::WORKSPACE);
    source::handle(owner.hwnd, &mut app, a::MATERIAL);
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    let view = source_state(&app);
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.exact-source")),
        ffi::OK
    );
    let panel = app.workspace.export.as_ref().unwrap();
    assert!(panel.contextual());
    assert_eq!(panel.formats(), &[Format::Source(SourceKind::Text)]);
    assert_eq!(panel.version, Version::Original);
    assert!(!panel.enabled(Control::Replacement));
    assert!(!panel.enabled(Control::Format(Format::Project)));
    assert!(!panel.enabled(Control::Version(Version::Working)));
    let target = dir.0.join("reviewed-source.txt");
    app.workspace.export.as_mut().unwrap().path = Some(target.clone());
    export::activate(owner.hwnd, &mut app, Control::Preview);
    export_done(owner.hwnd, &mut app);
    assert!(!target.exists());
    let unacknowledged = ticket("export.save");
    assert_eq!(
        invoke(owner.hwnd, &mut app, unacknowledged.clone()),
        ffi::NOT_ENABLED
    );
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("export.acknowledge")),
        ffi::OK
    );
    assert_eq!(
        invoke(owner.hwnd, &mut app, unacknowledged),
        ffi::UNAVAILABLE
    );
    assert_eq!(invoke(owner.hwnd, &mut app, ticket("export.save")), ffi::OK);
    export_done(owner.hwnd, &mut app);
    assert_eq!(std::fs::read(&target).unwrap(), ONE);
    assert_eq!(std::fs::read(original).unwrap(), ONE);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("export.cancel")),
        ffi::OK
    );
    assert!(app.book.open && app.book.streams);
    assert_eq!(source_state(&app), view);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    assert!(scene::build(owner.hwnd, &app).scene.valid());
    source::handle(owner.hwnd, &mut app, 27);
    source::handle(owner.hwnd, &mut app, 27);
    assert!(!app.book.streams);
    source::handle(owner.hwnd, &mut app, 0x49);
    assert_eq!(
        app.workspace.export.as_ref().unwrap().format,
        Format::Source(SourceKind::Text)
    );
    export::activate(owner.hwnd, &mut app, Control::Cancel);
    assert!(app.book.open && !app.book.streams);
}

#[test]
#[ignore = "isolated native E07 owned Sound return without playback or stale source resurrection"]
fn native_archive_sound_returns_only_to_retained_source_view() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    // The calibration fixture starts unfocused. This direct STA dispatcher
    // models the focused product owner; STATIC does not send App WM_SETFOCUS.
    app.focused = true;
    enter(&owner, &mut app);
    source::handle(owner.hwnd, &mut app, a::NEXT);
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    assert_eq!(
        execute_request(
            owner.hwnd,
            &mut app,
            Request {
                ticket: ticket("source.archive.next"),
                operation: actions::Operation::Focus,
                announced: false,
            },
        ),
        ffi::OK
    );
    let view = source_state(&app);
    let before = app.book.recovery_bytes().unwrap();
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    let old_next = ticket("source.archive.next");
    // A real UIA client may issue SetFocus on the launcher before Invoke.
    // Keep that separate visible focus without replacing the source bookmark.
    assert_eq!(
        execute_request(
            owner.hwnd,
            &mut app,
            Request {
                ticket: ticket("source.archive.sound"),
                operation: actions::Operation::Focus,
                announced: false,
            },
        ),
        ffi::OK
    );
    assert_eq!(source_state(&app), view);
    for focused in [true, false, true] {
        app.focused = focused;
        publish(owner.hwnd, initial_frame(owner.hwnd, &app));
        assert_eq!(source_state(&app), view);
        RUNTIME.with(|slot| {
            let runtime = slot.borrow();
            let state = runtime.as_ref().unwrap().bridge.lock();
            assert_eq!(
                state.scene().node("source.archive.sound").unwrap().focused,
                focused
            );
            assert!(!state.scene().node("source.archive.next").unwrap().focused);
        });
    }
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.sound")),
        ffi::OK
    );
    assert!(app.sound.open && !app.book.open);
    assert_eq!(invoke(owner.hwnd, &mut app, old_next), ffi::UNAVAILABLE);
    assert!(app.audition.is_none());
    assert_eq!(app.player.read().0, Phase::Ready);
    sound::command(owner.hwnd, &mut app, 27);
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.sound.open || sound::busy(&app) {
        sound::tick(owner.hwnd, &mut app);
        assert!(Instant::now() < deadline, "Sound return did not join");
        std::thread::yield_now();
    }
    assert!(app.book.open && app.book.streams);
    assert_eq!(source_state(&app), view);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    publish(owner.hwnd, initial_frame(owner.hwnd, &app));
    assert!(scene::build(owner.hwnd, &app).scene.valid());
    RUNTIME.with(|slot| {
        let runtime = slot.borrow();
        let state = runtime.as_ref().unwrap().bridge.lock();
        assert!(state.scene().node("source.archive.next").unwrap().focused);
        assert!(!state.scene().node("source.archive.sound").unwrap().focused);
    });
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("source.archive.sound")),
        ffi::OK
    );
    app.book.archive.select(1); // A replaced source view revokes the return token.
    sound::command(owner.hwnd, &mut app, 27);
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.sound.open || sound::busy(&app) {
        sound::tick(owner.hwnd, &mut app);
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(!app.book.open);
    assert_eq!(app.book.archive.selected, 1);
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
}
