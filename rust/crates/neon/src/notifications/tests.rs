use super::*;
use pianino_midi::legacy::JsonReader;
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

fn context(now_ms: u64) -> Context {
    Context {
        now_ms,
        foreground: true,
        performing: false,
    }
}

fn message(category: Category, text: &str) -> Event {
    Event::new(category, "Студия", text)
}

#[test]
fn legacy_defaults_and_fifty_load_switch_cycles_stay_quiet() {
    let preferences = Preferences::default();
    assert_eq!(preferences.popup_mask, 7);
    assert_eq!(preferences.history_mask, 135);
    assert_eq!(preferences.corner, Corner::TopRight);
    assert_eq!(preferences.seconds, 5);
    assert!(!preferences.sound);
    assert!(preferences.quiet_during_playback);
    assert_eq!(
        Category::ALL.map(Category::bit),
        [1, 2, 4, 8, 16, 32, 64, 128]
    );
    let mut center = Center::new(preferences);
    for i in 0..50 {
        center.record(
            message(
                Category::LoadSelection,
                &format!("Загружена композиция {i}"),
            ),
            context(i),
        );
        center.record(
            message(Category::LoadSelection, &format!("Выбрана композиция {i}")),
            context(i),
        );
    }
    assert!(center.entries().is_empty());
    assert_eq!(center.unread(), 0);
    let presentation = center.observe(context(50));
    assert!(presentation.toast.is_none());
    assert!(!presentation.play_sound);
    assert_eq!(presentation.deadline_ms, None);
}

#[test]
fn popup_only_duplicates_preserve_identity_lifetime_and_sound_even_after_expiry() {
    let mut center = Center::new(Preferences {
        popup_mask: Category::LoadSelection.bit(),
        history_mask: 0,
        sound: true,
        ..Preferences::default()
    });
    center.record(
        message(Category::LoadSelection, "Выбрана композиция"),
        context(0),
    );
    let first = center.observe(context(0));
    let id = first.toast.unwrap().id;
    assert!(first.play_sound);
    assert_eq!(first.deadline_ms, Some(5000));
    center.record(
        message(Category::LoadSelection, "Выбрана композиция"),
        context(1000),
    );
    let repeated = center.observe(context(1000));
    assert_eq!(repeated.toast.unwrap().id, id);
    assert_eq!(repeated.toast.unwrap().count, 2);
    assert!(!repeated.play_sound);
    assert_eq!(repeated.deadline_ms, Some(5000));
    assert!(center.observe(context(5000)).toast.is_none());
    center.record(
        message(Category::LoadSelection, "Выбрана композиция"),
        context(10_000),
    );
    assert!(center.observe(context(10_000)).toast.is_none());
    assert!(center.entries().is_empty());
    center.record(
        message(Category::LoadSelection, "Выбрана композиция"),
        context(25_000),
    );
    let next = center.observe(context(25_000));
    assert_ne!(next.toast.unwrap().id, id);
    assert!(next.play_sound);
    assert!(center.entries().is_empty());
}

#[test]
fn history_only_dedup_uses_fifteen_seconds_and_reading_is_explicit() {
    let mut center = Center::new(Preferences::default());
    center.record(
        message(Category::Results, "Исполнение завершено"),
        context(0),
    );
    let id = center.entries()[0].id;
    assert_eq!(center.unread(), 1);
    assert!(center.observe(context(0)).toast.is_none());
    center.open();
    assert_eq!(
        center.unread(),
        1,
        "opening a list does not read every event"
    );
    assert!(center.mark_read(id, center.entries()[0].revision));
    assert_eq!(center.unread(), 0);
    center.record(
        message(Category::Results, "Исполнение завершено"),
        context(14_999),
    );
    assert_eq!(center.entries().len(), 1);
    assert_eq!(center.entries()[0].id, id);
    assert_eq!(center.entries()[0].count, 2);
    assert_eq!(center.unread(), 0);
    center.close();
    center.record(
        message(Category::Results, "Исполнение завершено"),
        context(29_999),
    );
    assert_eq!(center.entries().len(), 2);
    assert_ne!(center.entries()[0].id, id);
    assert_eq!(center.unread(), 1);
}

#[test]
fn sound_requires_real_foreground_display_and_quiet_mode_keeps_errors() {
    let mut center = Center::new(Preferences {
        sound: true,
        ..Preferences::default()
    });
    let background = Context {
        foreground: false,
        ..context(0)
    };
    center.record(
        message(Category::Warnings, "Проверьте настройку"),
        background,
    );
    let hidden = center.observe(background);
    assert!(hidden.toast.is_none());
    assert!(!hidden.play_sound);
    assert_eq!(hidden.deadline_ms, Some(5000));
    assert!(center.observe(context(1000)).play_sound);
    assert!(
        !center
            .observe(Context {
                foreground: false,
                ..context(2000)
            })
            .play_sound
    );
    assert!(!center.observe(context(3000)).play_sound);
    center.dismiss_toast();
    let performing = Context {
        performing: true,
        ..context(4000)
    };
    center.record(message(Category::Warnings, "Идёт исполнение"), performing);
    assert!(center.observe(performing).toast.is_none());
    center.record(message(Category::Errors, "Выход недоступен"), performing);
    let critical = center.observe(performing);
    assert_eq!(critical.toast.unwrap().category, Category::Errors);
    assert!(critical.play_sound);
    assert_eq!(center.entries().len(), 3);
    center.open();
    center.observe(Context {
        foreground: false,
        ..context(4500)
    });
    assert!(!center.is_open());
    assert!(center.toast().is_none());
}

#[test]
fn current_update_survives_clear_masks_and_bounded_history_but_can_be_withdrawn() {
    let mut center = Center::new(Preferences {
        history_mask: 255,
        ..Preferences::default()
    });
    center.set_update(
        Some(message(Category::Updates, "Доступно обновление")),
        context(0),
    );
    for i in 0..250 {
        center.record(
            message(Category::Results, &format!("Результат {i}")),
            context(i + 1),
        );
    }
    assert_eq!(center.entries().len(), HISTORY_LIMIT);
    assert!(center.update_pending());
    let update = center
        .entries()
        .iter()
        .find(|entry| entry.category == Category::Updates)
        .unwrap();
    assert_eq!(update.action, Some(Action::OpenUpdates));
    let update_version = (update.id, update.revision);
    let confirmed: Vec<_> = center
        .entries()
        .iter()
        .map(|e| (e.id, e.revision))
        .collect();
    assert_eq!(center.clear(&confirmed), HISTORY_LIMIT - 1);
    assert_eq!(center.entries().len(), 1);
    assert_eq!(
        center.unread(),
        1,
        "clearing history does not read the update"
    );
    assert_eq!(
        (center.entries()[0].id, center.entries()[0].revision),
        update_version
    );
    assert!(center.update_pending());
    center.apply_preferences(Preferences {
        history_mask: 0,
        popup_mask: 0,
        ..Preferences::default()
    });
    assert_eq!(center.preferences().history_mask, 2);
    assert_eq!(center.entries().len(), 1);
    center.set_update(None, context(500));
    assert!(!center.update_pending());
    assert!(center.entries().is_empty());
}

#[test]
fn explicit_read_rejects_a_retained_selection_after_a_same_tick_occurrence() {
    let mut center = Center::new(Preferences::default());
    let event = message(Category::Errors, "Повторяющаяся ошибка");
    center.record(event.clone(), context(10));
    center.open();
    let selected = center.entries()[0].clone();
    center.record(event, context(10));
    assert_eq!(center.entries().len(), 1);
    assert_eq!(center.entries()[0].id, selected.id);
    assert_eq!(center.entries()[0].at_ms, selected.at_ms);
    assert_ne!(center.entries()[0].revision, selected.revision);
    assert!(!center.mark_read(selected.id, selected.revision));
    assert_eq!(center.unread(), 1);
    let revision = center.entries()[0].revision;
    assert!(center.mark_read(selected.id, revision));
    assert!(!center.mark_read(selected.id, revision));
    assert_eq!(center.unread(), 0);
    center.record(
        message(Category::Warnings, "Новое событие в открытом центре"),
        context(11),
    );
    assert_eq!(center.unread(), 1);
    center.close();
    center.open();
    assert_eq!(center.unread(), 1);
    assert_eq!(center.preferences(), Preferences::default());
}

#[test]
fn confirmed_clear_retains_later_occurrences_new_events_and_live_update() {
    let mut center = Center::new(Preferences::default());
    let repeated = message(Category::Errors, "Сбой чтения");
    center.record(repeated.clone(), context(20));
    let repeated_id = center.entries()[0].id;
    center.record(message(Category::Results, "Прежний результат"), context(21));
    let old_result = center.entries()[0].id;
    center.set_update(
        Some(message(Category::Updates, "Обновление готово")),
        context(22),
    );
    let update_id = center.entries()[0].id;
    let confirmed: Vec<_> = center
        .entries()
        .iter()
        .map(|e| (e.id, e.revision))
        .collect();
    center.open();
    center.record(repeated, context(23));
    center.record(
        message(Category::Warnings, "Новое предупреждение"),
        context(24),
    );
    let new_id = center.entries()[0].id;
    center.set_update(
        Some(message(Category::Updates, "Новая версия обновления")),
        context(25),
    );
    assert_eq!(center.clear(&confirmed), 1);
    let ids: Vec<_> = center.entries().iter().map(|e| e.id).collect();
    assert!(!ids.contains(&old_result));
    assert!(ids.contains(&repeated_id));
    assert!(ids.contains(&new_id));
    assert!(ids.contains(&update_id));
    assert_eq!(center.entries().len(), 3);
    assert_eq!(center.unread(), 3);
    assert!(center.update_pending());
    assert_eq!(
        center.clear(&confirmed),
        0,
        "an old confirmation cannot delete a later event"
    );
    let update = center.entries().iter().find(|e| e.id == update_id).unwrap();
    assert_eq!(center.clear(&[(update.id, update.revision)]), 0);
}

#[test]
fn ordinary_toasts_cannot_displace_error_and_suppressed_completion_retires_progress() {
    let mut center = Center::new(Preferences {
        history_mask: 7 | Category::LoadSelection.bit(),
        ..Preferences::default()
    });
    center.record(message(Category::Errors, "Ошибка вывода"), context(0));
    let error_id = center.observe(context(0)).toast.unwrap().id;
    center.record(
        message(Category::Warnings, "Следующее сообщение"),
        context(1),
    );
    assert_eq!(center.observe(context(1)).toast.unwrap().id, error_id);
    let mut progress = Event::new(Category::LoadSelection, "Импорт", "Чтение файла");
    progress.kind = Kind::Progress;
    center.record(progress, context(2));
    assert_eq!(center.entries().len(), 3);
    center.record(
        Event::new(Category::SettingsSaved, "Импорт", "Завершено"),
        context(3),
    );
    assert_eq!(center.entries().len(), 2);
    assert!(
        center
            .entries()
            .iter()
            .all(|entry| entry.kind != Kind::Progress)
    );
    center.observe(context(5000));
    center.record(
        message(Category::Warnings, "Новое сообщение"),
        context(5001),
    );
    assert_eq!(
        center.observe(context(5001)).toast.unwrap().kind,
        Kind::Warning
    );
}

#[test]
fn typed_events_keep_unicode_bounded_and_counters_capped_without_text_classification() {
    let mut center = Center::new(Preferences::default());
    let text = format!("{}\0", "Русский 🎵 ".repeat(1000));
    let mut event = Event::new(Category::Errors, "Источник".repeat(100), text);
    event.key = Some("device-disappeared".into());
    event.action = Some(Action::OpenSettings);
    center.record(event.clone(), context(0));
    for now in 1..10_100 {
        center.record(event.clone(), context(now));
    }
    assert_eq!(center.entries().len(), 1);
    let entry = &center.entries()[0];
    assert_eq!(entry.count, 9999);
    assert!(entry.message.len() <= 4096);
    assert!(entry.source.len() <= 128);
    assert!(!entry.message.contains('\0'));
    assert_eq!(entry.action, Some(Action::OpenSettings));
    assert_eq!(entry.kind, Kind::Error);
    let capped = entry.clone();
    center.record(event, context(capped.at_ms));
    assert_eq!(center.entries()[0].count, capped.count);
    assert_eq!(center.entries()[0].at_ms, capped.at_ms);
    assert_ne!(center.entries()[0].revision, capped.revision);
    assert!(!center.mark_read(capped.id, capped.revision));
    assert_eq!(center.clear(&[(capped.id, capped.revision)]), 0);
    center.observe(context(10_101));
    assert!(center.toast().is_none());
    // An error-looking phrase remains the explicitly supplied category.
    center.record(
        message(Category::LoadSelection, "Ошибка · пауза · метаданные"),
        context(20_000),
    );
    assert_eq!(center.entries().len(), 1);
}

struct Fixture(PathBuf);
static NEXT: AtomicU64 = AtomicU64::new(0);

impl Fixture {
    fn new() -> Self {
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("pianino-notices-{}-{number}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("fixture directory: {error}"),
            }
        }
    }

    fn path(&self) -> PathBuf {
        self.0.join("neon-ui3180.json")
    }

    fn store(&self) -> Store {
        Store::new(self.path())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fields(bytes: &[u8]) -> BTreeMap<String, String> {
    let text = std::str::from_utf8(bytes).unwrap();
    let mut reader = JsonReader::new(text);
    let mut fields = BTreeMap::new();
    reader
        .object(&[], |reader, key| {
            fields.insert(key.to_owned(), reader.raw_value()?.into());
            Ok(())
        })
        .unwrap();
    reader.finish().unwrap();
    fields
}

#[test]
fn missing_and_old_three_field_preferences_load_without_writing_then_round_trip() {
    let root = Fixture::new();
    let store = root.store();
    let absent = store.load().unwrap();
    assert!(!absent.exists());
    assert_eq!(absent.preferences(), Preferences::default());
    assert!(!root.path().exists());
    fs::write(
        root.path(),
        br#"{"ReducedMotion":true,"Destination":2,"Method":3}"#,
    )
    .unwrap();
    let legacy = store.load().unwrap();
    assert_eq!(legacy.preferences(), Preferences::default());
    let next = Preferences {
        popup_mask: 8,
        history_mask: 0,
        corner: Corner::BottomLeft,
        seconds: 9,
        sound: true,
        quiet_during_playback: false,
    };
    let saved = store.save(next, &legacy).unwrap();
    assert_eq!(saved.preferences(), next.normalized());
    assert_eq!(store.load().unwrap().preferences(), saved.preferences());
    let bytes = fs::read(root.path()).unwrap();
    let json = fields(&bytes);
    assert_eq!(json["ReducedMotion"], "true");
    assert_eq!(json["Destination"], "2");
    assert_eq!(json["Method"], "3");
    assert_eq!(json["NoticeHistoryMask3187"], "2");
    store.save(saved.preferences(), &saved).unwrap();
    assert_eq!(fs::read(root.path()).unwrap(), bytes);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn preserving_save_merges_newer_foreign_values_but_rejects_changed_owned_preferences() {
    let root = Fixture::new();
    let store = root.store();
    fs::write(
        root.path(),
        br#"{"NoticePopupMask3187":7,"Foreign":{"value":"old"}}"#,
    )
    .unwrap();
    let before = store.load().unwrap();
    let foreign = r#"{"list": [1.250e2, true, null, "\u0436🎵"], "path": "C:\\private\\song.mid"}"#;
    fs::write(
        root.path(),
        format!(r#"{{"NoticePopupMask3187":7,"Foreign":{foreign},"Added":false}}"#),
    )
    .unwrap();
    let mut draft = before.preferences();
    draft.popup_mask = 15;
    let saved = store.save(draft, &before).unwrap();
    let bytes = fs::read(root.path()).unwrap();
    let json = fields(&bytes);
    assert_eq!(json["Foreign"], foreign);
    assert_eq!(json["Added"], "false");
    assert_eq!(json["NoticePopupMask3187"], "15");
    assert!(store.save(Preferences::default(), &before).is_err());
    assert_eq!(fs::read(root.path()).unwrap(), bytes);
    assert_eq!(store.load().unwrap().preferences(), saved.preferences());
}

#[test]
fn corrupt_duplicate_oversized_and_wrong_type_profiles_are_never_rewritten() {
    let root = Fixture::new();
    let store = root.store();
    let bad = [
        Vec::new(),
        b"[".to_vec(),
        br#"{"NoticePopupMask3187":7,"NoticePopupMask3187":8}"#.to_vec(),
        br#"{"NoticePopupMask3187":1.0}"#.to_vec(),
        br#"{"NoticeSound3187":"true"}"#.to_vec(),
        br#"{"foreign":{"a":1,"\u0061":2}}"#.to_vec(),
        br#"{"x":1} trailing"#.to_vec(),
        vec![b' '; 8193],
        vec![0xff, 0xfe],
    ];
    for bytes in bad {
        fs::write(root.path(), b"{}").unwrap();
        let prior = store.load().unwrap();
        fs::write(root.path(), &bytes).unwrap();
        assert!(store.load().is_err());
        assert!(store.save(Preferences::default(), &prior).is_err());
        assert_eq!(fs::read(root.path()).unwrap(), bytes);
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }
}

#[test]
fn future_mask_bits_and_legacy_clamping_survive_save() {
    let root = Fixture::new();
    let store = root.store();
    fs::write(root.path(), br#"{"NoticePopupMask3187":-1,"NoticeHistoryMask3187":1024,"NoticeCorner3187":99,"NoticeSeconds3187":-3,"Other":42}"#).unwrap();
    let prior = store.load().unwrap();
    let mut next = prior.preferences();
    assert_eq!(next.popup_mask, 255);
    assert_eq!(next.history_mask, 2);
    assert_eq!(next.corner, Corner::BottomLeft);
    assert_eq!(next.seconds, 2);
    next.popup_mask = 1;
    next.history_mask = 128;
    next.seconds = 15;
    store.save(next, &prior).unwrap();
    let json = fields(&fs::read(root.path()).unwrap());
    assert_eq!(json["NoticePopupMask3187"], "-255");
    assert_eq!(json["NoticeHistoryMask3187"], "1154");
    assert_eq!(json["NoticeCorner3187"], "3");
    assert_eq!(json["NoticeSeconds3187"], "15");
    assert_eq!(json["Other"], "42");
}

#[test]
fn stale_snapshot_cannot_recreate_deleted_profile_or_consume_another_writers_stage() {
    let root = Fixture::new();
    let store = root.store();
    let absent = store.load().unwrap();
    let saved = store.save(Preferences::default(), &absent).unwrap();
    fs::remove_file(root.path()).unwrap();
    assert!(store.save(Preferences::default(), &saved).is_err());
    assert!(!root.path().exists());
    let other = Store::new(root.0.join("other.json"));
    assert!(other.save(Preferences::default(), &absent).is_err());
    assert!(!root.0.join("other.json").exists());
    let stage = root.0.join("neon-ui3180.json.notifications-writing");
    fs::write(&stage, b"another writer").unwrap();
    assert!(store.save(Preferences::default(), &absent).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"another writer");
    assert!(!root.path().exists());
}

#[test]
fn typed_identity_keeps_distinct_actions_categories_and_explicit_keys() {
    let mut center = Center::new(Preferences {
        history_mask: 255,
        popup_mask: 255,
        ..Preferences::default()
    });
    let mut first = Event::new(Category::Errors, "Студия", "Операция прервана");
    first.action = Some(Action::OpenSettings);
    first.key = Some("device".into());
    center.record(first.clone(), context(0));
    let first_id = center.entries()[0].id;

    let mut second = first.clone();
    second.action = Some(Action::OpenDiagnostics);
    center.record(second.clone(), context(1));
    assert_eq!(center.entries().len(), 2);
    let second_id = center.entries()[0].id;
    assert_ne!(second_id, first_id);
    assert_eq!(center.entries()[0].action, second.action);
    assert_eq!(center.entries()[1].action, first.action);

    // Same stable identity and typed action may update its message.
    second.message = "Устройство отключено".into();
    center.record(second.clone(), context(2));
    assert_eq!(center.entries().len(), 2);
    assert_eq!(center.entries()[0].id, second_id);
    assert_eq!(center.entries()[0].count, 2);
    assert_eq!(center.entries()[0].message, second.message);

    let mut plain = second.clone();
    plain.key = None;
    plain.message = "device".into();
    center.record(plain, context(3));
    assert_eq!(center.entries().len(), 3);

    let mut other = first.clone();
    other.source = "Очередь".into();
    center.record(other, context(4));
    assert_eq!(center.entries().len(), 4);

    let mut category = first.clone();
    category.category = Category::Warnings;
    center.record(category, context(5));
    assert_eq!(center.entries().len(), 5);

    let mut kind = first;
    kind.kind = Kind::Warning;
    center.record(kind, context(6));
    assert_eq!(center.entries().len(), 6);
}

#[test]
fn legacy_adjacent_reports_collapse_only_identical_unkeyed_actions() {
    let mut center = Center::new(Preferences {
        history_mask: 255,
        popup_mask: 255,
        ..Preferences::default()
    });
    let mut first = Event::new(Category::Results, "Студия", "Готово");
    first.action = Some(Action::OpenLibrary);
    center.record(first.clone(), context(0));
    let id = center.entries()[0].id;
    let mut adjacent = first.clone();
    adjacent.source = "Очередь".into();
    center.record(adjacent.clone(), context(100));
    assert_eq!(center.entries().len(), 1);
    assert_eq!(center.entries()[0].id, id);
    assert_eq!(center.entries()[0].count, 1);

    adjacent.action = Some(Action::OpenPerformance);
    center.record(adjacent.clone(), context(200));
    assert_eq!(center.entries().len(), 2);
    adjacent.category = Category::SettingsSaved;
    center.record(adjacent, context(300));
    assert_eq!(center.entries().len(), 3);

    first.source = "Новая операция".into();
    center.record(first, context(2000));
    assert_eq!(center.entries().len(), 4);
}

#[test]
fn progress_completion_retires_only_its_owned_stream_even_when_suppressed() {
    let mut center = Center::new(Preferences {
        history_mask: Category::LoadSelection.bit(),
        popup_mask: 0,
        ..Preferences::default()
    });
    let progress = |key: Option<&str>, text: &str| {
        let mut e = Event::new(Category::LoadSelection, "Импорт", text);
        e.kind = Kind::Progress;
        e.key = key.map(str::to_owned);
        e
    };
    let completion = |key: Option<&str>| {
        let mut e = Event::new(Category::SettingsSaved, "Импорт", "Завершено");
        e.key = key.map(str::to_owned);
        e
    };
    center.record(progress(Some("a"), "1%"), context(0));
    center.record(progress(Some("b"), "2%"), context(1));
    center.record(progress(None, "3%"), context(2));
    assert_eq!(center.entries().len(), 3);
    center.record(progress(Some("a"), "50%"), context(3));
    assert_eq!(center.entries().len(), 3);
    assert!(center.entries().iter().any(|e| e.message == "50%"));

    center.record(completion(Some("a")), context(4));
    assert_eq!(center.entries().len(), 2);
    assert!(center.entries().iter().any(|e| e.message == "2%"));
    assert!(center.entries().iter().any(|e| e.message == "3%"));
    center.record(completion(None), context(5));
    assert_eq!(center.entries().len(), 1);
    assert_eq!(center.entries()[0].message, "2%");
    center.record(completion(Some("b")), context(6));
    assert!(center.entries().is_empty());
}
