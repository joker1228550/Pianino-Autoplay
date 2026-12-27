//! Restore a selected history form through real UIA tickets, without a fetch.
use super::*;
use crate::catalog::{Query, SourceId};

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
        let apartment = browser::Apartment::enter().unwrap();
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Catalog history").as_ptr(),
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
        let state = runtime.as_ref().unwrap().bridge.lock();
        let node = state
            .scene()
            .nodes
            .iter()
            .find(|node| node.id == id || node.id.starts_with(&format!("{id}.")))
            .unwrap_or_else(|| panic!("catalog ticket missing: {id}"));
        state.ticket(&node.id).unwrap()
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
fn panel(online: &Query, vp: &Query) -> Panel {
    let mut panel = Panel::new(true, None);
    panel
        .session
        .history_mut()
        .remember(online.clone())
        .unwrap();
    panel.session.history_mut().remember(vp.clone()).unwrap();
    panel.tab = 2;
    panel.focus = Hit::Tab(2);
    panel
}

#[test]
#[ignore = "isolated native catalog history UIA owners and no implicit search"]
fn native_history_restore_rejects_changed_selection_and_reopened_owner_without_searching() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let original = app.book.project.snapshot();
    let mut online = Query::new(SourceId::OnlineSequencer, "Saved MIDI exercise").unwrap();
    online.sort = 4;
    online.period = 2;
    online.filter = 1;
    online.page = 3;
    let vp = Query::new(SourceId::VirtualPiano, "Saved letter exercise").unwrap();
    app.catalog = Some(panel(&online, &vp));
    attach(owner.hwnd, initial_frame(owner.hwnd, &app));
    let frame = build(owner.hwnd, &app);
    let restore_node = frame.scene.node("catalog.restore-query").unwrap();
    assert_eq!(restore_node.name, "Восстановить запрос");
    assert!(restore_node.enabled && restore_node.invoke && !restore_node.offscreen);
    assert!(
        restore_node
            .help
            .contains("Поиск и загрузка не запускаются")
    );
    assert_eq!(
        frame.scene.node("catalog.go").unwrap().name,
        "Восстановить и найти"
    );
    let history = app
        .catalog
        .as_ref()
        .unwrap()
        .session
        .history()
        .encode()
        .unwrap();
    let restore = ticket("catalog.restore-query");
    let go = ticket("catalog.go");
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("catalog.row.2.1")),
        ffi::OK
    );
    assert_eq!(invoke(owner.hwnd, &mut app, restore), ffi::UNAVAILABLE);
    assert_eq!(invoke(owner.hwnd, &mut app, go), ffi::UNAVAILABLE);
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("catalog.restore-query")),
        ffi::OK
    );
    let current = app.catalog.as_ref().unwrap();
    assert_eq!(current.query, online);
    assert_eq!(current.focus, Hit::Search);
    assert!(!current.busy() && !current.polls());
    assert!(current.session.view().page.is_none());
    assert_eq!(current.session.history().encode().unwrap(), history);
    let frame = build(owner.hwnd, &app);
    assert!(frame.scene.valid());
    assert_eq!(
        frame.scene.node("catalog.search").unwrap().value.as_deref(),
        Some(online.search.as_str())
    );
    assert!(
        !frame
            .scene
            .nodes
            .iter()
            .any(|node| node.id.starts_with("catalog.row.1."))
    );
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("catalog.tab.2")),
        ffi::OK
    );
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("catalog.restore-query")),
        ffi::OK
    );
    assert_eq!(app.catalog.as_ref().unwrap().query, vp);
    assert!(!app.catalog.as_ref().unwrap().polls());
    assert_eq!(
        invoke(owner.hwnd, &mut app, ticket("catalog.tab.2")),
        ffi::OK
    );
    let previous_owner = ticket("catalog.restore-query");
    app.catalog = Some(panel(&online, &vp));
    assert_eq!(
        invoke(owner.hwnd, &mut app, previous_owner),
        ffi::UNAVAILABLE
    );
    assert_eq!(invoke(owner.hwnd, &mut app, ticket("catalog.go")), ffi::OK);
    let current = app.catalog.as_ref().unwrap();
    assert_eq!(current.query, vp);
    assert!(current.session.view().loading && current.busy());
    assert!(original.matches(&app.book.project));
    app.catalog = None;
}
