use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-legacy-timing-settings-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join(NAME))
    }
    fn legacy(&self, value: Option<&str>) -> Vec<u8> {
        let mut values = vec![
            ("KeyboardMode".into(), "ReliableInput".into()),
            ("AutoMidiOctave".into(), "true".into()),
            ("GetSongBpmApiKey".into(), "NOT_FOR_DISPLAY".into()),
        ];
        if let Some(value) = value {
            values.push(("ApplyTempoToCustomization".into(), value.into()));
        }
        let review = legacy_settings::Review::from_values(
            "3.18.4.0".into(),
            true,
            legacy_settings::Playback::options("All", true),
            values,
        )
        .unwrap();
        let bytes = review.encode().unwrap();
        fs::write(self.0.join(legacy_settings::NAME), &bytes).unwrap();
        bytes
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn legacy_timing_codec_is_exact_and_unknown_or_non_boolean_bytes_are_refused() {
    for apply_tempo_to_customization in [false, true] {
        let value = Settings {
            apply_tempo_to_customization,
        };
        assert_eq!(Settings::decode(&value.encode()).unwrap(), value);
        assert_eq!(value.encode().len(), 9);
    }
    let good = Settings::default().encode();
    for size in 0..good.len() {
        assert!(Settings::decode(&good[..size]).is_err());
    }
    for (at, byte) in [(0, b'?'), (6, b'2'), (8, 2), (8, 255)] {
        let mut bad = good.clone();
        bad[at] = byte;
        assert!(Settings::decode(&bad).is_err());
    }
    let mut trailing = good;
    trailing.push(0);
    assert!(Settings::decode(&trailing).is_err());
}

#[test]
fn absent_profile_defaults_and_cancel_create_no_file_or_directory() {
    let root = Root::new();
    let path = root.0.join("not-created").join(NAME);
    let store = Store::new(path.clone());
    let mut editor = Editor::new(store).unwrap();
    assert_eq!(editor.current.settings, Settings::default());
    assert!(!editor.dirty());
    editor.set_apply_tempo_to_customization(true);
    assert!(editor.dirty());
    drop(editor);
    assert!(!path.parent().unwrap().exists());
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    let relative = Store::new(PathBuf::from(NAME));
    assert_eq!(relative.load().unwrap_err(), IO);
    assert_eq!(relative.legacy().unwrap_err(), IO);
}

#[test]
fn legacy_review_and_import_are_only_a_draft_and_cancel_preserves_the_ledger() {
    for value in ["true", "false"] {
        let root = Root::new();
        let legacy = root.legacy(Some(value));
        let mut editor = Editor::new(root.store()).unwrap();
        let source = editor.legacy.as_ref().unwrap();
        assert_eq!(source.release(), "3.18.4.0");
        assert!(source.backup() && source.available());
        assert_eq!(editor.current.settings, Settings::default());
        assert!(!editor.from_legacy);
        editor.import().unwrap();
        assert_eq!(editor.draft.apply_tempo_to_customization, value == "true");
        assert!(editor.from_legacy);
        assert_eq!(root.store().load().unwrap().settings, Settings::default());
        drop(editor);
        assert!(!root.0.join(NAME).exists());
        assert_eq!(
            fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
            legacy
        );
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }
}

#[test]
fn explicit_save_restart_and_reset_leave_independent_settings_exact() {
    let root = Root::new();
    let legacy = root.legacy(Some("true"));
    let protected = [
        ("shortcuts.v1", b"unchanged transport keys".as_slice()),
        ("desktop-settings.v1", b"unchanged HUD and audio".as_slice()),
        (
            "preparation-settings.v1",
            b"unchanged external input".as_slice(),
        ),
        (
            "midi-import-settings.v1",
            b"unchanged MIDI choice".as_slice(),
        ),
        (
            "keyboard-timing-settings.v1",
            b"unchanged timing".as_slice(),
        ),
        ("queue.v1", b"unchanged queue".as_slice()),
        (
            "playback-settings.v1",
            b"unchanged listening repeat".as_slice(),
        ),
        ("lesson.v1", b"unchanged training".as_slice()),
    ];
    for (name, bytes) in protected {
        fs::write(root.0.join(name), bytes).unwrap();
    }
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    editor.save(&root.0.join(NAME)).unwrap();
    assert!(!editor.from_legacy && !editor.dirty());
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), b"PNTIME1\0\x01");
    let mut restarted = Editor::new(root.store()).unwrap();
    assert!(restarted.current.settings.apply_tempo_to_customization);
    restarted.reset();
    assert!(restarted.dirty());
    assert!(!restarted.draft.apply_tempo_to_customization);
    assert!(
        root.store()
            .load()
            .unwrap()
            .settings
            .apply_tempo_to_customization
    );
    drop(restarted);
    let mut after_cancel = Editor::new(root.store()).unwrap();
    assert!(after_cancel.current.settings.apply_tempo_to_customization);
    after_cancel.reset();
    after_cancel.save(&root.0.join(NAME)).unwrap();
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), b"PNTIME1\0\x00");
    assert!(
        !Editor::new(root.store())
            .unwrap()
            .current
            .settings
            .apply_tempo_to_customization
    );
    assert_eq!(
        fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
        legacy
    );
    for (name, bytes) in protected {
        assert_eq!(fs::read(root.0.join(name)).unwrap(), bytes);
    }
    assert!(
        !Root::new()
            .store()
            .load()
            .unwrap()
            .settings
            .apply_tempo_to_customization
    );
}

#[test]
fn changed_review_before_import_or_save_preserves_draft_and_current_bytes() {
    let root = Root::new();
    root.legacy(Some("true"));
    let mut editor = Editor::new(root.store()).unwrap();
    root.legacy(Some("false"));
    assert_eq!(editor.import().unwrap_err(), SOURCE_CHANGED);
    assert_eq!(editor.draft, Settings::default());
    assert!(!editor.from_legacy);
    root.legacy(Some("true"));
    editor.import().unwrap();
    let changed = root.legacy(Some("false"));
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), SOURCE_CHANGED);
    assert!(editor.draft.apply_tempo_to_customization && editor.from_legacy && editor.dirty());
    assert!(!root.0.join(NAME).exists());
    assert!(!root.0.join(format!("{NAME}.writing")).exists());
    assert_eq!(
        fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
        changed
    );
    // An imported draft cannot silently lose its source guard.
    editor.legacy = None;
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), SOURCE_CHANGED);
    assert!(!root.0.join(NAME).exists());
}

#[test]
fn selected_profile_and_concurrent_or_busy_writer_refuse_without_losing_the_draft() {
    let root = Root::new();
    let other = Root::new();
    let mut editor = Editor::new(root.store()).unwrap();
    editor.set_apply_tempo_to_customization(true);
    assert_eq!(editor.save(&other.0.join(NAME)).unwrap_err(), CHANGED);
    assert!(!other.0.join(NAME).exists());
    let initial = root.store().load().unwrap();
    root.store()
        .save(Settings::default(), &initial, None)
        .unwrap();
    let competing = fs::read(root.0.join(NAME)).unwrap();
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), CHANGED);
    assert!(editor.draft.apply_tempo_to_customization && editor.dirty());
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), competing);
    let mut editor = Editor::new(root.store()).unwrap();
    editor.set_apply_tempo_to_customization(true);
    let stage = root.0.join(format!("{NAME}.writing"));
    fs::write(&stage, b"another writer").unwrap();
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), BUSY);
    assert!(editor.draft.apply_tempo_to_customization && editor.dirty());
    assert_eq!(fs::read(&stage).unwrap(), b"another writer");
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), competing);
}

#[test]
fn manual_choice_or_reset_replaces_import_provenance_without_touching_review() {
    for reset in [false, true] {
        let root = Root::new();
        root.legacy(Some("true"));
        let mut editor = Editor::new(root.store()).unwrap();
        editor.import().unwrap();
        let changed = root.legacy(Some("false"));
        if reset {
            editor.reset();
        } else {
            editor.set_apply_tempo_to_customization(false);
        }
        assert!(!editor.from_legacy && !editor.draft.apply_tempo_to_customization);
        editor.save(&root.0.join(NAME)).unwrap();
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), b"PNTIME1\0\x00");
        assert_eq!(
            fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
            changed
        );
    }
}

#[test]
fn invalid_or_absent_legacy_tempo_option_never_activates_the_independent_queue_repeat() {
    for value in [None, Some("1"), Some("later"), Some("")] {
        let root = Root::new();
        let legacy = root.legacy(value);
        let store = root.store();
        let initial = store.load().unwrap();
        store
            .save(
                Settings {
                    apply_tempo_to_customization: true,
                },
                &initial,
                None,
            )
            .unwrap();
        let before = fs::read(store.path()).unwrap();
        let mut editor = Editor::new(store).unwrap();
        let source = editor.legacy.as_ref().unwrap();
        assert!(!source.available());
        assert_eq!(
            source.label(),
            if value.is_none() {
                "Нет в прежнем профиле"
            } else {
                "Прежнее значение требует проверки"
            }
        );
        assert!(editor.import().is_err());
        assert!(editor.draft.apply_tempo_to_customization && !editor.from_legacy);
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), before);
        assert_eq!(
            fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
            legacy
        );
    }
}

#[test]
fn corrupt_or_future_profile_and_legacy_are_visible_and_preserved() {
    let root = Root::new();
    for bytes in [
        b"PNTIME2\0\x00".as_slice(),
        b"PNTIME1\0\x02",
        b"PNTIME1\0\x01extra",
    ] {
        fs::write(root.0.join(NAME), bytes).unwrap();
        assert_eq!(Editor::new(root.store()).err().unwrap(), BAD);
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), bytes);
    }
    fs::remove_file(root.0.join(NAME)).unwrap();
    let bytes = b"PIANINO-SETTINGS-REVIEW-2\n";
    fs::write(root.0.join(legacy_settings::NAME), bytes).unwrap();
    let mut editor = Editor::new(root.store()).unwrap();
    assert_eq!(editor.notice, LEGACY_BAD);
    assert!(editor.legacy.is_none());
    assert!(editor.import().is_err());
    assert_eq!(editor.draft, Settings::default());
    assert!(!root.0.join(NAME).exists());
    assert_eq!(fs::read(root.0.join(legacy_settings::NAME)).unwrap(), bytes);
}

#[test]
fn legacy_source_from_another_profile_is_refused_even_for_identical_bytes() {
    let root = Root::new();
    let other = Root::new();
    let original = root.legacy(Some("true"));
    assert_eq!(other.legacy(Some("true")), original);
    let initial = root.store().load().unwrap();
    let foreign = other.store().legacy().unwrap().unwrap();
    assert_eq!(
        root.store()
            .save(
                Settings {
                    apply_tempo_to_customization: true
                },
                &initial,
                Some(&foreign)
            )
            .unwrap_err(),
        SOURCE_CHANGED
    );
    assert!(!root.0.join(NAME).exists());
}

#[cfg(unix)]
#[test]
fn settings_and_review_symlinks_or_replaced_parent_cannot_redirect_save() {
    use std::os::unix::fs::symlink;
    let root = Root::new();
    let other = Root::new();
    let legacy = other.legacy(Some("true"));
    symlink(
        other.0.join(legacy_settings::NAME),
        root.0.join(legacy_settings::NAME),
    )
    .unwrap();
    assert!(root.store().legacy().is_err());
    assert_eq!(
        fs::read(other.0.join(legacy_settings::NAME)).unwrap(),
        legacy
    );
    fs::remove_file(root.0.join(legacy_settings::NAME)).unwrap();
    let other_store = other.store();
    other_store
        .save(
            Settings {
                apply_tempo_to_customization: true,
            },
            &other_store.load().unwrap(),
            None,
        )
        .unwrap();
    symlink(other.0.join(NAME), root.0.join(NAME)).unwrap();
    assert!(root.store().load().is_err());
    assert_eq!(fs::read(other.0.join(NAME)).unwrap(), b"PNTIME1\0\x01");
    fs::remove_file(root.0.join(NAME)).unwrap();
    let child = root.0.join("chosen");
    fs::create_dir(&child).unwrap();
    let store = Store::new(child.join(NAME));
    let expected = store.load().unwrap();
    fs::remove_dir(&child).unwrap();
    symlink(&other.0, &child).unwrap();
    assert_eq!(
        store
            .save(Settings::default(), &expected, None)
            .unwrap_err(),
        CHANGED
    );
    assert_eq!(fs::read(other.0.join(NAME)).unwrap(), b"PNTIME1\0\x01");
}
