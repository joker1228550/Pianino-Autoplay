use super::*;
use crate::plan::legacy_library::MusicFixture;
use crate::{
    catalog_destination::files::ReadSet, legacy_restore, library::Library, music_transfer,
};
use pianino_midi::project_file::sha256;
use std::sync::{Arc, atomic::AtomicBool};

const B: &str = "00000000000000000000000000000002";
const C: &str = "00000000000000000000000000000003";

fn setup() -> (MusicFixture, PathBuf, PathBuf, PathBuf, PathBuf, Pin) {
    let fixture = MusicFixture::new(false);
    let (package, _, _) = fixture.package("Package");
    let resources = fixture.0.join("Prepared");
    let (pin, summary) = prepare_personal(&package, &resources).unwrap();
    assert_eq!(
        (summary.tracks, summary.originals, summary.covers),
        (1, 0, 0)
    );
    let personal = summary.personal.unwrap();
    assert_eq!(
        (
            personal.trash,
            personal.missing_automatic,
            personal.metadata_files
        ),
        (2, 1, 2)
    );
    let build = fixture.0.join("build.json");
    fs::write(&build, format!(r#"{{"current_bundle":{}}}"#, pin.encode())).unwrap();
    let target = fixture.0.join("Profile/PianinoStudio/NeonPreview/Music");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    (fixture, package, resources, build, target, pin)
}

fn read_package(path: &Path) -> music_transfer::Files {
    let (manifest, mut files) = music_transfer::read(path, None, &mut ReadSet::default()).unwrap();
    files.insert(music_transfer::MANIFEST.into(), manifest.encode().unwrap());
    files
}

#[test]
fn personal_full_preparation_preserves_exact_music_package_and_keeps_v1_disjoint() {
    let (_fixture, package, resources, build, _target, expected) = setup();
    assert_eq!(pin(&build).unwrap(), expected);
    let manifest = fs::read(resources.join(MANIFEST_NAME)).unwrap();
    let archive = fs::read(resources.join(ARCHIVE_NAME)).unwrap();
    let original = read_package(&package);
    assert_eq!(
        bundle::zip::read_music_transfer(&archive).unwrap(),
        original
    );
    let parsed = contract::personal::Manifest::parse(&manifest).unwrap();
    assert_eq!(parsed.encode().unwrap(), manifest);
    assert!(contract::Manifest::parse(&manifest).is_err());
    let mut old = expected;
    old.version = contract::Version::Library;
    assert!(contract::verify(&manifest, &archive, old).is_err());
    assert!(prepare_personal(&package, &package.join("InvalidNestedFull")).is_err());
    let mut wrong = parsed.clone();
    wrong.trash += 1;
    let wrong = wrong.encode().unwrap();
    let wrong_pin = Pin {
        version: contract::Version::Music,
        manifest: FilePin::of(&wrong),
    };
    assert!(contract::verify(&wrong, &archive, wrong_pin).is_err());
    for (from, to) in [
        ("\"trash\":2", "\"trash\":02"),
        ("\"tracks\":1", "\"tracks\":1025"),
        ("\"optional_auto_missing\":1", "\"optional_auto_missing\":2"),
        (
            "\"archive\":\"current.pianino.zip\"",
            "\"archive\":\"other.zip\"",
        ),
    ] {
        let invalid = std::str::from_utf8(&manifest).unwrap().replace(from, to);
        assert_ne!(invalid.as_bytes(), manifest);
        assert!(contract::personal::Manifest::parse(invalid.as_bytes()).is_err());
    }
    let mut extra = original.clone();
    extra.insert("settings.json".into(), b"{}".to_vec());
    assert!(bundle::zip::write_music_transfer(&extra).is_err());
    assert_eq!(read_package(&package), original);
}

#[test]
fn personal_full_rehashed_metadata_and_inner_score_damage_are_still_refused() {
    let (_fixture, package, _resources, _build, _target, _pin) = setup();
    let original = read_package(&package);
    for metadata in [true, false] {
        let mut files = original.clone();
        files.remove(music_transfer::MANIFEST);
        if metadata {
            let name = files
                .keys()
                .find(|key| key.starts_with("source/metadata/") && key.ends_with(".json"))
                .unwrap()
                .clone();
            files.insert(name, br#"{"Identity":"changed"}"#.to_vec());
        } else {
            let mut inner = bundle::zip::read(&files[music_transfer::LIBRARY]).unwrap();
            let name = inner
                .keys()
                .find(|key| key.starts_with("songs/"))
                .unwrap()
                .clone();
            inner.insert(name, b"not a score".to_vec());
            files.insert(
                music_transfer::LIBRARY.into(),
                bundle::zip::write(&inner).unwrap(),
            );
        }
        let package = music_transfer::Manifest::of(1, 2, 1, &files).unwrap();
        files.insert(music_transfer::MANIFEST.into(), package.encode().unwrap());
        let archive = bundle::zip::write_music_transfer(&files).unwrap();
        let manifest = contract::personal::Manifest::from_files(&archive, &files)
            .unwrap()
            .encode()
            .unwrap();
        let expected = Pin {
            version: contract::Version::Music,
            manifest: FilePin::of(&manifest),
        };
        assert!(contract::verify(&manifest, &archive, expected).is_err());
    }
}

#[test]
fn personal_initial_music_moves_as_one_directory_and_reopens_restores_and_exports() {
    let (fixture, package, resources, build, target, pin) = setup();
    let original = read_package(&package);
    let preferences = target.parent().unwrap().join("preferences.v1");
    fs::write(&preferences, b"existing preferences").unwrap();
    initial::install(
        &build,
        &resources,
        &target,
        &contract::hex(&pin.manifest.sha256),
    )
    .unwrap();
    assert_eq!(fs::read(&preferences).unwrap(), b"existing preferences");
    let embedded = target.join(music_transfer::working::EMBEDDED);
    assert_eq!(
        read_package(&embedded.join(music_transfer::working::SOURCE)),
        original
    );
    assert_eq!(Library::open(target.clone()).unwrap().songs().len(), 1);
    assert!(target.join("initial-full.v2").is_file());
    assert!(!target.join("initial-full.v1").exists());
    assert!(!target.join("queue.pnq").exists());
    assert!(!target.join("P09").exists());
    assert!(
        !target
            .parent()
            .unwrap()
            .join(music_transfer::working::NAME)
            .exists()
    );
    assert!(
        initial::install(
            &build,
            &resources,
            &target,
            &contract::hex(&pin.manifest.sha256)
        )
        .is_err()
    );
    let moved = fixture.0.join("Moved");
    fs::rename(fixture.0.join("Profile"), &moved).unwrap();
    let target = moved.join("PianinoStudio/NeonPreview/Music");
    let stop = AtomicBool::new(false);
    let snapshot = Arc::new(
        legacy_restore::Snapshot::read(Library::open(target.clone()).unwrap(), &stop).unwrap(),
    );
    assert_eq!(
        (
            snapshot.rows.len(),
            snapshot.pending.len(),
            snapshot.writable
        ),
        (2, 1, true)
    );
    let outcome = snapshot
        .restore(&[B.into(), C.into()], &stop)
        .unwrap()
        .apply(&stop)
        .unwrap();
    assert_eq!(
        (
            outcome.added,
            outcome.existing,
            outcome.library.songs().len()
        ),
        (2, 0, 3)
    );
    assert!(outcome.warning.is_none());
    drop(snapshot);
    let snapshot = Arc::new(
        legacy_restore::Snapshot::read(Library::open(target.clone()).unwrap(), &stop).unwrap(),
    );
    let duplicate = snapshot
        .restore(&[B.into(), C.into()], &stop)
        .unwrap()
        .apply(&stop)
        .unwrap();
    assert_eq!((duplicate.added, duplicate.existing), (0, 2));
    assert!(!target.join("queue.pnq").exists());
    let retained = target
        .join(music_transfer::working::EMBEDDED)
        .join(music_transfer::working::SOURCE);
    assert_eq!(read_package(&retained), original);
    let output = fixture.0.join("Recovered");
    let args = [
        "--export-music-playlist".into(),
        retained.into_os_string(),
        contract::hex(&sha256(&original[music_transfer::MANIFEST])).into(),
        output.clone().into_os_string(),
    ];
    crate::plan::legacy_library::music_command(&args)
        .unwrap()
        .unwrap();
    for id in ["00000000000000000000000000000001", B, C] {
        assert_eq!(
            fs::read(output.join(format!("playlist/{id}.autoplay"))).unwrap(),
            fs::read(fixture.roots().playlist.join(format!("{id}.autoplay"))).unwrap()
        );
    }
    for name in ["library.json", "workspace.json"] {
        assert_eq!(
            fs::read(output.join("playlist").join(name)).unwrap(),
            fs::read(fixture.roots().playlist.join(name)).unwrap()
        );
    }
    assert_eq!(read_package(&package), original);
}

#[test]
fn personal_initial_never_publishes_damaged_stage_or_new_conflicting_origin() {
    for attack in 0..4 {
        let (_fixture, _package, resources, build, target, expected) = setup();
        let result = initial::install_observed(
            &build,
            &resources,
            &target,
            &contract::hex(&expected.manifest.sha256),
            |prepared| {
                match attack {
                    0 => fs::write(
                        prepared
                            .join(music_transfer::working::EMBEDDED)
                            .join(music_transfer::working::INITIAL),
                        b"changed",
                    )
                    .unwrap(),
                    1 => fs::write(target.parent().unwrap().join("native.manifest"), b"foreign")
                        .unwrap(),
                    2 => {
                        fs::create_dir(&target).unwrap();
                        fs::write(target.join("foreign.txt"), b"owner").unwrap();
                    }
                    _ => fs::write(resources.join(ARCHIVE_NAME), b"changed source").unwrap(),
                }
                Ok(())
            },
        );
        assert!(result.is_err());
        assert!(!target.join("music.pnlib").exists());
        assert!(!target.join(music_transfer::working::EMBEDDED).exists());
        if attack == 2 {
            assert_eq!(fs::read(target.join("foreign.txt")).unwrap(), b"owner");
        } else {
            assert!(!target.exists());
        }
    }
}

#[test]
fn embedded_origin_never_falls_back_to_sibling_or_native_seals() {
    let (_fixture, _package, resources, build, target, expected) = setup();
    initial::install(
        &build,
        &resources,
        &target,
        &contract::hex(&expected.manifest.sha256),
    )
    .unwrap();
    let embedded = target.join(music_transfer::working::EMBEDDED);
    let receipt = fs::read(embedded.join(music_transfer::working::NAME)).unwrap();
    for name in [music_transfer::working::NAME, "native.manifest"] {
        let conflicting = target.parent().unwrap().join(name);
        fs::write(&conflicting, &receipt).unwrap();
        assert!(music_transfer::working::inspect(&target, &mut ReadSet::default()).is_err());
        fs::remove_file(conflicting).unwrap();
    }
    fs::write(embedded.join("extra.txt"), b"unknown").unwrap();
    assert!(music_transfer::working::inspect(&target, &mut ReadSet::default()).is_err());
    fs::remove_file(embedded.join("extra.txt")).unwrap();
    fs::write(embedded.join(music_transfer::working::NAME), b"damaged").unwrap();
    assert!(music_transfer::working::inspect(&target, &mut ReadSet::default()).is_err());
    assert_eq!(Library::open(target).unwrap().songs().len(), 1);
}

#[test]
fn native_full_two_binds_music_scope_and_data_copy_cannot_install_or_start_it() {
    let (fixture, _package, resources, build, _target, expected) = setup();
    let source = fixture.0.join("Full");
    let assets = source.join(RESOURCE_DIRECTORY);
    fs::create_dir_all(&assets).unwrap();
    for name in [MANIFEST_NAME, ARCHIVE_NAME] {
        fs::copy(resources.join(name), assets.join(name)).unwrap();
    }
    for name in [
        "Pianino_Studio_Setup.exe",
        "SETUP_RU.md",
        "setup-build.json",
        "README_RU.txt",
        "full.json",
        "SHA256SUMS.txt",
    ] {
        fs::write(source.join(name), b"synthetic data only; never executed").unwrap();
    }
    let portable = b"synthetic software identity, not executable authority";
    fs::write(source.join("portable.zip"), portable).unwrap();
    let manifest = fs::read(assets.join(MANIFEST_NAME)).unwrap();
    let archive = fs::read(assets.join(ARCHIVE_NAME)).unwrap();
    let summary = contract::verify(&manifest, &archive, expected).unwrap();
    let personal = summary.personal.as_ref().unwrap();
    let selector = format!(
        "PNFULL2\n{}\n{}\n{}\n{}\n{}\n1\n0\n0\n{}\n2\n1\n2\n{}\nEND PNFULL2\n",
        contract::hex(&sha256(portable)),
        manifest.len(),
        contract::hex(&expected.manifest.sha256),
        archive.len(),
        contract::hex(&sha256(&archive)),
        summary.bytes,
        contract::hex(&personal.manifest_sha256),
    );
    fs::write(source.join(native_full::SELECTOR), &selector).unwrap();
    assert_eq!(full(&source, expected).unwrap().summary, summary);
    let copied = fixture.0.join("Copied");
    assert_eq!(
        import(
            &build,
            &source,
            &copied,
            &contract::hex(&expected.manifest.sha256)
        )
        .unwrap()
        .1,
        summary
    );
    assert_eq!(fs::read(copied.join(ARCHIVE_NAME)).unwrap(), archive);
    assert_eq!(fs::read_dir(&copied).unwrap().count(), 2);
    assert!(!copied.join("Music").exists());
    for altered in [
        selector.replace("PNFULL2", "PNFULL1"),
        selector.replace("\n2\n1\n2\n", "\n1\n1\n2\n"),
        selector.replace(&contract::hex(&personal.manifest_sha256), &"0".repeat(64)),
        format!("{selector}extra\n"),
    ] {
        fs::write(source.join(native_full::SELECTOR), altered).unwrap();
        assert!(full(&source, expected).is_err());
    }
}

#[test]
fn personal_initial_vocal_metadata_remains_unlinked_even_with_same_named_audio() {
    use pianino_neon::acapella::binding::{Portable, Settings, SongIdentity, Store};
    let (fixture, package, _resources, _build, target, _pin) = setup();
    let mut files = read_package(&package);
    files.remove(music_transfer::MANIFEST);
    let mut inner = bundle::zip::read(&files[music_transfer::LIBRARY]).unwrap();
    let mut library = bundle::manifest::parse(&inner["library.json"]).unwrap();
    let vocal = Portable {
        filename: "Voice.mp3".into(),
        bytes: 6,
        digest: sha256(b"voice!"),
        settings: Settings {
            enabled: true,
            volume: 37,
            offset_ms: -1234,
            normalize: true,
        },
    };
    library.tracks[0].vocal = Some(vocal.clone());
    inner.insert(
        "library.json".into(),
        bundle::manifest::encode(&library).unwrap(),
    );
    files.insert(
        music_transfer::LIBRARY.into(),
        bundle::zip::write(&inner).unwrap(),
    );
    let package_manifest = music_transfer::Manifest::of(1, 2, 1, &files).unwrap();
    fs::write(
        package.join(music_transfer::LIBRARY),
        &files[music_transfer::LIBRARY],
    )
    .unwrap();
    fs::write(
        package.join(music_transfer::MANIFEST),
        package_manifest.encode().unwrap(),
    )
    .unwrap();
    let resources = fixture.0.join("VocalPrepared");
    let (expected, _) = prepare_personal(&package, &resources).unwrap();
    let build = fixture.0.join("vocal-build.json");
    fs::write(
        &build,
        format!(r#"{{"current_bundle":{}}}"#, expected.encode()),
    )
    .unwrap();
    fs::write(target.parent().unwrap().join("Voice.mp3"), b"voice!").unwrap();
    initial::install(
        &build,
        &resources,
        &target,
        &contract::hex(&expected.manifest.sha256),
    )
    .unwrap();
    let library = Library::open(target.clone()).unwrap();
    let song = &library.songs()[0];
    let store = Store::new(&target.join("P09"));
    let binding = store
        .load(SongIdentity {
            id: song.id,
            digest: song.digest,
        })
        .unwrap()
        .unwrap();
    assert_eq!(binding.portable().unwrap(), vocal);
    assert!(binding.needs_relink() && !binding.path().is_absolute());
    assert!(binding.verify(&AtomicBool::new(false)).is_err());
    assert!(
        store
            .catalog(&AtomicBool::new(false))
            .unwrap()
            .tracks
            .is_empty()
    );
    assert!(!target.join("queue.pnq").exists());
}
