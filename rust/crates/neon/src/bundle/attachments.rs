//! Exercise a hand-written v1 manifest so the input does not depend on
//! our own encoder. This is a synthetic fixture, not an export from .NET.
use super::*;

const ID: &str = "deadbeefcafebabe0000000000000001";
pub(super) const ORIGINAL: &[u8] = include_bytes!("../../../../fixtures/p06-dusk.mid");
const SONG: &str = include_str!("../../../../fixtures/t05-dusk.autoplay");
// One RGB pixel with an ordinary zlib-compressed IDAT.
pub(super) const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 152, 107, 240, 12, 0, 3,
    33, 1, 180, 144, 122, 174, 97, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
static STOP: AtomicBool = AtomicBool::new(false);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("pn-art-{}", token()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn open(&self) -> Library {
        Library::open(self.0.join("Музыка")).unwrap()
    }
    fn save(&self, files: &Files) -> PathBuf {
        let archive = self.0.join("Вход.pianino.zip");
        fs::write(&archive, zip::write(files).unwrap()).unwrap();
        archive
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn assets(cover: &[u8], midi: &[u8], checked: bool, in_game: bool) -> Files {
    let original = hex(&sha256(midi));
    let workspace = format!(
        r#"{{"MusicWorkspace":{{"Version":1,"SourceData":"","SourceDurationMs":10000,
        "PositionMs":0,"RangeStartMs":0,"RangeEndMs":10000,"RepeatRange":false,
        "Tracks":[],"Bookmarks":[],"OriginalMidiSha256":"{original}"}},"#
    );
    let song = SONG.replacen('{', &workspace, 1).into_bytes();
    let digest = hex(&sha256(&song));
    let image = hex(&sha256(cover));
    let json = format!(
        r#"{{
      "Version":1, "Collections":[],
      "Songs":[{{
        "Artist":"Утренний ансамбль", "Title":"Сумерки", "UserCover":true,
        "CoverHash":"{image}", "OriginalIncluded":true, "FileHash":"{digest}",
        "Entry":{{
            "Id":"{ID}", "FileName":"{ID}.autoplay", "Title":"Дуэт",
            "ContentHash":"{original}", "OriginalMidiSha256":"{original}",
            "CheckedInStudio":{checked}, "VerifiedInGame":{in_game},
            "VerifiedAtUtc":"\/Date(1710000000000)\/", "Tags":["тема"],
            "Source":"D:\\private\\music.mid","HasCover":true
        }}
      }}]
    }}"#
    );
    Files::from([
        ("library.json".into(), json.into_bytes()),
        (format!("songs/{ID}.autoplay"), song),
        (format!("covers/{ID}.image"), cover.to_vec()),
        (format!("originals/{original}.mid"), midi.to_vec()),
    ])
}

#[test]
fn metadata_and_attachments_survive_restart_without_the_archive() {
    for checked in [true, false] {
        let f = Fixture::new();
        let mut lib = f.open();
        let source = assets(PNG, ORIGINAL, checked, !checked);
        let archive = f.save(&source);
        let plan = import(&lib, archive.clone(), &STOP).unwrap();
        assert_eq!(plan.summary.added, 1);
        assert!(!lib.directory().exists());
        plan.apply(&mut lib).unwrap();
        fs::remove_file(archive).unwrap();
        drop(lib);
        let mut lib = f.open();
        let song = &lib.songs()[0];
        assert_eq!(lib.checked(song.id), checked);
        assert_eq!(lib.tags(song.id), ["тема"]);
        let sidecar = fs::read(song.path.with_extension("info")).unwrap();
        assert!(!std::str::from_utf8(&sidecar).unwrap().contains("private"));
        let saved = manifest::parse(&sidecar).unwrap();
        assert!(saved.groups.is_empty());
        assert_eq!(saved.tracks[0].original, Some(sha256(ORIGINAL)));
        assert_eq!(saved.tracks[0].cover, Some(sha256(PNG)));
        lib.rename(song.id, "Мой дуэт").unwrap();
        let copy = f.0.join("Выход.pianino.zip");
        let plan = export(&lib, None, copy.clone(), &STOP).unwrap();
        assert!(!plan.summary.native);
        plan.apply(&mut lib).unwrap();
        let files = zip::read(&fs::read(copy).unwrap()).unwrap();
        let json = std::str::from_utf8(&files["library.json"]).unwrap();
        assert!(json.contains(r#""Artist":"Утренний ансамбль""#));
        assert_eq!(json.matches(r#""Title":"Мой дуэт""#).count(), 2);
        assert!(!json.contains("Сумерки"));
        assert!(json.contains(r#""UserTitle":true"#));
        assert!(json.contains(r#""TitleIsCustom":true"#));
        assert!(json.contains(&format!(r#""VerifiedInGame":{}"#, !checked)));
        assert!(!json.contains("private"));
        let m = manifest::parse(json.as_bytes()).unwrap();
        assert!(!manifest::is_native(&m));
        let t = &m.tracks[0];
        assert_eq!(t.title, "Мой дуэт");
        assert_eq!(t.checked, checked);
        assert_ne!(t.id, ID);
        assert_eq!(files[&song_key(t)], source[&format!("songs/{ID}.autoplay")]);
        assert_eq!(files[&cover_key(t)], PNG);
        assert_eq!(files[&original_key(&sha256(ORIGINAL))], ORIGINAL);
        assert_eq!(files.len(), 4);
    }
}

#[test]
fn current_bundle_unpaired_source_original_survives_library_import_restart_and_export() {
    let original = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x08\0\x80\x3c\0\0\xff\x2f\0";
    assert!(pianino_midi::validate_source_smf(original).is_ok());
    assert!(pianino_midi::parse(original).is_err());
    let f = Fixture::new();
    let source = assets(PNG, original, true, false);
    let archive = f.save(&source);
    let before = fs::read(&archive).unwrap();
    let mut library = f.open();
    let plan = import(&library, archive.clone(), &STOP).unwrap();
    assert!(!library.directory().exists());
    assert_eq!(plan.apply(&mut library).unwrap().added, 1);
    drop(library);
    let mut library = f.open();
    let song = &library.songs()[0];
    assert_eq!(
        fs::read(&song.path).unwrap(),
        source[&format!("songs/{ID}.autoplay")]
    );
    let stored = song
        .path
        .with_file_name(format!("original-{}.mid", hex(&sha256(original))));
    assert_eq!(fs::read(stored).unwrap(), original);
    let output = f.0.join("Exact-original.pianino.zip");
    export(&library, None, output.clone(), &STOP)
        .unwrap()
        .apply(&mut library)
        .unwrap();
    let files = zip::read(&fs::read(output).unwrap()).unwrap();
    assert_eq!(files[&original_key(&sha256(original))], original);
    let manifest = manifest::parse(&files["library.json"]).unwrap();
    assert_eq!(
        files[&song_key(&manifest.tracks[0])],
        source[&format!("songs/{ID}.autoplay")]
    );
    assert_eq!(fs::read(archive).unwrap(), before);

    // Envelope checksums and the workspace link are regenerated around bad
    // SMF bytes, so a refusal must come from the real attachment decoder.
    for bad in [&original[..original.len() - 1], &b"MThd broken"[..]] {
        let separate = Fixture::new();
        let library = separate.open();
        let archive = separate.save(&assets(PNG, bad, true, false));
        assert!(import(&library, archive, &STOP).is_err());
        assert!(!library.directory().exists());
    }
}

#[test]
fn untouched_dual_titles_and_fresh_records_keep_their_serialized_bytes() {
    let files = assets(PNG, ORIGINAL, false, false);
    let mut m = manifest::parse(&files["library.json"]).unwrap();
    let expected = manifest::encode(&m).unwrap();
    m.tracks[0].set_library_title("Дуэт");
    assert_eq!(manifest::encode(&m).unwrap(), expected);
    assert!(std::str::from_utf8(&expected).unwrap().contains("Сумерки"));

    m.tracks[0] = Track {
        id: ID.into(),
        ext: "autoplay".into(),
        title: "С нуля".into(),
        ..Track::default()
    };
    let fresh = manifest::encode(&m).unwrap();
    m.tracks[0].title.clear();
    m.tracks[0].set_library_title("С нуля");
    assert_eq!(manifest::encode(&m).unwrap(), fresh);
}

#[test]
fn renamed_titles_at_and_above_legacy_utf16_limit_survive_reimport() {
    let files = assets(PNG, ORIGINAL, false, false);
    let limit = format!("{}🎹", "a".repeat(510));
    for (title, native) in [(limit.clone(), false), (format!("{limit}!"), true)] {
        let mut m = manifest::parse(&files["library.json"]).unwrap();
        m.tracks[0].set_library_title(&title);
        assert_eq!(manifest::is_native(&m), native);
        let encoded = manifest::encode(&m).unwrap();
        let json = std::str::from_utf8(&encoded).unwrap();
        assert_eq!(json.matches(&title).count(), if native { 1 } else { 2 });
        assert!(!json.contains("Сумерки"));
        assert!(json.contains(r#""UserTitle":true"#));
        assert!(json.contains(r#""TitleIsCustom":true"#));
        let restored = manifest::parse(&encoded).unwrap();
        assert_eq!(restored.tracks[0].title, title);
        assert_eq!(manifest::encode(&restored).unwrap(), encoded);
    }
}

#[test]
fn stale_rehashed_missing_or_extra_assets_fail_before_any_write() {
    let f = Fixture::new();
    let lib = f.open();
    let reject = |files: Files| {
        let archive = f.save(&files);
        assert!(import(&lib, archive, &STOP).is_err());
        assert!(!lib.directory().exists());
    };
    let good = assets(PNG, ORIGINAL, true, false);
    assert!(import(&lib, f.save(&good), &STOP).is_ok());
    for key in [
        format!("covers/{ID}.image"),
        original_key(&sha256(ORIGINAL)),
    ] {
        let mut bad = good.clone();
        bad.get_mut(&key).unwrap()[0] ^= 1;
        reject(bad.clone());
        bad.remove(&key);
        reject(bad);
    }
    let mut extra = good;
    extra.insert(format!("covers/{}.image", "f".repeat(32)), PNG.to_vec());
    reject(extra);
    // Recalculate the manifest digests and ZIP checksums around bad payloads.
    reject(assets(&PNG[..PNG.len() - 1], ORIGINAL, true, false));
    reject(assets(PNG, b"MThd broken", true, false));
}

#[test]
fn valid_legacy_tags_beyond_local_limits_are_not_truncated() {
    let f = Fixture::new();
    let lib = f.open();
    let long = format!(r#""{}""#, "ь".repeat(33));
    let many = (1..=17)
        .map(|i| format!(r#""Тег {i}""#))
        .collect::<Vec<_>>()
        .join(",");
    for tags in [long, many] {
        let mut files = assets(PNG, ORIGINAL, false, false);
        let json = std::str::from_utf8(&files["library.json"])
            .unwrap()
            .replace(r#""тема""#, &tags);
        assert!(manifest::parse(json.as_bytes()).is_ok());
        files.insert("library.json".into(), json.into_bytes());
        let err = import(&lib, f.save(&files), &STOP).err().unwrap();
        assert!(err.contains("тег"), "{err}");
        assert!(!lib.directory().exists());
    }
}

#[test]
fn corrupt_sidecars_block_export_without_publishing_a_partial_zip() {
    let f = Fixture::new();
    let mut lib = f.open();
    let path = f.save(&assets(PNG, ORIGINAL, false, true));
    import(&lib, path, &STOP).unwrap().apply(&mut lib).unwrap();
    let song = &lib.songs()[0].path;
    let original = song.with_file_name(format!("original-{}.mid", hex(&sha256(ORIGINAL))));
    let dest = f.0.join("Проверка.zip");
    for file in [
        song.with_extension("image"),
        original,
        song.with_extension("info"),
    ] {
        let bytes = fs::read(&file).unwrap();
        fs::write(&file, b"broken").unwrap();
        assert!(export(&lib, None, dest.clone(), &STOP).is_err());
        fs::remove_file(&file).unwrap();
        assert!(export(&lib, None, dest.clone(), &STOP).is_err());
        assert!(!dest.exists());
        fs::write(file, bytes).unwrap();
    }
    assert!(export(&lib, None, dest, &STOP).is_ok());
}

#[test]
fn attached_original_requires_the_same_hash_in_the_score_workspace() {
    let f = Fixture::new();
    let lib = f.open();
    let source = assets(PNG, ORIGINAL, true, false);
    let key = format!("songs/{ID}.autoplay");
    let mismatched = std::str::from_utf8(&source[&key])
        .unwrap()
        .replace(&hex(&sha256(ORIGINAL)), &"f".repeat(64));
    for score in [SONG, mismatched.as_str()] {
        let mut files = source.clone();
        let mut doc = manifest::parse(&files["library.json"]).unwrap();
        doc.tracks[0].digest = sha256(score.as_bytes());
        files.insert(key.clone(), score.as_bytes().to_vec());
        files.insert("library.json".into(), manifest::encode(&doc).unwrap());
        assert!(import(&lib, f.save(&files), &STOP).is_err());
        assert!(!lib.directory().exists());
    }
    // An ordinary document need not carry its original MIDI with it.
    let mut files = source;
    files.remove(&original_key(&sha256(ORIGINAL)));
    let mut doc = manifest::parse(&files["library.json"]).unwrap();
    doc.tracks[0].original = None;
    files.insert("library.json".into(), manifest::encode(&doc).unwrap());
    let mut lib = lib;
    import(&lib, f.save(&files), &STOP)
        .unwrap()
        .apply(&mut lib)
        .unwrap();
    let info = fs::read(lib.songs()[0].path.with_extension("info")).unwrap();
    let saved = manifest::parse(&info).unwrap();
    assert_eq!(saved.tracks[0].original, None);
    assert_eq!(saved.tracks[0].original_hash(), Some(sha256(ORIGINAL)));
}

#[test]
fn moved_profile_exports_the_same_zip_and_keeps_attachments_bound() {
    let f = Fixture::new();
    let mut lib = f.open();
    let source = assets(PNG, ORIGINAL, true, false);
    let archive = f.save(&source);
    import(&lib, archive.clone(), &STOP)
        .unwrap()
        .apply(&mut lib)
        .unwrap();
    fs::remove_file(archive).unwrap();
    let id = lib.songs()[0].id;
    lib.rename(id, "Концертный дуэт").unwrap();
    let backup = |lib: &mut Library, name: &str| {
        let path = f.0.join(name);
        export(lib, None, path.clone(), &STOP)
            .unwrap()
            .apply(lib)
            .unwrap();
        fs::read(path).unwrap()
    };
    let before = backup(&mut lib, "До.zip");
    let old = lib.directory().to_owned();
    let old_song = lib.songs()[0].path.clone();
    let index = fs::read(old.join("music.pnlib")).unwrap();
    drop(lib);

    let mut parent = f.0.clone();
    for n in 1..=10 {
        parent.push(format!("Записи с большой сцены {n}"));
    }
    fs::create_dir_all(&parent).unwrap();
    let moved = parent.join("Музыка");
    fs::rename(&old, &moved).unwrap();
    let expected = moved.join(old_song.strip_prefix(&old).unwrap());
    assert!(expected.to_str().unwrap().encode_utf16().count() > 260);
    // The old location now has the same song but none of its attachments.
    fs::create_dir_all(old_song.parent().unwrap()).unwrap();
    let bytes = &source[&format!("songs/{ID}.autoplay")];
    fs::write(&old_song, bytes).unwrap();

    let mut lib = Library::open(moved.clone()).unwrap();
    let song = &lib.songs()[0];
    assert_eq!(song.id, id);
    assert_eq!(song.path, expected);
    assert_eq!(song.title, "Концертный дуэт");
    assert_eq!(lib.tags(id), ["тема"]);
    assert!(lib.checked(id));
    assert!(
        lib.relink(id, old_song.clone())
            .unwrap_err()
            .contains("ZIP")
    );
    let after = backup(&mut lib, "После.zip");
    assert_eq!(before, after);
    let files = zip::read(&after).unwrap();
    let doc = manifest::parse(&files["library.json"]).unwrap();
    let track = &doc.tracks[0];
    assert_eq!(&files[&song_key(track)], bytes);
    assert_eq!(files[&cover_key(track)], PNG);
    assert_eq!(files[&original_key(&sha256(ORIGINAL))], ORIGINAL);
    assert_eq!(fs::read(moved.join("music.pnlib")).unwrap(), index);
    assert_eq!(fs::read(old_song).unwrap(), *bytes);
}

#[path = "attachments/interop.rs"]
mod interop;
