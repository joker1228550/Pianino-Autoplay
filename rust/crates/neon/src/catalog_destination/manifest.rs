//! Read only the existing sealed receipt formats. The original index and
//! asset hashes are validated as fields, never imposed on today's library.
use super::mapping::{Digest, digest};

type Result<T> = std::result::Result<T, ()>;

pub(super) struct Native {
    pub source: Digest,
    pub tracks: usize,
    pub collections: usize,
    pub deferred: usize,
    pub map: Digest,
    pub index: Digest,
    pub preferences: bool,
}

fn lines(bytes: &[u8], limit: usize) -> Result<std::str::Lines<'_>> {
    let value = std::str::from_utf8(bytes).map_err(|_| ())?;
    if bytes.is_empty() || bytes.len() > limit || !value.ends_with('\n') || value.contains('\r') {
        return Err(());
    }
    Ok(value.lines())
}

fn field<'a>(lines: &mut impl Iterator<Item = &'a str>, prefix: &str) -> Result<&'a str> {
    lines.next().and_then(|s| s.strip_prefix(prefix)).ok_or(())
}

fn hash(value: &str) -> Result<Digest> {
    digest(value).map_err(|_| ())
}

fn number<T: std::str::FromStr + ToString>(value: &str) -> Result<T> {
    let n: T = value.parse().map_err(|_| ())?;
    if n.to_string() != value {
        return Err(());
    }
    Ok(n)
}

pub(super) fn native(bytes: &[u8]) -> Result<Native> {
    let mut lines = lines(bytes, 4096)?;
    let version = match lines.next() {
        Some("PIANINO-NATIVE-LIBRARY-2") => 2,
        Some("PIANINO-NATIVE-LIBRARY-3") => 3,
        Some("PIANINO-NATIVE-LIBRARY-4") => 4,
        _ => return Err(()),
    };
    let source = hash(field(&mut lines, "source=")?)?;
    let tracks = number(field(&mut lines, "tracks=")?)?;
    let collections = number(field(&mut lines, "collections=")?)?;
    let deferred = number(field(&mut lines, "deferred=")?)?;
    if !(1..=10_000).contains(&tracks)
        || collections > 256
        || deferred > 10_000
        || tracks + deferred > 10_000
    {
        return Err(());
    }
    let folder = field(&mut lines, "folder=")?
        .strip_prefix("pn-import-")
        .ok_or(())?;
    let parts: Vec<_> = folder.split('-').collect();
    if parts.len() != 3
        || parts.iter().any(|p| {
            p.is_empty()
                || p.len() > 32
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    {
        return Err(());
    }
    hash(field(&mut lines, "root.sha256=")?)?;
    let index = hash(field(&mut lines, "index.sha256=")?)?;
    hash(field(&mut lines, "assets.sha256=")?)?;
    let map = hash(field(&mut lines, "map.sha256=")?)?;
    if version >= 3 {
        hash(field(&mut lines, "settings.sha256=")?)?;
    }
    if version >= 4 {
        let (digest, bytes) = field(&mut lines, "ui.sha256=")?
            .split_once("; bytes=")
            .ok_or(())?;
        hash(digest)?;
        let bytes: usize = number(bytes)?;
        if bytes > pianino_neon::notifications::LEGACY_UI_LIMIT {
            return Err(());
        }
    }
    if lines.next().is_some() {
        return Err(());
    }
    Ok(Native {
        source,
        tracks,
        collections,
        deferred,
        map,
        index,
        preferences: version >= 3,
    })
}

pub(super) fn first_start(bytes: &[u8]) -> Result<Digest> {
    let mut lines = lines(bytes, 4096)?;
    if lines.next() != Some("PIANINO-FIRST-START-1") {
        return Err(());
    }
    let native = hash(field(&mut lines, "native.sha256=")?)?;
    let selection = field(&mut lines, "selection=")?;
    if selection != "direct" && hash(selection)? == [0; 32] {
        return Err(());
    }
    if lines.next() != Some("profile=PianinoStudio/NeonPreview")
        || lines.next() != Some("startup=empty-studio")
        || lines.next() != Some("active-jobs=excluded")
        || lines.next() != Some("scope=initial-copy-only")
        || lines.next().is_some()
    {
        return Err(());
    }
    Ok(native)
}

fn session(value: &str) -> Result<()> {
    if matches!(value, "missing" | "review") {
        return Ok(());
    }
    let parts: Vec<_> = value.split(':').collect();
    let ["choice", legacy, id, digest, frame, revision] = parts.as_slice() else {
        return Err(());
    };
    if legacy.len() != 32
        || !legacy.bytes().all(|b| b.is_ascii_hexdigit())
        || number::<u64>(id)? == 0
    {
        return Err(());
    }
    hash(digest)?;
    number::<u64>(frame)?;
    number::<u64>(revision)?;
    Ok(())
}

pub(super) fn recovery(bytes: &[u8]) -> Result<Digest> {
    let mut lines = lines(bytes, 16 * 1024)?;
    if lines.next() != Some("PIANINO-APPLIED-RECOVERY-1") {
        return Err(());
    }
    let native = hash(field(&mut lines, "native.sha256=")?)?;
    let offer = field(&mut lines, "offer.sha256=")?;
    if offer != "-" {
        hash(offer)?;
    }
    session(field(&mut lines, "session=")?)?;
    let mut next = lines.next();
    while let Some(value) = next.and_then(|s| s.strip_prefix("manual.sha256=")) {
        hash(value)?;
        next = lines.next();
    }
    if next != Some("startup=empty-studio")
        || lines.next() != Some("activation=none")
        || lines.next() != Some("scope=initial-copy-only")
        || lines.next().is_some()
    {
        return Err(());
    }
    Ok(native)
}
