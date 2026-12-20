//! Explicit music-only export/import using the ordinary library codecs and
//! the existing saved-trash backend. Settings and activation are separate.
use super::super::{Budget, Plan, destination::Directory, legacy_preservation, probe, provenance};
use super::archive_report;
use crate::{
    Overrides, Roots, State, bundle,
    catalog_destination::{files::ReadSet, mapping},
    checked_path,
    legacy_restore::{self, archive},
    library::Library,
    music_transfer::{self as contract, Files, Manifest, working},
    state, verify,
};
use pianino_midi::project_file::sha256;
use pianino_neon::migration_diagnostics::{Index, Report};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

#[path = "music_transfer_session.rs"]
mod session;
#[cfg(test)]
#[path = "music_transfer_tests.rs"]
pub(super) mod tests;

static STOP: AtomicBool = AtomicBool::new(false);
const PROFILE: &str = "PianinoStudio/NeonPreview";
const BAD: &str = contract::BAD;
const NEW: &str = "Нужна новая отдельная папка с существующим родителем; исходные данные и существующие профили не заменяются.";

const MUSIC_README: &str = "Музыкальная библиотека подготовлена в PianinoStudio/NeonPreview/Music. Это отдельная папка LocalAppData для запуска Pianino Studio; старый профиль не меняется. Укажите её как LOCALAPPDATA только для этого запуска. Настройки и горячие клавиши старой версии не перенесены. Прежняя корзина открывается существующей панелью сохранённых записей; восстановление требует явного выбора. Очередь не запущена.\n";

struct Capture {
    manifest: Manifest,
    files: Files,
}

fn read(path: &Path, budget: &mut Budget) -> Result<Vec<u8>, String> {
    budget
        .read(&probe(path.to_owned(), "music-transfer-source"))
        .map_err(String::from)
}

#[derive(Default)]
struct RawSources {
    automatic_refs: usize,
    automatic_missing: BTreeSet<String>,
}

fn raw_sources(
    roots: &Roots,
    files: &mut Files,
    budget: &mut Budget,
) -> Result<RawSources, String> {
    let workspace = roots.settings.join("workspace");
    let mut manual = BTreeSet::new();
    let mut automatic = BTreeSet::new();
    let mut result = RawSources::default();
    for folder in ["original-midi", "metadata"] {
        let path = workspace.join(folder);
        if state(&path) == State::Missing {
            continue;
        }
        let guard = Directory::acquire(&path)?;
        let mut entries: Vec<_> = fs::read_dir(&path)
            .map_err(|_| BAD)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| BAD)?;
        if entries.len() > contract::MAX_FILES {
            return Err(BAD.into());
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let name = name.to_str().ok_or(BAD)?;
            if folder == "metadata" && name == "covers" {
                if state(&entry.path()) != State::Directory {
                    return Err(BAD.into());
                }
                continue;
            }
            let key = format!("source/{folder}/{name}");
            contract::limit(&key)?;
            let bytes = read(&entry.path(), budget)?;
            if folder == "metadata" {
                let identity = contract::metadata_identity(&bytes)?;
                let hash = contract::hex(&sha256(identity.as_bytes()));
                if name != format!("{hash}.json") && name != format!("{hash}.json.bak") {
                    return Err(BAD.into());
                }
                let value = crate::profile_manifest::disk::appearance(&bytes, &identity)?;
                if !value.user_cover.is_empty() {
                    if !contract::image_name(&value.user_cover, &hash, true) {
                        return Err(BAD.into());
                    }
                    manual.insert(value.user_cover);
                }
                if !value.auto_cover.is_empty() {
                    if !contract::image_name(&value.auto_cover, &hash, false) {
                        return Err(BAD.into());
                    }
                    result.automatic_refs += 1;
                    automatic.insert(value.auto_cover);
                }
            }
            files.insert(key, bytes);
        }
        guard.check()?;
    }
    for name in manual {
        let bytes = read(&workspace.join("metadata/covers").join(&name), budget)?;
        files.insert(format!("source/metadata/covers/{name}"), bytes);
    }
    if !automatic.is_empty() {
        let scope = super::metadata::cache_scope(roots)?;
        let cache = roots.app.join("Cache/profiles").join(scope).join("covers");
        for name in automatic {
            let path = cache.join(&name);
            if state(&path) == State::Missing {
                result.automatic_missing.insert(name);
            } else {
                files.insert(format!("source/cache/covers/{name}"), read(&path, budget)?);
            }
        }
    }
    Ok(result)
}

fn capture(roots: &Roots) -> Result<Capture, String> {
    let app = Directory::acquire(&roots.app)?;
    let playlist = Directory::acquire(&roots.playlist)?;
    let mut budget = Budget(128 * 1024 * 1024);
    let index = read(&roots.playlist.join("library.json"), &mut budget)?;
    let workspace_path = roots.playlist.join("workspace.json");
    let workspace = if state(&workspace_path) == State::Missing {
        None
    } else {
        Some(read(&workspace_path, &mut budget)?)
    };
    let mut diagnostics = Report::new(Index::Ready);
    let library = archive_report(
        roots,
        &index,
        workspace.as_deref(),
        &mut budget,
        &mut diagnostics,
    )
    .map_err(|reason| format!("{reason}\n{}", diagnostics.encode().unwrap_or_default()))?;
    let mut plan = Plan {
        lines: Vec::new(),
        blocked: false,
        payload: Some(Default::default()),
    };
    legacy_preservation::prepare(
        roots,
        Some(&index),
        workspace.as_deref(),
        Some(&library.manifest),
        &mut plan,
        &mut budget,
    );
    if plan.blocked {
        return Err(plan.lines.join("\n"));
    }
    let mut files = Files::from([
        (contract::LIBRARY.into(), library.bytes),
        ("source/library.json".into(), index),
    ]);
    if let Some(bytes) = workspace {
        files.insert("source/workspace.json".into(), bytes);
    }
    if let Some(bytes) = plan.payload.take().and_then(|payload| payload.preservation) {
        files.insert(archive::NAME.into(), bytes);
    }
    let raw = raw_sources(roots, &mut files, &mut budget)?;
    for (name, bytes) in &library.evidence.cached_images {
        files.insert(format!("source/cache/covers/{name}"), bytes.clone());
    }
    // All selected records are retained verbatim even if a future metadata
    // store contains a narrower set than the ordinary source-folder inventory.
    for (name, bytes) in &library.evidence.snapshots {
        let key = format!("source/metadata/{name}");
        if files.get(&key).is_some_and(|current| current != bytes) {
            return Err(BAD.into());
        }
        files.insert(key, bytes.clone());
    }
    let mut receipt = format!(
        "PIANINO-MUSIC-TRANSFER-RECEIPT-1\nscope=music-only\nactive={}\ntrash={}\nsettings=not-included\nactivation=none\nqueue=preserved-inactive\nnative-migration=not-claimed\n",
        library.tracks, library.trash
    );
    for line in library.evidence.notices().into_iter().chain(plan.lines) {
        receipt.push_str(&line);
        receipt.push('\n');
    }
    receipt.push_str(&format!(
        "raw_metadata_auto_refs={}\nraw_metadata_auto_missing_unique={}\n",
        raw.automatic_refs,
        raw.automatic_missing.len()
    ));
    for name in raw.automatic_missing {
        receipt.push_str(&format!(
            "RAW-AUTO-CACHE-1 file={name}; state=missing; action=preserve-reference\n"
        ));
    }
    receipt.push_str("\nКомплект предназначен владельцу данных. library.pianino.zip содержит только активную музыку. Корзина и исходные индексы сохранены отдельно и не запускают воспроизведение. Импорт в новую отдельную рабочую папку выполняет --import-music-transfer; прежняя корзина доступна для явного выбора в существующей панели. Настройки, сочетания клавиш, cookie и старые задания этим комплектом не переносятся.\n");
    files.insert(contract::RECEIPT.into(), receipt.into_bytes());
    let manifest = Manifest::of(
        library.tracks,
        library.trash,
        library.evidence.missing_automatic.len(),
        &files,
    )?;
    manifest.verify(&files)?;
    app.check()?;
    playlist.check()?;
    Ok(Capture { manifest, files })
}

struct Writer {
    root: PathBuf,
    parent: Directory,
    directories: BTreeMap<PathBuf, Directory>,
}

impl Writer {
    fn new(target: &Path, sources: &[&Path]) -> Result<Self, String> {
        let root = checked_path(target)?;
        if state(&root) != State::Missing {
            return Err(NEW.into());
        }
        let parent_path = root.parent().ok_or(NEW)?;
        let parent = Directory::acquire(parent_path)?;
        let canonical = fs::canonicalize(parent_path)
            .map_err(|_| NEW)?
            .join(root.file_name().ok_or(NEW)?);
        for source in sources {
            let source = fs::canonicalize(source).map_err(|_| NEW)?;
            if canonical.starts_with(source) {
                return Err(NEW.into());
            }
        }
        fs::create_dir(&root).map_err(|_| NEW)?;
        parent.check()?;
        let guard = Directory::acquire(&root)?;
        Ok(Self {
            root: root.clone(),
            parent,
            directories: BTreeMap::from([(root, guard)]),
        })
    }

    fn check(&self) -> Result<(), String> {
        self.parent.check()?;
        for directory in self.directories.values() {
            directory.check()?;
        }
        Ok(())
    }

    fn directory(&mut self, relative: &Path) -> Result<PathBuf, String> {
        if relative.is_absolute()
            || relative
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(NEW.into());
        }
        let mut path = self.root.clone();
        for part in relative.components() {
            path.push(part);
            if !self.directories.contains_key(&path) {
                self.check()?;
                fs::create_dir(&path).map_err(|_| NEW)?;
                self.directories
                    .insert(path.clone(), Directory::acquire(&path)?);
            }
        }
        self.check()?;
        Ok(path)
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let relative = Path::new(name);
        if relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
            || relative.is_absolute()
        {
            return Err(NEW.into());
        }
        let parent = relative
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        if let Some(parent) = parent {
            self.directory(parent)?;
        }
        self.check()?;
        let path = self.root.join(relative);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| NEW)?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| BAD)?;
        drop(file);
        self.check()?;
        if verify::read_stable_limited(&probe(path, "music-transfer-output"), bytes.len() as u64)?
            != bytes
        {
            return Err(BAD.into());
        }
        Ok(())
    }
}

fn report(manifest: &Manifest, published: bool) -> Result<(), String> {
    print!(
        "{}",
        contract::session::Preview::of(manifest, published)?.encode()?
    );
    Ok(())
}

fn export(roots: &Roots, expected: &str, target: &Path) -> Result<Manifest, String> {
    let expected = mapping::digest(expected)?;
    let captured = capture(roots)?;
    let bytes = captured.manifest.encode()?;
    if sha256(&bytes) != expected {
        return Err("Музыкальные данные изменились после предпросмотра.".into());
    }
    let mut writer = Writer::new(
        target,
        &[&roots.app, &roots.local, &roots.playlist, &roots.settings],
    )?;
    for (name, bytes) in &captured.files {
        writer.write(name, bytes)?;
    }
    let again = capture(roots)?;
    if again.manifest != captured.manifest || again.files != captured.files {
        return Err("Исходник изменился; музыкальный комплект не завершён.".into());
    }
    writer.write(contract::MANIFEST, &bytes)?;
    let mut proof = ReadSet::default();
    contract::read(&writer.root, Some(expected), &mut proof)?;
    writer.check()?;
    Ok(captured.manifest)
}

fn preview(source: &Path) -> Result<Manifest, String> {
    let source = checked_path(source)?;
    let mut proof = ReadSet::default();
    let (manifest, _) = contract::read(&source, None, &mut proof)?;
    let unused = source.join("UncreatedMusicPreview");
    if state(&unused) != State::Missing {
        return Err(BAD.into());
    }
    let library = Library::open(unused)?;
    let plan = bundle::import_verified(
        &library,
        source.join(contract::LIBRARY),
        &STOP,
        Some(manifest.files[contract::LIBRARY].digest),
    )?;
    if plan.summary.added != manifest.tracks
        || plan.summary.existing != 0
        || plan.summary.conflicts != 0
    {
        return Err(BAD.into());
    }
    proof.verify().map_err(|_| BAD)?;
    Ok(manifest)
}

pub(super) fn import(source: &Path, expected: &str, target: &Path) -> Result<Manifest, String> {
    let source = checked_path(source)?;
    let target = checked_path(target)?;
    let expected = mapping::digest(expected)?;
    let mut proof = ReadSet::default();
    let (manifest, files) = contract::read(&source, Some(expected), &mut proof)?;
    import_verified_package(&source, &target, expected, manifest, files, &proof)
}

// Both the existing directory command and Full's private preparation use one
// materializer, mapping, initial snapshot and origin verifier.
fn import_verified_package(
    source: &Path,
    target: &Path,
    expected: contract::Digest,
    manifest: Manifest,
    files: Files,
    proof: &ReadSet,
) -> Result<Manifest, String> {
    manifest.verify(&files)?;
    let profile = target.join(PROFILE);
    let music = profile.join("Music");
    let mut library = Library::open(music.clone())?;
    if state(target) != State::Missing || !library.songs().is_empty() {
        return Err(NEW.into());
    }
    let plan = bundle::import_verified(
        &library,
        source.join(contract::LIBRARY),
        &STOP,
        Some(manifest.files[contract::LIBRARY].digest),
    )?;
    if plan.summary.added != manifest.tracks
        || plan.summary.existing != 0
        || plan.summary.conflicts != 0
    {
        return Err(BAD.into());
    }
    let mut writer = Writer::new(target, &[source])?;
    writer.directory(Path::new(PROFILE))?;
    for (name, bytes) in &files {
        writer.write(&format!("{PROFILE}/{}/{name}", working::SOURCE), bytes)?;
    }
    writer.write(
        &format!("{PROFILE}/{}/{}", working::SOURCE, contract::MANIFEST),
        &manifest.encode()?,
    )?;
    proof.verify().map_err(|_| BAD)?;
    let applied = plan.apply(&mut library)?;
    if applied.added != manifest.tracks || applied.existing != 0 || applied.conflicts != 0 {
        return Err(BAD.into());
    }
    bundle::verify_migrated(&library, &files[contract::LIBRARY], &STOP)?;
    let packed = crate::profile_zip::read(&files[contract::LIBRARY])?;
    let document = crate::profile_manifest::parse(&packed["library.json"])?;
    let all: HashSet<_> = document.tracks.iter().map(|row| row.digest).collect();
    let map = provenance::build(
        &contract::hex(&expected),
        manifest.files[contract::LIBRARY].digest,
        &document,
        &library,
        &all,
    )?;
    let initial = verify::read_stable_limited(
        &probe(music.join("music.pnlib"), "music-transfer-index"),
        32 * 1024 * 1024,
    )?;
    writer.write(&format!("{PROFILE}/{}", working::MAP), &map)?;
    writer.write(&format!("{PROFILE}/{}", working::INITIAL), &initial)?;
    let receipt = working::Receipt {
        package: expected,
        mapping: sha256(&map),
        initial: sha256(&initial),
        tracks: manifest.tracks,
        trash: manifest.trash,
    };

    writer.write("README_MUSIC.txt", MUSIC_README.as_bytes())?;
    let mut retained = ReadSet::default();
    contract::read(
        &profile.join(working::SOURCE),
        Some(expected),
        &mut retained,
    )?;
    retained.verify().map_err(|_| BAD)?;
    proof.verify().map_err(|_| BAD)?;
    writer.write(&format!("{PROFILE}/{}", working::NAME), &receipt.encode()?)?;
    if manifest.trash > 0 {
        let snapshot = legacy_restore::Snapshot::read(Library::open(music)?, &STOP)?;
        if !snapshot.writable || snapshot.rows.len() != manifest.trash {
            return Err(BAD.into());
        }
    }
    writer.check()?;
    Ok(manifest)
}

/// Prepare one movable Music directory; no path below this private stage is
/// active. Retained source and the ordinary receipt move together with Music.
pub(super) fn stage_embedded(root: &Path, archive: &[u8]) -> Result<PathBuf, String> {
    let root = checked_path(root)?;
    let guard = Directory::acquire(&root)?;
    if fs::read_dir(&root).map_err(|_| BAD)?.next().is_some() {
        return Err(NEW.into());
    }
    let mut files = bundle::zip::read_music_transfer(archive)?;
    let manifest_bytes = files.remove(contract::MANIFEST).ok_or(BAD)?;
    let manifest = Manifest::parse(&manifest_bytes)?;
    manifest.verify(&files)?;
    let expected = sha256(&manifest_bytes);
    let source = root.join("Input");
    fs::create_dir(&source).map_err(|_| BAD)?;
    let input = source.join(contract::LIBRARY);
    bundle::create(&input, &files[contract::LIBRARY])?;
    let mut proof = ReadSet::default();
    proof.directory(&source).map_err(|_| BAD)?;
    if proof.read(&input, contract::MAX_TOTAL).map_err(|_| BAD)? != files[contract::LIBRARY] {
        return Err(BAD.into());
    }
    let local = root.join("Working");
    import_verified_package(&source, &local, expected, manifest, files, &proof)?;
    proof.verify().map_err(|_| BAD)?;
    drop(proof);
    guard.check()?;
    // Only the exact, privately-created temporary library is discarded. The
    // immutable retained copy is already verified by the ordinary importer.
    fs::remove_file(&input).map_err(|_| BAD)?;
    fs::remove_dir(&source).map_err(|_| BAD)?;
    let readme = local.join("README_MUSIC.txt");
    if verify::read_stable_limited(&probe(readme.clone(), "initial-music-readme"), 16 * 1024)?
        != MUSIC_README.as_bytes()
    {
        return Err(BAD.into());
    }
    fs::remove_file(readme).map_err(|_| BAD)?;
    let profile = local.join(PROFILE);
    let music = profile.join("Music");
    let embedded = music.join(working::EMBEDDED);
    fs::create_dir(&embedded).map_err(|_| BAD)?;
    for name in [
        working::SOURCE,
        working::MAP,
        working::INITIAL,
        working::NAME,
    ] {
        super::super::publication::move_new(&profile.join(name), &embedded.join(name))?;
    }
    let mut observed = ReadSet::default();
    let receipt = working::inspect(&music, &mut observed)?;
    if receipt.package != expected {
        return Err(BAD.into());
    }
    observed.verify().map_err(|_| BAD)?;
    guard.check()?;
    Ok(music)
}

fn working_snapshot(
    local: &Path,
    expected: Option<&str>,
) -> Result<(Arc<legacy_restore::Snapshot>, String), String> {
    let root = checked_path(local)?.join(PROFILE);
    let mut proof = ReadSet::default();
    let receipt = working::inspect(&root.join("Music"), &mut proof)?;
    let fingerprint = contract::hex(&sha256(&receipt.encode()?));
    if expected.is_some_and(|value| value != fingerprint) {
        return Err("Музыкальная рабочая копия изменилась после просмотра.".into());
    }
    let snapshot = Arc::new(legacy_restore::Snapshot::read(
        Library::open(root.join("Music"))?,
        &STOP,
    )?);
    if !snapshot.writable {
        return Err(BAD.into());
    }
    proof.verify().map_err(|_| BAD)?;
    Ok((snapshot, fingerprint))
}

fn recover(source: &Path, expected: &str, target: &Path) -> Result<usize, String> {
    let source = checked_path(source)?;
    let mut proof = ReadSet::default();
    let (_, files) = contract::read(&source, Some(mapping::digest(expected)?), &mut proof)?;
    let packed = crate::profile_zip::read(&files[contract::LIBRARY])?;
    let document = crate::profile_manifest::parse(&packed["library.json"])?;
    let mut active = BTreeMap::new();
    for row in document.tracks {
        active.insert(
            row.id.clone(),
            packed[&format!("songs/{}.{}", row.id, row.ext)].clone(),
        );
    }
    let mut output = if let Some(preserved) = files.get(archive::NAME) {
        archive::recovery_files(preserved, active)?
    } else {
        let mut output: Files = active
            .into_iter()
            .map(|(id, data)| (format!("{id}.autoplay"), data))
            .collect();
        output.insert("library.json".into(), files["source/library.json"].clone());
        if let Some(bytes) = files.get("source/workspace.json") {
            output.insert("workspace.json".into(), bytes.clone());
        }
        output
    };
    let count = output
        .keys()
        .filter(|name| name.ends_with(".autoplay"))
        .count();
    let mut writer = Writer::new(target, &[&source])?;
    for (name, bytes) in &output {
        writer.write(&format!("playlist/{name}"), bytes)?;
    }
    output.clear();
    for (name, bytes) in &files {
        if let Some(name) = name.strip_prefix("source/") {
            if name.starts_with("original-midi/") || name.starts_with("metadata/") {
                writer.write(&format!("workspace/{name}"), bytes)?;
            } else if let Some(name) = name.strip_prefix("cache/") {
                writer.write(&format!("automatic-cache/{name}"), bytes)?;
            }
        }
    }
    proof.verify().map_err(|_| BAD)?;
    writer.write("music-export.receipt", format!("PIANINO-MUSIC-EXPORT-1\npackage.sha256={expected}\nscores={count}\nsettings=not-included\nactivation=none\nautoplay=false\n").as_bytes())?;
    writer.check()?;
    Ok(count)
}

pub(super) fn command(args: &[OsString]) -> Option<Result<(), String>> {
    if let Some(result) = session::command(args) {
        return Some(result);
    }
    let name = args.first()?.to_str()?;
    if !matches!(
        name,
        "--preview-legacy-music"
            | "--export-legacy-music"
            | "--preview-music-transfer"
            | "--import-music-transfer"
            | "--list-music-trash"
            | "--restore-music-trash"
            | "--export-music-playlist"
    ) {
        return None;
    }
    Some((|| {
        let text = |at: usize| {
            args.get(at)
                .and_then(|arg| arg.to_str())
                .ok_or("Не хватает аргументов музыкального переноса.")
        };
        match name {
            "--preview-legacy-music" if args.len() == 3 => {
                let roots = Roots::new(PathBuf::from(&args[1]), PathBuf::from(&args[2]), Overrides::default())?;
                report(&capture(&roots)?.manifest, false)?;
            }
            "--export-legacy-music" if args.len() == 5 => {
                let roots = Roots::new(PathBuf::from(&args[1]), PathBuf::from(&args[2]), Overrides::default())?;
                report(&export(&roots, text(3)?, Path::new(&args[4]))?, true)?;
            }
            "--preview-music-transfer" if args.len() == 2 => { report(&preview(Path::new(&args[1]))?, false)?; }
            "--import-music-transfer" if args.len() == 4 => { report(&import(Path::new(&args[1]), text(2)?, Path::new(&args[3]))?, true)?; }
            "--list-music-trash" if args.len() == 2 => {
                let (snapshot, fingerprint) = working_snapshot(Path::new(&args[1]), None)?;
                println!("music_origin_sha256={fingerprint}\ntrash={}\npending_queue={}\nautoplay=false", snapshot.rows.len(), snapshot.pending.len());
                for row in &snapshot.rows { println!("entry={};status={:?}", row.id, row.status); }
            }
            "--restore-music-trash" if args.len() >= 4 && args.len() <= 10_003 => {
                let (snapshot, _) = working_snapshot(Path::new(&args[1]), Some(text(2)?))?;
                let ids = args[3..].iter().map(|arg| arg.to_str().map(String::from).ok_or(BAD)).collect::<Result<Vec<_>, _>>()?;
                let outcome = snapshot.restore(&ids, &STOP)?.apply(&STOP)?;
                println!("restored={}\nexisting={}\nactive={}\nautoplay=false", outcome.added, outcome.existing, outcome.library.songs().len());
                if let Some(warning) = outcome.warning { return Err(warning); }
            }
            "--export-music-playlist" if args.len() == 4 => {
                println!("exported_scores={}\nautoplay=false", recover(Path::new(&args[1]), text(2)?, Path::new(&args[3]))?);
            }
            _ => return Err("Музыкальный перенос: --preview-legacy-music <App> <Local>; --export-legacy-music <App> <Local> <SHA preview> <новый комплект>; --preview-music-transfer <комплект>; --import-music-transfer <комплект> <SHA preview> <новый LocalAppData>; --list-music-trash <LocalAppData>; --restore-music-trash <LocalAppData> <SHA origin> <ID...>; --export-music-playlist <комплект> <SHA preview> <новая папка>. Настройки и активация не входят в этот маршрут.".into()),
        }
        Ok(())
    })())
}
