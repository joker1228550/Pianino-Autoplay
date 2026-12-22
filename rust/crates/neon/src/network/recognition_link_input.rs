//! Shared source classification and private pipe framing.
use super::address::Address;
use pianino_neon::recognition_source::Codec;

pub(super) const BAD: &str =
    "Укажите прямую HTTPS-ссылку на WAV, MP3, FLAC, OGG, M4A или MP4 либо один ролик YouTube.";
pub(super) const VIDEO: &str = "Ссылка YouTube распознана, но получение аудио пока не поддерживается. Выберите разрешённый локальный аудио- или видеофайл (MP4/M4A AAC).";
const URL_LIMIT: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    Wav,
    Compressed(Codec),
}

impl Format {
    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Compressed(Codec::Mp3) => "mp3",
            Self::Compressed(Codec::Flac) => "flac",
            Self::Compressed(Codec::Vorbis) => "ogg",
            Self::Compressed(Codec::M4aAac) => "m4a",
            Self::Compressed(Codec::Mp4Aac) => "mp4",
        }
    }

    pub(super) fn from_extension(extension: &str) -> Option<Self> {
        Some(match extension.to_ascii_lowercase().as_str() {
            "wav" => Self::Wav,
            "mp3" => Self::Compressed(Codec::Mp3),
            "flac" => Self::Compressed(Codec::Flac),
            "ogg" => Self::Compressed(Codec::Vorbis),
            "m4a" => Self::Compressed(Codec::M4aAac),
            "mp4" => Self::Compressed(Codec::Mp4Aac),
            _ => return None,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Link {
    Direct { address: Address, format: Format },
    Youtube(String),
}

fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(super) fn parse(raw: &str) -> Result<Link, String> {
    let address = Address::new(raw).map_err(|_| BAD)?;
    let (path, query) = address.path.split_once('?').unwrap_or((&address.path, ""));
    let youtube = matches!(
        address.host.as_str(),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be"
    );
    if youtube {
        let mut v = None;
        for pair in query.split('&').filter(|part| !part.is_empty()) {
            let (name, value) = pair.split_once('=').ok_or(BAD)?;
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || name.eq_ignore_ascii_case("list")
                || name.eq_ignore_ascii_case("index")
            {
                return Err(BAD.into());
            }
            if name == "v" && v.replace(value).is_some() {
                return Err(BAD.into());
            }
        }
        let id = if address.host == "youtu.be" {
            if v.is_some() {
                return Err(BAD.into());
            }
            path.strip_prefix('/')
        } else if path == "/watch" {
            v
        } else if v.is_none() {
            path.strip_prefix("/shorts/")
        } else {
            None
        }
        .filter(|id| valid_id(id))
        .ok_or(BAD)?;
        return Ok(Link::Youtube(id.into()));
    }
    let filename = path.rsplit('/').next().ok_or(BAD)?;
    let (_, extension) = filename.rsplit_once('.').ok_or(BAD)?;
    let format = Format::from_extension(extension).ok_or(BAD)?;
    Ok(Link::Direct { address, format })
}

#[allow(dead_code)]
pub(super) fn packet(raw: &str) -> Result<Vec<u8>, String> {
    if !matches!(parse(raw)?, Link::Direct { .. }) || raw.len() > URL_LIMIT {
        return Err(VIDEO.into());
    }
    let mut result = Vec::with_capacity(raw.len() + 3);
    result.push(b'S');
    result.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    result.extend_from_slice(raw.as_bytes());
    Ok(result)
}

#[allow(dead_code)]
pub(super) fn read_packet(mut input: impl std::io::Read) -> Result<String, String> {
    let mut header = [0; 3];
    input.read_exact(&mut header).map_err(|_| BAD)?;
    let len = u16::from_le_bytes([header[1], header[2]]) as usize;
    if header[0] != b'S' || len == 0 || len > URL_LIMIT {
        return Err(BAD.into());
    }
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes).map_err(|_| BAD)?;
    let raw = String::from_utf8(bytes).map_err(|_| BAD)?;
    if !matches!(parse(&raw)?, Link::Direct { .. }) {
        return Err(VIDEO.into());
    }
    Ok(raw)
}
