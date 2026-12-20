use super::*;

#[test]
fn manifest_is_canonical_bounded_and_rejects_unknown_members() {
    let files = Files::from([
        (LIBRARY.into(), vec![1]),
        (RECEIPT.into(), vec![2]),
        ("source/library.json".into(), vec![3]),
    ]);
    let manifest = Manifest::of(1, 0, 0, &files).unwrap();
    let bytes = manifest.encode().unwrap();
    assert_eq!(Manifest::parse(&bytes).unwrap(), manifest);
    let text = String::from_utf8(bytes).unwrap();
    for bad in [
        text.replace("tracks=1", "tracks=01"),
        text.replace("scope=music-only", "scope=full-profile"),
        text.replace("file=library.pianino.zip", "file=../library.pianino.zip"),
        format!("{text}extra\n"),
        text.replace("trash=0", "trash=1"),
    ] {
        assert!(Manifest::parse(bad.as_bytes()).is_err());
    }
    let mut changed = manifest.clone();
    changed.files.get_mut(LIBRARY).unwrap().bytes = MAX_TOTAL + 1;
    assert!(changed.encode().is_err());
    assert!(manifest.verify(&files).is_err()); // Names/pins alone do not validate a package.
}

#[test]
fn source_member_names_do_not_follow_paths_or_confuse_cover_roles() {
    let key = "1".repeat(64);
    let hash = "2".repeat(16);
    for name in [
        format!("source/original-midi/{key}.mid"),
        format!("source/metadata/{key}.json"),
        format!("source/metadata/{key}.json.bak"),
        format!("source/metadata/covers/user-{key}-{hash}.image"),
        format!("source/cache/covers/auto-{key}-{hash}.image"),
    ] {
        assert!(limit(&name).is_ok());
    }
    for name in [
        format!("source/metadata/covers/auto-{key}-{hash}.image"),
        format!("source/cache/covers/user-{key}-{hash}.image"),
        format!("source/original-midi/../{key}.mid"),
        format!("source/metadata/{key}.json:stream"),
        "settings.json".into(),
        "native.manifest".into(),
        "start.exe".into(),
    ] {
        assert!(limit(&name).is_err());
    }
}

#[test]
fn metadata_identity_uses_the_production_json_reader() {
    assert_eq!(
        metadata_identity(br#"{"Version":1,"Identity":"entry:synthetic","Revision":1}"#).unwrap(),
        "entry:synthetic"
    );
    for bad in [
        &br#"{"Identity":"first","Identity":"second"}"#[..],
        &br#"{"Identity":false}"#[..],
        &br#"{"Version":1}"#[..],
    ] {
        assert!(metadata_identity(bad).is_err());
    }
}

#[test]
fn working_receipt_has_a_distinct_scope_and_canonical_pins() {
    let receipt = working::Receipt {
        package: [1; 32],
        mapping: [2; 32],
        initial: [3; 32],
        tracks: 2,
        trash: 3,
    };
    let bytes = receipt.encode().unwrap();
    assert_eq!(working::Receipt::parse(&bytes).unwrap(), receipt);
    let text = String::from_utf8(bytes).unwrap();
    for bad in [
        text.replace("PIANINO-MUSIC-WORKING-1", "PIANINO-NATIVE-LIBRARY-5"),
        text.replace("scope=music-only", "scope=settings-and-music"),
        text.replace("profile=PianinoStudio/NeonPreview", "profile=../elsewhere"),
        text.replace("tracks=2", "tracks=02"),
        format!("{text}extra\n"),
    ] {
        assert!(working::Receipt::parse(bad.as_bytes()).is_err());
    }
}
