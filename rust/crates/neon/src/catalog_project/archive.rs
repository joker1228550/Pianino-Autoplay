use super::{Original, codec};
use pianino_midi::{Project, legacy::JsonReader, project_file::sha256};
use pianino_neon::catalog::SourceId;
use std::borrow::Cow;

const BAD: &str = "Повреждены сведения об исходном материале в PianinoCatalogSource.";

pub(super) fn original(project: &Project) -> Result<Option<Original>, String> {
    if !project
        .sheet()
        .is_some_and(|s| matches!(s.version, "3.1" | "3.2"))
    {
        return Ok(None);
    }
    let decoded = text(project.bytes()).map_err(str::to_owned)?;
    let (_, body) = decoded.split_once(['\r', '\n']).ok_or(BAD)?;
    let mut reader = JsonReader::new(body);
    let mut source = None;
    reader
        .object(&[], |reader, key| {
            if key == "PianinoCatalogSource" {
                source = Some(attachment(reader)?);
            } else {
                reader.skip(1)?;
            }
            Ok(())
        })
        .map_err(str::to_owned)?;
    reader.finish().map_err(str::to_owned)?;
    Ok(source)
}

fn attachment(reader: &mut JsonReader<'_>) -> Result<Original, &'static str> {
    let (mut version, mut provider, mut url, mut digest, mut bytes) =
        (0., String::new(), String::new(), None, None);
    reader.object(
        &["Version", "Provider", "Url", "Sha256", "Data"],
        |reader, key| {
            match key {
                "Version" => version = reader.real()?,
                "Provider" => {
                    let s = reader.string()?;
                    if s.len() > 64 {
                        return Err(BAD);
                    }
                    provider = s.into_owned();
                }
                "Url" => {
                    let s = reader.string()?;
                    if s.len() > 4096 {
                        return Err(BAD);
                    }
                    url = s.into_owned();
                }
                "Sha256" => {
                    let s = reader.string()?;
                    if s.len() != 64 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                        return Err(BAD);
                    }
                    let mut hash = [0; 32];
                    for (i, byte) in hash.iter_mut().enumerate() {
                        *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| BAD)?;
                    }
                    digest = Some(hash);
                }
                "Data" => bytes = Some(codec::unbase64(&reader.string()?)?),
                _ => reader.skip(2)?,
            }
            Ok(())
        },
    )?;
    let provider = SourceId::from_id(&provider).ok_or(BAD)?;
    if version != 1.
        || !matches!(provider, SourceId::OnlineSequencer | SourceId::VirtualPiano)
        || provider.page_url(&url)? != url
    {
        return Err(BAD);
    }
    let bytes = bytes.ok_or(BAD)?;
    if provider == SourceId::VirtualPiano
        && (bytes.is_empty() || bytes.len() > pianino_neon::catalog_virtual::MAX_BYTES)
    {
        return Err(BAD);
    }
    let digest = digest.ok_or(BAD)?;
    if sha256(&bytes) != digest {
        return Err("Контрольная сумма исходного материала не совпала.");
    }
    Ok(Original {
        provider,
        url,
        sha256: digest,
        bytes,
    })
}

// The existing Project reader accepts UTF-8 and BOM-marked UTF-16/32. Read an
// extension from those same preserved source bytes, without rewriting them.
fn text(bytes: &[u8]) -> Result<Cow<'_, str>, &'static str> {
    if bytes.starts_with(&[255, 254, 0, 0]) || bytes.starts_with(&[0, 0, 254, 255]) {
        let little = bytes[0] == 255;
        let mut out = String::new();
        let chunks = bytes[4..].chunks_exact(4);
        if !chunks.remainder().is_empty() {
            return Err(BAD);
        }
        for chunk in chunks {
            let raw = chunk.try_into().unwrap();
            let value = if little {
                u32::from_le_bytes(raw)
            } else {
                u32::from_be_bytes(raw)
            };
            out.push(char::from_u32(value).ok_or(BAD)?);
        }
        return Ok(Cow::Owned(out));
    }
    if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        let little = bytes[0] == 255;
        let chunks = bytes[2..].chunks_exact(2);
        if !chunks.remainder().is_empty() {
            return Err(BAD);
        }
        let units = chunks.map(|b| {
            if little {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        });
        let out = char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|_| BAD)?;
        return Ok(Cow::Owned(out));
    }
    let bytes = bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes);
    std::str::from_utf8(bytes)
        .map(Cow::Borrowed)
        .map_err(|_| BAD)
}
