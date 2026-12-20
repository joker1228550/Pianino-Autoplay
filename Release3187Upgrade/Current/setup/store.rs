use super::{
    archive::{self, bad},
    model::{self, Action, Identity, Snapshot},
};
use crate::{deployment, journal, process, signed, trial};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, File},
    io::{self, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Sender,
    },
    time::Duration,
};

pub const LAUNCHER: &str = "Pianino_Studio_Setup.exe";
const INTENT: &str = "setup.intent";
const COMMIT: &str = "setup.identity";
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(provider: usize, data: *mut u8, length: u32, flags: u32) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileW(existing: *const u16, destination: *const u16) -> i32;
    fn CompareStringOrdinal(
        a: *const u16,
        a_len: i32,
        b: *const u16,
        b_len: i32,
        ignore_case: i32,
    ) -> i32;
}

pub(super) fn publish(source: &Path, target: &Path) -> io::Result<()> {
    let source: Vec<u16> = source.as_os_str().encode_wide().chain([0]).collect();
    let target: Vec<u16> = target.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: live NUL-terminated absolute paths. MoveFileW has no replacing
    // flag: a concurrently created destination must survive unchanged.
    if unsafe { MoveFileW(source.as_ptr(), target.as_ptr()) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(super) fn nonce() -> io::Result<u128> {
    let mut bytes = [0_u8; 16];
    // SAFETY: the system-preferred RNG fills exactly the local nonce buffer.
    let status = unsafe { BCryptGenRandom(0, bytes.as_mut_ptr(), 16, 2) };
    let value = u128::from_le_bytes(bytes);
    if status < 0 || value == 0 {
        return Err(bad("Не удалось создать идентификатор запуска."));
    }
    Ok(value)
}

pub struct Plan {
    pub root: PathBuf,
    pub profile: PathBuf,
    pub package: Arc<archive::Package>,
    pub before: Snapshot,
    pub action: Action,
    // Declared after Package: its deny-delete pins release before stage cleanup.
    pub(super) download: Option<super::download::Stage>,
}

pub enum Event {
    Text(String),
    DownloadWorker(u32),
    DownloadPartial(super::download::Partial, String),
    Planned(Result<Plan, String>),
    Refreshed(Result<(String, Snapshot, Option<PathBuf>, Option<PathBuf>), String>),
    Finished(Result<String, String>),
}

fn send(events: &Sender<Event>, text: impl Into<String>) {
    let _ = events.send(Event::Text(text.into()));
}

fn profile_frame(path: &Path) -> String {
    path.as_os_str()
        .encode_wide()
        .map(|unit| format!("{unit:04x}"))
        .collect()
}

pub fn profile_path(identity: &Identity) -> io::Result<PathBuf> {
    let units: Result<Vec<_>, _> = identity
        .profile
        .as_bytes()
        .chunks_exact(4)
        .map(|part| u16::from_str_radix(std::str::from_utf8(part).unwrap_or(""), 16))
        .collect();
    let units = units.map_err(|_| bad("Повреждён путь профиля."))?;
    if units.contains(&0) {
        return Err(bad("Путь профиля содержит NUL."));
    }
    let path = PathBuf::from(OsString::from_wide(&units));
    if archive::absolute(&path)? != path {
        return Err(bad("Путь профиля изменился."));
    }
    Ok(path)
}

fn optional(path: &Path, maximum: u64) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
        Ok(_) => archive::read(path, maximum).map(Some),
    }
}

pub fn snapshot(root: &Path) -> io::Result<Snapshot> {
    if !root.exists() {
        return Ok(Snapshot::default());
    }
    let _pins =
        signed::pin_directory(root).ok_or_else(|| bad("Каталог установки содержит ссылку."))?;
    let intent = optional(&root.join(INTENT), 131_400)?;
    let commit = optional(&root.join(COMMIT), 131_400)?;
    let Some(raw) = intent else {
        if commit.is_some() {
            return Err(bad("Нет намерения установки для существующего маркера."));
        }
        for (index, entry) in fs::read_dir(root)?.enumerate() {
            if index >= 128 {
                return Err(bad("Слишком много незавершённых файлов в новом каталоге."));
            }
            let entry = entry?;
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| bad("Каталог установки должен быть пустым."))?;
            if name != "setup.lock" && !(name.starts_with("current-") && name.ends_with(".pending"))
            {
                return Err(bad(
                    "Выберите пустой каталог либо каталог, ранее созданный этим мастером.",
                ));
            }
            let meta = fs::symlink_metadata(entry.path())?;
            if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > 131_400 {
                return Err(bad("Неизвестное содержимое каталога установки."));
            }
        }
        return Ok(Snapshot::default());
    };
    let identity = Identity::parse(&raw).map_err(bad)?;
    if identity.anchor != crate::native::ANCHOR {
        return Err(bad(
            "Доверенный канал этого комплекта не совпадает с установкой.",
        ));
    }
    if commit.as_ref().is_some_and(|value| *value != raw) {
        return Err(bad("Маркеры установки не согласованы."));
    }
    let state = root.join("state");
    let (selection, route, initialization_pending) = if state.exists() {
        let _pins = signed::pin_directory(&state)
            .ok_or_else(|| bad("Журнал установки содержит ссылку."))?;
        let initializing = deployment::initialization_pending(&state)?;
        let selection = if initializing {
            None
        } else {
            deployment::selection(&state)?
        };
        let package = selection.as_ref().map_or(identity.first.as_str(), |s| {
            s.pending.as_ref().unwrap_or(&s.current).package.as_str()
        });
        let route = if journal::pending(&state)?.is_some() {
            trial::Route::Waiting
        } else {
            trial::route(&state, package, None)?
        };
        (selection, route, initializing)
    } else {
        (None, trial::Route::Trial, false)
    };
    if selection.is_some() && commit.is_none() {
        return Err(bad("Выбор версии без завершённого состава установки."));
    }
    Ok(Snapshot {
        identity: Some(identity),
        committed: commit.is_some(),
        selection,
        route,
        initialization_pending,
    })
}

fn prefix_ignore_case(path: &Path, base: &Path) -> io::Result<bool> {
    let mut components = path.components();
    for expected in base.components() {
        let Some(actual) = components.next() else {
            return Ok(false);
        };
        let a: Vec<_> = actual.as_os_str().encode_wide().collect();
        let b: Vec<_> = expected.as_os_str().encode_wide().collect();
        let a_len = i32::try_from(a.len()).map_err(|_| bad("Слишком длинный путь."))?;
        let b_len = i32::try_from(b.len()).map_err(|_| bad("Слишком длинный путь."))?;
        // SAFETY: bounded UTF-16 component buffers; Windows' ordinal,
        // locale-independent ignore-case comparison includes Unicode names.
        match unsafe { CompareStringOrdinal(a.as_ptr(), a_len, b.as_ptr(), b_len, 1) } {
            0 => return Err(io::Error::last_os_error()),
            2 => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn separate(root: &Path, profile: &Path) -> io::Result<PathBuf> {
    let mut collision = prefix_ignore_case(root, profile)?;
    for name in [
        "packages",
        "releases",
        "state",
        "work",
        "logs",
        INTENT,
        COMMIT,
        "setup.lock",
        LAUNCHER,
    ] {
        collision |= prefix_ignore_case(profile, &root.join(name))?;
    }
    if collision {
        return Err(bad(
            "Профиль должен быть отделён от файлов версий, журналов и пакетов.",
        ));
    }
    // Only an explicitly shared, not-yet-created root prefix is rebound to
    // the spelling that this plan will create. Other profile components are
    // unchanged; existing ancestors were already canonicalized and pinned.
    if prefix_ignore_case(profile, root)? {
        let mut bound = root.to_path_buf();
        for part in profile.components().skip(root.components().count()) {
            bound.push(part.as_os_str());
        }
        Ok(bound)
    } else {
        Ok(profile.to_path_buf())
    }
}

fn profile_ready(root: &Path, profile: &Path) -> io::Result<()> {
    match fs::symlink_metadata(profile) {
        Ok(meta) if meta.is_dir() && meta.file_attributes() & 0x400 == 0 => Ok(()),
        Ok(_) => Err(bad(
            "Профиль должен быть каталогом, а не существующим файлом или ссылкой.",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let parent = profile
                .parent()
                .ok_or_else(|| bad("Нет родителя каталога профиля."))?;
            if parent == root {
                return Ok(());
            }
            let _pins = signed::pin_directory(parent).ok_or_else(|| bad("Родитель нового профиля должен уже существовать. Либо выберите Profile непосредственно внутри нового каталога приложения."))?;
            Ok(())
        }
        Err(e) => Err(e),
    }
}

pub fn plan(root: &Path, profile: &Path, source: &Path) -> io::Result<Plan> {
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    let root = archive::absolute(root)?;
    let profile = separate(&root, &archive::absolute(profile)?)?;
    profile_ready(&root, &profile)?;
    let before = snapshot(&root)?;
    if let Some(identity) = &before.identity
        && profile_frame(&profile) != identity.profile
    {
        return Err(bad(
            "Установка уже привязана к другому профилю. Его путь нельзя заменить при обновлении.",
        ));
    }
    let package = Arc::new(archive::inspect(source)?);
    let action = model::action(&before, &package.verified).map_err(bad)?;
    if let Some(selection) = &before.selection {
        let (current, _pins) = archive::pinned(&root, &selection.current.package)?;
        if current != selection.current {
            return Err(bad("Изменилась идентичность текущей версии."));
        }
    }
    Ok(Plan {
        root,
        profile,
        package,
        before,
        action,
        download: None,
    })
}

impl Plan {
    pub fn describe(&self) -> String {
        let version = &self.package.verified;
        let current = self.before.selection.as_ref().map_or_else(
            || "Ещё не установлена".into(),
            |s| format!("{} · номер {}", s.current.build, s.current.sequence),
        );
        let origin = self.download.as_ref().map_or_else(String::new, |stage| {
            format!("\r\nИсточник пакета: {}\r\nПолучение завершено. Подтверждение установки требуется отдельно.\r\n", stage.source)
        });
        format!(
            "Шаг 2 из 3 — проверенный план\r\n\r\n{}\r\nТекущая версия: {current}\r\nВыбранная версия: {} · номер {}\r\nSHA-256 Portable: {}\r\n\r\nКаталог приложения: {}\r\nПрофиль: {}\r\n\r\nПодпись внутреннего канала, исходный архив и полный комплект из {} файлов проверены. Профиль остаётся в выбранном каталоге. Предыдущая принятая версия сохраняется для явного возврата.\r\n\r\nПри первом запуске откройте «Моя музыка» в Pianino Studio, затем штатно закройте приложение: только настоящий ответ готовности разрешит завершение. Автоматического воспроизведения нет.\r\n\r\nДля начала нажмите «Подтвердить план…». Изменение полей отменяет этот план.",
            self.action.label(),
            version.build,
            version.sequence,
            version.package,
            self.root.display(),
            self.profile.display(),
            self.package.schema.payloads().len()
        ) + &origin
    }
}

struct Lease {
    _file: File,
    _pins: Vec<File>,
}

fn mkdir(path: &Path) -> io::Result<Vec<File>> {
    let parent = path
        .parent()
        .ok_or_else(|| bad("Нет родителя создаваемого каталога."))?;
    let mut pins = signed::pin_directory(parent)
        .ok_or_else(|| bad("Родитель создаваемого каталога содержит ссылку."))?;
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    pins.extend(
        signed::pin_directory(path)
            .ok_or_else(|| bad("Не удалось закрепить каталог без ссылок."))?,
    );
    Ok(pins)
}

fn lease(root: &Path) -> io::Result<Lease> {
    let parent = root
        .parent()
        .ok_or_else(|| bad("Нет родителя каталога установки."))?;
    let mut pins =
        signed::pin_directory(parent).ok_or_else(|| bad("Родитель каталога содержит ссылку."))?;
    pins.extend(mkdir(root)?);
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(0x0020_0000)
        .open(root.join("setup.lock"))
        .map_err(|_| bad("Другой мастер уже управляет этой установкой. Завершите его действие."))?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() != 0 || meta.file_attributes() & 0x400 != 0 {
        return Err(bad("Повреждён замок установки."));
    }
    Ok(Lease {
        _file: file,
        _pins: pins,
    })
}

fn put(target: &Path, bytes: &[u8], work: &Path) -> io::Result<()> {
    if let Some(existing) = optional(target, bytes.len() as u64)? {
        if existing != bytes {
            return Err(bad(format!(
                "Существующий файл отличается: {}",
                target.display()
            )));
        }
        return Ok(());
    }
    let name = format!(
        "current-{}-{}.pending",
        std::process::id(),
        TEMPORARY.fetch_add(1, Ordering::Relaxed)
    );
    let temporary = work.join(name);
    let mut file = File::create_new(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    if archive::read(&temporary, bytes.len() as u64)? != bytes {
        return Err(bad("Не совпало проверочное чтение записанного файла."));
    }
    // A destination appearing after optional(target) is a refusal. Incomplete
    // temporary files remain inert outside the exact release slot.
    publish(&temporary, target)
}

fn publish_members(
    release: &Path,
    work: &Path,
    schema: signed::Schema,
    members: &BTreeMap<String, Vec<u8>>,
) -> io::Result<Vec<File>> {
    // A schema permits exactly one known child directory. Never derive a
    // recursive directory tree from arbitrary archive member paths.
    if !matches!(schema, signed::Schema::Legacy8 | signed::Schema::Fonts15)
        || signed::Schema::detect(members.keys().map(String::as_str)) != Some(schema)
    {
        return Err(bad("Изменился согласованный состав программы."));
    }
    let mut pins =
        signed::pin_directory(release).ok_or_else(|| bad("Каталог версии содержит ссылку."))?;
    if schema == signed::Schema::Fonts15 {
        pins.extend(mkdir(&release.join("fonts"))?);
    }
    for &(name, _) in schema.payloads() {
        put(&release.join(name), &members[name], work)?;
    }
    Ok(pins)
}

fn prepare(plan: &Plan) -> io::Result<Vec<File>> {
    // Recheck profile eligibility under the setup lease, then publish the
    // durable intent before creating any child directory. A normal interrupted
    // mkdir must remain resumable with the same authenticated plan.
    profile_ready(&plan.root, &plan.profile)?;
    let parent = plan
        .profile
        .parent()
        .ok_or_else(|| bad("Нет родителя профиля."))?;
    let mut pins =
        signed::pin_directory(parent).ok_or_else(|| bad("Родитель профиля содержит ссылку."))?;
    let launcher = archive::read(&std::env::current_exe()?, 16 << 20)?;
    let identity = if let Some(identity) = &plan.before.identity {
        identity.clone()
    } else {
        Identity {
            anchor: crate::native::ANCHOR.to_owned(),
            profile: profile_frame(&plan.profile),
            first: plan.package.verified.package.clone(),
            launcher: signed::hex(&launcher).ok_or_else(|| bad("Ошибка SHA-256."))?,
        }
    };
    let bytes = identity.frame();
    if optional(&plan.root.join(INTENT), 131_400)?.is_none() {
        put(&plan.root.join(INTENT), bytes.as_bytes(), &plan.root)?;
    }
    pins.extend(mkdir(&plan.profile)?);
    if fs::canonicalize(&plan.profile)? != plan.profile {
        return Err(bad(
            "Изменилось фактическое написание пути профиля. Требуется проверка сохранённой привязки.",
        ));
    }
    for name in ["work", "packages", "releases", "state", "logs"] {
        pins.extend(mkdir(&plan.root.join(name))?);
    }
    let work = plan.root.join("work");
    let package = plan
        .root
        .join("packages")
        .join(&plan.package.verified.package);
    let release = plan
        .root
        .join("releases")
        .join(&plan.package.verified.package);
    pins.extend(mkdir(&package)?);
    pins.extend(mkdir(&release)?);
    for (name, data) in [
        ("portable.zip", &plan.package.bytes),
        ("portable.zip.key", &plan.package.public),
        ("portable.zip.pnup4", &plan.package.manifest),
        ("portable.zip.sig", &plan.package.signature),
    ] {
        put(&package.join(name), data, &work)?;
    }
    pins.extend(publish_members(
        &release,
        &work,
        plan.package.schema,
        &plan.package.members,
    )?);
    let (verified, retained) = archive::pinned(&plan.root, &plan.package.verified.package)?;
    if verified != plan.package.verified {
        return Err(bad("Подготовленная версия отличается от плана."));
    }
    pins.extend(retained);
    let launcher_path = plan.root.join(LAUNCHER);
    if optional(&launcher_path, 16 << 20)?.is_none() {
        if signed::hex(&launcher).as_deref() != Some(&identity.launcher) {
            return Err(bad("Для продолжения нужен тот же комплект мастера."));
        }
        put(&launcher_path, &launcher, &work)?;
    }
    if signed::hex(&archive::read(&launcher_path, 16 << 20)?).as_deref() != Some(&identity.launcher)
    {
        return Err(bad("Сохранённый launcher изменился."));
    }
    put(&plan.root.join(COMMIT), bytes.as_bytes(), &work)?;
    Ok(pins)
}

fn single(root: &Path, profile: &Path, mode: &str, package: &str) -> io::Result<Vec<String>> {
    let fields = archive::fields(&archive::retained(root, package))?;
    Ok(vec![
        mode.into(),
        archive::text(&root.join("state"))?,
        archive::text(profile)?,
        archive::text(&root.join("releases").join(package))?,
        fields[1].clone(),
        fields[2].clone(),
        fields[3].clone(),
        fields[4].clone(),
        "0".into(),
    ])
}

fn pair(root: &Path, profile: &Path, mode: &str, a: &str, b: &str) -> io::Result<Vec<String>> {
    let left = archive::fields(&archive::retained(root, a))?;
    let right = archive::fields(&archive::retained(root, b))?;
    if archive::read(Path::new(&left[1]), 384)? != archive::read(Path::new(&right[1]), 384)? {
        return Err(bad("Версии подписаны разными ключами."));
    }
    Ok(vec![
        mode.into(),
        archive::text(&root.join("state"))?,
        archive::text(profile)?,
        left[1].clone(),
        archive::text(&root.join("releases").join(a))?,
        left[2].clone(),
        left[3].clone(),
        left[4].clone(),
        archive::text(&root.join("releases").join(b))?,
        right[2].clone(),
        right[3].clone(),
        right[4].clone(),
    ])
}

fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(bad(
            "Действие остановлено. Журнал сохранён; продолжение потребует нового подтверждения.",
        ))
    } else {
        Ok(())
    }
}

fn command(
    root: &Path,
    args: &[String],
    events: &Sender<Event>,
    cancel: &AtomicBool,
) -> io::Result<()> {
    cancelled(cancel)?;
    let logs = root.join("logs");
    let mut log = None;
    for index in 0..4096 {
        let name = logs.join(format!("{index:08}-{}.log", args[0]));
        match File::create_new(name) {
            Ok(file) => {
                log = Some(file);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    let mut log = log.ok_or_else(|| bad("Достигнут предел журнала мастера."))?;
    let identity = Identity::parse(&archive::read(&root.join(INTENT), 131_400)?).map_err(bad)?;
    let profile = Path::new(
        args.get(2)
            .ok_or_else(|| bad("Не указан профиль запуска."))?,
    );
    let mut child = process::Process::supervisor(
        &std::env::current_exe()?,
        profile,
        args,
        &identity.first,
        nonce()?,
    )?;
    writeln!(log, "PNSETUP-COMMAND1 {} {}", args[0], child.pid())?;
    log.flush()?;
    child.resume()?;
    let mut total = 0;
    let mut pending = Vec::new();
    let mut consume = |bytes: &[u8]| -> io::Result<()> {
        total += bytes.len();
        if total > 16_384 {
            return Err(bad("Превышен предел вывода нативного проверяющего."));
        }
        log.write_all(bytes)?;
        log.flush()?;
        pending.extend_from_slice(bytes);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let frame: Vec<_> = pending.drain(..=end).collect();
            if frame.len() > 2048 {
                return Err(bad("Недопустимый кадр проверяющего."));
            }
            if frame.starts_with(b"STARTED ") {
                send(
                    events,
                    "Шаг 3 из 3 — Pianino Studio запущена. Откройте «Моя музыка», затем штатно закройте приложение. Мастер ждёт фактическую готовность и завершение своего процесса.",
                );
            }
            if frame == b"ACCEPTED\n" {
                send(
                    events,
                    "Pianino Studio подтвердила готовность. Дождитесь завершения работы и штатно закройте приложение. Профиль и предыдущая версия сохраняются.",
                );
            }
        }
        if pending.len() > 2048 {
            return Err(bad("Незавершённый кадр превышает предел."));
        }
        Ok(())
    };
    let status = loop {
        // Dropping Process closes the outer Job and waits for its own helper.
        // This covers cancellation and every disk/pipe error without raw PIDs.
        cancelled(cancel)?;
        consume(&child.supervisor_output()?)?;
        if let Some(status) = child.try_wait()? {
            loop {
                let remaining = child.supervisor_output()?;
                if remaining.is_empty() {
                    break;
                }
                consume(&remaining)?;
            }
            break status;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    drop(consume);
    log.sync_all()?;
    cancelled(cancel)?;
    if !status.success() || !pending.is_empty() {
        return Err(bad(
            "Нативный проверяющий отказал в действии. Откройте журнал установки и повторно проверьте её состояние.",
        ));
    }
    Ok(())
}

pub fn apply(plan: Plan, events: &Sender<Event>, cancel: &AtomicBool) -> io::Result<String> {
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    let _lease = lease(&plan.root)?;
    model::fresh(&plan.before, &snapshot(&plan.root)?).map_err(bad)?;
    cancelled(cancel)?;
    send(
        events,
        "Шаг 3 из 3 — сохраняю исходный подписанный пакет и проверяю отдельный каталог версии…",
    );
    let _pins = prepare(&plan)?;
    cancelled(cancel)?;
    let package = &plan.package.verified.package;
    match plan.action {
        Action::First | Action::RetryFirst => {
            let mode = if plan.action == Action::First {
                "first"
            } else {
                "manual-retry"
            };
            command(
                &plan.root,
                &single(&plan.root, &plan.profile, mode, package)?,
                events,
                cancel,
            )?;
            if trial::route(&plan.root.join("state"), package, None)? != trial::Route::Accepted {
                return Err(bad(
                    "Приложение завершилось до подтверждения готовности. Установка не принята; повтор разрешается только по вашему новому подтверждению.",
                ));
            }
            command(
                &plan.root,
                &single(&plan.root, &plan.profile, "install-init", package)?,
                events,
                cancel,
            )?;
        }
        Action::Initialize => command(
            &plan.root,
            &single(&plan.root, &plan.profile, "install-init", package)?,
            events,
            cancel,
        )?,
        Action::Offer | Action::Continue | Action::RetryUpdate => {
            if plan.action == Action::Offer {
                let current = &plan
                    .before
                    .selection
                    .as_ref()
                    .ok_or_else(|| bad("Нет текущей версии."))?
                    .current
                    .package;
                command(
                    &plan.root,
                    &pair(
                        &plan.root,
                        &plan.profile,
                        "offer-installed",
                        current,
                        package,
                    )?,
                    events,
                    cancel,
                )?;
            }
            let mode = if plan.action == Action::RetryUpdate {
                "install-retry"
            } else {
                "install-first"
            };
            command(
                &plan.root,
                &single(&plan.root, &plan.profile, mode, package)?,
                events,
                cancel,
            )?;
            let selected = deployment::selection(&plan.root.join("state"))?
                .ok_or_else(|| bad("Нет установленной версии."))?;
            if selected.current != plan.package.verified {
                return Err(bad(
                    "Обновление не подтвердило готовность. Сохраняется предыдущая версия; проверьте состояние перед повтором.",
                ));
            }
        }
        Action::Settle => {
            let current = recovery_package(&plan.root, &plan.before)?;
            command(
                &plan.root,
                &single(&plan.root, &plan.profile, "recover-installed", &current)?,
                events,
                cancel,
            )?;
        }
    }
    describe(&plan.root)
}

pub fn describe(root: &Path) -> io::Result<String> {
    let state = snapshot(root)?;
    let Some(identity) = &state.identity else {
        return Ok("Шаг 1 из 3 — выберите подписанный локальный Portable и отдельный каталог установки. Рядом с ZIP должны лежать его .key, .pnup4 и .sig. Сначала мастер покажет проверенный план.".into());
    };
    let profile = profile_path(identity)?;
    let selected = state.selection.as_ref().map_or_else(|| "Первичная установка ещё не завершена.".into(), |s| format!("Текущая версия: {} · номер {}\r\nНаибольший использованный номер: {}\r\nПредыдущая версия: {}\r\nПодготовленное обновление: {}", s.current.build, s.current.sequence, s.high_water,
        s.previous.as_ref().map_or("нет", |v| v.build.as_str()), s.pending.as_ref().map_or("нет", |v| v.build.as_str())));
    Ok(format!(
        "{selected}\r\n\r\nСостояние запуска: {:?}\r\nПрофиль: {}\r\n\r\nПостоянный запуск: {}\r\nДля управления запустите этот файл с --root и полным путём каталога. При незавершённом действии выберите «Восстановить», затем заново проверьте сохранённый пакет.\r\n\r\nВозврат выбирает только ранее принятую версию и сохраняет использованный предел номеров.",
        state.route,
        profile.display(),
        root.join(LAUNCHER).display()
    ))
}

pub fn refresh(root: &Path) -> io::Result<(String, Snapshot, Option<PathBuf>, Option<PathBuf>)> {
    let root = archive::absolute(root)?;
    let state = snapshot(&root)?;
    let profile = state.identity.as_ref().map(profile_path).transpose()?;
    let package = state.identity.as_ref().map(|id| {
        state.selection.as_ref().map_or(id.first.as_str(), |s| {
            s.pending.as_ref().unwrap_or(&s.current).package.as_str()
        })
    });
    let source = package
        .map(|package| archive::retained(&root, package))
        .filter(|p| p.is_file());
    Ok((describe(&root)?, state, profile, source))
}

#[derive(Clone, Copy)]
pub enum Manage {
    Launch,
    Rollback,
    Recover,
}

fn recovery_package(root: &Path, state: &Snapshot) -> io::Result<String> {
    if let Some(selected) = &state.selection {
        let route = selected
            .pending
            .as_ref()
            .map(|p| trial::route(&root.join("state"), &p.package, None))
            .transpose()?;
        return Ok(model::recovery_release(selected, route).package.clone());
    }
    state
        .identity
        .as_ref()
        .map(|i| i.first.clone())
        .ok_or_else(|| bad("Нет идентичности установки."))
}

pub fn manage(
    root: &Path,
    action: Manage,
    expected: &Snapshot,
    events: &Sender<Event>,
    cancel: &AtomicBool,
) -> io::Result<String> {
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    let root = archive::absolute(root)?;
    let _lease = lease(&root)?;
    let state = snapshot(&root)?;
    model::fresh(expected, &state).map_err(bad)?;
    let identity = state
        .identity
        .as_ref()
        .ok_or_else(|| bad("Сначала установите программу по проверенному плану."))?;
    let profile = profile_path(identity)?;
    let retained = state
        .selection
        .as_ref()
        .map_or(identity.first.as_str(), |s| s.current.package.as_str());
    let recovered;
    let package = if matches!(action, Manage::Recover) {
        recovered = recovery_package(&root, &state)?;
        recovered.as_str()
    } else {
        retained
    };
    let (_verified, _pins) = archive::pinned(&root, package)?;
    match action {
        Manage::Launch => {
            let selected = state
                .selection
                .as_ref()
                .ok_or_else(|| bad("Первый запуск ещё не принят."))?;
            if selected.pending.is_some() {
                return Err(bad(
                    "Сначала завершите подготовленное обновление или восстановите его состояние.",
                ));
            }
            command(
                &root,
                &single(&root, &profile, "launch-installed", package)?,
                events,
                cancel,
            )?;
        }
        Manage::Rollback => {
            let selected = state
                .selection
                .as_ref()
                .ok_or_else(|| bad("Нет установленной версии."))?;
            if selected.pending.is_some() {
                return Err(bad(
                    "Нельзя возвращаться во время незавершённого обновления.",
                ));
            }
            let previous = selected
                .previous
                .as_ref()
                .ok_or_else(|| bad("Предыдущая принятая версия не сохранена."))?;
            command(
                &root,
                &pair(
                    &root,
                    &profile,
                    "rollback-installed",
                    &previous.package,
                    package,
                )?,
                events,
                cancel,
            )?;
        }
        Manage::Recover => {
            let mode = if state.initialization_pending {
                "install-init"
            } else if state.selection.is_some() {
                "recover-installed"
            } else {
                "recover"
            };
            command(
                &root,
                &single(&root, &profile, mode, package)?,
                events,
                cancel,
            )?;
            if mode != "install-init"
                && state.selection.is_none()
                && trial::route(&root.join("state"), package, None)? == trial::Route::Accepted
            {
                command(
                    &root,
                    &single(&root, &profile, "install-init", package)?,
                    events,
                    cancel,
                )?;
            }
        }
    }
    describe(&root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn released_files(release: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut files = BTreeMap::new();
        for entry in fs::read_dir(release).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if entry.file_type().unwrap().is_dir() {
                assert_eq!(name, "fonts");
                for child in fs::read_dir(entry.path()).unwrap() {
                    let child = child.unwrap();
                    assert!(child.file_type().unwrap().is_file());
                    files.insert(
                        format!("fonts/{}", child.file_name().into_string().unwrap()),
                        fs::read(child.path()).unwrap(),
                    );
                }
            } else {
                assert!(entry.file_type().unwrap().is_file());
                files.insert(name, fs::read(entry.path()).unwrap());
            }
        }
        files
    }

    #[test]
    fn software_setup_publishes_and_resumes_exact_legacy_and_font_trees() {
        let root = std::env::temp_dir().join(format!("pianino-setup-fonts-{}", nonce().unwrap()));
        fs::create_dir(&root).unwrap();
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        for (name, schema, partial) in [
            ("legacy", signed::Schema::Legacy8, true),
            ("with-fonts", signed::Schema::Fonts15, false),
            ("resume-fonts", signed::Schema::Fonts15, true),
        ] {
            let release = root.join(name);
            let members = archive::test_members(schema);
            fs::create_dir(&release).unwrap();
            // Resume a real partial publication, including an already written
            // font. Matching bytes survive unchanged; missing members finish.
            if partial {
                fs::write(
                    release.join("Pianino_Studio.exe"),
                    &members["Pianino_Studio.exe"],
                )
                .unwrap();
                if schema == signed::Schema::Fonts15 {
                    fs::create_dir(release.join("fonts")).unwrap();
                    fs::write(
                        release.join("fonts/Manrope-Regular.ttf"),
                        &members["fonts/Manrope-Regular.ttf"],
                    )
                    .unwrap();
                }
            }
            let pins = publish_members(&release, &work, schema, &members).unwrap();
            assert_eq!(released_files(&release), members);
            let repeated = publish_members(&release, &work, schema, &members).unwrap();
            assert_eq!(released_files(&release), members);
            if schema == signed::Schema::Fonts15 {
                assert!(fs::rename(release.join("fonts"), release.join("relocated")).is_err());
                assert!(release.join("fonts").is_dir());
                assert!(!release.join("relocated").exists());
            } else {
                assert!(!release.join("fonts").exists());
            }
            drop(repeated);
            drop(pins);
        }
        assert_eq!(fs::read_dir(&work).unwrap().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn software_setup_rejects_font_directory_collision_and_unlisted_paths_before_writes() {
        let root =
            std::env::temp_dir().join(format!("pianino-setup-font-collision-{}", nonce().unwrap()));
        fs::create_dir(&root).unwrap();
        let (work, release) = (root.join("work"), root.join("release"));
        fs::create_dir(&work).unwrap();
        fs::create_dir(&release).unwrap();
        let schema = signed::Schema::Fonts15;
        let members = archive::test_members(schema);
        fs::write(release.join("fonts"), b"other writer's file").unwrap();
        assert!(publish_members(&release, &work, schema, &members).is_err());
        assert_eq!(
            fs::read(release.join("fonts")).unwrap(),
            b"other writer's file"
        );
        assert_eq!(fs::read_dir(&release).unwrap().count(), 1);
        fs::remove_file(release.join("fonts")).unwrap();
        for name in ["fonts/../outside.ttf", "fonts/deeper/extra.ttf", "fonts/"] {
            let mut changed = members.clone();
            changed.insert(name.into(), b"not a package member".to_vec());
            assert!(publish_members(&release, &work, schema, &changed).is_err());
            assert_eq!(fs::read_dir(&release).unwrap().count(), 0);
            assert!(!root.join("outside.ttf").exists());
        }
        assert!(publish_members(&release, &work, signed::Schema::Legacy8, &members).is_err());
        assert_eq!(fs::read_dir(&release).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&work).unwrap().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn setup_publish_collision_preserves_destination() {
        let root = std::env::temp_dir().join(format!("pianino-setup-publish-{}", nonce().unwrap()));
        fs::create_dir(&root).unwrap();
        let (source, target) = (root.join("complete.pending"), root.join("payload"));
        fs::write(&source, b"planned immutable bytes").unwrap();
        // This is the same filesystem condition as another writer creating
        // the destination after the preliminary absence check.
        fs::write(&target, b"other writer's bytes").unwrap();
        assert!(publish(&source, &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"other writer's bytes");
        assert_eq!(fs::read(&source).unwrap(), b"planned immutable bytes");
        fs::remove_file(&target).unwrap();
        publish(&source, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"planned immutable bytes");
        assert!(!source.exists());
        fs::remove_file(target).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn setup_windows_path_case_aliases_are_separate() {
        for (root, profile) in [
            (r"C:\Temp\Pianino", r"c:\temp\pianino"),
            (r"C:\Temp\Pianino", r"C:\Temp\pianino\STATE"),
            (r"C:\Temp\Pianino", r"C:\Temp\PIANINO\ReLeAsEs\next"),
            (r"C:\Temp\проект", r"C:\Temp\ПРОЕКТ\state"),
            (r"C:\Temp\ПРОЕКТ\application", r"C:\Temp\проект"),
            (r"C:\Temp\Pianino", r"C:\Temp\pianino\SETUP.INTENT"),
            (
                r"C:\Temp\Pianino",
                r"C:\Temp\Pianino\setup.identity\profile",
            ),
            (r"C:\Temp\Pianino", r"C:\Temp\Pianino\setup.lock"),
            (
                r"C:\Temp\Pianino",
                r"C:\Temp\Pianino\PIANINO_STUDIO_SETUP.EXE",
            ),
        ] {
            assert!(
                separate(Path::new(root), Path::new(profile)).is_err(),
                "{root} / {profile}"
            );
        }
        assert_eq!(
            separate(
                Path::new(r"C:\Temp\проект"),
                Path::new(r"C:\Temp\ПРОЕКТ\Профиль")
            )
            .unwrap(),
            Path::new(r"C:\Temp\проект\Профиль")
        );
        assert_eq!(
            separate(
                Path::new(r"C:\Temp\Pianino"),
                Path::new(r"C:\Temp\Pianino-Profile")
            )
            .unwrap(),
            Path::new(r"C:\Temp\Pianino-Profile")
        );
        let parent =
            std::env::temp_dir().join(format!("pianino-profile-preflight-{}", nonce().unwrap()));
        fs::create_dir(&parent).unwrap();
        let root = parent.join("New-Installation");
        let foreign = parent.join("notes.txt");
        fs::write(&foreign, b"preserved file").unwrap();
        assert!(profile_ready(&root, &foreign).is_err());
        assert!(profile_ready(&root, &parent.join("Missing/Selected-Profile")).is_err());
        profile_ready(&root, &root.join("Profile")).unwrap();
        assert!(!root.exists());
        assert_eq!(fs::read(&foreign).unwrap(), b"preserved file");
        fs::remove_file(foreign).unwrap();
        fs::remove_dir(parent).unwrap();
    }
}
