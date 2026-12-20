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
#[path = "covers/tests.rs"]
mod tests;

const MAGIC: &[u8; 8] = b"PNCOVER1";
// Keep all local and hidden choices byte-identical to M1.55. Only network
// choices have a length-prefixed UTF-8 label between the header and PNG.
const WITH_ORIGIN: &[u8; 8] = b"PNCOVER2";
const MAX_ORIGIN: usize = 4096;
const INVALID_ORIGIN: &str = "Проверьте источник обложки.";
const MAX_PNG: usize = 2 * MIB;
const HEADER: usize = 8 + 8 + 32 + 1;
const BAD: &str = "Повреждены сохранённые данные обложки.";
const BUSY: &str = "Обложка уже сохраняется. Повторите попытку позже.";
const INVALID: &str = "Нужна обложка PNG до 512 пикселей и 2 МиБ.";
const REDIRECT: &str = "В папке обложек не поддерживаются ссылки и перенаправления.";
pub(crate) const ARCHIVE_ORIGIN: &str = "Архив · выбрано вручную";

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

#[derive(Debug, PartialEq, Eq)]
struct Choice {
    stored: Stored,
    origin: Option<String>,
}

// Origin is a local, display-only label. It is never a download target.
// Do not persist the URL, query parameters or credentials of a direct image.
fn valid_origin(label: &str) -> bool {
    if label.len() > MAX_ORIGIN || label.chars().any(char::is_control) {
        return false;
    }
    if label == ARCHIVE_ORIGIN {
        return true;
    }
    if let Some(host) = label
        .strip_prefix("Изображение страницы · ")
        .or_else(|| label.strip_prefix("Страница · "))
    {
        return matches!(
            host,
            "onlinesequencer.net"
                | "www.onlinesequencer.net"
                | "virtualpiano.net"
                | "www.virtualpiano.net"
        );
    }
    if let Some(host) = label.strip_prefix("HTTPS · ") {
        return host.len() <= 253
            && host.rsplit_once('.').is_some_and(|(_, tld)| {
                tld.bytes().any(|b| b.is_ascii_alphabetic())
                    && !matches!(
                        tld.to_ascii_lowercase().as_str(),
                        "internal" | "local" | "localhost"
                    )
            })
            && host.split('.').all(|part| {
                (1..=63).contains(&part.len())
                    && !part.starts_with('-')
                    && !part.ends_with('-')
                    && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            });
    }
    let Some((credit, id)) = label
        .strip_prefix("MusicBrainz · ")
        .and_then(|s| s.rsplit_once(" · "))
    else {
        return false;
    };
    !credit.trim().is_empty()
        && !credit.contains("://")
        && id.len() == 36
        && id != "00000000-0000-0000-0000-000000000000"
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

fn record(
    song: &Song,
    mode: Mode,
    png: Option<&[u8]>,
    origin: Option<&str>,
) -> Result<Vec<u8>, String> {
    if origin.is_some_and(|s| mode != Mode::Manual || !valid_origin(s)) {
        return Err(INVALID_ORIGIN.into());
    }
    let mut data = Vec::new();
    data.extend(if origin.is_some() { WITH_ORIGIN } else { MAGIC });
    data.extend(song.id.to_le_bytes());
    data.extend(song.digest);
    match (mode, png) {
        (Mode::Auto, None) => return Ok(Vec::new()),
        (Mode::Manual, Some(bytes)) if valid_png(bytes) => {
            data.push(1);
            if let Some(label) = origin {
                data.extend((label.len() as u16).to_le_bytes());
                data.extend(label.as_bytes());
            }
            data.extend(bytes);
        }
        (Mode::Hidden, None) => data.push(2),
        _ => return Err(INVALID.into()),
    }
    data.extend(sha256(&data));
    Ok(data)
}

fn parse(song: &Song, data: &[u8]) -> Result<Choice, String> {
    if data.len() < HEADER + 32 {
        return Err(BAD.into());
    }
    let (body, checksum) = data.split_at(data.len() - 32);
    if body[8..16] != song.id.to_le_bytes()
        || body[16..48] != song.digest
        || sha256(body) != checksum
    {
        return Err(BAD.into());
    }
    let mut payload = &body[HEADER..];
    let origin = match &body[..8] {
        magic if magic == MAGIC => None,
        magic if magic == WITH_ORIGIN && body[48] == 1 => {
            let (length, rest) = payload.split_first_chunk::<2>().ok_or(BAD)?;
            let n = usize::from(u16::from_le_bytes(*length));
            let (raw, png) = rest.split_at_checked(n).ok_or(BAD)?;
            let label = std::str::from_utf8(raw).map_err(|_| BAD)?;
            if !valid_origin(label) {
                return Err(BAD.into());
            }
            payload = png;
            Some(label.to_owned())
        }
        _ => return Err(BAD.into()),
    };
    let stored = match body[48] {
        1 if valid_png(payload) => Stored {
            mode: Mode::Manual,
            bytes: Some(payload.to_vec()),
        },
        2 if payload.is_empty() => Stored {
            mode: Mode::Hidden,
            bytes: None,
        },
        _ => return Err(BAD.into()),
    };
    Ok(Choice { stored, origin })
}

fn choice(dir: &Path, song: &Song) -> Result<Option<Choice>, String> {
    require_dir(dir)?;
    let path = file(dir, song);
    if !exists(path.parent().ok_or(IO)?, true)? || !exists(&path, false)? {
        return Ok(None);
    }
    let raw = read(&path, HEADER + 2 + MAX_ORIGIN + MAX_PNG + 32)?;
    parse(song, &raw).map(Some)
}

pub(super) fn override_for(dir: &Path, song: &Song) -> Result<Option<Stored>, String> {
    Ok(choice(dir, song)?.map(|c| c.stored))
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn origin(dir: &Path, song: &Song) -> Result<Option<String>, String> {
    Ok(choice(dir, song)?.and_then(|c| c.origin))
}

enum Archived {
    Absent,
    Chosen(Vec<u8>),
    Unverified(Vec<u8>),
    Hidden(Vec<u8>),
}

fn archived(dir: &Path, song: &Song) -> Result<Archived, String> {
    require_dir(dir)?;
    let track = attached_track(dir, song)?;
    let Some(hash) = track.cover else {
        return Ok(Archived::Absent);
    };
    // Validate the retained attachment even when it is not selected for display.
    // An unknown role must not turn corruption into a successful empty cover.
    let bytes = attached_cover(song, hash, MAX_PNG)?;
    Ok(if track.cover_hidden() {
        Archived::Hidden(bytes)
    } else if track.cover_was_chosen() {
        Archived::Chosen(bytes)
    } else {
        Archived::Unverified(bytes)
    })
}

pub(crate) fn automatic(dir: &Path, song: &Song) -> Result<Option<Vec<u8>>, String> {
    Ok(match archived(dir, song)? {
        Archived::Chosen(bytes) => Some(bytes),
        Archived::Absent | Archived::Unverified(_) | Archived::Hidden(_) => None,
    })
}

/// Explicit preview only. A legacy automatic attachment has no verified art
/// role, so it becomes a manual draft and is published only by a later Apply.
/// Its original image bytes and portable metadata remain in the archive.
pub(crate) fn archive_preview(dir: &Path, song: &Song) -> Result<(Stored, Option<String>), String> {
    let (mode, bytes, origin) = match archived(dir, song)? {
        Archived::Absent => (Mode::Auto, None, None),
        Archived::Chosen(bytes) => (Mode::Auto, Some(bytes), None),
        Archived::Unverified(bytes) | Archived::Hidden(bytes) => {
            (Mode::Manual, Some(bytes), Some(ARCHIVE_ORIGIN.to_owned()))
        }
    };
    Ok((Stored { mode, bytes }, origin))
}

pub(crate) fn load(dir: &Path, song: &Song) -> Result<Stored, String> {
    load_with_origin(dir, song).map(|(stored, _)| stored)
}

// A concurrent edit cannot pair one cover with another one's attribution.
pub(crate) fn load_with_origin(
    dir: &Path,
    song: &Song,
) -> Result<(Stored, Option<String>), String> {
    if let Some(c) = choice(dir, song)? {
        return Ok((c.stored, c.origin));
    }
    Ok((
        Stored {
            mode: Mode::Auto,
            bytes: automatic(dir, song)?,
        },
        None,
    ))
}

pub(crate) fn save_cancelable(
    dir: &Path,
    song: &Song,
    mode: Mode,
    png: Option<&[u8]>,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    save_with_origin(dir, song, mode, png, None, cancelled)
}

pub(crate) fn save_with_origin(
    dir: &Path,
    song: &Song,
    mode: Mode,
    png: Option<&[u8]>,
    origin: Option<&str>,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    check(cancelled)?;
    require_dir(dir)?;
    let next = record(song, mode, png, origin)?;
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
    let old = choice(dir, song)?;
    if old.as_ref().map(|c| c.stored.mode).unwrap_or_default() == mode
        && old.as_ref().and_then(|c| c.stored.bytes.as_deref()) == png
        && old.as_ref().and_then(|c| c.origin.as_deref()) == origin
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
        if choice(dir, song)? != old {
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
