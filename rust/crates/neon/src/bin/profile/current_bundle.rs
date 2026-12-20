//! Explicit current-collection producer/importer. Publication owns a new
//! directory only; the active library, profile and software never change.
use super::{
    destination::{Directory, Files},
    probe, publication,
};
use crate::{State, bundle, checked_path, current_bundle as contract, state, verify};
use contract::{
    ARCHIVE_NAME, FilePin, MANIFEST_NAME, MAX_ARCHIVE, MAX_MANIFEST, Manifest, Pin, Summary,
    delivery::{DELIVERY_NAME, Delivery, Kind, MAX_SOFTWARE, RESOURCE_DIRECTORY, SOFTWARE_NAME},
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "current_bundle/initial.rs"]
mod initial;
#[path = "current_bundle/native_full.rs"]
mod native_full;
#[cfg(test)]
#[path = "current_bundle/personal_tests.rs"]
mod personal_tests;
#[cfg(test)]
#[path = "current_bundle/tests.rs"]
mod tests;

const BAD: &str = "Не удалось проверить полный комплект и его обязательные файлы.";
const UNCONFIGURED: &str = "В этой сборке актуальный комплект не закреплён. Нужна поставка Full с подтверждённым комплектом.";
const DESTINATION: &str =
    "Выберите новое имя папки вне исходной поставки. Существующая папка не заменяется.";

fn read(path: &Path, maximum: usize) -> Result<Vec<u8>, String> {
    let item = probe(checked_path(path)?, "current-bundle");
    if !matches!(item.state, State::File(bytes) if bytes > 0 && bytes <= maximum as u64) {
        return Err(BAD.into());
    }
    verify::read_stable_limited(&item, maximum as u64).map_err(String::from)
}

fn members(path: &Path, names: &[(&str, bool)]) -> Result<(), String> {
    let mut expected: BTreeSet<_> = names.iter().map(|(name, _)| *name).collect();
    for entry in fs::read_dir(path).map_err(|_| BAD)? {
        let entry = entry.map_err(|_| BAD)?;
        let name = entry.file_name();
        let name = name.to_str().ok_or(BAD)?;
        if !expected.remove(name) {
            return Err(BAD.into());
        }
        let directory = names
            .iter()
            .find(|(wanted, _)| *wanted == name)
            .ok_or(BAD)?
            .1;
        if if directory {
            state(&entry.path()) != State::Directory
        } else {
            !matches!(state(&entry.path()), State::File(_))
        } {
            return Err(BAD.into());
        }
    }
    if !expected.is_empty() {
        return Err(BAD.into());
    }
    Ok(())
}

fn pin(build: &Path) -> Result<Pin, String> {
    contract::package_pin(&read(build, 64 * 1024)?)?.ok_or_else(|| UNCONFIGURED.into())
}

struct Current {
    manifest: Vec<u8>,
    archive: Vec<u8>,
    summary: Summary,
    guards: Vec<Directory>,
}

fn full(source: &Path, expected: Pin) -> Result<Current, String> {
    let source = checked_path(source)?;
    let resources = source.join("resources");
    let folder = source.join(RESOURCE_DIRECTORY);
    let guards = vec![
        Directory::acquire(&source)?,
        Directory::acquire(&resources)?,
        Directory::acquire(&folder)?,
    ];
    members(&resources, &[("current-bundle", true)])?;
    members(&folder, &[(MANIFEST_NAME, false), (ARCHIVE_NAME, false)])?;
    let manifest = read(&folder.join(MANIFEST_NAME), MAX_MANIFEST)?;
    let archive = read(&folder.join(ARCHIVE_NAME), MAX_ARCHIVE)?;
    let summary = contract::verify(&manifest, &archive, expected)?;
    if state(&source.join(native_full::SELECTOR)) == State::Missing {
        members(
            &source,
            &[
                (DELIVERY_NAME, false),
                (SOFTWARE_NAME, false),
                ("resources", true),
            ],
        )?;
        let delivery = Delivery::parse(&read(&source.join(DELIVERY_NAME), 4_096)?)?;
        if delivery.kind != Kind::Full || delivery.current != Some(expected) {
            return Err(BAD.into());
        }
        // The legacy data-only delivery retains its exact original contract.
        let software = read(&source.join(SOFTWARE_NAME), MAX_SOFTWARE)?;
        if FilePin::of(&software) != delivery.software {
            return Err(BAD.into());
        }
    } else {
        native_full::verify(&source, expected, &summary, &manifest, &archive)?;
    }
    for guard in &guards {
        guard.check()?;
    }
    Ok(Current {
        manifest,
        archive,
        summary,
        guards,
    })
}

fn stage_handle(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Retain identity across the final rename. The separate Directory
        // guard denies rename while files are being written or cleaned up.
        options.share_mode(7).custom_flags(0x02200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x10000 | 0x20000);
    }
    let file = options.open(path).map_err(|_| BAD)?;
    let info = file.metadata().map_err(|_| BAD)?;
    if !info.is_dir() || crate::redirected(&info) {
        return Err(BAD.into());
    }
    Ok(file)
}

/// Cleanup is limited to this still-identical directory and its exact known
/// files. No recursive deletion, foreign contents or published target removal.
struct Stage<'a> {
    path: PathBuf,
    canonical: PathBuf,
    identity: File,
    parent: &'a Directory,
    files: Files,
    names: Vec<&'static str>,
    armed: bool,
}

impl<'a> Stage<'a> {
    fn new(path: PathBuf, parent: &'a Directory) -> Result<Self, String> {
        fs::create_dir(&path).map_err(|_| BAD)?;
        let guard = Directory::acquire(&path)?;
        let identity = stage_handle(&path)?;
        let canonical = fs::canonicalize(&path).map_err(|_| BAD)?;
        parent.check()?;
        guard.check()?;
        Ok(Self {
            path,
            canonical,
            identity,
            parent,
            files: Files::default(),
            names: Vec::new(),
            armed: true,
        })
    }

    fn owned(&self) -> Result<Directory, String> {
        self.parent.check()?;
        let guard = Directory::acquire(&self.path)?;
        let current = stage_handle(&self.path)?;
        if !verify::same_identity(&self.identity, &current)
            || !verify::same_open_path(&self.identity, &self.canonical)
        {
            return Err(BAD.into());
        }
        Ok(guard)
    }

    fn cleanup(&mut self) -> Result<(), String> {
        if !self.armed {
            return Ok(());
        }
        let guard = self.owned()?;
        self.files.confirm(&guard, false, false)?;
        for name in &self.names {
            guard.check()?;
            self.parent.check()?;
            fs::remove_file(self.path.join(name)).map_err(|_| BAD)?;
        }
        guard.check()?;
        self.parent.check()?;
        drop(guard);
        if !verify::same_open_path(&self.identity, &self.canonical)
            || !verify::same_identity(&self.identity, &stage_handle(&self.path)?)
        {
            return Err(BAD.into());
        }
        fs::remove_dir(&self.path).map_err(|_| BAD)?;
        self.armed = false;
        Ok(())
    }
}

impl Drop for Stage<'_> {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

fn publish(target: &Path, manifest: &[u8], archive: &[u8]) -> Result<(), String> {
    publish_observed(target, manifest, archive, |_, _| Ok(()))
}

// Only tests supply a boundary observer. There is no environment variable or
// production command that can inject a fault or bypass content validation.
fn publish_observed(
    target: &Path,
    manifest: &[u8],
    archive: &[u8],
    mut after_file: impl FnMut(&Path, usize) -> Result<(), String>,
) -> Result<(), String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let target = checked_path(target)?;
    let parent_path = target.parent().ok_or(DESTINATION)?;
    let parent = Directory::acquire(parent_path)?;
    if state(&target) != State::Missing {
        return Err(DESTINATION.into());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| BAD)?
        .as_nanos();
    let path = parent_path.join(format!(
        ".pianino-current-{}-{now:x}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut stage = Stage::new(path, &parent)?;
    let result = (|| {
        let output = stage.owned()?;
        for (index, (name, bytes)) in [(MANIFEST_NAME, manifest), (ARCHIVE_NAME, archive)]
            .into_iter()
            .enumerate()
        {
            output.check()?;
            parent.check()?;
            bundle::create(&stage.path.join(name), bytes)?;
            stage.files.record(name, bytes)?;
            stage.names.push(name);
            after_file(&stage.path, index)?;
        }
        stage.files.confirm(&output, false, false)?;
        publication::sync_dir(&stage.path)?;
        drop(output);
        parent.check()?;
        publication::move_new(&stage.path, &target)?;
        // The complete public target is never a cleanup candidate, even if
        // a later directory sync or final readback fails.
        stage.armed = false;
        publication::sync_dir(parent_path)?;
        let output = Directory::acquire(&target)?;
        stage.files.confirm(&output, false, false)?;
        parent.check()?;
        Ok(())
    })();
    if let Err(reason) = result {
        if stage.cleanup().is_err() {
            return Err(format!(
                "{reason} Изменённую или недоступную временную папку не удаляли."
            ));
        }
        return Err(reason);
    }
    Ok(())
}

fn prepare(source: &Path, target: &Path) -> Result<(Pin, Summary), String> {
    let original = read(source, MAX_ARCHIVE)?;
    let mut files = bundle::zip::read(&original)?;
    let (canonical, notice) =
        contract::normalize::canonical_index(files.get("library.json").ok_or(BAD)?)?;
    let archive = if notice.is_some() {
        files.insert("library.json".into(), canonical);
        bundle::zip::write(&files)?
    } else {
        original.clone()
    };
    let document = bundle::manifest::parse(files.get("library.json").ok_or(BAD)?)?;
    let manifest = Manifest::from_files(&archive, &files, document.tracks.len())?.encode()?;
    let expected = Pin {
        version: contract::Version::Library,
        manifest: FilePin::of(&manifest),
    };
    let summary = contract::verify(&manifest, &archive, expected)?;
    publish(target, &manifest, &archive)?;
    if let Some(notice) = notice {
        notice.report(&original);
    }
    Ok((expected, summary))
}

fn prepare_personal(source: &Path, target: &Path) -> Result<(Pin, Summary), String> {
    let source = checked_path(source)?;
    let guard = Directory::acquire(&source)?;
    let mut proof = crate::catalog_destination::files::ReadSet::default();
    let (package, mut files) = crate::music_transfer::read(&source, None, &mut proof)?;
    files.insert(crate::music_transfer::MANIFEST.into(), package.encode()?);
    let archive = bundle::zip::write_music_transfer(&files)?;
    let manifest = contract::personal::Manifest::from_files(&archive, &files)?.encode()?;
    let expected = Pin {
        version: contract::Version::Music,
        manifest: FilePin::of(&manifest),
    };
    let summary = contract::verify(&manifest, &archive, expected)?;
    let target = checked_path(target)?;
    let parent = fs::canonicalize(target.parent().ok_or(DESTINATION)?).map_err(|_| DESTINATION)?;
    if parent.starts_with(fs::canonicalize(&source).map_err(|_| BAD)?) {
        return Err(DESTINATION.into());
    }
    proof.verify().map_err(|_| BAD)?;
    guard.check()?;
    publish(&target, &manifest, &archive)?;
    Ok((expected, summary))
}

fn import(
    build: &Path,
    source: &Path,
    target: &Path,
    preview: &str,
) -> Result<(Pin, Summary), String> {
    let expected = pin(build)?;
    if contract::hex(&expected.manifest.sha256) != preview {
        return Err("Поставка изменилась после просмотра. Проверьте комплект ещё раз.".into());
    }
    let current = full(source, expected)?;
    let target = checked_path(target)?;
    let parent = fs::canonicalize(target.parent().ok_or(DESTINATION)?).map_err(|_| DESTINATION)?;
    let original = fs::canonicalize(source).map_err(|_| BAD)?;
    if parent.starts_with(&original) {
        return Err(DESTINATION.into());
    }
    // Recheck the package-owned expectation at the publication boundary.
    if pin(build)? != expected {
        return Err(BAD.into());
    }
    for guard in &current.guards {
        guard.check()?;
    }
    publish(&target, &current.manifest, &current.archive)?;
    Ok((expected, current.summary))
}

fn report(expected: Pin, summary: &Summary, published: bool) {
    let version = if summary.personal.is_some() {
        "PNCURRENT2"
    } else {
        "PNCURRENT1"
    };
    println!("{version}");
    println!(
        "manifest_sha256={}",
        contract::hex(&expected.manifest.sha256)
    );
    println!("archive_sha256={}", contract::hex(&summary.archive_sha256));
    println!("tracks={}", summary.tracks);
    println!("originals={}", summary.originals);
    println!("covers={}", summary.covers);
    if let Some(personal) = &summary.personal {
        println!("trash={}", personal.trash);
        println!("optional_auto_missing={}", personal.missing_automatic);
        println!("metadata_files={}", personal.metadata_files);
        println!(
            "package_manifest_sha256={}",
            contract::hex(&personal.manifest_sha256)
        );
    }
    println!("bytes={}", summary.bytes);
    println!("published={published}");
    println!("END {version}");
}

pub(super) fn command(args: &[OsString]) -> Option<Result<(), String>> {
    let command = args.first()?.to_str()?;
    if !matches!(
        command,
        "--prepare-current-bundle"
            | "--prepare-personal-current-bundle"
            | "--verify-current-bundle"
            | "--preview-current-bundle"
            | "--import-current-bundle"
            | "--install-initial-library"
    ) {
        return None;
    }
    Some((|| {
        if command == "--prepare-personal-current-bundle" {
            let [_, source, target] = args else {
                return Err("--prepare-personal-current-bundle <готовый музыкальный комплект> <новая папка>".into());
            };
            let (expected, summary) = prepare_personal(Path::new(source), Path::new(target))?;
            report(expected, &summary, true);
            return Ok(());
        }
        if command == "--prepare-current-bundle" {
            let [_, source, target] = args else {
                return Err("--prepare-current-bundle <полный library ZIP> <новая папка>".into());
            };
            let (expected, summary) = prepare(Path::new(source), Path::new(target))?;
            report(expected, &summary, true);
            return Ok(());
        }
        if command == "--verify-current-bundle" {
            let [_, build, manifest, archive] = args else {
                return Err("--verify-current-bundle <build.json> <manifest> <archive>".into());
            };
            let expected = pin(Path::new(build))?;
            let summary = contract::verify(
                &read(Path::new(manifest), MAX_MANIFEST)?,
                &read(Path::new(archive), MAX_ARCHIVE)?,
                expected,
            )?;
            report(expected, &summary, false);
            return Ok(());
        }
        let build = std::env::current_exe()
            .map_err(|_| BAD)?
            .parent()
            .ok_or(BAD)?
            .join("build.json");
        if command == "--install-initial-library" {
            let [_, resources, target, preview] = args else {
                return Err(
                    "--install-initial-library <ресурсы Full> <новая Music> <идентичность плана>"
                        .into(),
                );
            };
            let (expected, summary) = initial::install(
                &build,
                Path::new(resources),
                Path::new(target),
                preview.to_str().ok_or(BAD)?,
            )?;
            report(expected, &summary, true);
            return Ok(());
        }
        if command == "--preview-current-bundle" {
            let [_, source] = args else {
                return Err("--preview-current-bundle <папка Full>".into());
            };
            let expected = pin(&build)?;
            let current = full(Path::new(source), expected)?;
            report(expected, &current.summary, false);
        } else {
            let [_, source, target, preview] = args else {
                return Err(
                    "--import-current-bundle <папка Full> <новая папка> <идентичность preview>"
                        .into(),
                );
            };
            let (expected, summary) = import(
                &build,
                Path::new(source),
                Path::new(target),
                preview.to_str().ok_or(BAD)?,
            )?;
            report(expected, &summary, true);
        }
        Ok(())
    })())
}
