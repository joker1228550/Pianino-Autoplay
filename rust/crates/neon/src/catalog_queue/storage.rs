use super::{Error, FILE_NAME, MAX_BYTES, Result, check};
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fingerprint {
    length: usize,
    hash: [u8; 32],
}

impl Fingerprint {
    pub(super) fn of(bytes: &[u8]) -> Self {
        Self {
            length: bytes.len(),
            hash: sha256(bytes),
        }
    }
}

pub(super) fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Error::Io),
    };
    if !metadata.is_file() || metadata.len() > MAX_BYTES as u64 {
        return Err(Error::Invalid);
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| Error::Io)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Io)?;
    if bytes.len() > MAX_BYTES {
        return Err(Error::Invalid);
    }
    Ok(Some(bytes))
}

pub(super) struct Store {
    path: PathBuf,
}

impl Store {
    pub(super) fn new(directory: &Path) -> Self {
        Self {
            path: directory.join(FILE_NAME),
        }
    }
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
    pub(super) fn read(&self) -> Result<Option<Vec<u8>>> {
        read(&self.path)
    }
    pub(super) fn backup_path(&self) -> PathBuf {
        self.path.with_file_name(format!("{FILE_NAME}.bak"))
    }
    pub(super) fn stage_path(&self) -> PathBuf {
        self.path
            .with_file_name(format!("{FILE_NAME}.queue-writing"))
    }
    pub(super) fn backup_exists(&self) -> Result<bool> {
        match fs::symlink_metadata(self.backup_path()) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(Error::Io),
        }
    }

    pub(super) fn commit(
        &self,
        bytes: &[u8],
        expected: Option<Fingerprint>,
        cancel: &AtomicBool,
    ) -> Result<Fingerprint> {
        self.commit_with_hook(bytes, expected, cancel, || Ok(()))
    }

    // A fixed create-new staging name serializes cooperating writers. Recheck
    // the exact source fingerprint immediately before rename, including when
    // the original source was absent. Never truncate a primary or a .bak.
    pub(super) fn commit_with_hook(
        &self,
        bytes: &[u8],
        expected: Option<Fingerprint>,
        cancel: &AtomicBool,
        before_replace: impl FnOnce() -> Result<()>,
    ) -> Result<Fingerprint> {
        check(cancel)?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::Invalid);
        }
        if self.read()?.as_deref().map(Fingerprint::of) != expected {
            return Err(Error::Changed);
        }
        let parent = self.path.parent().ok_or(Error::Io)?;
        fs::create_dir_all(parent).map_err(|_| Error::Io)?;
        let stage = self.stage_path();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&stage)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    Error::Busy
                } else {
                    Error::Io
                }
            })?;
        let result = (|| {
            check(cancel)?;
            file.write_all(bytes)
                .and_then(|()| file.sync_all())
                .map_err(|_| Error::Io)?;
            drop(file);
            before_replace()?;
            check(cancel)?;
            if self.read()?.as_deref().map(Fingerprint::of) != expected {
                return Err(Error::Changed);
            }
            fs::rename(&stage, &self.path).map_err(|_| Error::Io)?;
            Ok(Fingerprint::of(bytes))
        })();
        if result.is_err() {
            let _ = fs::remove_file(stage);
        }
        result
    }
}
