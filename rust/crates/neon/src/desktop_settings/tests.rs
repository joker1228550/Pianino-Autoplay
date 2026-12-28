use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-desktop-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join("desktop-settings.v1"))
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn roundtrip_keeps_local_device_identity_and_exact_hud_values() {
    let value = Settings {
        hud: Hud {
            x: 0,
            y: 100,
            zoom: 150,
            opacity: 120,
            still: true,
            legacy: None,
        },
        preview: Preview {
            endpoint: Some("{0.0.0.00000000}.{USB-Наушники 🎹}".into()),
            volume: 0,
            buffer_profile: BufferProfile::Stable,
        },
    };
    assert_eq!(Settings::decode(&value.encode().unwrap()).unwrap(), value);
    assert_eq!(
        Settings::decode(&Settings::default().encode().unwrap()).unwrap(),
        Settings::default()
    );
}

#[test]
fn malformed_or_future_profiles_are_rejected_without_normalizing() {
    let good = Settings::default().encode().unwrap();
    for len in 0..good.len() {
        assert!(Settings::decode(&good[..len]).is_err());
    }
    for (at, value) in [
        (6, b'2'),
        (8, 101),
        (9, 101),
        (10, 69),
        (10, 151),
        (11, 119),
        (12, 2),
        (13, 101),
        (14, 1),
    ] {
        let mut bytes = good.clone();
        bytes[at] = value;
        assert!(Settings::decode(&bytes).is_err(), "byte {at}/{value}");
    }
    let mut trailing = good.clone();
    trailing.push(0);
    assert!(Settings::decode(&trailing).is_err());
    for id in ["", "name\0suffix", "name\n", &"x".repeat(2049)] {
        assert!(
            Settings {
                preview: Preview {
                    endpoint: Some(id.into()),
                    volume: 65,
                    buffer_profile: BufferProfile::Stable,
                },
                ..Default::default()
            }
            .encode()
            .is_err()
        );
    }
}

#[test]
fn loading_missing_profile_is_read_only_and_cancel_has_nothing_to_publish() {
    let root = Root::new();
    let store = root.store();
    let loaded = store.load().unwrap();
    let mut draft = loaded.settings.clone();
    draft.hud.x = 80;
    draft.preview.volume = 0;
    assert_eq!(store.load().unwrap().settings, Settings::default());
    assert!(!store.path.exists());
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn independent_sections_merge_while_competing_same_section_refuses() {
    let root = Root::new();
    let store = root.store();
    let initial = store.load().unwrap();
    let audio = Preview {
        endpoint: Some("disconnected-exact-id".into()),
        volume: 35,
        buffer_profile: BufferProfile::LowLatency,
    };
    store.save_preview(audio.clone(), &initial).unwrap();
    let hud = Hud {
        x: 75,
        still: true,
        ..Default::default()
    };
    let both = store.save_hud(hud, &initial).unwrap();
    assert_eq!(
        both.settings,
        Settings {
            hud,
            preview: audio
        }
    );
    let bytes = fs::read(&store.path).unwrap();
    assert_eq!(
        store.save_hud(Hud::default(), &initial).unwrap_err(),
        CHANGED
    );
    assert_eq!(
        store
            .save_preview(Preview::default(), &initial)
            .unwrap_err(),
        CHANGED
    );
    assert_eq!(fs::read(&store.path).unwrap(), bytes);
    assert_eq!(store.load().unwrap().settings, both.settings);
}

#[test]
fn fresh_profile_identity_cannot_save_another_or_deleted_profile() {
    let root = Root::new();
    let store = root.store();
    let initial = store.load().unwrap();
    let other = Store::new(root.0.join("other.v1"));
    assert_eq!(
        other.save_hud(Hud::default(), &initial).unwrap_err(),
        CHANGED
    );
    assert!(!other.path.exists());
    let saved = store.save_hud(Hud::default(), &initial).unwrap();
    fs::remove_file(&store.path).unwrap();
    assert_eq!(store.save_hud(Hud::default(), &saved).unwrap_err(), CHANGED);
    assert!(!store.path.exists());
}

#[test]
fn occupied_stage_and_invalid_draft_preserve_the_saved_profile() {
    let root = Root::new();
    let store = root.store();
    let loaded = store.load().unwrap();
    let saved = store
        .save_hud(
            Hud {
                x: 35,
                ..Default::default()
            },
            &loaded,
        )
        .unwrap();
    let before = fs::read(&store.path).unwrap();
    let stage = root.0.join("desktop-settings.v1.writing");
    fs::write(&stage, b"unfinished other writer").unwrap();
    assert_eq!(
        store.save_preview(Preview::default(), &saved).unwrap_err(),
        BUSY
    );
    assert_eq!(fs::read(&stage).unwrap(), b"unfinished other writer");
    assert_eq!(fs::read(&store.path).unwrap(), before);
    fs::remove_file(stage).unwrap();
    assert_eq!(
        store
            .save_preview(
                Preview {
                    endpoint: None,
                    volume: 101,
                    buffer_profile: BufferProfile::LowLatency,
                },
                &saved
            )
            .unwrap_err(),
        BAD
    );
    assert_eq!(fs::read(&store.path).unwrap(), before);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn corrupt_profile_never_becomes_default_on_save() {
    let root = Root::new();
    let store = root.store();
    let previous = store.load().unwrap();
    for bytes in [&b"future schema"[..], &b""[..], &vec![0; LIMIT + 1][..]] {
        fs::write(&store.path, bytes).unwrap();
        assert_eq!(store.load().unwrap_err(), BAD);
        assert_eq!(store.save_hud(Hud::default(), &previous).unwrap_err(), BAD);
        assert_eq!(fs::read(&store.path).unwrap(), bytes);
    }
}

#[test]
fn stable_bytes_remain_v1_and_low_profile_has_a_strict_distinct_encoding() {
    let previous = b"PNDESK1\0\x32\x2d\x64\xf5\x00\x41\x00\x00";
    let stable = Settings::default();
    assert_eq!(stable.encode().unwrap(), previous);
    assert_eq!(Settings::decode(previous).unwrap(), stable);
    let mut low = stable.clone();
    low.preview.buffer_profile = BufferProfile::LowLatency;
    low.preview.endpoint = Some("retained-headphones".into());
    let bytes = low.encode().unwrap();
    assert_eq!(&bytes[..8], PROFILE_MAGIC);
    assert_eq!(bytes[16], 1);
    assert_eq!(Settings::decode(&bytes).unwrap(), low);
    for tag in [0, 2, 255] {
        let mut damaged = bytes.clone();
        damaged[16] = tag;
        assert_eq!(Settings::decode(&damaged).unwrap_err(), BAD);
    }
    for end in 0..bytes.len() {
        assert!(Settings::decode(&bytes[..end]).is_err());
    }
    let mut trailing = bytes;
    trailing.push(0);
    assert_eq!(Settings::decode(&trailing).unwrap_err(), BAD);
    low.preview = Preview::default();
    assert_eq!(low.encode().unwrap(), previous);
}

#[test]
fn buffer_policy_conflicts_with_an_old_audio_draft_and_survives_hud_merge() {
    let root = Root::new();
    let store = root.store();
    let initial = store.load().unwrap();
    let low = Preview {
        buffer_profile: BufferProfile::LowLatency,
        ..Default::default()
    };
    store.save_preview(low.clone(), &initial).unwrap();
    let merged = store
        .save_hud(
            Hud {
                x: 75,
                ..Default::default()
            },
            &initial,
        )
        .unwrap();
    assert_eq!(merged.settings.preview, low);
    let before = fs::read(&store.path).unwrap();
    assert_eq!(
        store
            .save_preview(Preview::default(), &initial)
            .unwrap_err(),
        CHANGED
    );
    assert_eq!(fs::read(&store.path).unwrap(), before);
    let stable = store.save_preview(Preview::default(), &merged).unwrap();
    assert_eq!(stable.settings.hud.x, 75);
    assert_eq!(&fs::read(&store.path).unwrap()[..8], MAGIC);
}

#[cfg(unix)]
#[test]
fn linked_profile_is_neither_read_nor_replaced() {
    let root = Root::new();
    let store = root.store();
    let initial = store.load().unwrap();
    let outside = root.0.join("original");
    fs::write(&outside, Settings::default().encode().unwrap()).unwrap();
    std::os::unix::fs::symlink(&outside, &store.path).unwrap();
    assert_eq!(store.load().unwrap_err(), BAD);
    assert_eq!(store.save_hud(Hud::default(), &initial).unwrap_err(), BAD);
    assert!(
        fs::symlink_metadata(&store.path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn monitor_and_geometry_publish_together_without_losing_audio_settings() {
    let root = Root::new();
    let store = root.store();
    let old = store.load().unwrap();
    let next = Hud {
        x: 11,
        y: 91,
        ..old.settings.hud
    };
    let selected = Some("DISPLAY2".to_owned());
    let saved = store
        .save_hud_placement(next, selected.clone(), &old, None)
        .unwrap();
    assert_eq!(saved.monitor, selected);
    assert_eq!(store.load().unwrap().settings.hud, next);
    assert!(store.save_hud(Hud::default(), &old).is_err());
    let audio = Preview {
        volume: 21,
        ..old.settings.preview.clone()
    };
    let combined = store.save_preview(audio.clone(), &old).unwrap();
    assert_eq!(combined.monitor, selected);
    assert_eq!(combined.settings.hud, next);
    assert_eq!(combined.settings.preview, audio);
    assert!(
        store
            .save_hud_placement(next, Some("bad\nname".into()), &combined, None)
            .is_err()
    );
    assert_eq!(store.load().unwrap().monitor, selected);
    let reset = store
        .save_hud_placement(next, None, &combined, None)
        .unwrap();
    assert_eq!(reset.monitor, None);
    assert_eq!(
        Settings::decode(&fs::read(&store.path).unwrap()).unwrap(),
        reset.settings
    );
}
