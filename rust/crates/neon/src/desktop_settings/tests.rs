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
            native: None,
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
    let stable = Settings {
        hud: Hud {
            native: None,
            ..Hud::default()
        },
        ..Settings::default()
    };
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
    assert_eq!(&fs::read(&store.path).unwrap()[..8], NATIVE_HUD_MAGIC);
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
fn native_hud_has_exact_v4_bytes_and_rejects_invalid_or_mixed_preferences() {
    let default = Settings::default();
    let bytes = default.encode().unwrap();
    assert_eq!(
        bytes,
        b"PNDESK4\0\x32\x2d\x64\xf5\0\x41\0\0\0\x64\x64\xb8\x0b\x01\0"
    );
    assert_eq!(Settings::decode(&bytes).unwrap(), default);
    for (at, value) in [
        (16, 2),
        (17, 49),
        (17, 201),
        (18, 49),
        (18, 201),
        (20, 0),
        (20, 32),
        (21, 2),
        (22, 2),
    ] {
        let mut bad = bytes.clone();
        bad[at] = value;
        assert_eq!(Settings::decode(&bad), Err(BAD), "v4 {at}/{value}");
    }
    let mut mixed = default.clone();
    mixed.hud.legacy = Some(legacy_hud::Preferences::default());
    assert_eq!(mixed.encode(), Err(BAD));
    for low in [false, true] {
        for width in [50, 200] {
            let value = Settings {
                hud: Hud {
                    native: Some(native_hud::Preferences {
                        width,
                        height: 250 - width,
                        lookahead_ms: if low { 2000 } else { 8000 },
                        auto_show: low,
                        all_keys: !low,
                    }),
                    ..Hud::default()
                },
                preview: Preview {
                    endpoint: Some("exact-existing-audio-output".into()),
                    buffer_profile: if low {
                        BufferProfile::LowLatency
                    } else {
                        BufferProfile::Stable
                    },
                    ..Preview::default()
                },
            };
            assert_eq!(Settings::decode(&value.encode().unwrap()).unwrap(), value);
        }
    }
}

#[test]
fn historical_hud_profiles_keep_exact_bytes_until_explicit_native_edit() {
    let root = Root::new();
    let store = root.store();
    for legacy in [None, Some(legacy_hud::Preferences::default())] {
        for buffer_profile in [BufferProfile::Stable, BufferProfile::LowLatency] {
            let old = Settings {
                hud: Hud {
                    x: 17,
                    y: 28,
                    zoom: 125,
                    opacity: 200,
                    still: true,
                    legacy,
                    native: None,
                },
                preview: Preview {
                    endpoint: Some("retained-exact-output".into()),
                    volume: 37,
                    buffer_profile,
                },
            };
            let bytes = old.encode().unwrap();
            assert_eq!(
                &bytes[..8],
                if legacy.is_some() {
                    HUD_MAGIC
                } else if buffer_profile == BufferProfile::LowLatency {
                    PROFILE_MAGIC
                } else {
                    MAGIC
                }
            );
            fs::write(&store.path, &bytes).unwrap();
            let snapshot = store.load().unwrap();
            assert_eq!(snapshot.settings, old);
            assert_eq!(fs::read(&store.path).unwrap(), bytes);
            store.save_preview(old.preview.clone(), &snapshot).unwrap();
            assert_eq!(fs::read(&store.path).unwrap(), bytes);
            let next = Hud {
                legacy: None,
                native: Some(native_hud::Preferences::previous()),
                ..old.hud
            };
            let saved = store.save_hud(next, &snapshot).unwrap();
            assert_eq!(saved.settings.hud, next);
            assert_eq!(saved.settings.preview, old.preview);
            assert_eq!(&fs::read(&store.path).unwrap()[..8], NATIVE_HUD_MAGIC);
            assert_eq!(store.save_hud(old.hud, &snapshot).unwrap_err(), CHANGED);
        }
    }
}
