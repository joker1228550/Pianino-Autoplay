//! PNPROJ05 keeps the source, the last valid performance and the editable
//! text separate. Even a broken chord and a reversed selection can survive
//! a restart. The draft is never compiled implicitly during file loading.
use super::{HEADER, INVALID, MAX_LAYER_BYTES, decode_layers, publish, sha256, take, verify};
use crate::notation;
use std::path::Path;

pub(super) const MAGIC: &[u8; 8] = b"PNPROJ05";
const PREFIX: usize = HEADER + 3 * 4;
pub const MAX_BYTES: usize = PREFIX + 2 * MAX_LAYER_BYTES + notation::MAX_BYTES + 32;
const BAD_TEXT: &str = "Проверьте размер текста, выделение и первую видимую строку";
const BAD_ACTIVE: &str = "В проекте нет допустимого исполнения текстовой партии";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    /// Anchor and caret are independent UTF-8 byte boundaries.
    pub anchor: usize,
    pub caret: usize,
    /// Zero-based visual row, independent of the platform's line ending.
    pub top: usize,
    pub resume: bool,
}

#[derive(Debug)]
pub struct Envelope<'a> {
    pub source: &'a [u8],
    pub active: Option<&'a [u8]>,
    pub draft: Draft,
    pub revision: [u8; 32],
}

fn check_text(text: &str, anchor: usize, caret: usize, top: usize) -> Result<(), &'static str> {
    if text.len() > notation::MAX_BYTES
        || !text.is_char_boundary(anchor)
        || !text.is_char_boundary(caret)
        || top > text.chars().count()
    {
        return Err(BAD_TEXT);
    }
    Ok(())
}

// decode_layers accepts only 01–04, so neither child can recursively
// contain a draft. Drop the decoded source before checking a large part.
fn check_projects(source: &[u8], active: Option<&[u8]>) -> Result<(), &'static str> {
    if source.len() > MAX_LAYER_BYTES || active.is_some_and(|p| p.len() > MAX_LAYER_BYTES) {
        return Err(INVALID);
    }
    let name = decode_layers(source)?.0.name;
    if let Some(bytes) = active {
        let (root, extra, index) = decode_layers(bytes)?;
        let part = if index == 0 {
            &root.project
        } else {
            extra[index - 1].as_ref().ok_or(BAD_ACTIVE)?
        };
        if name != root.name || !notation::is_performance(part) {
            return Err(BAD_ACTIVE);
        }
    }
    Ok(())
}

/// Preserve the original source digest at the same offset as older schemas
/// so an existing revision can be updated and restored without changing work.
pub fn save(
    path: &Path,
    source: &[u8],
    active: Option<&[u8]>,
    draft: &Draft,
    expected: Option<[u8; 32]>,
) -> Result<[u8; 32], &'static str> {
    check_text(&draft.text, draft.anchor, draft.caret, draft.top)?;
    check_projects(source, active)?;
    let active = active.unwrap_or_default();
    let mut data = Vec::with_capacity(PREFIX + source.len() + active.len() + draft.text.len() + 32);
    data.extend(MAGIC);
    data.extend(b"TEXT");
    data.extend(u32::from(draft.resume).to_le_bytes());
    for n in [source.len(), active.len(), draft.text.len()] {
        data.extend((n as u32).to_le_bytes());
    }
    data.extend_from_slice(&source[HEADER - 32..HEADER]);
    for n in [draft.anchor, draft.caret, draft.top] {
        data.extend((n as u32).to_le_bytes());
    }
    data.extend_from_slice(source);
    data.extend_from_slice(active);
    data.extend_from_slice(draft.text.as_bytes());
    let revision = sha256(&data);
    data.extend(revision);
    publish(path, &data, expected)?;
    Ok(revision)
}

/// None allows the ordinary project and raw document readers to proceed.
/// A recognized but malformed envelope is always an error.
pub fn open(bytes: &[u8]) -> Result<Option<Envelope<'_>>, &'static str> {
    if !bytes.starts_with(MAGIC) {
        return Ok(None);
    }
    let (payload, revision) = verify(bytes)?;
    let mut r = &payload[MAGIC.len()..];
    if &take::<4>(&mut r)? != b"TEXT" {
        return Err(INVALID);
    }
    let flags = u32::from_le_bytes(take(&mut r)?);
    let source_len = u32::from_le_bytes(take(&mut r)?) as usize;
    let active_len = u32::from_le_bytes(take(&mut r)?) as usize;
    let text_len = u32::from_le_bytes(take(&mut r)?) as usize;
    let digest = take::<32>(&mut r)?;
    let anchor = u32::from_le_bytes(take(&mut r)?) as usize;
    let caret = u32::from_le_bytes(take(&mut r)?) as usize;
    let top = u32::from_le_bytes(take(&mut r)?) as usize;
    if flags > 1
        || !(HEADER..=MAX_LAYER_BYTES).contains(&source_len)
        || active_len > MAX_LAYER_BYTES
        || text_len > notation::MAX_BYTES
        || source_len + active_len + text_len != r.len()
    {
        return Err(INVALID);
    }
    let (source, rest) = r.split_at(source_len);
    let (active, text) = rest.split_at(active_len);
    if source[HEADER - 32..HEADER] != digest {
        return Err(INVALID);
    }
    let active = (!active.is_empty()).then_some(active);
    let text = std::str::from_utf8(text).map_err(|_| BAD_TEXT)?;
    check_text(text, anchor, caret, top)?;
    check_projects(source, active)?;
    Ok(Some(Envelope {
        source,
        active,
        draft: Draft {
            text: text.to_owned(),
            anchor,
            caret,
            top,
            resume: flags == 1,
        },
        revision,
    }))
}
