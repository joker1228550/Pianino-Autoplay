use super::super::test_fs::TestDir;
use super::*;

fn song(id: u64, version: u8) -> SongIdentity {
    SongIdentity {
        id,
        digest: [version; 32],
    }
}

fn descriptor() -> Portable {
    Portable {
        filename: "Вокал 🎤.MP3".into(),
        bytes: 9,
        digest: sha256(b"original!"),
        settings: Settings {
            enabled: true,
            volume: 37,
            offset_ms: -1234,
            normalize: true,
        },
    }
}

// Independently assemble both documented record layouts. The only v2 change
// is the magic and meaning of the last text field: a display basename.
fn wire(magic: &[u8; 8], song: SongIdentity, value: &Portable, name: &str) -> Vec<u8> {
    let mut bytes = magic.to_vec();
    bytes.extend(song.id.to_le_bytes());
    bytes.extend(song.digest);
    bytes.extend(value.bytes.to_le_bytes());
    bytes.extend(value.digest);
    bytes.push(value.settings.volume);
    bytes.extend(value.settings.offset_ms.to_le_bytes());
    bytes.push(u8::from(value.settings.enabled) | (u8::from(value.settings.normalize) << 1));
    bytes.extend((name.len() as u32).to_le_bytes());
    bytes.extend(name.as_bytes());
    bytes.extend(sha256(&bytes));
    bytes
}

#[test]
fn export_saved_binding_retains_only_filename_identity_and_exact_settings() {
    let fixture = TestDir::new("vocal-portable");
    let path = fixture.file("Вокал 🎤.MP3", b"original!");
    let stop = AtomicBool::new(false);
    for offset in [i64::MIN, -1234, 0, i64::MAX] {
        let mut expected = descriptor();
        expected.settings.offset_ms = offset;
        let binding = Binding::attach(song(9, 4), path.clone(), expected.settings, &stop).unwrap();
        assert_eq!(binding.portable().unwrap(), expected);
        assert!(!binding.needs_relink());
        let old_bytes = wire(MAGIC, binding.song(), &expected, path.to_str().unwrap());
        assert_eq!(binding.encode().unwrap(), old_bytes);
        assert_eq!(Binding::decode(&old_bytes, binding.song()), Some(binding));
    }
    let binding = Binding::attach(song(9, 4), path.clone(), descriptor().settings, &stop).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(binding.portable().unwrap(), descriptor());
}

#[test]
fn imported_parameters_survive_restart_without_local_path_or_catalog_activation() {
    let fixture = TestDir::new("vocal-pending");
    let value = descriptor();
    let pending = Binding::from_portable(song(42, 7), &value).unwrap();
    assert!(pending.needs_relink());
    assert_eq!(pending.path(), Path::new(&value.filename));
    assert!(!pending.path().is_absolute());
    assert_eq!(pending.portable().unwrap(), value);
    assert_eq!(
        pending.encode().unwrap(),
        wire(PENDING_MAGIC, pending.song(), &value, &value.filename)
    );
    let store = Store::new(&fixture.0);
    store.save(&pending, None).unwrap();
    let loaded = Store::new(&fixture.0)
        .load(pending.song())
        .unwrap()
        .unwrap();
    assert_eq!(loaded, pending);
    assert_eq!(store.load(song(42, 8)).unwrap(), None);
    assert_eq!(store.load(song(43, 7)).unwrap(), None);
    let stop = AtomicBool::new(false);
    assert_eq!(loaded.verify(&stop).unwrap_err(), RELINK);
    assert_eq!(
        loaded
            .reuse_for(song(43, 7), value.settings, &stop)
            .unwrap_err(),
        RELINK
    );
    let catalog = store.catalog(&stop).unwrap();
    assert!(catalog.tracks.is_empty());
    assert_eq!(catalog.skipped, 0);
    store.remove(&loaded).unwrap();
    assert_eq!(store.load(loaded.song()).unwrap(), None);
}

#[test]
fn relocation_requires_exact_size_and_hash_and_preserves_each_setting() {
    let fixture = TestDir::new("vocal-relink");
    let value = descriptor();
    let mut pending = Binding::from_portable(song(42, 7), &value).unwrap();
    let original = pending.clone();
    let stop = AtomicBool::new(false);
    let wrong_same_size = fixture.file("Вокал 🎤.MP3", b"different");
    let wrong_size = fixture.file("Longer.wav", b"original!tail");
    for path in [wrong_same_size, wrong_size] {
        assert_eq!(pending.relocate(path, &stop).unwrap_err(), CHANGED);
        assert_eq!(pending, original);
    }
    let matched = fixture.file("Переименованное аудио.mp3", b"original!");
    assert!(
        pending
            .relocate(matched.clone(), &AtomicBool::new(true))
            .is_err()
    );
    assert_eq!(pending, original);
    let store = Store::new(&fixture.0);
    store.save(&pending, None).unwrap();
    pending.relocate(matched.clone(), &stop).unwrap();
    assert!(!pending.needs_relink());
    assert_eq!(pending.path(), matched);
    assert_eq!(pending.song(), original.song());
    assert_eq!(pending.settings, value.settings);
    pending.verify(&stop).unwrap();
    store.save(&pending, Some(&original)).unwrap();
    assert_eq!(store.load(pending.song()).unwrap(), Some(pending.clone()));
    assert!(pending.encode().unwrap().starts_with(MAGIC));
    assert_eq!(store.save(&original, None), Err(CONFLICT));
    assert_eq!(store.remove(&original), Err(CONFLICT));
    assert_eq!(store.load(pending.song()).unwrap(), Some(pending));
}

#[test]
fn unsafe_filenames_and_invalid_metadata_cannot_become_pending_records() {
    for filename in [
        "",
        ".",
        "..",
        ".mp3",
        "../voice.mp3",
        "/voice.mp3",
        r"folder\voice.mp3",
        r"C:\voice.mp3",
        "C:voice.mp3",
        "voice:stream.mp3",
        "voice\0.mp3",
        "voice\n.mp3",
        "voice\t.mp3",
        "voice*.wav",
        "voice?.wav",
        "voice|.wav",
        "voice<.wav",
        "voice>.wav",
        "voice\".wav",
        "voice.mp3 ",
        "voice.mp3.",
        "voice.exe",
        "CON.wav",
        "con.extra.mp3",
        "PRN.wav",
        "AUX.wav",
        "NUL.wav",
        "LPT1.flac",
        "COM9.mp3",
        "COM².ogg",
        "LPT³.wav",
        "CON .mp3",
        "CONIN$.mp3",
        "CONOUT$.mp3",
        "CLOCK$.mp3",
    ] {
        let mut value = descriptor();
        value.filename = filename.into();
        assert!(value.validate().is_err(), "{filename:?}");
        assert!(Binding::from_portable(song(1, 1), &value).is_err());
        assert!(
            Binding::decode(
                &wire(PENDING_MAGIC, song(1, 1), &value, filename),
                song(1, 1)
            )
            .is_none(),
            "{filename:?}"
        );
    }
    let mut value = descriptor();
    value.filename = format!("{}.mp3", "🎤".repeat(126));
    assert!(value.validate().is_err());
    value.filename = format!("{}.mp3", "a".repeat(251));
    assert!(value.validate().is_ok());
    value.filename.push('a');
    assert!(value.validate().is_err());
    for name in [
        "Вокал 🎤.MP3",
        "song live.ogg",
        "COM10.wav",
        "composition.flac",
    ] {
        value.filename = name.into();
        assert!(value.validate().is_ok(), "{name}");
    }
    value.bytes = 0;
    assert!(value.validate().is_err());
    value.bytes = 1;
    value.settings.volume = 101;
    assert!(value.validate().is_err());
    assert!(Binding::from_portable(song(0, 1), &descriptor()).is_err());
}

#[test]
fn malformed_pending_record_does_not_overwrite_saved_metadata() {
    let fixture = TestDir::new("vocal-malformed");
    let value = descriptor();
    let pending = Binding::from_portable(song(7, 3), &value).unwrap();
    let store = Store::new(&fixture.0);
    store.save(&pending, None).unwrap();
    let record = store.record(pending.song()).unwrap();
    let bytes = fs::read(&record).unwrap();
    for mut bad in [bytes[..bytes.len() - 1].to_vec(), bytes.clone()] {
        bad[0] ^= 1;
        fs::write(&record, &bad).unwrap();
        assert_eq!(store.load(pending.song()), Err(BAD));
        assert_eq!(store.save(&pending, None), Err(BAD));
        assert_eq!(fs::read(&record).unwrap(), bad);
    }
    let mut bad_flags = bytes[..bytes.len() - 32].to_vec();
    bad_flags[97] = 4;
    bad_flags.extend(sha256(&bad_flags));
    assert!(Binding::decode(&bad_flags, pending.song()).is_none());
    assert!(Binding::decode(&bytes, song(8, 3)).is_none());
    assert!(Binding::decode(&bytes, song(7, 4)).is_none());
}

#[test]
fn storage_root_file_is_an_error_and_remains_unchanged() {
    let fixture = TestDir::new("vocal-root-file");
    let store = Store::new(&fixture.0);
    let original = b"existing local vocals file";
    fs::write(&store.root, original).unwrap();
    let pending = Binding::from_portable(song(7, 3), &descriptor()).unwrap();
    let stop = AtomicBool::new(false);
    assert_eq!(store.load(pending.song()), Err(IO));
    assert_eq!(store.catalog(&stop).err(), Some(IO));
    assert_eq!(store.save(&pending, None), Err(IO));
    assert_eq!(fs::read(&store.root).unwrap(), original);
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
}

#[test]
fn storage_parent_file_is_not_mistaken_for_absent_metadata() {
    let fixture = TestDir::new("vocal-parent-file");
    let original = b"existing local P09 file";
    let blocker = fixture.file("P09", original);
    let pending = Binding::from_portable(song(7, 3), &descriptor()).unwrap();
    let stop = AtomicBool::new(false);
    for profile in [blocker.clone(), blocker.join("missing/profile")] {
        let store = Store::new(&profile);
        assert_eq!(store.load(pending.song()), Err(IO));
        assert_eq!(store.catalog(&stop).err(), Some(IO));
        assert_eq!(store.save(&pending, None), Err(IO));
        assert_eq!(fs::read(&blocker).unwrap(), original);
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
    }
}

#[test]
fn absent_storage_below_existing_directories_stays_empty_without_writing() {
    let fixture = TestDir::new("vocal-absent-storage");
    let profile = fixture.0.join("missing/music/P09");
    let store = Store::new(&profile);
    let stop = AtomicBool::new(false);
    for directory in [&fixture.0, &profile, &store.root] {
        fs::create_dir_all(directory).unwrap();
        assert_eq!(store.load(song(7, 3)).unwrap(), None);
        let catalog = store.catalog(&stop).unwrap();
        assert!(catalog.tracks.is_empty());
        assert_eq!(catalog.skipped, 0);
        assert!(!catalog.truncated);
        assert_eq!(fs::read_dir(directory).unwrap().count(), 0);
    }
}

#[cfg(unix)]
#[test]
fn existing_directory_link_remains_valid_but_dangling_storage_is_an_error() {
    let fixture = TestDir::new("vocal-storage-link");
    let directory = fixture.0.join("target");
    let link = fixture.0.join("P09");
    fs::create_dir(&directory).unwrap();
    std::os::unix::fs::symlink(&directory, &link).unwrap();
    let store = Store::new(&link);
    let stop = AtomicBool::new(false);
    assert_eq!(store.load(song(7, 3)).unwrap(), None);
    assert!(store.catalog(&stop).unwrap().tracks.is_empty());
    fs::remove_dir(&directory).unwrap();
    assert_eq!(store.load(song(7, 3)), Err(IO));
    assert_eq!(store.catalog(&stop).err(), Some(IO));
    assert_eq!(fs::read_link(&link).unwrap(), directory);
}

#[cfg(windows)]
#[test]
fn pending_cannot_acquire_audio_lease_before_explicit_verified_relocation() {
    let fixture = TestDir::new("vocal-pending-pin");
    let value = descriptor();
    let pending = Binding::from_portable(song(42, 7), &value).unwrap();
    let stop = AtomicBool::new(false);
    assert_eq!(pending.pin(&stop).err().unwrap(), RELINK);
    assert_eq!(
        pending
            .reuse_pinned_typed(song(43, 7), value.settings, &stop, None)
            .err()
            .unwrap(),
        OperationError::Fault(RELINK.into())
    );
    let wrong = fixture.file("wrong.mp3", b"different");
    assert_eq!(
        pending
            .clone()
            .relocate_pinned_typed(wrong, &stop, None)
            .err()
            .unwrap(),
        OperationError::Fault(CHANGED.into())
    );
    let path = fixture.file("matched.mp3", b"original!");
    let (resolved, pin) = pending
        .clone()
        .relocate_pinned_typed(path.clone(), &stop, None)
        .unwrap();
    assert!(!resolved.needs_relink());
    assert_eq!(resolved.settings, value.settings);
    assert!(!resolved.same_audio_source(&pending));
    assert!(File::options().write(true).open(&path).is_err());
    pin.check_path(&stop).unwrap();
    drop(pin);
    resolved.verify(&stop).unwrap();
}
