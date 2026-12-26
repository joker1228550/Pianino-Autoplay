//! A profile selected by the user for the next Assist take. A preview owns
//! exact bounded bytes, and admission rechecks them before replacing a take.
use crate::{desktop_settings::disk, keys};
use pianino_assist::fixed::Skill;
use std::path::{Path, PathBuf};

const BAD: &str = "Профиль навыка повреждён или превышает допустимый размер.";
const IO: &str = "Профиль навыка недоступен. Выберите сохранённый JSON снова.";
const CHANGED: &str = "Файл профиля навыка изменился. Выберите его снова и проверьте партию.";
const LAYOUT: &str = "Этот профиль измерен для Virtual Piano. Выберите совместимую раскладку.";
const ERRORS: disk::Errors = disk::Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: IO,
};

#[derive(Clone)]
pub(crate) struct Selection {
    path: PathBuf,
    resolved: PathBuf,
    bytes: Vec<u8>,
    skill: Skill,
}

impl Selection {
    pub(crate) fn load(path: &Path, keyboard: keys::Mapping) -> Result<Self, &'static str> {
        if !path.is_absolute() {
            return Err(IO);
        }
        let resolved = std::fs::canonicalize(path).map_err(|_| IO)?;
        let bytes = disk::read(path, Skill::LIMIT, ERRORS)?.ok_or(IO)?;
        let skill = Skill::decode(&bytes)?;
        if !skill.compatible_layout(&keyboard.record_keys()) {
            return Err(LAYOUT);
        }
        if std::fs::canonicalize(path).map_err(|_| IO)? != resolved {
            return Err(CHANGED);
        }
        Ok(Self {
            path: path.to_owned(),
            resolved,
            bytes,
            skill,
        })
    }

    pub(crate) fn skill(&self) -> &Skill {
        &self.skill
    }

    /// Exact selected file bytes, including harmless metadata/formatting.
    /// A future preparation must not silently substitute a semantic match.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn label(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect()
    }

    pub(crate) fn verify(&self, keyboard: keys::Mapping) -> Result<(), &'static str> {
        let next = Self::load(&self.path, keyboard)?;
        if next.resolved != self.resolved || next.bytes != self.bytes {
            return Err(CHANGED);
        }
        Ok(())
    }
}

pub(crate) fn summary(skill: Option<&Skill>) -> String {
    let Some(skill) = skill else {
        return "Базовая помощь · измеренный профиль не выбран".into();
    };
    let (rate, keys, chords) = skill.limits();
    format!(
        "Virtual Piano · {rate:.1} нот/с · до {keys} клавиш · проверено сочетаний: {chords}\nПовтор от {:.0} мс · переход до {} позиций · поправка {:+.2} мс",
        skill.repeat_gap_ms(),
        skill.max_travel(),
        skill.offset_ms(),
    )
}

#[cfg(test)]
pub(crate) fn fixture(offset: f64) -> Vec<u8> {
    format!(
        "{{\"Schema\":1,\"Layout\":\"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm\",\"TestedUtc\":\"2026-12-26T09:00:00.0000000Z\",\"NotesPerSecond\":2,\"RepeatGapMs\":350,\"MaxTravel\":3,\"ChordKeys\":1,\"TimingOffsetMs\":{offset},\"TimingSpreadMs\":10,\"Correct\":48,\"Total\":72,\"Wrong\":1,\"VerifiedChords\":[]}}"
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Root(PathBuf);
    impl Root {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "pianino-assist-profile-{}-{}",
                std::process::id(),
                crate::session::attempts::clock(),
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self) -> PathBuf {
            self.0.join("measured-skill.json")
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn selected_bytes_survive_preview_and_are_rechecked_before_admission() {
        let root = Root::new();
        fs::write(root.path(), fixture(12.25)).unwrap();
        let selected = Selection::load(&root.path(), keys::Mapping::Virtual).unwrap();
        assert_eq!(selected.skill().offset_ms(), 12.25);
        assert_eq!(selected.label(), "measured-skill.json");
        assert!(summary(Some(selected.skill())).contains("+12.25"));
        selected.verify(keys::Mapping::Virtual).unwrap();
        fs::write(root.path(), fixture(13.25)).unwrap();
        assert_eq!(selected.verify(keys::Mapping::Virtual), Err(CHANGED));
        // No implicit refresh, update or rewrite of the selected profile.
        assert_eq!(selected.skill().offset_ms(), 12.25);
        assert_eq!(fs::read(root.path()).unwrap(), fixture(13.25));
    }

    #[test]
    fn incompatible_missing_truncated_and_oversized_profiles_are_not_fallbacks() {
        let root = Root::new();
        assert!(Selection::load(&root.path(), keys::Mapping::Virtual).is_err());
        fs::write(root.path(), fixture(-8.75)).unwrap();
        assert!(matches!(
            Selection::load(&root.path(), keys::Mapping::Studio),
            Err(LAYOUT)
        ));
        let selected = Selection::load(&root.path(), keys::Mapping::Virtual).unwrap();
        fs::remove_file(root.path()).unwrap();
        assert!(selected.verify(keys::Mapping::Virtual).is_err());
        for bytes in [b"{\"Schema\":1".to_vec(), vec![0; Skill::LIMIT + 1]] {
            fs::write(root.path(), &bytes).unwrap();
            assert!(Selection::load(&root.path(), keys::Mapping::Virtual).is_err());
            assert_eq!(fs::read(root.path()).unwrap(), bytes);
        }
        assert!(Selection::load(Path::new("relative.json"), keys::Mapping::Virtual).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn replaced_symlink_cannot_reuse_an_approved_preview() {
        let root = Root::new();
        fs::write(root.path(), fixture(4.0)).unwrap();
        let selected = Selection::load(&root.path(), keys::Mapping::Virtual).unwrap();
        let alternate = root.0.join("same-bytes.json");
        fs::write(&alternate, fixture(4.0)).unwrap();
        fs::remove_file(root.path()).unwrap();
        std::os::unix::fs::symlink(&alternate, root.path()).unwrap();
        assert!(selected.verify(keys::Mapping::Virtual).is_err());
        assert_eq!(fs::read(alternate).unwrap(), fixture(4.0));
    }
}
