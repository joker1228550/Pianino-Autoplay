//! Independent profile preference. The legacy PNAPPR1 text-scale file
//! remains byte-for-byte compatible with older versions and rollback.
use super::*;

pub(super) const NAME: &str = "motion-settings.v1";
const MAGIC: &[u8; 8] = b"PNMOTN1\0";
const BAD: &str = "Настройка движения повреждена или неизвестной версии; исходный файл сохранён.";
const ERRORS: Errors = Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: "Настройка движения занята. Повторите после завершения другой записи.",
};

#[derive(Clone, Debug)]
pub(super) struct Snapshot {
    path: PathBuf,
    parent: PathBuf,
    before: Option<Vec<u8>>,
    pub(super) reduced: bool,
}

pub(super) fn location() -> Option<PathBuf> {
    super::location().map(|p| p.with_file_name(NAME))
}

impl Snapshot {
    pub(super) fn load(path: PathBuf) -> Result<Self, &'static str> {
        if !path.is_absolute() {
            return Err(IO);
        }
        let parent = identity(path.parent().ok_or(IO)?)?;
        let before = disk::read(&path, LIMIT, ERRORS)?;
        let reduced = before.as_deref().map(decode).transpose()?.unwrap_or(false);
        Ok(Self {
            path,
            parent,
            before,
            reduced,
        })
    }

    pub(super) fn toggle(&self, selected: &Path) -> Result<Self, &'static str> {
        if selected != self.path {
            return Err(CHANGED);
        }
        let reduced = !self.reduced;
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if before != self.before.as_deref() {
                    return Err(CHANGED);
                }
                if let Some(bytes) = before {
                    decode(bytes)?;
                }
                let bytes = encode(reduced).to_vec();
                Ok((
                    bytes.clone(),
                    Self {
                        path: self.path.clone(),
                        parent: self.parent.clone(),
                        before: Some(bytes),
                        reduced,
                    },
                ))
            },
            || {
                if identity(self.path.parent().ok_or(IO)?)? != self.parent {
                    return Err(CHANGED);
                }
                Ok(())
            },
        )
    }
}

fn encode(reduced: bool) -> [u8; 9] {
    let mut bytes = [0; 9];
    bytes[..8].copy_from_slice(MAGIC);
    bytes[8] = u8::from(reduced);
    bytes
}

fn decode(bytes: &[u8]) -> Result<bool, &'static str> {
    if bytes.len() != 9 || &bytes[..8] != MAGIC {
        return Err(BAD);
    }
    match bytes[8] {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(BAD),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!(
                "pianino-motion-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn global_motion_store_old_profile_restart_conflict_and_corruption() {
        let t = Temp::new();
        let p = t.0.join(NAME);
        let appearance = t.0.join(super::super::NAME);
        let legacy = super::super::Settings {
            text_scale: TextScale::Large,
        }
        .encode();
        fs::write(&appearance, legacy).unwrap();

        let start = Snapshot::load(p.clone()).unwrap();
        assert!(!start.reduced);
        assert!(!p.exists());
        let current = start.toggle(&p).unwrap();
        assert!(current.reduced);
        assert!(Snapshot::load(p.clone()).unwrap().reduced);
        assert_eq!(fs::read(&appearance).unwrap(), legacy);
        assert_eq!(start.toggle(&p).unwrap_err(), CHANGED);
        assert!(current.toggle(&t.0.join("other")).is_err());
        let current = current.toggle(&p).unwrap();
        assert!(!current.reduced);
        assert_eq!(fs::read(&p).unwrap(), encode(false));
        fs::write(&p, b"future").unwrap();
        assert!(Snapshot::load(p.clone()).is_err());
        assert!(current.toggle(&p).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"future");
        assert_eq!(fs::read(&appearance).unwrap(), legacy);
        for bytes in [
            vec![],
            encode(true)[..8].to_vec(),
            [encode(true).as_slice(), &[0]].concat(),
        ] {
            assert!(decode(&bytes).is_err());
        }
        let mut invalid = encode(true);
        invalid[8] = 2;
        assert!(decode(&invalid).is_err());
    }
}
