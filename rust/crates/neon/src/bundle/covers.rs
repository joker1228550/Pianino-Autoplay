//! Each local choice is a single checksummed file keyed by the song ID and
//! the last accepted content digest. The original import is never modified.
use super::{CHANGED, IO, MIB, attached_cover, attached_track, check, create, hex, image, read};
use crate::library::{self, Library, Song};
use pianino_midi::project_file::sha256;
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[cfg(test)]
mod tests;

const MAGIC: &[u8; 8] = b"PNCOVER1";
const MAX_PNG: usize = 2 * MIB;
const HEADER: usize = 8 + 8 + 32 + 1;
const BAD: &str = "Повреждены сохранённые данные обложки.";
const BUSY: &str = "Обложка уже сохраняется. Повторите попытку позже.";
const INVALID: &str = "Нужна обложка PNG до 512 пикселей и 2 МиБ.";
const REDIRECT: &str = "В папке обложек не поддерживаются ссылки и перенаправления.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Mode {
    #[default]
    Auto,
    Manual,
    Hidden,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Stored {
    pub mode: Mode,
    pub bytes: Option<Vec<u8>>,
}

// An absent settings folder is the normal case. Never create it on read.
fn exists(path: &Path, directory: bool) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(REDIRECT.into());
                }
            }
            if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
                return Err(REDIRECT.into());
            }
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(IO.into()),
    }
}

pub(super) fn require_dir(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || !exists(path, true)? {
        return Err(IO.into());
    }
    Ok(())
}

fn file(dir: &Path, song: &Song) -> PathBuf {
    dir.join("pn-covers")
        .join(format!("{}-{}.pncover", song.id, hex(&song.digest)))
}

// The worker has already decoded and normalized the source. Validate the
// bounded PNG container again at the storage boundary, including on reload.
fn valid_png(bytes: &[u8]) -> bool {
    (24..=MAX_PNG).contains(&bytes.len())
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && image::size(bytes).is_some_and(|(w, h)| w <= 512 && h <= 512)
}

fn record(song: &Song, mode: Mode, png: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    data.extend(MAGIC);
    data.extend(song.id.to_le_bytes());
    data.extend(song.digest);
    match (mode, png) {
        (Mode::Auto, None) => return Ok(Vec::new()),
        (Mode::Manual, Some(bytes)) if valid_png(bytes) => {
            data.push(1);
            data.extend(bytes);
        }
        (Mode::Hidden, None) => data.push(2),
        _ => return Err(INVALID.into()),
    }
    data.extend(sha256(&data));
    Ok(data)
}

fn parse(song: &Song, data: &[u8]) -> Result<Stored, String> {
    if data.len() < HEADER + 32 {
        return Err(BAD.into());
    }
    let (body, checksum) = data.split_at(data.len() - 32);
    if &body[..8] != MAGIC
        || body[8..16] != song.id.to_le_bytes()
        || body[16..48] != song.digest
        || sha256(body) != checksum
    {
        return Err(BAD.into());
    }
    let png = &body[HEADER..];
    match body[48] {
        1 if valid_png(png) => Ok(Stored {
            mode: Mode::Manual,
            bytes: Some(png.to_vec()),
        }),
        2 if png.is_empty() => Ok(Stored {
            mode: Mode::Hidden,
            bytes: None,
        }),
        _ => Err(BAD.into()),
    }
}

pub(super) fn override_for(dir: &Path, song: &Song) -> Result<Option<Stored>, String> {
    require_dir(dir)?;
    let path = file(dir, song);
    if !exists(path.parent().ok_or(IO)?, true)? || !exists(&path, false)? {
        return Ok(None);
    }
    let raw = read(&path, HEADER + MAX_PNG + 32)?;
    parse(song, &raw).map(Some)
}

pub(crate) fn automatic(dir: &Path, song: &Song) -> Result<Option<Vec<u8>>, String> {
    require_dir(dir)?;
    let track = attached_track(dir, song)?;
    if track.cover_hidden() {
        return Ok(None);
    }
    track
        .cover
        .map(|hash| attached_cover(song, hash, MAX_PNG))
        .transpose()
}

pub(crate) fn load(dir: &Path, song: &Song) -> Result<Stored, String> {
    if let Some(choice) = override_for(dir, song)? {
        return Ok(choice);
    }
    Ok(Stored {
        mode: Mode::Auto,
        bytes: automatic(dir, song)?,
    })
}

pub(crate) fn save_cancelable(
    dir: &Path,
    song: &Song,
    mode: Mode,
    png: Option<&[u8]>,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    check(cancelled)?;
    require_dir(dir)?;
    let next = record(song, mode, png)?;
    // Never reinterpret a preview after a different process has moved,
    // removed or updated the song. Metadata-only edits are harmless.
    let lib = Library::open(dir.to_path_buf())?;
    if !lib
        .songs()
        .iter()
        .any(|s| s.id == song.id && s.digest == song.digest && s.path == song.path)
        || !library::source_matches(song)
    {
        return Err(CHANGED.into());
    }
    if mode == Mode::Auto {
        // Failure to read the archived original must not discard a valid override.
        automatic(dir, song)?;
    }
    let old = override_for(dir, song)?;
    if old.as_ref().map(|r| r.mode).unwrap_or_default() == mode
        && old.as_ref().and_then(|r| r.bytes.as_deref()) == png
    {
        return check(cancelled);
    }
    let path = file(dir, song);
    let parent = path.parent().ok_or(IO)?;
    if let Err(e) = fs::create_dir(parent)
        && e.kind() != ErrorKind::AlreadyExists
    {
        return Err(IO.into());
    }
    require_dir(parent)?;
    let stage = path.with_extension("writing");
    check(cancelled)?;
    // Only one cooperating writer can own this stage. A stale or foreign
    // stage is never truncated or deleted. Auto uses an empty lock file.
    create(&stage, &next).map_err(|e| {
        if e == super::EXISTS {
            BUSY.to_owned()
        } else {
            e
        }
    })?;
    let result = (|| {
        lib.verify_current()?;
        if override_for(dir, song)? != old {
            return Err(CHANGED.into());
        }
        if old.is_some()
            && fs::symlink_metadata(&path)
                .map_err(|_| IO)?
                .permissions()
                .readonly()
        {
            return Err(IO.into());
        }
        check(cancelled)?;
        if mode == Mode::Auto {
            fs::remove_file(&path)
        } else if old.is_some() {
            fs::rename(&stage, &path)
        } else {
            fs::hard_link(&stage, &path)
        }
        .map_err(|_| IO.to_owned())
    })();
    if result.is_err() || old.is_none() || mode == Mode::Auto {
        let _ = fs::remove_file(stage);
    }
    result
}
