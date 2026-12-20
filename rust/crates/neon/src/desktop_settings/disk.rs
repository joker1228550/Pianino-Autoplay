//! Shared bounded read and exclusive, same-directory settings publication.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub(crate) struct Errors {
    pub bad: &'static str,
    pub io: &'static str,
    pub changed: &'static str,
    pub busy: &'static str,
}

fn missing_below_directory(path: &Path, errors: Errors) -> Result<(), &'static str> {
    // Windows can report ERROR_PATH_NOT_FOUND when an intermediate component
    // is a regular file. That is not a missing preference in a usable profile.
    // A genuinely absent directory chain remains a valid read-only first run.
    for parent in path
        .ancestors()
        .skip(1)
        .filter(|p| !p.as_os_str().is_empty())
    {
        match fs::symlink_metadata(parent) {
            Ok(_) => {
                return fs::metadata(parent)
                    .map_err(|_| errors.io)
                    .and_then(|metadata| metadata.is_dir().then_some(()).ok_or(errors.io));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(errors.io),
        }
    }
    Ok(())
}

pub(crate) fn read(
    path: &Path,
    limit: usize,
    errors: Errors,
) -> Result<Option<Vec<u8>>, &'static str> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            missing_below_directory(path, errors)?;
            return Ok(None);
        }
        Err(_) => return Err(errors.io),
    };
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err(errors.bad);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(errors.bad);
        }
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| errors.io)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| errors.io)?;
    if bytes.len() > limit {
        return Err(errors.bad);
    }
    Ok(Some(bytes))
}

/// Only the writer which created the sentinel may remove it. A previous crash
/// keeps its sentinel and requires the same explicit recovery as before.
pub(crate) fn publish<T>(
    path: &Path,
    limit: usize,
    errors: Errors,
    change: impl FnOnce(Option<&[u8]>) -> Result<(Vec<u8>, T), &'static str>,
    guard: impl Fn() -> Result<(), &'static str>,
) -> Result<T, &'static str> {
    guard()?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(errors.io)?;
    fs::create_dir_all(parent).map_err(|_| errors.io)?;
    let mut stage = path.as_os_str().to_owned();
    stage.push(".writing");
    let stage = PathBuf::from(stage);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stage)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                errors.busy
            } else {
                errors.io
            }
        })?;
    let result = (|| {
        let before = read(path, limit, errors)?;
        let (bytes, value) = change(before.as_deref())?;
        if bytes.len() > limit {
            return Err(errors.bad);
        }
        guard()?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| errors.io)?;
        drop(file);
        if read(path, limit, errors)? != before {
            return Err(errors.changed);
        }
        guard()?;
        fs::rename(&stage, path).map_err(|_| errors.io)?;
        Ok(value)
    })();
    if result.is_err() {
        let _ = fs::remove_file(stage);
    }
    result
}
