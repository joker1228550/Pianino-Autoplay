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
}

impl Spec {
    pub fn parse(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() > 512 {
            return Err(BAD);
        }
        let text = std::str::from_utf8(raw).map_err(|_| BAD)?;
        let lines: Vec<_> = text.split('\n').collect();
        let [
            "PNFULL1",
            portable,
            manifest_bytes,
            manifest,
            archive_bytes,
            archive,
            tracks,
            originals,
            covers,
            bytes,
            "END PNFULL1",
            "",
        ] = lines.as_slice()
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
        })
    }

    #[cfg(test)]
    pub fn encode(&self) -> String {
        format!(
            "PNFULL1\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\nEND PNFULL1\n",
            self.portable,
            self.manifest_bytes,
            self.manifest,
            self.archive_bytes,
            self.archive,
            self.tracks,
            self.originals,
            self.covers,
            self.bytes
        )
    }

    pub fn report(&self) -> Vec<u8> {
        format!("PNCURRENT1\nmanifest_sha256={}\narchive_sha256={}\ntracks={}\noriginals={}\ncovers={}\nbytes={}\npublished=true\nEND PNCURRENT1\n",
            self.manifest, self.archive, self.tracks, self.originals, self.covers, self.bytes).into_bytes()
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
                            "schema" if r.string()?.as_ref() == "pianino-current-bundle-v1" => (),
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
        reader.object(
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
                    "schema" if r.string()?.as_ref() == "pianino-current-bundle-v1" => (),
                    "archive" if r.string()?.as_ref() == ARCHIVE => (),
                    "archive_bytes"
                        if number(r.number()?, MAX_ARCHIVE, false)? == self.archive_bytes =>
                    {
                        ()
                    }
                    "archive_sha256" if r.string()?.as_ref() == self.archive => (),
                    "tracks" if number(r.number()?, 1024, false)? == self.tracks => (),
                    "files" => r.array(|r| {
                        count += 1;
                        if count > 3073 {
                            return Err(BAD);
                        }
                        r.object(&["path", "bytes", "sha256"], |r, key| {
                            match key {
                                "path" => {
                                    let path = r.string()?;
                                    originals += usize::from(path.starts_with("originals/"));
                                    covers += usize::from(path.starts_with("covers/"));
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
            },
        )?;
        reader.finish()?;
        if count < 2 || total != self.bytes || originals != self.originals || covers != self.covers
        {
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
}
