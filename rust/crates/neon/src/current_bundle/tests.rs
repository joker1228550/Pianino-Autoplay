use super::*;
use bundle::manifest::{Manifest as LibraryManifest, Track};
use std::collections::BTreeMap;

const FIRST: &str = "00000000000000000000000000000001";
const SECOND: &str = "00000000000000000000000000000002";
const MIDI: &[u8] = include_bytes!("../../../../fixtures/neon-etude.mid");
const SCORE: &str = include_str!("../../../../fixtures/t05-dusk.autoplay");
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 152, 107, 240, 12, 0, 3,
    33, 1, 180, 144, 122, 174, 97, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

pub(super) fn fixture() -> BTreeMap<String, Vec<u8>> {
    let hash = sha256(MIDI);
    let workspace = format!(
        r#"{{"MusicWorkspace":{{"Version":1,"SourceData":"","SourceDurationMs":10000,"PositionMs":0,"RangeStartMs":0,"RangeEndMs":10000,"RepeatRange":false,"Tracks":[],"Bookmarks":[],"OriginalMidiSha256":"{}"}},"#,
        hex(&hash)
    );
    let score = SCORE.replacen('{', &workspace, 1).into_bytes();
    let library = LibraryManifest {
        tracks: vec![
            Track {
                id: FIRST.into(),
                ext: "autoplay".into(),
                digest: sha256(&score),
                title: "Синтетическая партия".into(),
                cover: Some(sha256(PNG)),
                original: Some(hash),
                ..Default::default()
            },
            Track {
                id: SECOND.into(),
                ext: "mid".into(),
                digest: hash,
                title: "Синтетический MIDI".into(),
                ..Default::default()
            },
        ],
        groups: Vec::new(),
    };
    BTreeMap::from([
        (
            "library.json".into(),
            bundle::manifest::encode(&library).unwrap(),
        ),
        (format!("songs/{FIRST}.autoplay"), score),
        (format!("songs/{SECOND}.mid"), MIDI.to_vec()),
        (format!("covers/{FIRST}.image"), PNG.to_vec()),
        (format!("originals/{}.mid", hex(&hash)), MIDI.to_vec()),
    ])
}

fn seal(files: &BTreeMap<String, Vec<u8>>, tracks: usize) -> (Vec<u8>, Vec<u8>, Pin) {
    let archive = bundle::zip::write(files).unwrap();
    let contract = Manifest::from_files(&archive, files, tracks)
        .unwrap()
        .encode()
        .unwrap();
    let pin = Pin {
        version: Version::Library,
        manifest: FilePin::of(&contract),
    };
    (contract, archive, pin)
}
fn checked(files: &BTreeMap<String, Vec<u8>>) -> Result<Summary, String> {
    let (contract, archive, pin) = seal(files, 2);
    verify(&contract, &archive, pin)
}
fn change_library(
    files: &mut BTreeMap<String, Vec<u8>>,
    change: impl FnOnce(&mut LibraryManifest),
) {
    let mut library = bundle::manifest::parse(&files["library.json"]).unwrap();
    change(&mut library);
    files.insert(
        "library.json".into(),
        bundle::manifest::encode(&library).unwrap(),
    );
}

#[test]
fn pinned_current_bundle_accepts_two_real_decodable_scores_and_complete_dependencies() {
    let files = fixture();
    let (contract, archive, pin) = seal(&files, 2);
    let expected = Summary {
        personal: None,
        tracks: 2,
        originals: 1,
        covers: 1,
        bytes: files.values().map(Vec::len).sum(),
        archive_sha256: sha256(&archive),
    };
    assert_eq!(verify(&contract, &archive, pin).unwrap(), expected);
    let build = format!(
        r#"{{"version":"3.18.7","current_bundle":{}}}"#,
        pin.encode()
    );
    assert_eq!(package_pin(build.as_bytes()).unwrap(), Some(pin));
    assert_eq!(package_pin(br#"{"version":"3.18.7"}"#).unwrap(), None);
    assert_eq!(package_pin(br#"{"current_bundle":null}"#).unwrap(), None);
}

#[test]
fn wrong_pin_corruption_and_count_changes_are_rejected_before_publication() {
    let files = fixture();
    let (contract, mut archive, pin) = seal(&files, 2);
    let mut wrong = pin;
    wrong.manifest.sha256[0] ^= 1;
    assert!(verify(&contract, &archive, wrong).is_err());
    archive[0] ^= 1;
    assert!(verify(&contract, &archive, pin).is_err());
    let (contract, archive, pin) = seal(&files, 1);
    assert!(verify(&contract, &archive, pin).is_err());
    let mut files = files;
    files.insert(
        format!("songs/{SECOND}.mid"),
        b"MThd invalid score".to_vec(),
    );
    let changed = sha256(&files[&format!("songs/{SECOND}.mid")]);
    change_library(&mut files, |library| library.tracks[1].digest = changed);
    assert!(checked(&files).is_err());
}

#[test]
fn missing_original_cover_and_reference_only_original_remain_blocking_with_resealed_hashes() {
    let original = format!("originals/{}.mid", hex(&sha256(MIDI)));
    for missing in [original, format!("covers/{FIRST}.image")] {
        let mut files = fixture();
        files.remove(&missing);
        assert!(checked(&files).is_err());
    }
    // A historical library permits a known original hash without bytes.
    // Release completeness is stricter even after every envelope is resealed.
    let mut files = fixture();
    change_library(&mut files, |library| library.tracks[0].original = None);
    assert!(checked(&files).is_err());

    let mut files = fixture();
    files.remove(&format!("covers/{FIRST}.image"));
    change_library(&mut files, |library| library.tracks[0].cover = None);
    let text = String::from_utf8(files.remove("library.json").unwrap()).unwrap();
    let text = text.replacen("\"UserCover\":false", "\"UserCover\":true", 1);
    let library = bundle::manifest::parse(text.as_bytes()).unwrap();
    files.insert(
        "library.json".into(),
        bundle::manifest::encode(&library).unwrap(),
    );
    assert!(checked(&files).is_err());
}

#[test]
fn cached_cover_metadata_without_an_explicit_portable_image_is_preserved() {
    let mut files = fixture();
    let text = String::from_utf8(files.remove("library.json").unwrap()).unwrap();
    // The second track has no image. Historical HasCover describes its old
    // disposable cache; no CoverHash or UserCover claims an attached asset.
    let split = text.find(&format!("\"Id\":\"{SECOND}\"")).unwrap();
    let text = format!(
        "{}{}",
        &text[..split],
        text[split..].replacen("\"HasCover\":false", "\"HasCover\":true", 1)
    );
    files.insert("library.json".into(), text.clone().into_bytes());
    assert_eq!(checked(&files).unwrap().covers, 1);
    assert_eq!(
        bundle::manifest::encode(&bundle::manifest::parse(text.as_bytes()).unwrap()).unwrap(),
        text.as_bytes()
    );
}

#[test]
fn complete_bundle_preserves_a_structurally_valid_unpaired_original_without_playing_it() {
    let mut original = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x08".to_vec();
    original.extend_from_slice(&[0, 0x80, 60, 0, 0, 0xff, 0x2f, 0]);
    assert!(pianino_midi::validate_source_smf(&original).is_ok());
    assert!(pianino_midi::parse(&original).is_err());
    let hash = sha256(&original);
    let mut files = fixture();
    files.remove(&format!("songs/{SECOND}.mid"));
    files.remove(&format!("originals/{}.mid", hex(&sha256(MIDI))));
    let name = format!("songs/{FIRST}.autoplay");
    let score = String::from_utf8(files.remove(&name).unwrap())
        .unwrap()
        .replace(&hex(&sha256(MIDI)), &hex(&hash))
        .into_bytes();
    let library = LibraryManifest {
        tracks: vec![Track {
            id: FIRST.into(),
            ext: "autoplay".into(),
            digest: sha256(&score),
            title: "Синтетическая партия с исходным MIDI".into(),
            cover: Some(sha256(PNG)),
            original: Some(hash),
            ..Default::default()
        }],
        groups: Vec::new(),
    };
    files.insert(name, score);
    files.insert(
        "library.json".into(),
        bundle::manifest::encode(&library).unwrap(),
    );
    let name = format!("originals/{}.mid", hex(&hash));
    files.insert(name.clone(), original.clone());
    let (manifest, archive, pin) = seal(&files, 1);
    assert_eq!(verify(&manifest, &archive, pin).unwrap().originals, 1);
    assert_eq!(bundle::zip::read(&archive).unwrap()[&name], original);
}

#[test]
fn private_fields_unknown_assets_and_malformed_manifests_are_not_a_complete_bundle() {
    let mut files = fixture();
    let text = String::from_utf8(files.remove("library.json").unwrap()).unwrap();
    files.insert(
        "library.json".into(),
        text.replacen(
            "\"Entry\":{",
            "\"Entry\":{\"Source\":\"C:/private/source.mid\",",
            1,
        )
        .into_bytes(),
    );
    assert!(checked(&files).is_err());

    let (contract, archive, _) = seal(&fixture(), 2);
    let text = String::from_utf8(contract).unwrap();
    for changed in [
        text.replacen("\"tracks\":2", "\"tracks\":2,\"tracks\":2", 1),
        text.replacen("\"tracks\":2", "\"tracks\":2,\"other\":true", 1),
        text.replacen("\"tracks\":2", "\"tracks\":0", 1),
        text.replacen("\"tracks\":2", "\"tracks\":2.0", 1),
        text.replace("library.json", "../library.json"),
        text.replace("library.json", "workspace.json"),
        text.replace("songs/", "trash/"),
        text.replace("current.pianino.zip", "https://elsewhere.invalid/score.zip"),
    ] {
        let pin = Pin {
            version: Version::Library,
            manifest: FilePin::of(changed.as_bytes()),
        };
        assert!(verify(changed.as_bytes(), &archive, pin).is_err());
    }
    let mut manifest = Manifest::parse(text.as_bytes()).unwrap();
    manifest.files.swap(0, 1);
    assert!(manifest.encode().is_err());
    let mut manifest = Manifest::parse(text.as_bytes()).unwrap();
    manifest.files[0].file.bytes = MAX_ARCHIVE + 1;
    assert!(manifest.encode().is_err());
}
