//! Only the files that failed during the first import may be retried.
//! Songs and the index still form one mandatory transaction. If a sidecar
//! fails, hold all collections back until their prerequisites are complete.
use super::*;
use std::sync::Arc;

type Digest = [u8; 32];
pub(super) struct Install {
    pub dir: PathBuf,
    pub files: Files,
    // Generated local name -> owning manifest rows and (for binary assets) ZIP key.
    pub parts: BTreeMap<String, (Vec<usize>, Option<String>)>,
    pub merge: Merge,
    pub hash: Digest,
    pub groups: Vec<Membership>,
    pub digests: Vec<Digest>,
    /// Manifest row and path-free audio metadata. Local IDs are resolved only
    /// after the song/index transaction, never copied from another machine.
    pub vocals: Vec<(usize, Portable)>,
}

#[derive(Debug, Clone)]
struct Repair {
    owners: Vec<usize>,
    name: String,
    data: Payload,
    error: Option<String>,
}
#[derive(Debug, Clone)]
enum Payload {
    // Canonical, validated metadata. Never retain music or artwork in RAM.
    Info(Arc<[u8]>),
    Member(String),
    Vocal(Portable),
}
#[derive(Debug, Clone)]
pub(super) struct Pending {
    dir: PathBuf,
    hash: Digest,
    expected: Vec<(Id, Digest)>,
    groups: Vec<Membership>,
    repairs: Vec<Repair>,
    original_rows: Vec<String>,
    index_busy: bool,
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
                publish_with(&s.path, |file| data.write_to(file))?;
                Ok(s)
            }
            Work::Import(plan) => plan.install(s, lib, &mut writer),
        }
    }
}

// Read back the bytes the installer claims to have created. A failed
// transaction never removes a changed or redirected replacement.
fn installed_matches(path: &Path, size: usize, expected: Digest) -> bool {
    let ordinary = |meta: &fs::Metadata| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        meta.is_file() && meta.len() == size as u64
    };
    let check = || -> Result<bool, String> {
        covers::require_dir(path.parent().ok_or(BAD)?)?;
        let before = fs::symlink_metadata(path).map_err(|_| IO)?;
        if !ordinary(&before) {
            return Ok(false);
        }
        let mut file = File::open(path).map_err(|_| IO)?;
        let opened = file.metadata().map_err(|_| IO)?;
        if !ordinary(&opened) || opened.modified().ok() != before.modified().ok() {
            return Ok(false);
        }
        let actual = bounded_archive_hash(&mut file, size, &AtomicBool::new(false), |_| Ok(()))?;
        let after = file.metadata().map_err(|_| IO)?;
        let named = fs::symlink_metadata(path).map_err(|_| IO)?;
        covers::require_dir(path.parent().ok_or(BAD)?)?;
        Ok(actual == expected
            && ordinary(&after)
            && ordinary(&named)
            && after.modified().ok() == before.modified().ok()
            && named.modified().ok() == before.modified().ok())
    };
    check().unwrap_or(false)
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
            vocals,
        } = self;
        if hash_archive(&s.path, &AtomicBool::new(false))? != hash
            || dir.parent() != Some(lib.directory())
        {
            return Err(CHANGED.into());
        }
        lib.verify_current()?;
        // A binding created after the preview belongs to the local user. Do
        // not publish the song transaction against an outdated attachment plan.
        {
            let store = VocalStore::new(&lib.directory().join("P09"));
            let known = lib.known_songs(vocals.len());
            for (row, _) in &vocals {
                if let Some(id) = known.get(digests[*row])
                    && store
                        .load(SongIdentity {
                            id,
                            digest: digests[*row],
                        })?
                        .is_some()
                {
                    return Err(
                        "Привязка акапеллы изменилась. Выполните проверку архива заново.".into(),
                    );
                }
            }
        }
        if files.is_empty() && vocals.is_empty() {
            lib.verify_retained_merge_sources(&merge)?;
            lib.apply_merge(merge)?;
            return Ok(s);
        }
        fs::create_dir_all(lib.directory()).map_err(|_| IO)?;
        fs::create_dir(&dir).map_err(|_| IO)?;
        let mut created = Vec::new();
        let mut repairs = Vec::new();
        let result = (|| {
            for (name, data) in files {
                let file = dir.join(&name);
                match writer(&file, &data) {
                    Ok(()) => created.push((file, data.len(), sha256(&data))),
                    Err(error) => {
                        // Only explicit sidecars can be deferred. In particular
                        // an original MIDI document is mandatory song data.
                        let Some((owners, key)) = parts.remove(&name) else {
                            return Err(error);
                        };
                        let data = match key {
                            Some(k) => Payload::Member(k),
                            None => Payload::Info(data.into()),
                        };
                        repairs.push(Repair {
                            owners,
                            name,
                            data,
                            error: Some(error),
                        });
                    }
                }
            }
            // Group publication waits for both ordinary sidecars and P09.
            // The latter needs the actual local IDs from the committed index.
            if (!repairs.is_empty() || !vocals.is_empty()) && !groups.is_empty() {
                merge = lib.without_pending_sets(merge)?;
            }
            if created
                .iter()
                .any(|(path, size, digest)| !installed_matches(path, *size, *digest))
            {
                return Err(CHANGED.into());
            }
            lib.verify_retained_merge_sources(&merge)?;
            lib.apply_merge(merge)
        })();
        if let Err(e) = result {
            let complete =
                lib.rollback_unclaimed(created.iter().map(|(path, _, _)| path.as_path()), || {
                    let mut complete = true;
                    for (path, size, digest) in &created {
                        if !installed_matches(path, *size, *digest)
                            || fs::remove_file(path).is_err()
                        {
                            complete = false;
                        }
                    }
                    if covers::require_dir(&dir).is_err() || fs::remove_dir(&dir).is_err() {
                        complete = false;
                    }
                    complete
                });
            return if !complete {
                Err(format!(
                    "{e} Часть подготовленных файлов сохранена для проверки; индекс не изменён."
                ))
            } else {
                Err(e)
            };
        }
        if !repairs.is_empty() || !vocals.is_empty() {
            let ids: HashMap<_, _> = lib.songs().iter().map(|t| (t.digest, t.id)).collect();
            let expected = digests.into_iter().map(|d| (ids[&d], d)).collect();
            for (row, value) in vocals {
                repairs.push(Repair {
                    owners: vec![row],
                    name: format!("vocal-{row}.pnv"),
                    data: Payload::Vocal(value),
                    error: None,
                });
            }
            let original_rows = std::mem::take(&mut s.rows);
            s.new_sets = 0;
            let mut pending = Pending {
                dir,
                hash,
                expected,
                groups,
                repairs,
                original_rows,
                index_busy: false,
            };
            // Successful attachment writes are retained in the pending plan
            // until all sidecars and collections are committed. A retry checks
            // their exact identity again without replacing local edits.
            for i in 0..pending.repairs.len() {
                if matches!(pending.repairs[i].data, Payload::Vocal(_)) {
                    let error = pending
                        .restore(lib, &pending.repairs[i], &Files::new())
                        .err();
                    pending.repairs[i].error = error;
                }
            }
            let mut group_error = None;
            if pending.outstanding().next().is_none() && !pending.groups.is_empty() {
                match lib.merge_pending_sets(&pending.expected, &pending.groups) {
                    Ok(n) => s.new_sets = n,
                    Err(e) => group_error = Some(e),
                }
            }
            pending.update(&mut s, group_error);
        }
        Ok(s)
    }
}

impl Pending {
    fn outstanding(&self) -> impl Iterator<Item = (&Repair, &str)> {
        self.repairs
            .iter()
            .filter_map(|item| Some((item, item.error.as_deref()?)))
    }

    pub(super) fn details(&self) -> String {
        format!(
            "Музыка сохранена. Повторить   ·   Сведения, оформление и акапелла  {}     Подборки  {}",
            self.outstanding().count(),
            self.groups.len()
        )
    }
    fn update(mut self, s: &mut Summary, group_error: Option<String>) {
        self.index_busy = group_error.as_deref() == Some(crate::library::WRITE_BUSY);
        s.rows.clone_from(&self.original_rows);
        for (item, error) in self.outstanding() {
            let kind = if item.name.ends_with(".info") {
                "сведения"
            } else if item.name.ends_with(".image") {
                "обложка"
            } else if matches!(item.data, Payload::Vocal(_)) {
                "акапелла"
            } else {
                "оригинал MIDI"
            };
            for &row in &item.owners {
                s.rows[row].push_str(&format!("   ·   Сбой ({kind}) — {error}"));
            }
        }
        if self.outstanding().next().is_none() && group_error.is_none() {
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
    fn check_owner(&self, lib: &Library, row: usize) -> Result<(), String> {
        let (id, digest) = self.expected[row];
        let song = lib.live_song(id).ok_or("Запись удалена.")?;
        if song.digest != digest
            || song.path.parent() != Some(&self.dir)
            || song.path.file_stem() != Some(hex(&digest).as_ref())
            || !crate::library::source_matches(song)
        {
            return Err("Исходник изменён, перемещён или недоступен.".into());
        }
        Ok(())
    }
    fn restore(&self, lib: &Library, item: &Repair, archive: &Files) -> Result<(), String> {
        if let Payload::Vocal(portable) = &item.data {
            let row = *item.owners.first().ok_or(BAD)?;
            let (id, digest) = self.expected[row];
            let song = lib
                .live_song(id)
                .filter(|song| song.digest == digest)
                .ok_or("Композиция изменилась или удалена.")?;
            if !crate::library::source_matches(song) {
                return Err("Исходник композиции изменён или недоступен.".into());
            }
            let next = Binding::from_portable(SongIdentity { id, digest }, portable)?;
            let store = VocalStore::new(&lib.directory().join("P09"));
            return match store.load(next.song())? {
                Some(current) if current == next => Ok(()),
                Some(_) => Err(
                    "Местная привязка акапеллы изменилась и сохранена. Проверьте архив заново."
                        .into(),
                ),
                None => store.save(&next, None).map_err(str::to_owned),
            };
        }
        // A shared original needs at least one unchanged, still present
        // arrangement. Membership of each collection is checked separately.
        let mut owner = Err(BAD.into());
        for &row in &item.owners {
            owner = self.check_owner(lib, row);
            if owner.is_ok() {
                break;
            }
        }
        owner?;
        let bytes: &[u8] = match &item.data {
            Payload::Info(bytes) => bytes,
            Payload::Member(key) => archive.get(key).ok_or(BAD)?,
            Payload::Vocal(_) => unreachable!("handled before file restoration"),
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
    /// Keep the actionable reason visible at 880 px. Saved reports retain
    /// the exact staging filename and the full diagnostic in summary.rows.
    #[cfg(any(windows, test))]
    pub fn display_row(&self, i: usize) -> std::borrow::Cow<'_, str> {
        if i >= self.count
            && let Some(pending) = &self.pending
            && pending.index_busy
        {
            return format!(
                "{}   ·   Отложена — запись индекса не завершена.",
                pending.original_rows[i]
            )
            .into();
        }
        self.rows[i].as_str().into()
    }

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
        // Include even already successful repairs: every target is checked
        // again before committing the deferred groups. Nothing may replace
        // local edits. The whole original archive SHA is still mandatory.
        let members: HashSet<&str> = pending
            .repairs
            .iter()
            .filter_map(|repair| match &repair.data {
                Payload::Member(name) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let archive = if members.is_empty() {
            if hash_archive(&self.path, stop)? != pending.hash {
                return Err(CHANGED.into());
            }
            Files::new()
        } else {
            let (raw, hash) = read_archive(&self.path, stop)?;
            if hash != pending.hash {
                return Err(CHANGED.into());
            }
            // The exact bytes have already passed full decoding and
            // manifest validation in the original review. Revalidate the
            // complete structure and only materialize retained targets.
            zip::read_reviewed_members(&raw, &members, stop)?
        };
        let mut next = (**pending).clone();
        lib.verify_current()?;
        check(stop)?;
        // Cancellation ends at first publication. Always return the exact
        // remaining work even if a later file or index write fails.
        // An index failure can separate two attempts by minutes. Keep all
        // original repair targets until commit and check them again. Exact
        // matches are read-only, missing files can be restored, edits block.
        for item in &mut next.repairs {
            item.error = pending.restore(lib, item, &archive).err();
        }
        let mut s = self.clone();
        let mut group_error = None;
        if next.outstanding().next().is_none() && !next.groups.is_empty() {
            match lib.merge_pending_sets(&next.expected, &next.groups) {
                Ok(n) => s.new_sets = n,
                Err(e) => group_error = Some(e),
            }
        }
        next.update(&mut s, group_error);
        Ok(s)
    }
}
