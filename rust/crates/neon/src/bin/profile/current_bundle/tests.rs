use super::*;
use bundle::manifest::{Manifest as LibraryManifest, Track};
use pianino_midi::project_file::sha256;
use std::{collections::BTreeMap, path::PathBuf};

const ID: &str = "00000000000000000000000000000001";
const MIDI: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/neon-etude.mid"
));

pub(super) struct Fixture(pub(super) PathBuf);
impl Fixture {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "pianino-current-bundle-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn source(&self) -> PathBuf {
        let library = LibraryManifest {
            tracks: vec![Track {
                id: ID.into(),
                ext: "mid".into(),
                digest: sha256(MIDI),
                title: "Синтетический пример".into(),
                ..Default::default()
            }],
            groups: Vec::new(),
        };
        let files = BTreeMap::from([
            (
                "library.json".into(),
                bundle::manifest::encode(&library).unwrap(),
            ),
            (format!("songs/{ID}.mid"), MIDI.to_vec()),
        ]);
        let path = self.0.join("source.pianino.zip");
        fs::write(&path, bundle::zip::write(&files).unwrap()).unwrap();
        path
    }
    pub(super) fn delivery(&self) -> (PathBuf, PathBuf, Pin) {
        let source = self.source();
        let prepared = self.0.join("Prepared");
        let (pin, _) = prepare(&source, &prepared).unwrap();
        let full = self.0.join("Full");
        let assets = full.join(RESOURCE_DIRECTORY);
        fs::create_dir_all(&assets).unwrap();
        for name in [MANIFEST_NAME, ARCHIVE_NAME] {
            fs::copy(prepared.join(name), assets.join(name)).unwrap();
        }
        // This test proves the data importer, not executable-package trust.
        // The outer Python delivery reader separately validates real candidates.
        let software = b"synthetic software identity; never executed";
        fs::write(full.join(SOFTWARE_NAME), software).unwrap();
        let delivery = Delivery {
            kind: Kind::Full,
            software: FilePin::of(software),
            current: Some(pin),
        };
        fs::write(full.join(DELIVERY_NAME), delivery.encode().unwrap()).unwrap();
        let build = self.0.join("build.json");
        fs::write(
            &build,
            format!(
                r#"{{"version":"3.18.7","current_bundle":{}}}"#,
                pin.encode()
            ),
        )
        .unwrap();
        (full, build, pin)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn prepared_bundle_and_explicit_full_import_publish_identical_complete_new_directories() {
    let f = Fixture::new();
    let (source, build, expected) = f.delivery();
    let before = fs::read(source.join(RESOURCE_DIRECTORY).join(ARCHIVE_NAME)).unwrap();
    let preview = full(&source, expected).unwrap();
    assert_eq!(preview.summary.tracks, 1);
    assert_eq!((preview.summary.originals, preview.summary.covers), (0, 0));
    let output = f.0.join("PianinoCurrent");
    assert!(!output.exists());
    assert!(import(&build, &source, &output, &"0".repeat(64)).is_err());
    assert!(!output.exists());
    let (actual, summary) = import(
        &build,
        &source,
        &output,
        &contract::hex(&expected.manifest.sha256),
    )
    .unwrap();
    assert_eq!(actual, expected);
    assert_eq!(summary, preview.summary);
    assert_eq!(fs::read(output.join(ARCHIVE_NAME)).unwrap(), before);
    assert_eq!(
        fs::read(source.join(RESOURCE_DIRECTORY).join(ARCHIVE_NAME)).unwrap(),
        before
    );
    assert_eq!(fs::read_dir(&output).unwrap().count(), 2);
    assert!(
        import(
            &build,
            &source,
            &output,
            &contract::hex(&expected.manifest.sha256)
        )
        .is_err()
    );
    assert_eq!(fs::read(output.join(ARCHIVE_NAME)).unwrap(), before);
    assert!(!source.join("PianinoCurrent").exists());
    assert!(
        import(
            &build,
            &source,
            &source.join("PianinoCurrent"),
            &contract::hex(&expected.manifest.sha256)
        )
        .is_err()
    );
}

#[test]
fn absent_pin_corrupt_payload_unexpected_member_and_existing_target_cannot_publish() {
    let f = Fixture::new();
    let (source, build, expected) = f.delivery();
    let output = f.0.join("Destination");
    fs::write(&build, b"{}").unwrap();
    assert!(
        import(
            &build,
            &source,
            &output,
            &contract::hex(&expected.manifest.sha256)
        )
        .is_err()
    );
    assert!(!output.exists());
    fs::write(
        &build,
        format!(r#"{{"current_bundle":{}}}"#, expected.encode()),
    )
    .unwrap();
    fs::write(source.join("unexpected.txt"), b"not part of delivery").unwrap();
    assert!(
        import(
            &build,
            &source,
            &output,
            &contract::hex(&expected.manifest.sha256)
        )
        .is_err()
    );
    fs::remove_file(source.join("unexpected.txt")).unwrap();
    let payload = source.join(RESOURCE_DIRECTORY).join(ARCHIVE_NAME);
    let bytes = fs::read(&payload).unwrap();
    fs::write(&payload, b"corrupted archive").unwrap();
    assert!(
        import(
            &build,
            &source,
            &output,
            &contract::hex(&expected.manifest.sha256)
        )
        .is_err()
    );
    assert!(!output.exists());
    fs::write(payload, bytes).unwrap();
    fs::write(&output, b"existing user file").unwrap();
    assert!(
        import(
            &build,
            &source,
            &output,
            &contract::hex(&expected.manifest.sha256)
        )
        .is_err()
    );
    assert_eq!(fs::read(output).unwrap(), b"existing user file");
}

#[test]
fn update_delivery_has_no_resource_contract_and_is_never_a_current_bundle_source() {
    let f = Fixture::new();
    let (source, _, pin) = f.delivery();
    let mut delivery = Delivery::parse(&fs::read(source.join(DELIVERY_NAME)).unwrap()).unwrap();
    delivery.kind = Kind::Update;
    assert!(delivery.encode().is_err());
    delivery.current = None;
    let bytes = delivery.encode().unwrap();
    assert_eq!(Delivery::parse(&bytes).unwrap(), delivery);
    fs::write(source.join(DELIVERY_NAME), bytes).unwrap();
    assert!(full(&source, pin).is_err());
}

#[test]
fn known_v1_source_normalizes_only_index_and_preserves_scores_collections_and_uploaded_archive() {
    let f = Fixture::new();
    let score = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/t08-tail.autoplay"
    ));
    let library = LibraryManifest {
        tracks: vec![Track {
            id: ID.into(),
            ext: "autoplay".into(),
            digest: sha256(score),
            title: "Синтетический portable Version 1".into(),
            ..Default::default()
        }],
        groups: vec![bundle::manifest::Group {
            id: "00000000000000000000000000000009".into(),
            name: "Синтетическая подборка".into(),
            members: vec![ID.into()],
        }],
    };
    let canonical = bundle::manifest::encode(&library).unwrap();
    let legacy = String::from_utf8(canonical.clone())
        .unwrap()
        .replacen(
            "\"Entry\":{",
            "\"Entry\":{\"Source\":\"C:/owned/source.mid\",\"LastError\":\"\",",
            1,
        )
        .replace(",\"", ",\n\"")
        .into_bytes();
    let name = format!("songs/{ID}.autoplay");
    let files = BTreeMap::from([
        ("library.json".into(), legacy.clone()),
        (name.clone(), score.to_vec()),
    ]);
    let raw = bundle::zip::write(&files).unwrap();
    let source = f.0.join("legacy.pianino.zip");
    fs::write(&source, &raw).unwrap();
    let target = f.0.join("Canonical");
    let (pin, summary) = prepare(&source, &target).unwrap();
    assert_eq!(summary.tracks, 1);
    assert_eq!(fs::read(&source).unwrap(), raw);
    let archive = fs::read(target.join(ARCHIVE_NAME)).unwrap();
    let actual = bundle::zip::read(&archive).unwrap();
    assert_eq!(actual.len(), 2);
    assert_eq!(actual[&name], score);
    assert_eq!(actual["library.json"], canonical);
    assert_eq!(
        contract::verify(
            &fs::read(target.join(MANIFEST_NAME)).unwrap(),
            &archive,
            pin
        )
        .unwrap(),
        summary
    );
    let mut unknown = files;
    unknown.insert(
        "library.json".into(),
        String::from_utf8(legacy)
            .unwrap()
            .replacen("\"Version\":1", "\"Version\":1,\"FutureMetadata\":true", 1)
            .into_bytes(),
    );
    fs::write(&source, bundle::zip::write(&unknown).unwrap()).unwrap();
    let refused = f.0.join("Refused");
    assert!(prepare(&source, &refused).is_err());
    assert!(!refused.exists());
}

#[test]
fn ordinary_publication_failures_clean_only_the_unchanged_owned_stage() {
    for boundary in [0, 1] {
        let f = Fixture::new();
        let target = f.0.join("NoPartialCopy");
        let result = publish_observed(
            &target,
            b"verified manifest",
            b"verified archive",
            |_, index| {
                if index == boundary {
                    Err("Injected prepublication write failure".into())
                } else {
                    Ok(())
                }
            },
        );
        assert!(result.is_err());
        assert!(!target.exists());
        assert_eq!(fs::read_dir(&f.0).unwrap().count(), 0);
    }
    // A destination that appears only at the publication boundary is kept,
    // and the owned stage is still removed after the atomic no-replace refusal.
    let f = Fixture::new();
    let target = f.0.join("NewOwner");
    assert!(
        publish_observed(&target, b"manifest", b"archive", |_, index| {
            if index == 1 {
                fs::create_dir(&target).unwrap();
            }
            Ok(())
        })
        .is_err()
    );
    assert!(target.is_dir());
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 1);

    // The same cleanup must not touch a stage whose membership was changed
    // by another writer, even though the first file is our known manifest.
    let f = Fixture::new();
    let target = f.0.join("NoCopy");
    let mut changed = PathBuf::new();
    let result = publish_observed(&target, b"manifest", b"archive", |stage, _| {
        changed = stage.to_owned();
        fs::write(stage.join("foreign.txt"), b"Other writer").unwrap();
        Err("Injected changed stage".into())
    });
    assert!(result.unwrap_err().contains("не удаляли"));
    assert!(!target.exists());
    assert_eq!(
        fs::read(changed.join("foreign.txt")).unwrap(),
        b"Other writer"
    );
    assert_eq!(fs::read(changed.join(MANIFEST_NAME)).unwrap(), b"manifest");
}

#[cfg(unix)]
#[test]
fn redirected_required_resource_directory_is_refused() {
    let f = Fixture::new();
    let (source, build, expected) = f.delivery();
    let assets = source.join(RESOURCE_DIRECTORY);
    let other = f.0.join("Other");
    fs::rename(&assets, &other).unwrap();
    std::os::unix::fs::symlink(&other, &assets).unwrap();
    let output = f.0.join("NoCopy");
    assert!(
        import(
            &build,
            &source,
            &output,
            &contract::hex(&expected.manifest.sha256)
        )
        .is_err()
    );
    assert!(!output.exists());
}
