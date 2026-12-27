//! Native STA providers bind exact U05 plan consent and shared compact geometry.
use super::*;
use crate::win::data::{self, Hit, Stage};
use pianino_neon::maintenance::Mode;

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
                wide("U05 data UIA").as_ptr(),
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
fn ticket(id: &str) -> Ticket {
    RUNTIME.with(|slot| {
        let runtime = slot.borrow();
        let state = runtime
            .as_ref()
            .expect("STA provider attached")
            .bridge
            .lock();
        state
            .ticket(id)
            .unwrap_or_else(|| panic!("missing current provider {id}"))
    })
}
fn nodes() -> Vec<Node> {
    RUNTIME.with(|slot| {
        slot.borrow()
            .as_ref()
            .expect("STA provider attached")
            .bridge
            .lock()
            .scene()
            .nodes
            .clone()
    })
}
fn run(hwnd: Handle, app: &mut App, ticket: Ticket, operation: actions::Operation) -> i32 {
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
        run(hwnd, app, ticket(id), actions::Operation::Invoke),
        ffi::OK
    );
    publish(hwnd, initial_frame(hwnd, app));
}
fn setup(owner: &Owner, stage: Stage) -> App {
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.focused = true;
    app.data = Some(data::fixture(Mode::LegacyPortable, stage));
    attach(owner.0, initial_frame(owner.0, &app));
    app
}

#[test]
#[ignore = "isolated native STA UIA exact cleanup consent"]
fn native_data_confirmation_has_exact_scope_manifest_cancel_focus_and_no_source_mutation() {
    let owner = Owner::new();
    let mut app = setup(&owner, Stage::Review);
    let source = app.book.project.bytes().to_vec();
    let dirty = app.book.dirty();
    invoke(owner.0, &mut app, "data.primary");
    let current = nodes();
    let cancel = current.iter().find(|n| n.id == "data.cancel").unwrap();
    let confirm = current.iter().find(|n| n.id == "data.confirm").unwrap();
    assert!(cancel.focused && !confirm.focused && confirm.invoke && confirm.enabled);
    assert!(confirm.help.contains("3 файлов, 2050 логических байт"));
    assert!(confirm.help.contains(&"1".repeat(64)));
    assert!(
        confirm.help.contains(
            &app.data
                .as_ref()
                .unwrap()
                .root
                .as_ref()
                .unwrap()
                .display()
                .to_string()
        )
    );
    for i in 0..3 {
        let node = current
            .iter()
            .find(|n| n.id == format!("data.file.{i}"))
            .unwrap();
        assert!(node.help.contains("SHA-256 содержимого:"));
        assert!(node.help.contains("Сведения только для чтения"));
    }
    assert!(
        !current
            .iter()
            .find(|n| n.id == "data.primary")
            .unwrap()
            .enabled
    );
    // Enter is routed to the visibly focused cancellation action, not Confirm.
    let layout = app_layout(owner.0, &app);
    data::route(owner.0, &mut app, &layout, 0x100, 13, 0);
    assert_eq!(app.data.as_ref().unwrap().stage(), Stage::Review);
    assert_eq!(app.book.project.bytes(), source);
    assert_eq!(app.book.dirty(), dirty);
}

#[test]
#[ignore = "isolated native STA retained cleanup confirmation"]
fn native_data_retained_confirm_expires_even_without_intermediate_publication() {
    let owner = Owner::new();
    let mut app = setup(&owner, Stage::Confirm);
    let stale = ticket("data.confirm");
    data::accessibility_activate(owner.0, &mut app, Hit::Cancel);
    data::accessibility_activate(owner.0, &mut app, Hit::Primary);
    // No publish between Cancel and the next confirmation: serial owns consent.
    assert_eq!(
        run(owner.0, &mut app, stale, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    assert_eq!(app.data.as_ref().unwrap().stage(), Stage::Confirm);
    assert!(!app.data.as_ref().unwrap().busy());
    let stale = ticket("data.confirm");
    app.data = Some(data::fixture(Mode::LegacyPortable, Stage::Confirm));
    assert_eq!(
        run(owner.0, &mut app, stale, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    assert!(!app.data.as_ref().unwrap().busy());
}

#[test]
#[ignore = "isolated native STA cleanup category and filter authority"]
fn native_data_filtered_categories_do_not_retarget_retained_providers_or_keep_old_consent() {
    let owner = Owner::new();
    let mut app = setup(&owner, Stage::Review);
    let covers = ticket("data.category.covers");
    let search = ticket("data.search");
    assert_eq!(
        run(
            owner.0,
            &mut app,
            search,
            actions::Operation::Value("каталога".into())
        ),
        ffi::OK
    );
    publish(owner.0, initial_frame(owner.0, &app));
    assert_eq!(
        run(owner.0, &mut app, covers, actions::Operation::Toggle),
        ffi::UNAVAILABLE
    );
    let pages = ticket("data.category.pages");
    assert_eq!(
        run(owner.0, &mut app, pages, actions::Operation::Toggle),
        ffi::OK
    );
    assert!(app.data.as_ref().unwrap().plan().is_none());
    assert_eq!(app.data.as_ref().unwrap().selected, [false, true]);
    assert!(!app.data.as_ref().unwrap().enabled(Hit::Confirm, 3));
}

#[test]
#[ignore = "isolated native STA exact manifest and geometry"]
fn native_data_manifest_scroll_and_search_preserve_exact_file_authority() {
    let owner = Owner::new();
    let mut app = setup(&owner, Stage::Confirm);
    let first = ticket("data.file.0");
    let before = app.data.as_ref().unwrap().access(Hit::Confirm);
    assert_eq!(
        run(
            owner.0,
            &mut app,
            ticket("data.search"),
            actions::Operation::Value("auto-".into())
        ),
        ffi::OK
    );
    publish(owner.0, initial_frame(owner.0, &app));
    assert_eq!(
        run(owner.0, &mut app, first, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    let file = nodes().into_iter().find(|n| n.id == "data.file.2").unwrap();
    assert!(file.help.contains("Логические байты: 1026"));
    assert!(app.data.as_ref().unwrap().accepts_access(&before));
    assert_eq!(
        run(
            owner.0,
            &mut app,
            ticket("data.search"),
            actions::Operation::Value(String::new())
        ),
        ffi::OK
    );
    let panel = app.data.as_ref().unwrap();
    for dpi in [96, 120, 144, 192] {
        let layout = canvas::Layout::new(850 * dpi as i32 / 96, 500 * dpi as i32 / 96, dpi);
        for hit in [Hit::Contents, Hit::Cancel, Hit::Confirm] {
            let bounds = layout.accessible_data_rect(hit, 0);
            assert_eq!(
                layout.data_hit(
                    panel,
                    (bounds.x + bounds.width / 2.) as i32,
                    (bounds.y + bounds.height / 2.) as i32
                ),
                Some(hit)
            );
        }
    }
}

#[test]
#[ignore = "isolated native STA U05 library and migration return ownership"]
fn native_data_connected_library_and_migration_preserve_scope_editor_and_revoke_consent() {
    struct LibraryRoot(std::path::PathBuf, Option<std::ffi::OsString>);
    impl Drop for LibraryRoot {
        fn drop(&mut self) {
            // This ignored case is selected into its own native process.
            unsafe {
                if let Some(value) = self.1.take() {
                    std::env::set_var("PIANINO_LIBRARY_DIR", value);
                } else {
                    std::env::remove_var("PIANINO_LIBRARY_DIR");
                }
            }
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let path =
        std::env::temp_dir().join(format!("pianino-u05-library-route-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("keep.dat"), b"unrelated library bytes").unwrap();
    let root = LibraryRoot(path, std::env::var_os("PIANINO_LIBRARY_DIR"));
    unsafe {
        std::env::set_var("PIANINO_LIBRARY_DIR", &root.0);
    }
    let owner = Owner::new();
    let mut app = setup(&owner, Stage::Review);
    app.ci = true;
    app.book.open = true;
    app.preferences = Some(crate::shortcuts::Editor::new(app.keys));
    app.preferences.as_mut().unwrap().query = "retained shortcut filter".into();
    let source = app.book.project.bytes().to_vec();
    let dirty = app.book.dirty();
    let scope = app.data.as_ref().unwrap().root.clone();
    invoke(owner.0, &mut app, "data.primary");
    let old_confirm = ticket("data.confirm");
    app.data.as_mut().unwrap().query = "catalog".into();
    invoke(owner.0, &mut app, "data.related");
    assert_eq!(
        run(
            owner.0,
            &mut app,
            old_confirm.clone(),
            actions::Operation::Invoke
        ),
        ffi::UNAVAILABLE
    );
    invoke(owner.0, &mut app, "data.backup");
    assert_eq!(data::child_context(&app), Some("music"));
    assert!(
        nodes()
            .iter()
            .any(|n| n.id == "library.transfer.full" && n.enabled)
    );
    assert!(nodes().iter().all(|n| !n.id.starts_with("data.")));
    invoke(owner.0, &mut app, "library.transfer.leave");
    assert!(app.music.is_none());
    assert!(nodes().iter().any(|n| n.id == "data.backup" && n.focused));
    invoke(owner.0, &mut app, "data.migrate");
    assert_eq!(data::child_context(&app), Some("import"));
    assert!(nodes().iter().any(|n| n.id == "import.source"));
    assert!(nodes().iter().all(|n| !n.id.starts_with("controls.")));
    invoke(owner.0, &mut app, "import.back");
    assert!(app.import.is_none());
    assert!(nodes().iter().any(|n| n.id == "data.migrate" && n.focused));
    invoke(owner.0, &mut app, "data.back");
    let panel = app.data.as_ref().unwrap();
    assert_eq!(panel.root, scope);
    assert_eq!(panel.selected, [true, true]);
    assert_eq!(panel.query, "catalog");
    assert_eq!(panel.stage(), Stage::Idle);
    assert!(panel.plan().is_none());
    assert_eq!(
        run(owner.0, &mut app, old_confirm, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    assert_eq!(app.book.project.bytes(), source);
    assert_eq!(app.book.dirty(), dirty);
    assert!(app.book.open);
    assert_eq!(
        app.preferences.as_ref().unwrap().query,
        "retained shortcut filter"
    );
    assert_eq!(
        std::fs::read(root.0.join("keep.dat")).unwrap(),
        b"unrelated library bytes"
    );
    assert_eq!(std::fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
#[ignore = "isolated native STA U05 missing browser cannot navigate or clear"]
fn native_data_browser_choices_preserve_scope_and_explain_absent_owned_window() {
    let owner = Owner::new();
    let mut app = setup(&owner, Stage::Review);
    let source = app.book.project.bytes().to_vec();
    let scope = app.data.as_ref().unwrap().root.clone();
    invoke(owner.0, &mut app, "data.related");
    let migration = ticket("data.migrate");
    invoke(owner.0, &mut app, "data.browser");
    assert_eq!(
        run(owner.0, &mut app, migration, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    for provider in [
        "data.browser.online-sequencer",
        "data.browser.virtual-piano",
    ] {
        invoke(owner.0, &mut app, provider);
        let panel = app.data.as_ref().unwrap();
        assert_eq!(panel.root, scope);
        assert!(panel.note.contains("Сначала откройте"));
        assert!(panel.plan().is_none());
        assert!(!panel.busy());
    }
    invoke(owner.0, &mut app, "data.back");
    assert!(nodes().iter().any(|n| n.id == "data.browser" && n.focused));
    invoke(owner.0, &mut app, "data.back");
    assert!(nodes().iter().any(|n| n.id == "data.related" && n.focused));
    assert_eq!(app.book.project.bytes(), source);
    assert!(!browser_window::busy(owner.0));
}
