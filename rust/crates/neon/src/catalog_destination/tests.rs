use super::*;
use crate::library::Library;
use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

const OLD: &str = "cccccccccccccccccccccccccccccccc";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pianino-catalog-target-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn library(&self, profile: &Path) -> (PathBuf, Id) {
        let music = profile.join("Music");
        let mut lib = Library::open(music.clone()).unwrap();
        let raw = b"Version: 3.0\nqw";
        let directory = music.join("pn-import-1-2-3");
        fs::create_dir_all(&directory).unwrap();
        let song = directory.join(format!("{}.autoplay", hex(&sha256(raw))));
        fs::write(&song, raw).unwrap();
        lib.add(vec![(song, sha256(raw))]).unwrap();
        let set = lib.create_set("Captured target", &[1]).unwrap();
        (music, set)
    }

    fn seal(music: &Path, id: Id, version: u8, queue: Option<&[u8]>) -> Vec<u8> {
        let lib = Library::open(music.to_owned()).unwrap();
        let map = Mapping {
            source: [1; 32],
            archive: [2; 32],
            songs: vec![mapping::Song {
                legacy: "b".repeat(32),
                native: lib.songs()[0].id,
                digest: lib.songs()[0].digest,
            }],
            groups: vec![mapping::Group {
                legacy: OLD.into(),
                native: id,
                members: vec![1],
            }],
            deferred: BTreeSet::new(),
        }
        .encode()
        .unwrap();
        fs::write(music.parent().unwrap().join(mapping::NAME), &map).unwrap();
        let index = fs::read(music.join("music.pnlib")).unwrap();
        let mut inventory = b"pianino-revision-files-v1\0".to_vec();
        for (name, bytes) in std::iter::once(("music.pnlib", index.as_slice()))
            .chain(queue.map(|q| ("queue.pnq", q)))
        {
            inventory.extend((name.len() as u64).to_le_bytes());
            inventory.extend(name.as_bytes());
            inventory.extend((bytes.len() as u64).to_le_bytes());
            inventory.extend(sha256(bytes));
        }
        let mut out = format!(
            "PIANINO-NATIVE-LIBRARY-{version}\nsource={}\ntracks=1\ncollections=1\ndeferred=0\nfolder=pn-import-1-2-3\nroot.sha256={}\nindex.sha256={}\nassets.sha256={}\nmap.sha256={}\n",
            hex(&[1; 32]),
            hex(&[4; 32]),
            hex(&sha256(&inventory)),
            hex(&[5; 32]),
            hex(&sha256(&map))
        );
        if version >= 3 {
            out.push_str(&format!("settings.sha256={}\n", hex(&[6; 32])));
        }
        if version >= 4 {
            out.push_str(&format!("ui.sha256={}; bytes=42\n", hex(&[7; 32])));
        }
        out.into_bytes()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn first_start(native: &[u8]) -> Vec<u8> {
    format!("PIANINO-FIRST-START-1\nnative.sha256={}\nselection=direct\nprofile=PianinoStudio/NeonPreview\nstartup=empty-studio\nactive-jobs=excluded\nscope=initial-copy-only\n", hex(&sha256(native))).into_bytes()
}

#[test]
fn native_ids_are_exact_and_deleted_last_sets_cannot_retarget_waiting_jobs() {
    let f = Fixture::new();
    let absent = f.0.join("not-created");
    assert_eq!(resolve("", &absent).unwrap(), None);
    assert_eq!(resolve("neon:all", &absent).unwrap(), None);
    for id in [
        "all",
        "1",
        "neon:0",
        "neon:01",
        "neon:+1",
        "neon:-1",
        "neon: 1",
        "neon:18446744073709551616",
        "../1",
        "C:/private",
        "c",
    ] {
        assert_eq!(resolve(id, &absent).unwrap_err(), INVALID, "{id}");
    }
    assert!(!absent.exists());
    let (music, id) = f.library(&f.0);
    let raw = format!("neon:{id}");
    assert_eq!(resolve(&raw, &music).unwrap(), Some(id));
    let mut lib = Library::open(music.clone()).unwrap();
    lib.rename_set(id, "Renamed target").unwrap();
    assert_eq!(resolve(&raw, &music).unwrap(), Some(id));
    lib.delete_set(id).unwrap();
    assert_eq!(resolve(&raw, &music).unwrap_err(), DELETED);
    let mut lib = Library::open(music.clone()).unwrap();
    let other = lib.create_set("Renamed target", &[1]).unwrap();
    assert!(other > id);
    assert_eq!(resolve(&raw, &music).unwrap_err(), DELETED);
    assert_eq!(
        resolve(&format!("neon:{other}"), &music).unwrap(),
        Some(other)
    );
}

#[test]
fn legacy_mapping_is_sealed_and_changed_old_lineage_needs_explicit_assignment() {
    let f = Fixture::new();
    let (music, id) = f.library(&f.0);
    let seal = Fixture::seal(&music, id, 2, None);
    let marker = f.0.join("native.manifest");
    fs::write(&marker, &seal).unwrap();
    let index = fs::read(music.join("music.pnlib")).unwrap();
    let map = fs::read(f.0.join(mapping::NAME)).unwrap();
    assert_eq!(resolve(OLD, &music).unwrap(), Some(id));
    assert_eq!(
        resolve(&OLD.to_ascii_uppercase(), &music).unwrap(),
        Some(id)
    );
    assert_eq!(resolve(&"d".repeat(32), &music).unwrap_err(), UNMAPPED);
    assert_eq!(fs::read(music.join("music.pnlib")).unwrap(), index);
    assert_eq!(fs::read(f.0.join(mapping::NAME)).unwrap(), map);
    let mut lib = Library::open(music.clone()).unwrap();
    lib.rename_set(id, "Legitimate rename").unwrap();
    assert_eq!(resolve(OLD, &music).unwrap_err(), UNCONFIRMED);
    assert_eq!(resolve(&format!("neon:{id}"), &music).unwrap(), Some(id));
    lib.delete_set(id).unwrap();
    assert_eq!(resolve(OLD, &music).unwrap_err(), DELETED);
    // An old writer could reset the counter and leave a different set at ID 1.
    // A valid current index plus a matching numeric ID cannot prove lineage.
    let reused = f.0.join("pre-fix-reused");
    let mut unrelated = Library::open(reused.clone()).unwrap();
    assert_eq!(unrelated.create_set("Captured target", &[]).unwrap(), id);
    fs::write(
        music.join("music.pnlib"),
        fs::read(reused.join("music.pnlib")).unwrap(),
    )
    .unwrap();
    assert_eq!(resolve(OLD, &music).unwrap_err(), UNCONFIRMED);
    fs::write(music.join("music.pnlib"), &index).unwrap();
    fs::write(f.0.join(mapping::NAME), [map.as_slice(), b"\n"].concat()).unwrap();
    assert_eq!(resolve(OLD, &music).unwrap_err(), BAD_PROVENANCE);
    fs::write(f.0.join(mapping::NAME), &map).unwrap();
    for changed in [
        String::from_utf8(seal.clone())
            .unwrap()
            .replace(&hex(&[1; 32]), &hex(&[8; 32])),
        String::from_utf8(seal.clone())
            .unwrap()
            .replace("collections=1", "collections=2"),
    ] {
        fs::write(&marker, changed).unwrap();
        assert_eq!(resolve(OLD, &music).unwrap_err(), BAD_PROVENANCE);
    }
}

#[test]
fn working_and_recovery_receipts_bind_the_exact_root_without_reading_live_queue() {
    use crate::queue::{Queue, Repeat};
    let f = Fixture::new();
    let local = f.0.join("Working");
    let profile = local.join("PianinoStudio/NeonPreview");
    let (music, id) = f.library(&profile);
    for repeat in [Repeat::Off, Repeat::One, Repeat::All] {
        for shuffle in [false, true] {
            let original_queue = Queue::migration_preferences(repeat, shuffle).unwrap();
            let seal = Fixture::seal(&music, id, 4, Some(&original_queue));
            fs::write(local.join("initial-native.manifest"), &seal).unwrap();
            fs::write(local.join("first-start.manifest"), first_start(&seal)).unwrap();
            // These mutable runtime files do not attest destination identity.
            fs::write(music.join("queue.pnq"), b"changed live playback queue").unwrap();
            fs::write(profile.join("shortcuts.v1"), b"changed live shortcuts").unwrap();
            assert_eq!(resolve(OLD, &music).unwrap(), Some(id));
        }
    }
    let seal = fs::read(local.join("initial-native.manifest")).unwrap();
    fs::write(profile.join("native.manifest"), &seal).unwrap();
    fs::write(
        local.join("first-start.manifest"),
        first_start(b"foreign root"),
    )
    .unwrap();
    assert_eq!(resolve(OLD, &music).unwrap_err(), BAD_PROVENANCE);
    fs::remove_file(local.join("first-start.manifest")).unwrap();
    assert_eq!(resolve(OLD, &music).unwrap_err(), NO_MAP);
    let receipt = format!(
        "PIANINO-APPLIED-RECOVERY-1\nnative.sha256={}\noffer.sha256=-\nsession=missing\nstartup=empty-studio\nactivation=none\nscope=initial-copy-only\n",
        hex(&sha256(&seal))
    );
    fs::write(local.join("applied-recovery.manifest"), receipt).unwrap();
    assert_eq!(resolve(OLD, &music).unwrap(), Some(id));
    fs::write(local.join("first-start.manifest"), first_start(&seal)).unwrap();
    assert_eq!(resolve(OLD, &music).unwrap_err(), BAD_PROVENANCE);
}

#[test]
fn malformed_receipts_bounded_reads_and_changed_files_do_not_guess_a_target() {
    let f = Fixture::new();
    let (music, id) = f.library(&f.0);
    let seal = Fixture::seal(&music, id, 2, None);
    for bad in [
        String::from_utf8(seal.clone())
            .unwrap()
            .replace("pn-import-1-2-3", "../Music"),
        String::from_utf8(seal.clone())
            .unwrap()
            .replace("tracks=1", "tracks=10001"),
        String::from_utf8(seal.clone())
            .unwrap()
            .replace('\n', "\r\n"),
        format!(
            "{}map.sha256={}\n",
            String::from_utf8(seal.clone()).unwrap(),
            hex(&[3; 32])
        ),
    ] {
        assert!(manifest::native(bad.as_bytes()).is_err());
    }
    let receipt = String::from_utf8(first_start(&seal)).unwrap();
    for bad in [
        receipt.replace("PianinoStudio/NeonPreview", "../other"),
        receipt.replace("empty-studio", "play"),
    ] {
        assert!(manifest::first_start(bad.as_bytes()).is_err());
    }
    let path = f.0.join(mapping::NAME);
    let mut files = ReadSet::default();
    files.directory(&f.0).unwrap();
    assert!(files.read(&path, 4).is_err());
    files.read(&path, mapping::LIMIT).unwrap();
    fs::write(&path, b"changed").unwrap();
    assert!(files.verify().is_err());
    #[cfg(unix)]
    {
        let alias = f.0.join("alias");
        std::os::unix::fs::symlink(&music, &alias).unwrap();
        assert_eq!(
            resolve(&format!("neon:{id}"), &alias).unwrap_err(),
            BAD_LIBRARY
        );
    }
}
