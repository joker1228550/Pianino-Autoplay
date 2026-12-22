//! Durable, profile-local choices of already admitted signed models.
//! This file is not a trust anchor. A saved observation never authorizes
//! inference; the model manager repeats the signed disk verification first.
use crate::desktop_settings::disk;
use pianino_neon::model_package::{Engine, ModelChoice, ModelHistory, Receipt};
use std::path::{Path, PathBuf};

const MAGIC: &[u8] = b"PNMODEL-CHOICES-1\n";
const LIMIT: usize = 320 * 1024;
const BAD: &str = "Файл выбранных моделей повреждён. Он сохранён без изменений.";
const CHANGED: &str = "Выбор моделей изменён в другом окне. Откройте менеджер заново.";
const IO: &str = "Не удалось сохранить выбор моделей в профиле.";
const BUSY: &str = "Файл выбора моделей занят. Прежний выбор сохранён.";
const ERRORS: disk::Errors = disk::Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};
const ENGINES: [Engine; 2] = [Engine::BasicPitch, Engine::Dettato];

fn index(engine: Engine) -> usize {
    usize::from(engine == Engine::Dettato)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Catalog {
    revision: u64,
    last: Option<Engine>,
    histories: [ModelHistory; 2],
}

fn encode_choice(choice: &ModelChoice) -> Result<Vec<u8>, &'static str> {
    let root = choice.root().to_str().ok_or(BAD)?;
    let r = choice.receipt();
    if root.is_empty() || root.len() > 32768 || root.chars().any(char::is_control) {
        return Err(BAD);
    }
    let receipt = format!(
        "status=model-installed-verified\nengine={}\nsequence={}\nmanifest={}\nfiles={}\nbytes={}\nmodel.path={}\nactivation=none\n",
        r.engine.name(),
        r.sequence,
        r.manifest,
        r.files,
        r.bytes,
        r.path
    );
    if Receipt::parse(&receipt)? != *r {
        return Err(BAD);
    }
    Ok(format!("{root}\n{receipt}").into_bytes())
}

fn decode_choice(raw: &[u8], engine: Engine) -> Result<ModelChoice, &'static str> {
    let text = std::str::from_utf8(raw).map_err(|_| BAD)?;
    let (root, body) = text.split_once('\n').ok_or(BAD)?;
    let receipt = Receipt::parse(body).map_err(|_| BAD)?;
    if receipt.engine != engine {
        return Err(BAD);
    }
    let choice = ModelChoice::new(PathBuf::from(root), receipt).map_err(|_| BAD)?;
    if encode_choice(&choice)? != raw {
        return Err(BAD);
    }
    Ok(choice)
}

impl Catalog {
    fn encode(&self) -> Result<Vec<u8>, &'static str> {
        if self.revision == 0
            || self
                .last
                .is_none_or(|e| self.histories[index(e)].active().is_none())
        {
            return Err(BAD);
        }
        let mut raw = MAGIC.to_vec();
        raw.extend(self.revision.to_le_bytes());
        raw.push(self.last.map_or(0, |e| (index(e) + 1) as u8));
        for (engine, history) in ENGINES.into_iter().zip(&self.histories) {
            if history.previous().is_some()
                && history.active().is_none_or(|active| {
                    history
                        .previous()
                        .is_some_and(|prev| prev.root() == active.root())
                })
            {
                return Err(BAD);
            }
            for choice in [history.active(), history.previous()] {
                let value = match choice {
                    Some(c) if c.receipt().engine == engine => encode_choice(c)?,
                    Some(_) => return Err(BAD),
                    None => Vec::new(),
                };
                raw.extend((value.len() as u32).to_le_bytes());
                raw.extend(value);
            }
        }
        if raw.len() > LIMIT {
            return Err(BAD);
        }
        Ok(raw)
    }

    fn decode(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() > LIMIT || !raw.starts_with(MAGIC) {
            return Err(BAD);
        }
        let mut rest = &raw[MAGIC.len()..];
        fn take<'a>(rest: &mut &'a [u8], size: usize) -> Result<&'a [u8], &'static str> {
            if rest.len() < size {
                return Err(BAD);
            }
            let (value, tail) = rest.split_at(size);
            *rest = tail;
            Ok(value)
        }
        let revision = u64::from_le_bytes(take(&mut rest, 8)?.try_into().map_err(|_| BAD)?);
        let last = match take(&mut rest, 1)?[0] {
            1 => Some(Engine::BasicPitch),
            2 => Some(Engine::Dettato),
            _ => return Err(BAD),
        };
        let mut histories = [ModelHistory::default(), ModelHistory::default()];
        for engine in ENGINES {
            let mut read = || -> Result<Option<ModelChoice>, &'static str> {
                let size =
                    u32::from_le_bytes(take(&mut rest, 4)?.try_into().map_err(|_| BAD)?) as usize;
                let value = take(&mut rest, size)?;
                if value.is_empty() {
                    Ok(None)
                } else {
                    decode_choice(value, engine).map(Some)
                }
            };
            let active = read()?;
            let previous = read()?;
            let history = match (active, previous) {
                (None, None) => ModelHistory::default(),
                (Some(active), None) => ModelHistory::default().choose(None, active, false)?,
                (Some(active), Some(previous)) if active.root() != previous.root() => {
                    let path = PathBuf::from(&previous.receipt().path);
                    ModelHistory::default()
                        .choose(None, previous, false)?
                        .choose(Some(&path), active, false)?
                }
                _ => return Err(BAD),
            };
            histories[index(engine)] = history;
        }
        let result = Self {
            revision,
            last,
            histories,
        };
        if !rest.is_empty() || result.encode()? != raw {
            return Err(BAD);
        }
        Ok(result)
    }

    fn choose(&self, choice: ModelChoice, rollback: bool) -> Result<Self, &'static str> {
        let engine = choice.receipt().engine;
        let mut next = self.clone();
        let history = &self.histories[index(engine)];
        let current = history.active().map(|c| Path::new(&c.receipt().path));
        next.histories[index(engine)] = history.choose(current, choice, rollback)?;
        next.last = Some(engine);
        next.revision = self.revision.checked_add(1).ok_or(BAD)?;
        Ok(next)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    path: PathBuf,
    raw: Option<Vec<u8>>,
    catalog: Catalog,
}

impl Snapshot {
    pub fn history(&self, engine: Engine) -> &ModelHistory {
        &self.catalog.histories[index(engine)]
    }

    pub fn last(&self) -> Option<Engine> {
        self.catalog.last
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Result<Snapshot, &'static str> {
        let raw = disk::read(&self.path, LIMIT, ERRORS)?;
        let catalog = raw
            .as_deref()
            .map(Catalog::decode)
            .transpose()?
            .unwrap_or_default();
        Ok(Snapshot {
            path: self.path.clone(),
            raw,
            catalog,
        })
    }

    /// Compare complete previously read bytes under the exclusive writer.
    /// Only the explicitly selected engine changes; other slots are retained.
    pub fn choose(
        &self,
        expected: &Snapshot,
        choice: ModelChoice,
        rollback: bool,
    ) -> Result<Snapshot, &'static str> {
        if expected.path != self.path {
            return Err(CHANGED);
        }
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if before != expected.raw.as_deref() {
                    return Err(CHANGED);
                }
                let catalog = expected.catalog.choose(choice, rollback)?;
                let raw = catalog.encode()?;
                Ok((
                    raw.clone(),
                    Snapshot {
                        path: self.path.clone(),
                        raw: Some(raw),
                        catalog,
                    },
                ))
            },
            || Ok(()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "pn-model-choice-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn choice(root: &Path, name: &str, engine: Engine, sequence: u64) -> ModelChoice {
        let root = root.join(name);
        let (files, bytes) = if engine == Engine::BasicPitch {
            (3, 244048)
        } else {
            (11, 112800000)
        };
        let receipt = Receipt {
            installed: true,
            engine,
            sequence,
            manifest: "1".repeat(64),
            files,
            bytes,
            path: root.join(engine.model_path()).to_str().unwrap().into(),
            archive_sha256: None,
        };
        ModelChoice::new(root, receipt).unwrap()
    }

    #[test]
    fn independent_engine_histories_survive_restart_and_explicit_rollback() {
        let t = Temp::new();
        let path = t.0.join("models.v1");
        let store = Store::new(path.clone());
        let initial = store.load().unwrap();
        assert!(initial.last().is_none() && !path.exists());
        let a = choice(&t.0, "first", Engine::BasicPitch, 1);
        let b = choice(&t.0, "second", Engine::BasicPitch, 2);
        let d = choice(&t.0, "mix", Engine::Dettato, 1);
        let s = store.choose(&initial, a.clone(), false).unwrap();
        let s = store.choose(&s, b.clone(), false).unwrap();
        store.choose(&s, d.clone(), false).unwrap();
        let reopened = Store::new(path);
        let s = reopened.load().unwrap();
        assert_eq!(s.last(), Some(Engine::Dettato));
        assert_eq!(s.history(Engine::BasicPitch).active(), Some(&b));
        assert_eq!(s.history(Engine::BasicPitch).previous(), Some(&a));
        let s = reopened.choose(&s, a.clone(), true).unwrap();
        assert_eq!(s.history(Engine::BasicPitch).active(), Some(&a));
        assert_eq!(s.history(Engine::BasicPitch).previous(), Some(&b));
        assert_eq!(s.history(Engine::Dettato).active(), Some(&d));
        assert_eq!(reopened.load().unwrap().catalog, s.catalog);
    }

    #[test]
    fn stale_writer_and_invalid_rollback_do_not_overwrite_verified_choice() {
        let t = Temp::new();
        let path = t.0.join("models.v1");
        let store = Store::new(path.clone());
        let old = store.load().unwrap();
        let a = choice(&t.0, "first", Engine::BasicPitch, 1);
        let b = choice(&t.0, "second", Engine::BasicPitch, 2);
        let s = store.choose(&old, a, false).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(store.choose(&old, b.clone(), false).unwrap_err(), CHANGED);
        assert!(store.choose(&s, b, true).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let other = Store::new(t.0.join("other"));
        let b = choice(&t.0, "second", Engine::BasicPitch, 2);
        assert_eq!(other.choose(&s, b, false).unwrap_err(), CHANGED);
    }

    #[test]
    fn corrupt_unknown_truncated_and_busy_files_are_preserved() {
        let t = Temp::new();
        let path = t.0.join("models.v1");
        let store = Store::new(path.clone());
        let initial = store.load().unwrap();
        let a = choice(&t.0, "first", Engine::BasicPitch, 1);
        let s = store.choose(&initial, a.clone(), false).unwrap();
        let valid = fs::read(&path).unwrap();
        for mut raw in [
            valid[..valid.len() - 1].to_vec(),
            b"wrong-version".to_vec(),
            {
                let mut b = valid.clone();
                b.push(0);
                b
            },
        ] {
            fs::write(&path, &raw).unwrap();
            assert!(store.load().is_err());
            assert!(store.choose(&s, a.clone(), false).is_err());
            assert_eq!(fs::read(&path).unwrap(), raw);
            raw.clear();
        }
        fs::write(&path, &valid).unwrap();
        let stage = path.with_file_name("models.v1.writing");
        fs::write(&stage, b"interrupted writer").unwrap();
        assert_eq!(store.choose(&s, a, false).unwrap_err(), BUSY);
        assert_eq!(fs::read(stage).unwrap(), b"interrupted writer");
        assert_eq!(fs::read(path).unwrap(), valid);
    }
}
