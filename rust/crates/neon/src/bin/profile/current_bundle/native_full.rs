//! Compatibility entry for the native Full folder in the existing current
//! collection copy dialog. Data only: no Setup, trust, launch or activation.
//! All locations are fixed literals; a selector cannot supply a path or key.
use super::*;

pub(super) const SELECTOR: &str = "Pianino_Full.pnfull";

pub(super) fn verify(
    source: &Path,
    pin: Pin,
    summary: &Summary,
    manifest: &[u8],
    archive: &[u8],
) -> Result<(), String> {
    members(
        source,
        &[
            ("Pianino_Studio_Setup.exe", false),
            ("SETUP_RU.md", false),
            ("setup-build.json", false),
            (SELECTOR, false),
            ("portable.zip", false),
            ("README_RU.txt", false),
            ("full.json", false),
            ("SHA256SUMS.txt", false),
            ("resources", true),
        ],
    )?;
    // Bound and reject redirected unrelated members too. Their content is
    // never interpreted as permission to execute anything in this data flow.
    for (name, limit) in [
        ("Pianino_Studio_Setup.exe", 16 * 1024 * 1024),
        ("SETUP_RU.md", 128 * 1024),
        ("setup-build.json", 8 * 1024),
        ("README_RU.txt", 64 * 1024),
        ("full.json", 64 * 1024),
        ("SHA256SUMS.txt", 4096),
    ] {
        read(&source.join(name), limit)?;
    }
    let selector = read(&source.join(SELECTOR), 1024)?;
    let portable = read(&source.join("portable.zip"), MAX_ARCHIVE)?;
    let mut expected = format!(
        "PNFULL1\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\nEND PNFULL1\n",
        contract::hex(&FilePin::of(&portable).sha256),
        manifest.len(),
        contract::hex(&pin.manifest.sha256),
        archive.len(),
        contract::hex(&summary.archive_sha256),
        summary.tracks,
        summary.originals,
        summary.covers,
        summary.bytes,
    );
    if let Some(personal) = &summary.personal {
        expected = format!(
            "PNFULL2\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\nEND PNFULL2\n",
            contract::hex(&FilePin::of(&portable).sha256),
            manifest.len(),
            contract::hex(&pin.manifest.sha256),
            archive.len(),
            contract::hex(&summary.archive_sha256),
            summary.tracks,
            summary.originals,
            summary.covers,
            summary.bytes,
            personal.trash,
            personal.missing_automatic,
            personal.metadata_files,
            contract::hex(&personal.manifest_sha256),
        );
    }
    if selector != expected.as_bytes() {
        return Err(BAD.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;

    fn fixture() -> (Fixture, PathBuf, Pin) {
        let fixture = Fixture::new();
        let (source, _build, pin) = fixture.delivery();
        fs::remove_file(source.join(DELIVERY_NAME)).unwrap();
        fs::remove_file(source.join(SOFTWARE_NAME)).unwrap();
        for name in [
            "Pianino_Studio_Setup.exe",
            "SETUP_RU.md",
            "setup-build.json",
            "README_RU.txt",
            "full.json",
            "SHA256SUMS.txt",
        ] {
            fs::write(
                source.join(name),
                b"data-only reader does not execute these members",
            )
            .unwrap();
        }
        let portable = b"bounded exact software payload, not executed by this data-only fixture";
        fs::write(source.join("portable.zip"), portable).unwrap();
        let resources = source.join(RESOURCE_DIRECTORY);
        let manifest = fs::read(resources.join(MANIFEST_NAME)).unwrap();
        let archive = fs::read(resources.join(ARCHIVE_NAME)).unwrap();
        let summary = contract::verify(&manifest, &archive, pin).unwrap();
        fs::write(
            source.join(SELECTOR),
            format!(
                "PNFULL1\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\nEND PNFULL1\n",
                contract::hex(&FilePin::of(portable).sha256),
                manifest.len(),
                contract::hex(&pin.manifest.sha256),
                archive.len(),
                contract::hex(&summary.archive_sha256),
                summary.tracks,
                summary.originals,
                summary.covers,
                summary.bytes,
            ),
        )
        .unwrap();
        (fixture, source, pin)
    }

    #[test]
    fn native_full_routes_only_exact_pinned_resources_through_existing_copy_command() {
        let (_fixture, source, pin) = fixture();
        let value = full(&source, pin).unwrap();
        assert_eq!(value.summary.tracks, 1);
        assert_eq!(
            value.archive,
            fs::read(source.join(RESOURCE_DIRECTORY).join(ARCHIVE_NAME)).unwrap()
        );
        fs::write(source.join("portable.zip"), b"changed").unwrap();
        assert!(full(&source, pin).is_err());
    }

    #[test]
    fn native_full_refuses_unknown_marker_fields_extra_members_and_wrong_build_pin() {
        let (_fixture, source, pin) = fixture();
        let marker = source.join(SELECTOR);
        let original = fs::read(&marker).unwrap();
        for raw in [
            [original.as_slice(), b"../other\n"].concat(),
            String::from_utf8(original.clone())
                .unwrap()
                .replace("PNFULL1", "PNFULL2")
                .into_bytes(),
            String::from_utf8(original.clone())
                .unwrap()
                .replace("\n1\n", "\n01\n")
                .into_bytes(),
        ] {
            fs::write(&marker, raw).unwrap();
            assert!(full(&source, pin).is_err());
        }
        fs::write(marker, original).unwrap();
        fs::write(source.join("extra.key"), b"no trust granted").unwrap();
        assert!(full(&source, pin).is_err());
        fs::remove_file(source.join("extra.key")).unwrap();
        let other = Pin {
            version: contract::Version::Library,
            manifest: FilePin {
                bytes: pin.manifest.bytes,
                sha256: [0; 32],
            },
        };
        assert!(full(&source, other).is_err());
    }
}
