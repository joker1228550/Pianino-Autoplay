//! A bounded view of one explicitly chosen legacy history index.
//! Index rows describe source identity, not already verified/openable projects.
//! The exact index bytes remain part of the detached archive's manifest.
use pianino_midi::{legacy::JsonReader, project_file::sha256};
use std::collections::HashSet;

pub const INDEX_LIMIT: usize = 1024 * 1024;
pub const ENTRY_LIMIT: usize = 1000;
pub const SOURCE_LIMIT: u64 = 128 * 1024 * 1024;
const HEADER: &str = "PIANINO-LEGACY-HISTORY-1\n";
const BAD: &str = "Индекс истории повреждён или содержит неподдерживаемую запись.";
const CHANGED: &str = "Индекс истории изменился. Повторите просмотр списка.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndexKind {
    #[default]
    Primary,
    Backup,
}

impl IndexKind {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "primary" => Ok(Self::Primary),
            "backup" => Ok(Self::Backup),
            _ => Err("Выберите основной или резервный индекс истории.".into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Backup => "backup",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::Primary => "history.json",
            Self::Backup => "history.json.bak",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "Основной индекс",
            Self::Backup => "Резервный индекс",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub document_key: [u8; 32],
    pub signature: [u8; 32],
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub kind: IndexKind,
    pub bytes: u64,
    pub digest: [u8; 32],
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub kind: IndexKind,
    pub index_bytes: u64,
    pub index_digest: [u8; 32],
    pub entry: Entry,
}

impl Selection {
    pub fn origin(&self) -> String {
        format!("history:{}:{}", self.kind.as_str(), self.entry.id)
    }

    pub(crate) fn valid(&self) -> bool {
        valid_id(&self.entry.id)
            && (1..=INDEX_LIMIT as u64).contains(&self.index_bytes)
            && (1..=SOURCE_LIMIT).contains(&self.entry.bytes)
    }
}

impl Index {
    /// The same identity rules are used by the archive producer and native UI.
    /// No row path, envelope, project or music is read here.
    pub fn from_bytes(kind: IndexKind, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > INDEX_LIMIT {
            return Err("Индекс истории превышает допустимый размер (1 МиБ).".into());
        }
        let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| BAD)?;
        let mut reader = JsonReader::new(text);
        let mut ids = HashSet::new();
        let mut entries = Vec::new();
        reader
            .array(|r| {
                if entries.len() >= ENTRY_LIMIT {
                    return Err(BAD);
                }
                let mut entry = Entry {
                    id: String::new(),
                    document_key: [0; 32],
                    signature: [0; 32],
                    bytes: 0,
                };
                r.object(&["Id", "DocumentKey", "Signature", "Bytes"], |r, key| {
                    match key {
                        "Id" => entry.id = r.string()?.into_owned(),
                        "DocumentKey" => entry.document_key = legacy_hash(&r.string()?)?,
                        "Signature" => entry.signature = legacy_hash(&r.string()?)?,
                        "Bytes" => entry.bytes = r.number()?.parse::<u64>().map_err(|_| BAD)?,
                        _ => r.skip(1)?,
                    }
                    Ok(())
                })?;
                if !valid_id(&entry.id)
                    || !(1..=SOURCE_LIMIT).contains(&entry.bytes)
                    || !ids.insert(entry.id.clone())
                {
                    return Err(BAD);
                }
                entries.push(entry);
                Ok(())
            })
            .map_err(|_| BAD)?;
        reader.finish().map_err(|_| BAD)?;
        Ok(Self {
            kind,
            bytes: bytes.len() as u64,
            digest: sha256(bytes),
            entries,
        })
    }

    /// The header is canonical LF; the payload preserves the old UTF-8 bytes,
    /// including any BOM, CRLF, JSON member order and skipped extensions.
    pub fn report(kind: IndexKind, bytes: &[u8]) -> Result<String, String> {
        let index = Self::from_bytes(kind, bytes)?;
        Ok(format!(
            "{HEADER}index={}\nbytes={}\nsha256={}\n{}",
            kind.as_str(),
            index.bytes,
            hex(&index.digest),
            std::str::from_utf8(bytes).map_err(|_| BAD)?,
        ))
    }

    pub fn parse_report(report: &str, expected: IndexKind) -> Result<Self, String> {
        if report.len() > INDEX_LIMIT + 160 {
            return Err(BAD.into());
        }
        let mut fields = report.strip_prefix(HEADER).ok_or(BAD)?.splitn(4, '\n');
        if fields.next() != Some(format!("index={}", expected.as_str()).as_str()) {
            return Err(BAD.into());
        }
        let count = fields
            .next()
            .and_then(|line| line.strip_prefix("bytes="))
            .ok_or(BAD)?;
        let count = canonical_number(count)?;
        let hash = fields
            .next()
            .and_then(|line| line.strip_prefix("sha256="))
            .ok_or(BAD)?;
        if hash.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(BAD.into());
        }
        let digest = legacy_hash(hash)?;
        let raw = fields.next().ok_or(BAD)?.as_bytes();
        if raw.len() as u64 != count || sha256(raw) != digest {
            return Err(CHANGED.into());
        }
        Self::from_bytes(expected, raw)
    }

    pub fn select(&self, id: &str) -> Option<Selection> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| Selection {
                kind: self.kind,
                index_bytes: self.bytes,
                index_digest: self.digest,
                entry: entry.clone(),
            })
    }
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn canonical_number(value: &str) -> Result<u64, String> {
    if value.is_empty()
        || value.len() > 7
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(BAD.into());
    }
    value
        .parse::<u64>()
        .ok()
        .filter(|n| *n <= INDEX_LIMIT as u64)
        .ok_or_else(|| BAD.into())
}

fn legacy_hash(value: &str) -> Result<[u8; 32], &'static str> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => c - b'A' + 10,
    };
    let mut out = [0; 32];
    for (byte, pair) in out.iter_mut().zip(value.as_bytes().chunks_exact(2)) {
        *byte = digit(pair[0]) * 16 + digit(pair[1]);
    }
    Ok(out)
}

fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[path = "history_transfer_tests.rs"]
mod tests;
