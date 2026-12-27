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

#[test]
#[ignore = "isolated native K01 hubs, no file selection or physical output"]
fn import_settings_and_legacy_return_through_their_existing_back_routes() {
    use pianino_neon::studio_navigation::{Action, ImportAction, Setting, SettingsPage};
    let owner = Window::new();
    let mut app = fixture();
    app.workspace.learning = true;
    app.workspace.learning_tab = workspace::LearningTab::History;
    app.workspace.focus = Some(workspace::Action::Controls);
    app.book.cursor = 2;
    app.player.cue(16_000).unwrap();
    app.frame = 16_000;
    let source = app.book.project.snapshot();
    let player = app.player.read();
    for (query, destination) in [
        ("файл папка", D::Import),
        ("миграция", D::LegacyImport),
        ("настройки приложения", D::Settings),
    ] {
        find(owner.0, &mut app, query, destination);
        let before = search_stamp(&app);
        select(owner.0, &mut app, C::OpenDestination(destination));
        assert!(app.preferences.is_none());
        assert!(opened(&app, destination));
        assert!(!poll(owner.0, &mut app));
        match destination {
            D::Import => {
                crate::win::navigation::activate(
                    owner.0,
                    &mut app,
                    Action::Import(ImportAction::Legacy),
                );
                assert!(app.import.is_some() && app.import_page);
                assert!(!app.import.as_ref().unwrap().busy());
                assert!(!poll(owner.0, &mut app));
                import::accessibility_action(owner.0, &mut app, 9).unwrap();
                assert!(app.import.is_none() && app.import_page);
                assert!(!poll(owner.0, &mut app));
                crate::win::navigation::activate(
                    owner.0,
                    &mut app,
                    Action::Import(ImportAction::Back),
                );
            }
            D::LegacyImport => {
                assert!(!app.import.as_ref().unwrap().busy());
                import::accessibility_action(owner.0, &mut app, 9).unwrap();
            }
            D::Settings => {
                crate::win::navigation::activate(
                    owner.0,
                    &mut app,
                    Action::Setting(Setting::Execution),
                );
                assert_eq!(app.settings_page, Some(SettingsPage::Execution));
                assert!(!poll(owner.0, &mut app));
                let layout = canvas::Layout::new(900, 600, 96);
                assert!(crate::win::navigation::route(
                    owner.0, &mut app, &layout, 0x100, 27, 0
                ));
                assert_eq!(app.settings_page, Some(SettingsPage::General));
                assert!(!poll(owner.0, &mut app));
                assert!(crate::win::navigation::route(
                    owner.0, &mut app, &layout, 0x100, 27, 0
                ));
                assert!(app.settings_page.is_none());
            }
            _ => unreachable!(),
        }
        assert!(poll(owner.0, &mut app));
        assert_eq!(search_stamp(&app), before);
        assert_eq!(app.preferences.as_ref().unwrap().focus, C::Find);
        assert!(app.workspace.learning);
        assert_eq!(app.workspace.learning_tab, workspace::LearningTab::History);
        assert_eq!(app.player.read(), player);
        assert!(source.matches(&app.book.project));
        assert_eq!(app.book.cursor, 2);
        select(owner.0, &mut app, C::CloseSearch);
        assert_eq!(app.workspace.focus, Some(workspace::Action::Controls));
    }
}

#[test]
#[ignore = "isolated native K01 refusal, no files, devices or companion processes"]
fn new_tool_destinations_refuse_dirty_bindings_and_changed_results() {
    let owner = Window::new();
    let mut app = fixture();
    for (query, destination) in [
        ("файл папка", D::Import),
        ("миграция", D::LegacyImport),
        ("очередь распознавание", D::Recognition),
        ("модели распознавания", D::Models),
        ("настройки приложения", D::Settings),
        ("центр уведомлений", D::NotificationCenter),
        ("настройки уведомлений", D::NotificationSettings),
        ("данные", D::Data),
    ] {
        find(owner.0, &mut app, query, destination);
        app.preferences
            .as_mut()
            .unwrap()
            .replace(sc::Bindings::empty());
        let before = search_stamp(&app);
        select(owner.0, &mut app, C::OpenDestination(destination));
        assert_eq!(search_stamp(&app), before);
        assert!(app.preferences.as_ref().unwrap().can_undo());
        assert!(app.command_search.visit.is_none());
        assert!(!app.import_page && app.import.is_none() && app.settings_page.is_none());
        app.preferences.as_mut().unwrap().undo();
        assert!(
            app.preferences
                .as_mut()
                .unwrap()
                .replace_query("ноты источник")
        );
        let changed = search_stamp(&app);
        select(owner.0, &mut app, C::OpenDestination(destination));
        assert_eq!(search_stamp(&app), changed);
        assert!(app.command_search.visit.is_none());
        assert!(!app.book.open);
        assert_eq!(app.player.repeat_snapshot().run_id, 0);
    }
}

#[test]
#[ignore = "isolated native K01 notification windows, no preference save or sound"]
fn notification_windows_keep_the_exact_search_without_applying_preferences() {
    let owner = Window::new();
    let mut app = fixture();
    let source = app.book.project.snapshot();
    let saved = app.notifications.metric(32);
    let sound = app.notifications.metric(17);
    for (query, destination, page, visible) in [
        (
            "центр уведомлений",
            D::NotificationCenter,
            notifications::Page::Center,
            6,
        ),
        (
            "настройки уведомлений",
            D::NotificationSettings,
            notifications::Page::Settings,
            7,
        ),
    ] {
        find(owner.0, &mut app, query, destination);
        let before = search_stamp(&app);
        select(owner.0, &mut app, C::OpenDestination(destination));
        if let Some(deferred) = app.notifications.take_deferred() {
            deferred.flush();
        }
        assert_eq!(search_stamp(&app), before);
        assert_eq!(app.preferences.as_ref().unwrap().focus, C::Find);
        let window = app.notifications.window(page);
        assert_ne!(window, 0);
        assert_eq!(app.notifications.metric(visible), 1);
        unsafe { SendMessageW(window, 0x10, 0, 0) };
        assert_eq!(app.notifications.metric(visible), 0);
        assert!(!poll(owner.0, &mut app));
        assert_eq!(search_stamp(&app), before);
        assert_eq!(app.notifications.metric(32), saved);
        assert_eq!(app.notifications.metric(17), sound);
        assert_eq!(app.player.repeat_snapshot().run_id, 0);
        assert!(source.matches(&app.book.project));
    }
    find(owner.0, &mut app, "данные", D::Data);
    let before = search_stamp(&app);
    select(owner.0, &mut app, C::OpenDestination(D::Data));
    assert!(app.data.is_some());
    assert!(!app.data.as_ref().unwrap().busy());
    assert!(!app.game.open && app.game.acapella.is_none());
    assert_eq!(search_stamp(&app), before);
    data::accessibility_activate(owner.0, &mut app, data::Hit::Back);
    assert!(app.data.is_none());
    assert_eq!(search_stamp(&app), before);
    assert_eq!(app.preferences.as_ref().unwrap().focus, C::Find);
    assert!(source.matches(&app.book.project));
}
