//! The existing catalog/profile OS-released lease pattern, restricted to the
//! restoration ledger. Keep the empty lock inode; never unlink a waiter's lock.
#[cfg(target_os = "linux")]
use std::fs;
use std::{
    fs::{File, OpenOptions},
    path::Path,
};

const BAD: &str = "Маркер записи журнала восстановления повреждён или подменён.";
const BUSY: &str =
    "Журнал восстановления сейчас записывает другое окно. Повторите после его завершения.";

pub(super) struct Owner {
    file: File,
}

#[cfg(target_os = "linux")]
fn flock(file: &File, operation: i32) -> i32 {
    use std::os::unix::io::AsRawFd;
    unsafe extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    // SAFETY: an owned live descriptor, LOCK_EX|LOCK_NB or LOCK_UN; no pointer.
    unsafe { flock(file.as_raw_fd(), operation) }
}

impl Owner {
    pub(super) fn acquire(directory: &Path) -> Result<Self, String> {
        let path = directory.join("legacy-restored.v1.lock");
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0).custom_flags(0x00200000);
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(0x20000 | 0x800);
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        return Err("Запись журнала на этой ОС не проверена.".into());
        let file = options.open(&path).map_err(|_| BUSY)?;
        #[cfg(target_os = "linux")]
        if flock(&file, 2 | 4) != 0 {
            return Err(BUSY.into());
        }
        let owner = Self { file };
        let metadata = owner.file.metadata().map_err(|_| BAD)?;
        if !metadata.is_file() || metadata.len() != 0 {
            return Err(BAD.into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err(BAD.into());
            }
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            let current = fs::symlink_metadata(path).map_err(|_| BAD)?;
            if !current.is_file()
                || current.dev() != metadata.dev()
                || current.ino() != metadata.ino()
            {
                return Err(BAD.into());
            }
        }
        Ok(owner)
    }
}

#[cfg(target_os = "linux")]
impl Drop for Owner {
    fn drop(&mut self) {
        let _ = flock(&self.file, 8);
    }
}
