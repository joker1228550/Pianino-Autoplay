//! PNPROJ05 keeps the source, the last valid performance and the editable
//! text separate. Even a broken chord and a reversed selection can survive
//! a restart. The draft is never compiled implicitly during file loading.
//! PNPROJ06 uses the same fields with no source, no active performance and
//! an empty digest field. A new score may still be empty or incomplete.
//! PNPROJ07/08 explicitly identify the legacy text grammar and append its
//! canonical rules. PNPROJ05/06 continue to mean Studio notation only.
use super::{HEADER, INVALID, MAX_LAYER_BYTES, decode_layers, publish, sha256, take, verify};
use crate::{Project, legacy::timing, notation};
use std::path::Path;

pub(super) const MAGIC: &[u8; 8] = b"PNPROJ05";
pub(super) const LOOSE: &[u8; 8] = b"PNPROJ06";
pub(super) const LEGACY_MAGIC: &[u8; 8] = b"PNPROJ07";
pub(super) const LEGACY_LOOSE: &[u8; 8] = b"PNPROJ08";
const PREFIX: usize = HEADER + 3 * 4;
pub(super) const MAX_STUDIO_LOOSE_BYTES: usize = PREFIX + notation::MAX_BYTES + 32;
pub(super) const MAX_STUDIO_BYTES: usize = PREFIX + 2 * MAX_LAYER_BYTES + notation::MAX_BYTES + 32;
pub(super) const MAX_LOOSE_BYTES: usize = MAX_STUDIO_LOOSE_BYTES + 4 + timing::MAX_BYTES;
pub(super) const MAX_TEXT_BYTES: usize = MAX_STUDIO_BYTES + 4 + timing::MAX_BYTES;
/// Bound shared by document loading and recovery stores, including PNPROJ09.
pub const MAX_BYTES: usize = super::pending::MAX_BYTES;
const BAD_TEXT: &str = "Проверьте размер текста, выделение и первую видимую строку";
const BAD_ACTIVE: &str = "В проекте нет допустимого исполнения текстовой партии";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Dialect {
    #[default]
    StudioV1,
    LegacyTextV1(timing::Rules),
}

impl Dialect {
    pub fn compile(&self, text: &str) -> Result<Project, notation::Issue> {
        match self {
            Self::StudioV1 => notation::compile(text),
            Self::LegacyTextV1(rules) => rules.compile(text),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    pub dialect: Dialect,
    /// Anchor and caret are independent UTF-8 byte boundaries.
    pub anchor: usize,
    pub caret: usize,
    /// Zero-based visual row, independent of the platform's line ending.
    pub top: usize,
    pub resume: bool,
}

impl Draft {
    pub fn compile(&self) -> Result<Project, notation::Issue> {
        self.dialect.compile(&self.text)
    }
}

pub(super) fn is_loose(bytes: &[u8]) -> bool {
    bytes.starts_with(LOOSE) || bytes.starts_with(LEGACY_LOOSE)
}

pub(super) fn is_source(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC) || bytes.starts_with(LEGACY_MAGIC)
}

pub(super) fn is_draft(bytes: &[u8]) -> bool {
    is_loose(bytes) || is_source(bytes)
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

/// Called inside the revision-checked publication step. The only time a
/// new source can be bound is the first save after applying a loose draft.
/// A later edit can already be incomplete, so check the saved performance
/// itself, without trying to compile the latest text.
pub(super) fn same_origin(previous: &[u8], next: &[u8]) -> bool {
    if is_loose(next) {
        return is_loose(previous);
    }
    if !is_loose(previous) {
        return previous[HEADER - 32..HEADER] == next[HEADER - 32..HEADER];
    }
    let Ok(Some(doc)) = open(next) else {
        return false;
    };
    super::decode(doc.source).is_ok_and(|first| notation::is_performance(&first.project))
}

/// Persist a composition that has never been applied. No placeholder MIDI
/// or previous document is needed. A new path must not already exist.
pub fn save_loose(
    path: &Path,
    draft: &Draft,
    expected: Option<[u8; 32]>,
) -> Result<[u8; 32], &'static str> {
    check_extension(path)?;
    store(path, &encode_loose(draft)?, expected)
}

fn check_extension(path: &Path) -> Result<(), &'static str> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pianino"))
    {
        return Err("Укажите имя проекта с расширением .pianino");
    }
    Ok(())
}

/// Same PNPROJ06 image as save_loose, with no associated filename.
pub fn encode_loose(draft: &Draft) -> Result<Vec<u8>, &'static str> {
    check_text(&draft.text, draft.anchor, draft.caret, draft.top)?;
    pack(&[], &[], draft)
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
    store(path, &encode(source, active, draft)?, expected)
}

/// Encode a complete PNPROJ05 image, including the revision used on reopen.
pub fn encode(
    source: &[u8],
    active: Option<&[u8]>,
    draft: &Draft,
) -> Result<Vec<u8>, &'static str> {
    check_text(&draft.text, draft.anchor, draft.caret, draft.top)?;
    check_projects(source, active)?;
    pack(source, active.unwrap_or_default(), draft)
}

fn store(path: &Path, data: &[u8], expected: Option<[u8; 32]>) -> Result<[u8; 32], &'static str> {
    let revision = *data.last_chunk::<32>().ok_or(INVALID)?;
    publish(path, data, expected)?;
    Ok(revision)
}

/// Validate a recovery image even when called outside the desktop UI.
/// Publish the exact preflighted bytes, without replacing an existing file.
pub fn publish_recovery(path: &Path, data: &[u8]) -> Result<(), &'static str> {
    check_extension(path)?;
    if super::pending::is_pending(data) {
        super::pending::open(data)?;
    } else if is_draft(data) {
        unpack(data)?;
    } else {
        decode_layers(data)?;
    }
    publish(path, data, None)
}

fn pack(source: &[u8], active: &[u8], draft: &Draft) -> Result<Vec<u8>, &'static str> {
    let rules = match &draft.dialect {
        Dialect::StudioV1 => None,
        Dialect::LegacyTextV1(rules) => Some(timing::encode(rules)?),
    };
    let mut data = Vec::with_capacity(
        PREFIX
            + source.len()
            + active.len()
            + draft.text.len()
            + rules.as_ref().map_or(0, |r| r.len() + 4)
            + 32,
    );
    let (schema, digest) = if source.is_empty() {
        (
            if rules.is_some() { LEGACY_LOOSE } else { LOOSE },
            &[0; 32][..],
        )
    } else {
        (
            if rules.is_some() { LEGACY_MAGIC } else { MAGIC },
            &source[HEADER - 32..HEADER],
        )
    };
    data.extend(schema);
    data.extend(if rules.is_some() { b"LTXT" } else { b"TEXT" });
    data.extend(u32::from(draft.resume).to_le_bytes());
    for n in [source.len(), active.len(), draft.text.len()] {
        data.extend((n as u32).to_le_bytes());
    }
    data.extend_from_slice(digest);
    for n in [draft.anchor, draft.caret, draft.top] {
        data.extend((n as u32).to_le_bytes());
    }
    if let Some(rules) = &rules {
        data.extend((rules.len() as u32).to_le_bytes());
    }
    data.extend_from_slice(source);
    data.extend_from_slice(active);
    data.extend_from_slice(draft.text.as_bytes());
    if let Some(rules) = rules {
        data.extend(rules);
    }
    let revision = sha256(&data);
    data.extend(revision);
    Ok(data)
}

pub type Loose = (Draft, [u8; 32]);

/// Return the exact text, view state and revision even for a silent score.
pub fn open_loose(bytes: &[u8]) -> Result<Option<Loose>, &'static str> {
    if !is_loose(bytes) {
        return Ok(None);
    }
    let doc = unpack(bytes)?;
    Ok(Some((doc.draft, doc.revision)))
}

/// None allows the ordinary project and raw document readers to proceed.
/// A recognized but malformed envelope is always an error.
pub fn open(bytes: &[u8]) -> Result<Option<Envelope<'_>>, &'static str> {
    if !is_source(bytes) {
        return Ok(None);
    }
    unpack(bytes).map(Some)
}

fn unpack(bytes: &[u8]) -> Result<Envelope<'_>, &'static str> {
    let (payload, revision) = verify(bytes)?;
    let loose = is_loose(payload);
    let legacy = payload.starts_with(LEGACY_MAGIC) || payload.starts_with(LEGACY_LOOSE);
    let mut r = &payload[MAGIC.len()..];
    if &take::<4>(&mut r)? != if legacy { b"LTXT" } else { b"TEXT" } {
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
    let rules_len = if legacy {
        u32::from_le_bytes(take(&mut r)?) as usize
    } else {
        0
    };
    if flags > 1
        || source_len > MAX_LAYER_BYTES
        || active_len > MAX_LAYER_BYTES
        || text_len > notation::MAX_BYTES
        || rules_len > timing::MAX_BYTES
        || source_len + active_len + text_len + rules_len != r.len()
    {
        return Err(INVALID);
    }
    let (source, rest) = r.split_at(source_len);
    let (active, rest) = rest.split_at(active_len);
    let (text, rules) = rest.split_at(text_len);
    let dialect = if legacy {
        Dialect::LegacyTextV1(timing::decode(rules)?)
    } else {
        Dialect::StudioV1
    };
    if loose {
        if source_len != 0 || active_len != 0 || digest != [0; 32] {
            return Err(INVALID);
        }
    } else if source_len < HEADER || source[HEADER - 32..HEADER] != digest {
        return Err(INVALID);
    }
    let active = (!active.is_empty()).then_some(active);
    let text = std::str::from_utf8(text).map_err(|_| BAD_TEXT)?;
    check_text(text, anchor, caret, top)?;
    if !loose {
        check_projects(source, active)?;
    }
    Ok(Envelope {
        source,
        active,
        draft: Draft {
            text: text.to_owned(),
            dialect,
            anchor,
            caret,
            top,
            resume: flags == 1,
        },
        revision,
    })
}
