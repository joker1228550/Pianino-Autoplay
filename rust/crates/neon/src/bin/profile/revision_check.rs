//! Verify a detached revision after restart, from an independently supplied
//! manifest SHA-256. This neither reads nor changes the active profile.
use super::{destination, hex, legacy_preservation, probe, settings_review};
use crate::{State, checked_path, shortcut_bindings::Bindings, verify};
use pianino_midi::project_file::sha256;
use pianino_neon::notifications::{LEGACY_UI_FILE, LEGACY_UI_LIMIT, validate_legacy_preferences};
use std::{collections::HashSet, path::Path};

const BAD: &str = "Манифест ревизии неполон, неизвестен или повреждён.";
const LIMIT: u64 = 160 * 1024 * 1024;

pub(super) fn hash(value: &str) -> Result<[u8; 32], &'static str> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(BAD);
    }
    let mut result = [0; 32];
    for (i, byte) in result.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[2 * i..2 * i + 2], 16).map_err(|_| BAD)?;
    }
    Ok(result)
}

fn field<'a>(line: Option<&'a str>, prefix: &str) -> Result<&'a str, &'static str> {
    line.and_then(|value| value.strip_prefix(prefix)).ok_or(BAD)
}

fn sized(value: &str, max: u64) -> Result<u64, &'static str> {
    let n: u64 = value.parse().map_err(|_| BAD)?;
    if n == 0 || n > max || n.to_string() != value {
        return Err(BAD);
    }
    Ok(n)
}

struct Receipt {
    root: destination::Files,
    songs: destination::Files,
    plan: [u8; 32],
    shortcut: [u8; 32],
    shortcut_size: u64,
    review: Option<(u64, [u8; 32])>,
    ui_preferences: Option<(u64, [u8; 32])>,
    preservation: Option<(u64, [u8; 32])>,
    digests: HashSet<[u8; 32]>,
    library: Option<(u64, [u8; 32])>,
}

fn parse(bytes: &[u8]) -> Result<Receipt, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
    if !text.ends_with('\n') || text.contains('\r') {
        return Err(BAD);
    }
    let mut lines = text.lines().peekable();
    let version = match lines.next() {
        Some("PIANINO-INACTIVE-REVISION-2") => 2,
        Some("PIANINO-INACTIVE-REVISION-3") => 3,
        Some("PIANINO-INACTIVE-REVISION-4") => 4,
        Some("PIANINO-INACTIVE-REVISION-5") => 5,
        _ => return Err(BAD),
    };
    let plan = hash(field(lines.next(), "plan=")?)?;
    let shortcut = hash(field(lines.next(), "shortcuts.sha256=")?)?;
    let shortcut_size = sized(field(lines.next(), "shortcuts.bytes=")?, 4096)?;
    let mut budget = LIMIT - shortcut_size;
    let mut root = destination::Files::default();
    let mut songs = destination::Files::default();
    root.record_hash("shortcuts.v1", shortcut_size, shortcut)?;
    let review = if version >= 3 {
        let row = field(lines.next(), "settings_review.sha256=")?;
        let (digest, size) = row.split_once("; bytes=").ok_or(BAD)?;
        let size = sized(size, settings_review::LIMIT)?;
        let digest = hash(digest)?;
        budget = budget.checked_sub(size).ok_or(BAD)?;
        root.record_hash(settings_review::NAME, size, digest)?;
        Some((size, digest))
    } else {
        None
    };
    let ui_preferences = if version >= 5 && lines.peek() == Some(&"ui=absent") {
        lines.next();
        None
    } else if version >= 4 {
        let row = field(lines.next(), "ui.sha256=")?;
        let (digest, size) = row.split_once("; bytes=").ok_or(BAD)?;
        let size = sized(size, LEGACY_UI_LIMIT as u64)?;
        let digest = hash(digest)?;
        budget = budget.checked_sub(size).ok_or(BAD)?;
        root.record_hash(LEGACY_UI_FILE, size, digest)?;
        Some((size, digest))
    } else {
        None
    };
    let preservation = if version >= 5 {
        let row = field(lines.next(), "preservation.sha256=")?;
        let (digest, size) = row.split_once("; bytes=").ok_or(BAD)?;
        let size = sized(size, legacy_preservation::LIMIT)?;
        let digest = hash(digest)?;
        budget = budget.checked_sub(size).ok_or(BAD)?;
        root.record_hash(legacy_preservation::NAME, size, digest)?;
        Some((size, digest))
    } else {
        None
    };
    if lines
        .peek()
        .is_some_and(|l| l.starts_with("active_library="))
    {
        hash(field(lines.next(), "active_library=preserved; sha256=")?)?;
    }
    let library = lines.next().ok_or(BAD)?;
    let library = if library != "library=deferred" {
        let value = library
            .strip_prefix("library=portable; sha256=")
            .ok_or(BAD)?;
        let (digest, size) = value.split_once("; bytes=").ok_or(BAD)?;
        let size = sized(size, LIMIT)?;
        budget = budget.checked_sub(size).ok_or(BAD)?;
        let digest = hash(digest)?;
        root.record_hash("library.pianino.zip", size, digest)?;
        Some((size, digest))
    } else {
        None
    };

    let mut digests = HashSet::new();
    while lines.peek().is_some_and(|l| l.starts_with("file=")) {
        let value = field(lines.next(), "file=")?;
        let (name, size) = value.split_once("; bytes=").ok_or(BAD)?;
        let (stem, ext) = name.split_once('.').ok_or(BAD)?;
        if !matches!(ext, "mid" | "autoplay") {
            return Err(BAD);
        }
        let digest = hash(stem)?;
        if digests.len() >= 10_000 || !digests.insert(digest) {
            return Err(BAD);
        }
        let size = sized(size, 16 * 1024 * 1024)?;
        budget = budget.checked_sub(size).ok_or(BAD)?;
        songs.record_hash(name, size, digest)?;
    }
    let mut named = HashSet::new();
    let mut names = HashSet::new();
    while lines.peek().is_some_and(|l| l.starts_with("source=")) {
        let value = field(lines.next(), "source=")?;
        let (name, digest) = value.rsplit_once("; sha256=").ok_or(BAD)?;
        if !name.starts_with('"') || !name.ends_with('"') || !names.insert(name) {
            return Err(BAD);
        }
        let digest = hash(digest)?;
        if !digests.contains(&digest) || names.len() > 10_000 {
            return Err(BAD);
        }
        named.insert(digest);
    }
    if named != digests
        || field(lines.next(), "root_files.sha256=")? != root.fingerprint()
        || field(lines.next(), "song_files.sha256=")? != songs.fingerprint()
        || lines.next().is_some()
    {
        return Err(BAD);
    }
    Ok(Receipt {
        root,
        songs,
        plan,
        shortcut,
        shortcut_size,
        review,
        ui_preferences,
        preservation,
        digests,
        library,
    })
}

pub(super) struct Verified {
    pub plan: [u8; 32],
    pub shortcuts: Vec<u8>,
    pub settings_review: Option<Vec<u8>>,
    pub ui_preferences: Option<Vec<u8>>,
    pub preservation: Option<Vec<u8>>,
    pub library: Option<(u64, [u8; 32])>,
    pub digests: HashSet<[u8; 32]>,
}

pub(super) fn check(path: &Path, expected: &str) -> Result<(), &'static str> {
    load(path, expected).map(|_| ())
}

pub(super) fn load(path: &Path, expected: &str) -> Result<Verified, &'static str> {
    let result = load_quiet(path, expected)?;
    println!(
        "Ревизия проверена без записи: songs={}; plan={}; manifest={}. Активация не выполнялась.",
        result.digests.len(),
        hex(&result.plan),
        expected
    );
    Ok(result)
}

/// Typed inspection for canonical-report callers. Validation is identical
/// to the historical CLI loader, but human diagnostics stay with its wrapper.
pub(super) fn load_quiet(path: &Path, expected: &str) -> Result<Verified, &'static str> {
    checked_path(path)?;
    let expected = hash(expected)?;
    let root = destination::Directory::acquire(path)?;
    let songs = destination::Directory::acquire(&path.join("songs"))?;
    let marker = path.join("candidate.manifest");
    let read_marker = || verify::read_stable(&probe(marker.clone(), "candidate-manifest"));
    let bytes = read_marker()?;
    if sha256(&bytes) != expected {
        return Err("SHA-256 манифеста не совпадает с подтверждённым.");
    }
    let receipt = parse(&bytes)?;
    receipt.root.confirm(&root, true, true)?;
    receipt.songs.confirm(&songs, false, false)?;
    let key = probe(path.join("shortcuts.v1"), "candidate-shortcuts");
    if key.state != State::File(receipt.shortcut_size) {
        return Err(BAD);
    }
    let key = verify::read_stable_limited(&key, 4096)?;
    if sha256(&key) != receipt.shortcut || Bindings::decode(&key).is_none() {
        return Err(BAD);
    }
    let review = if let Some((size, digest)) = receipt.review {
        let entry = probe(path.join(settings_review::NAME), "settings-review");
        if entry.state != State::File(size) {
            return Err(BAD);
        }
        let bytes = verify::read_stable_limited(&entry, settings_review::LIMIT)?;
        if sha256(&bytes) != digest {
            return Err(BAD);
        }
        settings_review::Review::parse(&bytes)?;
        Some(bytes)
    } else {
        None
    };
    let ui_preferences = if let Some((size, digest)) = receipt.ui_preferences {
        let entry = probe(path.join(LEGACY_UI_FILE), "ui-preferences");
        if entry.state != State::File(size) {
            return Err(BAD);
        }
        let bytes = verify::read_stable_limited(&entry, LEGACY_UI_LIMIT as u64)?;
        if sha256(&bytes) != digest {
            return Err(BAD);
        }
        validate_legacy_preferences(&bytes)?;
        Some(bytes)
    } else {
        None
    };
    let preservation = if let Some((size, digest)) = receipt.preservation {
        let entry = probe(path.join(legacy_preservation::NAME), "legacy-preservation");
        if entry.state != State::File(size) {
            return Err(BAD);
        }
        let bytes = verify::read_stable_limited(&entry, legacy_preservation::LIMIT)?;
        if sha256(&bytes) != digest {
            return Err(BAD);
        }
        legacy_preservation::validate(&bytes)?;
        Some(bytes)
    } else {
        None
    };
    if read_marker()? != bytes {
        return Err(BAD);
    }
    songs.check()?;
    root.check()?;
    Ok(Verified {
        plan: receipt.plan,
        shortcuts: key,
        settings_review: review,
        ui_preferences,
        preservation,
        library: receipt.library,
        digests: receipt.digests,
    })
}
