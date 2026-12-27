use super::*;

struct Fixture {
    state: State,
    root: PathBuf,
}

impl Fixture {
    fn new(case: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "pianino-quick-{case}-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        let mut state = State::from_directory(Some(root.clone()));
        // These are library metadata only. No existing music is loaded.
        state
            .library_mut()
            .unwrap()
            .add(
                (1..=24)
                    .map(|n| {
                        (
                            root.join(format!(
                                "{} {n:02}.mid",
                                if n % 2 == 0 {
                                    "Серия"
                                } else {
                                    "Другое"
                                }
                            )),
                            [n; 32],
                        )
                    })
                    .collect(),
            )
            .unwrap();
        state.rebuild();
        state.query = "СЕРИЯ".into();
        state.filter_rows();
        state.select(7, 3);
        state.first = 6;
        state.changed = state.selected.map(|id| (id, [99; 32]));
        state.remove = state.selected;
        Self { state, root }
    }

    fn completed_import(&mut self) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        let path = self.root.join("Серия новая.mid");
        let task = std::thread::spawn(move || Ok(vec![(path, [77; 32])]));
        while !task.is_finished() {
            std::thread::yield_now();
        }
        self.state.import = Some((cancel.clone(), task));
        cancel
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[derive(Debug, Eq, PartialEq)]
struct View {
    query: String,
    rows: Vec<Id>,
    positions: HashMap<Id, usize>,
    selected: Option<Id>,
    first: usize,
    changed: Option<(Id, [u8; 32])>,
    remove: Option<Id>,
}

impl View {
    fn capture(state: &State) -> Self {
        Self {
            query: state.query.clone(),
            rows: state.rows.clone(),
            positions: state.positions.clone(),
            selected: state.selected,
            first: state.first,
            changed: state.changed,
            remove: state.remove,
        }
    }
}

#[test]
fn deferred_open_ready_keeps_pinned_id_and_filtered_view() {
    let mut fixture = Fixture::new("ready");
    let state = &mut fixture.state;
    let id = state.selected.unwrap();
    state.pending = Some((id, Instant::now()));
    state.performance_after_load = Some(id);
    let before = View::capture(state);

    assert_eq!(state.finish_pending(false), Some(id));
    assert!(state.pending.is_none());
    assert_eq!(state.performance_after_load, Some(id));
    assert_eq!(View::capture(state), before);
    assert_eq!(state.filter_description(), "Фильтр по названию: СЕРИЯ");
    assert_eq!(state.finish_pending(false), None);
}

#[test]
fn deferred_open_timeout_or_hidden_panel_keeps_filtered_view() {
    for case in ["timeout", "hidden"] {
        let mut fixture = Fixture::new(case);
        let state = &mut fixture.state;
        let id = state.selected.unwrap();
        state.pending = Some((id, Instant::now()));
        state.performance_after_load = Some(id);
        let before = View::capture(state);

        assert_eq!(state.finish_pending(true), Some(id));
        assert!(state.pending.is_none());
        assert_eq!(state.performance_after_load, None);
        assert_eq!(View::capture(state), before);
    }
}

#[test]
fn disabled_navigation_does_not_change_selection_viewport_or_row_intents() {
    let navigation = [
        Navigation::Relative(-1),
        Navigation::Relative(1),
        Navigation::Relative(-3),
        Navigation::Relative(3),
        Navigation::First,
        Navigation::Last,
        Navigation::Row(0),
    ];
    for busy in ["pending", "import", "loading"] {
        let mut fixture = Fixture::new(busy);
        if busy == "import" {
            fixture.completed_import();
        }
        let state = &mut fixture.state;
        if busy == "pending" {
            state.pending = Some((state.selected.unwrap(), Instant::now()));
        }
        let before = View::capture(state);
        for action in navigation {
            assert!(!state.enabled(Command::Row(0), busy == "loading"));
            assert!(
                !state.navigate(action, 3, busy == "loading"),
                "{busy}: {action:?} must be rejected"
            );
            assert_eq!(View::capture(state), before, "{busy}: {action:?}");
        }
    }
}

#[test]
fn escape_cancels_pending_open_without_clearing_the_filter() {
    let mut fixture = Fixture::new("escape-pending");
    let state = &mut fixture.state;
    let id = state.selected.unwrap();
    state.pending = Some((id, Instant::now()));
    state.performance_after_load = Some(id);
    state.notice("Переключаем композицию…", false);
    let before = View::capture(state);

    assert!(state.escape_operation_or_filter());
    assert!(state.pending.is_none());
    assert_eq!(state.performance_after_load, None);
    assert_eq!(state.message, "Переключение отменено");
    assert!(!state.error);
    assert_eq!(View::capture(state), before);
    assert_eq!(state.finish_pending(false), None);

    // Only a later explicit Escape, with no operation left to cancel,
    // clears the applied search.
    assert!(state.escape_operation_or_filter());
    assert!(state.query.is_empty());
    assert_eq!(state.filter_description(), "");
    assert_eq!(state.len(), 24);
    assert_eq!(state.selected, before.selected);
    assert_eq!(state.first, before.first);
    assert!(!state.escape_operation_or_filter());
}

#[test]
fn escape_cancels_finished_unjoined_import_before_owner_commit() {
    let mut fixture = Fixture::new("escape-import");
    let cancel = fixture.completed_import();
    let state = &mut fixture.state;
    let before = View::capture(state);
    let songs = state.library().unwrap().songs().to_vec();
    let index = std::fs::read(fixture.root.join("music.pnlib")).unwrap();
    assert!(!state.can_open());

    assert!(state.escape_operation_or_filter());
    assert!(cancel.load(Ordering::Relaxed));
    assert_eq!(state.message, "Отменяем добавление…");
    assert!(!state.can_open(), "worker still belongs to the owner");
    assert_eq!(View::capture(state), before);
    state.poll_import();
    assert!(state.can_open());
    assert_eq!(state.message, "Добавление отменено");
    assert_eq!(state.library().unwrap().songs(), songs);
    assert_eq!(Library::open(fixture.root.clone()).unwrap().songs(), songs);
    assert_eq!(
        std::fs::read(fixture.root.join("music.pnlib")).unwrap(),
        index
    );
    assert_eq!(View::capture(state), before);
}

#[test]
fn admitted_navigation_keeps_filtered_order_and_reveals_the_selected_row() {
    let mut fixture = Fixture::new("navigate");
    let state = &mut fixture.state;
    let cases = [
        (Navigation::Relative(-1), 6, 6),
        (Navigation::Relative(3), 9, 7),
        (Navigation::First, 0, 0),
        (Navigation::Last, 11, 9),
        (Navigation::Row(4), 4, 4),
        (Navigation::Relative(isize::MAX), 11, 9),
        (Navigation::Relative(isize::MIN), 0, 0),
    ];
    let query = state.query.clone();
    let rows = state.rows.clone();
    for (navigation, index, first) in cases {
        assert!(state.navigate(navigation, 3, false));
        assert_eq!(state.selected, Some(rows[index]));
        assert_eq!(state.first, first);
        assert_eq!(state.query, query);
        assert_eq!(state.rows, rows);
        assert_eq!(state.changed, None);
        assert_eq!(state.remove, None);
    }
    state.changed = state.selected.map(|id| (id, [98; 32]));
    state.remove = state.selected;
    let before = View::capture(state);
    assert!(state.navigate(Navigation::Row(0), 3, false));
    assert_eq!(
        View::capture(state),
        before,
        "same selected row retains its intents"
    );
}

#[test]
fn navigation_rejects_missing_rows_and_zero_viewport_without_mutation() {
    let mut fixture = Fixture::new("invalid-navigation");
    let state = &mut fixture.state;
    let before = View::capture(state);
    for navigation in [
        Navigation::First,
        Navigation::Row(3),
        Navigation::Relative(1),
    ] {
        assert!(!state.navigate(navigation, 0, false));
        assert_eq!(View::capture(state), before);
    }
    for row in [state.len(), usize::MAX] {
        assert!(!state.navigate(Navigation::Row(row), 3, false));
        assert_eq!(View::capture(state), before);
    }
    state.query = "Нет таких записей".into();
    state.filter_rows();
    let empty = View::capture(state);
    assert!(empty.rows.is_empty() && empty.selected.is_none());
    for navigation in [
        Navigation::First,
        Navigation::Last,
        Navigation::Relative(1),
        Navigation::Row(0),
    ] {
        assert!(!state.navigate(navigation, 3, false));
        assert_eq!(View::capture(state), empty);
    }
}

#[test]
fn active_editors_keep_navigation_disabled() {
    for kind in [EditKind::Search, EditKind::Rename] {
        let mut fixture = Fixture::new("editor-navigation");
        let state = &mut fixture.state;
        match kind {
            EditKind::Search => state.searching = true,
            EditKind::Rename => state.rename = Some("Новое имя".into()),
        }
        let before = View::capture(state);
        assert!(!state.navigate(Navigation::First, 3, false));
        assert_eq!(View::capture(state), before);
    }
}

#[test]
fn pending_completion_returns_original_id_even_if_external_state_changed() {
    let mut fixture = Fixture::new("pinned");
    let state = &mut fixture.state;
    let id = state.selected.unwrap();
    state.pending = Some((id, Instant::now()));
    state.selected = state.rows.first().copied();
    assert_ne!(state.selected, Some(id));
    let before = View::capture(state);
    assert_eq!(state.finish_pending(false), Some(id));
    assert_eq!(View::capture(state), before);
}

#[test]
fn running_import_cancel_retains_view_until_owner_observes_worker_exit() {
    let mut fixture = Fixture::new("running-import");
    let path = fixture.root.join("Серия новая.mid");
    let cancel = Arc::new(AtomicBool::new(false));
    let (release, barrier) = std::sync::mpsc::channel();
    let task = std::thread::spawn(move || {
        barrier.recv().unwrap();
        Ok(vec![(path, [77; 32])])
    });
    let state = &mut fixture.state;
    state.import = Some((cancel.clone(), task));
    let before = View::capture(state);
    let songs = state.library().unwrap().songs().to_vec();
    assert!(state.escape_operation_or_filter());
    state.poll_import();
    assert!(cancel.load(Ordering::Relaxed));
    assert!(!state.can_open());
    assert_eq!(View::capture(state), before);
    release.send(()).unwrap();
    while !state.import.as_ref().unwrap().1.is_finished() {
        std::thread::yield_now();
    }
    state.poll_import();
    assert!(state.can_open());
    assert_eq!(state.library().unwrap().songs(), songs);
    assert_eq!(View::capture(state), before);
}

#[test]
fn successful_import_commits_once_and_keeps_applied_filter_and_selection() {
    let mut fixture = Fixture::new("successful-import");
    fixture.completed_import();
    let state = &mut fixture.state;
    let before = View::capture(state);
    state.poll_import();
    assert!(state.can_open());
    assert_eq!(state.library().unwrap().songs().len(), 25);
    assert_eq!(state.len(), before.rows.len() + 1);
    assert_eq!(&state.rows[..before.rows.len()], before.rows);
    assert_eq!(state.query, before.query);
    assert_eq!(state.selected, before.selected);
    assert_eq!(state.first, before.first);
    assert!(state.selected_song().is_some());
    let committed = View::capture(state);
    state.poll_import();
    assert_eq!(View::capture(state), committed);
    assert_eq!(
        Library::open(fixture.root.clone()).unwrap().songs().len(),
        25
    );
}

#[test]
fn cancelled_compact_import_keeps_a_real_reader_failure_and_preserves_the_index() {
    let mut fixture = Fixture::new("import-failure-after-cancel");
    let before = std::fs::read(fixture.root.join("music.pnlib")).unwrap();
    let selection = View::capture(&fixture.state);
    let cancel = Arc::new(AtomicBool::new(false));
    let (release, barrier) = std::sync::mpsc::channel();
    let task = std::thread::spawn(move || {
        barrier
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        Err("Последний файл повреждён".to_string())
    });
    fixture.state.import = Some((cancel, task));
    fixture.state.escape_operation_or_filter();
    release.send(()).unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while fixture.state.import.is_some() {
        assert!(Instant::now() < deadline);
        fixture.state.poll_import();
        std::thread::yield_now();
    }
    assert!(fixture.state.error);
    assert_eq!(fixture.state.message, "Последний файл повреждён");
    assert_eq!(View::capture(&fixture.state), selection);
    assert_eq!(
        std::fs::read(fixture.root.join("music.pnlib")).unwrap(),
        before
    );
}

#[test]
fn compact_import_explicit_cancel_result_is_not_a_decode_error() {
    let mut fixture = Fixture::new("import-cancel-outcome");
    let before = std::fs::read(fixture.root.join("music.pnlib")).unwrap();
    let cancel = Arc::new(AtomicBool::new(true));
    let task = std::thread::spawn(|| Err(crate::library_import::CANCELLED.to_string()));
    fixture.state.import = Some((cancel, task));
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while fixture.state.import.is_some() {
        assert!(Instant::now() < deadline);
        fixture.state.poll_import();
        std::thread::yield_now();
    }
    assert!(!fixture.state.error);
    assert_eq!(fixture.state.message, "Добавление отменено");
    assert_eq!(
        std::fs::read(fixture.root.join("music.pnlib")).unwrap(),
        before
    );
}

#[test]
fn compact_import_close_joins_real_fault_before_replaying_only_an_ordinary_close() {
    for ordinary in [false, true] {
        let mut fixture = Fixture::new("import-window-close");
        let before = std::fs::read(fixture.root.join("music.pnlib")).unwrap();
        let view = View::capture(&fixture.state);
        let source = fixture.root.join("broken.mid");
        let original = b"invalid local SMF fixture";
        std::fs::write(&source, original).unwrap();
        let read_source = source.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let observed = cancel.clone();
        let (ready, wait_ready) = std::sync::mpsc::channel();
        let (release, wait_release) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let result = crate::library_import::prepare(vec![read_source], &observed, |_, _| {});
            ready.send(result.as_ref().err().cloned()).unwrap();
            wait_release
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            result
        });
        fixture.state.import = Some((cancel.clone(), worker));
        let error = wait_ready
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .expect("the actual local MIDI reader must reject invalid SMF");
        assert_ne!(error, crate::library_import::CANCELLED);
        assert!(fixture.state.request_import_close(ordinary));
        assert!(cancel.load(Ordering::Acquire));
        assert_eq!(fixture.state.has_pending_import_close(), ordinary);
        assert!(!fixture.state.take_import_close());
        fixture.state.poll_import();
        assert!(fixture.state.import.is_some(), "reader must remain owned");
        release.send(()).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while fixture.state.import.is_some() {
            assert!(Instant::now() < deadline);
            fixture.state.poll_import();
            std::thread::yield_now();
        }
        assert!(fixture.state.error);
        assert_eq!(fixture.state.message, error);
        assert_eq!(fixture.state.has_pending_import_close(), ordinary);
        assert_eq!(View::capture(&fixture.state), view);
        assert_eq!(std::fs::read(&source).unwrap(), original);
        assert_eq!(
            std::fs::read(fixture.root.join("music.pnlib")).unwrap(),
            before
        );
        assert_eq!(fixture.state.take_import_close(), ordinary);
        assert!(!fixture.state.has_pending_import_close());
        assert!(!fixture.state.take_import_close());
        assert!(!fixture.state.request_import_close(true));
    }
}

#[test]
fn compact_import_completed_success_is_revoked_without_promoting_an_updater_close() {
    for requests in [&[false][..], &[true], &[false, true], &[true, false]] {
        let mut fixture = Fixture::new("import-close-success");
        let before = std::fs::read(fixture.root.join("music.pnlib")).unwrap();
        let view = View::capture(&fixture.state);
        let cancel = fixture.completed_import();
        for (index, &ordinary) in requests.iter().enumerate() {
            assert!(fixture.state.request_import_close(ordinary));
            assert_eq!(
                fixture.state.has_pending_import_close(),
                requests[..=index].contains(&true)
            );
            assert!(!fixture.state.take_import_close());
        }
        assert!(cancel.load(Ordering::Acquire));
        fixture.state.poll_import();
        assert!(fixture.state.import.is_none());
        assert!(!fixture.state.error);
        assert_eq!(fixture.state.message, "Добавление отменено");
        // A read-only busy/close check, including one from the updater,
        // cannot consume this separate ordinary intent after the join.
        assert_eq!(
            fixture.state.has_pending_import_close(),
            requests.contains(&true)
        );
        assert_eq!(View::capture(&fixture.state), view);
        assert_eq!(
            std::fs::read(fixture.root.join("music.pnlib")).unwrap(),
            before
        );
        assert_eq!(fixture.state.take_import_close(), requests.contains(&true));
        assert!(!fixture.state.has_pending_import_close());
        assert!(!fixture.state.take_import_close());
    }
}

#[test]
fn compact_import_owner_teardown_cancels_and_joins_its_reader() {
    let mut state = State::from_directory(None);
    let cancel = Arc::new(AtomicBool::new(false));
    let observed = cancel.clone();
    let finished = Arc::new(AtomicBool::new(false));
    let exited = finished.clone();
    let task = std::thread::spawn(move || {
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while !observed.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        exited.store(true, Ordering::Release);
        Err(crate::library_import::CANCELLED.into())
    });
    state.import = Some((cancel, task));
    drop(state);
    assert!(finished.load(Ordering::Acquire));
}

#[test]
fn search_editor_cancel_restores_applied_view_and_menu_escape_keeps_it() {
    let mut fixture = Fixture::new("editor-cancel");
    let state = &mut fixture.state;
    state.changed = None;
    state.remove = None;
    let before = View::capture(state);
    state.open_editor();
    state.search_before = Some((state.query.clone(), state.selected, state.first));
    state.searching = true;
    assert!(state.set_edit_value(EditKind::Search, "Другое"));
    assert_ne!(state.selected, before.selected);
    state.cancel_edit();
    assert_eq!(View::capture(state), before);
    state.more = true;
    state.pending = Some((state.selected.unwrap(), Instant::now()));
    assert!(state.escape_operation_or_filter());
    assert!(!state.more);
    assert!(
        state.pending.is_some(),
        "first Escape only dismisses the menu"
    );
    assert_eq!(View::capture(state), before);
}

#[test]
fn cached_title_filter_preserves_order_and_unicode_at_library_limit() {
    let index: Vec<_> = (1..=10_000)
        .map(|id| {
            (
                id,
                format!(
                    "Песня {id:05} {}",
                    if id % 10 == 0 {
                        "🎹 Альфа"
                    } else {
                        "Бета"
                    }
                )
                .to_lowercase(),
            )
        })
        .collect();
    let mut search = CompactTitleIndex::default();
    search.reset(index);
    let mut rows = Vec::new();
    search.filter("", &mut rows);
    assert_eq!(rows.len(), 10_000);
    search.filter("АЛЬФА 🎹", &mut rows);
    assert_eq!(rows.len(), 1_000);
    search.filter("песня 00010", &mut rows);
    assert_eq!(rows, [10]);
    search.filter("нет такой", &mut rows);
    assert!(rows.is_empty());
    search.filter("🎹", &mut rows);
    assert!(rows.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(valid_edit(EditKind::Rename, &"🎹".repeat(256)));
    assert!(!valid_edit(EditKind::Rename, &"🎹".repeat(257)));
    assert!(!valid_edit(EditKind::Search, &"a".repeat(97)));
    assert!(!valid_edit(EditKind::Rename, "bad\nline"));
    assert_eq!(EditAction::Value.next(false), EditAction::Accept);
    assert_eq!(EditAction::Value.next(true), EditAction::Cancel);
}
