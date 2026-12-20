//! A data-only Full selector. Authority still comes from the signed Portable
//! and its current_bundle pin; this file cannot supply a trusted publisher.
#[allow(dead_code)]
#[path = "../../../rust/crates/midi/src/legacy/json/reader.rs"]
mod json;
use json::Reader;

pub const SELECTOR: &str = "Pianino_Full.pnfull";
pub const PORTABLE: &str = "portable.zip";
pub const RESOURCES: &str = "resources/current-bundle";
pub const MANIFEST: &str = "current-bundle.json";
pub const ARCHIVE: &str = "current.pianino.zip";
pub const MAX_ARCHIVE: usize = 256 * 1024 * 1024;
pub const MAX_MANIFEST: usize = 512 * 1024;
pub const MAX_SELECTOR: u64 = 1024;
const BAD: &str = "Некорректный или неполный пакет Full. Выберите полный исходный комплект.";

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn number(value: &str, maximum: usize, zero: bool) -> Result<usize, &'static str> {
    if value.is_empty()
        || value.len() > 10
        || !value.bytes().all(|b| b.is_ascii_digit())
        || value.len() > 1 && value.starts_with('0')
    {
        return Err(BAD);
    }
    value
        .parse()
        .ok()
        .filter(|n| *n <= maximum && (zero || *n > 0))
        .ok_or(BAD)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Personal {
    pub trash: usize,
    pub optional_auto_missing: usize,
    pub metadata_files: usize,
    pub package_manifest: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Spec {
    pub portable: String,
    pub manifest_bytes: usize,
    pub manifest: String,
    pub archive_bytes: usize,
    pub archive: String,
    pub tracks: usize,
    pub originals: usize,
    pub covers: usize,
    pub bytes: usize,
    pub personal: Option<Personal>,
}

impl Spec {
    pub fn parse(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() > MAX_SELECTOR as usize {
            return Err(BAD);
        }
        let text = std::str::from_utf8(raw).map_err(|_| BAD)?;
        let lines: Vec<_> = text.split('\n').collect();
        let personal = match lines.first().copied() {
            Some("PNFULL1")
                if raw.len() <= 512
                    && lines.len() == 12
                    && lines[10] == "END PNFULL1"
                    && lines[11].is_empty() =>
            {
                false
            }
            Some("PNFULL2")
                if lines.len() == 16 && lines[14] == "END PNFULL2" && lines[15].is_empty() =>
            {
                true
            }
            _ => return Err(BAD),
        };
        let [
            portable,
            manifest_bytes,
            manifest,
            archive_bytes,
            archive,
            tracks,
            originals,
            covers,
            bytes,
        ] = &lines[1..10]
        else {
            return Err(BAD);
        };
        if ![portable, manifest, archive]
            .iter()
            .all(|value| digest(value))
        {
            return Err(BAD);
        }
        let tracks = number(tracks, 1024, false)?;
        let personal = if personal {
            let package_manifest = lines[13];
            if !digest(package_manifest) {
                return Err(BAD);
            }
            Some(Personal {
                trash: number(lines[10], 10_000, true)?,
                optional_auto_missing: number(lines[11], tracks, true)?,
                metadata_files: number(lines[12], 20_000, true)?,
                package_manifest: package_manifest.into(),
            })
        } else {
            None
        };
        Ok(Self {
            portable: (*portable).into(),
            manifest_bytes: number(manifest_bytes, MAX_MANIFEST, false)?,
            manifest: (*manifest).into(),
            archive_bytes: number(archive_bytes, MAX_ARCHIVE, false)?,
            archive: (*archive).into(),
            tracks,
            originals: number(originals, tracks, true)?,
            covers: number(covers, tracks, true)?,
            bytes: number(bytes, MAX_ARCHIVE, false)?,
            personal,
        })
    }

    fn schema(&self) -> &'static str {
        if self.personal.is_some() {
            "pianino-current-bundle-v2"
        } else {
            "pianino-current-bundle-v1"
        }
    }

    #[cfg(test)]
    pub fn encode(&self) -> String {
        let header = if self.personal.is_some() {
            "PNFULL2"
        } else {
            "PNFULL1"
        };
        let mut text = format!(
            "{header}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
            self.portable,
            self.manifest_bytes,
            self.manifest,
            self.archive_bytes,
            self.archive,
            self.tracks,
            self.originals,
            self.covers,
            self.bytes
        );
        if let Some(personal) = &self.personal {
            text.push_str(&format!(
                "{}\n{}\n{}\n{}\n",
                personal.trash,
                personal.optional_auto_missing,
                personal.metadata_files,
                personal.package_manifest
            ));
        }
        text.push_str(&format!("END {header}\n"));
        text
    }

    pub fn report(&self) -> Vec<u8> {
        let header = if self.personal.is_some() {
            "PNCURRENT2"
        } else {
            "PNCURRENT1"
        };
        let mut text = format!(
            "{header}\nmanifest_sha256={}\narchive_sha256={}\ntracks={}\noriginals={}\ncovers={}\n",
            self.manifest, self.archive, self.tracks, self.originals, self.covers
        );
        if let Some(personal) = &self.personal {
            text.push_str(&format!("trash={}\noptional_auto_missing={}\nmetadata_files={}\npackage_manifest_sha256={}\n",
                personal.trash, personal.optional_auto_missing, personal.metadata_files, personal.package_manifest));
        }
        text.push_str(&format!(
            "bytes={}\npublished=true\nEND {header}\n",
            self.bytes
        ));
        text.into_bytes()
    }

    pub fn matches_build(&self, build: &[u8]) -> Result<(), &'static str> {
        if build.len() > 64 * 1024 {
            return Err(BAD);
        }
        let text = std::str::from_utf8(build).map_err(|_| BAD)?;
        let mut reader = Reader::new(text);
        let mut found = false;
        reader.object(&[], |r, key| {
            if key == "current_bundle" {
                r.object(
                    &["schema", "manifest_bytes", "manifest_sha256"],
                    |r, key| {
                        match key {
                            "schema" if r.string()?.as_ref() == self.schema() => (),
                            "manifest_bytes"
                                if number(r.number()?, MAX_MANIFEST, false)?
                                    == self.manifest_bytes =>
                            {
                                ()
                            }
                            "manifest_sha256" if r.string()?.as_ref() == self.manifest => (),
                            _ => return Err(BAD),
                        }
                        Ok(())
                    },
                )?;
                found = true;
            } else {
                r.skip(1)?;
            }
            Ok(())
        })?;
        reader.finish()?;
        if !found {
            return Err(BAD);
        }
        Ok(())
    }

    pub fn matches_manifest(&self, raw: &[u8]) -> Result<(), &'static str> {
        if raw.len() != self.manifest_bytes || raw.len() > MAX_MANIFEST {
            return Err(BAD);
        }
        let text = std::str::from_utf8(raw).map_err(|_| BAD)?;
        let mut reader = Reader::new(text);
        let mut count = 0usize;
        let mut total = 0usize;
        let mut originals = 0usize;
        let mut covers = 0usize;
        let mut metadata = 0usize;
        let mut package = false;
        let mut fields = vec![
            "schema",
            "archive",
            "archive_bytes",
            "archive_sha256",
            "tracks",
            "files",
        ];
        if self.personal.is_some() {
            fields.extend(["trash", "optional_auto_missing", "package_manifest_sha256"]);
        }
        reader.object(&fields, |r, key| {
            match key {
                "schema" if r.string()?.as_ref() == self.schema() => (),
                "archive" if r.string()?.as_ref() == ARCHIVE => (),
                "archive_bytes"
                    if number(r.number()?, MAX_ARCHIVE, false)? == self.archive_bytes =>
                {
                    ()
                }
                "archive_sha256" if r.string()?.as_ref() == self.archive => (),
                "tracks" if number(r.number()?, 1024, false)? == self.tracks => (),
                "trash" if self.personal.is_some() => {
                    if number(r.number()?, 10_000, true)?
                        != self.personal.as_ref().ok_or(BAD)?.trash
                    {
                        return Err(BAD);
                    }
                }
                "optional_auto_missing" if self.personal.is_some() => {
                    if number(r.number()?, self.tracks, true)?
                        != self.personal.as_ref().ok_or(BAD)?.optional_auto_missing
                    {
                        return Err(BAD);
                    }
                }
                "package_manifest_sha256" if self.personal.is_some() => {
                    if r.string()?.as_ref() != self.personal.as_ref().ok_or(BAD)?.package_manifest {
                        return Err(BAD);
                    }
                }
                "files" => r.array(|r| {
                    count += 1;
                    if count
                        > if self.personal.is_some() {
                            20_001
                        } else {
                            3073
                        }
                    {
                        return Err(BAD);
                    }
                    r.object(&["path", "bytes", "sha256"], |r, key| {
                        match key {
                            "path" => {
                                let path = r.string()?;
                                originals += usize::from(path.starts_with("originals/"));
                                covers += usize::from(path.starts_with("covers/"));
                                metadata += usize::from(
                                    path.strip_prefix("source/metadata/")
                                        .and_then(|name| {
                                            name.strip_suffix(".json")
                                                .or_else(|| name.strip_suffix(".json.bak"))
                                        })
                                        .is_some_and(digest),
                                );
                                package |= path == "music-transfer.manifest";
                            }
                            "bytes" => {
                                total = total
                                    .checked_add(number(r.number()?, MAX_ARCHIVE, false)?)
                                    .filter(|n| *n <= MAX_ARCHIVE)
                                    .ok_or(BAD)?;
                            }
                            "sha256" if digest(&r.string()?) => (),
                            _ => return Err(BAD),
                        }
                        Ok(())
                    })
                })?,
                _ => return Err(BAD),
            }
            Ok(())
        })?;
        reader.finish()?;
        let wrong = if let Some(personal) = &self.personal {
            count < 4 || !package || metadata != personal.metadata_files
        } else {
            count < 2 || originals != self.originals || covers != self.covers
        };
        if total != self.bytes || wrong {
            return Err(BAD);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value() -> Spec {
        Spec {
            portable: "a".repeat(64),
            manifest_bytes: 120,
            manifest: "b".repeat(64),
            archive_bytes: 200,
            archive: "c".repeat(64),
            tracks: 1,
            originals: 0,
            covers: 0,
            bytes: 100,
            personal: None,
        }
    }

    #[test]
    fn full_selector_is_exact_bounded_and_cannot_supply_runtime_trust() {
        let spec = value();
        assert_eq!(Spec::parse(spec.encode().as_bytes()).unwrap(), spec);
        for raw in [
            spec.encode() + "extra\n",
            spec.encode().replace("PNFULL1", "PNFULL2"),
            spec.encode().replace("\n120\n", "\n0120\n"),
            spec.encode().replace("\n1\n", "\n0\n"),
            spec.encode().replace("\n120\n", "\n524289\n"),
            spec.encode().replace("\n200\n", "\n268435457\n"),
            spec.encode().replace('a', "A"),
            spec.encode().replace("\n0\n0\n", "\n2\n0\n"),
        ] {
            assert!(Spec::parse(raw.as_bytes()).is_err(), "{raw}");
        }
    }

    #[test]
    fn initial_manifest_must_be_pinned_by_the_already_signed_portable_build() {
        let mut spec = value();
        let build = format!(
            "{{\"current_bundle\":{{\"schema\":\"pianino-current-bundle-v1\",\"manifest_bytes\":120,\"manifest_sha256\":\"{}\"}},\"other\":{{\"safe\":true}}}}",
            spec.manifest
        );
        spec.matches_build(build.as_bytes()).unwrap();
        for raw in [
            "{}".into(),
            build.replace(":120", ":true"),
            build.replace(":120", ":121"),
            build.replace("bundle-v1", "bundle-v2"),
            build.replace(&spec.manifest, &"d".repeat(64)),
            build.replace("\"other\"", "\"current_bundle\""),
        ] {
            assert!(spec.matches_build(raw.as_bytes()).is_err());
        }
        assert!(
            std::str::from_utf8(&spec.report())
                .unwrap()
                .ends_with("published=true\nEND PNCURRENT1\n")
        );
        let manifest = format!(
            "{{\"schema\":\"pianino-current-bundle-v1\",\"archive\":\"current.pianino.zip\",\"archive_bytes\":200,\"archive_sha256\":\"{}\",\"tracks\":1,\"files\":[{{\"path\":\"library.json\",\"bytes\":60,\"sha256\":\"{}\"}},{{\"path\":\"songs/00000000000000000000000000000001.mid\",\"bytes\":40,\"sha256\":\"{}\"}}]}}",
            spec.archive, spec.manifest, spec.manifest
        );
        spec.manifest_bytes = manifest.len();
        spec.matches_manifest(manifest.as_bytes()).unwrap();
        for raw in [
            manifest.replace("\"tracks\":1", "\"tracks\":2"),
            manifest.replace("\"bytes\":40", "\"bytes\":41"),
            manifest.replace("songs/", "originals/"),
            manifest.replace("\"files\":", "\"unknown\":true,\"files\":"),
            manifest.replace("\"bytes\":60", "\"bytes\":60,\"bytes\":60"),
        ] {
            spec.manifest_bytes = raw.len();
            assert!(spec.matches_manifest(raw.as_bytes()).is_err());
        }
    }

    #[test]
    fn personal_selector_preserves_scope_counts_and_refuses_version_downgrade() {
        let mut spec = value();
        spec.personal = Some(Personal {
            trash: 2,
            optional_auto_missing: 1,
            metadata_files: 2,
            package_manifest: "d".repeat(64),
        });
        let raw = spec.encode();
        assert_eq!(Spec::parse(raw.as_bytes()).unwrap(), spec);
        let report = String::from_utf8(spec.report()).unwrap();
        assert!(report.starts_with("PNCURRENT2\n"));
        assert!(report.contains("trash=2\noptional_auto_missing=1\nmetadata_files=2\n"));
        assert!(report.ends_with("bytes=100\npublished=true\nEND PNCURRENT2\n"));
        for bad in [
            raw.replace("PNFULL2", "PNFULL1"),
            raw.replace("\n2\n1\n2\n", "\n2\n2\n2\n"),
            raw.replace("\n2\n1\n2\n", "\n10001\n1\n2\n"),
            raw.replace("\n2\n1\n2\n", "\n2\n1\n20001\n"),
            raw.replace(&"d".repeat(64), &"D".repeat(64)),
            format!("{raw}extra\n"),
        ] {
            assert!(Spec::parse(bad.as_bytes()).is_err());
        }
        let build = format!(
            "{{\"current_bundle\":{{\"schema\":\"pianino-current-bundle-v2\",\"manifest_bytes\":120,\"manifest_sha256\":\"{}\"}}}}",
            spec.manifest
        );
        spec.matches_build(build.as_bytes()).unwrap();
        assert!(
            spec.matches_build(build.replace("bundle-v2", "bundle-v1").as_bytes())
                .is_err()
        );
        assert!(value().matches_build(build.as_bytes()).is_err());
    }

    #[test]
    fn personal_manifest_binds_retained_package_and_metadata_count() {
        let mut spec = value();
        spec.personal = Some(Personal {
            trash: 2,
            optional_auto_missing: 1,
            metadata_files: 2,
            package_manifest: "d".repeat(64),
        });
        let files = [
            "library.pianino.zip".to_owned(),
            "legacy-preservation.v1.zip".to_owned(),
            "music-transfer.manifest".to_owned(),
            "music-transfer.txt".to_owned(),
            "source/library.json".to_owned(),
            format!("source/metadata/{}.json", "e".repeat(64)),
            format!("source/metadata/{}.json.bak", "e".repeat(64)),
        ];
        spec.bytes = files.len();
        let members = files
            .iter()
            .map(|name| {
                format!(
                    "{{\"path\":\"{name}\",\"bytes\":1,\"sha256\":\"{}\"}}",
                    "d".repeat(64)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let raw = format!(
            "{{\"schema\":\"pianino-current-bundle-v2\",\"archive\":\"current.pianino.zip\",\"archive_bytes\":200,\"archive_sha256\":\"{}\",\"tracks\":1,\"trash\":2,\"optional_auto_missing\":1,\"package_manifest_sha256\":\"{}\",\"files\":[{members}]}}",
            spec.archive,
            "d".repeat(64)
        );
        spec.manifest_bytes = raw.len();
        spec.matches_manifest(raw.as_bytes()).unwrap();
        for bad in [
            raw.replace("bundle-v2", "bundle-v1"),
            raw.replace("\"trash\":2", "\"trash\":1"),
            raw.replace("\"optional_auto_missing\":1", "\"optional_auto_missing\":0"),
            raw.replace("music-transfer.manifest", "extra-file.manifest"),
            raw.replace(".json.bak", ".image"),
            raw.replace(
                &format!("\"package_manifest_sha256\":\"{}\"", "d".repeat(64)),
                &format!("\"package_manifest_sha256\":\"{}\"", "f".repeat(64)),
            ),
        ] {
            spec.manifest_bytes = bad.len();
            assert!(spec.matches_manifest(bad.as_bytes()).is_err());
        }
    }
}
