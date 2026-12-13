//! Only the files that failed during the first import may be retried.
//! Songs and the index still form one mandatory transaction. If a sidecar
//! fails, hold all collections back until their prerequisites are complete.
use super::*;
use std::sync::Arc;

type Digest = [u8; 32];
pub(super) struct Install {
    pub dir: PathBuf,
    pub files: Files,
    // Generated local name -> manifest row and (for binary assets) ZIP key.
    pub parts: BTreeMap<String, (usize, Option<String>)>,
    pub merge: Merge,
    pub hash: Digest,
    pub groups: Vec<Membership>,
    pub digests: Vec<Digest>,
}

#[derive(Debug, Clone)]
struct Failure {
    row: usize,
    name: String,
    data: Payload,
    error: String,
}
#[derive(Debug, Clone)]
enum Payload {
    // Canonical, validated metadata. Never retain music or artwork in RAM.
    Info(Arc<[u8]>),
    Member(String),
}
#[derive(Debug, Clone)]
pub(super) struct Pending {
    dir: PathBuf,
    hash: Digest,
    expected: Vec<(Id, Digest)>,
    groups: Vec<Membership>,
    failed: Vec<Failure>,
    original_rows: Vec<String>,
}

impl Plan {
    pub fn apply(self, lib: &mut Library) -> Result<Summary, String> {
        self.apply_with(lib, create)
    }
    #[cfg(windows)]
    pub fn apply_without_first_info(self, lib: &mut Library) -> Result<Summary, String> {
        let mut first = true;
        self.apply_with(lib, |path, bytes| {
            if ext(path, "info") && first {
                first = false;
                return Err(IO.into());
            }
            create(path, bytes)
        })
    }
    pub(crate) fn apply_with(
        self,
        lib: &mut Library,
        mut writer: impl FnMut(&Path, &[u8]) -> Result<(), String>,
    ) -> Result<Summary, String> {
        let s = self.summary;
        match self.work {
            Work::Export(data) => {
                publish(&s.path, &data)?;
                Ok(s)
            }
            Work::Import(plan) => plan.install(s, lib, &mut writer),
        }
    }
}

impl Install {
    fn install(
        self,
        mut s: Summary,
        lib: &mut Library,
        writer: &mut impl FnMut(&Path, &[u8]) -> Result<(), String>,
    ) -> Result<Summary, String> {
        let Self {
            dir,
            files,
            mut parts,
            mut merge,
            hash,
            groups,
            digests,
        } = self;
        if sha256(&read(&s.path, zip::MAX_ARCHIVE)?) != hash
            || dir.parent() != Some(lib.directory())
        {
            return Err(CHANGED.into());
        }
        if files.is_empty() {
            lib.apply_merge(merge)?;
            return Ok(s);
        }
        fs::create_dir_all(lib.directory()).map_err(|_| IO)?;
        fs::create_dir(&dir).map_err(|_| IO)?;
        let mut created = Vec::new();
        let mut failed = Vec::new();
        let result = (|| {
            for (name, data) in files {
                let file = dir.join(&name);
                match writer(&file, &data) {
                    Ok(()) => created.push(file),
                    Err(error) => {
                        // Only explicit sidecars can be deferred. In particular
                        // an original MIDI document is mandatory song data.
                        let Some((row, key)) = parts.remove(&name) else {
                            return Err(error);
                        };
                        let data = match key {
                            Some(k) => Payload::Member(k),
                            None => Payload::Info(data.into()),
                        };
                        failed.push(Failure {
                            row,
                            name,
                            data,
                            error,
                        });
                    }
                }
            }
            if !failed.is_empty() && !groups.is_empty() {
                merge = lib.without_pending_sets(merge)?;
            }
            lib.apply_merge(merge)
        })();
        if let Err(e) = result {
            for f in created {
                let _ = fs::remove_file(f);
            }
            let _ = fs::remove_dir(dir);
            return Err(e);
        }
        if !failed.is_empty() {
            let ids: HashMap<_, _> = lib.songs().iter().map(|t| (t.digest, t.id)).collect();
            let expected = digests.into_iter().map(|d| (ids[&d], d)).collect();
            let original_rows = std::mem::take(&mut s.rows);
            s.new_sets = 0;
            Pending {
                dir,
                hash,
                expected,
                groups,
                failed,
                original_rows,
            }
            .update(&mut s, None);
        }
        Ok(s)
    }
}

impl Pending {
    pub(super) fn details(&self) -> String {
        format!(
            "Музыка сохранена. Повторить   ·   Файлы сведений и оформления  {}     Подборки  {}",
            self.failed.len(),
            self.groups.len()
        )
    }
    fn update(self, s: &mut Summary, group_error: Option<String>) {
        s.rows.clone_from(&self.original_rows);
        for item in &self.failed {
            let kind = if item.name.ends_with(".info") {
                "сведения"
            } else if item.name.ends_with(".image") {
                "обложка"
            } else {
                "оригинал MIDI"
            };
            s.rows[item.row].push_str(&format!("   ·   Сбой ({kind}) — {}", item.error));
        }
        if self.failed.is_empty() && group_error.is_none() {
            s.pending = None;
            return;
        }
        let why = group_error
            .as_deref()
            .unwrap_or("ожидает завершения переноса файлов");
        for row in &mut s.rows[s.count..] {
            row.push_str(&format!("   ·   Отложена — {why}"));
        }
        s.pending = Some(Arc::new(self));
    }
    fn restore(&self, lib: &Library, item: &Failure, archive: &Files) -> Result<(), String> {
        let (id, digest) = self.expected[item.row];
        let song = lib
            .songs()
            .binary_search_by_key(&id, |s| s.id)
            .ok()
            .map(|i| &lib.songs()[i])
            .ok_or("Запись удалена.")?;
        if song.digest != digest
            || song.path.parent() != Some(&self.dir)
            || song.path.file_stem() != Some(hex(&digest).as_ref())
            || !crate::library::source_matches(song)
        {
            return Err("Исходник изменён, перемещён или недоступен.".into());
        }
        let bytes: &[u8] = match &item.data {
            Payload::Info(bytes) => bytes,
            Payload::Member(key) => archive.get(key).ok_or(BAD)?,
        };
        let path = self.dir.join(&item.name);
        // A previous invocation may already have supplied the exact file.
        // Do not truncate, rename or replace a local edit.
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.is_file()
                && meta.len() == bytes.len() as u64
                && read(&path, bytes.len())? == bytes
            {
                return Ok(());
            }
            return Err("Имя занято другим файлом.".into());
        }
        publish(&path, bytes)
    }
}

impl Summary {
    pub fn incomplete(&self) -> bool {
        self.pending.is_some()
    }
    pub fn retry(&self, lib: &mut Library, stop: &AtomicBool) -> Result<Self, String> {
        let Some(pending) = self.pending.as_ref() else {
            return Ok(self.clone());
        };
        check(stop)?;
        if pending.dir.parent() != Some(lib.directory())
            || !fs::symlink_metadata(&pending.dir).is_ok_and(|m| m.is_dir())
        {
            return Err(CHANGED.into());
        }
        let raw = read(&self.path, zip::MAX_ARCHIVE)?;
        if sha256(&raw) != pending.hash {
            return Err(CHANGED.into());
        }
        let archive = if pending
            .failed
            .iter()
            .any(|f| matches!(f.data, Payload::Member(_)))
        {
            zip::read(&raw)?
        } else {
            Files::new()
        };
        drop(raw);
        let mut next = (**pending).clone();
        lib.verify_current()?;
        check(stop)?;
        // Cancellation ends at first publication. Always return the exact
        // remaining work even if a later file or index write fails.
        next.failed
            .retain_mut(|f| match pending.restore(lib, f, &archive) {
                Ok(()) => false,
                Err(e) => {
                    f.error = e;
                    true
                }
            });
        let mut s = self.clone();
        let mut group_error = None;
        if next.failed.is_empty() && !next.groups.is_empty() {
            match lib.merge_pending_sets(&next.expected, &next.groups) {
                Ok(n) => s.new_sets = n,
                Err(e) => group_error = Some(e),
            }
        }
        next.update(&mut s, group_error);
        Ok(s)
    }
}
