use super::{Error, Kind, MAX_BYTES, Result, check};
use crate::acapella::metadata_writer::{Fault, Layout, Writer, read_record};
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, OpenOptions},
    io::Write,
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

fn storage_error(error: Fault) -> Error {
    match error {
        Fault::Busy | Fault::Full => Error::Busy,
        Fault::Conflict => Error::Changed,
        Fault::Unknown => Error::Invalid,
        Fault::Io => Error::Io,
    }
}

pub(super) fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let bytes = read_record(path, MAX_BYTES).map_err(storage_error)?;
    if bytes.as_ref().is_some_and(|raw| raw.len() > MAX_BYTES) {
        return Err(Error::Invalid);
    }
    Ok(bytes)
}

pub(super) struct Store {
    path: PathBuf,
    kind: Kind,
    peer: Option<(PathBuf, Option<Fingerprint>)>,
}

impl Store {
    pub(super) fn new(directory: &Path) -> Self {
        Self::for_kind(directory, Kind::OnlineSequencer)
    }
    pub(super) fn for_kind(directory: &Path, kind: Kind) -> Self {
        Self {
            path: directory.join(kind.file_name()),
            kind,
            peer: None,
        }
    }
    pub(super) fn guard_peer(&mut self, path: &Path, expected: Option<Fingerprint>) {
        self.peer = Some((path.to_owned(), expected));
    }
    fn verify_peer(&self) -> Result<()> {
        if let Some((path, expected)) = &self.peer
            && read(path)?.as_deref().map(Fingerprint::of) != *expected
        {
            return Err(Error::Changed);
        }
        Ok(())
    }
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
    pub(super) fn read(&self) -> Result<Option<Vec<u8>>> {
        read(&self.path)
    }
    pub(super) fn backup_path(&self) -> PathBuf {
        self.path
            .with_file_name(format!("{}.bak", self.kind.file_name()))
    }
    pub(super) fn stage_path(&self) -> PathBuf {
        self.path
            .with_file_name(format!("{}.queue-writing", self.kind.file_name()))
    }
    pub(super) fn available(&self) -> Result<()> {
        Layout::CatalogQueue
            .check_stage(&self.path)
            .map_err(storage_error)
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

    // One native lease covers both provider records. An old regular stage is
    // never reclaimed; an owned crash stage is archived before a new write.
    pub(super) fn commit_with_hook(
        &self,
        bytes: &[u8],
        expected: Option<Fingerprint>,
        cancel: &AtomicBool,
        before_replace: impl FnOnce() -> Result<()>,
    ) -> Result<Fingerprint> {
        check(cancel)?;
        self.verify_peer()?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::Invalid);
        }
        if self.read()?.as_deref().map(Fingerprint::of) != expected {
            return Err(Error::Changed);
        }
        let path = std::path::absolute(&self.path).map_err(|_| Error::Io)?;
        let mut writer =
            Writer::begin_with(&path, MAX_BYTES, Layout::CatalogQueue).map_err(storage_error)?;
        self.verify_peer()?;
        let current = writer.current().map_err(storage_error)?;
        if current.as_deref().map(Fingerprint::of) != expected {
            return Err(Error::Changed);
        }
        let result = (|| {
            check(cancel)?;
            writer.prepare(current.as_deref()).map_err(storage_error)?;
            writer.write_candidate(bytes).map_err(storage_error)?;
            before_replace()?;
            check(cancel)?;
            self.verify_peer()?;
            writer
                .commit_candidate(bytes, current.as_deref())
                .map_err(storage_error)?;
            Ok(Fingerprint::of(bytes))
        })();
        if result.is_err() {
            writer.discard_candidate(bytes);
        }
        result
    }

    /// The caller exclusively created this new destination directory.
    /// Keep the existing copy format (no lease inside a detached copy), and
    /// publish only through a no-replace hard link.
    pub(super) fn commit_detached(
        &self,
        bytes: &[u8],
        cancel: &AtomicBool,
        verify_source: impl FnOnce() -> Result<()>,
    ) -> Result<Fingerprint> {
        check(cancel)?;
        if bytes.len() > MAX_BYTES || self.read()?.is_some() {
            return Err(Error::Invalid);
        }
        let stage = self.stage_path();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&stage)
            .map_err(|_| Error::Io)?;
        let result = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = (|| {
            result.map_err(|_| Error::Io)?;
            verify_source()?;
            check(cancel)?;
            if read(&stage)?.as_deref() != Some(bytes) || self.read()?.is_some() {
                return Err(Error::Changed);
            }
            fs::hard_link(&stage, &self.path).map_err(|_| Error::Io)?;
            Ok(Fingerprint::of(bytes))
        })();
        if read(&stage).ok().flatten().as_deref() == Some(bytes) {
            let _ = fs::remove_file(stage);
        }
        result
    }
}
