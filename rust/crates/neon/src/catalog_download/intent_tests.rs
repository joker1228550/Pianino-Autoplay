use super::*;
use crate::catalog_download::execution::test_support::*;
use std::sync::atomic::AtomicU64;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "pianino-vp-intent-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn record(url: &str) -> Record {
    Record::new(
        &job(url),
        None,
        std::env::temp_dir().to_str().unwrap().into(),
        vp(url, VP_TWO).into(),
    )
}

fn resign(mut bytes: Vec<u8>) -> Vec<u8> {
    let end = bytes.len() - 32;
    let digest = sha256(&bytes[..end]);
    bytes[end..].copy_from_slice(&digest);
    bytes
}

fn old_fixture() -> &'static [u8] {
    // Independently encoded against the pre-VP PNCDL001 field layout. The
    // platform-specific absolute path is the only difference between them.
    if cfg!(windows) {
        include_bytes!("intent_fixtures/prepared-v1-windows.pnintent")
    } else {
        include_bytes!("intent_fixtures/prepared-v1-posix.pnintent")
    }
}

#[test]
fn existing_online_sequencer_v1_bytes_round_trip_without_a_format_upgrade() {
    let bytes = old_fixture();
    let expected = if cfg!(windows) {
        "de09c473d1447fa5caf0f4ee7c52bd77c7231d437f0d76a4aa5778007c0bf53d"
    } else {
        "ce837779637d2e5944ca9f841373f3c725f166c768f3c5f1f21b4dc6afb79619"
    };
    let digest: String = sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(digest, expected);
    let prior = decode(bytes).unwrap();
    assert_eq!(prior.id, "legacy-prepared-os");
    assert_eq!(prior.url, OS_URL);
    assert_eq!(prior.title.as_deref(), Some("Legacy queue snapshot"));
    assert_eq!(prior.created_ticks, 638_000_000_000_000_000);
    assert_eq!(encode(&prior).unwrap(), bytes);
    let folder = Temp::new();
    let store = Store::new(&folder.0);
    fs::write(&store.path, bytes).unwrap();
    let recovered = store.load().unwrap().unwrap();
    let published = store.published(&recovered, 7).unwrap();
    assert!(fs::read(&store.path).unwrap().starts_with(MAGIC));
    assert_eq!(published.record.published, Some(7));
    assert_eq!(
        store.load().unwrap().unwrap().record.digest(),
        prior.digest()
    );
}

#[test]
fn virtual_v2_round_trips_maximum_slug_and_redirected_source_through_disk() {
    let url = format!("https://virtualpiano.net/music-sheet/{}/", "a".repeat(512));
    assert!(url.len() > 128);
    let original = record(&url);
    let encoded = encode(&original).unwrap();
    assert_eq!(&encoded[..9], b"PNCDL002\x02");
    let decoded = decode(&encoded).unwrap();
    assert_eq!(decoded.url, url);
    assert!(decoded.matches(&job(&url)));
    assert_eq!(decoded.snapshot, original.snapshot);
    let folder = Temp::new();
    let store = Store::new(&folder.0);
    store.install(original, &AtomicBool::new(false)).unwrap();
    let recovered = store.load().unwrap().unwrap();
    assert_eq!(recovered.record.url, url);
    assert_eq!(fs::read(&store.path).unwrap(), encoded);
    assert!(!store.stage.exists());
}

#[test]
fn intent_version_and_provider_tag_cannot_be_exchanged_even_with_valid_checksums() {
    let online = old_fixture().to_vec();
    let virtual_sheet = encode(&record(VP_ONE)).unwrap();
    let mut online_v2 = online;
    online_v2[..8].copy_from_slice(VIRTUAL_MAGIC);
    online_v2.insert(8, VIRTUAL_PROVIDER);
    assert!(decode(&resign(online_v2)).is_err());
    let mut virtual_v1 = virtual_sheet.clone();
    virtual_v1[..8].copy_from_slice(MAGIC);
    virtual_v1.remove(8);
    assert!(decode(&resign(virtual_v1)).is_err());
    for tag in [0, 1, 3, 255] {
        let mut changed = virtual_sheet.clone();
        changed[8] = tag;
        assert!(decode(&resign(changed)).is_err());
    }
    let mut future = virtual_sheet;
    future[..8].copy_from_slice(b"PNCDL003");
    assert!(decode(&resign(future)).is_err());
}

#[test]
fn rehashed_cross_job_or_changed_project_is_refused_before_install_and_on_recovery() {
    let folder = Temp::new();
    for (index, mut changed) in [record(VP_ONE), record(VP_ONE), record(VP_ONE)]
        .into_iter()
        .enumerate()
    {
        match index {
            0 => changed.url = VP_TWO.into(),
            1 => {
                changed.snapshot =
                    replace(&changed.snapshot, "\"Notes\":\"", "\"Notes\":\"a ").into()
            }
            2 => changed.snapshot = os().into(),
            _ => unreachable!(),
        }
        let directory = folder.0.join(index.to_string());
        let store = Store::new(&directory);
        assert!(
            store
                .install(changed.clone(), &AtomicBool::new(false))
                .is_err()
        );
        assert!(!directory.exists());
        fs::create_dir(&directory).unwrap();
        let encoded = encode(&changed).unwrap();
        fs::write(&store.path, &encoded).unwrap();
        assert!(store.load().is_err());
        assert_eq!(fs::read(&store.path).unwrap(), encoded);
        assert!(!store.stage.exists());
    }
}

#[test]
fn intent_rejects_truncation_extra_data_hash_changes_and_noncanonical_urls() {
    let original = record(VP_ONE);
    let bytes = encode(&original).unwrap();
    for length in [0, 7, 8, 9, 40, bytes.len() - 1] {
        assert!(decode(&bytes[..length]).is_err());
    }
    let mut damaged = bytes.clone();
    damaged[20] ^= 1;
    assert!(decode(&damaged).is_err());
    let mut trailing = bytes;
    trailing.insert(trailing.len() - 32, 0);
    assert!(decode(&resign(trailing)).is_err());
    for url in [
        "https://virtualpiano.net/music-sheet/fixture-vp-one",
        "https://virtualpiano.net/music-sheet/fixture-vp-one/?x=1",
        "https://example.test/music-sheet/fixture-vp-one/",
    ] {
        let mut changed = original.clone();
        changed.url = url.into();
        assert!(encode(&changed).is_err());
    }
}

#[test]
fn validated_virtual_stage_can_recover_and_publish_without_any_external_material() {
    for has_current in [false, true] {
        let folder = Temp::new();
        let store = Store::new(&folder.0);
        let original = record(VP_ONE);
        if has_current {
            fs::write(&store.path, encode(&original).unwrap()).unwrap();
        }
        let mut published = original.clone();
        published.published = Some(42);
        let stage = encode(&published).unwrap();
        fs::write(&store.stage, &stage).unwrap();
        let recovered = store.load().unwrap().unwrap();
        assert!(recovered.staged);
        assert_eq!(recovered.record.published, Some(42));
        assert_eq!(recovered.record.snapshot, original.snapshot);
        let adopted = store.adopt(recovered).unwrap();
        assert!(!adopted.staged);
        assert_eq!(fs::read(&store.path).unwrap(), stage);
        assert!(!store.stage.exists());
        store.clear(&adopted).unwrap();
        assert!(store.load().unwrap().is_none());
    }
}

#[test]
fn invalid_or_unrelated_virtual_stage_is_preserved_and_never_promoted() {
    let folder = Temp::new();
    let store = Store::new(&folder.0);
    let original = record(VP_ONE);
    let current = encode(&original).unwrap();
    fs::write(&store.path, &current).unwrap();
    for index in 0..4 {
        let mut changed = original.clone();
        match index {
            0 => changed.id = "foreign-job".into(),
            1 => changed.attempts += 1,
            2 => changed = record(VP_TWO),
            3 => {
                changed.snapshot = replace(
                    &changed.snapshot,
                    "\"Timing\":\"estimated\"",
                    "\"Timing\":\"exact\"",
                )
                .into()
            }
            _ => unreachable!(),
        }
        let stage = encode(&changed).unwrap();
        fs::write(&store.stage, &stage).unwrap();
        assert!(store.load().is_err());
        assert_eq!(fs::read(&store.path).unwrap(), current);
        assert_eq!(fs::read(&store.stage).unwrap(), stage);
    }
}

#[test]
fn virtual_cas_and_terminal_receipt_cannot_replace_another_saved_result() {
    let folder = Temp::new();
    let store = Store::new(&folder.0);
    let first = store
        .install(record(VP_ONE), &AtomicBool::new(false))
        .unwrap();
    let current = fs::read(&store.path).unwrap();
    assert!(
        store
            .install(record(VP_TWO), &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(fs::read(&store.path).unwrap(), current);
    let published = store.published(&first, 42).unwrap();
    let terminal = fs::read(&store.path).unwrap();
    assert!(store.published(&first, 42).is_err());
    assert!(store.published(&published, 43).is_err());
    assert!(store.canceled(&published).is_err());
    assert!(store.clear(&first).is_err());
    assert_eq!(fs::read(&store.path).unwrap(), terminal);
    store.clear(&published).unwrap();
}

#[test]
fn stage_cas_rechecks_both_files_before_adoption_and_cancellation_writes_nothing() {
    let folder = Temp::new();
    let store = Store::new(&folder.0);
    let original = record(VP_ONE);
    assert!(
        store
            .install(original.clone(), &AtomicBool::new(true))
            .is_err()
    );
    assert!(!store.path.exists() && !store.stage.exists());
    let current = encode(&original).unwrap();
    for mutate_stage in [false, true] {
        fs::write(&store.path, &current).unwrap();
        let mut next = original.clone();
        next.published = Some(42);
        let stage = encode(&next).unwrap();
        fs::write(&store.stage, &stage).unwrap();
        let recovered = store.load().unwrap().unwrap();
        let changed_path = if mutate_stage {
            &store.stage
        } else {
            &store.path
        };
        fs::write(changed_path, b"foreign replacement").unwrap();
        assert!(store.adopt(recovered).is_err());
        assert_eq!(fs::read(changed_path).unwrap(), b"foreign replacement");
        assert_eq!(
            fs::read(if mutate_stage {
                &store.path
            } else {
                &store.stage
            })
            .unwrap(),
            if mutate_stage { &current } else { &stage }.as_slice()
        );
    }
}
