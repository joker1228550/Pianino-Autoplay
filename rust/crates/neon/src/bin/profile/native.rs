//! Materialize only the explicitly indexed library, into a new detached
//! directory. Never edit the legacy source, active index or launcher settings.
use super::{
    comparable, destination, directory_identity, hex, legacy_preservation, probe, provenance,
    revision_check, settings_review,
};
use crate::{
    State, bundle, checked_path,
    library::{Library, migration::Snapshot},
    profile_manifest as manifest, profile_zip as zip,
    shortcut_bindings::Bindings,
    state, verify,
};
use pianino_midi::project_file::sha256;
use pianino_neon::notifications::{LEGACY_UI_FILE, LEGACY_UI_LIMIT, validate_legacy_preferences};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const BAD: &str = "Нативная ревизия неполна или изменилась.";
const LIMIT: u64 = 160 * 1024 * 1024;

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "native-file"),
        limit,
    )?)
}

fn name_ok(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    if let Some(hash) = stem.strip_prefix("original-") {
        return ext == "mid" && revision_check::hash(hash).is_ok();
    }
    matches!(ext, "autoplay" | "info" | "image") && revision_check::hash(stem).is_ok()
}

fn folder_ok(name: &str) -> bool {
    let Some(tail) = name.strip_prefix("pn-import-") else {
        return false;
    };
    let parts: Vec<_> = tail.split('-').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 32
                && part
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

struct Inspection {
    bytes: Vec<u8>,
    lib: Library,
    folder: String,
    deferred: usize,
    origins: HashMap<crate::library::Id, String>,
    preservation: Option<(usize, [u8; 32])>,
    root_files: destination::Files,
    music_files: destination::Files,
    assets: destination::Files,
}

impl Inspection {
    fn confirm_preservation_capture(&self, bytes: &[u8]) -> Result<(), String> {
        if self.preservation != Some((bytes.len(), sha256(bytes))) {
            return Err(BAD.into());
        }
        Ok(())
    }
}

fn inspect(
    path: &Path,
    source: &str,
    deferred: usize,
    marker: bool,
    version: u8,
) -> Result<Inspection, String> {
    let mapped = version >= 2;
    let reviewed = version >= 3;
    revision_check::hash(source)?;
    if deferred > 10_000 {
        return Err(BAD.into());
    }
    let root = destination::Directory::acquire(path)?;
    let music = path.join("Music");
    let music_guard = destination::Directory::acquire(&music)?;
    let keys = read(&path.join("shortcuts.v1"), 4096)?;
    if Bindings::decode(&keys).is_none() {
        return Err(BAD.into());
    }
    let mut root_files = destination::Files::default();
    root_files.record("shortcuts.v1", &keys)?;
    let mapping = if mapped {
        let bytes = read(&path.join(provenance::NAME), provenance::LIMIT)?;
        root_files.record(provenance::NAME, &bytes)?;
        Some(bytes)
    } else {
        None
    };
    let review = if reviewed {
        let bytes = read(&path.join(settings_review::NAME), settings_review::LIMIT)?;
        root_files.record(settings_review::NAME, &bytes)?;
        Some(bytes)
    } else {
        None
    };
    let ui_preferences =
        if version == 4 || version >= 5 && state(&path.join(LEGACY_UI_FILE)) != State::Missing {
            let bytes = read(&path.join(LEGACY_UI_FILE), LEGACY_UI_LIMIT as u64)?;
            validate_legacy_preferences(&bytes)?;
            root_files.record(LEGACY_UI_FILE, &bytes)?;
            Some(bytes)
        } else {
            None
        };
    let preservation = if version >= 5 {
        let bytes = read(
            &path.join(legacy_preservation::NAME),
            legacy_preservation::LIMIT,
        )?;
        legacy_preservation::validate(&bytes)?;
        root_files.record(legacy_preservation::NAME, &bytes)?;
        Some(bytes)
    } else {
        None
    };
    let queue = review
        .as_deref()
        .map(settings_review::Review::parse)
        .transpose()?
        .map(|r| r.queue())
        .transpose()?
        .flatten();
    root_files.confirm_with(&root, Some("Music"), marker.then_some("native.manifest"))?;
    let index = read(&music.join("music.pnlib"), 32 * 1024 * 1024)?;
    if !index.starts_with(b"PNMUSIC5") {
        return Err(BAD.into());
    }
    let snapshot = Snapshot::decode(&music, &index)?;
    let lib = Library::open(music.clone())?;
    lib.verify_current()?;
    if !snapshot.removed().is_empty()
        || snapshot.active() != lib.songs()
        || snapshot.sets() != lib.sets()
        || lib.songs().is_empty()
        || lib.songs().len() > 10_000
    {
        return Err(BAD.into());
    }
    let mut expected = HashSet::new();
    let mut folder: Option<String> = None;
    for song in lib.songs() {
        let dir = song.path.parent().ok_or(BAD)?;
        let name = dir.file_name().and_then(|n| n.to_str()).ok_or(BAD)?;
        if dir.parent() != Some(music.as_path())
            || !folder_ok(name)
            || folder.as_deref().is_some_and(|old| old != name)
        {
            return Err(BAD.into());
        }
        folder = Some(name.into());
        let hash = hex(&song.digest);
        let score = format!("{hash}.autoplay");
        if song.path != dir.join(&score) || !expected.insert(score) {
            return Err(BAD.into());
        }
        expected.insert(format!("{hash}.info"));
    }
    let folder = folder.ok_or(BAD)?;
    let dir = music.join(&folder);
    let guard = destination::Directory::acquire(&dir)?;
    // Derive attachment membership from every validated sidecar. An extra
    // plausible-looking image or MIDI is not part of this native revision.
    let mut checks = HashMap::new();
    let mut origins = HashMap::new();
    let mut info_budget = LIMIT;
    for song in lib.songs() {
        let hash = hex(&song.digest);
        let info = read(
            &dir.join(format!("{hash}.info")),
            (16 * 1024 * 1024).min(info_budget),
        )?;
        info_budget = info_budget.checked_sub(info.len() as u64).ok_or(BAD)?;
        let sidecar = manifest::parse(&info)?;
        if sidecar.tracks.len() != 1 || !sidecar.groups.is_empty() {
            return Err(BAD.into());
        }
        let track = &sidecar.tracks[0];
        if track.digest != song.digest
            || track.ext != "autoplay"
            || track.title != song.title
            || track.favorite != song.favorite
            || track.checked != lib.checked(song.id)
            || track.tags != lib.tags(song.id)
        {
            return Err(BAD.into());
        }
        origins.insert(song.id, track.id.clone());
        checks.insert(format!("{hash}.info"), sha256(&info));
        if let Some(cover) = track.cover {
            let name = format!("{hash}.image");
            expected.insert(name.clone());
            checks.insert(name, cover);
        }
        if let Some(original) = track.original {
            let name = format!("original-{}.mid", hex(&original));
            expected.insert(name.clone());
            checks.insert(name, original);
        }
    }
    if let Some(bytes) = &mapping {
        provenance::verify(bytes, source, deferred, &lib, &origins)?;
    }
    if let Some(bytes) = &preservation {
        let active = lib
            .songs()
            .iter()
            .map(|song| Ok((origins.get(&song.id).ok_or(BAD)?.clone(), song.digest)))
            .collect::<Result<HashMap<_, _>, String>>()?;
        legacy_preservation::verify_active(bytes, &active)?;
    }
    let mut music_files = destination::Files::default();
    music_files.record("music.pnlib", &index)?;
    // The durable library writer keeps an ordinary zero-byte lease file.
    // Bind it to the exact inventory, never ignore it or unlink an OS lock.
    // Older receipts without this file still reproduce their original hash.
    let lease = "music.pnlib.lease";
    match state(&music.join(lease)) {
        State::Missing => {}
        State::File(0) => music_files.record(lease, &read(&music.join(lease), 0)?)?,
        _ => return Err(BAD.into()),
    }
    if let Some(queue) = &queue {
        if read(&music.join("queue.pnq"), queue.len() as u64)? != *queue {
            return Err(BAD.into());
        }
        music_files.record("queue.pnq", queue)?;
    }
    music_files.confirm_with(&music_guard, Some(&folder), None)?;
    let mut assets = destination::Files::default();
    let mut budget = LIMIT
        .checked_sub(
            (keys.len()
                + index.len()
                + mapping.as_ref().map_or(0, Vec::len)
                + review.as_ref().map_or(0, Vec::len)
                + preservation.as_ref().map_or(0, Vec::len)
                + queue.as_ref().map_or(0, Vec::len)) as u64,
        )
        .ok_or(BAD)?;
    let mut actual = HashSet::new();
    for entry in fs::read_dir(&dir).map_err(|_| BAD)? {
        let entry = entry.map_err(|_| BAD)?;
        let name = entry.file_name();
        let name = name.to_str().ok_or(BAD)?;
        if actual.len() >= 30_000 || !name_ok(name) || !actual.insert(name.to_owned()) {
            return Err(BAD.into());
        }
        let limit = if name.ends_with(".image") {
            2 * 1024 * 1024
        } else {
            16 * 1024 * 1024
        };
        let data = read(&entry.path(), limit.min(budget))?;
        budget = budget.checked_sub(data.len() as u64).ok_or(BAD)?;
        if name.ends_with(".autoplay") || name.starts_with("original-") {
            let stem = name
                .split_once('.')
                .ok_or(BAD)?
                .0
                .trim_start_matches("original-");
            if sha256(&data) != revision_check::hash(stem)? {
                return Err(BAD.into());
            }
        }
        if !expected.contains(name)
            || checks
                .get(name)
                .is_some_and(|digest| sha256(&data) != *digest)
        {
            return Err(BAD.into());
        }
        assets.record(name, &data)?;
    }
    if expected != actual {
        return Err(BAD.into());
    }
    assets.confirm_with(&guard, None, None)?;
    music_files.confirm_with(&music_guard, Some(&folder), None)?;
    root_files.confirm_with(&root, Some("Music"), marker.then_some("native.manifest"))?;
    lib.verify_current()?;
    let mut bytes = format!(
        "PIANINO-NATIVE-LIBRARY-{version}\nsource={source}\ntracks={}\ncollections={}\ndeferred={deferred}\nfolder={folder}\nroot.sha256={}\nindex.sha256={}\nassets.sha256={}\n",
        lib.songs().len(),
        lib.sets().len(),
        root_files.fingerprint(),
        music_files.fingerprint(),
        assets.fingerprint()
    )
    .into_bytes();
    if let Some(mapping) = mapping {
        bytes.extend_from_slice(format!("map.sha256={}\n", hex(&sha256(&mapping))).as_bytes());
    }
    if let Some(review) = review {
        bytes.extend_from_slice(format!("settings.sha256={}\n", hex(&sha256(&review))).as_bytes());
    }
    if let Some(ui) = ui_preferences {
        bytes.extend_from_slice(
            format!("ui.sha256={}; bytes={}\n", hex(&sha256(&ui)), ui.len()).as_bytes(),
        );
    }
    let preservation_identity = preservation
        .as_ref()
        .map(|bytes| (bytes.len(), sha256(bytes)));
    if let Some(bytes_) = preservation {
        let summary = legacy_preservation::validate(&bytes_)?;
        bytes.extend_from_slice(format!(
            "preservation.sha256={}; bytes={}; trash={}; pending_queue={}; unavailable_queue={}\n",
            hex(&sha256(&bytes_)), bytes_.len(), summary.trash, summary.queue, summary.unavailable
        ).as_bytes());
    }
    Ok(Inspection {
        bytes,
        lib,
        folder,
        deferred,
        origins,
        preservation: preservation_identity,
        root_files,
        music_files,
        assets,
    })
}

fn inspect_manifest(path: &Path, bytes: &[u8], marker: bool) -> Result<Inspection, String> {
    checked_path(path)?;
    let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
    let mut lines = text.lines();
    let version = match lines.next() {
        Some("PIANINO-NATIVE-LIBRARY-1") => 1,
        Some("PIANINO-NATIVE-LIBRARY-2") => 2,
        Some("PIANINO-NATIVE-LIBRARY-3") => 3,
        Some("PIANINO-NATIVE-LIBRARY-4") => 4,
        Some("PIANINO-NATIVE-LIBRARY-5") => 5,
        _ => return Err(BAD.into()),
    };
    let source = lines
        .next()
        .and_then(|s| s.strip_prefix("source="))
        .ok_or(BAD)?;
    let deferred: usize = lines
        .nth(2)
        .and_then(|s| s.strip_prefix("deferred="))
        .and_then(|s| s.parse().ok())
        .ok_or(BAD)?;
    let result = inspect(path, source, deferred, marker, version)?;
    if result.bytes != bytes {
        return Err(BAD.into());
    }
    Ok(result)
}

fn load_confirmed(path: &Path, expected: &str) -> Result<Inspection, String> {
    checked_path(path)?;
    let expected = revision_check::hash(expected)?;
    let bytes = read(&path.join("native.manifest"), 4096)?;
    if sha256(&bytes) != expected {
        return Err(BAD.into());
    }
    let result = inspect_manifest(path, &bytes, true)?;
    if read(&path.join("native.manifest"), 4096)? != bytes {
        return Err(BAD.into());
    }
    Ok(result)
}

pub(super) fn check(path: &Path, expected: &str) -> Result<(), String> {
    let result = load_confirmed(path, expected)?;
    println!(
        "Нативная библиотека проверена: tracks={}; collections={}; deferred={}. Без активации.",
        result.lib.songs().len(),
        result.lib.sets().len(),
        result.deferred
    );
    Ok(())
}

/// A previously verified immutable native revision. Its manifest is kept
/// outside the mutable studio directory, never used as a live readiness flag.
pub(super) struct Initial(Inspection);

impl Initial {
    pub(super) fn load(path: &Path, expected: &str) -> Result<Self, String> {
        load_confirmed(path, expected).map(Self)
    }

    pub(super) fn manifest(&self) -> &[u8] {
        &self.0.bytes
    }

    #[cfg(test)]
    pub(super) fn confirm_preservation_capture(&self, bytes: &[u8]) -> Result<(), String> {
        self.0.confirm_preservation_capture(bytes)
    }

    /// Origins have already been compared with the sealed map and every
    /// sidecar. Do not infer a correspondence from the numeric row number.
    pub(super) fn legacy_song(&self, old: &str) -> Option<&crate::library::Song> {
        if self.0.bytes.starts_with(b"PIANINO-NATIVE-LIBRARY-1\n") {
            return None;
        }
        self.0
            .lib
            .songs()
            .iter()
            .find(|song| self.0.origins.get(&song.id).is_some_and(|id| id == old))
    }

    /// Recheck every original byte, allowing only the separately verified
    /// session file and manual history directory in a fresh recovery copy.
    pub(super) fn check_working(
        &self,
        target: &Path,
        session: Option<&[u8]>,
        history: bool,
    ) -> Result<(), String> {
        let snapshot = &self.0;
        let root = destination::Directory::acquire(target)?;
        let music = destination::Directory::acquire(&target.join("Music"))?;
        let assets = destination::Directory::acquire(&target.join("Music").join(&snapshot.folder))?;
        let children: &[&str] = if history {
            &["Music", "Versions"]
        } else {
            &["Music"]
        };
        let mut music_files = snapshot.music_files.clone();
        if let Some(bytes) = session {
            music_files.record("studio.pns", bytes)?;
        }
        snapshot
            .root_files
            .confirm_children(&root, children, None)?;
        music_files.confirm_with(&music, Some(&snapshot.folder), None)?;
        snapshot.assets.confirm_with(&assets, None, None)?;
        let lib = Library::open(target.join("Music"))?;
        lib.verify_current()?;
        root.check()?;
        music.check()?;
        assets.check()?;
        Ok(())
    }

    pub(super) fn copy_into(&self, source: &Path, target: &Path) -> Result<(), String> {
        let snapshot = &self.0;
        let source_root = destination::Directory::acquire(source)?;
        let source_music = destination::Directory::acquire(&source.join("Music"))?;
        let source_assets =
            destination::Directory::acquire(&source.join("Music").join(&snapshot.folder))?;
        let output = destination::Directory::acquire(target)?;
        fs::create_dir(target.join("Music")).map_err(|_| BAD)?;
        let music = destination::Directory::acquire(&target.join("Music"))?;
        let asset_path = target.join("Music").join(&snapshot.folder);
        fs::create_dir(&asset_path).map_err(|_| BAD)?;
        let assets = destination::Directory::acquire(&asset_path)?;
        snapshot.root_files.copy_into(&source_root, &output)?;
        snapshot.music_files.copy_into(&source_music, &music)?;
        snapshot.assets.copy_into(&source_assets, &assets)?;
        source_root.check()?;
        source_music.check()?;
        source_assets.check()?;
        output.check()?;
        music.check()?;
        assets.check()?;
        check_initial(target, self.manifest())?;
        load_confirmed(source, &hex(&sha256(self.manifest())))?;
        Ok(())
    }
}

pub(super) fn check_initial(path: &Path, manifest: &[u8]) -> Result<(), String> {
    inspect_manifest(path, manifest, false).map(|_| ())
}

pub(super) fn materialize(path: &Path, expected: &str, output: &Path) -> Result<(), String> {
    let (hash, deferred) = materialize_sealed(path, expected, output)?;
    let hash = hex(&hash);
    check(output, &hash)?;
    println!("Нативная ревизия SHA-256: {hash}");
    println!("Вне индекса сохранено в исходной ревизии: {deferred}. Активация не выполнялась.");
    Ok(())
}

/// Typed, quiet preparation for a new profile package. The unique native
/// folder identity is allocated exactly once, after input-plan confirmation.
pub(super) fn materialize_sealed(
    path: &Path,
    expected: &str,
    output: &Path,
) -> Result<([u8; 32], usize), String> {
    checked_path(path)?;
    checked_path(output)?;
    let source_guard = destination::Directory::acquire(path)?;
    let verified = revision_check::load_quiet(path, expected)?;
    let (size, digest) = verified
        .library
        .ok_or("Нет подтверждённого структурированного архива.")?;
    let archive = path.join("library.pianino.zip");
    let data = read(&archive, size)?;
    if data.len() as u64 != size || sha256(&data) != digest {
        return Err(BAD.into());
    }
    let files = zip::read(&data)?;
    let doc = manifest::parse(files.get("library.json").ok_or(BAD)?)?;
    let indexed: HashSet<_> = doc.tracks.iter().map(|row| row.digest).collect();
    if indexed.len() != doc.tracks.len()
        || !indexed.is_subset(&verified.digests)
        || doc.tracks.iter().any(|row| row.ext != "autoplay")
    {
        return Err(BAD.into());
    }
    let deferred = verified.digests.len() - indexed.len();
    drop(files);
    let source = comparable(directory_identity(path)?);
    let dest = comparable(directory_identity(output)?);
    if source.starts_with(&dest)
        || dest.starts_with(&source)
        || output
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("NeonPreview"))
        || state(output) != State::Missing
    {
        return Err("Нужен новый отдельный каталог, не рабочий NeonPreview.".into());
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let active = PathBuf::from(local).join("PianinoStudio/NeonPreview");
        if active.is_absolute() {
            let active = comparable(directory_identity(&active)?);
            if active.starts_with(&dest) || dest.starts_with(&active) {
                return Err("Нативная ревизия пересекается с рабочим профилем.".into());
            }
        }
    }
    let parent = output.parent().ok_or(BAD)?;
    let parent_guard = destination::Directory::acquire(parent)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let output_guard = destination::Directory::acquire(output)?;
    super::publication::boundary("native.manifest", "root-created")?;
    let music = output.join("Music");
    fs::create_dir(&music).map_err(|_| BAD)?;
    let music_guard = destination::Directory::acquire(&music)?;
    bundle::create(&output.join("shortcuts.v1"), &verified.shortcuts)?;
    let mut version = if let Some(review) = &verified.settings_review {
        let options = settings_review::Review::parse(review)?.queue()?;
        bundle::create(&output.join(settings_review::NAME), review)?;
        if let Some(queue) = options {
            bundle::create(&music.join("queue.pnq"), &queue)?;
        }
        3
    } else {
        2
    };
    if let Some(bytes) = &verified.ui_preferences {
        validate_legacy_preferences(bytes)?;
        bundle::create(&output.join(LEGACY_UI_FILE), bytes)?;
        version = 4;
    }
    if let Some(bytes) = &verified.preservation {
        legacy_preservation::validate(bytes)?;
        bundle::create(&output.join(legacy_preservation::NAME), bytes)?;
        version = 5;
    }
    let mut lib = Library::open(music.clone())?;
    let stop = AtomicBool::new(false);
    let plan = bundle::import_verified(&lib, archive, &stop, Some(digest))?;
    if plan.summary.added != doc.tracks.len()
        || plan.summary.new_sets != doc.groups.len()
        || plan.summary.existing != 0
        || plan.summary.conflicts != 0
    {
        return Err(BAD.into());
    }
    let mut owned: Option<(PathBuf, destination::Directory)> = None;
    let summary = plan.apply_with(&mut lib, |file, bytes| {
        parent_guard.check()?;
        output_guard.check()?;
        music_guard.check()?;
        let dir = file.parent().ok_or(BAD)?;
        let name = dir.file_name().and_then(|n| n.to_str()).ok_or(BAD)?;
        let file_name = file.file_name().and_then(|n| n.to_str()).ok_or(BAD)?;
        if dir.parent() != Some(music.as_path()) || !folder_ok(name) || !name_ok(file_name) {
            return Err(BAD.into());
        }
        if owned.is_none() {
            owned = Some((dir.to_owned(), destination::Directory::acquire(dir)?));
        }
        let (path, guard) = owned.as_ref().ok_or(BAD)?;
        if path != dir {
            return Err(BAD.into());
        }
        guard.check()?;
        bundle::create(file, bytes)
    })?;
    if summary.incomplete() {
        return Err("Вложения не завершены. Ревизия не готова.".into());
    }
    lib.verify_current()?;
    let map = provenance::build(expected, digest, &doc, &lib, &verified.digests)?;
    output_guard.check()?;
    bundle::create(&output.join(provenance::NAME), &map)?;
    drop(lib);
    let result = inspect(output, expected, deferred, false, version)?;
    bundle::verify_migrated(&result.lib, &data, &stop)?;
    let after = inspect(output, expected, deferred, false, version)?;
    if result.bytes != after.bytes
        || read(&output.join(provenance::NAME), provenance::LIMIT)? != map
        || read(&output.join("shortcuts.v1"), 4096)? != verified.shortcuts
    {
        return Err(BAD.into());
    }
    if let Some(review) = &verified.settings_review {
        if read(&output.join(settings_review::NAME), settings_review::LIMIT)? != *review {
            return Err(BAD.into());
        }
    }
    if let Some(ui) = &verified.ui_preferences {
        if read(&output.join(LEGACY_UI_FILE), LEGACY_UI_LIMIT as u64)? != *ui {
            return Err(BAD.into());
        }
    }
    if let Some(bytes) = &verified.preservation {
        if read(
            &output.join(legacy_preservation::NAME),
            legacy_preservation::LIMIT,
        )? != *bytes
        {
            return Err(BAD.into());
        }
    }
    revision_check::load_quiet(path, expected)?;
    source_guard.check()?;
    parent_guard.check()?;
    output_guard.check()?;
    music_guard.check()?;
    if let Some((_, guard)) = owned {
        guard.check()?;
    }
    super::publication::ready(&output_guard, output, "native.manifest", &result.bytes)?;
    let hash = sha256(&result.bytes);
    load_confirmed(output, &hex(&hash))?;
    Ok((hash, deferred))
}

/// Export an independently verified native revision to a new legacy-layout
/// folder. Existing profiles are never replaced, selected or started.
pub(super) fn export_preserved(path: &Path, expected: &str, output: &Path) -> Result<(), String> {
    let source = load_confirmed(path, expected)?;
    if !source.bytes.starts_with(b"PIANINO-NATIVE-LIBRARY-5\n") {
        return Err("В этой ревизии нет полного архива сохранения корзины.".into());
    }
    checked_path(output)?;
    super::first_start::isolated(output)?;
    super::first_start::outside_lab(path, output)?;
    if state(output) != State::Missing {
        return Err(
            "Для восстановления нужна новая пустая папка; существующие файлы не заменяются.".into(),
        );
    }
    let preserved = read(
        &path.join(legacy_preservation::NAME),
        legacy_preservation::LIMIT,
    )?;
    // Bind these captured bytes to the earlier confirmed seal. A later source
    // recheck cannot detect a different archive that was changed then restored.
    source.confirm_preservation_capture(&preserved)?;
    let mut remaining = LIMIT.checked_sub(preserved.len() as u64).ok_or(BAD)?;
    let mut active = BTreeMap::new();
    for song in source.lib.songs() {
        let data = read(&song.path, (16 * 1024 * 1024).min(remaining))?;
        remaining = remaining.checked_sub(data.len() as u64).ok_or(BAD)?;
        if sha256(&data) != song.digest {
            return Err(BAD.into());
        }
        let id = source.origins.get(&song.id).ok_or(BAD)?;
        if active.insert(id.clone(), data).is_some() {
            return Err(BAD.into());
        }
    }
    let files = legacy_preservation::recovery_files(&preserved, active)?;
    let mut proof = destination::Files::default();
    for (name, bytes) in &files {
        proof.record(name, bytes)?;
    }
    let parent = destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let target = destination::Directory::acquire(output)?;
    super::publication::boundary("legacy-export.manifest", "root-created")?;
    for (name, bytes) in &files {
        parent.check()?;
        target.check()?;
        bundle::create(&output.join(name), bytes)?;
    }
    proof.confirm_with(&target, None, None)?;
    // The old source, its archive, and every active asset must still match
    // the independently confirmed native seal after the complete export.
    let after = load_confirmed(path, expected)?;
    if after.bytes != source.bytes {
        return Err(BAD.into());
    }
    parent.check()?;
    target.check()?;
    let marker = format!(
        "PIANINO-LEGACY-EXPORT-1\nsource.sha256={expected}\nfiles={}\nfiles.sha256={}\nactivation=none\n",
        files.len(),
        proof.fingerprint()
    );
    super::publication::ready(&target, output, "legacy-export.manifest", marker.as_bytes())?;
    proof.confirm_with(&target, None, Some("legacy-export.manifest"))?;
    println!(
        "Восстановлена отдельная копия плейлиста: active={}; trash и очередь сохранены исходными данными; files={}; SHA-256={}. Профиль не выбран, воспроизведение не запущено.",
        source.lib.songs().len(),
        files.len(),
        hex(&sha256(marker.as_bytes()))
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Inventory, Overrides, Roots};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "pn-native-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            fs::create_dir_all(path.join("App/UserData/playlist")).unwrap();
            fs::create_dir(path.join("Local")).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn structured_index_materializes_and_moves_without_resurrecting_unindexed_song() {
        const ID: &str = "00000000000000000000000000000001";
        const SCORE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
        const LOOSE: &[u8] = include_bytes!("../../../../../fixtures/t10-chords.mid");
        let fixture = Fixture::new();
        let dir = &fixture.0;
        let roots = Roots::new(dir.join("App"), dir.join("Local"), Overrides::default()).unwrap();
        fs::write(
            roots.settings.join("settings.json"),
            br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#,
        )
        .unwrap();
        let filename = format!("{ID}.autoplay");
        fs::write(roots.playlist.join(&filename), SCORE).unwrap();
        fs::write(roots.playlist.join("old-removed.mid"), LOOSE).unwrap();
        fs::write(
            roots.playlist.join("library.json"),
            format!(
                r#"{{"Version":1,"Entries":[{{"Id":"{ID}","FileName":"{filename}","Title":"Этюд","ContentHash":"{}","Tags":["сцена"],"IsFavourite":true}}],"LegacyImported":true,"Repeat":"One","Shuffle":true}}"#,
                hex(&sha256(SCORE))
            ),
        )
        .unwrap();
        fs::write(
            roots.playlist.join("workspace.json"),
            br#"{"Version":1,"Collections":[{"Id":"00000000000000000000000000000002","Name":"Empty","EntryIds":[]}]}"#,
        )
        .unwrap();
        let active = dir.join("Active");
        let stage = dir.join("Candidate");
        let plan =
            super::super::build_candidate(&roots, &Inventory::discover(&roots), &active, false)
                .unwrap();
        assert!(!plan.blocked);
        let hash = hex(&plan.fingerprint());
        super::super::stage(&roots, &active, false, plan, &stage, &hash).unwrap();
        let marker = fs::read(stage.join("candidate.manifest")).unwrap();
        let receipt = hex(&sha256(&marker));
        let out = dir.join("Native");
        assert!(materialize(&stage, &"0".repeat(64), &out).is_err());
        assert!(!out.exists());
        materialize(&stage, &receipt, &out).unwrap();
        assert!(materialize(&stage, &receipt, &out).is_err());
        assert!(!active.exists());
        assert_eq!(fs::read(stage.join("candidate.manifest")).unwrap(), marker);
        assert_eq!(fs::read(roots.playlist.join(&filename)).unwrap(), SCORE);
        let lib = Library::open(out.join("Music")).unwrap();
        assert_eq!(lib.songs().len(), 1);
        let song = &lib.songs()[0];
        assert_eq!(song.title, "Этюд");
        assert!(song.favorite);
        assert_eq!(lib.tags(song.id), ["сцена"]);
        assert_eq!(lib.sets().len(), 1);
        assert!(lib.sets()[0].members.is_empty());
        assert_eq!(fs::read(&song.path).unwrap(), SCORE);
        let map = fs::read(out.join(provenance::NAME)).unwrap();
        let map_text = std::str::from_utf8(&map).unwrap();
        assert!(map_text.contains(&format!(
            "song={ID};native={};sha256={}",
            song.id,
            hex(&sha256(SCORE))
        )));
        assert!(map_text.contains(&format!(
            "collection=00000000000000000000000000000002;native={};members=-",
            lib.sets()[0].id
        )));
        assert!(map_text.contains(&format!("deferred_sha256={}", hex(&sha256(LOOSE)))));
        assert!(!map_text.contains("old-removed.mid"));
        let native = fs::read(out.join("native.manifest")).unwrap();
        assert!(native.starts_with(b"PIANINO-NATIVE-LIBRARY-3\n"));
        let (_, queue) = crate::queue::Store::open(out.join("Music")).unwrap();
        assert!(queue.items.is_empty() && queue.current.is_none() && queue.position == 0);
        assert_eq!(queue.repeat, crate::queue::Repeat::One);
        assert!(queue.shuffle);
        let review = fs::read(out.join(settings_review::NAME)).unwrap();
        assert_eq!(review, fs::read(stage.join(settings_review::NAME)).unwrap());
        assert!(
            std::str::from_utf8(&native)
                .unwrap()
                .contains("deferred=1\n")
        );
        let receipt = hex(&sha256(&native));
        drop(lib);
        // Lease presence is part of the sealed fingerprint, not an ignored
        // file. Removing or replacing it must invalidate the original receipt.
        let lease = out.join("Music/music.pnlib.lease");
        assert_eq!(fs::read(&lease).unwrap(), b"");
        fs::remove_file(&lease).unwrap();
        assert!(check(&out, &receipt).is_err());
        fs::write(&lease, b"foreign").unwrap();
        assert!(check(&out, &receipt).is_err());
        fs::remove_file(&lease).unwrap();
        fs::create_dir(&lease).unwrap();
        assert!(check(&out, &receipt).is_err());
        fs::remove_dir(&lease).unwrap();
        fs::write(&lease, b"").unwrap();
        check(&out, &receipt).unwrap();
        let first = dir.join("FirstStart");
        assert!(super::super::first_start::prepare(&out, &"0".repeat(64), &first, None).is_err());
        assert!(!first.exists());
        super::super::first_start::prepare(&out, &receipt, &first, None).unwrap();
        let first_marker = fs::read(first.join("first-start.manifest")).unwrap();
        let first_hash = hex(&sha256(&first_marker));
        super::super::first_start::check(&first, &first_hash).unwrap();
        let working = first.join("PianinoStudio/NeonPreview");
        assert!(!working.join("native.manifest").exists());
        assert!(!working.join("Music/studio.pns").exists());
        assert_eq!(
            fs::read(first.join("initial-native.manifest")).unwrap(),
            native
        );
        let mut copy = Library::open(working.join("Music")).unwrap();
        let id = copy.songs()[0].id;
        copy.favorite(&[id], false).unwrap();
        drop(copy);
        let copy = Library::open(working.join("Music")).unwrap();
        assert!(!copy.songs()[0].favorite);
        assert!(super::super::first_start::check(&first, &first_hash).is_err());
        assert!(super::super::first_start::prepare(&out, &receipt, &first, None).is_err());
        check(&out, &receipt).unwrap();
        assert!(Library::open(out.join("Music")).unwrap().songs()[0].favorite);
        fs::rename(&stage, dir.join("Unavailable")).unwrap();
        let moved = dir.join("Moved");
        fs::rename(&out, &moved).unwrap();
        check(&moved, &receipt).unwrap();
        let lib = Library::open(moved.join("Music")).unwrap();
        let path = lib.songs()[0].path.with_extension("info");
        let original = fs::read(&path).unwrap();
        let mut damaged = original.clone();
        damaged[0] ^= 1;
        fs::write(&path, damaged).unwrap();
        assert!(check(&moved, &receipt).is_err());
        fs::write(&path, original).unwrap();
        let map_path = moved.join(provenance::NAME);
        let damaged_map = String::from_utf8(map.clone())
            .unwrap()
            .replace("members=-", "members=1");
        fs::write(&map_path, damaged_map).unwrap();
        assert!(check(&moved, &receipt).is_err());
        fs::write(&map_path, &map).unwrap();
        check(&moved, &receipt).unwrap();
        let queue_path = moved.join("Music/queue.pnq");
        let queue = fs::read(&queue_path).unwrap();
        fs::write(&queue_path, b"corrupt").unwrap();
        assert!(check(&moved, &receipt).is_err());
        fs::write(&queue_path, queue).unwrap();
        check(&moved, &receipt).unwrap();
        // Existing V1 snapshots remain readable under their original format;
        // absence of the new map cannot silently downgrade a V2 receipt.
        fs::remove_file(&map_path).unwrap();
        assert!(check(&moved, &receipt).is_err());
        fs::remove_file(moved.join("native.manifest")).unwrap();
        fs::remove_file(moved.join(settings_review::NAME)).unwrap();
        fs::remove_file(queue_path).unwrap();
        let old_lease = moved.join("Music/music.pnlib.lease");
        fs::remove_file(&old_lease).unwrap();
        let previous = inspect(&moved, &hex(&sha256(&marker)), 1, false, 1).unwrap();
        bundle::create(&moved.join("native.manifest"), &previous.bytes).unwrap();
        let previous_hash = hex(&sha256(&previous.bytes));
        check(&moved, &previous_hash).unwrap();
        fs::write(&old_lease, b"").unwrap();
        assert!(check(&moved, &previous_hash).is_err());
        fs::remove_file(&old_lease).unwrap();
        check(&moved, &previous_hash).unwrap();
    }
}
