use super::*;
use std::fs;

#[test]
fn clear_shown_collection_keeps_hidden_rows_sources_and_other_collection_membership() {
    let (dir, mut lib, mut view) = four("clear-shown-set");
    let set = lib.create_set("Концерт", &[1, 2, 3, 4]).unwrap();
    let other = lib.create_set("Другая", &[1, 2, 3, 4]).unwrap();
    for song in lib.songs() {
        fs::write(&song.path, b"preserved source").unwrap();
    }
    lib.edit_tags(&[1, 2, 3], "Сцена", crate::library::TagEdit::Add)
        .unwrap();
    lib.favorite(&[1, 2, 4], true).unwrap();
    lib.verify(&[2], true).unwrap();
    view.set = Some(set);
    view.query = "СЦЕНА".into();
    view.favorites = true;
    view.unchecked = true;
    view.rebuild(&lib, None);
    assert_eq!(view.visible_ids(&lib), [1]);
    let plan = view.clear_plan(&lib).unwrap();
    assert_eq!(plan.len(), 1);
    assert!(plan.description().contains("показанные записи (1)"));
    plan.apply(&mut lib).unwrap();
    assert_eq!(lib.ordered_ids(Some(set)), [2, 3, 4]);
    assert_eq!(lib.ordered_ids(Some(other)), [1, 2, 3, 4]);
    assert_eq!(lib.songs().len(), 4);
    for song in lib.songs() {
        assert_eq!(fs::read(&song.path).unwrap(), b"preserved source");
    }
    lib.undo_exclude().unwrap();
    assert_eq!(lib.ordered_ids(Some(set)), [1, 2, 3, 4]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clear_shown_is_the_full_filtered_result_across_pages_independent_of_marks() {
    let (dir, mut lib, mut view) = four("clear-pages");
    view.rebuild(&lib, Some(4));
    view.scroll_to(2, 2);
    assert_eq!(view.ids(), [4]);
    let plan = view.clear_plan(&lib).unwrap();
    assert_eq!(plan.len(), 4);
    assert!(plan.description().contains("всю библиотеку (4)"));
    plan.apply(&mut lib).unwrap();
    assert!(lib.songs().is_empty());
    lib.undo().unwrap();
    assert_eq!(lib.songs().len(), 4);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clear_shown_library_does_not_expand_a_filtered_result() {
    let (dir, mut lib, mut view) = four("clear-filter");
    view.query = "Апрель".into();
    view.filter(&lib, None);
    let plan = view.clear_plan(&lib).unwrap();
    assert_eq!(plan.len(), 1);
    plan.apply(&mut lib).unwrap();
    assert_eq!(
        lib.songs().iter().map(|s| s.id).collect::<Vec<_>>(),
        [1, 3, 4]
    );
    lib.undo().unwrap();
    assert_eq!(lib.songs().len(), 4);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clear_shown_plan_preview_is_read_only_and_filter_changes_require_a_different_plan() {
    let (dir, lib, mut view) = four("clear-preview");
    let original = fs::read(dir.join("music.pnlib")).unwrap();
    view.query = "Март".into();
    view.filter(&lib, None);
    let first = view.clear_plan(&lib).unwrap();
    view.query = "Январь".into();
    view.filter(&lib, None);
    let second = view.clear_plan(&lib).unwrap();
    assert_ne!(first, second);
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), original);
    assert_eq!(lib.songs().len(), 4);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clear_shown_refuses_a_stale_view_and_a_changed_confirmed_revision() {
    let (dir, mut lib, view) = four("clear-stale");
    let plan = view.clear_plan(&lib).unwrap();
    lib.remove(&[1, 2, 3]).unwrap();
    let before = fs::read(dir.join("music.pnlib")).unwrap();
    assert!(view.clear_plan(&lib).is_err());
    assert!(plan.apply(&mut lib).is_err());
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
    assert_eq!(lib.songs().iter().map(|s| s.id).collect::<Vec<_>>(), [4]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clear_shown_refuses_a_concurrent_index_write_even_when_memory_is_unchanged() {
    let (dir, mut lib, view) = four("clear-concurrent");
    let plan = view.clear_plan(&lib).unwrap();
    let mut concurrent = Library::open(dir.clone()).unwrap();
    concurrent.rename(1, "Новое название").unwrap();
    let before = fs::read(dir.join("music.pnlib")).unwrap();
    assert!(plan.apply(&mut lib).is_err());
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
    assert_eq!(Library::open(dir.clone()).unwrap().songs().len(), 4);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clear_shown_empty_filtered_collection_cannot_remove_hidden_members() {
    let (dir, mut lib, mut view) = four("clear-empty");
    let set = lib.create_set("Концерт", &[1, 2, 3, 4]).unwrap();
    view.set = Some(set);
    view.query = "несуществующее название".into();
    view.rebuild(&lib, None);
    assert!(view.clear_plan(&lib).is_err());
    assert_eq!(lib.ordered_ids(Some(set)), [1, 2, 3, 4]);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn metadata_save_retains_independent_cursor_marks_and_active_filters() {
    let dir = std::env::temp_dir().join(format!("pn-metadata-view-{}", std::process::id()));
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(
        ["Z", "B", "C"]
            .into_iter()
            .enumerate()
            .map(|(i, title)| (dir.join(format!("{title}.mid")), [i as u8; 32]))
            .collect(),
    )
    .unwrap();
    let mut view = View {
        alphabetical: true,
        query: ".mid".into(),
        ..Default::default()
    };
    view.rebuild(&lib, Some(3));
    view.set_mark(1, true);
    let marks = view.ids();
    let mut draft = lib.metadata_draft(&[1, 3]).unwrap();
    draft.rename("A").unwrap();
    lib.save_metadata(&draft).unwrap();
    view.metadata_saved(&lib);
    assert_eq!(view.selected(&lib), Some(3));
    assert_eq!(view.ids(), marks);
    assert_eq!(view.query, ".mid");
    assert!(view.alphabetical);
    view.unchecked = true;
    view.filter(&lib, Some(3));
    view.set_mark(1, true);
    lib.verify(&[1, 3], true).unwrap();
    view.metadata_saved(&lib);
    assert_eq!(view.visible_ids(&lib), [2]);
    assert!(view.ids().is_empty());
    assert!(view.unchecked);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn metadata_and_favorite_changes_retain_independent_viewport_until_the_user_navigates() {
    let (dir, mut lib, mut view) = four("annotation-viewport");
    view.set_mark(3, true);
    let selection = (view.current, view.anchor, view.ids());
    view.scroll_to(2, 2);
    assert_eq!(view.first_row(2), 2);
    lib.favorite(&view.ids(), true).unwrap();
    view.metadata_saved(&lib);
    assert_eq!((view.current, view.anchor, view.ids()), selection);
    assert_eq!(view.first_row(2), 2);
    view.select(&lib, 1, false, false);
    assert_eq!(view.first_row(2), 0);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn scrolling_keeps_marks_cursor_order_and_resets_on_navigation_or_filter() {
    let dir = std::env::temp_dir().join(format!("pn-view-scroll-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(
        (0..25)
            .map(|i| (dir.join(format!("row-{i:02}.mid")), [i + 1; 32]))
            .collect(),
    )
    .unwrap();
    let mut v = View::default();
    v.rebuild(&lib, None);
    v.select(&lib, 1, true, false);
    let original = (v.current, v.anchor, v.ids(), v.visible_ids(&lib));
    v.scroll_to(usize::MAX, 6);
    assert_eq!(v.first_row(6), 19);
    assert_eq!(
        (v.current, v.anchor, v.ids(), v.visible_ids(&lib)),
        original
    );
    assert_eq!(v.first_row(10), 15); // A larger resized view remains in range.
    v.select(&lib, v.current, true, false);
    assert_eq!(v.first_row(6), 0); // Re-selecting the same cursor also follows it.
    v.scroll_to(19, 6);
    v.query = "row-00".into();
    v.filter(&lib, None);
    assert_eq!(v.first_row(6), 0);
    assert_eq!(v.rows.len(), 1);
    v.reset_filters(&lib);
    v.scroll_to(19, 6);
    v.resort(&lib);
    assert_eq!(v.first_row(6), 0);
    v.query = "missing".into();
    v.filter(&lib, None);
    v.scroll_to(usize::MAX, 6);
    assert_eq!(v.first_row(6), 0);
    assert!(v.ids().is_empty());
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn sort_retains_reverse_range_and_all_is_limited_to_visible_rows() {
    let dir = std::env::temp_dir().join(format!("pn-view-sort-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    let mut v = View::default();
    v.rebuild(&lib, None);
    v.toggle_all(&lib);
    v.resort(&lib);
    v.reset_filters(&lib);
    assert!(!v.all_marked() && v.ids().is_empty() && v.selected(&lib).is_none());
    v.resort(&lib);
    lib.add(
        ["Я 🎹", "Б 🎹", "Г 🎹", "А 🎹", "Д 🎹", "В"]
            .into_iter()
            .enumerate()
            .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
            .collect(),
    )
    .unwrap();
    let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
    lib.favorite(&[ids[0], ids[1], ids[2], ids[3], ids[5]], true)
        .unwrap();
    v.favorites = true;
    v.query = "🎹".into();
    v.rebuild(&lib, Some(ids[3]));
    v.select(&lib, 1, false, true);
    assert_eq!(v.ids(), ids[1..=3]);
    v.resort(&lib);
    assert_eq!(v.rows, [3, 1, 2, 0]);
    assert_eq!(v.ids(), ids[1..=3]);
    assert_eq!((v.anchor, v.current), (0, 1));
    v.select(&lib, 3, false, true);
    v.resort(&lib);
    assert_eq!((v.anchor, v.current), (3, 0));
    assert_eq!(v.selected(&lib), Some(ids[0]));
    assert!(v.all_marked());
    v.resort(&lib);
    v.select(&lib, 2, false, true);
    assert_eq!(v.ids(), ids[1..=3]);
    v.toggle_all(&lib);
    assert!(v.all_marked());
    assert_eq!(v.ids(), ids[..4]);
    v.toggle_all(&lib);
    v.resort(&lib);
    assert!(v.ids().is_empty() && !v.all_marked());
    assert_eq!(v.selected(&lib), Some(ids[2]));
    v.resort(&lib);
    v.toggle_all(&lib);
    v.reset_filters(&lib);
    assert!(v.query.is_empty() && !v.favorites && v.alphabetical);
    assert_eq!(v.rows, [3, 1, 5, 2, 4, 0]);
    assert_eq!(v.ids(), [ids[2]]);
    assert_eq!((v.current, v.anchor), (3, 3));
    v.query = "нет совпадений".into();
    v.filter(&lib, None);
    v.toggle_all(&lib);
    assert!(!v.all_marked());
    v.reset_filters(&lib);
    assert_eq!(v.ids(), [ids[3]]);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn filter_sort_and_group_actions_track_ids_and_clear_hidden_targets() {
    let dir = std::env::temp_dir().join(format!("pn-view-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    let files = ["Янтарь 🎹", "Альт", "Бас", "Голос"]
        .into_iter()
        .enumerate()
        .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
        .collect();
    lib.add(files).unwrap();
    let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
    let mut v = View::default();
    v.rebuild(&lib, None);
    v.alphabetical = true;
    v.filter(&lib, Some(ids[0]));
    assert_eq!(v.current, 3);
    v.select(&lib, 1, false, true);
    assert_eq!(v.marked.len(), 3);
    assert!(!v.marked.contains(&ids[1]));
    v.query = "🎹 ЯНТ".into();
    v.filter(&lib, None);
    assert_eq!(v.ids(), [ids[0]]);
    lib.favorite(&v.ids(), true).unwrap();
    v.favorites = true;
    v.query.clear();
    v.rebuild(&lib, None);
    assert_eq!(v.rows.len(), 1);
    v.query = "Другое".into();
    v.filter(&lib, None);
    assert!(v.marked.is_empty() && v.unique(&lib).is_err());
    v.query.clear();
    v.favorites = false;
    v.alphabetical = false;
    v.filter(&lib, None);
    assert_eq!(v.rows, [0, 1, 2, 3]);
    v.select(&lib, 1, true, false);
    v.select(&lib, 0, true, false);
    assert_eq!(v.unique(&lib).unwrap().id, ids[1]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn metadata_selection_follows_visible_order_and_reapplies_all_filters() {
    let dir = std::env::temp_dir().join(format!("pn-view-details-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(
        ["Январь", "Июнь", "Май", "Март"]
            .into_iter()
            .enumerate()
            .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
            .collect(),
    )
    .unwrap();
    let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
    lib.edit_tags(&ids, "Концерт, Полночь", crate::library::TagEdit::Add)
        .unwrap();
    lib.verify(&ids[1..2], true).unwrap();
    lib.favorite(&ids[..3], true).unwrap();
    let mut v = View {
        query: "ПОЛНОЧЬ Концерт mid".into(),
        favorites: true,
        unchecked: true,
        ..View::default()
    };
    v.rebuild(&lib, None);
    v.resort(&lib);
    v.toggle_all(&lib);
    let order: Vec<_> = v.marked_songs(&lib).iter().map(|s| s.id).collect();
    assert_eq!(order, [ids[2], ids[0]]);
    lib.rename_group(&order, "Вальс").unwrap();
    v.rebuild(&lib, Some(ids[0]));
    assert_eq!(v.current, 1);
    assert_eq!(v.song(&lib, 0).unwrap().title, "Вальс 01");
    lib.verify(&order, true).unwrap();
    v.rebuild(&lib, Some(ids[0]));
    assert!(v.rows.is_empty() && v.marked.is_empty());
    v.reset_filters(&lib);
    assert!(!v.unchecked && v.rows.len() == 4 && v.marked.len() == 1);
    v.query = "02 январь концерт".into();
    v.filter(&lib, None);
    assert_eq!(v.ids(), [ids[0]]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn active_set_intersects_tags_favorites_review_and_keeps_hidden_rows_out() {
    let dir = std::env::temp_dir().join(format!("pn-view-sets-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(
        ["Я", "А", "Б", "Ж", "К", "М"]
            .into_iter()
            .enumerate()
            .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
            .collect(),
    )
    .unwrap();
    let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
    let set = lib.create_set("Концерт", &ids[..5]).unwrap();
    lib.edit_tags(
        &[ids[0], ids[1], ids[2], ids[3], ids[5]],
        "Сцена",
        crate::library::TagEdit::Add,
    )
    .unwrap();
    lib.favorite(&[ids[0], ids[1], ids[2], ids[4], ids[5]], true)
        .unwrap();
    lib.verify(&[ids[2]], true).unwrap();
    let mut v = View {
        query: "СЦЕНА".into(),
        favorites: true,
        unchecked: true,
        set: Some(set),
        ..View::default()
    };
    v.rebuild(&lib, None);
    v.toggle_all(&lib);
    v.resort(&lib);
    assert_eq!(v.rows, [1, 0]);
    assert_eq!(v.ids(), ids[..2]);
    lib.exclude(set, &v.ids()).unwrap();
    v.filter(&lib, None);
    assert!(v.rows.is_empty() && v.ids().is_empty());
    assert_eq!(v.set, Some(set));
    lib.undo_exclude().unwrap();
    v.filter(&lib, Some(ids[0]));
    assert_eq!(v.rows, [1, 0]);
    assert_eq!(v.ids(), [ids[0]]);
    lib.delete_set(set).unwrap();
    v.filter(&lib, Some(ids[0]));
    assert_eq!(v.set, None);
    assert_eq!(v.rows, [1, 5, 0]);
    assert_eq!(v.ids(), [ids[0]]);
    v.reset_filters(&lib);
    assert_eq!(v.rows.len(), 6);
    assert!(v.alphabetical);
    fs::remove_dir_all(dir).unwrap();
}

fn four(case: &str) -> (std::path::PathBuf, Library, View) {
    let dir = std::env::temp_dir().join(format!("pn-view-{case}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(
        ["Январь", "Апрель", "Март", "Декабрь"]
            .into_iter()
            .enumerate()
            .map(|(i, n)| (dir.join(format!("{n}.mid")), [i as u8 + 1; 32]))
            .collect(),
    )
    .unwrap();
    let mut view = View::default();
    view.rebuild(&lib, Some(2));
    (dir, lib, view)
}

#[test]
fn moving_one_mark_keeps_focus_range_anchor_and_both_edges() {
    let (dir, mut lib, mut v) = four("move");
    // Ctrl removes the mark at the cursor, leaving the original mark on 2.
    v.select(&lib, 0, true, false);
    v.select(&lib, 0, true, false);
    assert_eq!(v.selected(&lib), Some(1));
    assert_eq!(v.ids(), [2]);
    v.reorder(&mut lib, true).unwrap();
    assert_eq!(v.visible_ids(&lib), [1, 3, 2, 4]);
    assert_eq!(v.selected(&lib), Some(2));
    assert_eq!((v.current, v.anchor), (2, 2));
    v.reorder(&mut lib, true).unwrap();
    assert!(v.reorder(&mut lib, true).is_err());
    assert_eq!(v.visible_ids(&lib), [1, 3, 4, 2]);
    assert_eq!(v.ids(), [2]);
    v.resort(&lib);
    assert_eq!(v.visible_ids(&lib), [2, 4, 3, 1]);
    assert_eq!((v.current, v.anchor), (0, 0));
    v.select(&lib, 2, false, true);
    v.resort(&lib);
    assert_eq!(v.visible_ids(&lib), [1, 3, 4, 2]);
    assert_eq!(v.ids(), [2, 3, 4]);
    assert_eq!((v.current, v.anchor), (1, 3));
    v.select(&lib, 0, false, false);
    assert!(v.reorder(&mut lib, false).is_err());
    assert_eq!(v.visible_ids(&lib), [1, 3, 4, 2]);
    assert_eq!(v.ids(), [1]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn collection_and_library_keep_independent_orders_across_masks() {
    let (dir, mut lib, mut v) = four("set-order");
    let a = lib.create_set("Первая", &[1, 3, 4]).unwrap();
    let b = lib.create_set("Вторая", &[1, 3, 4]).unwrap();
    lib.favorite(&[1, 3], true).unwrap();
    lib.verify(&[1], true).unwrap();
    v.reorder(&mut lib, true).unwrap();
    v.set = Some(a);
    v.filter(&lib, Some(3));
    v.reorder(&mut lib, false).unwrap();
    assert_eq!(v.visible_ids(&lib), [3, 1, 4]);
    assert_eq!(v.selected(&lib), Some(3));
    assert_eq!(v.ids(), [3]);
    v.query = "MID".into();
    v.favorites = true;
    v.filter(&lib, Some(1));
    assert_eq!(v.visible_ids(&lib), [3, 1]);
    v.unchecked = true;
    v.filter(&lib, None);
    assert_eq!(v.visible_ids(&lib), [3]);
    v.query.clear();
    v.favorites = false;
    v.unchecked = false;
    v.filter(&lib, None);
    v.resort(&lib);
    assert_eq!(v.visible_ids(&lib), [4, 3, 1]);
    v.resort(&lib);
    assert_eq!(v.visible_ids(&lib), [3, 1, 4]);
    // A song awaiting library undo occupies a slot but is not a row.
    lib.remove(&[1]).unwrap();
    v.rebuild(&lib, Some(3));
    assert_eq!(v.visible_ids(&lib), [3, 4]);
    v.reorder(&mut lib, true).unwrap();
    assert_eq!(v.visible_ids(&lib), [4, 3]);
    lib.undo().unwrap();
    v.rebuild(&lib, Some(3));
    assert_eq!(v.visible_ids(&lib), [4, 1, 3]);
    assert_eq!(v.current, 2);
    v.set = Some(b);
    v.filter(&lib, None);
    assert_eq!(v.visible_ids(&lib), [1, 3, 4]);
    v.reset_filters(&lib);
    assert_eq!(v.visible_ids(&lib), [1, 3, 2, 4]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn saved_visible_repertoire_uses_all_filtered_rows_not_only_marks() {
    let (dir, mut lib, mut view) = four("saved-visible");
    let source = lib.create_set("Источник", &[1, 3, 4]).unwrap();
    lib.favorite(&[1, 3], true).unwrap();
    view.set = Some(source);
    view.filter(&lib, Some(1));
    view.favorites = true;
    view.filter(&lib, Some(1));
    view.resort(&lib);
    let displayed = view.visible_ids(&lib);
    assert_eq!(displayed, [3, 1]);
    assert_eq!(view.ids(), [1]);
    let saved = lib
        .create_set_from_visible("Репертуар", &displayed)
        .unwrap();

    let lib = Library::open(dir.clone()).unwrap();
    let mut fresh = View {
        set: Some(saved),
        ..View::default()
    };
    fresh.filter(&lib, None);
    assert_eq!(fresh.visible_ids(&lib), displayed);
    assert_eq!(lib.ordered_ids(Some(source)), [1, 3, 4]);
    assert_eq!(lib.ordered_ids(None), [1, 2, 3, 4]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn filters_empty_and_multiple_marks_cannot_move_or_change_focus() {
    let (dir, mut lib, mut v) = four("masks");
    lib.favorite(&[2], true).unwrap();
    let before = fs::read(dir.join("music.pnlib")).unwrap();
    for (query, favorites, unchecked, alphabetical) in [
        ("АПР", false, false, false),
        (" ", false, false, false),
        ("", true, false, false),
        ("", false, true, false),
        ("", false, false, true),
    ] {
        v.query = query.into();
        v.favorites = favorites;
        v.unchecked = unchecked;
        v.alphabetical = alphabetical;
        v.filter(&lib, Some(2));
        assert_eq!(v.ids(), [2]);
        let pos = (v.current, v.anchor);
        let rows = v.visible_ids(&lib);
        for down in [false, true] {
            assert!(v.reorder(&mut lib, down).is_err());
            assert_eq!(v.visible_ids(&lib), rows);
            assert_eq!(v.ids(), [2]);
            assert_eq!((v.current, v.anchor), pos);
        }
    }
    v.resort(&lib);
    v.toggle_all(&lib);
    assert!(v.reorder(&mut lib, true).is_err());
    v.toggle_all(&lib);
    assert!(v.reorder(&mut lib, false).is_err());
    assert_eq!(v.visible_ids(&lib), [1, 2, 3, 4]);
    v.select(&lib, 1, false, false);
    fs::write(dir.join("music.pnlib.writing"), b"busy").unwrap();
    assert!(v.reorder(&mut lib, true).is_err());
    assert_eq!(v.visible_ids(&lib), [1, 2, 3, 4]);
    assert_eq!(v.ids(), [2]);
    assert_eq!((v.current, v.anchor), (1, 1));
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

// Preserve the original two-stage lookup as an independent A/B oracle.
fn previous_rows(lib: &Library, set: Option<Id>) -> Vec<usize> {
    let songs = lib.songs();
    lib.ordered_ids(set)
        .into_iter()
        .enumerate()
        .filter_map(|(i, id)| {
            if songs[i].id == id {
                Some(i)
            } else {
                songs.binary_search_by_key(&id, |s| s.id).ok()
            }
        })
        .collect()
}

fn direct_rows(lib: &Library, set: Option<Id>, dst: &mut Vec<usize>) {
    dst.clear();
    lib.for_each_ordered_row(set, |row| dst.push(row));
}

#[test]
fn direct_order_matches_previous_rows_after_remove_exclude_and_reopen() {
    let (dir, mut lib, mut view) = four("direct-order");
    let a = lib.create_set("Три", &[1, 3, 4]).unwrap();
    let b = lib.create_set("Все", &[1, 2, 3, 4]).unwrap();
    lib.shift_song(None, 3, false).unwrap();
    lib.shift_song(Some(a), 4, false).unwrap();
    lib.shift_song(Some(b), 2, false).unwrap();
    let mut actual = Vec::new();
    let compare = |lib: &Library, actual: &mut Vec<usize>| {
        for scope in [None, Some(a), Some(b), Some(u64::MAX)] {
            direct_rows(lib, scope, actual);
            assert_eq!(*actual, previous_rows(lib, scope));
        }
    };
    compare(&lib, &mut actual);
    lib.remove(&[1, 4]).unwrap();
    compare(&lib, &mut actual);
    lib = Library::open(dir.clone()).unwrap();
    compare(&lib, &mut actual);
    lib.undo().unwrap();
    lib.exclude(a, &[3]).unwrap();
    compare(&lib, &mut actual);
    lib.undo_exclude().unwrap();
    compare(&lib, &mut actual);
    lib.delete_set(b).unwrap();
    compare(&lib, &mut actual);

    view.set = Some(a);
    view.rebuild(&lib, Some(4));
    assert_eq!(view.rows, previous_rows(&lib, Some(a)));
    assert_eq!(view.ids(), [4]);
    assert_eq!(view.selected(&lib), Some(4));
    let before = fs::read(dir.join("music.pnlib")).unwrap();
    for _ in 0..20 {
        view.filter(&lib, Some(4));
        assert_eq!(view.rows, previous_rows(&lib, Some(a)));
    }
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "explicit large library A/B measurement on CI"]
fn measured_ordered_row_traversal_10000() {
    use std::{hint::black_box, time::Instant};

    let dir = std::env::temp_dir().join(format!("pn-view-order-ab-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    let count = 10_000u64;
    lib.add(
        (1..=count)
            .map(|id| {
                let mut digest = [0; 32];
                digest[..8].copy_from_slice(&id.to_le_bytes());
                (dir.join(format!("Композиция-{id:05}.mid")), digest)
            })
            .collect(),
    )
    .unwrap();
    assert_eq!(lib.songs().len(), count as usize);
    let ids: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
    let set = lib
        .create_set(
            "Нечётные",
            &ids.iter().step_by(2).copied().collect::<Vec<_>>(),
        )
        .unwrap();
    // Compare four distinct real index states, including persistent manual
    // order, a sparse named set and a removed group in both orders.
    for case in 0..4 {
        if case == 1 {
            lib.shift_song(None, ids[100], true).unwrap();
            lib.shift_song(Some(set), ids[200], true).unwrap();
        }
        if case == 3 {
            lib.remove(&ids[100..500]).unwrap();
            lib = Library::open(dir.clone()).unwrap();
        }
        let scope = (case >= 2).then_some(set);
        let expected = previous_rows(&lib, scope);
        let mut dst = Vec::with_capacity(expected.len());
        direct_rows(&lib, scope, &mut dst);
        assert_eq!(dst, expected);
        let index = fs::read(dir.join("music.pnlib")).unwrap();
        let mut timings = [Vec::new(), Vec::new()];
        for trial in 0..5 {
            for old in if trial % 2 == 0 {
                [true, false]
            } else {
                [false, true]
            } {
                let start = Instant::now();
                for _ in 0..100 {
                    if old {
                        dst.clear();
                        // The previous view reused its output allocation,
                        // but had to allocate and fill a separate ID vector.
                        let songs = lib.songs();
                        dst.extend(lib.ordered_ids(scope).into_iter().enumerate().filter_map(
                            |(i, id)| {
                                if songs[i].id == id {
                                    Some(i)
                                } else {
                                    songs.binary_search_by_key(&id, |s| s.id).ok()
                                }
                            },
                        ));
                    } else {
                        direct_rows(&lib, scope, &mut dst);
                    }
                    assert_eq!(dst, expected);
                    black_box(&dst);
                }
                let ns = start.elapsed().as_nanos();
                println!(
                    "LIBRARY_ORDER_TRIAL case={case} trial={trial} old={old} elapsed_ns={ns} rows={} passes=100",
                    expected.len()
                );
                timings[usize::from(!old)].push(ns);
            }
        }
        for arm in &mut timings {
            arm.sort_unstable();
        }
        assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), index);
        println!(
            "LIBRARY_ORDER_RESULT case={case} old_ns={} direct_ns={} rows={} exact=true",
            timings[0][2],
            timings[1][2],
            expected.len()
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

// A deliberately independent, allocation-heavy oracle for the exact old
// display order, metadata filters, Unicode normalization and query rules.
fn full_filter_oracle(lib: &Library, view: &View) -> Vec<usize> {
    let songs = lib.songs();
    let words = view.query.to_lowercase();
    let terms: Vec<_> = words.split_whitespace().collect();
    let mut rows = previous_rows(lib, view.set);
    if view.alphabetical {
        // Old alphabetical ordering is stable ID order for equal titles,
        // irrespective of the manual order within this collection.
        rows.sort_unstable();
        rows.sort_by_cached_key(|&i| songs[i].title.to_lowercase());
    }
    rows.retain(|&i| {
        let song = &songs[i];
        let name = song.path.file_name().unwrap_or_default().to_string_lossy();
        let mut text = format!("{} {name}", song.title);
        for tag in lib.tags(song.id) {
            text.push(' ');
            text.push_str(tag);
        }
        (!view.favorites || song.favorite)
            && (!view.unchecked || !lib.checked(song.id))
            && terms.iter().all(|word| text.to_lowercase().contains(word))
    });
    rows
}

#[test]
fn indexed_refinement_and_revision_match_full_search_after_all_mutations() {
    let (dir, mut lib, mut view) = four("revision-filter");
    let set = lib.create_set("Концерт", &[1, 2, 4]).unwrap();
    lib.edit_tags(&[1, 2], "СЦЕНА, 🎹", crate::library::TagEdit::Add)
        .unwrap();
    let cases = [
        ("", false, false, None, false),
        ("м", false, false, None, false),
        ("ма", false, false, None, false),
        ("мар", false, false, None, false),
        ("м", false, false, None, false),
        ("MID сц", false, false, None, false),
        ("сцена mid", false, false, None, false),
        ("🎹 СЦЕНА", false, false, Some(set), true),
        ("🎹", true, false, Some(set), true),
        ("", false, true, Some(set), true),
        ("", false, false, None, true),
    ];
    for phase in 0..7 {
        match phase {
            1 => lib.rename_group(&[2, 1], "Концерт").unwrap(),
            2 => lib.favorite(&[1, 2], true).unwrap(),
            3 => lib.verify(&[2], true).unwrap(),
            4 => lib.exclude(set, &[2]).unwrap(),
            5 => lib.remove(&[1]).unwrap(),
            6 => {
                lib.undo().unwrap();
                lib.undo_exclude().unwrap();
                lib = Library::open(dir.clone()).unwrap();
            }
            _ => {}
        }
        for (query, favorites, unchecked, scope, alphabetical) in cases {
            view.query = query.into();
            view.favorites = favorites;
            view.unchecked = unchecked;
            view.set = scope;
            view.alphabetical = alphabetical;
            let keep = view.selected(&lib);
            view.filter(&lib, keep);
            assert_eq!(view.rows, full_filter_oracle(&lib, &view));
            let wanted = keep
                .filter(|id| view.visible_ids(&lib).contains(id))
                .or_else(|| view.song(&lib, 0).map(|s| s.id));
            assert_eq!(view.selected(&lib), wanted);
            assert_eq!(view.ids(), wanted.into_iter().collect::<Vec<_>>());
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn different_directory_and_revision_cannot_reuse_indexed_rows() {
    let (dir, lib, mut view) = four("stamp-a");
    let other = dir.with_extension("other");
    fs::create_dir(&other).unwrap();
    // First bind the exact same index bytes in another directory; a
    // portable relative path can resolve under a different root.
    fs::copy(dir.join("music.pnlib"), other.join("music.pnlib")).unwrap();
    let mut alternate = Library::open(other.clone()).unwrap();
    assert_eq!(lib.view_stamp().1, alternate.view_stamp().1);
    view.filter(&alternate, None);
    assert_eq!(
        view.search.stamp.as_ref().unwrap().0.as_path(),
        alternate.view_stamp().0
    );
    let ids: Vec<_> = alternate.songs().iter().map(|s| s.id).collect();
    alternate.remove(&ids).unwrap();
    alternate
        .add(vec![(other.join("Другая.mid"), [17; 32])])
        .unwrap();
    view.query = "Другая".into();
    view.filter(&alternate, None);
    assert_eq!(view.visible_ids(&alternate), [alternate.songs()[0].id]);
    view.filter(&lib, None);
    assert!(view.rows.is_empty());
    fs::remove_dir_all(other).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "paired actual 10000-row search and refinement workload"]
fn measured_indexed_search_10000() {
    use std::{hint::black_box, time::Instant};
    let dir = std::env::temp_dir().join(format!("pn-view-index-ab-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(
        (1..=10_000u64)
            .map(|id| {
                let mut digest = [0; 32];
                digest[..8].copy_from_slice(&id.to_le_bytes());
                (dir.join(format!("Композиция-{id:05}.mid")), digest)
            })
            .collect(),
    )
    .unwrap();
    let queries = [
        "",
        "Ком",
        "Композиция-0",
        "Композиция-00",
        "Композиция-001",
        "Композиция-0012",
        "Композиция-001",
        "mid 001",
        "",
        "композиция-099",
        "композиция-0999",
        "несуществующий",
        "",
    ];
    let mut control = View::default();
    control.rebuild(&lib, None);
    let expected: Vec<_> = queries
        .iter()
        .map(|q| {
            control.query = (*q).into();
            full_filter_oracle(&lib, &control)
        })
        .collect();
    let normalized = control.search.normalized.clone();
    let mut timings = [Vec::new(), Vec::new()];
    for pair in 0..5 {
        for arm in [pair % 2, 1 - pair % 2] {
            let mut view = View::default();
            view.rebuild(&lib, None);
            let start = Instant::now();
            for _ in 0..100 {
                for (q, expected) in queries.iter().zip(&expected) {
                    view.query = (*q).into();
                    if arm == 0 {
                        // Pre-existing normalized cache, but the original
                        // filter traversed all rows for every query.
                        let words = q.to_lowercase();
                        let terms: Vec<_> = words.split_whitespace().collect();
                        view.rows.clear();
                        lib.for_each_ordered_row(None, |i| {
                            if terms.iter().all(|word| normalized[i].contains(word)) {
                                view.rows.push(i);
                            }
                        });
                        view.select(&lib, 0, false, false);
                    } else {
                        view.filter(&lib, None);
                    }
                    assert_eq!(&view.rows, expected);
                    black_box(&view.rows);
                }
            }
            timings[arm].push(start.elapsed().as_secs_f64() * 1000.);
        }
    }
    for arm in &mut timings {
        arm.sort_by(f64::total_cmp);
    }
    println!(
        "PN_LIBRARY_QUERY_AB songs=10000 queries=1300 pairs=5 old_ms={} new_ms={}",
        timings[0][2], timings[1][2]
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn compact_title_index_refines_broadens_and_rebinds_exact_order() {
    let titles = vec![
        (9, "марш 🎹 альфа".into()),
        (2, "мария бета".into()),
        (7, "марш альфа".into()),
        (3, "🎹 бета".into()),
    ];
    let mut index = CompactTitleIndex::default();
    index.reset(titles);
    let mut rows = Vec::new();
    for (query, expected) in [
        ("", vec![9, 2, 7, 3]),
        ("МАР", vec![9, 2, 7]),
        ("марш", vec![9, 7]),
        ("марш альфа", vec![9, 7]),
        ("🎹 марш альфа", vec![9]),
        ("марш", vec![9, 7]),
        ("БЕТА", vec![2, 3]),
        ("нет", vec![]),
        ("", vec![9, 2, 7, 3]),
    ] {
        assert!(index.filter(query, &mut rows));
        assert_eq!(rows, expected);
    }
    assert!(index.filter("Альфа марш", &mut rows));
    assert!(!index.filter("МАРШ альфа альфа", &mut rows));
    assert_eq!(rows, [9, 7]);
    // Same query after a real library change must never reuse old indices.
    index.reset(vec![(7, "марш альфа".into()), (1, "альфа марш".into())]);
    assert!(index.filter("марш альфа", &mut rows));
    assert_eq!(rows, [7, 1]);
    index.reset(Vec::new());
    assert!(index.filter("марш альфа", &mut rows));
    assert!(rows.is_empty());
}

#[test]
#[ignore = "paired compact title search and exact full-scan oracle"]
fn measured_compact_search_10000() {
    use std::{hint::black_box, time::Instant};
    let titles: Vec<_> = (1..=10_000)
        .map(|id| (id, format!("композиция {id:05} 🎹")))
        .collect();
    let queries = [
        "",
        "к",
        "ком",
        "композиция 0",
        "композиция 00",
        "композиция 001",
        "композиция 0012",
        "0012 🎹",
        "🎹 0012 0012",
        "001",
        "",
        "нет",
        "",
    ];
    let expected: Vec<Vec<Id>> = queries
        .iter()
        .map(|q| {
            let lower = q.to_lowercase();
            titles
                .iter()
                .filter(|(_, title)| lower.split_whitespace().all(|w| title.contains(w)))
                .map(|(id, _)| *id)
                .collect()
        })
        .collect();
    let mut times = [Vec::new(), Vec::new()];
    for pair in 0..5 {
        for arm in [pair % 2, 1 - pair % 2] {
            let mut index = CompactTitleIndex::default();
            index.reset(titles.clone());
            let mut rows = Vec::new();
            let mut positions = std::collections::HashMap::new();
            let start = Instant::now();
            for _ in 0..100 {
                for (query, expected) in queries.iter().zip(&expected) {
                    let changed = if arm == 0 {
                        let lower = query.to_lowercase();
                        let terms: Vec<_> = lower.split_whitespace().collect();
                        rows = titles
                            .iter()
                            .filter(|(_, title)| terms.iter().all(|w| title.contains(w)))
                            .map(|(id, _)| *id)
                            .collect();
                        true
                    } else {
                        index.filter(query, &mut rows)
                    };
                    if changed {
                        positions.clear();
                        positions.extend(rows.iter().enumerate().map(|(i, &id)| (id, i)));
                    }
                    assert_eq!(&rows, expected);
                    assert_eq!(positions.len(), expected.len());
                    assert!(
                        expected
                            .iter()
                            .enumerate()
                            .all(|(i, id)| positions.get(id) == Some(&i))
                    );
                    black_box(&positions);
                }
            }
            times[arm].push(start.elapsed().as_secs_f64() * 1000.);
        }
    }
    for arm in &mut times {
        arm.sort_by(f64::total_cmp);
    }
    println!(
        "PN_COMPACT_SEARCH_AB songs=10000 queries=1300 pairs=5 old_ms={} new_ms={}",
        times[0][2], times[1][2]
    );
}

#[test]
fn visible_semantic_digest_tracks_exact_order_scope_and_empty_view() {
    let (dir, mut lib, mut view) = four("semantic-digest");
    let oracle = |view: &View, lib: &Library| {
        let bytes: Vec<_> = view
            .visible_ids(lib)
            .iter()
            .flat_map(|id| id.to_le_bytes())
            .collect();
        assert_eq!(
            view.visible_digest(lib),
            Some(pianino_midi::project_file::sha256(&bytes))
        );
        let marks: Vec<_> = view.ids().iter().flat_map(|id| id.to_le_bytes()).collect();
        assert_eq!(
            digest_ids(view.marked.iter().copied()),
            pianino_midi::project_file::sha256(&marks)
        );
    };
    oracle(&view, &lib);
    let before = view.visible_digest(&lib);
    view.toggle_all(&lib);
    oracle(&view, &lib);
    assert_eq!(view.visible_digest(&lib), before);
    view.select(&lib, 1, false, false);
    view.reorder(&mut lib, true).unwrap();
    oracle(&view, &lib);
    assert_ne!(view.visible_digest(&lib), before);
    view.resort(&lib);
    oracle(&view, &lib);
    view.query = "март".into();
    view.filter(&lib, None);
    assert_eq!(view.visible_ids(&lib), [3]);
    oracle(&view, &lib);
    view.query = "не существует".into();
    view.filter(&lib, None);
    assert!(view.visible_ids(&lib).is_empty());
    oracle(&view, &lib);
    view.reset_filters(&lib);
    oracle(&view, &lib);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cached_authorities_revalidate_every_mutation_and_library_snapshot() {
    use pianino_midi::project_file::sha256;

    let (dir, mut lib, mut view) = four("cached-authority");
    let oracle = |view: &View, lib: &Library| {
        let visible: Vec<_> = view
            .visible_ids(lib)
            .iter()
            .flat_map(|id| id.to_le_bytes())
            .collect();
        let selected: Vec<_> = view
            .marked()
            .iter()
            .flat_map(|id| id.to_le_bytes())
            .collect();
        let expected = (Some(sha256(&visible)), sha256(&selected));
        for _ in 0..3 {
            assert_eq!((view.visible_digest(lib), view.selected_digest()), expected);
        }
        assert_eq!(view.rows().len(), view.visible_ids(lib).len());
    };
    oracle(&view, &lib);
    assert!(view.visible_authority.get().is_some());
    assert!(view.marked_authority.get().is_some());
    view.set_mark(1, true);
    assert!(view.marked_authority.get().is_none());
    oracle(&view, &lib);
    view.set_mark(1, false);
    oracle(&view, &lib);
    view.toggle_all(&lib);
    oracle(&view, &lib);
    view.scroll_to(2, 1);
    oracle(&view, &lib);
    view.select(&lib, 0, false, false);
    oracle(&view, &lib);
    view.reorder(&mut lib, true).unwrap();
    oracle(&view, &lib);
    view.resort(&lib);
    oracle(&view, &lib);
    view.query = "Март".into();
    view.filter(&lib, None);
    oracle(&view, &lib);
    view.reset_filters(&lib);
    oracle(&view, &lib);
    // A different library can have the same row count but distinct IDs.
    // No cache reuse on a mismatched path/revision, even before rebuild.
    let (other, other_lib, _) = four("cached-authority-other");
    assert_eq!(view.visible_digest(&other_lib), None);
    assert!(view.visible_authority.get().is_none());
    oracle(&view, &lib);
    lib.favorite(&[1], true).unwrap();
    assert_eq!(view.visible_digest(&lib), None);
    assert!(view.visible_authority.get().is_none());
    // Removing rows must not panic or authorize a different row. This also
    // exercises a changed revision with a shorter live table.
    lib.remove(&[2, 3, 4]).unwrap();
    assert_eq!(view.visible_digest(&lib), None);
    view.rebuild(&lib, Some(1));
    oracle(&view, &lib);
    fs::remove_dir_all(other).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "paired exact cached authority comparison after warm-up"]
fn measured_cached_authority_10000() {
    use std::{hint::black_box, time::Instant};

    let dir = std::env::temp_dir().join(format!("pn-view-cached-ab-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(
        (1..=10_000u64)
            .map(|id| {
                let mut digest = [0; 32];
                digest[..8].copy_from_slice(&id.to_le_bytes());
                (dir.join(format!("Композиция-{id:05}.mid")), digest)
            })
            .collect(),
    )
    .unwrap();
    let mut view = View::default();
    view.rebuild(&lib, None);
    for selected in [1usize, 10_000] {
        view.select(&lib, 0, false, false);
        if selected > 1 {
            view.toggle_all(&lib);
        }
        assert_eq!(view.marked().len(), selected);
        let streaming = |view: &View| {
            (
                digest_ids(view.marked().iter().copied()),
                Some(digest_ids(view.rows().iter().map(|&i| lib.songs()[i].id))),
            )
        };
        let cached = |view: &View| (view.selected_digest(), view.visible_digest(&lib));
        let expected = streaming(&view);
        assert_eq!(cached(&view), expected);
        let mut times = [Vec::new(), Vec::new()];
        for pair in 0..7 {
            for arm in [pair % 2, 1 - pair % 2] {
                let start = Instant::now();
                for _ in 0..128 {
                    let result = if arm == 0 {
                        streaming(black_box(&view))
                    } else {
                        cached(black_box(&view))
                    };
                    assert_eq!(black_box(result), expected);
                }
                times[arm].push(start.elapsed().as_nanos());
            }
        }
        for arm in &mut times {
            arm.sort_unstable();
        }
        println!(
            "PN_CACHED_AUTHORITY_AB rows=10000 marks={selected} pairs=7 iterations=128 streaming_ns={} cached_ns={} exact=true",
            times[0][3], times[1][3]
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
