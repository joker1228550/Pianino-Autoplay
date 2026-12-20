//! Version two wraps the existing closed music-only package. It retains the
//! immutable source, inactive trash and metadata without migrating settings.
use super::*;
use crate::music_transfer as music;
use codec::Member;
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub archive: FilePin,
    pub tracks: usize,
    pub trash: usize,
    pub missing_automatic: usize,
    pub package: [u8; 32],
    pub files: Vec<Member>,
}

fn limit(path: &str) -> Result<usize, &'static str> {
    if path == music::MANIFEST {
        Ok(music::MAX_MANIFEST as usize)
    } else {
        music::limit(path)
            .map(|value| value as usize)
            .map_err(|_| BAD)
    }
}

fn count(reader: &mut Reader<'_>, maximum: usize) -> Result<usize, &'static str> {
    let raw = reader.number()?;
    let value = raw.parse::<usize>().map_err(|_| BAD)?;
    if value > maximum || value.to_string() != raw {
        return Err(BAD);
    }
    Ok(value)
}

impl Manifest {
    pub fn from_files(archive: &[u8], files: &BTreeMap<String, Vec<u8>>) -> Result<Self, String> {
        let package = music::Manifest::parse(files.get(music::MANIFEST).ok_or(BAD)?)?;
        let value = Self {
            archive: FilePin::of(archive),
            tracks: package.tracks,
            trash: package.trash,
            missing_automatic: package.missing_automatic,
            package: sha256(files.get(music::MANIFEST).ok_or(BAD)?),
            files: files
                .iter()
                .map(|(path, bytes)| Member {
                    path: path.clone(),
                    file: FilePin::of(bytes),
                })
                .collect(),
        };
        value.validate()?;
        Ok(value)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if !(1..=MAX_ARCHIVE).contains(&self.archive.bytes)
            || !(1..=MAX_TRACKS).contains(&self.tracks)
            || self.trash > 10_000
            || self.missing_automatic > self.tracks
            || !(4..=music::MAX_FILES + 1).contains(&self.files.len())
        {
            return Err(BAD);
        }
        let mut previous = None;
        let mut total = 0usize;
        let mut manifest = false;
        let mut library = false;
        for member in &self.files {
            if previous.is_some_and(|value: &str| value >= member.path.as_str())
                || !(1..=limit(&member.path)?).contains(&member.file.bytes)
            {
                return Err(BAD);
            }
            if member.path == music::MANIFEST {
                if member.file.sha256 != self.package {
                    return Err(BAD);
                }
                manifest = true;
            }
            library |= member.path == music::LIBRARY;
            total = total
                .checked_add(member.file.bytes)
                .filter(|value| *value <= MAX_ARCHIVE)
                .ok_or(BAD)?;
            previous = Some(member.path.as_str());
        }
        if !manifest || !library {
            return Err(BAD);
        }
        Ok(())
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_MANIFEST {
            return Err(BAD);
        }
        let mut reader = Reader::new(std::str::from_utf8(bytes).map_err(|_| BAD)?);
        let mut value = Self {
            archive: FilePin {
                bytes: 0,
                sha256: [0; 32],
            },
            tracks: 0,
            trash: 0,
            missing_automatic: 0,
            package: [0; 32],
            files: Vec::new(),
        };
        reader.object(
            &[
                "schema",
                "archive",
                "archive_bytes",
                "archive_sha256",
                "tracks",
                "trash",
                "optional_auto_missing",
                "package_manifest_sha256",
                "files",
            ],
            |r, key| {
                match key {
                    "schema" if r.string()?.as_ref() == PERSONAL_SCHEMA => (),
                    "archive" if r.string()?.as_ref() == ARCHIVE_NAME => (),
                    "archive_bytes" => value.archive.bytes = codec::number(r, MAX_ARCHIVE)?,
                    "archive_sha256" => value.archive.sha256 = digest(&r.string()?)?,
                    "tracks" => value.tracks = codec::number(r, MAX_TRACKS)?,
                    "trash" => value.trash = count(r, 10_000)?,
                    "optional_auto_missing" => value.missing_automatic = count(r, MAX_TRACKS)?,
                    "package_manifest_sha256" => value.package = digest(&r.string()?)?,
                    "files" => r.array(|r| {
                        if value.files.len() > music::MAX_FILES {
                            return Err(BAD);
                        }
                        let mut member = Member {
                            path: String::new(),
                            file: FilePin {
                                bytes: 0,
                                sha256: [0; 32],
                            },
                        };
                        r.object(&["path", "bytes", "sha256"], |r, key| {
                            match key {
                                "path" => member.path = r.string()?.into_owned(),
                                "bytes" => member.file.bytes = codec::number(r, MAX_ARCHIVE)?,
                                "sha256" => member.file.sha256 = digest(&r.string()?)?,
                                _ => return Err(BAD),
                            }
                            Ok(())
                        })?;
                        value.files.push(member);
                        Ok(())
                    })?,
                    _ => return Err(BAD),
                }
                Ok(())
            },
        )?;
        reader.finish()?;
        if value.encode()? != bytes {
            return Err(BAD);
        }
        Ok(value)
    }

    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        self.validate()?;
        let mut text = format!(
            r#"{{"schema":"{PERSONAL_SCHEMA}","archive":"{ARCHIVE_NAME}","archive_bytes":{},"archive_sha256":"{}","tracks":{},"trash":{},"optional_auto_missing":{},"package_manifest_sha256":"{}","files":["#,
            self.archive.bytes,
            hex(&self.archive.sha256),
            self.tracks,
            self.trash,
            self.missing_automatic,
            hex(&self.package),
        );
        for (index, member) in self.files.iter().enumerate() {
            if index != 0 {
                text.push(',');
            }
            write!(
                text,
                r#"{{"path":"{}","bytes":{},"sha256":"{}"}}"#,
                member.path,
                member.file.bytes,
                hex(&member.file.sha256)
            )
            .map_err(|_| BAD)?;
        }
        text.push_str("]}\n");
        if text.len() > MAX_MANIFEST {
            return Err(BAD);
        }
        Ok(text.into_bytes())
    }
}

pub(super) fn verify(manifest: &[u8], archive: &[u8]) -> Result<Summary, String> {
    let expected = Manifest::parse(manifest)?;
    if FilePin::of(archive) != expected.archive {
        return Err(CHANGED.into());
    }
    let mut files = bundle::zip::read_music_transfer(archive)?;
    if files.len() != expected.files.len() {
        return Err(BAD.into());
    }
    for member in &expected.files {
        if FilePin::of(files.get(&member.path).ok_or(BAD)?) != member.file {
            return Err(CHANGED.into());
        }
    }
    let package_bytes = files.remove(music::MANIFEST).ok_or(BAD)?;
    let package = music::Manifest::parse(&package_bytes)?;
    package.verify(&files)?;
    if package.tracks != expected.tracks
        || package.trash != expected.trash
        || package.missing_automatic != expected.missing_automatic
        || sha256(&package_bytes) != expected.package
    {
        return Err(BAD.into());
    }
    let active = bundle::zip::read(files.get(music::LIBRARY).ok_or(BAD)?)?;
    let (originals, covers) = library_summary(&active, package.tracks, false)?;
    Ok(Summary {
        tracks: package.tracks,
        originals,
        covers,
        bytes: expected.files.iter().map(|member| member.file.bytes).sum(),
        archive_sha256: expected.archive.sha256,
        personal: Some(Personal {
            trash: package.trash,
            missing_automatic: package.missing_automatic,
            metadata_files: files
                .keys()
                .filter(|name| {
                    name.starts_with("source/metadata/")
                        && (name.ends_with(".json") || name.ends_with(".json.bak"))
                })
                .count(),
            manifest_sha256: expected.package,
        }),
    })
}
