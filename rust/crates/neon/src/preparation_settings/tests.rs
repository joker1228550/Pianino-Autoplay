use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-preparation-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join(NAME))
    }
    fn legacy(&self, mode: &str, tempo: &str) -> Vec<u8> {
        let review = legacy_settings::Review::from_values(
            "3.18.4.0".into(),
            true,
            legacy_settings::Playback::Missing,
            [
                ("KeyboardMode".into(), mode.into()),
                ("TempoChangesExplicitlyAllowed".into(), tempo.into()),
                ("AutoMidiOctave".into(), "true".into()),
                ("MidiOctaveOffset".into(), "-3".into()),
                ("GetSongBpmApiKey".into(), "NOT_FOR_DISPLAY".into()),
            ],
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
fn preparation_codec_is_exact_and_future_or_damaged_bytes_stay_invalid() {
    for reliable in [false, true] {
        for allow_slower in [false, true] {
            let value = Settings {
                reliable,
                allow_slower,
            };
            assert_eq!(Settings::decode(&value.encode()).unwrap(), value);
        }
    }
    let good = Settings::default().encode();
    for size in 0..good.len() {
        assert!(Settings::decode(&good[..size]).is_err());
    }
    for (at, byte) in [(6, b'2'), (8, 2), (9, 2)] {
        let mut bad = good.clone();
        bad[at] = byte;
        assert!(Settings::decode(&bad).is_err());
    }
    let mut trailing = good;
    trailing.push(0);
    assert!(Settings::decode(&trailing).is_err());
}

#[test]
fn legacy_review_and_cancel_never_write_or_activate_a_proposal() {
    let root = Root::new();
    let original = root.legacy("ReliableInput", "true");
    let mut editor = Editor::new(root.store()).unwrap();
    assert_eq!(editor.current.settings, Settings::default());
    assert_eq!(editor.legacy.as_ref().unwrap().release(), "3.18.4.0");
    assert!(editor.legacy.as_ref().unwrap().backup());
    editor.import().unwrap();
    assert_eq!(
        editor.draft,
        Settings {
            reliable: true,
            allow_slower: true
        }
    );
    assert_eq!(root.store().load().unwrap().settings, Settings::default());
    drop(editor);
    assert!(!root.0.join(NAME).exists());
    assert_eq!(
        fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
        original
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn explicit_save_restores_both_values_and_leaves_legacy_hud_and_audio_exact() {
    let root = Root::new();
    let legacy = root.legacy("ReliableInput", "true");
    let desktop_path = root.0.join("desktop-settings.v1");
    let desktop = crate::desktop_settings::Store::new(desktop_path.clone());
    let initial = desktop.load().unwrap();
    let hud = desktop
        .save_hud(
            crate::desktop_settings::Hud {
                x: 55,
                y: 60,
                zoom: 115,
                opacity: 200,
                still: true,
                legacy: None,
                native: None,
            },
            &initial,
        )
        .unwrap();
    desktop
        .save_preview(
            crate::desktop_settings::Preview {
                endpoint: Some("remembered-device".into()),
                volume: 42,
                buffer_profile: pianino_output::latency::BufferProfile::LowLatency,
            },
            &hud,
        )
        .unwrap();
    let desktop_bytes = fs::read(&desktop_path).unwrap();
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    editor.save(&root.0.join(NAME)).unwrap();
    let restarted = Editor::new(root.store()).unwrap();
    assert_eq!(
        restarted.current.settings,
        Settings {
            reliable: true,
            allow_slower: true
        }
    );
    assert!(!restarted.from_legacy);
    assert_eq!(fs::read(&desktop_path).unwrap(), desktop_bytes);
    assert_eq!(
        fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
        legacy
    );
    assert_eq!(
        Root::new().store().load().unwrap().settings,
        Settings::default()
    );
}

#[test]
fn changed_legacy_source_and_changed_selected_profile_refuse_save() {
    let root = Root::new();
    root.legacy("ReliableInput", "true");
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    root.legacy("PreserveTempo", "false");
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), SOURCE_CHANGED);
    assert!(editor.from_legacy && editor.draft.reliable);
    assert!(!root.0.join(NAME).exists());
    let other = Root::new();
    assert_eq!(editor.save(&other.0.join(NAME)).unwrap_err(), CHANGED);
    assert!(!other.0.join(NAME).exists());
}

#[test]
fn concurrent_and_busy_writers_keep_current_bytes_and_editable_draft() {
    let root = Root::new();
    root.legacy("ReliableInput", "true");
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    let first = root.store().load().unwrap();
    root.store()
        .save(
            Settings {
                reliable: false,
                allow_slower: true,
            },
            &first,
            None,
        )
        .unwrap();
    let before = fs::read(root.0.join(NAME)).unwrap();
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), CHANGED);
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), before);
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    let stage = root.0.join(format!("{NAME}.writing"));
    fs::write(&stage, b"another writer").unwrap();
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), BUSY);
    assert!(editor.draft.reliable);
    assert_eq!(fs::read(&stage).unwrap(), b"another writer");
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), before);
}

#[test]
fn corrupt_settings_and_unknown_legacy_schema_are_visible_without_replacement() {
    let root = Root::new();
    fs::write(root.0.join(NAME), b"future preparation schema").unwrap();
    assert_eq!(Editor::new(root.store()).err().unwrap(), BAD);
    assert_eq!(
        fs::read(root.0.join(NAME)).unwrap(),
        b"future preparation schema"
    );
    fs::remove_file(root.0.join(NAME)).unwrap();
    fs::write(
        root.0.join(legacy_settings::NAME),
        b"PIANINO-SETTINGS-REVIEW-2\n",
    )
    .unwrap();
    let mut editor = Editor::new(root.store()).unwrap();
    assert!(editor.legacy.is_none());
    assert_eq!(editor.notice, LEGACY_BAD);
    assert!(editor.import().is_err());
    assert_eq!(editor.draft, Settings::default());
    assert_eq!(
        fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
        b"PIANINO-SETTINGS-REVIEW-2\n"
    );
}

#[test]
fn unusable_legacy_fields_do_not_reset_valid_current_choices() {
    let root = Root::new();
    root.legacy("future-mode", "false");
    let source = root.store().legacy().unwrap().unwrap();
    assert_eq!(source.mode_label(), "Прежнее значение требует проверки");
    assert_eq!(
        source
            .apply(Settings {
                reliable: true,
                allow_slower: true
            })
            .unwrap(),
        Settings {
            reliable: true,
            allow_slower: false
        }
    );
    let review = legacy_settings::Review::from_values(
        "3.18.7".into(),
        false,
        legacy_settings::Playback::Missing,
        [],
    )
    .unwrap();
    fs::write(root.0.join(legacy_settings::NAME), review.encode().unwrap()).unwrap();
    let missing = root.store().legacy().unwrap().unwrap();
    assert!(!missing.available());
    assert_eq!(missing.mode_label(), "Нет в прежнем профиле");
    assert!(missing.apply(Settings::default()).is_err());
}

#[cfg(unix)]
#[test]
fn source_symlink_and_replaced_parent_cannot_redirect_a_save() {
    use std::os::unix::fs::symlink;
    let root = Root::new();
    let other = Root::new();
    let source = other.legacy("ReliableInput", "true");
    symlink(
        other.0.join(legacy_settings::NAME),
        root.0.join(legacy_settings::NAME),
    )
    .unwrap();
    assert!(root.store().legacy().is_err());
    assert_eq!(
        fs::read(other.0.join(legacy_settings::NAME)).unwrap(),
        source
    );
    fs::remove_file(root.0.join(legacy_settings::NAME)).unwrap();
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
    assert!(!other.0.join(NAME).exists());
}
