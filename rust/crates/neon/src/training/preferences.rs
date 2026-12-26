//! Compatibility regression adapter for the historical choice-only API.
//! Production loading and publication use the unified assist_preferences State.
//! These tests preserve C8 path/choice guarantees against its shared codec.
use super::setup::Choice;
use crate::desktop_settings::disk::{self, Errors};
use pianino_preview::practice::Level;
use std::{
    fs,
    path::{Component, Path},
};

pub(crate) const NAME: &str = "assist-settings.v1";
const MAGIC: &[u8; 8] = b"PNASST1\0";
const LIMIT: usize = 11;
const BAD: &str =
    "Файл assist-settings.v1 повреждён или неизвестной версии. Исходный файл сохранён.";
const IO: &str = "Не удалось прочитать или сохранить выбор Assist. Проверьте папку профиля.";
const CHANGED: &str = "Выбор Assist уже изменился. Сохранённый файл оставлен без изменений.";
const BUSY: &str = "Выбор Assist занят: assist-settings.v1.writing. Прежние настройки сохранены.";
const ERRORS: Errors = Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};

fn valid_speed(speed: u8) -> bool {
    matches!(speed, 50 | 70 | 85 | 100)
}

fn encode(choice: Choice) -> Result<[u8; LIMIT], &'static str> {
    if !valid_speed(choice.speed) {
        return Err(BAD);
    }
    let mut bytes = [0; LIMIT];
    bytes[..MAGIC.len()].copy_from_slice(MAGIC);
    bytes[8] = choice.level as u8;
    bytes[9] = u8::from(choice.fixed);
    bytes[10] = choice.speed;
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Result<Choice, &'static str> {
    if bytes.len() != LIMIT
        || &bytes[..MAGIC.len()] != MAGIC
        || bytes[9] > 1
        || !valid_speed(bytes[10])
    {
        return Err(BAD);
    }
    Ok(Choice {
        level: *Level::ALL.get(usize::from(bytes[8])).ok_or(BAD)?,
        fixed: bytes[9] == 1,
        speed: bytes[10],
    })
}

/// Only this preference leaf is accepted. Check existing ancestors on each
/// publication guard so a linked or non-directory parent cannot redirect it.
/// Missing parents are valid for a read-only first launch and explicit save.
fn checked_path(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute()
        || path.file_name().is_none_or(|name| name != NAME)
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err(IO);
    }
    for parent in path.ancestors().skip(1) {
        match fs::symlink_metadata(parent) {
            Ok(metadata) => {
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err(IO);
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if metadata.file_attributes() & 0x400 != 0 {
                        return Err(IO);
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(IO),
        }
    }
    Ok(())
}

pub(crate) fn load(path: &Path) -> Result<Option<Choice>, &'static str> {
    checked_path(path)?;
    disk::read(path, pianino_assist::fixed::Skill::LIMIT + 16, ERRORS)?
        .as_deref()
        .map(|bytes| {
            crate::assist_preferences::Settings::decode(bytes)
                .map(|settings| settings.choice)
                .map_err(|_| BAD)
        })
        .transpose()
}

/// Called only after an explicit ordinary Start succeeds. Reject unknown old
/// bytes instead of replacing a newer or damaged preference with defaults.
pub(crate) fn save(path: &Path, choice: Choice) -> Result<(), &'static str> {
    encode(choice)?;
    disk::publish(
        path,
        pianino_assist::fixed::Skill::LIMIT + 16,
        ERRORS,
        |before| {
            let mut settings = before
                .map(crate::assist_preferences::Settings::decode)
                .transpose()
                .map_err(|_| BAD)?
                .unwrap_or_default();
            settings.choice = choice;
            Ok((settings.encode().map_err(|_| BAD)?, ()))
        },
        || checked_path(path),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Root(PathBuf);
    impl Root {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "pianino-assist-choice-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> PathBuf {
            self.0.join(NAME)
        }

        fn stage(&self) -> PathBuf {
            self.0.join(format!("{NAME}.writing"))
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn every_fixed_level_and_adaptive_ceiling_reopens_with_the_exact_speed() {
        let root = Root::new();
        let path = root.path();
        assert_eq!(
            encode(Choice::default()).unwrap(),
            *b"PNASST1\0\x02\x01\x64"
        );
        assert_eq!(crate::desk::SPEEDS, [50, 70, 85, 100]);
        assert_eq!(load(&path).unwrap(), None);
        for level in Level::ALL {
            for fixed in [false, true] {
                for speed in crate::desk::SPEEDS {
                    let choice = Choice {
                        level,
                        fixed,
                        speed,
                    };
                    save(&path, choice).unwrap();
                    // Each load opens the saved file anew; no cached Training,
                    // scoring history, selected Skill or output is consulted.
                    assert_eq!(load(&path).unwrap(), Some(choice));
                    assert_eq!(
                        crate::assist_preferences::Settings::decode(&fs::read(&path).unwrap())
                            .unwrap()
                            .choice,
                        choice
                    );
                    assert_eq!(fs::read(&path).unwrap().len(), 16);
                    assert!(!root.stage().exists());
                }
            }
        }
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn codec_rejects_old_future_truncated_extended_and_invalid_choice_bytes() {
        let good = encode(Choice::default()).unwrap();
        for len in 0..LIMIT {
            assert_eq!(decode(&good[..len]), Err(BAD));
        }
        for (at, values) in [
            (6, &[b'0', b'2', 0, 255][..]),
            (8, &[5, 6, 255][..]),
            (9, &[2, 255][..]),
            (10, &[0, 49, 51, 69, 71, 84, 86, 99, 101, 255][..]),
        ] {
            for &value in values {
                let mut bad = good;
                bad[at] = value;
                assert_eq!(decode(&bad), Err(BAD), "byte {at}/{value}");
            }
        }
        for suffix in [&b"\0"[..], b"Skill=expert", b"device=default"] {
            let mut bad = good.to_vec();
            bad.extend_from_slice(suffix);
            assert_eq!(decode(&bad), Err(BAD));
        }
    }

    #[test]
    fn absent_preferences_do_not_create_a_profile_or_choose_defaults() {
        let root = Root::new();
        let path = root.0.join("new-profile").join("Assist").join(NAME);
        assert_eq!(load(&path).unwrap(), None);
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
        save(&path, Choice::default()).unwrap();
        assert_eq!(load(&path).unwrap(), Some(Choice::default()));
    }

    #[test]
    fn unknown_corrupt_and_oversized_files_are_preserved_after_an_explicit_save() {
        let root = Root::new();
        let mut future = encode(Choice::default()).unwrap();
        future[6] = b'2';
        for before in [
            vec![],
            b"PNASST0\0\x02\x01\x64".to_vec(),
            future.to_vec(),
            vec![0; LIMIT + 1],
            vec![0; 8192],
        ] {
            fs::write(root.path(), &before).unwrap();
            assert_eq!(load(&root.path()), Err(BAD));
            assert_eq!(save(&root.path(), Choice::default()), Err(BAD));
            assert_eq!(fs::read(root.path()).unwrap(), before);
            assert!(!root.stage().exists());
        }
    }

    #[test]
    fn invalid_speed_never_changes_old_preferences_or_creates_a_profile() {
        let root = Root::new();
        let invalid = Choice {
            speed: 99,
            ..Choice::default()
        };
        let absent = root.0.join("absent").join(NAME);
        assert_eq!(save(&absent, invalid), Err(BAD));
        assert!(!absent.parent().unwrap().exists());
        save(&root.path(), Choice::default()).unwrap();
        let before = fs::read(root.path()).unwrap();
        assert_eq!(save(&root.path(), invalid), Err(BAD));
        assert_eq!(fs::read(root.path()).unwrap(), before);
        assert!(!root.stage().exists());
    }

    #[test]
    fn an_existing_writer_keeps_its_sentinel_and_the_last_good_choice() {
        let root = Root::new();
        save(&root.path(), Choice::default()).unwrap();
        let before = fs::read(root.path()).unwrap();
        fs::write(root.stage(), b"owned by another writer").unwrap();
        let next = Choice {
            fixed: false,
            speed: 50,
            ..Choice::default()
        };
        assert_eq!(save(&root.path(), next), Err(BUSY));
        assert_eq!(fs::read(root.path()).unwrap(), before);
        assert_eq!(fs::read(root.stage()).unwrap(), b"owned by another writer");
    }

    #[test]
    fn relative_traversal_wrong_leaf_and_non_directory_parents_are_refused() {
        let root = Root::new();
        save(&root.path(), Choice::default()).unwrap();
        let before = fs::read(root.path()).unwrap();
        fs::create_dir(root.0.join("child")).unwrap();
        fs::write(root.0.join("plain-file"), b"keep").unwrap();
        for path in [
            PathBuf::from(NAME),
            root.0.join("child").join("..").join(NAME),
            root.0.join("different-settings.v1"),
            root.0.join("plain-file").join(NAME),
        ] {
            assert!(load(&path).is_err(), "{}", path.display());
            assert!(save(&path, Choice::default()).is_err());
        }
        assert_eq!(fs::read(root.path()).unwrap(), before);
        assert_eq!(fs::read(root.0.join("plain-file")).unwrap(), b"keep");
        assert!(!root.0.join("different-settings.v1").exists());
        assert!(!root.stage().exists());
    }

    #[test]
    fn a_directory_instead_of_preferences_is_never_replaced() {
        let root = Root::new();
        fs::create_dir(root.path()).unwrap();
        fs::write(root.path().join("unrelated"), b"keep").unwrap();
        assert_eq!(load(&root.path()), Err(BAD));
        assert_eq!(save(&root.path(), Choice::default()), Err(BAD));
        assert_eq!(fs::read(root.path().join("unrelated")).unwrap(), b"keep");
        assert!(!root.stage().exists());
    }

    #[cfg(unix)]
    #[test]
    fn linked_file_parent_and_writer_are_refused_without_changing_their_targets() {
        use std::os::unix::fs::symlink;

        let root = Root::new();
        let target = root.0.join("original");
        let bytes = encode(Choice::default()).unwrap();
        fs::write(&target, bytes).unwrap();
        symlink(&target, root.path()).unwrap();
        assert_eq!(load(&root.path()), Err(BAD));
        assert_eq!(save(&root.path(), Choice::default()), Err(BAD));
        assert_eq!(fs::read(&target).unwrap(), bytes);
        assert!(fs::symlink_metadata(root.path()).unwrap().is_symlink());
        fs::remove_file(root.path()).unwrap();

        let original_parent = root.0.join("original-parent");
        fs::create_dir(&original_parent).unwrap();
        let linked_parent = root.0.join("linked-parent");
        symlink(&original_parent, &linked_parent).unwrap();
        let linked_path = linked_parent.join(NAME);
        assert_eq!(load(&linked_path), Err(IO));
        assert_eq!(save(&linked_path, Choice::default()), Err(IO));
        assert_eq!(fs::read_dir(original_parent).unwrap().count(), 0);

        symlink(&target, root.stage()).unwrap();
        assert_eq!(save(&root.path(), Choice::default()), Err(BUSY));
        assert_eq!(fs::read(target).unwrap(), bytes);
        assert!(fs::symlink_metadata(root.stage()).unwrap().is_symlink());
        assert_eq!(load(&root.path()).unwrap(), None);
    }
}
