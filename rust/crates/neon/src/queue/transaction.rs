//! Shared playback queue, studio session and library crash recovery.
//! The authoritative record remains unchanged until atomic publication. Old regular-file
//! stages are never reclaimed: only this version's directory protocol is
//! recoverable under the OS-owned cooperating writer lease.
use super::{IO, MAX_BYTES};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const BUSY: &str = "Очередь сохраняется в другом процессе. Повторите действие.";
const OLD: &str =
    "Найдена незавершённая запись прежней версии очереди. Она сохранена; требуется проверка.";
const UNKNOWN: &str = "Незавершённая запись очереди имеет неизвестный состав. Файлы сохранены.";
const FULL: &str =
    "Достигнут предел сохранённых незавершённых записей очереди. Проверьте папку восстановления.";
const CANDIDATE: &str = "candidate.pnq";
const MAX_RECOVERIES: usize = 64;
const RECOVERY_PREFIX: &str = "queue.pnq.recovery-";

/// The same proven native lease and directory protocol, but separate
/// names and byte limits for the three independent durable state owners.
#[derive(Clone, Copy)]
pub(crate) enum Scope {
    Queue,
    Studio(usize),
    Library(usize),
}

impl Scope {
    fn lease(self) -> &'static str {
        match self {
            Self::Queue => "queue.pnq.lease",
            Self::Studio(_) => "studio.pns.lease",
            Self::Library(_) => "music.pnlib.lease",
        }
    }

    fn candidate(self) -> &'static str {
        match self {
            Self::Queue => CANDIDATE,
            Self::Studio(_) => "candidate.pns",
            Self::Library(_) => "candidate.pnlib",
        }
    }

    fn recovery_prefix(self) -> &'static str {
        match self {
            Self::Queue => RECOVERY_PREFIX,
            Self::Studio(_) => "studio.pns.recovery-",
            Self::Library(_) => "music.pnlib.recovery-",
        }
    }

    fn limit(self) -> usize {
        match self {
            Self::Queue => MAX_BYTES,
            Self::Studio(limit) | Self::Library(limit) => limit,
        }
    }

    pub(crate) fn error(self, reason: &'static str) -> &'static str {
        if matches!(self, Self::Queue) {
            return reason;
        }
        if matches!(self, Self::Library(_)) {
            return match reason {
                BUSY | OLD => crate::library::WRITE_BUSY,
                UNKNOWN => "Неизвестный состав незавершённого индекса. Файлы сохранены.",
                FULL => "Достигнут предел сохранённых незавершённых индексов.",
                _ => "Проверьте доступ к папке «Моя музыка» и свободное место.",
            };
        }
        match reason {
            BUSY => "Сеанс сохраняется в другом процессе. Повторите действие.",
            OLD => "В папке осталась незавершённая запись studio.pns.writing.",
            UNKNOWN => "Неизвестный состав незавершённого сеанса. Файлы сохранены.",
            FULL => "Достигнут предел сохранённых незавершённых сеансов.",
            _ => "Проверьте доступ к папке сеанса и свободное место.",
        }
    }

    pub(crate) fn acquire(self, parent: &Path) -> Result<Lease, &'static str> {
        Lease::acquire_for(parent, self)
    }

    // Read-only early refusal: a legacy/unknown stage needs no new
    // lease. Revalidation under the acquired lease is still mandatory.
    pub(crate) fn check_stage(self, stage: &Path) -> Result<(), &'static str> {
        inspect_stage(stage, self).map(|_| ())
    }

    pub(crate) fn notice(self, stage: &Path) -> Option<&'static str> {
        match fs::symlink_metadata(stage) {
            Ok(meta) if meta.is_dir() && !redirected(&meta) => Some(match self {
                Self::Queue => {
                    "Сохранённая очередь открыта. Незавершённая запись будет сохранена отдельно при следующем изменении."
                }
                Self::Studio(_) => {
                    "Незавершённая запись сеанса будет сохранена отдельно при следующей записи."
                }
                Self::Library(_) => {
                    "Незавершённая запись библиотеки будет сохранена отдельно при следующем изменении."
                }
            }),
            Ok(meta) if ordinary_file(&meta) => Some(self.error(OLD)),
            Ok(_) => Some(self.error(UNKNOWN)),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(_) => Some(self.error(IO)),
        }
    }

    pub(crate) fn preserve(self, parent: &Path, stage: &Path) -> Result<(), &'static str> {
        preserve_for(parent, stage, self)
    }

    pub(crate) fn pending(self, stage: &Path) -> Result<Pending, &'static str> {
        Pending::create_for(stage, self)
    }
}

fn redirected(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn ordinary_dir(path: &Path) -> Result<(), &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| IO)?;
    if !meta.is_dir() || redirected(&meta) {
        return Err(IO);
    }
    Ok(())
}

pub(crate) fn ordinary_file(meta: &Metadata) -> bool {
    meta.is_file() && !redirected(meta)
}

pub(crate) struct Lease {
    _file: File,
}

#[cfg(unix)]
fn flock(file: &File, operation: std::ffi::c_int) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn flock(fd: std::ffi::c_int, operation: std::ffi::c_int) -> std::ffi::c_int;
    }
    loop {
        // SAFETY: the caller retains the owned file descriptor for this call.
        if unsafe { flock(file.as_raw_fd(), operation) } == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(unix)]
impl Drop for Lease {
    fn drop(&mut self) {
        // flock is owned by the open file description, not the descriptor.
        // A concurrent fork can temporarily inherit it even with CLOEXEC.
        // Explicit unlock ends this completed transaction immediately,
        // without waiting for inherited/duplicated descriptors to close.
        // Only a successfully acquired Lease reaches this destructor.
        let _ = flock(&self._file, 8); // LOCK_UN
    }
}

impl Lease {
    pub(super) fn acquire(parent: &Path) -> Result<Self, &'static str> {
        Self::acquire_for(parent, Scope::Queue)
    }

    fn acquire_for(parent: &Path, scope: Scope) -> Result<Self, &'static str> {
        ordinary_dir(parent)?;
        let path = parent.join(scope.lease());
        match fs::symlink_metadata(&path) {
            Ok(meta) if ordinary_file(&meta) && meta.len() == 0 => {}
            Ok(_) => return Err(UNKNOWN),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(IO),
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // No other reader/writer/deleter can open this lease until
            // the process exits, including a forced termination.
            options.share_mode(0).custom_flags(0x00200000);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
            #[cfg(target_os = "linux")]
            options.custom_flags(0x20000);
        }
        let file = options.open(&path).map_err(|_| BUSY)?;
        let meta = file.metadata().map_err(|_| IO)?;
        if !ordinary_file(&meta) || meta.len() != 0 {
            return Err(UNKNOWN);
        }
        #[cfg(unix)]
        {
            // LOCK_EX | LOCK_NB; the acquired guard owns the unlock.
            flock(&file, 2 | 4).map_err(|_| BUSY)?;
        }
        #[cfg(not(any(unix, windows)))]
        return Err(IO);
        #[cfg(any(unix, windows))]
        Ok(Self { _file: file })
    }
}

pub(super) fn notice(stage: &Path) -> Option<&'static str> {
    Scope::Queue.notice(stage)
}

// At most one bounded ordinary file, including a partial/zero-byte
// candidate. Its contents are not interpreted as a new authoritative
// queue. Unknown files, links and old regular stages remain untouched.
fn inspect_stage(stage: &Path, scope: Scope) -> Result<bool, &'static str> {
    match fs::symlink_metadata(stage) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(IO),
        Ok(meta) if redirected(&meta) => return Err(UNKNOWN),
        Ok(meta) if meta.is_file() => return Err(OLD),
        Ok(meta) if !meta.is_dir() => return Err(UNKNOWN),
        Ok(_) => {}
    }
    for entry in fs::read_dir(stage).map_err(|_| IO)? {
        let entry = entry.map_err(|_| IO)?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|_| IO)?;
        if entry.file_name() != scope.candidate()
            || !ordinary_file(&meta)
            || meta.len() > scope.limit() as u64
        {
            return Err(UNKNOWN);
        }
    }
    Ok(true)
}

pub(super) fn preserve_interrupted(parent: &Path, stage: &Path) -> Result<(), &'static str> {
    preserve_for(parent, stage, Scope::Queue)
}

fn preserve_for(parent: &Path, stage: &Path, scope: Scope) -> Result<(), &'static str> {
    if !inspect_stage(stage, scope)? {
        return Ok(());
    }
    // New recovery directory is exclusively reserved; the rename cannot
    // overwrite an earlier recovered attempt. No recursive delete, no
    // promotion of a partial queue. Empty reserved dirs also consume a
    // slot after a crash, so this is bounded even across repeated failures.
    for index in 0..MAX_RECOVERIES {
        let archive = parent.join(format!("{}{index:02}", scope.recovery_prefix()));
        match fs::create_dir(&archive) {
            Ok(()) => {
                let result = fs::rename(stage, archive.join("interrupted")).map_err(|_| IO);
                if result.is_err() {
                    let _ = fs::remove_dir(&archive);
                }
                return result;
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return Err(IO),
        }
    }
    Err(FULL)
}

pub(crate) struct Pending {
    stage: PathBuf,
    file: PathBuf,
    scope: Scope,
}

impl Pending {
    pub(super) fn create(stage: &Path) -> Result<Self, &'static str> {
        Self::create_for(stage, Scope::Queue)
    }

    fn create_for(stage: &Path, scope: Scope) -> Result<Self, &'static str> {
        fs::create_dir(stage).map_err(|e| {
            if e.kind() == ErrorKind::AlreadyExists {
                BUSY
            } else {
                IO
            }
        })?;
        Ok(Self {
            stage: stage.to_owned(),
            file: stage.join(scope.candidate()),
            scope,
        })
    }

    pub(crate) fn write(&self, bytes: &[u8]) -> Result<(), &'static str> {
        if bytes.len() > self.scope.limit() {
            return Err(IO);
        }
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&self.file).map_err(|_| IO)?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| IO)?;
        drop(file);
        self.verify(bytes)?;
        sync_directory(&self.stage)
    }

    pub(crate) fn verify(&self, bytes: &[u8]) -> Result<(), &'static str> {
        ordinary_dir(&self.stage)?;
        let before = fs::symlink_metadata(&self.file).map_err(|_| IO)?;
        if !ordinary_file(&before)
            || before.len() != bytes.len() as u64
            || bytes.len() > self.scope.limit()
        {
            return Err(IO);
        }
        let mut file = File::open(&self.file).map_err(|_| IO)?;
        let opened = file.metadata().map_err(|_| IO)?;
        let same = |meta: &Metadata| {
            ordinary_file(meta)
                && meta.len() == before.len()
                && meta.modified().ok() == before.modified().ok()
        };
        if !same(&opened) {
            return Err(IO);
        }
        // Compare with bounded scratch, not another full 32 MiB index.
        let mut scratch = [0; 64 * 1024];
        for block in bytes.chunks(scratch.len()) {
            file.read_exact(&mut scratch[..block.len()])
                .map_err(|_| IO)?;
            if &scratch[..block.len()] != block {
                return Err(IO);
            }
        }
        if file.read(&mut scratch[..1]).map_err(|_| IO)? != 0
            || !same(&file.metadata().map_err(|_| IO)?)
            || !same(&fs::symlink_metadata(&self.file).map_err(|_| IO)?)
        {
            return Err(IO);
        }
        ordinary_dir(&self.stage)
    }

    pub(crate) fn retire_matching(self, bytes: &[u8]) {
        // If write/commit failed and the candidate is partial or replaced,
        // preserve it for the next authorized recovery. Never remove an
        // unexpected member. A published rename leaves an empty directory.
        if self.verify(bytes).is_ok() {
            let _ = fs::remove_file(&self.file);
        }
        if ordinary_dir(&self.stage).is_ok() {
            let _ = fs::remove_dir(&self.stage);
        }
    }

    pub(crate) fn publish(&self, target: &Path, initial: bool) -> Result<(), &'static str> {
        if initial {
            fs::hard_link(&self.file, target).map_err(|_| IO)?;
        } else {
            fs::rename(&self.file, target).map_err(|_| IO)?;
        }
        // Publication has already happened. Do not report the old revision
        // as current because a subsequent directory sync is unsupported.
        let _ = sync_directory(target.parent().ok_or(IO)?);
        Ok(())
    }
}

#[cfg(unix)]
pub(crate) fn sync_directory(path: &Path) -> Result<(), &'static str> {
    File::open(path)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| IO)
}

#[cfg(not(unix))]
pub(crate) fn sync_directory(_: &Path) -> Result<(), &'static str> {
    // File data is synced above. Windows directory flush is not claimed.
    Ok(())
}

#[cfg(all(test, unix))]
mod lease_tests {
    use super::*;

    #[test]
    fn finished_transaction_unlocks_even_with_inherited_open_description() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "pn-queue-inherited-lease-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let first = Lease::acquire(&directory).unwrap();
        // dup and an inherited fork descriptor share the same open file
        // description. Keep it alive past the actual owner's transaction.
        let inherited = first._file.try_clone().unwrap();
        assert_eq!(Lease::acquire(&directory).err(), Some(BUSY));
        drop(first);
        let second = Lease::acquire(&directory).unwrap();
        assert_eq!(Lease::acquire(&directory).err(), Some(BUSY));
        // Closing the old description must not unlock the new owner.
        drop(inherited);
        assert_eq!(Lease::acquire(&directory).err(), Some(BUSY));
        drop(second);
        drop(Lease::acquire(&directory).unwrap());
        fs::remove_dir_all(directory).unwrap();
    }
}
