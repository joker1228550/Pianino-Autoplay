//! Bounded local Windows replacement. The reviewed file is checked again
//! immediately before ReplaceFileW. This is not a filesystem compare-and-swap:
//! an uncooperative external writer can still race that final path operation.
//! Always retain the API's backup, including every partial/fault outcome.
use super::{Failure, Published};
use pianino_midi::project_file::sha256_reader;
use pianino_neon::file_identity::{link_count, object_id};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) type Protected = Vec<(PathBuf, Option<[u64; 3]>)>;
pub(super) const CHANGED: &str =
    "Файл назначения изменился после просмотра. Просмотрите его заново.";
const SOURCE: &str = "Это исходник или текущий документ. Для экспорта выберите другой файл.";
const UNSAFE: &str = "Заменять можно только обычный локальный файл без ссылок и точек перенаправления. Выберите новое имя для копии.";
const MAX_BYTES: u64 = u32::MAX as u64 + 8;

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    id: [u64; 3],
    bytes: u64,
    modified: SystemTime,
    digest: [u8; 32],
}
pub(super) struct Target {
    path: PathBuf,
    snapshot: Snapshot,
}

fn fault(context: &str, error: impl std::fmt::Display) -> Failure {
    Failure::Fault(format!("{context} {error}"))
}
fn check_cancel(cancel: &AtomicBool) -> Result<(), Failure> {
    if cancel.load(Ordering::Acquire) {
        Err(Failure::Cancelled)
    } else {
        Ok(())
    }
}
fn ordinary(metadata: &Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 == 0 // FILE_ATTRIBUTE_REPARSE_POINT
    }
    #[cfg(not(windows))]
    {
        true
    }
}
fn absolute(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_owned())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}
fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        // Existing Unicode aliases are also compared by their full file IDs.
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}
fn read_file(path: &Path, no_follow: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // no concurrent writer or namespace deletion
        if no_follow {
            options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
        }
    }
    #[cfg(unix)]
    if no_follow {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000); // O_NOFOLLOW on the Linux test host
    }
    options.open(path)
}
fn checked_path(path: &Path) -> Result<(), Failure> {
    if !path.is_absolute()
        || path.file_name().is_none()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err(Failure::Fault(UNSAFE.into()));
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return Err(Failure::Fault(UNSAFE.into()));
        };
        let letter = match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
            _ => return Err(Failure::Fault(UNSAFE.into())),
        };
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        let root = [u16::from(letter), b':' as u16, b'\\' as u16, 0];
        if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
            return Err(Failure::Fault(UNSAFE.into()));
        }
        for component in path.components() {
            if let Component::Normal(name) = component {
                let name = name.to_string_lossy();
                if name.contains([':', '\0']) || name.ends_with(['.', ' ']) {
                    return Err(Failure::Fault(UNSAFE.into()));
                }
            }
        }
    }
    Ok(())
}

// Pin each checked ancestor on Windows. A leaf no-follow flag alone would
// still permit traversal through a junction or a renamed parent directory.
fn parents(path: &Path) -> Result<Vec<File>, Failure> {
    checked_path(path)?;
    let paths = path.parent().ok_or_else(|| Failure::Fault(UNSAFE.into()))?;
    let mut chain: Vec<_> = paths.ancestors().collect();
    chain.reverse();
    let mut retained = Vec::new();
    for path in chain {
        let metadata = fs::symlink_metadata(path)
            .map_err(|error| fault("Не удалось проверить папку назначения.", error))?;
        if !metadata.is_dir() || !ordinary(&metadata) {
            return Err(Failure::Fault(UNSAFE.into()));
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let file = OpenOptions::new()
                .read(true)
                .share_mode(3) // allow ordinary file work, deny directory rename
                .custom_flags(0x0220_0000) // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
                .open(path)
                .map_err(|error| fault("Папка назначения недоступна для замены.", error))?;
            let metadata = file
                .metadata()
                .map_err(|error| fault("Не удалось проверить папку.", error))?;
            if !metadata.is_dir() || !ordinary(&metadata) {
                return Err(Failure::Fault(UNSAFE.into()));
            }
            retained.push(file);
        }
        #[cfg(not(windows))]
        retained.push(File::open(path).map_err(|error| fault(UNSAFE, error))?);
    }
    Ok(retained)
}

fn snapshot(path: &Path, cancel: &AtomicBool) -> Result<Snapshot, Failure> {
    check_cancel(cancel)?;
    let metadata = fs::symlink_metadata(path).map_err(|error| fault(CHANGED, error))?;
    if !metadata.is_file() || !ordinary(&metadata) {
        return Err(Failure::Fault(UNSAFE.into()));
    }
    let file = read_file(path, true).map_err(|error| {
        fault("Не удалось получить неизменяемую копию файла для проверки. Закройте его в другой программе.", error)
    })?;
    let before = file.metadata().map_err(|error| fault(CHANGED, error))?;
    if !before.is_file()
        || !ordinary(&before)
        || link_count(&file).map_err(|error| fault(UNSAFE, error))? != 1
    {
        return Err(Failure::Fault(UNSAFE.into()));
    }
    if before.permissions().readonly() {
        return Err(Failure::Fault(
            "Файл доступен только для чтения. Выберите новое имя для копии.".into(),
        ));
    }
    if before.len() > MAX_BYTES {
        return Err(Failure::Fault(
            "Файл назначения больше 4 ГиБ. Сохраните новую копию.".into(),
        ));
    }
    let id = object_id(&file).map_err(|error| {
        fault(
            "Этот том не предоставляет надёжную идентичность файла. Сохраните новую копию.",
            error,
        )
    })?;
    let modified = before.modified().map_err(|error| fault(UNSAFE, error))?;
    let digest = sha256_reader((&file).take(MAX_BYTES + 1), cancel).map_err(|error| {
        if error.kind() == io::ErrorKind::Interrupted && cancel.load(Ordering::Acquire) {
            Failure::Cancelled
        } else {
            fault("Не удалось проверить содержимое файла.", error)
        }
    })?;
    let after = file.metadata().map_err(|error| fault(CHANGED, error))?;
    if before.len() != after.len()
        || after.modified().ok() != Some(modified)
        || link_count(&file).map_err(|error| fault(CHANGED, error))? != 1
    {
        return Err(Failure::Fault(CHANGED.into()));
    }
    Ok(Snapshot {
        id,
        bytes: before.len(),
        modified,
        digest,
    })
}

fn protect(path: &Path, id: [u64; 3], protected: &Protected) -> Result<Vec<File>, Failure> {
    let mut retained = Vec::new();
    for (source, known) in protected {
        let source = absolute(source).map_err(|error| fault(SOURCE, error))?;
        if same_path(path, &source) || *known == Some(id) {
            return Err(Failure::Fault(SOURCE.into()));
        }
        match read_file(&source, false) {
            Ok(file) => {
                let current = object_id(&file)
                    .map_err(|error| fault("Не удалось защитить исходный файл.", error))?;
                if current == id {
                    return Err(Failure::Fault(SOURCE.into()));
                }
                if known.is_some_and(|expected| expected != current) {
                    return Err(Failure::Fault("Открытый исходник заменён другой программой. Для экспорта сохраните новую копию.".into()));
                }
                retained.push(file);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && known.is_none() => {}
            Err(error) => {
                return Err(fault(
                    "Не удалось защитить исходный файл. Сохраните новую копию.",
                    error,
                ));
            }
        }
    }
    Ok(retained)
}

impl Target {
    pub(super) fn capture(
        path: &Path,
        protected: &Protected,
        cancel: &AtomicBool,
    ) -> Result<Option<Self>, Failure> {
        check_cancel(cancel)?;
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(fault("Не удалось проверить файл назначения.", error)),
            Ok(_) => {}
        }
        let _parents = parents(path)?;
        let snapshot = snapshot(path, cancel)?;
        let _sources = protect(path, snapshot.id, protected)?;
        Ok(Some(Self {
            path: path.to_owned(),
            snapshot,
        }))
    }
    pub(super) fn lines(&self) -> Vec<String> {
        vec![
            format!("Существующий файл для замены: {}", self.path.display()),
            format!("Сейчас в нём {} байт. Его содержимое и идентичность проверены.", self.snapshot.bytes),
            "Перед записью файл проверяется снова. При изменении до последней проверки потребуется новый просмотр.".into(),
            "После замены прежний файл останется в отдельной резервной папке рядом. Её путь появится в результате.".into(),
            "Не изменяйте назначение в другой программе во время замены: Windows не изолирует последнюю операцию от внешнего переименования или записи.".into(),
        ]
    }
    fn verify(&self, cancel: &AtomicBool) -> Result<(), Failure> {
        if snapshot(&self.path, cancel)? == self.snapshot {
            Ok(())
        } else {
            Err(Failure::Fault(CHANGED.into()))
        }
    }
}

struct Staging {
    directory: PathBuf,
    id: [u64; 3],
    replacement: PathBuf,
    backup: PathBuf,
    replacement_id: Option<[u64; 3]>,
}

fn remove_owned(path: &Path, expected: [u64; 3], directory: bool) -> io::Result<()> {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        // DELETE | FILE_READ_ATTRIBUTES; do not share namespace deletion.
        OpenOptions::new()
            .access_mode(0x10080)
            .share_mode(3)
            .custom_flags(0x0220_0000)
            .open(path)?
    };
    #[cfg(not(windows))]
    let file = read_file(path, true)?;
    let metadata = file.metadata()?;
    if !ordinary(&metadata)
        || metadata.is_dir() != directory
        || (!directory && (!metadata.is_file() || link_count(&file)? != 1))
        || object_id(&file)? != expected
    {
        return Err(io::Error::other("owned object changed"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetFileInformationByHandle(
                file: *mut std::ffi::c_void,
                class: i32,
                info: *const std::ffi::c_void,
                size: u32,
            ) -> i32;
        }
        let delete = 1_u8; // FILE_DISPOSITION_INFO has one BOOLEAN, not BOOL.
        if unsafe {
            SetFileInformationByHandle(file.as_raw_handle(), 4, (&delete as *const u8).cast(), 1)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        drop(file);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        // Only the portable fault-protocol tests use this branch. Production
        // existing-file publication is explicitly Windows-only.
        if directory {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        }
    }
}

impl Staging {
    fn create(target: &Path) -> Result<Self, Failure> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let parent = target
            .parent()
            .ok_or_else(|| Failure::Fault(UNSAFE.into()))?;
        for _ in 0..16 {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let directory = parent.join(format!(
                ".pianino-export-{}-{stamp}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let created = {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    fs::DirBuilder::new().mode(0o700).create(&directory)
                }
                #[cfg(not(unix))]
                {
                    fs::create_dir(&directory)
                }
            };
            match created {
                Ok(()) => {
                    let replacement = directory
                        .join("prepared")
                        .with_extension(target.extension().unwrap_or_default());
                    let backup = directory
                        .join("previous")
                        .with_extension(target.extension().unwrap_or_default());
                    let checked = (|| {
                        let handles = parents(&replacement)?;
                        object_id(
                            handles
                                .last()
                                .ok_or_else(|| Failure::Fault(UNSAFE.into()))?,
                        )
                        .map_err(|error| fault(UNSAFE, error))
                    })();
                    let id = checked.map_err(|error| {
                        let why = match error {
                            Failure::Fault(why) => why,
                            Failure::Cancelled => "Подготовка отменена.".into(),
                        };
                        Failure::Fault(format!(
                            "{why} Созданная папка не удалялась: {}.",
                            directory.display()
                        ))
                    })?;
                    return Ok(Self {
                        directory,
                        id,
                        replacement,
                        backup,
                        replacement_id: None,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(fault(
                        "Не удалось создать папку для подготовленной копии.",
                        error,
                    ));
                }
            }
        }
        Err(Failure::Fault(
            "Не удалось выбрать свободную папку для подготовленной копии.".into(),
        ))
    }
    fn cleanup(&self) -> Result<(), Failure> {
        // Never recursively remove a path. Any unexpected occupant or changed
        // directory is retained, and the user receives its exact location.
        let result = (|| -> io::Result<()> {
            let handles =
                parents(&self.replacement).map_err(|_| io::Error::other("directory changed"))?;
            if object_id(
                handles
                    .last()
                    .ok_or_else(|| io::Error::other("missing directory"))?,
            )? != self.id
            {
                return Err(io::Error::other("directory changed"));
            }
            if self.backup.try_exists()? {
                return Err(io::Error::other("backup retained"));
            }
            if self.replacement.try_exists()? {
                let id = self
                    .replacement_id
                    .ok_or_else(|| io::Error::other("replacement not owned"))?;
                remove_owned(&self.replacement, id, false)?;
            }
            drop(handles);
            remove_owned(&self.directory, self.id, true)
        })();
        result.map_err(|error| {
            fault(
                &format!(
                    "Назначение не заменено. Подготовительные файлы оставлены в {}.",
                    self.directory.display()
                ),
                error,
            )
        })
    }
}

pub(super) fn publish(
    target: Target,
    protected: &Protected,
    cancel: &AtomicBool,
    write: impl FnOnce(&Path) -> Result<(), Failure>,
) -> Result<Published, Failure> {
    #[cfg(windows)]
    {
        publish_with(target, protected, cancel, write, replace_file)
    }
    #[cfg(not(windows))]
    {
        let _ = (target, protected, cancel, write);
        Err(Failure::Fault(
            "Замена существующих файлов доступна в Windows. Здесь сохраните новую копию.".into(),
        ))
    }
}

fn publish_with(
    target: Target,
    protected: &Protected,
    cancel: &AtomicBool,
    write: impl FnOnce(&Path) -> Result<(), Failure>,
    commit: impl FnOnce(&Path, &Path, &Path) -> io::Result<()>,
) -> Result<Published, Failure> {
    check_cancel(cancel)?;
    let _parents = parents(&target.path)?;
    let _sources = protect(&target.path, target.snapshot.id, protected)?;
    target.verify(cancel)?;
    let mut staging = Staging::create(&target.path)?;
    let before_commit = (|| {
        write(&staging.replacement)?;
        let file = read_file(&staging.replacement, true).map_err(|error| fault(UNSAFE, error))?;
        staging.replacement_id = Some(object_id(&file).map_err(|error| fault(UNSAFE, error))?);
        drop(file);
        check_cancel(cancel)?;
        let prepared = snapshot(&staging.replacement, cancel)?;
        let staging_handles = parents(&staging.replacement)?;
        if object_id(
            staging_handles
                .last()
                .ok_or_else(|| Failure::Fault(UNSAFE.into()))?,
        )
        .map_err(|error| fault(UNSAFE, error))?
            != staging.id
        {
            return Err(Failure::Fault(UNSAFE.into()));
        }
        match fs::symlink_metadata(&staging.backup) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Ok(_) => {
                return Err(Failure::Fault(
                    "Имя резервной копии уже занято. Назначение не заменено.".into(),
                ));
            }
            Err(error) => {
                return Err(fault(
                    "Не удалось проверить имя резервной копии. Назначение не заменено.",
                    error,
                ));
            }
        }
        target.verify(cancel)?;
        check_cancel(cancel)?;
        Ok((prepared, staging_handles))
    })();
    let (prepared, _staging_handles) = match before_commit {
        Ok(ready) => ready,
        Err(error) => {
            if let Err(cleanup) = staging.cleanup() {
                let original = match error {
                    Failure::Fault(why) => why,
                    Failure::Cancelled => "Экспорт отменён до замены.".into(),
                };
                let retained = match cleanup {
                    Failure::Fault(why) => why,
                    Failure::Cancelled => "Подготовительные файлы не удалены.".into(),
                };
                return Err(Failure::Fault(format!("{original} {retained}")));
            }
            return Err(error);
        }
    };
    // Once the API is invoked no cleanup or rollback is permitted. In error
    // 1177 the old file may exist ONLY under the backup name.
    if let Err(error) = commit(&target.path, &staging.replacement, &staging.backup) {
        return Err(fault(
            &format!(
                "Windows не завершила замену. Проверьте назначение {}. Резервная и подготовленная копии, если созданы, оставлены в {}. Автоматический откат не выполнялся.",
                target.path.display(),
                staging.directory.display()
            ),
            error,
        ));
    }
    let uncancelled = AtomicBool::new(false);
    let verified = (|| {
        let backup = snapshot(&staging.backup, &uncancelled)?;
        let current = snapshot(&target.path, &uncancelled)?;
        if backup.id != target.snapshot.id
            || backup.bytes != target.snapshot.bytes
            || backup.digest != target.snapshot.digest
            || current.id != prepared.id
            || current.bytes != prepared.bytes
            || current.digest != prepared.digest
        {
            return Err(Failure::Fault(
                "Файл изменён другой программой в момент замены.".into(),
            ));
        }
        Ok(())
    })();
    if let Err(error) = verified {
        return Err(fault(
            &format!(
                "Windows выполнила замену, но итоговая проверка не совпала. Проверьте {}. Все оставшиеся файлы сохранены в {}. Автоматический откат не выполнялся.",
                target.path.display(),
                staging.directory.display()
            ),
            match error {
                Failure::Fault(why) => why,
                Failure::Cancelled => "Проверка не завершена.".into(),
            },
        ));
    }
    // This publication is a fact even if Cancel arrived after ReplaceFileW.
    Ok(Published {
        path: target.path,
        backup: Some(staging.backup),
    })
}

#[cfg(windows)]
fn replace_file(target: &Path, replacement: &Path, backup: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            target: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let target = wide(target);
    let replacement = wide(replacement);
    let backup = wide(backup);
    if unsafe {
        ReplaceFileW(
            target.as_ptr(),
            replacement.as_ptr(),
            backup.as_ptr(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
