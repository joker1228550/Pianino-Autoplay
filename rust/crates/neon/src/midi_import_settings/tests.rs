use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-midi-import-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join(NAME))
    }
    fn legacy(&self, mode: &str, octave: &str) -> Vec<u8> {
        let review = legacy_settings::Review::from_values(
            "3.18.4.0".into(),
            true,
            legacy_settings::Playback::Missing,
            [
                ("AutoMidiOctave".into(), mode.into()),
                ("MidiOctaveOffset".into(), octave.into()),
                ("KeyboardMode".into(), "ReliableInput".into()),
                ("TempoChangesExplicitlyAllowed".into(), "true".into()),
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
fn midi_import_codec_is_exact_and_future_or_damaged_bytes_stay_invalid() {
    for automatic in [false, true] {
        for octave in -3..=3 {
            let value = Settings { automatic, octave };
            assert_eq!(Settings::decode(&value.encode().unwrap()).unwrap(), value);
        }
    }
    let good = Settings::default().encode().unwrap();
    for size in 0..good.len() {
        assert!(Settings::decode(&good[..size]).is_err());
    }
    for (at, byte) in [(6, b'2'), (8, 2), (9, 7)] {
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
    let original = root.legacy("true", "-2");
    let mut editor = Editor::new(root.store()).unwrap();
    assert_eq!(editor.current.settings, Settings::default());
    assert_eq!(editor.legacy.as_ref().unwrap().release(), "3.18.4.0");
    assert!(editor.legacy.as_ref().unwrap().backup());
    editor.import().unwrap();
    assert_eq!(
        editor.draft,
        Settings {
            automatic: true,
            octave: -2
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
    let legacy = root.legacy("true", "-2");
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
            automatic: true,
            octave: -2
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
    root.legacy("true", "-2");
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    root.legacy("false", "1");
    assert_eq!(editor.save(&root.0.join(NAME)).unwrap_err(), SOURCE_CHANGED);
    assert!(editor.from_legacy && editor.draft.automatic);
    assert!(!root.0.join(NAME).exists());
    let other = Root::new();
    assert_eq!(editor.save(&other.0.join(NAME)).unwrap_err(), CHANGED);
    assert!(!other.0.join(NAME).exists());
}

#[test]
fn concurrent_and_busy_writers_keep_current_bytes_and_editable_draft() {
    let root = Root::new();
    root.legacy("true", "-2");
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    let first = root.store().load().unwrap();
    root.store()
        .save(
            Settings {
                automatic: false,
                octave: -2,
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
    assert!(editor.draft.automatic);
    assert_eq!(fs::read(&stage).unwrap(), b"another writer");
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), before);
}

#[test]
fn corrupt_settings_and_unknown_legacy_schema_are_visible_without_replacement() {
    let root = Root::new();
    fs::write(root.0.join(NAME), b"future MIDI import schema").unwrap();
    assert_eq!(Editor::new(root.store()).err().unwrap(), BAD);
    assert_eq!(
        fs::read(root.0.join(NAME)).unwrap(),
        b"future MIDI import schema"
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
    root.legacy("future-mode", "1");
    let source = root.store().legacy().unwrap().unwrap();
    assert_eq!(source.mode_label(), "Прежнее значение требует проверки");
    assert_eq!(
        source
            .apply(Settings {
                automatic: true,
                octave: -2
            })
            .unwrap(),
        Settings {
            automatic: true,
            octave: 1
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
    let source = other.legacy("true", "-2");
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

fn midi(notes: &[(u8, u8)]) -> Vec<u8> {
    let mut track = Vec::new();
    for &(channel, pitch) in notes {
        track.extend([0, 0x90 | channel, pitch, 90, 96, 0x80 | channel, pitch, 0]);
    }
    track.extend([0, 0xff, 0x2f, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
    bytes.extend((track.len() as u32).to_be_bytes());
    bytes.extend(track);
    bytes
}

#[test]
fn defaults_are_a_literal_noop_even_with_edge_pitches_and_drums() {
    let bytes = midi(&[(0, 0), (1, 127), (9, 35)]);
    let mut project = pianino_midi::Project::new(&bytes).unwrap();
    let initial = project.song().clone();
    assert_eq!(Settings::default().arrange(&mut project).unwrap(), None);
    assert_eq!(project.song(), &initial);
    assert_eq!(project.bytes(), bytes);
    assert_eq!(project.revision(), 0);
    assert!(!project.can_undo());
    assert!(project.mix().is_empty());
}

#[test]
fn octaves_use_twelve_semitones_leave_channel_ten_and_source_unchanged_and_undo_atomically() {
    let bytes = midi(&[(0, 48), (1, 60), (9, 35)]);
    for octave in -3..=3 {
        let mut project = pianino_midi::Project::new(&bytes).unwrap();
        let source = project.original().clone();
        let result = Settings {
            automatic: false,
            octave,
        }
        .arrange(&mut project)
        .unwrap();
        assert_eq!(project.bytes(), bytes);
        assert_eq!(project.original(), &source);
        let expected = source
            .notes
            .iter()
            .map(|n| {
                if n.channel == 9 {
                    n.pitch
                } else {
                    (i16::from(n.pitch) + i16::from(octave) * 12) as u8
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            project
                .song()
                .notes
                .iter()
                .map(|n| n.pitch)
                .collect::<Vec<_>>(),
            expected
        );
        assert!(
            project
                .song()
                .notes
                .iter()
                .zip(&source.notes)
                .all(|(a, b)| a.start_tick == b.start_tick
                    && a.end_tick == b.end_tick
                    && a.velocity == b.velocity
                    && a.channel == b.channel)
        );
        if octave == 0 {
            assert!(result.is_none());
            assert!(!project.can_undo());
        } else {
            assert_eq!(result.unwrap().octave, octave);
            assert!(project.undo().unwrap());
            assert_eq!(project.song(), &source);
            assert!(!project.can_undo());
            assert!(project.redo().unwrap());
            assert_eq!(
                project
                    .song()
                    .notes
                    .iter()
                    .map(|n| n.pitch)
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}

#[test]
fn automatic_uses_melodic_bounds_and_preserves_the_manual_choice() {
    let choice = Settings {
        automatic: true,
        octave: -3,
    };
    let bytes = midi(&[(0, 24), (1, 36), (9, 127)]);
    let mut project = pianino_midi::Project::new(&bytes).unwrap();
    let result = choice.arrange(&mut project).unwrap().unwrap();
    assert_eq!(result.octave, 1);
    assert!(result.automatic);
    assert_eq!(choice.octave, -3);
    assert_eq!(
        project
            .song()
            .notes
            .iter()
            .map(|n| n.pitch)
            .collect::<Vec<_>>(),
        [36, 48, 127]
    );
    for (minimum, maximum, expected) in [
        (0, 0, 3),
        (127, 127, -3),
        (36, 96, 0),
        (35, 97, 0),
        (0, 127, 0),
    ] {
        assert_eq!(auto_octave(minimum, maximum), expected);
    }
}

#[test]
fn invalid_manual_range_is_refused_before_any_change_or_history() {
    for (pitch, octave) in [(0, -1), (127, 1), (96, 3), (35, -3)] {
        let bytes = midi(&[(0, pitch), (9, 35)]);
        let mut project = pianino_midi::Project::new(&bytes).unwrap();
        let source = project.song().clone();
        let error = Settings {
            automatic: false,
            octave,
        }
        .arrange(&mut project)
        .unwrap_err();
        assert!(error.contains("диапазон MIDI"), "{error}");
        assert_eq!(project.song(), &source);
        assert!(project.mix().is_empty());
        assert_eq!(project.revision(), 0);
        assert!(!project.can_undo());
    }
    let root = Root::new();
    let current = root.store().load().unwrap();
    for octave in [i8::MIN, -4, 4, i8::MAX] {
        assert!(
            root.store()
                .save(
                    Settings {
                        automatic: true,
                        octave
                    },
                    &current,
                    None
                )
                .is_err()
        );
        assert!(!root.0.join(NAME).exists());
    }
}

#[test]
fn saved_arrangement_keeps_exact_smf_and_octave_and_cannot_be_rebased() {
    let bytes = midi(&[(0, 48), (1, 60), (9, 35)]);
    let mut project = pianino_midi::Project::new(&bytes).unwrap();
    Settings {
        automatic: false,
        octave: 2,
    }
    .arrange(&mut project)
    .unwrap();
    let snapshot =
        pianino_midi::project_file::encode_layers(&project, [None, None], 0, "source.mid").unwrap();
    let (mut reopened, layers, active) =
        pianino_midi::project_file::decode_layers(&snapshot).unwrap();
    assert!(layers.iter().all(Option::is_none));
    assert_eq!(active, 0);
    assert_eq!(reopened.project.bytes(), bytes);
    assert_eq!(reopened.project.original(), project.original());
    assert_eq!(reopened.project.song(), project.song());
    assert_eq!(reopened.project.mix(), project.mix());
    assert!(
        Settings {
            automatic: false,
            octave: -1
        }
        .arrange(&mut reopened.project)
        .is_err()
    );
    assert_eq!(reopened.project.song(), project.song());
}

#[test]
fn reset_changes_only_the_draft_and_cancel_keeps_the_published_choice() {
    let root = Root::new();
    root.legacy("true", "-2");
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    editor.save(&root.0.join(NAME)).unwrap();
    let before = fs::read(root.0.join(NAME)).unwrap();
    editor.reset();
    assert_eq!(editor.draft, Settings::default());
    assert!(!editor.from_legacy);
    assert_eq!(fs::read(root.0.join(NAME)).unwrap(), before);
    drop(editor);
    assert_eq!(
        root.store().load().unwrap().settings,
        Settings {
            automatic: true,
            octave: -2
        }
    );
    let mut editor = Editor::new(root.store()).unwrap();
    editor.import().unwrap();
    editor.reset();
    root.legacy("false", "1");
    editor.save(&root.0.join(NAME)).unwrap();
    assert_eq!(root.store().load().unwrap().settings, Settings::default());
}
