use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-assist-preferences-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> PathBuf {
        self.0.join(NAME)
    }
    fn editor(&self) -> Editor {
        Editor::new(Store::new(self.path())).unwrap()
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn adaptive() -> Choice {
    Choice {
        fixed: false,
        level: Level::Hard,
        speed: 70,
    }
}

#[test]
fn exact_codec_accepts_only_supported_local_choices_and_both_layouts() {
    for keyboard in [Mapping::Studio, Mapping::Virtual] {
        for fixed in [true, false] {
            for level in Level::ALL {
                for speed in crate::desk::SPEEDS {
                    let mut settings = Settings::default();
                    settings.choices[index(keyboard)] = Some(Choice {
                        fixed,
                        level,
                        speed,
                    });
                    let bytes = settings.encode().unwrap();
                    assert_eq!(bytes.len(), 16);
                    assert_eq!(Settings::decode(&bytes).unwrap(), settings);
                }
            }
        }
    }
    let mut settings = Settings::default();
    settings.choices[0] = Some(adaptive());
    let good = settings.encode().unwrap();
    for size in 0..good.len() {
        assert!(Settings::decode(&good[..size]).is_err());
    }
    for (at, value) in [
        (0, b'?'),
        (6, b'2'),
        (8, 2),
        (9, 2),
        (10, 5),
        (11, 90),
        (15, 1),
    ] {
        let mut bad = good.clone();
        bad[at] = value;
        assert!(Settings::decode(&bad).is_err());
    }
    let mut trailing = good;
    trailing.push(0);
    assert!(Settings::decode(&trailing).is_err());
}

#[test]
fn viewing_and_cancelling_create_no_profile_or_remembered_draft() {
    let root = Root::new();
    let path = root.0.join("absent").join(NAME);
    let editor = Editor::new(Store::new(path.clone())).unwrap();
    assert!(!editor.damaged());
    assert_eq!(editor.selected(Mapping::Studio), None);
    assert_eq!(editor.selected(Mapping::Virtual), None);
    drop(editor);
    assert!(!path.parent().unwrap().exists());
    assert!(Editor::new(Store::new(PathBuf::from(NAME))).is_err());
}

#[test]
fn accepted_choice_survives_restart_without_crossing_keyboard_or_skill_ownership() {
    let root = Root::new();
    let fixed = Choice {
        fixed: true,
        level: Level::Easy,
        speed: 85,
    };
    root.editor()
        .save(&root.path(), Mapping::Studio, fixed)
        .unwrap();
    let restarted = root.editor();
    assert_eq!(restarted.selected(Mapping::Studio), Some(fixed));
    assert_eq!(restarted.selected(Mapping::Virtual), None);
    restarted
        .save(&root.path(), Mapping::Virtual, adaptive())
        .unwrap();
    let next = root.editor();
    assert_eq!(next.selected(Mapping::Studio), Some(fixed));
    assert_eq!(next.selected(Mapping::Virtual), Some(adaptive()));
    assert_eq!(fs::read(root.path()).unwrap().len(), 16);
    // The format has exactly two explicit Choices. It cannot carry a Skill,
    // profile identity, prepared Session, run ID or remembered Start command.
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn learning_restores_the_exact_layout_choice_into_real_idle_training_without_writes() {
    use crate::{model::Chart, training::setup::Options};
    let root = Root::new();
    let fixed = Choice {
        fixed: true,
        level: Level::Easy,
        speed: 85,
    };
    for (keyboard, choice) in [(Mapping::Studio, adaptive()), (Mapping::Virtual, fixed)] {
        root.editor().save(&root.path(), keyboard, choice).unwrap();
    }
    let retained = fs::read(root.path()).unwrap();
    let project = super::super::tests::short_native_project();
    let original = project.bytes().to_vec();
    let length = project
        .song()
        .tempo_map
        .tick_to_frame(project.song().duration_ticks, pianino_preview::RATE)
        .unwrap();
    for (keyboard, expected) in [(Mapping::Studio, adaptive()), (Mapping::Virtual, fixed)] {
        let (choice, notice) =
            learning_choice(Editor::new(Store::new(root.path())).map(Some), keyboard);
        assert_eq!(choice, expected);
        assert_eq!(notice, None);
        let mut training = Options {
            level: choice.name().into(),
            speed: choice.speed,
            hints: true,
            fixed: choice.fixed,
            keyboard,
            skill: None,
        }
        .prepare(
            project.song(),
            &Chart::new(project.song()),
            length,
            &project,
        )
        .unwrap();
        training.open_learning_fragment(false, None).unwrap();
        assert_eq!(Choice::current(&training), expected);
        assert_eq!(training.layout, keyboard);
        assert!(training.skill.is_none());
        assert!(!training.active);
        assert!(training.session.events().is_empty());
        assert_eq!(training.session.score(), Default::default());
        let desk = training.desk.as_ref().unwrap();
        assert_eq!(desk.speed, expected.speed);
        assert!(desk.backup.is_none());
        assert_eq!(desk.target, None);
        assert_eq!(fs::read(root.path()).unwrap(), retained);
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
        assert_eq!(project.bytes(), original);
    }
}

#[test]
fn learning_without_a_matching_choice_keeps_defaults_without_creating_a_profile() {
    let root = Root::new();
    let absent = root.0.join("not-created").join(NAME);
    assert_eq!(
        learning_choice(
            Editor::new(Store::new(absent.clone())).map(Some),
            Mapping::Studio
        ),
        (Choice::default(), None)
    );
    assert!(!absent.parent().unwrap().exists());
    assert_eq!(
        learning_choice(Ok(None), Mapping::Virtual),
        (Choice::default(), None)
    );

    root.editor()
        .save(&root.path(), Mapping::Studio, adaptive())
        .unwrap();
    let retained = fs::read(root.path()).unwrap();
    assert_eq!(
        learning_choice(
            Editor::new(Store::new(root.path())).map(Some),
            Mapping::Virtual
        ),
        (Choice::default(), None)
    );
    assert_eq!(fs::read(root.path()).unwrap(), retained);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn learning_damaged_or_unavailable_choice_is_nonfatal_and_never_recovers_on_read() {
    let root = Root::new();
    for damaged in [
        b"PNASST9\0unknown accepted settings".to_vec(),
        b"PNASST1\0\x01\0".to_vec(),
        vec![0; LIMIT + 1],
    ] {
        fs::write(root.path(), &damaged).unwrap();
        assert_eq!(
            learning_choice(
                Editor::new(Store::new(root.path())).map(Some),
                Mapping::Studio
            ),
            (Choice::default(), Some(LEARNING_BAD))
        );
        assert_eq!(fs::read(root.path()).unwrap(), damaged);
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }
    let blocked = root.0.join("blocked-parent");
    fs::write(&blocked, b"unrelated retained file").unwrap();
    assert_eq!(
        learning_choice(
            Editor::new(Store::new(blocked.join(NAME))).map(Some),
            Mapping::Virtual,
        ),
        (Choice::default(), Some(LEARNING_UNAVAILABLE))
    );
    assert_eq!(fs::read(blocked).unwrap(), b"unrelated retained file");
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
}

#[test]
fn corrupt_defaults_and_cancel_leave_the_exact_source_until_explicit_recovery() {
    let root = Root::new();
    let damaged = b"PNASST9\0unrecognized local settings";
    fs::write(root.path(), damaged).unwrap();
    let mut editor = root.editor();
    assert!(editor.damaged());
    assert_eq!(editor.selected(Mapping::Studio), None);
    assert_eq!(editor.selected(Mapping::Virtual), None);
    assert_eq!(
        editor.save(&root.path(), Mapping::Virtual, adaptive()),
        Err(BAD)
    );
    assert_eq!(fs::read(root.path()).unwrap(), damaged);
    editor.recover();
    assert!(editor.recovery());
    drop(editor);
    assert_eq!(fs::read(root.path()).unwrap(), damaged);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);

    let unrelated = root.0.join("virtual-skill.json");
    fs::write(&unrelated, b"a separately selected measured profile").unwrap();
    let mut accepted = root.editor();
    accepted.recover();
    accepted
        .save(&root.path(), Mapping::Virtual, adaptive())
        .unwrap();
    assert_eq!(root.editor().selected(Mapping::Virtual), Some(adaptive()));
    assert_eq!(root.editor().selected(Mapping::Studio), None);
    assert_eq!(
        fs::read(root.0.join(format!("{NAME}.recovery"))).unwrap(),
        damaged
    );
    assert_eq!(
        fs::read(unrelated).unwrap(),
        b"a separately selected measured profile"
    );
}

#[test]
fn stale_snapshot_changed_profile_and_unsupported_speed_cannot_overwrite_the_latest_choice() {
    let root = Root::new();
    let other = Root::new();
    let editor = root.editor();
    assert_eq!(
        editor.save(&other.path(), Mapping::Studio, adaptive()),
        Err(CHANGED)
    );
    assert!(!other.path().exists());
    let invalid = Choice {
        speed: 90,
        ..adaptive()
    };
    assert_eq!(
        editor.save(&root.path(), Mapping::Studio, invalid),
        Err(BAD)
    );
    assert!(!root.path().exists());
    root.editor()
        .save(&root.path(), Mapping::Studio, Choice::default())
        .unwrap();
    let latest = fs::read(root.path()).unwrap();
    assert_eq!(
        editor.save(&root.path(), Mapping::Studio, adaptive()),
        Err(CHANGED)
    );
    assert_eq!(fs::read(root.path()).unwrap(), latest);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn busy_writer_and_oversized_or_directory_settings_remain_untouched() {
    let root = Root::new();
    let editor = root.editor();
    let lock = root.0.join(format!("{NAME}.writing"));
    fs::write(&lock, b"another authorized writer").unwrap();
    assert_eq!(
        editor.save(&root.path(), Mapping::Virtual, adaptive()),
        Err(BUSY)
    );
    assert_eq!(fs::read(&lock).unwrap(), b"another authorized writer");
    assert!(!root.path().exists());
    fs::remove_file(lock).unwrap();
    fs::write(root.path(), vec![0; LIMIT + 1]).unwrap();
    assert!(Editor::new(Store::new(root.path())).is_err());
    assert_eq!(fs::metadata(root.path()).unwrap().len(), (LIMIT + 1) as u64);
    fs::remove_file(root.path()).unwrap();
    fs::create_dir(root.path()).unwrap();
    assert!(Editor::new(Store::new(root.path())).is_err());
    assert!(root.path().is_dir());
}

#[cfg(unix)]
#[test]
fn changed_profile_directory_cannot_receive_a_previous_dialogs_acceptance() {
    use std::os::unix::fs::symlink;
    let root = Root::new();
    let first = root.0.join("first");
    let second = root.0.join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    let link = root.0.join("profile");
    symlink(&first, &link).unwrap();
    let path = link.join(NAME);
    let editor = Editor::new(Store::new(path.clone())).unwrap();
    fs::remove_file(&link).unwrap();
    symlink(&second, &link).unwrap();
    assert_eq!(
        editor.save(&path, Mapping::Studio, adaptive()),
        Err(CHANGED)
    );
    assert!(!first.join(NAME).exists());
    assert!(!second.join(NAME).exists());
}
