//! Explicit producer-only compatibility for a known 3.x portable index.
//! The verifier still accepts only canonical portable metadata. The original
//! input archive and every non-index member are left byte-for-byte intact.
use super::{BAD, MAX_TRACKS, Reader, bundle, hex};
use pianino_midi::project_file::sha256;

const UNKNOWN: &str =
    "Старый комплект содержит неизвестное поле; автоматический перенос без потерь невозможен.";
const PRIVATE_ERROR: &str = "В старом индексе сохранена непустая ошибка. Проверьте исходную библиотеку перед созданием комплекта.";

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Notice {
    source_paths: usize,
    empty_errors: usize,
}

impl Notice {
    /// The producer owns this notice, never a GUI preview/verifier. It names
    /// no private path or title and identifies the unchanged uploaded archive.
    pub(crate) fn report(&self, source_archive: &[u8]) {
        eprintln!(
            "PNCURRENT-NORMALIZATION1 source_archive_sha256={} source_paths_redacted={} empty_errors_removed={} index_canonicalized=true non_index_members_unchanged=true",
            hex(&sha256(source_archive)),
            self.source_paths,
            self.empty_errors
        );
    }
}

fn entry(reader: &mut Reader<'_>, notice: &mut Notice) -> Result<(), &'static str> {
    reader.object(&[], |reader, key| {
        match key {
            "Source" => {
                if !reader.null() {
                    let value = reader.string()?;
                    if value.encode_utf16().count() > 8192 {
                        return Err(BAD);
                    }
                    notice.source_paths += usize::from(!value.is_empty());
                }
            }
            "LastError" => {
                if !reader.null() && !reader.string()?.is_empty() {
                    return Err(PRIVATE_ERROR);
                }
                notice.empty_errors += 1;
            }
            "Id"
            | "FileName"
            | "Title"
            | "ContentHash"
            | "OriginalMidiSha256"
            | "Kind"
            | "TempoPercent"
            | "Notes"
            | "DurationMs"
            | "Tags"
            | "IsFavourite"
            | "CheckedInStudio"
            | "VerifiedInGame"
            | "VerifiedAtUtc"
            | "AddedUtc"
            | "HasMetadata"
            | "MetadataVersion"
            | "TrackOctaveMask3184"
            | "ExecutionProfileName"
            | "HasCover"
            | "TitleIsCustom" => reader.skip(2)?,
            _ => return Err(UNKNOWN),
        }
        Ok(())
    })
}

fn song(reader: &mut Reader<'_>, notice: &mut Notice) -> Result<(), &'static str> {
    reader.object(&[], |reader, key| {
        match key {
            "Entry" => entry(reader, notice)?,
            "FileHash" | "OriginalIncluded" | "CoverHash" | "Title" | "Artist" | "Album"
            | "Year" | "UserTitle" | "UserCover" | "CoverHidden" => reader.skip(1)?,
            _ => return Err(UNKNOWN),
        }
        Ok(())
    })
}

fn known_legacy(index: &[u8]) -> Result<Notice, String> {
    let text = std::str::from_utf8(index).map_err(|_| BAD)?;
    let mut reader = Reader::new(text.strip_prefix('\u{feff}').unwrap_or(text));
    let mut notice = Notice::default();
    let mut count = 0;
    reader.object(&["Version", "Songs"], |reader, key| {
        match key {
            "Version" => {
                if reader.number()? != "1" {
                    return Err("Неканонический индекс поддерживается только для известного portable Version 1.");
                }
            }
            "Songs" => reader.array(|reader| {
                count += 1;
                if count > MAX_TRACKS {
                    return Err(BAD);
                }
                song(reader, &mut notice)
            })?,
            "Collections" => reader.array(|reader| {
                reader.object(&[], |reader, key| match key {
                    "Id" | "Name" | "EntryIds" => reader.skip(1),
                    _ => Err(UNKNOWN),
                })
            })?,
            _ => return Err(UNKNOWN),
        }
        Ok(())
    })?;
    reader.finish()?;
    Ok(notice)
}

/// Only known metadata is canonicalized. The existing semantic parser keeps
/// titles, tags, dates, appearance, original references and collection links.
/// Its intentionally omitted Source field is accounted for in an explicit
/// producer notice; unknown fields and nonempty LastError are never discarded.
pub(crate) fn canonical_index(index: &[u8]) -> Result<(Vec<u8>, Option<Notice>), String> {
    let document = bundle::manifest::parse(index)?;
    let canonical = bundle::manifest::encode(&document)?;
    if canonical == index {
        return Ok((canonical, None));
    }
    let notice = known_legacy(index)?;
    Ok((canonical, Some(notice)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::current_bundle::tests::fixture;
    use bundle::manifest::{Group, Manifest};

    fn legacy() -> Vec<u8> {
        let files = fixture();
        let mut document = bundle::manifest::parse(&files["library.json"]).unwrap();
        document.tracks.truncate(1);
        document.tracks[0].favorite = true;
        document.tracks[0].tags = vec!["Сохранить метку".into()];
        document.groups = vec![Group {
            id: "00000000000000000000000000000009".into(),
            name: "Сохранить подборку".into(),
            members: vec![document.tracks[0].id.clone()],
        }];
        bundle::manifest::encode(&document).unwrap()
    }

    #[test]
    fn known_legacy_normalization_accounts_for_private_source_and_preserves_portable_metadata() {
        let canonical = legacy();
        assert!(canonical.starts_with(br#"{"Version":1,"#));
        let text = String::from_utf8(canonical.clone()).unwrap();
        let old = text
            .replacen(
                "\"Entry\":{",
                "\"Entry\":{\"Source\":\"C:/owned/private.mid\",\"LastError\":\"\",",
                1,
            )
            .replace(",\"", ",\n\"");
        let before = old.clone();
        let (actual, notice) = canonical_index(old.as_bytes()).unwrap();
        assert_eq!(actual, canonical);
        assert_eq!(
            notice,
            Some(Notice {
                source_paths: 1,
                empty_errors: 1
            })
        );
        assert_eq!(old, before);
        let Manifest { tracks, groups } = bundle::manifest::parse(&actual).unwrap();
        assert!(tracks[0].favorite && tracks[0].original.is_some() && tracks[0].cover.is_some());
        assert_eq!(tracks[0].tags, ["Сохранить метку"]);
        assert_eq!(groups[0].members, [tracks[0].id.clone()]);
        assert_eq!(canonical_index(&canonical).unwrap(), (canonical, None));
    }

    #[test]
    fn unknown_legacy_fields_and_meaningful_old_errors_cannot_be_silently_dropped() {
        let canonical = String::from_utf8(legacy()).unwrap();
        for (from, to) in [
            ("\"Version\":1", "\"Version\":1,\"Future\":true"),
            ("\"Entry\":{", "\"Entry\":{\"Future\":true,"),
            ("\"FileHash\":", "\"Future\":true,\"FileHash\":"),
            ("\"Name\":", "\"Future\":true,\"Name\":"),
            (
                "\"Entry\":{",
                "\"Entry\":{\"LastError\":\"Meaningful old failure\",",
            ),
            (
                "\"Entry\":{",
                "\"Entry\":{\"Source\":\"a\",\"Source\":\"b\",",
            ),
            ("\"Version\":1", "\"Version\":2"),
        ] {
            assert!(canonical_index(canonical.replacen(from, to, 1).as_bytes()).is_err());
        }
    }
}
