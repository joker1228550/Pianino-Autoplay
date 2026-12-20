use super::*;

fn imported_role(fixture: &Temp, chosen: bool, hidden: bool) -> Library {
    let mut files = assets(PNG, ORIGINAL, true, false);
    let text = String::from_utf8(files["library.json"].clone()).unwrap();
    assert_eq!(text.matches("\"UserCover\":true").count(), 1);
    files.insert(
        "library.json".into(),
        text.replace(
            "\"UserCover\":true",
            &format!("\"UserCover\":{chosen},\"CoverHidden\":{hidden}"),
        )
        .into_bytes(),
    );
    let path = fixture.0.join("automatic.zip");
    fs::write(&path, zip::write(&files).unwrap()).unwrap();
    let mut library = Library::open(fixture.dir()).unwrap();
    bundle::import(&library, path, &STOP)
        .unwrap()
        .apply(&mut library)
        .unwrap();
    library
}

#[test]
fn automatic_archive_is_retained_but_never_assigned_as_song_art_without_apply() {
    let f = Temp::new();
    let mut lib = imported_role(&f, false, false);
    let song = lib.songs()[0].clone();
    let source = f.export(&mut lib);
    let info = fs::read(song.path.with_extension("info")).unwrap();
    let input = fs::read(&song.path).unwrap();
    let index = fs::read(f.dir().join("music.pnlib")).unwrap();
    let unselected = Stored {
        mode: Mode::Auto,
        bytes: None,
    };
    assert_eq!(read_choice(&lib), unselected);
    assert_eq!(automatic(lib.directory(), &song).unwrap(), None);

    let (preview, attribution) = archive_preview(lib.directory(), &song).unwrap();
    assert_eq!(preview.mode, Mode::Manual);
    assert_eq!(preview.bytes.as_deref(), Some(PNG));
    assert_eq!(attribution.as_deref(), Some(ARCHIVE_ORIGIN));
    // Preview/Cancel has not touched the saved choice or the imported assets.
    assert_eq!(read_choice(&lib), unselected);
    assert!(!f.dir().join("pn-covers").exists());
    assert_eq!(f.export(&mut lib), source);
    assert!(
        save_with_origin(
            lib.directory(),
            &song,
            preview.mode,
            preview.bytes.as_deref(),
            attribution.as_deref(),
            &AtomicBool::new(true),
        )
        .is_err()
    );
    assert_eq!(read_choice(&lib), unselected);
    assert!(!f.dir().join("pn-covers").exists());

    save_with_origin(
        lib.directory(),
        &song,
        preview.mode,
        preview.bytes.as_deref(),
        attribution.as_deref(),
        &STOP,
    )
    .unwrap();
    let mut reopened = Library::open(f.dir()).unwrap();
    let (chosen, label) = load_with_origin(reopened.directory(), &song).unwrap();
    assert_eq!(chosen, preview);
    assert_eq!(label, attribution);
    let chosen_zip = zip::read(&f.export(&mut reopened)).unwrap();
    let exported = manifest::parse(&chosen_zip["library.json"]).unwrap();
    assert!(exported.tracks[0].cover_was_chosen());
    assert_eq!(chosen_zip[&bundle::cover_key(&exported.tracks[0])], PNG);
    assert_eq!(
        chosen_zip[&bundle::original_key(&sha256(ORIGINAL))],
        ORIGINAL
    );
    assert_eq!(fs::read(&song.path).unwrap(), input);
    assert_eq!(fs::read(song.path.with_extension("info")).unwrap(), info);
    assert_eq!(fs::read(song.path.with_extension("image")).unwrap(), PNG);
    assert_eq!(fs::read(f.dir().join("music.pnlib")).unwrap(), index);

    save(&reopened, Mode::Auto, None).unwrap();
    assert_eq!(read_choice(&reopened), unselected);
    assert_eq!(f.export(&mut reopened), source);
}

#[test]
fn manual_archive_keeps_its_role_and_local_override_during_archive_preview() {
    let f = Temp::new();
    let lib = f.imported();
    let song = &lib.songs()[0];
    assert_eq!(read_choice(&lib).bytes.as_deref(), Some(PNG));
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    let saved = fs::read(file(lib.directory(), song)).unwrap();
    let (preview, attribution) = archive_preview(lib.directory(), song).unwrap();
    assert_eq!(preview.mode, Mode::Auto);
    assert_eq!(preview.bytes.as_deref(), Some(PNG));
    assert_eq!(attribution, None);
    assert_eq!(read_choice(&lib).bytes.as_deref(), Some(RED));
    assert_eq!(fs::read(file(lib.directory(), song)).unwrap(), saved);
}

#[test]
fn unverified_role_never_hides_a_damaged_archive_attachment() {
    let f = Temp::new();
    let lib = imported_role(&f, false, false);
    let song = &lib.songs()[0];
    fs::write(song.path.with_extension("image"), RED).unwrap();
    assert!(load(lib.directory(), song).is_err());
    assert!(archive_preview(lib.directory(), song).is_err());
    assert!(bundle::export(&lib, None, f.0.join("damaged.zip"), &STOP).is_err());
    assert!(!f.dir().join("pn-covers").exists());
}

#[test]
fn hidden_archived_image_requires_explicit_apply_and_can_be_hidden_again() {
    for chosen in [false, true] {
        let f = Temp::new();
        let mut lib = imported_role(&f, chosen, true);
        let song = lib.songs()[0].clone();
        let source = f.export(&mut lib);
        let info = fs::read(song.path.with_extension("info")).unwrap();
        let index = fs::read(f.dir().join("music.pnlib")).unwrap();
        let hidden = Stored {
            mode: Mode::Auto,
            bytes: None,
        };
        assert_eq!(read_choice(&lib), hidden);
        let (preview, origin) = archive_preview(lib.directory(), &song).unwrap();
        assert_eq!(preview.mode, Mode::Manual);
        assert_eq!(preview.bytes.as_deref(), Some(PNG));
        assert_eq!(origin.as_deref(), Some(ARCHIVE_ORIGIN));
        assert_eq!(read_choice(&lib), hidden);
        assert!(!f.dir().join("pn-covers").exists());
        assert_eq!(f.export(&mut lib), source);

        save_with_origin(
            lib.directory(),
            &song,
            preview.mode,
            preview.bytes.as_deref(),
            origin.as_deref(),
            &STOP,
        )
        .unwrap();
        let mut reopened = Library::open(f.dir()).unwrap();
        assert_eq!(read_choice(&reopened), preview);
        let files = zip::read(&f.export(&mut reopened)).unwrap();
        let manifest = manifest::parse(&files["library.json"]).unwrap();
        assert!(manifest.tracks[0].cover_was_chosen());
        assert!(!manifest.tracks[0].cover_hidden());
        assert_eq!(fs::read(song.path.with_extension("image")).unwrap(), PNG);
        assert_eq!(fs::read(song.path.with_extension("info")).unwrap(), info);
        assert_eq!(fs::read(f.dir().join("music.pnlib")).unwrap(), index);

        save(&reopened, Mode::Auto, None).unwrap();
        assert_eq!(read_choice(&reopened), hidden);
        assert_eq!(f.export(&mut reopened), source);
    }
}
