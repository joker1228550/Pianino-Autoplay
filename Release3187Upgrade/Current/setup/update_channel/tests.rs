use super::*;
use crate::update_owner::channel::PersistedPolicy;
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-update-channel-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn preference(&self) -> PathBuf {
        self.0
            .join(crate::update_owner::channel::PREFERENCE_RELATIVE)
    }
    fn write(&self, raw: &[u8]) {
        let path = self.preference();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, raw).unwrap();
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn automatic() -> Vec<u8> {
    PersistedPolicy::default()
        .next(Policy::Automatic)
        .unwrap()
        .encode()
        .unwrap()
        .to_vec()
}

fn record() -> record::Record {
    record::Record {
        generation: 1,
        channel: "1".repeat(64),
        installation: "2".repeat(64),
        current: "3".repeat(64),
        high_water: 5,
        automatic: true,
        policy_raw: Some(automatic()),
        release: signed::Verified {
            sequence: 6,
            build: "4".repeat(40),
            length: 1234,
            package: "5".repeat(64),
            inventory: "6".repeat(64),
        },
    }
}

#[test]
fn marker_is_bounded_exact_and_cannot_invent_automatic_policy() {
    let expected = record();
    let raw = expected.frame().unwrap();
    assert_eq!(record::Record::parse(&raw).unwrap(), expected);
    for changed in [
        raw[..raw.len() - 1].to_vec(),
        [raw.as_slice(), b"\n"].concat(),
        String::from_utf8(raw.clone())
            .unwrap()
            .replace('\n', "\r\n")
            .into_bytes(),
        String::from_utf8(raw.clone())
            .unwrap()
            .replace("PNUPSTG1", "PNUPSTG2")
            .into_bytes(),
        String::from_utf8(raw.clone())
            .unwrap()
            .replace("\n1234\n", "\n01234\n")
            .into_bytes(),
        vec![b'x'; record::LIMIT as usize + 1],
    ] {
        assert!(record::Record::parse(&changed).is_err());
    }
    for change in 0..8 {
        let mut value = expected.clone();
        match change {
            0 => value.release.sequence = value.high_water,
            1 => value.release.package = value.current.clone(),
            2 => value.release.length = download_policy::MAX_PACKAGE + 1,
            3 => value.policy_raw = None,
            4 => value.policy_raw = Some(b"PNUPREF1\x02".to_vec()),
            5 => value.installation = "A".repeat(64),
            6 => value.release.build = "0".repeat(41),
            _ => value.generation = 0,
        }
        assert!(value.frame().is_err());
    }
    let mut manual = expected;
    manual.automatic = false;
    manual.policy_raw = Some(b"PNUPREF1\x02".to_vec());
    assert_eq!(
        record::Record::parse(&manual.frame().unwrap()).unwrap(),
        manual
    );
}

#[test]
fn absent_policy_is_read_only_and_invalid_parent_is_not_a_default() {
    let folder = Folder::new();
    let absent = policy::Snapshot::read(&folder.0).unwrap();
    assert_eq!(absent.value(), PersistedPolicy::default());
    assert!(!folder.0.join("PianinoStudio").exists());
    fs::write(folder.0.join("PianinoStudio"), b"not a directory").unwrap();
    assert!(policy::Snapshot::read(&folder.0).is_err());
}

#[test]
fn automatic_off_automatic_aba_does_not_revive_a_previous_snapshot() {
    let folder = Folder::new();
    let first = PersistedPolicy::default().next(Policy::Automatic).unwrap();
    folder.write(&first.encode().unwrap());
    let expected = policy::Snapshot::read(&folder.0).unwrap();
    let off = first.next(Policy::Off).unwrap();
    folder.write(&off.encode().unwrap());
    assert!(expected.fresh(&folder.0).is_err());
    let automatic = off.next(Policy::Automatic).unwrap();
    folder.write(&automatic.encode().unwrap());
    assert!(expected.fresh(&folder.0).is_err());
    assert!(policy::Guard::lock(&folder.0, &expected).is_err());
    assert_eq!(
        fs::read(folder.preference()).unwrap(),
        automatic.encode().unwrap()
    );
    assert!(!folder.preference().with_extension("v1.writing").exists());
}

#[test]
fn short_policy_guard_excludes_existing_writer_and_preserves_exact_bytes() {
    let folder = Folder::new();
    folder.write(&automatic());
    let expected = policy::Snapshot::read(&folder.0).unwrap();
    let path = folder.preference().with_extension("v1.writing");
    fs::write(&path, b"another writer").unwrap();
    assert!(policy::Guard::lock(&folder.0, &expected).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"another writer");
    fs::remove_file(&path).unwrap();
    let guard = policy::Guard::lock(&folder.0, &expected).unwrap();
    assert!(fs::File::create_new(&path).is_err());
    assert!(fs::write(folder.preference(), b"concurrent direct edit").is_err());
    assert_eq!(fs::read(folder.preference()).unwrap(), automatic());
    drop(guard);
    assert!(!path.exists());
    expected.fresh(&folder.0).unwrap();
}
