//! library.json for 3.18.7 (Version 1) and mixed-format Neon libraries
//! (Version 2), with portable vocal metadata in Version 3. Member names are
//! derived exclusively from validated IDs,
//! extensions and hashes. Nothing here follows a path from a manifest.
use pianino_midi::legacy::JsonReader as Reader;
use pianino_neon::acapella::binding::Portable;
use std::{collections::HashSet, fmt::Write};

#[cfg(test)]
#[path = "manifest/tests.rs"]
mod tests;
#[path = "manifest/vocal.rs"]
mod vocal;
#[cfg(test)]
#[path = "manifest/vocal_tests.rs"]
mod vocal_tests;

// Also included by the offline profile utility, not by the UI.
#[allow(dead_code)]
#[path = "manifest/disk.rs"]
pub(crate) mod disk;

type Digest = [u8; 32];
type Read<T> = Result<T, &'static str>;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const LEGACY_TITLE_UNITS: usize = 512;
const TOO_BIG: &str = "Описание библиотеки превышает 16 МиБ.";
const BAD_TRACK: &str = "Некорректные данные композиции в library.json.";
const BAD_GROUP: &str = "Некорректная подборка или ссылка на отсутствующую композицию.";
const BAD_HASH: &str = "Ожидается SHA-256 в шестнадцатеричной записи.";
const MAX_LINKS: usize = 100_000;
const MIN_DATE: i64 = -62_135_596_800_000;

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub id: String,
    pub ext: String,
    pub digest: Digest,
    pub title: String,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub checked: bool,
    pub cover: Option<Digest>,
    pub original: Option<Digest>,
    pub vocal: Option<Portable>,
    pub notes: usize,
    pub duration_ms: f64,
    pub extra: Extra,
}

impl Track {
    /// 3.18.7 reads the appearance title before Entry.Title. A rename of
    /// an imported song must update both. For untouched songs the two titles
    /// can legitimately differ, and a fresh track has no prior title.
    pub(super) fn set_library_title(&mut self, title: &str) {
        if self.title == title {
            return;
        }
        if !self.title.is_empty() {
            self.extra.custom_title = true;
            self.extra.user_title = true;
            // Neon 2 keeps longer names in Entry.Title alone. An omitted
            // appearance title falls back to the full name without clipping.
            self.extra.title.clear();
            if title.encode_utf16().count() <= LEGACY_TITLE_UNITS {
                self.extra.title.push_str(title);
            }
        }
        title.clone_into(&mut self.title);
    }

    pub(super) fn cover_hidden(&self) -> bool {
        self.extra.cover_hidden
    }

    /// An attached image alone does not establish that it is song artwork.
    /// Legacy automatic caches also contain previews from notation websites.
    pub(super) fn cover_was_chosen(&self) -> bool {
        self.extra.user_cover
    }

    // Local overrides apply only to the exported copy, never to the
    // imported sidecar or the archived MIDI reference.
    pub(super) fn set_cover_override(&mut self, digest: Option<Digest>) {
        self.cover = digest;
        self.extra.user_cover = digest.is_some();
        self.extra.has_cover = digest.is_some();
        self.extra.cover_hidden = digest.is_none();
    }

    /// A reference may exist without an attached MIDI. Only `original`
    /// requires a member in originals/.
    pub fn original_hash(&self) -> Option<Digest> {
        self.original.or(self.extra.original_hash)
    }

    /// CoverHash and a visible user cover are explicit portable dependencies.
    /// Entry.HasCover is only the historical metadata-cache flag: the 3.x
    /// exporter copies it even when the separately read cache image is absent.
    /// Preserve that flag as metadata without inventing an image dependency.
    #[allow(dead_code)] // Shared manifest source; used by the offline companion.
    pub(crate) fn required_cover(&self) -> bool {
        self.cover.is_some() || !self.extra.cover_hidden && self.extra.user_cover
    }
}

/// Only portable metadata. Source and LastError may expose local paths.
/// ContentHash identifies the imported source, FileHash the archived bytes.
#[derive(Clone, Debug, Default)]
pub struct Extra {
    content_hash: Option<Digest>,
    original_hash: Option<Digest>,
    kind: String,
    has_metadata: bool,
    metadata_version: u32,
    octave_mask: Option<u32>,
    tempo: Option<f64>,
    profile: String,
    in_game: bool,
    verified_at: Option<i64>,
    added: Option<i64>,
    has_cover: bool,
    custom_title: bool,
    title: String,
    artist: String,
    album: String,
    year: String,
    user_title: bool,
    user_cover: bool,
    cover_hidden: bool,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub tracks: Vec<Track>,
    pub groups: Vec<Group>,
}

/// For a validated manifest, true when export requires the Neon schema.
pub fn is_native(m: &Manifest) -> bool {
    matches!(version(m), Ok(2 | 3))
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid_name(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control) && s.encode_utf16().count() <= max
}

// Check the whole graph after parsing. The version may follow Songs and
// Collections, and the collections may precede every referenced song.
fn version(m: &Manifest) -> Read<u32> {
    if !(1..=10_000).contains(&m.tracks.len()) || m.groups.len() > 256 {
        return Err("Допустимо от 1 до 10 000 композиций и до 256 подборок.");
    }
    let mut legacy = m.groups.len() <= 100;
    let mut vocals = false;
    let mut ids = HashSet::new();
    let mut exact = HashSet::new();
    for t in &m.tracks {
        if !valid_id(&t.id)
            || !ids.insert(t.id.to_ascii_lowercase())
            || !matches!(
                t.ext.as_str(),
                "autoplay" | "mid" | "midi" | "txt" | "pianino"
            )
            || !valid_name(&t.title, 1024)
            || !(0.0..=86_400_000_000.0).contains(&t.duration_ms)
            || t.notes > i32::MAX as usize
            || t.tags.len() > 24
            || t.extra.in_game && t.extra.verified_at.unwrap_or(MIN_DATE) == MIN_DATE
            || t.original
                .zip(t.extra.original_hash)
                .is_some_and(|(a, b)| a != b)
        {
            return Err(BAD_TRACK);
        }
        exact.insert(t.id.as_str());
        if let Some(vocal) = &t.vocal {
            vocal.validate()?;
            vocals = true;
        }
        legacy &= t.ext == "autoplay" && t.title.encode_utf16().count() <= LEGACY_TITLE_UNITS;
        for tag in &t.tags {
            if !valid_name(tag, 64) {
                return Err(BAD_TRACK);
            }
            legacy &= tag.encode_utf16().count() <= 40;
        }
    }
    ids.clear();
    let mut left = MAX_LINKS;
    for g in &m.groups {
        if !valid_id(&g.id) || !ids.insert(g.id.to_ascii_lowercase()) || !valid_name(&g.name, 128) {
            return Err(BAD_GROUP);
        }
        legacy &= g.name.trim().encode_utf16().count() <= 100;
        left = left.checked_sub(g.members.len()).ok_or(BAD_GROUP)?;
        let mut seen = HashSet::new();
        for id in &g.members {
            if !exact.contains(id.as_str()) || !seen.insert(id) {
                return Err(BAD_GROUP);
            }
        }
    }
    Ok(if vocals {
        3
    } else if legacy {
        1
    } else {
        2
    })
}

fn uint(r: &mut Reader<'_>, max: u32) -> Read<u32> {
    r.number()?
        .parse()
        .ok()
        .filter(|&n| n <= max)
        .ok_or("Ожидается целое число в допустимом диапазоне.")
}

fn string(r: &mut Reader<'_>, max: usize) -> Read<String> {
    let s = r.string()?;
    if s.encode_utf16().count() > max {
        return Err("Слишком длинное поле в library.json.");
    }
    Ok(s.into_owned())
}

fn optional(r: &mut Reader<'_>, max: usize) -> Read<String> {
    if r.null() {
        Ok(String::new())
    } else {
        string(r, max)
    }
}

fn hash(text: &str, lowercase: bool) -> Read<Digest> {
    if text.len() != 64
        || !text.bytes().all(|b| b.is_ascii_hexdigit())
        || (lowercase && text.bytes().any(|b| b.is_ascii_uppercase()))
    {
        return Err(BAD_HASH);
    }
    let mut out = [0; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        let pair = &text[i * 2..i * 2 + 2];
        *byte = u8::from_str_radix(pair, 16).map_err(|_| BAD_HASH)?;
    }
    Ok(out)
}

fn date(r: &mut Reader<'_>) -> Read<Option<i64>> {
    if r.null() {
        return Ok(None);
    }
    let raw = string(r, 32)?;
    raw.strip_prefix("/Date(")
        .and_then(|s| s.strip_suffix(")/"))
        .and_then(|s| s.parse().ok())
        .filter(|n| (MIN_DATE..=253_402_300_799_999).contains(n))
        .map(Some)
        .ok_or("Неверная дата .NET в library.json.")
}

fn entry(r: &mut Reader<'_>, t: &mut Track, mut source: Option<&mut String>) -> Read<()> {
    let mut filename = String::new();
    let e = &mut t.extra;
    r.object(&["Id", "FileName", "Title", "ContentHash"], |r, key| {
        match key {
            "Id" => t.id = string(r, 32)?,
            "FileName" => filename = string(r, 41)?,
            "Title" => t.title = string(r, 1024)?,
            "ContentHash" => e.content_hash = Some(hash(&r.string()?, false)?),
            "OriginalMidiSha256" => {
                let value = optional(r, 64)?;
                if !value.is_empty() {
                    e.original_hash = Some(hash(&value, false)?);
                }
            }
            "Kind" => e.kind = optional(r, 64)?,
            "Source" => {
                let value = optional(r, 8192)?;
                if let Some(target) = source.as_deref_mut() {
                    *target = value;
                }
            }
            "LastError" => {
                optional(r, 2048)?;
            }
            "TempoPercent" => {
                let value = r.real()?;
                if value <= 0. {
                    return Err(BAD_TRACK);
                }
                e.tempo = Some(value);
            }
            "Notes" => t.notes = uint(r, i32::MAX as u32)? as usize,
            "DurationMs" => t.duration_ms = r.real()?,
            "Tags" => {
                if !r.null() {
                    r.array(|r| {
                        if t.tags.len() >= 24 {
                            return Err(BAD_TRACK);
                        }
                        t.tags.push(string(r, 64)?);
                        Ok(())
                    })?;
                }
            }
            "IsFavourite" => t.favorite = r.boolean()?,
            "CheckedInStudio" => t.checked = r.boolean()?,
            "VerifiedInGame" => e.in_game = r.boolean()?,
            "VerifiedAtUtc" => e.verified_at = date(r)?,
            "AddedUtc" => e.added = date(r)?,
            "HasMetadata" => e.has_metadata = r.boolean()?,
            "MetadataVersion" => e.metadata_version = uint(r, 2)?,
            "TrackOctaveMask3184" => {
                if !r.null() {
                    e.octave_mask = Some(uint(r, 127)?);
                }
            }
            "ExecutionProfileName" => e.profile = optional(r, 120)?,
            "HasCover" => e.has_cover = r.boolean()?,
            "TitleIsCustom" => e.custom_title = r.boolean()?,
            _ => r.skip(4)?,
        }
        Ok(())
    })?;
    let (id, ext) = filename.split_once('.').ok_or(BAD_TRACK)?;
    if id != t.id {
        return Err(BAD_TRACK);
    }
    t.ext = ext.into();
    Ok(())
}

fn track(r: &mut Reader<'_>) -> Read<Track> {
    let mut t = Track::default();
    let mut included = false;
    r.object(&["Entry", "FileHash"], |r, key| {
        match key {
            "Entry" => entry(r, &mut t, None)?,
            "FileHash" => t.digest = hash(&r.string()?, true)?,
            "OriginalIncluded" => included = r.boolean()?,
            "CoverHash" => {
                let value = optional(r, 64)?;
                if !value.is_empty() {
                    t.cover = Some(hash(&value, true)?);
                }
            }
            "Title" => t.extra.title = optional(r, LEGACY_TITLE_UNITS)?,
            "Artist" => t.extra.artist = optional(r, 512)?,
            "Album" => t.extra.album = optional(r, 512)?,
            "Year" => t.extra.year = optional(r, 32)?,
            "UserTitle" => t.extra.user_title = r.boolean()?,
            "UserCover" => t.extra.user_cover = r.boolean()?,
            "CoverHidden" => t.extra.cover_hidden = r.boolean()?,
            "Vocal" => t.vocal = Some(vocal::read(r)?),
            _ => r.skip(3)?,
        }
        Ok(())
    })?;
    if included {
        t.original = Some(t.extra.original_hash.ok_or(BAD_HASH)?);
    }
    Ok(t)
}

fn group(r: &mut Reader<'_>, left: &mut usize) -> Read<Group> {
    let mut g = Group {
        id: String::new(),
        name: String::new(),
        members: vec![],
    };
    r.object(&["Id", "Name", "EntryIds"], |r, key| {
        match key {
            "Id" => g.id = string(r, 32)?,
            "Name" => g.name = string(r, 128)?,
            "EntryIds" => r.array(|r| {
                if g.members.len() >= 10_000 {
                    return Err(BAD_GROUP);
                }
                *left = left.checked_sub(1).ok_or(BAD_GROUP)?;
                g.members.push(string(r, 32)?);
                Ok(())
            })?,
            _ => r.skip(3)?,
        }
        Ok(())
    })?;
    Ok(g)
}

pub fn parse(data: &[u8]) -> Result<Manifest, String> {
    if data.len() > MAX_BYTES {
        return Err(TOO_BIG.into());
    }
    let text = std::str::from_utf8(data).map_err(|_| "Ожидается library.json в UTF-8.")?;
    let mut r = Reader::new(text.strip_prefix('\u{feff}').unwrap_or(text));
    let mut m = Manifest {
        tracks: vec![],
        groups: vec![],
    };
    let mut left = MAX_LINKS;
    let mut schema = 0;
    r.object(&["Version", "Songs"], |r, key| {
        match key {
            "Version" => schema = uint(r, 3)?,
            "Songs" => r.array(|r| {
                if m.tracks.len() >= 10_000 {
                    return Err(BAD_TRACK);
                }
                m.tracks.push(track(r)?);
                Ok(())
            })?,
            "Collections" => r.array(|r| {
                if m.groups.len() >= 256 {
                    return Err(BAD_GROUP);
                }
                m.groups.push(group(r, &mut left)?);
                Ok(())
            })?,
            _ => r.skip(1)?,
        }
        Ok(())
    })?;
    r.finish()?;
    if version(&m)? > schema {
        return Err("Данные не соответствуют версии library.json.".into());
    }
    Ok(m)
}

// JavaScriptSerializer recognizes escaped slashes in /Date(ms)/ values.
// Use literal slashes in ordinary text, including a title resembling a date.
fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\0'..='\u{1f}' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn strings(out: &mut String, items: &[String]) {
    out.push('[');
    for (i, s) in items.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        quote(out, s);
    }
    out.push(']');
}

fn hex(hash: Digest) -> String {
    let mut text = String::with_capacity(64);
    for b in hash {
        write!(text, "{b:02x}").unwrap();
    }
    text
}

fn text_field(out: &mut String, key: &str, value: &str) {
    if !value.is_empty() {
        write!(out, ",\"{key}\":").unwrap();
        quote(out, value);
    }
}

fn write_track(out: &mut String, t: &Track) {
    let e = &t.extra;
    write!(
        out,
        r#"{{"Entry":{{"Id":"{}","FileName":"{}.{}","Title":"#,
        t.id, t.id, t.ext
    )
    .unwrap();
    quote(out, &t.title);
    write!(out,r#","ContentHash":"{}","Notes":{},"DurationMs":{:?},"IsFavourite":{},"CheckedInStudio":{},"VerifiedInGame":{},"TempoPercent":{:?},"Tags":"#,
        hex(e.content_hash.unwrap_or(t.digest)),t.notes,t.duration_ms,t.favorite,t.checked,e.in_game,e.tempo.unwrap_or(100.)).unwrap();
    strings(out, &t.tags);
    if let Some(h) = t.original_hash() {
        text_field(out, "OriginalMidiSha256", &hex(h));
    }
    text_field(out, "Kind", &e.kind);
    text_field(out, "ExecutionProfileName", &e.profile);
    for (name, date) in [("AddedUtc", e.added), ("VerifiedAtUtc", e.verified_at)] {
        if let Some(ms) = date {
            write!(out, r#","{name}":"\/Date({ms})\/""#).unwrap();
        }
    }
    if let Some(mask) = e.octave_mask {
        write!(out, r#","TrackOctaveMask3184":{mask}"#).unwrap();
    }
    write!(out,r#","HasMetadata":{},"MetadataVersion":{},"TitleIsCustom":{},"HasCover":{}}},"FileHash":"{}","OriginalIncluded":{}"#,
        e.has_metadata,e.metadata_version,e.custom_title,e.has_cover,hex(t.digest),t.original.is_some()).unwrap();
    if let Some(h) = t.cover {
        text_field(out, "CoverHash", &hex(h));
    }
    for (key, value) in [
        ("Title", &e.title),
        ("Artist", &e.artist),
        ("Album", &e.album),
        ("Year", &e.year),
    ] {
        text_field(out, key, value);
    }
    write!(
        out,
        r#","UserTitle":{},"UserCover":{},"CoverHidden":{}"#,
        e.user_title, e.user_cover, e.cover_hidden
    )
    .unwrap();
    if let Some(value) = &t.vocal {
        vocal::write(out, value);
    }
    out.push('}');
}

pub fn encode(m: &Manifest) -> Result<Vec<u8>, String> {
    let mut out = format!(r#"{{"Version":{},"Songs":["#, version(m)?);
    for (i, t) in m.tracks.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_track(&mut out, t);
        if out.len() > MAX_BYTES {
            return Err(TOO_BIG.into());
        }
    }
    out.push_str(r#"],"Collections":["#);
    for (i, g) in m.groups.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(out, r#"{{"Id":"{}","Name":"#, g.id).unwrap();
        quote(&mut out, &g.name);
        out.push_str(r#","EntryIds":"#);
        strings(&mut out, &g.members);
        out.push('}');
        if out.len() > MAX_BYTES {
            return Err(TOO_BIG.into());
        }
    }
    out.push_str("]}");
    if out.len() > MAX_BYTES {
        return Err(TOO_BIG.into());
    }
    Ok(out.into_bytes())
}
