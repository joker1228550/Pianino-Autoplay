use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-appearance-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join(NAME))
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn appearance_store_exact_codec_rejects_future_scale_and_trailing_bytes() {
    for scale in TextScale::ALL {
        let settings = Settings {
            text_scale: scale,
            ..Settings::default()
        };
        let bytes = settings.encode();
        assert_eq!(bytes.len(), 9);
        assert_eq!(&bytes[..8], b"PNAPPR1\0");
        assert_eq!(bytes[8], scale.percent());
        assert_eq!(Settings::decode(&bytes).unwrap(), settings);
    }
    let good = Settings::default().encode();
    for length in 0..good.len() {
        assert!(Settings::decode(&good[..length]).is_err());
    }
    for (at, value) in [(0, b'?'), (6, b'2'), (8, 0), (8, 120), (8, 255)] {
        let mut bad = good.clone();
        bad[at] = value;
        assert!(Settings::decode(&bad).is_err());
    }
    let mut trailing = good.to_vec();
    trailing.push(0);
    assert!(Settings::decode(&trailing).is_err());
}

#[test]
fn appearance_navigation_codec_preserves_v1_and_rejects_unsupported_v2() {
    assert_eq!(Settings::default().navigation, Navigation::Labelled);
    for text_scale in TextScale::ALL {
        let settings = Settings {
            text_scale,
            navigation: Navigation::Compact,
            ..Settings::default()
        };
        let encoded = settings.encode();
        assert_eq!(encoded.len(), 10);
        assert_eq!(&encoded[..8], b"PNAPPR2\0");
        assert_eq!(&encoded[8..], &[text_scale.percent(), 1]);
        assert_eq!(Settings::decode(&encoded), Ok(settings));
        let mut labelled = encoded.clone();
        labelled[9] = 0;
        let decoded = Settings::decode(&labelled).unwrap();
        assert_eq!(decoded.navigation, Navigation::Labelled);
        assert_eq!(decoded.text_scale, text_scale);
        assert_eq!(
            decoded.encode(),
            [b"PNAPPR1\0".as_slice(), &[text_scale.percent()]].concat()
        );
        for length in 0..encoded.len() {
            assert_eq!(Settings::decode(&encoded[..length]), Err(BAD));
        }
        for (at, value) in [(6, b'3'), (8, 0), (8, 120), (9, 2), (9, 255)] {
            let mut bad = encoded.clone();
            bad[at] = value;
            assert_eq!(Settings::decode(&bad), Err(BAD));
        }
        let mut trailing = encoded;
        trailing.push(0);
        assert_eq!(Settings::decode(&trailing), Err(BAD));
    }
}

fn panel_state(editor: Editor) -> State {
    State {
        applied: editor.current.settings,
        panel: Some(Panel {
            focus: Action::Scale(editor.draft.text_scale),
            editor,
            notice: String::new(),
            revision: 1,
        }),
        revision: 1,
    }
}

#[test]
fn appearance_navigation_cancel_and_explicit_save_preserve_both_preferences() {
    let root = Root::new();
    let path = root.0.join(NAME);
    fs::write(&path, b"PNAPPR1\0\x6e").unwrap();
    let mut state = panel_state(Editor::new(root.store()).unwrap());
    assert_eq!(state.applied.text_scale, TextScale::Large);
    assert_eq!(state.applied.navigation, Navigation::Labelled);
    assert!(
        !state
            .choose(Action::Navigation(Navigation::Compact))
            .unwrap()
    );
    assert!(!state.choose(Action::Scale(TextScale::Larger)).unwrap());
    assert_eq!(state.applied.navigation, Navigation::Labelled);
    assert_eq!(state.applied.text_scale, TextScale::Large);
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x6e");
    assert!(state.panel.as_ref().unwrap().editor.dirty());
    assert!(!state.choose(Action::Cancel).unwrap());
    assert!(state.panel.is_none());
    assert_eq!(state.applied, root.store().load().unwrap().settings);

    let mut editor = Editor::new(root.store()).unwrap();
    editor.set_text_scale(TextScale::Larger);
    editor.set_navigation(Navigation::Compact);
    editor.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR2\0\x7d\x01");
    assert!(!editor.dirty());
    let saved = editor.draft;
    let mut restarted = panel_state(Editor::new(root.store()).unwrap());
    assert_eq!(restarted.applied, saved);
    restarted.choose(Action::Reset).unwrap();
    assert_eq!(
        restarted.panel.as_ref().unwrap().editor.draft,
        Settings::default()
    );
    restarted.choose(Action::Cancel).unwrap();
    assert_eq!(restarted.applied, saved);
    assert_eq!(root.store().load().unwrap().settings, saved);

    let mut labelled = Editor::new(root.store()).unwrap();
    labelled.set_navigation(Navigation::Labelled);
    labelled.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x7d");
    let mut reset = Editor::new(root.store()).unwrap();
    reset.reset();
    reset.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x64");
}

#[test]
fn appearance_navigation_and_scale_share_the_same_guarded_atomic_snapshot() {
    let root = Root::new();
    let path = root.0.join(NAME);
    let mut first = Editor::new(root.store()).unwrap();
    let mut stale = Editor::new(root.store()).unwrap();
    first.set_navigation(Navigation::Compact);
    first.set_text_scale(TextScale::Large);
    first.save(&path).unwrap();
    stale.set_text_scale(TextScale::Larger);
    assert_eq!(stale.save(&path), Err(CHANGED));
    assert_eq!(stale.draft.text_scale, TextScale::Larger);
    assert_eq!(stale.draft.navigation, Navigation::Labelled);
    assert!(stale.dirty());
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR2\0\x6e\x01");
    assert_eq!(root.store().load().unwrap().settings, first.draft);

    let mut current = Editor::new(root.store()).unwrap();
    current.set_navigation(Navigation::Labelled);
    let busy = root.0.join(format!("{NAME}.writing"));
    fs::write(&busy, b"other writer").unwrap();
    assert_eq!(current.save(&path), Err(BUSY));
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR2\0\x6e\x01");
    assert_eq!(fs::read(busy).unwrap(), b"other writer");
    assert!(current.dirty());
}

#[test]
fn appearance_navigation_keyboard_stays_within_the_selected_group_and_cancel_is_reachable() {
    let root = Root::new();
    let mut state = panel_state(Editor::new(root.store()).unwrap());
    let mut reached = Vec::new();
    for _ in 0..Action::ALL.len() {
        reached.push(state.panel.as_ref().unwrap().focus);
        state.advance(false);
    }
    assert_eq!(reached, Action::ALL);
    assert_eq!(
        state.panel.as_ref().unwrap().focus,
        Action::Scale(TextScale::Normal)
    );
    state.advance(true);
    assert_eq!(state.panel.as_ref().unwrap().focus, Action::Save);
    state.advance(true);
    assert_eq!(state.panel.as_ref().unwrap().focus, Action::Cancel);
    for navigation in Navigation::ALL {
        let action = Action::Navigation(navigation);
        let next = action.adjacent(false).unwrap();
        assert_ne!(next, action);
        assert_eq!(next.adjacent(false), Some(action));
        assert_eq!(action.adjacent(true), Some(next));
        state.choose(action).unwrap();
        let draft = state.panel.as_ref().unwrap().editor.draft;
        assert_eq!(draft.text_scale, TextScale::Normal);
        assert_eq!(draft.navigation, navigation);
        assert_eq!(
            Action::ALL
                .iter()
                .filter(|a| a.selected(draft) == Some(true))
                .count(),
            4
        );
        assert_eq!(state.applied, Settings::default());
    }
    for scale in TextScale::ALL {
        let next = Action::Scale(scale).adjacent(false).unwrap();
        assert!(matches!(next, Action::Scale(_)));
        assert_eq!(next.adjacent(true), Some(Action::Scale(scale)));
    }
    for motion in MotionPreference::ALL {
        let action = Action::Motion(motion);
        assert_eq!(action.group(), Some("appearance.motion"));
        let next = action.adjacent(false).unwrap();
        assert_ne!(next, action);
        assert_eq!(action.adjacent(true), Some(next));
        assert_eq!(next.adjacent(false), Some(action));
        let before = state.panel.as_ref().unwrap().editor.draft;
        state.choose(action).unwrap();
        let after = state.panel.as_ref().unwrap().editor.draft;
        assert_eq!(after.motion, motion);
        assert_eq!(after.text_scale, before.text_scale);
        assert_eq!(after.navigation, before.navigation);
        for group in [
            "appearance.scales",
            "appearance.navigation",
            "appearance.keyboard",
            "appearance.motion",
        ] {
            assert_eq!(
                Action::ALL
                    .iter()
                    .filter(|choice| choice.group() == Some(group)
                        && choice.selected(after) == Some(true))
                    .count(),
                1
            );
        }
        assert_eq!(state.applied, Settings::default());
    }
    assert_eq!(Action::Cancel.adjacent(false), None);
    state.choose(Action::Cancel).unwrap();
    assert!(state.panel.is_none());
    assert!(!root.0.join(NAME).exists());
}

#[test]
fn appearance_reduced_motion_v3_is_exact_and_system_roundtrips_existing_formats() {
    assert_eq!(Settings::default().motion, MotionPreference::System);
    for text_scale in TextScale::ALL {
        for navigation in Navigation::ALL {
            let settings = Settings {
                text_scale,
                navigation,
                motion: MotionPreference::Reduced,
                ..Settings::default()
            };
            let encoded = settings.encode();
            assert_eq!(encoded.len(), 11);
            assert_eq!(&encoded[..8], b"PNAPPR3\0");
            assert_eq!(
                &encoded[8..],
                &[
                    text_scale.percent(),
                    u8::from(navigation == Navigation::Compact),
                    1
                ]
            );
            assert_eq!(Settings::decode(&encoded), Ok(settings));
            let mut system = encoded.clone();
            system[10] = 0;
            let restored = Settings::decode(&system).unwrap();
            assert_eq!(
                restored,
                Settings {
                    motion: MotionPreference::System,
                    ..settings
                }
            );
            let legacy = if navigation == Navigation::Compact {
                [b"PNAPPR2\0".as_slice(), &[text_scale.percent(), 1]].concat()
            } else {
                [b"PNAPPR1\0".as_slice(), &[text_scale.percent()]].concat()
            };
            assert_eq!(restored.encode(), legacy);
            assert_eq!(Settings::decode(&legacy), Ok(restored));
            for length in 0..encoded.len() {
                assert_eq!(Settings::decode(&encoded[..length]), Err(BAD));
            }
            for (at, value) in [(6, b'4'), (8, 0), (8, 120), (9, 2), (10, 2), (10, 255)] {
                let mut bad = encoded.clone();
                bad[at] = value;
                assert_eq!(Settings::decode(&bad), Err(BAD));
            }
            let mut trailing = encoded;
            trailing.push(0);
            assert_eq!(Settings::decode(&trailing), Err(BAD));
        }
    }
}

#[test]
fn hidden_keyboard_codec_retains_every_other_choice_and_shown_keeps_legacy_bytes() {
    for text_scale in TextScale::ALL {
        for navigation in Navigation::ALL {
            for motion in MotionPreference::ALL {
                let shown = Settings {
                    text_scale,
                    navigation,
                    motion,
                    keyboard: KeyboardVisibility::Shown,
                };
                let old = shown.encode();
                assert!(old.len() <= 11);
                assert_eq!(Settings::decode(&old), Ok(shown));
                let hidden = Settings {
                    keyboard: KeyboardVisibility::Hidden,
                    ..shown
                };
                let bytes = hidden.encode();
                assert_eq!(bytes.len(), 12);
                assert_eq!(&bytes[..8], b"PNAPPR4\0");
                assert_eq!(
                    &bytes[8..],
                    &[
                        text_scale.percent(),
                        u8::from(navigation == Navigation::Compact),
                        motion as u8,
                        1
                    ]
                );
                assert_eq!(Settings::decode(&bytes), Ok(hidden));
                let mut visible = bytes.clone();
                visible[11] = 0;
                assert_eq!(Settings::decode(&visible).unwrap().encode(), old);
                for length in 0..bytes.len() {
                    assert_eq!(Settings::decode(&bytes[..length]), Err(BAD));
                }
                for (at, value) in [(6, b'5'), (8, 120), (9, 2), (10, 2), (11, 2), (11, 255)] {
                    let mut invalid = bytes.clone();
                    invalid[at] = value;
                    assert_eq!(Settings::decode(&invalid), Err(BAD));
                }
                let mut trailing = bytes;
                trailing.push(0);
                assert_eq!(Settings::decode(&trailing), Err(BAD));
            }
        }
    }
}

#[test]
fn keyboard_choice_is_a_draft_until_save_and_survives_restart_without_changing_other_settings() {
    let root = Root::new();
    let path = root.0.join(NAME);
    let original = b"PNAPPR3\0\x7d\x01\x01";
    fs::write(&path, original).unwrap();
    let mut state = panel_state(Editor::new(root.store()).unwrap());
    let applied = state.applied;
    for keyboard in KeyboardVisibility::ALL {
        let action = Action::Keyboard(keyboard);
        assert_eq!(action.group(), Some("appearance.keyboard"));
        let adjacent = action.adjacent(false).unwrap();
        assert_ne!(adjacent, action);
        assert_eq!(adjacent.adjacent(true), Some(action));
        assert_eq!(action.adjacent(true), Some(adjacent));
        state.choose(action).unwrap();
        assert_eq!(
            state.panel.as_ref().unwrap().editor.draft.keyboard,
            keyboard
        );
        assert_eq!(state.applied, applied);
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    state.choose(Action::Cancel).unwrap();
    assert_eq!(state.applied, applied);
    assert_eq!(root.store().load().unwrap().settings, applied);
    let mut editor = Editor::new(root.store()).unwrap();
    editor.set_keyboard(KeyboardVisibility::Hidden);
    let saved = editor.save(&path).unwrap();
    assert_eq!(
        saved,
        Settings {
            keyboard: KeyboardVisibility::Hidden,
            ..applied
        }
    );
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR4\0\x7d\x01\x01\x01");
    let mut restarted = Editor::new(root.store()).unwrap();
    assert_eq!(restarted.draft, saved);
    restarted.set_keyboard(KeyboardVisibility::Shown);
    assert_eq!(restarted.save(&path).unwrap(), applied);
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn keyboard_save_refuses_a_concurrent_appearance_edit_and_keeps_its_draft() {
    let root = Root::new();
    let path = root.0.join(NAME);
    let mut first = Editor::new(root.store()).unwrap();
    let mut second = Editor::new(root.store()).unwrap();
    first.set_keyboard(KeyboardVisibility::Hidden);
    second.set_navigation(Navigation::Compact);
    second.save(&path).unwrap();
    assert_eq!(first.save(&path), Err(CHANGED));
    assert_eq!(first.draft.keyboard, KeyboardVisibility::Hidden);
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR2\0\x64\x01");
}

#[test]
fn appearance_motion_cancel_save_restart_and_reset_keep_navigation_and_hud_independent() {
    let root = Root::new();
    let path = root.0.join(NAME);
    fs::write(&path, b"PNAPPR2\0\x7d\x01").unwrap();
    let hud = root.0.join("desktop-settings.v1");
    let hud_store = crate::desktop_settings::Store::new(hud.clone());
    let hud_settings = crate::desktop_settings::Hud {
        still: true,
        ..Default::default()
    };
    hud_store
        .save_hud(hud_settings, &hud_store.load().unwrap())
        .unwrap();
    let hud_bytes = fs::read(&hud).unwrap();
    let original = root.store().load().unwrap().settings;
    let mut state = panel_state(Editor::new(root.store()).unwrap());
    state
        .choose(Action::Motion(MotionPreference::Reduced))
        .unwrap();
    assert_eq!(state.applied, original);
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR2\0\x7d\x01");
    assert!(state.panel.as_ref().unwrap().editor.dirty());
    state.choose(Action::Cancel).unwrap();
    assert!(state.panel.is_none());
    assert_eq!(state.applied, original);

    let mut editor = Editor::new(root.store()).unwrap();
    editor.set_motion(MotionPreference::Reduced);
    editor.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR3\0\x7d\x01\x01");
    assert!(!editor.dirty());
    let saved = root.store().load().unwrap().settings;
    assert_eq!(
        saved,
        Settings {
            motion: MotionPreference::Reduced,
            ..original
        }
    );
    let mut restarted = panel_state(Editor::new(root.store()).unwrap());
    assert_eq!(restarted.applied, saved);
    restarted.choose(Action::Reset).unwrap();
    assert_eq!(
        restarted.panel.as_ref().unwrap().editor.draft,
        Settings::default()
    );
    restarted.choose(Action::Cancel).unwrap();
    assert_eq!(restarted.applied, saved);
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR3\0\x7d\x01\x01");

    let mut editor = Editor::new(root.store()).unwrap();
    editor.set_motion(MotionPreference::System);
    editor.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR2\0\x7d\x01");
    assert_eq!(fs::read(hud).unwrap(), hud_bytes);
    assert_eq!(hud_store.load().unwrap().settings.hud, hud_settings);
}

#[test]
fn appearance_motion_uses_the_same_stale_writer_guard_and_preserves_unknown_profile_bytes() {
    let root = Root::new();
    let path = root.0.join(NAME);
    fs::write(&path, b"PNAPPR1\0\x64").unwrap();
    let mut motion = Editor::new(root.store()).unwrap();
    motion.set_motion(MotionPreference::Reduced);
    let mut other = Editor::new(root.store()).unwrap();
    other.set_navigation(Navigation::Compact);
    other.set_text_scale(TextScale::Larger);
    other.save(&path).unwrap();
    assert_eq!(motion.save(&path), Err(CHANGED));
    assert_eq!(motion.draft.motion, MotionPreference::Reduced);
    assert!(motion.dirty());
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR2\0\x7d\x01");
    for bytes in [
        b"PNAPPR3\0\x64\x00\x02".as_slice(),
        b"PNAPPR4\0\x64\x00\x01".as_slice(),
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(Editor::new(root.store()).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn appearance_store_cancel_is_read_only_then_explicit_save_reset_and_restart() {
    let root = Root::new();
    let path = root.0.join("new-profile").join(NAME);
    let store = Store::new(path.clone());
    let mut editor = Editor::new(store.clone()).unwrap();
    editor.set_text_scale(TextScale::Larger);
    assert!(editor.dirty());
    drop(editor);
    assert!(!path.parent().unwrap().exists());
    assert_eq!(store.load().unwrap().settings, Settings::default());
    let mut editor = Editor::new(store.clone()).unwrap();
    editor.set_text_scale(TextScale::Large);
    editor.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x6e");
    assert!(!editor.dirty());
    let mut restarted = Editor::new(store.clone()).unwrap();
    assert_eq!(restarted.draft.text_scale, TextScale::Large);
    restarted.reset();
    assert!(restarted.dirty());
    drop(restarted);
    assert_eq!(store.load().unwrap().settings.text_scale, TextScale::Large);
    let mut reset = Editor::new(store).unwrap();
    reset.reset();
    reset.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x64");
}

#[test]
fn appearance_store_stale_or_switched_profile_retains_draft_and_all_other_bytes() {
    let root = Root::new();
    let path = root.0.join(NAME);
    for name in [
        "desktop-settings.v1",
        "playback-settings.v1",
        "shortcuts.v1",
        "ready.pianino",
    ] {
        fs::write(root.0.join(name), name).unwrap();
    }
    let mut first = Editor::new(root.store()).unwrap();
    let mut stale = Editor::new(root.store()).unwrap();
    first.set_text_scale(TextScale::Large);
    first.save(&path).unwrap();
    stale.set_text_scale(TextScale::Larger);
    assert_eq!(stale.save(&path), Err(CHANGED));
    assert_eq!(stale.draft.text_scale, TextScale::Larger);
    assert!(stale.dirty());
    let other = root.0.join("other").join(NAME);
    assert_eq!(first.save(&other), Err(CHANGED));
    assert!(!other.parent().unwrap().exists());
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x6e");
    for name in [
        "desktop-settings.v1",
        "playback-settings.v1",
        "shortcuts.v1",
        "ready.pianino",
    ] {
        assert_eq!(fs::read(root.0.join(name)).unwrap(), name.as_bytes());
    }
}

#[test]
fn appearance_store_corrupt_future_and_busy_files_are_never_replaced() {
    let root = Root::new();
    let path = root.0.join(NAME);
    for bytes in [
        b"unknown".as_slice(),
        b"PNAPPR2\0\x64".as_slice(),
        b"PNAPPR1\0\x78".as_slice(),
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(Editor::new(root.store()).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    fs::remove_file(&path).unwrap();
    let mut editor = Editor::new(root.store()).unwrap();
    let sentinel = root.0.join(format!("{NAME}.writing"));
    fs::write(&sentinel, b"owned by another writer").unwrap();
    editor.set_text_scale(TextScale::Larger);
    assert_eq!(editor.save(&path), Err(BUSY));
    assert!(!path.exists());
    assert_eq!(fs::read(&sentinel).unwrap(), b"owned by another writer");
    assert!(editor.dirty());
    fs::remove_file(sentinel).unwrap();
    editor.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x7d");
    assert!(Store::new(NAME.into()).load().is_err());
}

#[cfg(unix)]
#[test]
fn appearance_store_refuses_a_symlink_file_or_changed_parent_identity() {
    use std::os::unix::fs::symlink;
    let root = Root::new();
    let destination = root.0.join("original");
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join(NAME), Settings::default().encode()).unwrap();
    symlink(destination.join(NAME), root.0.join(NAME)).unwrap();
    assert!(root.store().load().is_err());
    let view = root.0.join("view");
    symlink(&destination, &view).unwrap();
    let path = view.join(NAME);
    let mut editor = Editor::new(Store::new(path.clone())).unwrap();
    editor.set_text_scale(TextScale::Larger);
    let replacement = root.0.join("replacement");
    fs::create_dir(&replacement).unwrap();
    fs::write(replacement.join(NAME), Settings::default().encode()).unwrap();
    fs::remove_file(&view).unwrap();
    symlink(&replacement, &view).unwrap();
    assert_eq!(editor.save(&path), Err(CHANGED));
    assert_eq!(fs::read(destination.join(NAME)).unwrap(), b"PNAPPR1\0\x64");
    assert_eq!(fs::read(replacement.join(NAME)).unwrap(), b"PNAPPR1\0\x64");
}
