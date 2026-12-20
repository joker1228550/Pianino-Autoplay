//! Closed names and bounds shared by directory and ZIP music-only transports.
pub(crate) const MANIFEST: &str = "music-transfer.manifest";
pub(crate) const LIBRARY: &str = "library.pianino.zip";
pub(crate) const RECEIPT: &str = "music-transfer.txt";
pub(crate) const PRESERVATION: &str = "legacy-preservation.v1.zip";
pub(crate) const MAX_MANIFEST: u64 = 4 * 1024 * 1024;
pub(crate) const MAX_TOTAL: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_FILES: usize = 20_000;
const BAD: &str = "Музыкальный комплект неполон, изменён или имеет неизвестный формат.";

fn hexadecimal(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub(crate) fn image_name(name: &str, key: &str, user: bool) -> bool {
    let prefix = if user { "user" } else { "auto" };
    name.strip_prefix(&format!("{prefix}-{key}-"))
        .and_then(|tail| tail.strip_suffix(".image"))
        .is_some_and(|hash| hexadecimal(hash, 16))
}

pub(crate) fn limit(name: &str) -> Result<u64, String> {
    let max = match name {
        LIBRARY => 128 * 1024 * 1024,
        PRESERVATION => 98 * 1024 * 1024,
        RECEIPT => 8 * 1024 * 1024,
        "source/library.json" => 8 * 1024 * 1024,
        "source/workspace.json" => 4 * 1024 * 1024,
        _ => {
            if let Some(hash) = name
                .strip_prefix("source/original-midi/")
                .and_then(|name| name.strip_suffix(".mid"))
                .filter(|hash| hexadecimal(hash, 64))
            {
                let _ = hash;
                return Ok(128 * 1024 * 1024);
            }
            if name
                .strip_prefix("source/metadata/")
                .and_then(|name| {
                    name.strip_suffix(".json")
                        .or_else(|| name.strip_suffix(".json.bak"))
                })
                .is_some_and(|key| hexadecimal(key, 64))
            {
                return Ok(32_768);
            }
            for (folder, user) in [
                ("source/metadata/covers/", true),
                ("source/cache/covers/", false),
            ] {
                if let Some(name) = name.strip_prefix(folder) {
                    let pieces: Vec<_> = name.split('-').collect();
                    if pieces.len() == 3
                        && hexadecimal(pieces[1], 64)
                        && image_name(name, pieces[1], user)
                    {
                        return Ok(2 * 1024 * 1024);
                    }
                }
            }
            return Err(BAD.into());
        }
    };
    Ok(max)
}

