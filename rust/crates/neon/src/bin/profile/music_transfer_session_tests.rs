use super::super::tests::Fixture;
use super::*;

#[test]
fn music_profile_from_legacy_and_package_survives_source_removal_and_folder_move() {
    for input in [Input::Legacy, Input::Package] {
        let fixture = Fixture::new(false);
        let roots = fixture.roots();
        assert!(!roots.settings.join("settings.json").exists());
        let (package, hash, manifest) = fixture.package("Package");
        let source = if input == Input::Legacy {
            &roots.app
        } else {
            &package
        };
        let target = fixture.0.join("Profile");
        let receipt = create(input, source, Some(&roots.local), &hash, &target).unwrap();
        assert_eq!(receipt.preview, Preview::of(&manifest, true).unwrap());
        assert_eq!(inspect(&target).unwrap(), receipt);
        let local = target.join("Working");
        let music = fixture.music(&local);
        let mut library = Library::open(music.clone()).unwrap();
        let first = library.songs()[0].id;
        library.favorite(&[first], true).unwrap();
        fs::remove_dir_all(&roots.app).unwrap();
        fs::remove_dir_all(&package).unwrap();
        let moved = fixture.0.join("MovedProfile");
        fs::rename(&target, &moved).unwrap();
        assert_eq!(inspect(&moved).unwrap(), receipt);
        let local = moved.join("Working");
        let library = Library::open(fixture.music(&local)).unwrap();
        assert!(library.songs()[0].favorite);
        let (trash, _) = working_snapshot(&local, None).unwrap();
        assert_eq!(trash.rows.len(), 2);
        assert!(!local.join(PROFILE).join("settings.json").exists());
        assert!(!fixture.music(&local).join("queue.pnq").exists());
    }
}

#[test]
fn music_profile_refuses_stale_preview_existing_target_and_missing_manual_cover_before_writes() {
    let fixture = Fixture::new(false);
    let roots = fixture.roots();
    let (_, hash, _) = fixture.package("Package");
    let target = fixture.0.join("Profile");
    assert!(
        create(
            Input::Legacy,
            &roots.app,
            Some(&roots.local),
            &"0".repeat(64),
            &target
        )
        .is_err()
    );
    assert!(!target.exists());
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep.txt"), b"owner").unwrap();
    assert!(
        create(
            Input::Legacy,
            &roots.app,
            Some(&roots.local),
            &hash,
            &target
        )
        .is_err()
    );
    assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"owner");
    assert!(!target.join(NAME).exists());
    let manual = Fixture::new(true);
    let roots = manual.roots();
    let target = manual.0.join("Refused");
    assert!(
        create(
            Input::Legacy,
            &roots.app,
            Some(&roots.local),
            &hash,
            &target
        )
        .is_err()
    );
    assert!(!target.exists());
}

#[test]
fn music_profile_inspection_never_accepts_partial_or_changed_retained_origin() {
    let fixture = Fixture::new(false);
    let (package, hash, _) = fixture.package("Package");
    let target = fixture.0.join("Profile");
    let receipt = create(Input::Package, &package, None, &hash, &target).unwrap();
    let marker = target.join(NAME);
    let bytes = fs::read(&marker).unwrap();
    fs::remove_file(&marker).unwrap();
    assert!(inspect(&target).is_err());
    fs::write(&marker, &bytes).unwrap();
    assert_eq!(inspect(&target).unwrap(), receipt);
    let origin = target.join("Working").join(PROFILE).join(working::NAME);
    let original = fs::read(&origin).unwrap();
    fs::write(&origin, b"unapproved").unwrap();
    assert!(inspect(&target).is_err());
    fs::write(&origin, original).unwrap();
    let index = fixture.music(&target.join("Working")).join("music.pnlib");
    let live = fs::read(&index).unwrap();
    fs::remove_file(&index).unwrap();
    assert!(inspect(&target).is_err());
    fs::write(&index, live).unwrap();
    let file = Library::open(fixture.music(&target.join("Working")))
        .unwrap()
        .songs()[0]
        .path
        .clone();
    fs::write(&file, b"changed musical data").unwrap();
    assert!(inspect(&target).is_err());
    assert_eq!(fs::read(&marker).unwrap(), bytes);
}

#[test]
fn music_profile_without_old_trash_has_a_valid_explicit_origin() {
    let fixture = Fixture::new(false);
    let roots = fixture.roots();
    let path = roots.playlist.join("library.json");
    let text = fs::read_to_string(&path).unwrap();
    let prefix = text.split(",\"Trash\":").next().unwrap();
    fs::write(&path, format!("{prefix},\"Trash\":[]}} ")).unwrap();
    fs::write(
        roots.playlist.join("workspace.json"),
        br#"{"Version":1,"Collections":[],"Queue":[]}"#,
    )
    .unwrap();
    let captured = capture(&roots).unwrap();
    let hash = contract::hex(&sha256(&captured.manifest.encode().unwrap()));
    let target = fixture.0.join("Profile");
    let receipt = create(
        Input::Legacy,
        &roots.app,
        Some(&roots.local),
        &hash,
        &target,
    )
    .unwrap();
    assert_eq!(receipt.preview.trash, 0);
    assert_eq!(inspect(&target).unwrap(), receipt);
}
