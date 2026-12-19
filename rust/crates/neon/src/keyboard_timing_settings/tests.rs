use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-keyboard-timing-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join(NAME))
    }
    fn legacy(&self, automatic: &str, hold: &str) -> Vec<u8> {
        let review = legacy_settings::Review::from_values(
            "3.18.7.0".into(),
            true,
            legacy_settings::Playback::Missing,
            [
                ("AutoTuneKeyboard", automatic),
                ("SingleKeyHoldMs", hold),
                ("ChordInternalDelayMs", "6"),
                ("MaxNotesPerBurst", "4"),
                ("BurstGapMs", "12"),
                ("KeyboardMode", "ReliableInput"),
                ("TempoChangesExplicitlyAllowed", "true"),
                ("GetSongBpmApiKey", "SECRET-NOT-FOR-REVIEW"),
            ]
            .map(|(k, v)| (k.into(), v.into())),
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
fn chosen() -> Settings {
    Settings::parse(false, ["35", "6", "4", "12"]).unwrap()
}

#[test]
fn timing_codec_is_exact_and_accepts_literal_zero_and_full_legacy_ranges() {
    for automatic in [false, true] {
        for fields in [
            ["1", "0", "1", "0"],
            ["10000", "10000", "128", "10000"],
            ["25", "8", "5", "15"],
        ] {
            let value = Settings::parse(automatic, fields).unwrap();
            assert_eq!(Settings::decode(&value.encode().unwrap()).unwrap(), value);
        }
    }
    let good = Settings::default().encode().unwrap();
    for size in 0..good.len() {
        assert!(Settings::decode(&good[..size]).is_err());
    }
    for (at, byte) in [(6, b'2'), (8, 2), (9, 0), (13, 0)] {
        let mut bad = good.clone();
        bad[at] = byte;
        assert!(Settings::decode(&bad).is_err());
    }
    let mut long = good;
    long.push(0);
    assert!(Settings::decode(&long).is_err());
    assert_eq!(Settings::default().choice(), TimingChoice::Automatic);
}

#[test]
fn numeric_drafts_refuse_signs_overflow_and_out_of_range_without_clamping() {
    for bad in ["", "-1", "+1", "1.5", " 1", "1 ", "١", "65536", "100001"] {
        assert!(
            Settings::parse(false, [bad, "0", "1", "0"]).is_err(),
            "{bad}"
        );
    }
    for fields in [
        ["0", "0", "1", "0"],
        ["10001", "0", "1", "0"],
        ["1", "10001", "1", "0"],
        ["1", "0", "0", "0"],
        ["1", "0", "129", "0"],
        ["1", "0", "1", "10001"],
    ] {
        assert!(Settings::parse(false, fields).is_err());
        assert!(Settings::parse(true, fields).is_err());
    }
    assert_eq!(
        Settings::parse(false, ["00035", "00006", "00004", "00012"]).unwrap(),
        chosen()
    );
}

#[test]
fn legacy_review_import_and_cancel_do_not_activate_or_write_a_default() {
    let root = Root::new();
    let original = root.legacy("false", "35");
    let mut editor = Editor::new(root.store()).unwrap();
    assert_eq!(editor.current.settings, Settings::default());
    let legacy = editor.legacy.as_ref().unwrap();
    assert_eq!(legacy.release(), "3.18.7.0");
    assert!(legacy.backup());
    assert_eq!(legacy.label("AutoTuneKeyboard"), "Вручную");
    assert_eq!(legacy.label("SingleKeyHoldMs"), "35");
    assert!(!String::from_utf8_lossy(&original).contains("SECRET"));
    editor.import().unwrap();
    assert_eq!(editor.draft, chosen());
    assert!(editor.from_legacy);
    assert_eq!(root.store().load().unwrap().settings, Settings::default());
    drop(editor);
    assert!(!root.0.join(NAME).exists());
    assert_eq!(
        fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
        original
    );
}

#[test]
fn explicit_save_and_restart_restore_all_five_values_and_reset_is_only_a_draft() {
    let root = Root::new();
    let legacy = root.legacy("false", "35");
    for name in [
        "preparation-settings.v1",
        "midi-import-settings.v1",
        "desktop-settings.v1",
        "shortcuts.v1",
        "active-song.pianino",
    ] {
        fs::write(root.0.join(name), format!("unchanged:{name}")).unwrap();
    }
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    editor.save(&root.0.join(NAME)).unwrap();
    let mut restarted = Editor::new(root.store()).unwrap();
    assert_eq!(restarted.current.settings, chosen());
    assert!(!restarted.from_legacy);
    restarted.reset();
    assert_eq!(restarted.draft, Settings::default());
    assert_eq!(root.store().load().unwrap().settings, chosen());
    restarted.save(&root.0.join(NAME)).unwrap();
    assert_eq!(root.store().load().unwrap().settings, Settings::default());
    for name in [
        "preparation-settings.v1",
        "midi-import-settings.v1",
        "desktop-settings.v1",
        "shortcuts.v1",
        "active-song.pianino",
    ] {
        assert_eq!(
            fs::read(root.0.join(name)).unwrap(),
            format!("unchanged:{name}").as_bytes()
        );
    }
    assert_eq!(
        fs::read(root.0.join(legacy_settings::NAME)).unwrap(),
        legacy
    );
}

#[test]
fn automatic_keeps_the_manual_draft_for_later_without_activating_it() {
    let root = Root::new();
    let mut editor = Editor::new(root.store()).unwrap();
    editor.draft = Settings {
        automatic: true,
        ..chosen()
    };
    editor.save(&root.0.join(NAME)).unwrap();
    let saved = root.store().load().unwrap().settings;
    assert_eq!(saved.manual, chosen().manual);
    assert_eq!(saved.choice(), TimingChoice::Automatic);
    assert_eq!(
        Settings {
            automatic: false,
            ..saved
        }
        .choice(),
        TimingChoice::Manual(chosen().manual)
    );
}

#[test]
fn changed_source_profile_and_concurrent_writers_preserve_drafts_and_disk_bytes() {
    let root = Root::new();
    root.legacy("false", "35");
    let mut one = Editor::new(root.store()).unwrap();
    one.import().unwrap();
    root.legacy("true", "40");
    assert_eq!(one.save(&root.0.join(NAME)).unwrap_err(), SOURCE_CHANGED);
    assert_eq!(one.draft, chosen());
    assert!(!root.0.join(NAME).exists());
    let other = Root::new();
    assert_eq!(one.save(&other.0.join(NAME)).unwrap_err(), CHANGED);
    let mut current = Editor::new(root.store()).unwrap();
    let mut stale = Editor::new(root.store()).unwrap();
    current.draft = chosen();
    current.save(&root.0.join(NAME)).unwrap();
    let saved = fs::read(root.0.join(NAME)).unwrap();
    stale.reset();
    assert_eq!(stale.save(&root.0.join(NAME)).unwrap_err(), CHANGED);
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), saved);
    let mut busy = Editor::new(root.store()).unwrap();
    busy.reset();
    fs::write(root.0.join(format!("{NAME}.writing")), b"another writer").unwrap();
    assert_eq!(busy.save(&root.0.join(NAME)).unwrap_err(), BUSY);
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), saved);
}

#[test]
fn corrupt_or_future_settings_are_never_overwritten_or_silently_activated() {
    let root = Root::new();
    root.legacy("false", "35");
    for bytes in [
        b"PNTIME2\0future".to_vec(),
        vec![0; 513],
        b"damaged".to_vec(),
    ] {
        fs::write(root.0.join(NAME), &bytes).unwrap();
        assert!(root.store().load().is_err());
        assert!(Editor::new(root.store()).is_err());
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), bytes);
    }
}

#[test]
fn unusable_legacy_values_are_reviewed_and_missing_values_keep_current_draft() {
    let root = Root::new();
    root.legacy("unknown-mode", "10001");
    let mut editor = Editor::new(root.store()).unwrap();
    assert_eq!(
        editor.legacy.as_ref().unwrap().label("SingleKeyHoldMs"),
        "Требует проверки"
    );
    editor.import().unwrap();
    assert!(editor.draft.automatic);
    assert_eq!(editor.draft.manual.hold_ms, 25);
    assert_eq!(editor.draft.manual.modifier_lead_ms, 6);
    let values = editor.draft;
    fs::write(root.0.join(legacy_settings::NAME), b"broken ledger").unwrap();
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), SOURCE_CHANGED);
    let fresh = Editor::new(root.store()).unwrap();
    assert!(fresh.legacy.is_none());
    assert!(!fresh.notice.is_empty());
    assert_eq!(editor.draft, values);
    assert!(!root.0.join(NAME).exists());
}

#[test]
fn partial_legacy_import_preserves_the_current_typed_manual_fields() {
    let root = Root::new();
    let review = legacy_settings::Review::from_values(
        "3.18.7.0".into(),
        false,
        legacy_settings::Playback::Missing,
        [
            ("AutoTuneKeyboard".into(), "false".into()),
            ("ChordInternalDelayMs".into(), "6".into()),
        ],
    )
    .unwrap();
    fs::write(root.0.join(legacy_settings::NAME), review.encode().unwrap()).unwrap();
    let mut editor = Editor::new(root.store()).unwrap();
    // The panel synchronizes its current edit controls before IMPORT.
    editor.draft = Settings::parse(false, ["41", "9", "7", "14"]).unwrap();
    editor.import().unwrap();
    assert_eq!(
        editor.draft,
        Settings::parse(false, ["41", "6", "7", "14"]).unwrap()
    );
    assert_eq!(root.store().load().unwrap().settings, Settings::default());
}
