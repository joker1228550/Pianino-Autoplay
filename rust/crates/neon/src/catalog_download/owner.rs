//! Same OS-released file lease pattern as session/attempts.rs and the verified
//! profile/switch_lab.rs. Cooperating queue actors lock before Queue::open.
//! The queue's own CAS remains necessary for older writers and other editors.
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
};

const BUSY: &str =
    "Эта очередь уже открыта другим владельцем или недоступна. Дождитесь его завершения.";
const BAD: &str = "Маркер владельца очереди повреждён или подменён. Исходные файлы сохранены.";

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
        let key = super::actor::path_key(directory)?;
        let parent = directory.parent().ok_or(BAD)?;
        // Keep Catalog itself absent so explicit legacy import is still valid.
        fs::create_dir_all(parent).map_err(|_| BUSY)?;
        let hash: String = sha256(key.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = parent.join(format!(".catalog-download-{hash}.lock"));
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
        return Err("Владение очередью на этой ОС не проверено.".into());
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
