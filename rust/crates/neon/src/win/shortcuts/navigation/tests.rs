//! Isolated native navigation-owner controls.
use super::*;

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}

struct Window(Handle);
impl Window {
    fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Command navigation regression").as_ptr(),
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
impl Drop for Window {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

fn fixture() -> App {
    let mut app = calibrate::lifetime_tests::fixture_app();
    // Isolated repeated test pulses make the view scrollable without using
    // a score, protected recording, external file, or an output device.
    let mut track = Vec::new();
    for _ in 0..9 {
        track.extend([0, 144, 60, 70, 96, 128, 60, 0]);
    }
    track.extend([0, 255, 47, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
    bytes.extend((track.len() as u32).to_be_bytes());
    bytes.extend(track);
    app.book = crate::notes::Book::read(Path::new("navigation-pulses.mid"), &bytes).unwrap();
    app.chart = Chart::new(app.book.project.song());
    app
}

fn find(hwnd: Handle, app: &mut App, query: &str, destination: D) {
    search(hwnd, app);
    let editor = app.preferences.as_mut().unwrap();
    assert!(editor.replace_query(query));
    for _ in 0..editor.match_count() {
        if editor.selected_destination() == Some(destination) {
            break;
        }
        editor.cycle(false);
    }
    assert_eq!(editor.selected_destination(), Some(destination));
    assert_eq!(requirement(app, destination), None);
}

fn search_stamp(app: &App) -> (String, usize, usize, Vec<usize>, sc::Bindings) {
    let editor = app.preferences.as_ref().unwrap();
    (
        editor.query.clone(),
        editor.cursor,
        editor.group,
        editor.matches.clone(),
        editor.draft,
    )
}

#[test]
#[ignore = "isolated native App navigation, no physical audio or external media"]
fn quiet_notes_roundtrip_preserves_query_document_cursor_and_original_focus() {
    let owner = Window::new();
    let mut app = fixture();
    app.workspace.learning = true;
    app.workspace.learning_tab = workspace::LearningTab::History;
    app.workspace.focus = Some(workspace::Action::Controls);
    app.focus = Some(playback::SEEK_FOCUS);
    app.book.field = 3;
    app.book.cursor = 1;
    app.book.scroll_to(4, 2);
    assert_eq!(app.book.first_row(2), 4);
    app.player.cue(16_000).unwrap();
    app.frame = 16_000;
    let source = app.book.project.snapshot();
    let player = app.player.read();
    let run_id = app.player.repeat_snapshot().run_id;
    find(owner.0, &mut app, "ноты источник", D::Notes);
    let search = search_stamp(&app);
    let layout = canvas::Layout::new(900, 600, 96);
    // Keyboard reaches exactly the same navigation operation as pointer/UIA.
    panel_key(owner.0, &mut app, &layout, 13, false, false);
    assert!(app.book.open && app.preferences.is_none());
    assert!(source.matches(&app.book.project));
    assert_eq!(app.player.read(), player);
    assert_eq!(app.player.repeat_snapshot().run_id, run_id);
    assert!(app.audition.is_none());
    source::handle(owner.0, &mut app, 27);
    assert!(!app.book.open);
    assert!(poll(owner.0, &mut app));
    assert_eq!(search_stamp(&app), search);
    assert_eq!(app.preferences.as_ref().unwrap().focus, C::Find);
    assert!(source.matches(&app.book.project));
    assert_eq!(app.book.field, 3);
    assert_eq!(app.book.cursor, 1);
    assert_eq!(app.book.first_row(2), 4);
    select(owner.0, &mut app, C::CloseSearch);
    assert!(app.preferences.is_none());
    assert!(app.workspace.learning);
    assert_eq!(app.workspace.learning_tab, workspace::LearningTab::History);
    assert_eq!(app.workspace.focus, Some(workspace::Action::Controls));
    assert_eq!(app.focus, Some(playback::SEEK_FOCUS));
    assert_eq!(app.player.read(), player);
    assert_eq!(app.player.repeat_snapshot().run_id, run_id);
}

#[test]
#[ignore = "isolated native App navigation, no physical audio or external media"]
fn dirty_or_changed_result_refuses_navigation_without_losing_editor() {
    let owner = Window::new();
    let mut app = fixture();
    find(owner.0, &mut app, "ноты источник", D::Notes);
    app.preferences
        .as_mut()
        .unwrap()
        .replace(sc::Bindings::empty());
    let before = search_stamp(&app);
    assert_eq!(
        requirement(&app, D::Notes),
        Some("Сначала сохраните или отмените изменения клавиш")
    );
    select(owner.0, &mut app, C::OpenDestination(D::Notes));
    assert_eq!(search_stamp(&app), before);
    assert!(!app.book.open && app.command_search.visit.is_none());
    assert!(app.preferences.as_ref().unwrap().can_undo());
    app.preferences.as_mut().unwrap().undo();
    assert_eq!(requirement(&app, D::Notes), None);
    assert!(app.preferences.as_mut().unwrap().replace_query("версии"));
    let next = search_stamp(&app);
    select(owner.0, &mut app, C::OpenDestination(D::Notes));
    assert_eq!(search_stamp(&app), next);
    assert!(!app.book.open);
    assert_eq!(requirement(&app, D::Versions), None);
    select(owner.0, &mut app, C::ClearSearch);
    assert_eq!(
        app.preferences.as_ref().unwrap().matches,
        (0..sc::COUNT).collect::<Vec<_>>()
    );
    assert_eq!(app.keys, sc::Bindings::default());
    assert_eq!(app.player.read().0, Phase::Ready);
}

#[test]
#[ignore = "isolated native App navigation, no physical audio or external media"]
fn reopened_source_or_explicit_departure_cannot_restore_a_stale_search() {
    let owner = Window::new();
    let mut app = fixture();
    find(owner.0, &mut app, "ноты источник", D::Notes);
    select(owner.0, &mut app, C::OpenDestination(D::Notes));
    assert!(app.command_search.visit.is_some());
    let bytes = app.book.project.bytes().to_vec();
    app.book = crate::notes::Book::read(Path::new("reopened.mid"), &bytes).unwrap();
    assert!(!poll(owner.0, &mut app));
    assert!(app.preferences.is_none() && app.command_search.origin.is_none());
    find(owner.0, &mut app, "обучение", D::Learning);
    select(owner.0, &mut app, C::OpenDestination(D::Learning));
    assert!(app.workspace.learning && app.command_search.visit.is_some());
    workspace::activate(
        owner.0,
        &mut app,
        workspace::Action::Navigate(workspace::Destination::Studio),
    );
    assert!(!poll(owner.0, &mut app));
    assert!(app.preferences.is_none() && app.command_search.origin.is_none());
    assert_eq!(app.player.read().0, Phase::Ready);
}

#[test]
#[ignore = "isolated native App navigation, no physical audio or external media"]
fn learning_back_returns_the_exact_search_without_starting_a_lesson() {
    let owner = Window::new();
    let mut app = fixture();
    app.workspace.focus = Some(workspace::Action::Controls);
    find(owner.0, &mut app, "обучение", D::Learning);
    let before = search_stamp(&app);
    let source = app.book.project.snapshot();
    let run_id = app.player.repeat_snapshot().run_id;
    select(owner.0, &mut app, C::OpenDestination(D::Learning));
    assert!(app.workspace.learning && app.preferences.is_none());
    assert!(app.practice.as_ref().is_none_or(|t| !t.active));
    workspace::activate(
        owner.0,
        &mut app,
        workspace::Action::Learning(workspace::LearningControl::Back),
    );
    assert!(poll(owner.0, &mut app));
    assert_eq!(search_stamp(&app), before);
    assert_eq!(app.player.repeat_snapshot().run_id, run_id);
    assert_eq!(app.player.read().0, Phase::Ready);
    assert!(source.matches(&app.book.project));
    select(owner.0, &mut app, C::CloseSearch);
    assert!(!app.workspace.learning);
    assert_eq!(app.workspace.focus, Some(workspace::Action::Controls));
}

#[test]
#[ignore = "isolated native modal ownership, no physical audio or external media"]
fn native_modal_owner_blocks_open_and_return_until_its_outer_drain() {
    let owner = Window::new();
    let panel = Window::new();
    let mut app = fixture();
    assert!(modal_owner::close_guard());
    find(owner.0, &mut app, "ноты источник", D::Notes);
    assert!(modal_owner::claim(owner.0, panel.0));
    assert!(!modal_owner::close_guard());
    let before = search_stamp(&app);
    assert_eq!(
        requirement(&app, D::Notes),
        Some("Закройте текущую панель и завершите ввод")
    );
    select(owner.0, &mut app, C::OpenDestination(D::Notes));
    assert_eq!(search_stamp(&app), before);
    assert!(!app.book.open);
    modal_owner::request(panel.0);
    assert!(requirement(&app, D::Notes).is_some());
    modal_owner::drain();
    assert!(modal_owner::close_guard());
    assert_eq!(requirement(&app, D::Notes), None);
    select(owner.0, &mut app, C::OpenDestination(D::Notes));
    source::handle(owner.0, &mut app, 27);
    let another = Window::new();
    assert!(modal_owner::claim(owner.0, another.0));
    assert!(!poll(owner.0, &mut app));
    assert!(app.preferences.is_none() && app.command_search.visit.is_some());
    modal_owner::request(another.0);
    assert!(!poll(owner.0, &mut app));
    modal_owner::drain();
    assert!(poll(owner.0, &mut app));
    assert_eq!(search_stamp(&app), before);
    assert_eq!(app.player.repeat_snapshot().run_id, 0);
}

#[test]
#[ignore = "isolated native App navigation, no physical audio or external media"]
fn tracks_back_returns_directly_to_its_retained_search() {
    let owner = Window::new();
    let mut app = fixture();
    find(owner.0, &mut app, "Дорожки и варианты", D::Tracks);
    let before = search_stamp(&app);
    let source = app.book.project.snapshot();
    select(owner.0, &mut app, C::OpenDestination(D::Tracks));
    assert!(app.book.open && app.book.rack.is_some());
    source::handle(owner.0, &mut app, 27);
    assert!(app.book.rack.is_none());
    assert!(poll(owner.0, &mut app));
    assert!(!app.book.open);
    assert_eq!(search_stamp(&app), before);
    assert!(source.matches(&app.book.project));
    assert_eq!(app.player.repeat_snapshot().run_id, 0);
}
