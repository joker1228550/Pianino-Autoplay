use super::*;
use crate::desktop_settings::{Hud, Preview, Store};
use pianino_output::latency::BufferProfile;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

const INPUT: &[u8] = br#"{"SchemaVersion":1,"DeviceKey":"interface:old-waveout-device","DeviceName":"USB headphones","VolumePercent":37}"#;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "pn-legacy-preview-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn source(&self) -> PathBuf {
        self.0.join("preview-audio.json")
    }
    fn store(&self) -> Store {
        Store::new(self.0.join("desktop-settings.v1"))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn exact_legacy_schema_and_utf16_bounds_do_not_turn_waveout_keys_into_endpoints() {
    let parsed = Preferences::parse(INPUT).unwrap();
    assert_eq!(parsed.volume, 37);
    assert_eq!(parsed.device_key, "interface:old-waveout-device");
    assert_eq!(parsed.label(), "Прежний выход: USB headphones · 37%");
    let mut bom = b"\xef\xbb\xbf".to_vec();
    bom.extend(INPUT);
    assert_eq!(Preferences::parse(&bom).unwrap(), parsed);
    for volume in [0, 100] {
        let text = format!(
            r#"{{"VolumePercent":{volume},"DeviceName":null,"DeviceKey":null,"SchemaVersion":1}}"#
        );
        let value = Preferences::parse(text.as_bytes()).unwrap();
        assert!(value.device_name.is_empty() && value.device_key.is_empty());
        assert_eq!(value.volume, volume);
    }
    for (name, count, accepted) in [
        ("DeviceKey", 2048, true),
        ("DeviceKey", 2049, false),
        ("DeviceName", 256, true),
        ("DeviceName", 257, false),
    ] {
        let raw = format!(
            r#"{{"SchemaVersion":1,"DeviceKey":"{}","DeviceName":"{}","VolumePercent":0}}"#,
            if name == "DeviceKey" {
                "🎹".repeat(count)
            } else {
                String::new()
            },
            if name == "DeviceName" {
                "🎹".repeat(count)
            } else {
                String::new()
            }
        );
        assert_eq!(Preferences::parse(raw.as_bytes()).is_ok(), accepted);
    }
}

#[test]
fn malformed_unknown_missing_and_extended_schemas_are_refused_without_defaults() {
    let original = std::str::from_utf8(INPUT).unwrap();
    for raw in [
        original.replace("\"SchemaVersion\":1", "\"SchemaVersion\":2"),
        original.replace("\"SchemaVersion\":1,", ""),
        original.replace("\"VolumePercent\":37", "\"VolumePercent\":101"),
        original.replace("\"VolumePercent\":37", "\"VolumePercent\":-1"),
        original.replace("\"VolumePercent\":37", "\"VolumePercent\":37.5"),
        original.replace("\"VolumePercent\":37", "\"VolumePercent\":\"37\""),
        original.replace("\"VolumePercent\":37", "\"VolumePercent\":null"),
        original.replace(
            "\"VolumePercent\":37",
            "\"VolumePercent\":37,\"VolumePercent\":65",
        ),
        original.replace(
            "\"VolumePercent\":37",
            "\"VolumePercent\":37,\"AutoPlay\":true",
        ),
        format!("{original}{{}}"),
        original.replace("USB headphones", "\\uD800"),
    ] {
        assert!(Preferences::parse(raw.as_bytes()).is_err(), "{raw}");
    }
    assert!(Preferences::parse(&[b' '; LIMIT + 1]).is_err());
    assert!(Preferences::parse(b"{}").is_err());
    assert!(Preferences::parse(&[0xff]).is_err());
    let escaped = original.replace("USB headphones", "Headset\\nПрименено\\tOK");
    let value = Preferences::parse(escaped.as_bytes()).unwrap();
    assert!(!value.label().chars().any(char::is_control));
    assert!(value.device_name.contains('\n'));
}

#[test]
fn preview_cancel_missing_source_and_source_changes_never_publish_settings() {
    let temp = Temp::new();
    let path = temp.source();
    let store = temp.store();
    assert!(Review::load(&path).is_err());
    assert!(Review::load(Path::new("preview-audio.json")).is_err());
    fs::write(&path, INPUT).unwrap();
    let source = Review::load(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), INPUT);
    assert!(!temp.0.join("desktop-settings.v1").exists());
    let before = store.load().unwrap();
    fs::write(&path, [b"\xef\xbb\xbf".as_slice(), INPUT].concat()).unwrap();
    let next = Preview {
        endpoint: Some("explicit-current-endpoint".into()),
        volume: source.preferences().volume,
        buffer_profile: BufferProfile::LowLatency,
    };
    assert_eq!(
        store
            .save_preview_review(next.clone(), &before, Some(&source))
            .unwrap_err(),
        CHANGED
    );
    assert!(!temp.0.join("desktop-settings.v1").exists());
    fs::remove_file(&path).unwrap();
    assert_eq!(
        store
            .save_preview_review(next, &before, Some(&source))
            .unwrap_err(),
        CHANGED
    );
    assert!(!temp.0.join("desktop-settings.v1.writing").exists());
}

#[test]
fn explicit_current_endpoint_and_old_volume_save_preserving_hud_and_buffer_on_reopen() {
    let temp = Temp::new();
    fs::write(temp.source(), INPUT).unwrap();
    let source = Review::load(&temp.source()).unwrap();
    let store = temp.store();
    let before = store.load().unwrap();
    // A concurrent HUD edit is independent of the preview section.
    let hud = Hud {
        x: 17,
        y: 28,
        zoom: 125,
        opacity: 200,
        still: true,
        legacy: None,
        native: None,
    };
    store.save_hud(hud, &before).unwrap();
    let preview = Preview {
        endpoint: Some("current-wasapi-id".into()),
        volume: source.preferences().volume,
        buffer_profile: BufferProfile::LowLatency,
    };
    let after = store
        .save_preview_review(preview.clone(), &before, Some(&source))
        .unwrap();
    assert_eq!(after.settings.hud, hud);
    assert_eq!(after.settings.preview, preview);
    assert_eq!(fs::read(temp.source()).unwrap(), INPUT);
    // No dependency on the former installation remains after an explicit save.
    fs::remove_file(temp.source()).unwrap();
    let reopened = store.load().unwrap();
    assert_eq!(reopened.settings, after.settings);
    let raw = fs::read(temp.0.join("desktop-settings.v1")).unwrap();
    assert!(
        !raw.windows(b"old-waveout-device".len())
            .any(|s| s == b"old-waveout-device")
    );
}

#[test]
fn concurrent_audio_and_owned_writer_refusal_keep_source_and_current_profile() {
    let temp = Temp::new();
    fs::write(temp.source(), INPUT).unwrap();
    let source = Review::load(&temp.source()).unwrap();
    let store = temp.store();
    let before = store.load().unwrap();
    let previous = Preview {
        volume: 83,
        endpoint: Some("another-current-device".into()),
        ..Preview::default()
    };
    let saved = store.save_preview(previous, &before).unwrap();
    let bytes = fs::read(temp.0.join("desktop-settings.v1")).unwrap();
    let requested = Preview {
        volume: 37,
        ..Preview::default()
    };
    assert!(
        store
            .save_preview_review(requested.clone(), &before, Some(&source))
            .is_err()
    );
    let sentinel = temp.0.join("desktop-settings.v1.writing");
    fs::write(&sentinel, b"another writer").unwrap();
    assert!(
        store
            .save_preview_review(requested, &saved, Some(&source))
            .is_err()
    );
    assert_eq!(fs::read(&sentinel).unwrap(), b"another writer");
    assert_eq!(fs::read(temp.0.join("desktop-settings.v1")).unwrap(), bytes);
    assert_eq!(fs::read(temp.source()).unwrap(), INPUT);
}

#[cfg(unix)]
#[test]
fn linked_input_does_not_gain_an_implicit_import_identity() {
    let temp = Temp::new();
    fs::write(temp.source(), INPUT).unwrap();
    let link = temp.0.join("linked.json");
    std::os::unix::fs::symlink(temp.source(), &link).unwrap();
    assert!(Review::load(&link).is_err());
}
