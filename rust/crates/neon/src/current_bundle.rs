//! A release-bound current score collection. The ordinary software payload
//! stays separate. These bytes never select a profile or start playback.
use crate::{bundle, notes::writing::Input};
use pianino_midi::{legacy::JsonReader as Reader, project_file::sha256};
use std::{collections::BTreeSet, path::Path};

#[path = "current_bundle/codec.rs"]
mod codec;
pub(crate) use codec::{FilePin, Manifest, Pin, Version};
#[path = "current_bundle/delivery.rs"]
pub(crate) mod delivery;
#[path = "current_bundle/normalize.rs"]
pub(crate) mod normalize;
#[path = "current_bundle/personal.rs"]
pub(crate) mod personal;
#[cfg(test)]
#[path = "current_bundle/tests.rs"]
mod tests;

pub(crate) const SCHEMA: &str = "pianino-current-bundle-v1";
pub(crate) const PERSONAL_SCHEMA: &str = "pianino-current-bundle-v2";
pub(crate) const MANIFEST_NAME: &str = "current-bundle.json";
pub(crate) const ARCHIVE_NAME: &str = "current.pianino.zip";
pub(crate) const MAX_MANIFEST: usize = 512 * 1024;
pub(crate) const MAX_ARCHIVE: usize = 256 * 1024 * 1024;
const MAX_TRACKS: usize = 1_024;
const MAX_FILES: usize = MAX_TRACKS * 3 + 1;
const BAD: &str = "Некорректный или неполный актуальный комплект.";
const CHANGED: &str = "Актуальный комплект не совпадает с закреплённой поставкой.";
const ORIGINAL: &str = "В комплекте отсутствует проверенный оригинал MIDI или его связь с партией.";
const ASSET: &str = "В комплекте отсутствует или повреждено обязательное вложение.";

pub(crate) fn hex(value: &[u8]) -> String {
    value.iter().map(|b| format!("{b:02x}")).collect()
}
fn digest(value: &str) -> Result<[u8; 32], &'static str> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    let mut bytes = [0; 32];
    for (index, part) in value.as_bytes().chunks_exact(2).enumerate() {
        let part = std::str::from_utf8(part).map_err(|_| BAD)?;
        bytes[index] = u8::from_str_radix(part, 16).map_err(|_| BAD)?;
    }
    Ok(bytes)
}

/// Package metadata supplies this pin. The musician never enters a digest
/// or approves an arbitrary replacement manifest in the import window.
pub(crate) fn package_pin(build: &[u8]) -> Result<Option<Pin>, &'static str> {
    if build.len() > 64 * 1024 {
        return Err(BAD);
    }
    let text = std::str::from_utf8(build).map_err(|_| BAD)?;
    let mut reader = Reader::new(text);
    let mut pin = None;
    reader.object(&[], |reader, key| {
        if key == "current_bundle" {
            if !reader.null() {
                pin = Some(Pin::read(reader)?);
            }
        } else {
            reader.skip(1)?;
        }
        Ok(())
    })?;
    reader.finish()?;
    Ok(pin)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Personal {
    pub trash: usize,
    pub missing_automatic: usize,
    pub metadata_files: usize,
    pub manifest_sha256: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Summary {
    pub personal: Option<Personal>,
    pub tracks: usize,
    pub originals: usize,
    pub covers: usize,
    pub bytes: usize,
    pub archive_sha256: [u8; 32],
}

/// Reuse the ordinary bounded ZIP and score codecs, then impose the stronger
/// release rule: every referenced original and required asset is included.
pub(crate) fn verify(
    manifest_bytes: &[u8],
    archive: &[u8],
    expected: Pin,
) -> Result<Summary, String> {
    if manifest_bytes.len() != expected.manifest.bytes
        || sha256(manifest_bytes) != expected.manifest.sha256
    {
        return Err(CHANGED.into());
    }
    if expected.version == Version::Music {
        return personal::verify(manifest_bytes, archive);
    }
    let contract = Manifest::parse(manifest_bytes)?;
    if archive.len() != contract.archive.bytes || sha256(archive) != contract.archive.sha256 {
        return Err(CHANGED.into());
    }
    let files = bundle::zip::read(archive)?;
    if files.len() != contract.files.len() {
        return Err(BAD.into());
    }
    for member in &contract.files {
        let bytes = files.get(&member.path).ok_or(BAD)?;
        if bytes.len() != member.file.bytes || sha256(bytes) != member.file.sha256 {
            return Err(CHANGED.into());
        }
    }
    let (originals, covers) = library_summary(&files, contract.tracks, true)?;
    Ok(Summary {
        personal: None,
        tracks: contract.tracks,
        originals,
        covers,
        bytes: contract.files.iter().map(|member| member.file.bytes).sum(),
        archive_sha256: contract.archive.sha256,
    })
}

// The v2 retained package keeps historical metadata verbatim. Musical bytes,
// dependencies and complete inner inventory use the same current-library rules;
// its ordinary importer leaves portable vocal references unlinked and inactive.
fn library_summary(
    files: &std::collections::BTreeMap<String, Vec<u8>>,
    tracks: usize,
    strict: bool,
) -> Result<(usize, usize), String> {
    let index = files.get("library.json").ok_or(BAD)?;
    let document = bundle::manifest::parse(index)?;
    // The package builder must use the portable encoder. Unknown metadata,
    // private Source paths, workspace/trash and inert external fields cannot
    // be smuggled through a permissive historical reader.
    if strict && bundle::manifest::encode(&document)? != *index || document.tracks.len() != tracks {
        return Err(BAD.into());
    }
    let mut used = BTreeSet::from(["library.json".to_owned()]);
    let mut originals = BTreeSet::new();
    let mut covers = 0;
    for track in &document.tracks {
        // Portable vocal metadata deliberately omits the audio itself. A
        // current release collection must not advertise that as complete.
        if strict && track.vocal.is_some() {
            return Err(ASSET.into());
        }
        let name = format!("songs/{}.{}", track.id, track.ext);
        let bytes = files.get(&name).ok_or(BAD)?;
        if sha256(bytes) != track.digest || !used.insert(name.clone()) {
            return Err(BAD.into());
        }
        let Input::Score(book) = Input::read(Path::new(&name), bytes)? else {
            return Err("Комплект содержит незавершённый текст вместо готовой партии.".into());
        };
        let project = &book.project;
        if project.song().notes.is_empty()
            || track.ext == "autoplay" && (project.sheet().is_none() || project.bytes() != bytes)
            || matches!(track.ext.as_str(), "mid" | "midi") && !bytes.starts_with(b"MThd")
        {
            return Err(BAD.into());
        }
        let source = project
            .sheet()
            .and_then(|sheet| sheet.workspace.as_ref())
            .map(|workspace| workspace.original_midi_sha256.as_str())
            .filter(|value| !value.is_empty())
            .map(digest)
            .transpose()?;
        if source
            .zip(track.original_hash())
            .is_some_and(|(a, b)| a != b)
            || source.or(track.original_hash()) != track.original
            || track.original.is_some() && source.is_none()
        {
            return Err(ORIGINAL.into());
        }
        if let Some(hash) = track.original {
            let original_name = format!("originals/{}.mid", hex(&hash));
            let bytes = files.get(&original_name).ok_or(ORIGINAL)?;
            if originals.insert(hash) {
                if bytes.len() > pianino_midi::MAX_FILE_BYTES
                    || sha256(bytes) != hash
                    || pianino_midi::validate_source_smf(bytes).is_err()
                {
                    return Err(ORIGINAL.into());
                }
                used.insert(original_name);
            }
        }
        if track.required_cover() && track.cover.is_none() {
            return Err(ASSET.into());
        }
        if let Some(hash) = track.cover {
            let name = format!("covers/{}.image", track.id);
            let bytes = files.get(&name).ok_or(ASSET)?;
            if sha256(bytes) != hash || !bundle::image::valid(bytes) || !used.insert(name) {
                return Err(ASSET.into());
            }
            covers += 1;
        }
    }
    if used.len() != files.len() || files.keys().any(|key| !used.contains(key)) {
        return Err(BAD.into());
    }
    Ok((originals.len(), covers))
}
