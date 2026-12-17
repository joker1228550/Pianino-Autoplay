//! Windows-only persistent P09 session interlock. The exclusive file
//! handle prevents two output owners in the same profile. No process
//! enumeration, input injection, automatic release or automatic restart.
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

const NAME: &str = "active-session.p09";
const ACTIVE: &[u8; 9] = b"PNP09S01A";
const CLEAN: &[u8; 9] = b"PNP09S01C";
const ACKNOWLEDGED: &[u8; 9] = b"PNP09S01R";
const BAD: &str = "Маркер сеанса P09 занят, повреждён или недоступен.";
const INTERRUPTED: &str = "Предыдущий сеанс P09 не закрыт. Проверьте клавиши и звук вручную.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    Ready,
    Interrupted,
    Unavailable,
}

impl RecoveryState {
    pub fn message(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::Interrupted => Some(INTERRUPTED),
            Self::Unavailable => Some(BAD),
        }
    }
}

fn options() -> OpenOptions {
    let mut options = OpenOptions::new();
    // No other process can acquire/read the marker while this owner is
    // alive. Refuse reparse-point handles instead of following them.
    options
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(0x00200000);
    options
}

fn read_state(file: &mut File) -> Result<RecoveryState, &'static str> {
    let metadata = file.metadata().map_err(|_| BAD)?;
    if !metadata.is_file()
        || metadata.file_attributes() & 0x400 != 0
        || metadata.len() != ACTIVE.len() as u64
    {
        return Err(BAD);
    }
    let mut bytes = [0; ACTIVE.len()];
    file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    file.read_exact(&mut bytes).map_err(|_| BAD)?;
    match &bytes {
        ACTIVE => Ok(RecoveryState::Interrupted),
        CLEAN | ACKNOWLEDGED => Ok(RecoveryState::Ready),
        _ => Err(BAD),
    }
}

fn write_state(file: &mut File, bytes: &[u8; 9]) -> Result<(), &'static str> {
    file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    file.write_all(bytes).map_err(|_| BAD)?;
    file.set_len(bytes.len() as u64).map_err(|_| BAD)?;
    file.sync_all().map_err(|_| BAD)
}

/// No file is created while the UI merely checks the status.
pub fn status(root: &Path) -> RecoveryState {
    if !root.is_absolute() {
        return RecoveryState::Unavailable;
    }
    match options().open(root.join(NAME)) {
        Ok(mut file) => read_state(&mut file).unwrap_or(RecoveryState::Unavailable),
        Err(error) if error.kind() == ErrorKind::NotFound => RecoveryState::Ready,
        Err(_) => RecoveryState::Unavailable,
    }
}

/// Only after an explicit manual verification. Acknowledgment is not a
/// claim that the old owner reset audio or released keys. Never clear a
/// marker held by another running process or an unknown/corrupt file.
pub fn acknowledge(root: &Path, approved: bool) -> Result<(), &'static str> {
    if !approved || !root.is_absolute() {
        return Err(INTERRUPTED);
    }
    let mut file = options().open(root.join(NAME)).map_err(|_| BAD)?;
    if read_state(&mut file)? != RecoveryState::Interrupted {
        return Err(BAD);
    }
    write_state(&mut file, ACKNOWLEDGED)
}

pub struct Lease {
    file: File,
}

impl Lease {
    /// Write and flush the active record before preparing ANY endpoint
    /// or accepting input. Dropping the lease never marks it clean.
    pub fn begin(root: &Path) -> Result<Self, &'static str> {
        if !root.is_absolute() {
            return Err(BAD);
        }
        fs::create_dir_all(root).map_err(|_| BAD)?;
        let path = root.join(NAME);
        let mut file = match options().create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                let mut file = options().open(&path).map_err(|_| BAD)?;
                if read_state(&mut file)? != RecoveryState::Ready {
                    return Err(INTERRUPTED);
                }
                file
            }
            Err(_) => return Err(BAD),
        };
        write_state(&mut file, ACTIVE)?;
        Ok(Self { file })
    }

    /// Keep the exclusive handle until the worker also finishes its
    /// receipt. Only a confirmed cleanup may mark this record clean.
    pub fn finish(&mut self, confirmed: bool) -> Result<(), &'static str> {
        if !confirmed {
            return Err(INTERRUPTED);
        }
        write_state(&mut self.file, CLEAN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::test_fs::TestDir;

    #[test]
    fn owned_marker_blocks_parallel_owner_and_ack_then_requires_manual_recovery() {
        let root = TestDir::new("p09-marker");
        assert_eq!(status(&root.0), RecoveryState::Ready);
        let mut lease = Lease::begin(&root.0).unwrap();
        assert_eq!(status(&root.0), RecoveryState::Unavailable);
        assert!(Lease::begin(&root.0).is_err());
        assert!(acknowledge(&root.0, true).is_err());
        assert!(lease.finish(false).is_err());
        drop(lease);
        assert_eq!(status(&root.0), RecoveryState::Interrupted);
        assert!(Lease::begin(&root.0).is_err());
        assert!(acknowledge(&root.0, false).is_err());
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), ACTIVE);
        acknowledge(&root.0, true).unwrap();
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), ACKNOWLEDGED);
        assert_eq!(status(&root.0), RecoveryState::Ready);
        let mut lease = Lease::begin(&root.0).unwrap();
        lease.finish(true).unwrap();
        drop(lease);
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), CLEAN);
        assert_eq!(status(&root.0), RecoveryState::Ready);
    }

    #[test]
    fn malformed_marker_is_not_rewritten_by_start_or_acknowledgment() {
        let root = TestDir::new("p09-marker-corrupt");
        let path = root.file(NAME, b"PNP09S01");
        assert_eq!(status(&root.0), RecoveryState::Unavailable);
        assert!(Lease::begin(&root.0).is_err());
        assert!(acknowledge(&root.0, true).is_err());
        assert_eq!(fs::read(path).unwrap(), b"PNP09S01");
    }
}
