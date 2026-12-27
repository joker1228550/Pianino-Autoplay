//! Each case runs in its own native process with a one-note exercise and
//! private temporary files. No user profile, external music or endpoint.
use super::*;
use std::{
    collections::BTreeMap,
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}
struct Fixture {
    hwnd: Handle,
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "pianino-clear-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Clear current document regression").as_ptr(),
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
        Self { hwnd, root }
    }
    fn app(&self) -> App {
        // The exact-filter Windows runner launches this test in a fresh
        // process; no other thread reads environment during fixture setup.
        unsafe {
            std::env::set_var("PIANINO_RECOVERY_DIR", self.root.join("Versions"));
        }
        let app = calibrate::lifetime_tests::fixture_app();
        unsafe {
            std::env::remove_var("PIANINO_RECOVERY_DIR");
        }
        app
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn files(path: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut result = BTreeMap::new();
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            result.extend(files(&entry.path()));
        } else {
            result.insert(entry.path(), fs::read(entry.path()).unwrap());
        }
    }
    result
}
fn dirty(app: &mut App) {
    let id = app.book.project.ids()[0];
    let mut edit = app.book.project.edit(id);
    edit.transpose = 1;
    app.book.project.set(&[(id, edit)]).unwrap();
    app.book.changed();
    assert!(app.book.dirty());
}

#[test]
#[ignore = "isolated native clear confirmation keyboard and document ownership"]
fn cancel_and_covered_input_keep_the_current_document_and_transport() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let snapshot = app.book.project.snapshot();
    let player = app.player.read();
    app.workspace.more = true;
    for (width, height) in [(850, 500), (880, 520), (1366, 768)] {
        for dpi in [96, 120, 144] {
            let width = width * dpi as i32 / 96;
            let height = height * dpi as i32 / 96;
            let layout = canvas::Layout::new(width, height, dpi).with_app(&app);
            let actions = layout.accessible_workspace(&app);
            let menu = actions
                .iter()
                .filter(|(_, bounds, _)| (bounds.height - 34. * f64::from(dpi) / 96.).abs() < 1.);
            let mut rows = 0;
            for (action, bounds, _) in menu {
                rows += 1;
                assert!(bounds.y >= 0. && bounds.y + bounds.height <= f64::from(height));
                // The upper edge of the first compact row overlaps the
                // toolbar even when its centre lies below that toolbar.
                for y in [
                    bounds.y + 2. * f64::from(dpi) / 96.,
                    bounds.y + bounds.height / 2.,
                ] {
                    assert_eq!(
                        layout.workspace_hit(&app, (bounds.x + bounds.width / 2.) as i32, y as i32),
                        Some(*action),
                        "a visible menu row must own its pointer hit at {width}x{height}/{dpi}"
                    );
                }
            }
            assert!(rows >= 5);
            assert!(
                actions
                    .iter()
                    .any(|(action, _, _)| *action == Action::Clear)
            );
        }
    }
    app.workspace.more = false;
    activate(fixture.hwnd, &mut app, Action::Clear);
    let first = serial(&app).unwrap();
    assert_eq!(app.workspace.focus, Some(Action::ClearCancel(first)));
    let layout = app_layout(fixture.hwnd, &app);
    assert_eq!(layout.accessible_workspace(&app).len(), 2);
    // A covered note/open shortcut must not mutate or replace the document.
    assert!(route(fixture.hwnd, &mut app, &layout, 0x100, 0x4f, 0));
    assert!(route(fixture.hwnd, &mut app, &layout, 0x102, 0x41, 0));
    assert!(snapshot.matches(&app.book.project));
    assert_eq!(app.player.read(), player);
    assert!(route(fixture.hwnd, &mut app, &layout, 0x100, 13, 0));
    assert!(!opened(&app));
    assert!(snapshot.matches(&app.book.project));
    assert!(app.history.store().unwrap().list().unwrap().is_empty());
    assert_eq!(app.workspace.focus, Some(Action::More));
    open(fixture.hwnd, &mut app);
    assert_ne!(serial(&app), Some(first));
    confirm(fixture.hwnd, &mut app, first);
    cancel(fixture.hwnd, &mut app, first);
    assert!(opened(&app) && snapshot.matches(&app.book.project));
    assert!(route(fixture.hwnd, &mut app, &layout, 0x100, 27, 0));
    assert!(!opened(&app));
}

#[test]
#[ignore = "isolated native clear transaction with recovery and unchanged library"]
fn confirmed_dirty_clear_preserves_original_library_and_exact_recovery() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let original = app.book.project.bytes().to_vec();
    let source = fixture.root.join("owned-note.mid");
    fs::write(&source, &original).unwrap();
    let library_path = fixture.root.join("Music");
    let mut library = crate::library::Library::open(library_path.clone()).unwrap();
    library
        .add(vec![(
            source.clone(),
            pianino_midi::project_file::sha256(&original),
        )])
        .unwrap();
    let row = &library.songs()[0];
    app.music_link = Some((row.id, row.digest));
    let before = files(&library_path);
    dirty(&mut app);
    let recovery = app.book.recovery_bytes().unwrap();
    open(fixture.hwnd, &mut app);
    let owner = serial(&app).unwrap();
    assert!(description(&app).contains("Несохранённые"));
    assert!(app.history.store().unwrap().list().unwrap().is_empty());
    confirm(fixture.hwnd, &mut app, owner);
    assert!(!opened(&app) && app.book.is_home());
    assert!(app.book.project.song().notes.is_empty());
    assert!(app.music_link.is_none());
    assert_eq!(app.duration, 0);
    assert_eq!(app.player.read(), (Phase::Ready, 0));
    assert_eq!(app.title, "Нет открытой композиции");
    assert_eq!(files(&library_path), before);
    assert_eq!(fs::read(&source).unwrap(), original);
    let store = app.history.store().unwrap();
    let entries = store.list().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].reason, crate::recovery::Reason::Switch);
    assert_eq!(store.load(&entries[0]).unwrap(), recovery);
    confirm(fixture.hwnd, &mut app, owner);
    assert_eq!(app.history.store().unwrap().list().unwrap().len(), 1);
}

#[test]
#[ignore = "isolated native clear failure keeps the real source and retryable confirmation"]
fn failed_recovery_write_keeps_current_source_and_does_not_claim_clear() {
    let fixture = Fixture::new();
    fs::write(fixture.root.join("Versions"), b"directory unavailable").unwrap();
    let mut app = fixture.app();
    dirty(&mut app);
    let snapshot = app.book.project.snapshot();
    let before = app.book.recovery_bytes().unwrap();
    let player = app.player.read();
    open(fixture.hwnd, &mut app);
    let owner = serial(&app).unwrap();
    confirm(fixture.hwnd, &mut app, owner);
    assert!(opened(&app) && !app.book.is_home());
    assert!(snapshot.matches(&app.book.project));
    assert_eq!(app.book.recovery_bytes().unwrap(), before);
    assert_eq!(app.player.read(), player);
    assert!(app.hud_error.is_some());
    assert_eq!(serial(&app), Some(owner));
    cancel(fixture.hwnd, &mut app, owner);
    assert!(!opened(&app) && snapshot.matches(&app.book.project));
}

#[test]
#[ignore = "isolated native stale clear owner and source revision refusal"]
fn replaced_or_edited_source_revokes_old_confirmation_without_clearing_new_book() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    open(fixture.hwnd, &mut app);
    let first = serial(&app).unwrap();
    dirty(&mut app);
    let changed = app.book.project.snapshot();
    assert!(!enabled(&app, Action::ClearConfirm(first)));
    confirm(fixture.hwnd, &mut app, first);
    assert!(changed.matches(&app.book.project));
    let layout = app_layout(fixture.hwnd, &app);
    assert!(route(fixture.hwnd, &mut app, &layout, 0x100, 13, 0));
    assert!(!opened(&app) && changed.matches(&app.book.project));
    open(fixture.hwnd, &mut app);
    let second = serial(&app).unwrap();
    let same_bytes = app.book.project.bytes().to_vec();
    app.book = crate::notes::Book::read(Path::new("replacement.mid"), &same_bytes).unwrap();
    let replacement = app.book.project.snapshot();
    assert!(!enabled(&app, Action::ClearConfirm(second)));
    confirm(fixture.hwnd, &mut app, second);
    assert!(replacement.matches(&app.book.project));
    assert!(route(fixture.hwnd, &mut app, &layout, 0x100, 13, 0));
    assert!(!opened(&app));
    assert!(replacement.matches(&app.book.project));
    assert!(app.history.store().unwrap().list().unwrap().is_empty());
}

#[test]
#[ignore = "isolated native clear admission and explicit pointer action"]
fn confirmation_refuses_busy_state_but_keeps_cancel_and_explicit_pointer_confirm() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    open(fixture.hwnd, &mut app);
    let owner = serial(&app).unwrap();
    app.state = Phase::Playing;
    assert!(!enabled(&app, Action::ClearConfirm(owner)));
    assert!(enabled(&app, Action::ClearCancel(owner)));
    confirm(fixture.hwnd, &mut app, owner);
    assert!(!app.book.is_home());
    app.state = Phase::Ready;
    let layout = app_layout(fixture.hwnd, &app);
    let (_, rect, _) = layout
        .accessible_workspace(&app)
        .into_iter()
        .find(|(a, _, _)| *a == Action::ClearConfirm(owner))
        .unwrap();
    let lp = ((rect.y + rect.height / 2.) as isize) << 16 | (rect.x + rect.width / 2.) as isize;
    assert!(route(fixture.hwnd, &mut app, &layout, 0x201, 0, lp));
    assert!(app.book.is_home());
}
