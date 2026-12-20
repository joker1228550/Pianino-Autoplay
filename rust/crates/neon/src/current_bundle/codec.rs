use super::*;
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FilePin {
    pub bytes: usize,
    pub sha256: [u8; 32],
}
impl FilePin {
    pub fn of(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.len(),
            sha256: sha256(bytes),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Version {
    Library,
    Music,
}
impl Version {
    pub fn schema(self) -> &'static str {
        match self {
            Self::Library => SCHEMA,
            Self::Music => PERSONAL_SCHEMA,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pin {
    pub version: Version,
    pub manifest: FilePin,
}
impl Pin {
    pub(super) fn read(reader: &mut Reader<'_>) -> Result<Self, &'static str> {
        let mut version = Version::Library;
        let mut bytes = 0;
        let mut hash = [0; 32];
        reader.object(
            &["schema", "manifest_bytes", "manifest_sha256"],
            |r, key| {
                match key {
                    "schema" => {
                        version = match r.string()?.as_ref() {
                            SCHEMA => Version::Library,
                            PERSONAL_SCHEMA => Version::Music,
                            _ => return Err(BAD),
                        }
                    }
                    "manifest_bytes" => bytes = number(r, MAX_MANIFEST)?,
                    "manifest_sha256" => hash = digest(&r.string()?)?,
                    _ => return Err(BAD),
                }
                Ok(())
            },
        )?;
        Ok(Self {
            version,
            manifest: FilePin {
                bytes,
                sha256: hash,
            },
        })
    }
    pub fn encode(self) -> String {
        format!(
            r#"{{"schema":"{}","manifest_bytes":{},"manifest_sha256":"{}"}}"#,
            self.version.schema(),
            self.manifest.bytes,
            hex(&self.manifest.sha256)
        )
    }
}

pub(super) fn number(reader: &mut Reader<'_>, max: usize) -> Result<usize, &'static str> {
    let value = reader.number()?;
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD);
    }
    value
        .parse()
        .ok()
        .filter(|value| (1..=max).contains(value))
        .ok_or(BAD)
}
fn path_limit(path: &str) -> Result<usize, &'static str> {
    if path == "library.json" {
        return Ok(16 * 1024 * 1024);
    }
    let (folder, file) = path.split_once('/').ok_or(BAD)?;
    let (id, extension) = file.split_once('.').ok_or(BAD)?;
    if !id
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(BAD);
    }
    match (folder, id.len(), extension) {
        ("songs", 32, "autoplay" | "mid" | "midi" | "pianino" | "txt") => Ok(32 * 1024 * 1024),
        ("originals", 64, "mid") => Ok(pianino_midi::MAX_FILE_BYTES),
        ("covers", 32, "image") => Ok(2 * 1024 * 1024),
        _ => Err(BAD),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Member {
    pub path: String,
    pub file: FilePin,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub archive: FilePin,
    pub tracks: usize,
    pub files: Vec<Member>,
}
impl Manifest {
    pub fn from_files(
        archive: &[u8],
        files: &BTreeMap<String, Vec<u8>>,
        tracks: usize,
    ) -> Result<Self, &'static str> {
        let result = Self {
            archive: FilePin::of(archive),
            tracks,
            files: files
                .iter()
                .map(|(path, bytes)| Member {
                    path: path.clone(),
                    file: FilePin::of(bytes),
                })
                .collect(),
        };
        result.validate()?;
        Ok(result)
    }
    fn validate(&self) -> Result<(), &'static str> {
        if !(1..=MAX_ARCHIVE).contains(&self.archive.bytes)
            || !(1..=MAX_TRACKS).contains(&self.tracks)
            || !(2..=MAX_FILES).contains(&self.files.len())
        {
            return Err(BAD);
        }
        let mut previous = None;
        let mut total = 0usize;
        let mut index = false;
        for member in &self.files {
            if previous.is_some_and(|before: &str| before >= member.path.as_str())
                || !(1..=path_limit(&member.path)?).contains(&member.file.bytes)
            {
                return Err(BAD);
            }
            if let Some(hash) = member
                .path
                .strip_prefix("originals/")
                .and_then(|path| path.strip_suffix(".mid"))
                && digest(hash)? != member.file.sha256
            {
                return Err(ORIGINAL);
            }
            total = total
                .checked_add(member.file.bytes)
                .filter(|value| *value <= MAX_ARCHIVE)
                .ok_or(BAD)?;
            index |= member.path == "library.json";
            previous = Some(&member.path);
        }
        if !index {
            return Err(BAD);
        }
        Ok(())
    }
    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_MANIFEST {
            return Err(BAD);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let mut r = Reader::new(text);
        let mut archive = FilePin {
            bytes: 0,
            sha256: [0; 32],
        };
        let mut tracks = 0;
        let mut files = Vec::new();
        r.object(
            &[
                "schema",
                "archive",
                "archive_bytes",
                "archive_sha256",
                "tracks",
                "files",
            ],
            |r, key| {
                match key {
                    "schema" if r.string()?.as_ref() == SCHEMA => (),
                    "archive" if r.string()?.as_ref() == ARCHIVE_NAME => (),
                    "archive_bytes" => archive.bytes = number(r, MAX_ARCHIVE)?,
                    "archive_sha256" => archive.sha256 = digest(&r.string()?)?,
                    "tracks" => tracks = number(r, MAX_TRACKS)?,
                    "files" => r.array(|r| {
                        if files.len() >= MAX_FILES {
                            return Err(BAD);
                        }
                        let mut path = String::new();
                        let mut file = FilePin {
                            bytes: 0,
                            sha256: [0; 32],
                        };
                        r.object(&["path", "bytes", "sha256"], |r, key| {
                            match key {
                                "path" => path = r.string()?.into_owned(),
                                "bytes" => file.bytes = number(r, MAX_ARCHIVE)?,
                                "sha256" => file.sha256 = digest(&r.string()?)?,
                                _ => return Err(BAD),
                            }
                            Ok(())
                        })?;
                        files.push(Member { path, file });
                        Ok(())
                    })?,
                    _ => return Err(BAD),
                }
                Ok(())
            },
        )?;
        r.finish()?;
        let result = Self {
            archive,
            tracks,
            files,
        };
        result.validate()?;
        if result.encode()?.as_slice() != bytes {
            return Err(BAD);
        }
        Ok(result)
    }
    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        self.validate()?;
        let mut output = format!(
            r#"{{"schema":"{SCHEMA}","archive":"{ARCHIVE_NAME}","archive_bytes":{},"archive_sha256":"{}","tracks":{},"files":["#,
            self.archive.bytes,
            hex(&self.archive.sha256),
            self.tracks,
        );
        for (index, member) in self.files.iter().enumerate() {
            if index != 0 {
                output.push(',');
            }
            write!(
                output,
                r#"{{"path":"{}","bytes":{},"sha256":"{}"}}"#,
                member.path,
                member.file.bytes,
                hex(&member.file.sha256)
            )
            .map_err(|_| BAD)?;
        }
        output.push_str("]}\n");
        if output.len() > MAX_MANIFEST {
            return Err(BAD);
        }
        Ok(output.into_bytes())
    }
}
