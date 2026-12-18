use super::{Document, Error, Job, Kind, MAX_BYTES, MAX_JOBS, Result, State};
use pianino_midi::legacy::JsonReader;
use std::collections::HashSet;

pub(super) fn units(value: &str) -> usize {
    value.encode_utf16().count()
}

pub(super) fn limit(value: &str, maximum: usize) -> String {
    let mut count = 0;
    value
        .chars()
        .take_while(|c| {
            count += c.len_utf16();
            count <= maximum
        })
        .collect()
}

/// Only the normalized URL accepted by the pinned legacy queue is persisted.
/// Hosts, fragments, query strings, leading zeros and trailing slashes differ.
pub(super) fn sequence_id(url: &str) -> Option<u32> {
    let id = url.strip_prefix("https://onlinesequencer.net/")?;
    if id.is_empty()
        || id.len() > 9
        || !id.bytes().all(|b| b.is_ascii_digit())
        || id.starts_with('0')
    {
        return None;
    }
    id.parse::<u32>()
        .ok()
        .filter(|id| (1..=999_999_999).contains(id))
}

fn validate(document: &Document, kind: Kind) -> Result<()> {
    if document.jobs.len() > MAX_JOBS {
        return Err(Error::Invalid);
    }
    let mut ids = HashSet::new();
    for job in document.jobs.iter() {
        if job.id.trim().is_empty()
            || units(&job.id) > 64
            || !ids.insert(&job.id)
            || !kind.accepts(&job.url)
            || job.attempts < 0
            || job.title.as_deref().is_some_and(|s| units(s) > 8192)
            || job.collection_id.as_deref().is_some_and(|s| units(s) > 128)
            || job
                .collection_name
                .as_deref()
                .is_some_and(|s| units(s) > 512)
            || job.message.as_deref().is_some_and(|s| units(s) > 4096)
        {
            return Err(Error::Invalid);
        }
    }
    Ok(())
}

fn nullable(reader: &mut JsonReader<'_>) -> std::result::Result<Option<String>, &'static str> {
    if reader.null() {
        Ok(None)
    } else {
        reader.string().map(|s| Some(s.into_owned()))
    }
}

fn job(reader: &mut JsonReader<'_>) -> std::result::Result<Job, &'static str> {
    let mut job = Job::default();
    reader.object(&["Id", "Url"], |reader, key| {
        match key {
            "Id" => job.id = reader.string()?.into_owned(),
            "Url" => job.url = reader.string()?.into_owned(),
            "Title" => job.title = nullable(reader)?,
            "CollectionId" => job.collection_id = nullable(reader)?,
            "CollectionName" => job.collection_name = nullable(reader)?,
            "Message" => job.message = nullable(reader)?,
            "EntryId" => job.entry_id = nullable(reader)?,
            "Attempts" => job.attempts = reader.number()?.parse().map_err(|_| "attempts")?,
            "CreatedUtcTicks" => {
                job.created_utc_ticks = reader.number()?.parse().map_err(|_| "ticks")?
            }
            "UpdatedUtcTicks" => {
                job.updated_utc_ticks = reader.number()?.parse().map_err(|_| "ticks")?
            }
            "State" => {
                job.state = match reader.number()?.parse::<u8>().map_err(|_| "state")? {
                    0 => State::Waiting,
                    1 => State::Downloading,
                    2 => State::Complete,
                    3 => State::Failed,
                    4 => State::Canceled,
                    _ => return Err("state"),
                }
            }
            _ => job
                .extensions
                .push((key.into(), reader.raw_value()?.into())),
        }
        Ok(())
    })?;
    Ok(job)
}

pub(super) fn parse(bytes: &[u8]) -> Result<Document> {
    parse_kind(bytes, Kind::OnlineSequencer)
}

pub(super) fn parse_kind(bytes: &[u8], kind: Kind) -> Result<Document> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(Error::Invalid);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error::Invalid)?;
    let mut reader = JsonReader::new(text.strip_prefix('\u{feff}').unwrap_or(text));
    let mut document = Document::default();
    let mut jobs = Vec::new();
    reader
        .object(
            if kind == Kind::VirtualPiano {
                &["Version", "Provider", "Jobs"]
            } else {
                &["Version", "Jobs"]
            },
            |reader, key| {
                match key {
                    "Version" => {
                        let version = if kind == Kind::VirtualPiano { 2 } else { 1 };
                        if reader.number()?.parse::<u8>().map_err(|_| "version")? != version {
                            return Err("version");
                        }
                    }
                    "Provider" if kind == Kind::VirtualPiano => {
                        if reader.string()?.as_ref() != "virtual-piano" {
                            return Err("provider");
                        }
                    }
                    "Jobs" => reader.array(|reader| {
                        if jobs.len() == MAX_JOBS {
                            return Err("jobs");
                        }
                        jobs.push(job(reader)?);
                        Ok(())
                    })?,
                    _ => document
                        .extensions
                        .push((key.into(), reader.raw_value()?.into())),
                }
                Ok(())
            },
        )
        .map_err(|_| Error::Invalid)?;
    reader.finish().map_err(|_| Error::Invalid)?;
    document.jobs = jobs.into();
    validate(&document, kind)?;
    Ok(document)
}

fn string(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0}'..='\u{1f}' => {
                use std::fmt::Write;
                write!(out, "\\u{:04x}", u32::from(c)).unwrap();
            }
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn value(out: &mut String, key: &str, value: Option<&str>) {
    out.push(',');
    string(out, key);
    out.push(':');
    if let Some(value) = value {
        string(out, value);
    } else {
        out.push_str("null");
    }
}

fn extensions(out: &mut String, fields: &[(String, String)]) {
    for (key, raw) in fields {
        out.push(',');
        string(out, key);
        out.push(':');
        out.push_str(raw);
    }
}

pub(super) fn encode(document: &Document) -> Result<Vec<u8>> {
    encode_kind(document, Kind::OnlineSequencer)
}

pub(super) fn encode_kind(document: &Document, kind: Kind) -> Result<Vec<u8>> {
    validate(document, kind)?;
    use std::fmt::Write;
    let mut out = String::from(match kind {
        Kind::OnlineSequencer => "{\"Version\":1,\"Jobs\":[",
        Kind::VirtualPiano => "{\"Version\":2,\"Provider\":\"virtual-piano\",\"Jobs\":[",
    });
    for (at, job) in document.jobs.iter().enumerate() {
        if at != 0 {
            out.push(',');
        }
        out.push_str("{\"Id\":");
        string(&mut out, &job.id);
        value(&mut out, "Url", Some(&job.url));
        value(&mut out, "Title", job.title.as_deref());
        value(&mut out, "CollectionId", job.collection_id.as_deref());
        value(&mut out, "CollectionName", job.collection_name.as_deref());
        write!(out, ",\"State\":{}", job.state as u8).unwrap();
        value(&mut out, "Message", job.message.as_deref());
        value(&mut out, "EntryId", job.entry_id.as_deref());
        write!(
            out,
            ",\"Attempts\":{},\"CreatedUtcTicks\":{},\"UpdatedUtcTicks\":{}",
            job.attempts, job.created_utc_ticks, job.updated_utc_ticks
        )
        .unwrap();
        extensions(&mut out, &job.extensions);
        out.push('}');
        if out.len() > MAX_BYTES {
            return Err(Error::Invalid);
        }
    }
    out.push(']');
    extensions(&mut out, &document.extensions);
    out.push_str("}\n");
    if out.len() > MAX_BYTES {
        return Err(Error::Invalid);
    }
    Ok(out.into_bytes())
}
