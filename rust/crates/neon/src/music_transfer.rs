//! A private, music-only handoff. This format carries no settings, native
//! migration seal, executable instructions or authority to start playback.
use crate::{
    bundle::{image, manifest, zip},
    catalog_destination::{files::ReadSet, mapping},
    legacy_restore::archive,
};
use pianino_midi::{Project, legacy::JsonReader, project_file::sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};

#[path = "music_transfer/session.rs"]
pub(crate) mod session;
#[cfg(test)]
#[path = "music_transfer/tests.rs"]
mod tests;
#[path = "music_transfer/working.rs"]
pub(crate) mod working;

pub(crate) type Files = BTreeMap<String, Vec<u8>>;
pub(crate) type Digest = [u8; 32];
pub(crate) const MANIFEST: &str = "music-transfer.manifest";
pub(crate) const LIBRARY: &str = "library.pianino.zip";
pub(crate) const RECEIPT: &str = "music-transfer.txt";
pub(crate) const MAX_MANIFEST: u64 = 4 * 1024 * 1024;
pub(crate) const MAX_TOTAL: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_FILES: usize = 20_000;
pub(crate) const BAD: &str = "Музыкальный комплект неполон, изменён или имеет неизвестный формат.";
const HEADER: &str = "PIANINO-MUSIC-TRANSFER-1";
const END: &str = "END-PIANINO-MUSIC-TRANSFER-1";

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hexadecimal(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub(crate) fn metadata_identity(data: &[u8]) -> Result<String, String> {
    if data.len() > 32_768 {
        return Err(BAD.into());
    }
    let mut reader = JsonReader::new(std::str::from_utf8(data).map_err(|_| BAD)?);
    let mut identity = String::new();
    reader.object(&["Identity"], |reader, key| {
        if key == "Identity" {
            identity = reader.string()?.into_owned();
        } else {
            reader.skip(1)?;
        }
        Ok(())
    })?;
    reader.finish()?;
    Ok(identity)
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
        archive::NAME => archive::LIMIT,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pin {
    pub bytes: u64,
    pub digest: Digest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub tracks: usize,
    pub trash: usize,
    pub missing_automatic: usize,
    pub files: BTreeMap<String, Pin>,
}

impl Manifest {
    // The profile companion constructs packages; Studio only reads them.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn of(
        tracks: usize,
        trash: usize,
        missing_automatic: usize,
        files: &Files,
    ) -> Result<Self, String> {
        let value = Self {
            tracks,
            trash,
            missing_automatic,
            files: files
                .iter()
                .map(|(name, bytes)| {
                    (
                        name.clone(),
                        Pin {
                            bytes: bytes.len() as u64,
                            digest: sha256(bytes),
                        },
                    )
                })
                .collect(),
        };
        value.check()?;
        Ok(value)
    }

    fn check(&self) -> Result<(), String> {
        if !(1..=10_000).contains(&self.tracks)
            || self.trash > 10_000
            || self.missing_automatic > self.tracks
            || self.files.len() > MAX_FILES
            || ![LIBRARY, RECEIPT, "source/library.json"]
                .iter()
                .all(|key| self.files.contains_key(*key))
            || self.files.contains_key(archive::NAME) != (self.trash > 0)
        {
            return Err(BAD.into());
        }
        let mut total = 0u64;
        for (name, pin) in &self.files {
            if pin.bytes == 0 || pin.bytes > limit(name)? {
                return Err(BAD.into());
            }
            total = total.checked_add(pin.bytes).ok_or(BAD)?;
        }
        if total > MAX_TOTAL {
            return Err(BAD.into());
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        self.check()?;
        let mut text = format!(
            "{HEADER}\nscope=music-only\ntracks={}\ntrash={}\noptional_auto_missing={}\nfiles={}\n",
            self.tracks,
            self.trash,
            self.missing_automatic,
            self.files.len()
        );
        for (name, pin) in &self.files {
            text.push_str(&format!(
                "file={name};bytes={};sha256={}\n",
                pin.bytes,
                hex(&pin.digest)
            ));
        }
        text.push_str(END);
        text.push('\n');
        if text.len() as u64 > MAX_MANIFEST {
            return Err(BAD.into());
        }
        Ok(text.into_bytes())
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_MANIFEST {
            return Err(BAD.into());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) || lines.next() != Some("scope=music-only") {
            return Err(BAD.into());
        }
        let mut number = |prefix: &str| -> Result<usize, String> {
            let value = lines
                .next()
                .and_then(|line| line.strip_prefix(prefix))
                .ok_or(BAD)?;
            let result: usize = value.parse().map_err(|_| BAD)?;
            if result.to_string() != value {
                return Err(BAD.into());
            }
            Ok(result)
        };
        let tracks = number("tracks=")?;
        let trash = number("trash=")?;
        let missing_automatic = number("optional_auto_missing=")?;
        let count = number("files=")?;
        if count > MAX_FILES {
            return Err(BAD.into());
        }
        let mut files = BTreeMap::new();
        for _ in 0..count {
            let line = lines
                .next()
                .and_then(|line| line.strip_prefix("file="))
                .ok_or(BAD)?;
            let (name, tail) = line.split_once(";bytes=").ok_or(BAD)?;
            let (length, digest) = tail.split_once(";sha256=").ok_or(BAD)?;
            let length: u64 = length.parse().map_err(|_| BAD)?;
            let digest = mapping::digest(digest)?;
            if files
                .insert(
                    name.into(),
                    Pin {
                        bytes: length,
                        digest,
                    },
                )
                .is_some()
            {
                return Err(BAD.into());
            }
        }
        if lines.next() != Some(END) || lines.next().is_some() {
            return Err(BAD.into());
        }
        let value = Self {
            tracks,
            trash,
            missing_automatic,
            files,
        };
        if value.encode()? != bytes {
            return Err(BAD.into());
        }
        Ok(value)
    }

    pub fn verify(&self, files: &Files) -> Result<(), String> {
        self.check()?;
        if files.len() != self.files.len() {
            return Err(BAD.into());
        }
        for (name, pin) in &self.files {
            let bytes = files.get(name).ok_or(BAD)?;
            if bytes.len() as u64 != pin.bytes || sha256(bytes) != pin.digest {
                return Err(BAD.into());
            }
        }
        validate_contents(self, files)
    }
}

pub(crate) fn validate_contents(manifest: &Manifest, files: &Files) -> Result<(), String> {
    let original_index = manifest::disk::index(files.get("source/library.json").ok_or(BAD)?)?;
    let packed = zip::read(files.get(LIBRARY).ok_or(BAD)?)?;
    let library = manifest::parse(packed.get("library.json").ok_or(BAD)?)?;
    if original_index.tracks.len() != manifest.tracks
        || original_index.removed.len() != manifest.trash
        || library.tracks.len() != manifest.tracks
        || library
            .tracks
            .iter()
            .zip(&original_index.tracks)
            .any(|(a, b)| a.id != b.track.id)
    {
        return Err(BAD.into());
    }
    let hashes: HashMap<_, _> = library
        .tracks
        .iter()
        .map(|track| (track.id.clone(), track.digest))
        .collect();
    let preserved = if manifest.trash > 0 {
        let preserved = archive::Contents::read(files.get(archive::NAME).ok_or(BAD)?)?;
        preserved.verify_active(&hashes)?;
        if preserved.files.get("library.json") != files.get("source/library.json")
            || preserved.files.get("workspace.json") != files.get("source/workspace.json")
        {
            return Err(BAD.into());
        }
        Some(preserved)
    } else {
        None
    };
    let mut manual = BTreeSet::new();
    let mut automatic = BTreeSet::new();
    let mut automatic_refs = 0;
    for (name, bytes) in files {
        if let Some(key) = name.strip_prefix("source/metadata/").and_then(|name| {
            name.strip_suffix(".json")
                .or_else(|| name.strip_suffix(".json.bak"))
        }) {
            let identity = metadata_identity(bytes)?;
            if hex(&sha256(identity.as_bytes())) != key {
                return Err(BAD.into());
            }
            let value = manifest::disk::appearance(bytes, &identity)?;
            if !value.user_cover.is_empty() {
                if !image_name(&value.user_cover, key, true) {
                    return Err(BAD.into());
                }
                manual.insert(format!("source/metadata/covers/{}", value.user_cover));
            }
            if !value.auto_cover.is_empty() {
                if !image_name(&value.auto_cover, key, false) {
                    return Err(BAD.into());
                }
                automatic.insert(format!("source/cache/covers/{}", value.auto_cover));
                automatic_refs += 1;
            }
        }
        if let Some(hash) = name
            .strip_prefix("source/original-midi/")
            .and_then(|name| name.strip_suffix(".mid"))
        {
            if hex(&sha256(bytes)) != hash || pianino_midi::validate_source_smf(bytes).is_err() {
                return Err(BAD.into());
            }
        }
    }
    for name in &manual {
        if !files.contains_key(name) {
            return Err(BAD.into());
        }
    }
    for (name, bytes) in files.iter().filter(|(name, _)| name.ends_with(".image")) {
        if !manual.contains(name) && !automatic.contains(name) {
            return Err(BAD.into());
        }
        let short = name
            .rsplit('-')
            .next()
            .and_then(|name| name.strip_suffix(".image"))
            .ok_or(BAD)?;
        if !hex(&sha256(bytes)).starts_with(short) || !image::valid(bytes) {
            return Err(BAD.into());
        }
    }
    for row in original_index.tracks.iter().chain(&original_index.removed) {
        if let Some(hash) = row.track.original_hash() {
            let original = files
                .get(&format!("source/original-midi/{}.mid", hex(&hash)))
                .ok_or(BAD)?;
            if sha256(original) != hash {
                return Err(BAD.into());
            }
            let song = packed
                .get(&format!("songs/{}.autoplay", row.track.id))
                .or_else(|| {
                    preserved.as_ref().and_then(|value| {
                        value.files.get(&format!("trash/{}.autoplay", row.track.id))
                    })
                })
                .ok_or(BAD)?;
            let project = Project::open(song)?;
            if project
                .sheet()
                .and_then(|sheet| sheet.workspace.as_ref())
                .is_none_or(|workspace| {
                    !workspace
                        .original_midi_sha256
                        .eq_ignore_ascii_case(&hex(&hash))
                })
            {
                return Err(BAD.into());
            }
        }
    }
    let receipt = std::str::from_utf8(files.get(RECEIPT).ok_or(BAD)?).map_err(|_| BAD)?;
    let missing: BTreeSet<_> = automatic
        .iter()
        .filter(|name| !files.contains_key(*name))
        .map(|name| {
            format!(
                "RAW-AUTO-CACHE-1 file={}; state=missing; action=preserve-reference",
                name.strip_prefix("source/cache/covers/").unwrap()
            )
        })
        .collect();
    let recorded: Vec<_> = receipt
        .lines()
        .filter(|line| line.starts_with("RAW-AUTO-CACHE-1 "))
        .collect();
    if recorded.len() != missing.len()
        || recorded.iter().copied().collect::<BTreeSet<_>>()
            != missing.iter().map(String::as_str).collect()
        || !receipt.lines().any(|line| line == format!("raw_metadata_auto_refs={automatic_refs}"))
        || !receipt.lines().any(|line| line == format!("raw_metadata_auto_missing_unique={}", missing.len()))
        || !receipt.starts_with(&format!(
            "PIANINO-MUSIC-TRANSFER-RECEIPT-1\nscope=music-only\nactive={}\ntrash={}\nsettings=not-included\nactivation=none\nqueue=preserved-inactive\nnative-migration=not-claimed\n",
            manifest.tracks, manifest.trash
        ))
    {
        return Err(BAD.into());
    }
    if receipt
        .lines()
        .filter(|line| line.starts_with("OPTIONAL-AUTO-CACHE-1 "))
        .count()
        != manifest.missing_automatic
    {
        return Err(BAD.into());
    }
    Ok(())
}

pub(crate) fn inventory(
    root: &Path,
    manifest: &Manifest,
    proof: &mut ReadSet,
) -> Result<(), String> {
    let mut expected: BTreeSet<String> = manifest.files.keys().cloned().collect();
    expected.insert(MANIFEST.into());
    let mut directories = BTreeSet::from([String::new()]);
    for name in &expected {
        let mut path = Path::new(name);
        while let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            directories.insert(parent.to_str().ok_or(BAD)?.replace('\\', "/"));
            path = parent;
        }
    }
    for directory in &directories {
        let path = root.join(directory);
        proof.directory(&path).map_err(|_| BAD)?;
        for entry in fs::read_dir(&path).map_err(|_| BAD)? {
            let entry = entry.map_err(|_| BAD)?;
            let name = entry.file_name();
            let name = name.to_str().ok_or(BAD)?;
            let key = if directory.is_empty() {
                name.into()
            } else {
                format!("{directory}/{name}")
            };
            if !expected.contains(&key) && !directories.contains(&key) {
                return Err(BAD.into());
            }
        }
    }
    Ok(())
}

pub(crate) fn read(
    root: &Path,
    expected: Option<Digest>,
    proof: &mut ReadSet,
) -> Result<(Manifest, Files), String> {
    proof.directory(root).map_err(|_| BAD)?;
    let bytes = proof
        .read(&root.join(MANIFEST), MAX_MANIFEST)
        .map_err(|_| BAD)?;
    if expected.is_some_and(|digest| digest != sha256(&bytes)) {
        return Err(BAD.into());
    }
    let manifest = Manifest::parse(&bytes)?;
    inventory(root, &manifest, proof)?;
    let mut files = Files::new();
    for (name, pin) in &manifest.files {
        let data = proof.read(&root.join(name), pin.bytes).map_err(|_| BAD)?;
        files.insert(name.clone(), data);
    }
    manifest.verify(&files)?;
    proof.verify().map_err(|_| BAD)?;
    Ok((manifest, files))
}
