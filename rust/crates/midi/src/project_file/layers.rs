//! PNPROJ03 stores a keyboard project and one or two MIDI projects. Keep
//! the source hash in the single-project header position so publication
//! can check the original even when changing between schemas 01 and 03.
use super::{
    HEADER, INVALID, Loaded, MAX_PROJECT_BYTES, decode, encode, publish, sha256, take, verify,
};
use crate::{
    Project,
    legacy_stream::{self, Stream},
};
use std::path::Path;

pub(super) const MAGIC: &[u8; 8] = b"PNPROJ03";
pub const MAX_LAYER_BYTES: usize = HEADER + 3 * MAX_PROJECT_BYTES + 32;
const STREAMS: [Stream; 2] = [Stream::MidiEvents, Stream::SourceData];
const WRONG_SOURCE: &str = "MIDI-слой не соответствует исходному документу";

fn check_source(root: &Project, layer: &Project, stream: Stream) -> Result<(), &'static str> {
    if layer.sheet().is_some()
        || legacy_stream::encode_tracks(root, stream).map_err(|_| WRONG_SOURCE)? != layer.bytes()
    {
        return Err(WRONG_SOURCE);
    }
    Ok(())
}

fn check_active(active: usize, present: [bool; 2]) -> Result<(), &'static str> {
    if active > 2 || (active != 0 && !present[active - 1]) {
        return Err("Активный слой проекта отсутствует");
    }
    Ok(())
}

/// Slot 0 in extra holds MidiEvents, slot 1 holds SourceData. Active indices
/// are 0 for the keyboard document and 1 or 2 for the respective streams.
/// The expected token always refers to the entire previously saved file.
pub fn save_layers(
    path: &Path,
    root: &Project,
    extra: [Option<&Project>; 2],
    active: usize,
    name: &str,
    expected: Option<[u8; 32]>,
) -> Result<[u8; 32], &'static str> {
    let bytes = encode_layers(root, extra, active, name)?;
    let revision = *bytes.last_chunk::<32>().ok_or(INVALID)?;
    publish(path, &bytes, expected)?;
    Ok(revision)
}

/// Build the exact same single or layered file in memory, including its
/// revision digest. This allows a draft to retain the source verbatim.
pub fn encode_layers(
    root: &Project,
    extra: [Option<&Project>; 2],
    active: usize,
    name: &str,
) -> Result<Vec<u8>, &'static str> {
    check_active(active, extra.map(|p| p.is_some()))?;
    if extra.iter().all(Option::is_none) {
        return encode(root, name).map(|(bytes, _)| bytes);
    }
    if root.sheet().is_none() {
        return Err(WRONG_SOURCE);
    }
    let mut bytes = Vec::new();
    bytes.extend(MAGIC);
    bytes.extend(b"BOOK");
    bytes.extend((active as u32).to_le_bytes());
    bytes.extend([0; 12]);
    bytes.extend(sha256(root.bytes()));
    for (i, project) in [Some(root), extra[0], extra[1]].into_iter().enumerate() {
        let Some(project) = project else { continue };
        if i != 0 {
            check_source(root, project, STREAMS[i - 1])?;
        }
        let (part, _) = encode(project, name)?;
        let offset = 16 + i * 4;
        bytes[offset..offset + 4].copy_from_slice(&(part.len() as u32).to_le_bytes());
        bytes.extend(part);
    }
    let revision = sha256(&bytes);
    bytes.extend(revision);
    Ok(bytes)
}

/// Also opens single projects. Never recursively parse a layered project
/// as one of its own children. Verify the exact original stream, including
/// the track map and the order of simultaneous events, before returning it.
pub fn decode_layers(bytes: &[u8]) -> Result<(Loaded, [Option<Project>; 2], usize), &'static str> {
    if !bytes.starts_with(MAGIC) {
        return Ok((decode(bytes)?, [None, None], 0));
    }
    let (payload, revision) = verify(bytes)?;
    let mut r = &payload[MAGIC.len()..];
    if &take::<4>(&mut r)? != b"BOOK" {
        return Err(INVALID);
    }
    let active = u32::from_le_bytes(take(&mut r)?) as usize;
    let mut length = || take(&mut r).map(|b| u32::from_le_bytes(b) as usize);
    let sizes = [length()?, length()?, length()?];
    let digest = take::<32>(&mut r)?;
    if sizes[0] == 0
        || sizes[1..] == [0, 0]
        || sizes.iter().any(|&n| n > MAX_PROJECT_BYTES)
        || sizes.iter().sum::<usize>() != r.len()
    {
        return Err(INVALID);
    }
    check_active(active, [sizes[1] != 0, sizes[2] != 0])?;
    let (first, mut rest) = r.split_at(sizes[0]);
    let mut root = decode(first)?;
    if root.project.sheet().is_none() || sha256(root.project.bytes()) != digest {
        return Err(WRONG_SOURCE);
    }
    let mut extra = [None, None];
    for (i, stream) in STREAMS.into_iter().enumerate() {
        let (part, tail) = rest.split_at(sizes[i + 1]);
        rest = tail;
        if part.is_empty() {
            continue;
        }
        let layer = decode(part)?;
        if layer.name != root.name {
            return Err(INVALID);
        }
        check_source(&root.project, &layer.project, stream)?;
        extra[i] = Some(layer.project);
    }
    root.revision = revision;
    Ok((root, extra, active))
}
