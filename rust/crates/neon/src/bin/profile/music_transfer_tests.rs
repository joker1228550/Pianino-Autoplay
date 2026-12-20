use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

const A: &str = "00000000000000000000000000000001";
const B: &str = "00000000000000000000000000000002";
const C: &str = "00000000000000000000000000000003";
const SONG: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
const TRASH: &[u8] = include_bytes!("../../../../../fixtures/t05-streams.autoplay");
const MIDI: &[u8] = include_bytes!("../../../../../fixtures/p06-dusk.mid");
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 152, 107, 240, 12, 0, 3,
    33, 1, 180, 144, 122, 174, 97, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

pub(crate) struct Fixture(pub(crate) PathBuf);
impl Fixture {
    pub(crate) fn new(user_cover: bool) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pn-music-transfer-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(path.join("App/UserData/playlist")).unwrap();
        fs::create_dir_all(path.join("App/UserData/workspace/metadata/covers")).unwrap();
        fs::create_dir_all(path.join("App/UserData/workspace/original-midi")).unwrap();
        fs::create_dir(path.join("Local")).unwrap();
        let value = Self(path);
        let roots = value.roots();
        for (id, bytes) in [(A, SONG), (B, TRASH), (C, TRASH)] {
            fs::write(roots.playlist.join(format!("{id}.autoplay")), bytes).unwrap();
        }
        let entry = |id: &str, bytes: &[u8], cover: bool| {
            format!(
                r#"{{"Id":"{id}","FileName":"{id}.autoplay","Title":"Партия","ContentHash":"{}","HasCover":{cover},"Source":"C:/Private/source.mid"}}"#,
                contract::hex(&sha256(bytes))
            )
        };
        let index = format!(
            r#"{{"Version":1,"LegacyImported":true,"Repeat":"None","Shuffle":false,"Entries":[{}],"Trash":[{{"Entry":{},"Position":1,"BatchId":"{B}","RemovedAtUtc":"\/Date(1790000000000)\/"}},{{"Entry":{},"Position":2,"BatchId":"{C}","RemovedAtUtc":"\/Date(1790000000001)\/"}}]}}"#,
            entry(A, SONG, true),
            entry(B, TRASH, false),
            entry(C, TRASH, false)
        );
        fs::write(roots.playlist.join("library.json"), index).unwrap();
        fs::write(
            roots.playlist.join("workspace.json"),
            format!(r#"{{"Version":1,"Collections":[],"Queue":["{B}"]}}"#),
        )
        .unwrap();
        let metadata = format!(
            r#"{{"Version":1,"Identity":"entry:{A}","Revision":1,"KnownTitle":"Название","Artist":"Автор","{}":"{}","CoverHidden":false}} "#,
            if user_cover {
                "UserCoverFile"
            } else {
                "AutoCoverFile"
            },
            value.cover_name(user_cover)
        );
        let key = value.metadata_key();
        fs::write(
            roots
                .settings
                .join("workspace/metadata")
                .join(format!("{key}.json")),
            &metadata,
        )
        .unwrap();
        fs::write(
            roots
                .settings
                .join("workspace/metadata")
                .join(format!("{key}.json.bak")),
            metadata,
        )
        .unwrap();
        fs::write(
            roots
                .settings
                .join("workspace/original-midi")
                .join(format!("{}.mid", contract::hex(&sha256(MIDI)))),
            MIDI,
        )
        .unwrap();
        value
    }
    pub(crate) fn roots(&self) -> Roots {
        Roots::new(
            self.0.join("App"),
            self.0.join("Local"),
            Overrides::default(),
        )
        .unwrap()
    }
    fn metadata_key(&self) -> String {
        contract::hex(&sha256(format!("entry:{A}").as_bytes()))
    }
    fn cover_name(&self, user: bool) -> String {
        format!(
            "{}-{}-{}.image",
            if user { "user" } else { "auto" },
            self.metadata_key(),
            &contract::hex(&sha256(PNG))[..16]
        )
    }
    pub(crate) fn package(&self, name: &str) -> (PathBuf, String, Manifest) {
        let captured = capture(&self.roots()).unwrap();
        let digest = contract::hex(&sha256(&captured.manifest.encode().unwrap()));
        let path = self.0.join(name);
        let manifest = export(&self.roots(), &digest, &path).unwrap();
        (path, digest, manifest)
    }
    pub(crate) fn music(&self, local: &Path) -> PathBuf {
        local.join(PROFILE).join("Music")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn music_only_handoff_round_trips_without_settings_and_restores_through_real_panel_backend() {
    let fixture = Fixture::new(false);
    let roots = fixture.roots();
    let full = super::super::super::build_candidate(
        &roots,
        &crate::Inventory::discover(&roots),
        &fixture.0.join("FullTarget"),
        false,
    )
    .unwrap();
    assert!(full.blocked);
    assert!(
        full.lines
            .iter()
            .any(|line| line.starts_with("Нет проверенных выбранных настроек"))
    );
    assert!(full.payload.as_ref().unwrap().library.is_some());
    let (package, digest, manifest) = fixture.package("Package");
    assert_eq!(
        (manifest.tracks, manifest.trash, manifest.missing_automatic),
        (1, 2, 1)
    );
    assert_eq!(preview(&package).unwrap(), manifest);
    assert!(!package.join("UncreatedMusicPreview").exists());
    let (verified, files) = contract::read(
        &package,
        Some(mapping::digest(&digest).unwrap()),
        &mut ReadSet::default(),
    )
    .unwrap();
    assert_eq!(verified, manifest);
    for suffix in ["json", "json.bak"] {
        let name = format!("{}.{}", fixture.metadata_key(), suffix);
        assert_eq!(
            files[&format!("source/metadata/{name}")],
            fs::read(roots.settings.join("workspace/metadata").join(name)).unwrap()
        );
    }
    assert_eq!(
        files[&format!("source/original-midi/{}.mid", contract::hex(&sha256(MIDI)))],
        MIDI
    );
    let local = fixture.0.join("Working");
    import(&package, &digest, &local).unwrap();
    let music = fixture.music(&local);
    assert_eq!(Library::open(music.clone()).unwrap().songs().len(), 1);
    assert!(!music.join("queue.pnq").exists());
    assert!(!local.join("first-start.manifest").exists());
    assert!(!local.join(PROFILE).join("native.manifest").exists());
    assert!(!local.join(PROFILE).join("settings.json").exists());
    let (snapshot, origin) = working_snapshot(&local, None).unwrap();
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(snapshot.pending.len(), 1);
    assert_eq!(
        snapshot.pending[0].status,
        legacy_restore::LinkStatus::NeedsRestore
    );
    let outcome = snapshot
        .restore(&[B.into(), C.into()], &STOP)
        .unwrap()
        .apply(&STOP)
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
    let (snapshot, _) = working_snapshot(&local, Some(&origin)).unwrap();
    let outcome = snapshot
        .restore(&[B.into(), C.into()], &STOP)
        .unwrap()
        .apply(&STOP)
        .unwrap();
    assert_eq!((outcome.added, outcome.existing), (0, 2));
    let mut library = outcome.library;
    let restored = library.songs().iter().find(|song| song.id != 1).unwrap().id;
    library.rename(restored, "Позднее название").unwrap();
    let (snapshot, _) = working_snapshot(&local, Some(&origin)).unwrap();
    let repeated = snapshot
        .restore(&[B.into(), C.into()], &STOP)
        .unwrap()
        .apply(&STOP)
        .unwrap();
    assert_eq!(
        repeated
            .library
            .songs()
            .iter()
            .find(|song| song.id == restored)
            .unwrap()
            .title,
        "Позднее название"
    );
    let recovered = fixture.0.join("Recovered");
    assert_eq!(recover(&package, &digest, &recovered).unwrap(), 3);
    for id in [A, B, C] {
        assert_eq!(
            fs::read(recovered.join(format!("playlist/{id}.autoplay"))).unwrap(),
            fs::read(roots.playlist.join(format!("{id}.autoplay"))).unwrap()
        );
    }
    for name in ["library.json", "workspace.json"] {
        assert_eq!(
            fs::read(recovered.join("playlist").join(name)).unwrap(),
            fs::read(roots.playlist.join(name)).unwrap()
        );
    }
    assert!(!music.join("queue.pnq").exists());
}

#[test]
fn manual_cover_is_required_in_the_portable_and_raw_metadata_snapshots() {
    let fixture = Fixture::new(true);
    assert!(capture(&fixture.roots()).is_err());
    let source = fixture
        .roots()
        .settings
        .join("workspace/metadata/covers")
        .join(fixture.cover_name(true));
    fs::write(&source, PNG).unwrap();
    let (package, _, _) = fixture.package("Manual");
    let (_, files) = contract::read(&package, None, &mut ReadSet::default()).unwrap();
    assert_eq!(
        files[&format!("source/metadata/covers/{}", fixture.cover_name(true))],
        PNG
    );
    let portable = crate::profile_zip::read(&files[contract::LIBRARY]).unwrap();
    assert_eq!(portable[&format!("covers/{A}.image")], PNG);
    fs::write(source, b"corrupt").unwrap();
    assert!(capture(&fixture.roots()).is_err());
}

#[test]
fn raw_backup_cover_references_are_preserved_and_reported_outside_the_active_library() {
    let fixture = Fixture::new(false);
    let roots = fixture.roots();
    let key = contract::hex(&sha256(format!("entry:{B}").as_bytes()));
    let short = &contract::hex(&sha256(PNG))[..16];
    let name = format!("auto-{key}-{short}.image");
    let record = roots
        .settings
        .join("workspace/metadata")
        .join(format!("{key}.json.bak"));
    fs::write(
        &record,
        format!(r#"{{"Version":1,"Identity":"entry:{B}","Revision":1,"AutoCoverFile":"{name}"}}"#),
    )
    .unwrap();
    let captured = capture(&roots).unwrap();
    let receipt = std::str::from_utf8(&captured.files[contract::RECEIPT]).unwrap();
    assert!(
        receipt
            .lines()
            .any(|line| line == "raw_metadata_auto_refs=3")
    );
    assert!(
        receipt
            .lines()
            .any(|line| line == "raw_metadata_auto_missing_unique=2")
    );
    assert!(receipt.lines().any(|line| line
        == format!("RAW-AUTO-CACHE-1 file={name}; state=missing; action=preserve-reference")));
    let cache = roots
        .app
        .join("Cache/profiles")
        .join(super::super::metadata::cache_scope(&roots).unwrap())
        .join("covers");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join(&name), PNG).unwrap();
    let (package, _, _) = fixture.package("BackupImage");
    let (_, files) = contract::read(&package, None, &mut ReadSet::default()).unwrap();
    assert_eq!(files[&format!("source/cache/covers/{name}")], PNG);
    assert!(
        std::str::from_utf8(&files[contract::RECEIPT])
            .unwrap()
            .lines()
            .any(|line| line == "raw_metadata_auto_missing_unique=1")
    );
    fs::write(cache.join(&name), b"corrupt").unwrap();
    assert!(capture(&roots).is_err());
    fs::remove_file(cache.join(&name)).unwrap();
    let manual = name.replacen("auto-", "user-", 1);
    fs::write(
        record,
        format!(
            r#"{{"Version":1,"Identity":"entry:{B}","Revision":1,"UserCoverFile":"{manual}"}}"#
        ),
    )
    .unwrap();
    assert!(capture(&roots).is_err()); // Even an unselected backup's manual asset is personal data.
}

#[test]
fn changed_preview_nested_and_occupied_destinations_never_publish_or_replace() {
    let fixture = Fixture::new(false);
    let captured = capture(&fixture.roots()).unwrap();
    let digest = contract::hex(&sha256(&captured.manifest.encode().unwrap()));
    let missing = fixture.0.join("WrongPin");
    assert!(export(&fixture.roots(), &"0".repeat(64), &missing).is_err());
    assert!(!missing.exists());
    let nested = fixture.roots().settings.join("Nested");
    assert!(export(&fixture.roots(), &digest, &nested).is_err());
    assert!(!nested.exists());
    let occupied = fixture.0.join("Occupied");
    fs::create_dir(&occupied).unwrap();
    fs::write(occupied.join("keep"), b"unchanged").unwrap();
    assert!(export(&fixture.roots(), &digest, &occupied).is_err());
    assert_eq!(fs::read(occupied.join("keep")).unwrap(), b"unchanged");
    let record = fixture
        .roots()
        .settings
        .join("workspace/metadata")
        .join(format!("{}.json", fixture.metadata_key()));
    let mut bytes = fs::read(&record).unwrap();
    bytes.push(b' ');
    fs::write(record, bytes).unwrap();
    assert!(export(&fixture.roots(), &digest, &missing).is_err());
    assert!(!missing.exists());
}

#[test]
fn independent_selected_source_roots_cannot_receive_the_export() {
    let fixture = Fixture::new(false);
    let external = fixture.0.join("IndependentUserData");
    fs::rename(fixture.roots().settings, &external).unwrap();
    let roots = Roots::new(
        fixture.0.join("App"),
        fixture.0.join("Local"),
        Overrides {
            settings: Some(external.clone()),
            playlist: Some(external.join("playlist")),
            ..Overrides::default()
        },
    )
    .unwrap();
    let digest = contract::hex(&sha256(
        &capture(&roots).unwrap().manifest.encode().unwrap(),
    ));
    for target in [
        external.join("NestedExport"),
        external.join("playlist/NestedExport"),
    ] {
        assert!(export(&roots, &digest, &target).is_err());
        assert!(!target.exists());
    }
}

#[test]
fn working_origin_rejects_missing_package_assets_mixed_seals_and_changed_receipts() {
    let fixture = Fixture::new(false);
    let (package, digest, _) = fixture.package("Package");
    let local = fixture.0.join("Working");
    import(&package, &digest, &local).unwrap();
    let profile = local.join(PROFILE);
    let copied = profile.join(working::SOURCE).join(contract::LIBRARY);
    let bytes = fs::read(&copied).unwrap();
    fs::remove_file(&copied).unwrap();
    assert!(working_snapshot(&local, None).is_err());
    fs::write(&copied, bytes).unwrap();
    for path in [
        profile.join("native.manifest"),
        local.join("first-start.manifest"),
        local.join("initial-native.manifest"),
        local.join("applied-recovery.manifest"),
    ] {
        fs::write(&path, b"unrelated origin").unwrap();
        assert!(working_snapshot(&local, None).is_err());
        fs::remove_file(path).unwrap();
    }
    let receipt = profile.join(working::NAME);
    let bytes = fs::read(&receipt).unwrap();
    fs::write(&receipt, b"PIANINO-NATIVE-LIBRARY-5\n").unwrap();
    assert!(working_snapshot(&local, None).is_err());
    fs::write(receipt, bytes).unwrap();
    assert!(working_snapshot(&local, None).is_ok());
}

#[test]
fn replacement_after_restore_preview_cannot_commit_a_live_index() {
    let fixture = Fixture::new(false);
    let (package, digest, _) = fixture.package("Package");
    let local = fixture.0.join("Working");
    import(&package, &digest, &local).unwrap();
    let music = fixture.music(&local);
    let before = fs::read(music.join("music.pnlib")).unwrap();
    let (snapshot, _) = working_snapshot(&local, None).unwrap();
    let pending = snapshot.restore(&[B.into()], &STOP).unwrap();
    let preserved = local
        .join(PROFILE)
        .join(working::SOURCE)
        .join(archive::NAME);
    let mut bytes = fs::read(&preserved).unwrap();
    bytes[0] ^= 1;
    fs::write(preserved, bytes).unwrap();
    assert!(pending.apply(&STOP).is_err());
    assert_eq!(fs::read(music.join("music.pnlib")).unwrap(), before);
    assert_eq!(Library::open(music.clone()).unwrap().songs().len(), 1);
    assert!(!music.join("legacy-restored.v1").exists());
}
