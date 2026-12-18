//! Explicit staging only: the source snapshot and active profile stay read-only.
//! No activation, active library index, unrecognized files or jobs are copied.
//! The optional named UI document is validated and preserved byte for byte.
use super::{Plan, build, comparable, destination, directory_identity, hex, probe, target_check};
use crate::{Inventory, Roots, State, checked_path, state, verify};
use pianino_midi::project_file::sha256;
use pianino_neon::notifications::{LEGACY_UI_FILE, validate_legacy_preferences};
use std::{collections::BTreeMap, fmt::Write as _, fs, io::Write as _, path::Path};

struct Song {
    bytes: Vec<u8>,
    kind: &'static str,
}

#[derive(Default)]
pub(super) struct Payload {
    pub(super) shortcuts: Option<Vec<u8>>,
    pub(super) settings_review: Option<Vec<u8>>,
    pub(super) ui_preferences: Option<Vec<u8>>,
    pub(super) library: Option<Vec<u8>>,
    pub(super) preservation: Option<Vec<u8>>,
    pub(super) preserved_index: Option<[u8; 32]>,
    songs: BTreeMap<[u8; 32], Song>,
    names: Vec<(String, [u8; 32])>,
}

impl Payload {
    pub(super) fn add_song(
        &mut self,
        name: String,
        digest: [u8; 32],
        kind: &'static str,
        bytes: Vec<u8>,
    ) {
        self.names.push((name, digest));
        self.songs.entry(digest).or_insert(Song { bytes, kind });
    }
}

fn ensure_directory(path: &Path, identity: &Path) -> Result<(), &'static str> {
    if state(path) != State::Directory || comparable(directory_identity(path)?) != identity {
        return Err("Каталог ревизии изменился.");
    }
    Ok(())
}

fn write_new(
    directory: &Path,
    identity: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<(), &'static str> {
    ensure_directory(directory, identity)?;
    let path = directory.join(name);
    if state(&path) != State::Missing {
        return Err("Файл ревизии уже существует.");
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| "Не удалось создать новый файл ревизии.")?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "Не удалось записать файл ревизии.")?;
    drop(file);
    ensure_directory(directory, identity)?;
    let checked = verify::read_stable_limited(&probe(path, "staged-file"), bytes.len() as u64)?;
    if checked != bytes {
        return Err("Файл ревизии не совпал после записи.");
    }
    Ok(())
}

pub(super) fn isolated(
    roots: &Roots,
    target: &Path,
    destination: &Path,
) -> Result<std::path::PathBuf, &'static str> {
    checked_path(destination)?;
    target_check(roots, destination)?;
    let identity = comparable(directory_identity(destination)?);
    let active = comparable(directory_identity(target)?);
    if identity.starts_with(&active) || active.starts_with(&identity) {
        return Err("Ревизия пересекается с активным профилем.");
    }
    Ok(identity)
}

pub(super) fn stage(
    roots: &Roots,
    target: &Path,
    backup: bool,
    plan: Plan,
    destination: &Path,
    expected: &str,
) -> Result<(), &'static str> {
    stage_or_verify(roots, target, backup, plan, destination, expected, false)
}

// In verify mode derive the exact expected receipt from the newly captured
// payload. Never accept a manifest just because its plan field matches.
pub(super) fn stage_or_verify(
    roots: &Roots,
    target: &Path,
    backup: bool,
    mut plan: Plan,
    destination: &Path,
    expected: &str,
    verify_only: bool,
) -> Result<(), &'static str> {
    let fingerprint = hex(&plan.fingerprint());
    if plan.blocked || fingerprint != expected {
        return Err("План заблокирован или изменился. Повторите предпросмотр.");
    }
    let payload = plan.payload.take().ok_or("Нет снимка кандидата.")?;
    let shortcuts = payload.shortcuts.ok_or("Нет проверенных назначений.")?;
    let review = payload.settings_review.ok_or("Нет журнала настроек.")?;
    super::settings_review::Review::parse(&review)?;
    if let Some(bytes) = &payload.ui_preferences {
        validate_legacy_preferences(bytes)?;
    }
    if let Some(bytes) = &payload.preservation {
        super::legacy_preservation::validate(bytes)?;
    }
    drop(plan);
    let identity = isolated(roots, target, destination)?;
    let parent = destination.parent().ok_or("Не указан каталог ревизии.")?;
    if !verify_only && state(destination) != State::Missing {
        return Err("Нужен новый каталог с существующим родителем.");
    }
    // No recursive creation, replacement, cleanup of pre-existing paths or
    // activation. An interrupted attempt remains an incomplete revision.
    let parent_guard = destination::Directory::acquire(parent)?;
    if !verify_only {
        fs::create_dir(destination).map_err(|_| "Не удалось создать каталог ревизии.")?;
    }
    ensure_directory(destination, &identity)?;
    let root_guard = destination::Directory::acquire(destination)?;
    let songs_dir = destination.join("songs");
    if !verify_only {
        super::publication::boundary("candidate.manifest", "root-created")?;
        parent_guard.check()?;
        fs::create_dir(&songs_dir).map_err(|_| "Не удалось создать каталог песен.")?;
    }
    let songs_identity = comparable(directory_identity(&songs_dir)?);
    if songs_identity.parent() != Some(identity.as_path()) {
        return Err("Каталог песен находится вне ревизии.");
    }
    let songs_guard = destination::Directory::acquire(&songs_dir)?;
    let mut root_files = destination::Files::default();
    let mut song_files = destination::Files::default();
    let write = |dir: &Path, id: &Path, name: &str, bytes: &[u8]| {
        if verify_only {
            Ok(())
        } else {
            write_new(dir, id, name, bytes)
        }
    };
    root_files.record("shortcuts.v1", &shortcuts)?;
    write(destination, &identity, "shortcuts.v1", &shortcuts)?;
    let version = if payload.preservation.is_some() {
        5
    } else if payload.ui_preferences.is_some() {
        4
    } else {
        3
    };
    let mut manifest = format!(
        "PIANINO-INACTIVE-REVISION-{version}\nplan={fingerprint}\nshortcuts.sha256={}\nshortcuts.bytes={}\n",
        hex(&sha256(&shortcuts)),
        shortcuts.len()
    );
    let review_name = super::settings_review::NAME;
    root_files.record(review_name, &review)?;
    write(destination, &identity, review_name, &review)?;
    writeln!(
        &mut manifest,
        "settings_review.sha256={}; bytes={}",
        hex(&sha256(&review)),
        review.len()
    )
    .unwrap();
    if let Some(bytes) = &payload.ui_preferences {
        root_files.record(LEGACY_UI_FILE, bytes)?;
        write(destination, &identity, LEGACY_UI_FILE, bytes)?;
        writeln!(
            &mut manifest,
            "ui.sha256={}; bytes={}",
            hex(&sha256(bytes)),
            bytes.len()
        )
        .unwrap();
    } else if version >= 5 {
        writeln!(&mut manifest, "ui=absent").unwrap();
    }
    if let Some(bytes) = &payload.preservation {
        let name = super::legacy_preservation::NAME;
        root_files.record(name, bytes)?;
        write(destination, &identity, name, bytes)?;
        writeln!(
            &mut manifest,
            "preservation.sha256={}; bytes={}",
            hex(&sha256(bytes)),
            bytes.len()
        )
        .unwrap();
    }
    if let Some(hash) = payload.preserved_index {
        writeln!(
            &mut manifest,
            "active_library=preserved; sha256={}",
            hex(&hash)
        )
        .unwrap();
    }
    if let Some(archive) = &payload.library {
        parent_guard.check()?;
        root_guard.check()?;
        root_files.record("library.pianino.zip", archive)?;
        write(destination, &identity, "library.pianino.zip", archive)?;
        writeln!(
            &mut manifest,
            "library=portable; sha256={}; bytes={}",
            hex(&sha256(archive)),
            archive.len()
        )
        .unwrap();
    } else {
        writeln!(&mut manifest, "library=deferred").unwrap();
    }
    for (digest, song) in &payload.songs {
        if sha256(&song.bytes) != *digest {
            return Err("Снимок песни изменился.");
        }
        let extension = if song.kind == "Legacy" {
            "autoplay"
        } else {
            "mid"
        };
        let filename = format!("{}.{extension}", hex(digest));
        parent_guard.check()?;
        root_guard.check()?;
        songs_guard.check()?;
        song_files.record(&filename, &song.bytes)?;
        write(&songs_dir, &songs_identity, &filename, &song.bytes)?;
        writeln!(&mut manifest, "file={filename}; bytes={}", song.bytes.len()).unwrap();
    }
    for (name, digest) in &payload.names {
        writeln!(&mut manifest, "source={name:?}; sha256={}", hex(digest)).unwrap();
    }
    drop(payload.songs);
    // Recheck the selected sources and the active target before marking the
    // candidate ready. Only the original captured bytes were written.
    let after = build(roots, &Inventory::discover(roots), target, backup)?;
    if after.blocked || hex(&after.fingerprint()) != fingerprint {
        return Err("Источник или активный профиль изменился; ревизия неполная.");
    }
    ensure_directory(&songs_dir, &songs_identity)?;
    parent_guard.check()?;
    root_files.confirm(&root_guard, true, verify_only)?;
    song_files.confirm(&songs_guard, false, false)?;
    writeln!(
        &mut manifest,
        "root_files.sha256={}",
        root_files.fingerprint()
    )
    .unwrap();
    writeln!(
        &mut manifest,
        "song_files.sha256={}",
        song_files.fingerprint()
    )
    .unwrap();
    parent_guard.check()?;
    root_guard.check()?;
    songs_guard.check()?;
    if !verify_only {
        super::publication::ready(
            &root_guard,
            destination,
            "candidate.manifest",
            manifest.as_bytes(),
        )?;
    }
    let receipt = hex(&sha256(manifest.as_bytes()));
    // Re-open the complete candidate through the same independent verifier
    // available after a restart. The ready marker alone grants no authority.
    super::revision_check::check(destination, &receipt)?;
    println!("Ревизия SHA-256: {receipt}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Overrides, shortcut_bindings::Bindings};
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const MIDI: &[u8] =
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x40\x60\x80\x3c\0\0\xff\x2f\0";
    const SETTINGS: &[u8] = br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{"GetSongBpmApiKey":"SECRET_SENTINEL"}}"#;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "pianino-revision-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            fs::create_dir_all(root.join("App/UserData/playlist")).unwrap();
            fs::create_dir(root.join("Local")).unwrap();
            fs::write(root.join("App/UserData/settings.json"), SETTINGS).unwrap();
            Self(root)
        }

        fn roots(&self) -> Roots {
            Roots::new(
                self.0.join("App"),
                self.0.join("Local"),
                Overrides::default(),
            )
            .unwrap()
        }

        fn plan(&self) -> Plan {
            let roots = self.roots();
            super::super::build_candidate(
                &roots,
                &Inventory::discover(&roots),
                &self.0.join("Active"),
                false,
            )
            .unwrap()
        }

        fn stage(&self, destination: &Path, expected: &str) -> Result<(), &'static str> {
            stage(
                &self.roots(),
                &self.0.join("Active"),
                false,
                self.plan(),
                destination,
                expected,
            )
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn stage_only_verified_payload_preserves_active_and_originals() {
        let f = Fixture::new();
        let roots = f.roots();
        let song = roots.playlist.join("one.mid");
        fs::write(&song, MIDI).unwrap();
        fs::write(roots.playlist.join("two.MIDI"), MIDI).unwrap();
        fs::write(
            roots.playlist.join("catalog-download-queue.json"),
            b"PRIVATE_QUEUE",
        )
        .unwrap();
        let active = f.0.join("Active");
        fs::create_dir(&active).unwrap();
        let mut bindings = Bindings::default();
        bindings
            .set(6, crate::shortcut_bindings::CTRL + 0x4f)
            .unwrap();
        let saved = bindings.bytes();
        fs::write(active.join("shortcuts.v1"), &saved).unwrap();
        let preview = build(&roots, &Inventory::discover(&roots), &active, false).unwrap();
        let hash = hex(&preview.fingerprint());
        assert_eq!(hash, hex(&f.plan().fingerprint()));
        let dest = f.0.join("Candidate");
        f.stage(&dest, &hash).unwrap();
        assert_eq!(fs::read(dest.join("shortcuts.v1")).unwrap(), saved);
        assert_eq!(fs::read(active.join("shortcuts.v1")).unwrap(), saved);
        assert_eq!(fs::read(&song).unwrap(), MIDI);
        assert_eq!(
            fs::read(roots.settings.join("settings.json")).unwrap(),
            SETTINGS
        );
        let files = fs::read_dir(dest.join("songs")).unwrap().count();
        assert_eq!(files, 1);
        assert_eq!(
            fs::read(
                dest.join("songs")
                    .join(format!("{}.mid", hex(&sha256(MIDI))))
            )
            .unwrap(),
            MIDI
        );
        let manifest = fs::read_to_string(dest.join("candidate.manifest")).unwrap();
        assert!(manifest.contains("one.mid") && manifest.contains("two.MIDI"));
        assert!(manifest.contains("library=deferred"));
        assert!(!manifest.contains("SECRET_SENTINEL") && !manifest.contains("PRIVATE_QUEUE"));
        assert!(!dest.join("settings.json").exists());
        assert!(!dest.join("Music").exists());
        assert!(!dest.join("catalog-download-queue.json").exists());
        assert!(f.stage(&dest, &hash).is_err());
        assert_eq!(
            fs::read_to_string(dest.join("candidate.manifest")).unwrap(),
            manifest
        );
    }

    #[test]
    fn independent_archive_preserves_active_index_and_rechecks_confirmed_plan() {
        use crate::library::Library;
        const ID: &str = "00000000000000000000000000000001";
        const SCORE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
        let f = Fixture::new();
        let mut roots = f.roots();
        let active = f.0.join("Active");
        let index_path = active.join("Music/music.pnlib");
        let mut lib = Library::open(active.join("Music")).unwrap();
        lib.add(vec![(f.0.join("External/Моя.mid"), sha256(SCORE))])
            .unwrap();
        let before = fs::read(&index_path).unwrap();
        fs::write(roots.playlist.join(format!("{ID}.autoplay")), SCORE).unwrap();
        let json = format!(
            r#"{{"Version":1,"Entries":[{{"Id":"{ID}","FileName":"{ID}.autoplay","Title":"Старая","ContentHash":"{}"}}],"LegacyImported":true,"Repeat":"None","Shuffle":false}}"#,
            hex(&sha256(SCORE))
        );
        fs::write(roots.playlist.join("library.json"), json).unwrap();
        let ordinary = build(&roots, &Inventory::discover(&roots), &active, false).unwrap();
        assert!(ordinary.blocked);
        assert!(ordinary.lines.join("\n").contains("metadata_conflict=1"));
        roots.keep_active_library = true;
        let make_plan = || {
            super::super::build_candidate(&roots, &Inventory::discover(&roots), &active, false)
                .unwrap()
        };
        let confirmed = make_plan();
        assert!(!confirmed.blocked);
        let old = hex(&confirmed.fingerprint());
        lib.favorite(&[1], true).unwrap();
        let current = fs::read(&index_path).unwrap();
        assert_ne!(current, before);
        let dest = f.0.join("Candidate");
        assert!(stage(&roots, &active, false, make_plan(), &dest, &old).is_err());
        assert!(!dest.exists());
        let writing = active.join("Music/music.pnlib.writing");
        fs::write(&writing, b"keep").unwrap();
        assert!(make_plan().blocked);
        fs::remove_file(&writing).unwrap();
        let fresh = make_plan();
        let hash = hex(&fresh.fingerprint());
        stage(&roots, &active, false, fresh, &dest, &hash).unwrap();
        assert_eq!(fs::read(&index_path).unwrap(), current);
        assert!(!dest.join("Music").exists());
        assert!(dest.join("library.pianino.zip").is_file());
        let manifest = fs::read_to_string(dest.join("candidate.manifest")).unwrap();
        assert!(manifest.contains(&format!(
            "active_library=preserved; sha256={}",
            hex(&sha256(&current))
        )));
        assert!(!f.0.join("External").exists());
    }

    #[test]
    fn interrupted_index_recovery_rechecks_both_copies_and_stages_once() {
        const ID: &str = "00000000000000000000000000000001";
        const SCORE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
        let f = Fixture::new();
        let mut roots = f.roots();
        let active = f.0.join("Active");
        let dest = f.0.join("Candidate");
        let main = roots.playlist.join("library.json");
        let copy = roots.playlist.join("library.json.bak");
        let groups = roots.playlist.join("workspace.json.bak");
        let data = format!(
            r#"{{"Version":1,"Entries":[{{"Id":"{ID}","FileName":"{ID}.autoplay","Title":"Старая","ContentHash":"{}"}}],"LegacyImported":true,"Repeat":"None","Shuffle":false}}"#,
            hex(&sha256(SCORE))
        );
        fs::write(roots.playlist.join(format!("{ID}.autoplay")), SCORE).unwrap();
        fs::write(&main, b"{").unwrap();
        fs::write(&copy, &data).unwrap();
        fs::write(roots.playlist.join("workspace.json"), b"").unwrap();
        assert!(f.plan().blocked);
        roots.recover.library = true;
        roots.recover.workspace = true;
        let make = || {
            super::super::build_candidate(&roots, &Inventory::discover(&roots), &active, false)
                .unwrap()
        };
        assert!(make().blocked);
        fs::write(&groups, br#"{"Version":1,"Collections":[],"Queue":[]}"#).unwrap();
        let preview = build(&roots, &Inventory::discover(&roots), &active, false).unwrap();
        assert!(!preview.blocked);
        let hash = hex(&preview.fingerprint());
        let attempt = || stage(&roots, &active, false, make(), &dest, &hash);
        fs::write(&main, b"[").unwrap();
        assert!(attempt().is_err());
        fs::write(&main, b"{").unwrap();
        fs::write(&copy, format!("{data} ")).unwrap();
        assert!(attempt().is_err());
        assert!(!dest.exists());
        fs::write(&copy, &data).unwrap();
        attempt().unwrap();
        let file = dest.join("candidate.manifest");
        let receipt = hex(&sha256(&fs::read(&file).unwrap()));
        super::super::check_revision(&dest, &receipt).unwrap();
        assert!(dest.join("library.pianino.zip").is_file());
        assert!(attempt().is_err());
        super::super::check_revision(&dest, &receipt).unwrap();
        assert_eq!(fs::read(&main).unwrap(), b"{");
        assert_eq!(fs::read_to_string(&copy).unwrap(), data);
        assert!(!active.exists());
    }

    #[test]
    fn revision_can_be_checked_after_restart_and_detects_changes() {
        let f = Fixture::new();
        fs::write(f.roots().playlist.join("one.mid"), MIDI).unwrap();
        let dest = f.0.join("Candidate");
        let hash = hex(&f.plan().fingerprint());
        f.stage(&dest, &hash).unwrap();
        let marker = dest.join("candidate.manifest");
        let manifest = fs::read(&marker).unwrap();
        let receipt = hex(&sha256(&manifest));
        let check = || super::super::check_revision(&dest, &receipt);
        check().unwrap();
        assert!(super::super::check_revision(&dest, &"0".repeat(64)).is_err());
        let song = dest
            .join("songs")
            .join(format!("{}.mid", hex(&sha256(MIDI))));
        let mut changed = MIDI.to_vec();
        changed[24] ^= 1;
        fs::write(&song, changed).unwrap();
        assert!(check().is_err());
        fs::write(&song, MIDI).unwrap();
        let extra = dest.join("extra");
        fs::write(&extra, b"unexpected").unwrap();
        assert!(check().is_err());
        fs::remove_file(extra).unwrap();
        fs::write(&marker, b"PIANINO-INACTIVE-REVISION-1\n").unwrap();
        assert!(check().is_err());
        fs::write(&marker, manifest).unwrap();
        check().unwrap();
    }

    #[test]
    fn changed_plan_blocked_index_and_overlapping_roots_never_create_candidate() {
        let f = Fixture::new();
        let roots = f.roots();
        let dest = f.0.join("Candidate");
        let old = hex(&f.plan().fingerprint());
        fs::write(roots.playlist.join("new.mid"), MIDI).unwrap();
        assert!(f.stage(&dest, &old).is_err());
        assert!(!dest.exists());
        let now = hex(&f.plan().fingerprint());
        assert!(f.stage(&roots.settings.join("Candidate"), &now).is_err());
        assert!(!roots.settings.join("Candidate").exists());
        assert!(f.stage(&f.0.join("Active"), &now).is_err());
        assert!(!f.0.join("Active").exists());
        fs::create_dir_all(f.0.join("Active/Music")).unwrap();
        fs::write(f.0.join("Active/Music/music.pnlib"), b"keep").unwrap();
        let blocked = hex(&f.plan().fingerprint());
        assert!(f.stage(&dest, &blocked).is_err());
        assert!(!dest.exists());
        assert_eq!(
            fs::read(f.0.join("Active/Music/music.pnlib")).unwrap(),
            b"keep"
        );
    }
}
