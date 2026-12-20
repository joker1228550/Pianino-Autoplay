//! Local signed model packages. Every install/repair creates a new generation;
//! an existing model or a running recognition job is never overwritten.
use super::{destination::Directory, probe, publication};
use crate::{State, checked_path, state, verify};
use pianino_midi::project_file::{sha256, sha256_reader};
use pianino_neon::model_package::{self as package, Entry, Package};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    sync::atomic::AtomicBool,
};

type Result<T> = std::result::Result<T, String>;
const BAD: &str = "Состав или содержимое пакета моделей изменились. Проверьте пакет заново.";
const CANCELLED: &str =
    "Установка моделей отменена. Прежняя версия сохранена; неполная новая папка не используется.";
const INSTALLATION: &str = "models.installation";

struct Plan {
    entries: Vec<Entry>,
    metadata: Vec<(String, Vec<u8>)>,
    ready: Vec<u8>,
}

impl Plan {
    fn from_package(package: &Package) -> Self {
        let metadata: Vec<(String, Vec<u8>)> = package
            .metadata()
            .into_iter()
            .map(|(name, bytes)| (name.into(), bytes.to_vec()))
            .collect();
        let mut entries = package.manifest().entries().to_vec();
        entries.extend(metadata.iter().map(|(name, raw)| Entry {
            name: name.clone(),
            bytes: raw.len() as u64,
            sha256: package::hex(&sha256(raw)),
        }));
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Self {
            entries,
            metadata,
            ready: package.ready(),
        }
    }

    fn bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.bytes).sum()
    }
}

fn read_small(root: &Path, name: &str, limit: u64) -> Result<Vec<u8>> {
    verify::read_stable_limited(&probe(root.join(name), "model-package"), limit)
        .map_err(str::to_owned)
}

fn envelope(root: &Path) -> Result<(Package, Directory)> {
    let guard = Directory::acquire(root)?;
    let raw = read_small(root, package::MANIFEST_FILE, package::MANIFEST_LIMIT as u64)?;
    let public = read_small(root, package::PUBLIC_FILE, 384)?;
    let signature = read_small(root, package::SIGNATURE_FILE, 384)?;
    let package = Package::authenticate(&raw, &public, &signature)?;
    guard.check()?;
    Ok((package, guard))
}

fn cancelled(path: Option<&Path>) -> Result<()> {
    match path.map(state) {
        None | Some(State::Missing) => Ok(()),
        Some(State::File(0..=128)) => Err(CANCELLED.into()),
        _ => Err("Недоступен контроль отмены установки моделей.".into()),
    }
}

fn open_file(path: &Path, bytes: u64) -> Result<File> {
    if state(path) != State::File(bytes) {
        return Err(BAD.into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x0020_0000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000 | 0x800);
    }
    let file = options.open(path).map_err(|_| BAD)?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() == bytes)
        || !verify::same_open_path(&file, &fs::canonicalize(path).map_err(|_| BAD)?)
    {
        return Err(BAD.into());
    }
    Ok(file)
}

/// Validate exact membership before reading content. Keep every payload
/// directory leased until readback/publication, including Windows junctions.
fn inventory(root: &Path, plan: &Plan, installed: bool) -> Result<Vec<Directory>> {
    let mut directories = BTreeMap::<String, BTreeSet<String>>::new();
    directories.insert(String::new(), BTreeSet::new());
    for entry in &plan.entries {
        if let Some((dir, name)) = entry.name.split_once('/') {
            if name.contains('/') || dir.is_empty() || name.is_empty() {
                return Err(BAD.into());
            }
            directories.get_mut("").unwrap().insert(dir.into());
            directories
                .entry(dir.into())
                .or_default()
                .insert(name.into());
        } else {
            directories.get_mut("").unwrap().insert(entry.name.clone());
        }
    }
    let journal = installed || state(&root.join(INSTALLATION)) != State::Missing;
    if installed {
        directories
            .get_mut("")
            .unwrap()
            .insert(package::READY_FILE.into());
    }
    if journal {
        directories.get_mut("").unwrap().insert(INSTALLATION.into());
    }
    let mut guards = Vec::new();
    for (relative, expected) in directories {
        let folder = root.join(relative);
        let guard = Directory::acquire(&folder)?;
        let actual = fs::read_dir(&folder)
            .map_err(|_| BAD)?
            .map(|e| {
                e.map_err(|_| BAD)?
                    .file_name()
                    .into_string()
                    .map_err(|_| BAD)
            })
            .collect::<std::result::Result<BTreeSet<_>, _>>()?;
        if actual != expected {
            return Err(BAD.into());
        }
        guards.push(guard);
    }
    if (installed && read_small(root, package::READY_FILE, 1024)? != plan.ready)
        || (journal && read_small(root, INSTALLATION, 1024)? != plan.ready)
    {
        return Err(BAD.into());
    }
    Ok(guards)
}

type Progress<'a> = dyn FnMut(&str, u64, u64) -> Result<()> + 'a;

struct CopyReader<'a, 'b> {
    input: &'a mut File,
    output: Option<&'a mut File>,
    progress: &'a mut Progress<'b>,
    phase: &'a str,
    count: &'a mut u64,
    total: u64,
}

impl Read for CopyReader<'_, '_> {
    fn read(&mut self, data: &mut [u8]) -> std::io::Result<usize> {
        (self.progress)(self.phase, *self.count, self.total).map_err(std::io::Error::other)?;
        let n = self.input.read(data)?;
        if let Some(output) = &mut self.output {
            output.write_all(&data[..n])?;
        }
        *self.count += n as u64;
        (self.progress)(self.phase, *self.count, self.total).map_err(std::io::Error::other)?;
        Ok(n)
    }
}

fn transfer(
    root: &Path,
    destination: Option<&Path>,
    plan: &Plan,
    phase: &str,
    progress: &mut Progress<'_>,
) -> Result<()> {
    let mut total_read = 0;
    let cancel = AtomicBool::new(false);
    for entry in &plan.entries {
        let path = root.join(&entry.name);
        let mut input = open_file(&path, entry.bytes)?;
        let mut output = destination
            .map(|to| {
                OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(to.join(&entry.name))
                    .map_err(|_| BAD)
            })
            .transpose()?;
        let previous = total_read;
        let source = CopyReader {
            input: &mut input,
            output: output.as_mut(),
            progress,
            phase,
            count: &mut total_read,
            total: plan.bytes(),
        };
        let digest =
            sha256_reader(source.take(entry.bytes + 1), &cancel).map_err(|e| e.to_string())?;
        if total_read - previous != entry.bytes
            || package::hex(&digest) != entry.sha256
            || state(&path) != State::File(entry.bytes)
            || !verify::same_open_path(&input, &fs::canonicalize(&path).map_err(|_| BAD)?)
        {
            return Err(format!("{BAD} Файл: {}", entry.name));
        }
        if let Some(output) = output {
            output.sync_all().map_err(|_| BAD)?;
        }
    }
    Ok(())
}

fn check_guards(guards: &[Directory]) -> Result<()> {
    for guard in guards {
        guard.check()?;
    }
    Ok(())
}

fn inspect_payload(
    root: &Path,
    plan: &Plan,
    installed: bool,
    progress: &mut Progress<'_>,
) -> Result<()> {
    let guards = inventory(root, plan, installed)?;
    transfer(root, None, plan, "verify", progress)?;
    check_guards(&guards)
}

fn create(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|_| BAD)?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|_| BAD)?;
    Ok(())
}

fn stage(
    source: &Path,
    destination: &Path,
    plan: &Plan,
    progress: &mut Progress<'_>,
) -> Result<()> {
    let installed = state(&source.join(package::READY_FILE)) != State::Missing;
    let source_guards = inventory(source, plan, installed)?;
    transfer(source, None, plan, "verify-source", progress)?;
    check_guards(&source_guards)?;
    let (parent, output) = create_generation(source, destination, plan, progress)?;
    transfer(source, Some(destination), plan, "copy", progress)?;
    check_guards(&source_guards)?;
    finish_generation(destination, plan, &parent, &output, progress)
}

fn create_generation(
    source: &Path,
    destination: &Path,
    plan: &Plan,
    progress: &mut Progress<'_>,
) -> Result<(Directory, Directory)> {
    if state(destination) != State::Missing
        || destination.starts_with(source)
        || source.starts_with(destination)
    {
        return Err("Для установки или восстановления выберите новую отдельную папку. Прежняя версия не заменяется.".into());
    }
    let parent = Directory::acquire(destination.parent().ok_or(BAD)?)?;
    progress("before-create", 0, plan.bytes())?;
    parent.check()?;
    fs::create_dir(destination).map_err(|_| BAD)?;
    let output = Directory::acquire(destination)?;
    create(&destination.join(INSTALLATION), &plan.ready)?;
    for dir in plan
        .entries
        .iter()
        .filter_map(|e| e.name.split_once('/').map(|(d, _)| d))
        .collect::<BTreeSet<_>>()
    {
        fs::create_dir(destination.join(dir)).map_err(|_| BAD)?;
    }
    Ok((parent, output))
}

fn finish_generation(
    destination: &Path,
    plan: &Plan,
    parent: &Directory,
    output: &Directory,
    progress: &mut Progress<'_>,
) -> Result<()> {
    parent.check()?;
    output.check()?;
    // Verify every output byte from disk before the only readiness marker.
    transfer(destination, None, plan, "verify-installed", progress)?;
    for (name, raw) in &plan.metadata {
        if read_small(destination, name, package::MANIFEST_LIMIT as u64)? != *raw {
            return Err(BAD.into());
        }
    }
    let staged_guards = inventory(destination, plan, false)?;
    check_guards(&staged_guards)?;
    progress("before-ready", plan.bytes(), plan.bytes())?;
    publication::ready(output, destination, package::READY_FILE, &plan.ready)?;
    inventory(destination, plan, true)?;
    output.check()?;
    parent.check()?;
    Ok(())
}

fn archive_source(source: &Path) -> Result<(package::Archive, Directory, File)> {
    let State::File(bytes @ 1..=package::ARCHIVE_LIMIT) = state(source) else {
        return Err("Выберите обычный подписанный ZIP моделей размером не более 130 МиБ.".into());
    };
    let parent = Directory::acquire(source.parent().ok_or(BAD)?)?;
    let pin = open_file(source, bytes)?;
    let raw = verify::read_stable_limited(
        &probe(source.to_owned(), "model-zip"),
        package::ARCHIVE_LIMIT,
    )
    .map_err(str::to_owned)?;
    let archive = package::Archive::authenticate(&raw)?;
    parent.check()?;
    if state(source) != State::File(bytes)
        || !verify::same_open_path(&pin, &fs::canonicalize(source).map_err(|_| BAD)?)
    {
        return Err(BAD.into());
    }
    Ok((archive, parent, pin))
}

fn stage_archive(
    source: &Path,
    destination: &Path,
    plan: &Plan,
    files: &BTreeMap<String, Vec<u8>>,
    progress: &mut Progress<'_>,
) -> Result<()> {
    if files.len() != plan.entries.len() {
        return Err(BAD.into());
    }
    let mut verified = 0;
    for entry in &plan.entries {
        let bytes = files.get(&entry.name).ok_or(BAD)?;
        progress("verify-source", verified, plan.bytes())?;
        if bytes.len() as u64 != entry.bytes || package::hex(&sha256(bytes)) != entry.sha256 {
            return Err(BAD.into());
        }
        verified += entry.bytes;
        progress("verify-source", verified, plan.bytes())?;
    }
    let (parent, output) = create_generation(source, destination, plan, progress)?;
    let mut copied = 0;
    for entry in &plan.entries {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(destination.join(&entry.name))
            .map_err(|_| BAD)?;
        for block in files[&entry.name].chunks(64 * 1024) {
            progress("copy", copied, plan.bytes())?;
            file.write_all(block).map_err(|_| BAD)?;
            copied += block.len() as u64;
            progress("copy", copied, plan.bytes())?;
        }
        file.sync_all().map_err(|_| BAD)?;
    }
    finish_generation(destination, plan, &parent, &output, progress)
}

fn archive_report(archive: &package::Archive, source: &Path) {
    let package = archive.package();
    println!(
        "status=model-archive-verified\nengine={}\nsequence={}\nmanifest={}\nfiles={}\nbytes={}\narchive.path={}\narchive.sha256={}\nactivation=none",
        package.manifest().engine().name(),
        package.manifest().sequence(),
        package.digest(),
        package.manifest().entries().len(),
        package.manifest().total_bytes(),
        source.display(),
        archive.digest(),
    );
}

fn zip_command(name: &str, args: &[OsString]) -> Result<()> {
    let repair = name == "--models-zip-repair";
    let offset = usize::from(repair);
    let plan_only = name == "--models-zip-plan";
    if args.len() != if plan_only { 2 } else { 6 + offset } {
        return Err("Использование: --models-zip-plan <ZIP>; --models-zip-install <ZIP> <новая папка> <SHA-256 manifest> <SHA-256 ZIP> <файл отмены>; --models-zip-repair <прежняя установка> <ZIP> <новая папка> <SHA-256 manifest> <SHA-256 ZIP> <файл отмены>.".into());
    }
    let source = checked_path(Path::new(&args[1 + offset]))?;
    let cancel = if plan_only {
        None
    } else {
        Some(checked_path(Path::new(&args[5 + offset]))?)
    };
    cancelled(cancel.as_deref())?;
    let (archive, guard, _pin) = archive_source(&source)?;
    if plan_only {
        archive_report(&archive, &source);
        return Ok(());
    }
    if args[3 + offset].to_str() != Some(archive.package().digest().as_str())
        || args[4 + offset].to_str() != Some(archive.digest())
    {
        return Err("Выбранный ZIP или план моделей изменился. Проверьте пакет ещё раз.".into());
    }
    let destination = checked_path(Path::new(&args[2 + offset]))?;
    let cancel = cancel.unwrap();
    if cancel == source || cancel.starts_with(&destination) || destination.starts_with(&cancel) {
        return Err("Файл отмены должен находиться вне ZIP и новой установки.".into());
    }
    let previous = if repair {
        let old = checked_path(Path::new(&args[1]))?;
        let (older, pin) = envelope(&old)?;
        if !older.accepts_repair(archive.package())
            || read_small(&old, package::READY_FILE, 1024)? != older.ready()
            || read_small(&old, INSTALLATION, 1024)? != older.ready()
            || destination.starts_with(&old)
            || old.starts_with(&destination)
        {
            return Err("Для восстановления нужен тот же издатель и движок, не более старая версия и новая папка.".into());
        }
        Some(pin)
    } else {
        None
    };
    let plan = Plan::from_package(archive.package());
    let mut last = (String::new(), 0u64);
    stage_archive(
        &source,
        &destination,
        &plan,
        archive.files(),
        &mut |phase, bytes, total| {
            cancelled(Some(&cancel))?;
            guard.check()?;
            if last.0 != phase || bytes.saturating_sub(last.1) >= 1024 * 1024 || bytes == total {
                println!("progress={phase};{bytes};{total}");
                last = (phase.into(), bytes);
            }
            Ok(())
        },
    )?;
    if let Some(pin) = previous {
        pin.check()?;
    }
    guard.check()?;
    report(archive.package(), &destination, "model-installed-verified");
    Ok(())
}

fn report(package: &Package, root: &Path, status: &str) {
    println!(
        "status={status}\nengine={}\nsequence={}\nmanifest={}\nfiles={}\nbytes={}\nmodel.path={}\nactivation=none",
        package.manifest().engine().name(),
        package.manifest().sequence(),
        package.digest(),
        package.manifest().entries().len(),
        package.manifest().total_bytes(),
        root.join(package.manifest().engine().model_path())
            .display()
    );
}

pub(super) fn command(args: &[OsString]) -> Option<Result<()>> {
    let name = args.first()?.to_str()?;
    if matches!(
        name,
        "--models-zip-plan" | "--models-zip-install" | "--models-zip-repair"
    ) {
        return Some(zip_command(name, args));
    }
    if !matches!(
        name,
        "--models-plan" | "--models-check" | "--models-install" | "--models-repair"
    ) {
        return None;
    }
    Some((|| {
        let expected_count = match name {
            "--models-plan" | "--models-check" => 2,
            "--models-install" => 5,
            _ => 6,
        };
        if args.len() != expected_count {
            return Err("Использование: --models-plan/--models-check <пакет>; --models-install <пакет> <новая папка> <SHA-256 плана> <файл отмены>; --models-repair <прежняя установка> <пакет> <новая папка> <SHA-256 плана> <файл отмены>.".into());
        }
        let repair = name == "--models-repair";
        let offset = usize::from(repair);
        let source = checked_path(Path::new(&args[1 + offset]))?;
        let (package, source_guard) = envelope(&source)?;
        let plan = Plan::from_package(&package);
        if expected_count == 2 {
            let installed = name == "--models-check"
                || state(&source.join(package::READY_FILE)) != State::Missing;
            inspect_payload(&source, &plan, installed, &mut |_, _, _| Ok(()))?;
            source_guard.check()?;
            report(
                &package,
                &source,
                if installed {
                    "model-installed-verified"
                } else {
                    "model-package-verified"
                },
            );
            return Ok(());
        }
        if args[3 + offset].to_str() != Some(package.digest().as_str()) {
            return Err("План моделей изменился. Проверьте выбранный пакет ещё раз.".into());
        }
        let destination = checked_path(Path::new(&args[2 + offset]))?;
        let cancel = checked_path(Path::new(&args[4 + offset]))?;
        if cancel.starts_with(&source)
            || cancel.starts_with(&destination)
            || destination.starts_with(&cancel)
        {
            return Err("Файл отмены должен находиться вне пакета и новой установки.".into());
        }
        let previous = if repair {
            let old = checked_path(Path::new(&args[1]))?;
            let (older, guard) = envelope(&old)?;
            if !older.accepts_repair(&package)
                || read_small(&old, package::READY_FILE, 1024)? != older.ready()
                || read_small(&old, INSTALLATION, 1024)? != older.ready()
                || destination.starts_with(&old)
                || old.starts_with(&destination)
            {
                return Err("Восстановление требует той же модели, издателя и не более старой версии; выбирается новая отдельная папка.".into());
            }
            Some(guard)
        } else {
            None
        };
        let mut last = (String::new(), 0u64);
        stage(&source, &destination, &plan, &mut |phase, bytes, total| {
            cancelled(Some(&cancel))?;
            if last.0 != phase || bytes.saturating_sub(last.1) >= 1024 * 1024 || bytes == total {
                println!("progress={phase};{bytes};{total}");
                last = (phase.into(), bytes);
            }
            Ok(())
        })?;
        if let Some(guard) = previous {
            guard.check()?;
        }
        report(&package, &destination, "model-installed-verified");
        Ok(())
    })())
}

#[cfg(test)]
#[path = "models/tests.rs"]
mod tests;
