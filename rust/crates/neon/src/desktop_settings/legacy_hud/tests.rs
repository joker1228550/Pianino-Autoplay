use super::*;
use crate::desktop_settings::{Hud, Preview, Settings, Store};
use pianino_output::latency::BufferProfile;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

const INPUT: &[u8] = br#"{"Version":2,"Enabled":true,"AllKeys":false,"CenterX":0.51,"Top":0.23,"Width":0.62,"Height":0.58,"Scale":1.125,"Opacity":0.375,"LookAheadMs":5250}"#;
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-legacy-hud-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn source(&self) -> PathBuf {
        self.0.join("manual-overlay31710.json")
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
fn original_version_two_and_factory_migration_keep_all_ten_fields() {
    let value = Preferences::parse(INPUT).unwrap();
    assert!(value.enabled());
    assert!(!value.all_keys());
    assert_eq!(value.values, [0.51, 0.23, 0.62, 0.58, 1.125, 0.375, 5250.]);
    assert_eq!(value.opacity(), 96);
    assert_eq!(value.lookahead_frames(), 231525);
    assert_eq!(Preferences::decode(&value.encode()).unwrap(), value);
    let mut bom = b"\xef\xbb\xbf".to_vec();
    bom.extend_from_slice(INPUT);
    assert_eq!(Preferences::parse(&bom).unwrap(), value);
    let old = br#"{"Enabled":false,"CenterX":0.45,"Top":0.085,"Width":0.45,"Height":0.36,"Scale":1,"Opacity":0.9,"LookAheadMs":4000}"#;
    let migrated = Preferences::parse(old).unwrap();
    assert_eq!(migrated.values, DEFAULTS);
    assert!(!migrated.enabled());
    let custom = String::from_utf8(old.to_vec())
        .unwrap()
        .replace("0.45", "0.46");
    let custom = Preferences::parse(custom.as_bytes()).unwrap();
    assert_eq!(custom.value(0), 0.46);
    assert_eq!(custom.value(2), 0.46);
    let bounded = String::from_utf8(INPUT.to_vec())
        .unwrap()
        .replace("0.51", "-5")
        .replace("0.62", "2")
        .replace("5250", "1500");
    let bounded = Preferences::parse(bounded.as_bytes()).unwrap();
    assert_eq!(
        (bounded.value(0), bounded.value(2), bounded.value(6)),
        (0., 0.9, 2000.)
    );
}

#[test]
fn corrupt_future_duplicate_and_nonfinite_preferences_are_not_defaults() {
    for value in ["{}", "null", "[]", "{\"Enabled\":true}"] {
        assert!(Preferences::parse(value.as_bytes()).is_err());
    }
    let valid = String::from_utf8(INPUT.to_vec()).unwrap();
    for bad in [
        valid.replace("\"Version\":2", "\"Version\":3"),
        valid.replace("\"AllKeys\":false,", ""),
        valid.replace("0.51", "1e999"),
        valid.replace("0.51", "null"),
        valid.replace("0.51", "\"0.51\""),
        valid.replace("\"Enabled\":true", "\"Enabled\":true,\"Enabled\":false"),
        valid.replace("\"Version\":2", "\"Version\":2,\"Future\":false"),
    ] {
        assert!(Preferences::parse(bad.as_bytes()).is_err(), "{bad}");
    }
    assert!(Preferences::parse(&vec![b' '; LIMIT + 1]).is_err());
    let mut encoded = Preferences::default().encode();
    encoded[2..10].copy_from_slice(&f64::NAN.to_le_bytes());
    assert!(Preferences::decode(&encoded).is_err());
}

#[test]
fn original_geometry_preserves_anchor_aspect_scale_and_viewport_bounds() {
    let value = Preferences::default();
    assert_eq!(
        value.bounds([0, 0, 1673, 940], 10),
        Some([385, 80, 744, 337])
    );
    assert_eq!(
        value.bounds([-1673, 0, 1673, 940], 10),
        Some([-1288, 80, 744, 337])
    );
    assert_eq!(value.bounds([0, 0, 0, 940], 10), None);
    for area in [
        [0, 0, 880, 520],
        [-1920, -1080, 1920, 1080],
        [30, 40, 2560, 1440],
    ] {
        for count in [10, 19, 36] {
            let [x, y, w, h] = value.bounds(area, count).unwrap();
            assert!(x >= area[0] && y >= area[1]);
            assert!(x + w <= area[0] + area[2] && y + h <= area[1] + area[3]);
            if count == 10 {
                assert!((f64::from(w) / f64::from(h) - 744. / 337.).abs() < 0.02);
            }
        }
    }
    let wide = value.bounds([0, 0, 1673, 940], 36).unwrap();
    assert!(wide[2] > 1300 && wide[3] == 337);
    let imported = Preferences::parse(INPUT).unwrap();
    assert!(
        (imported.bounds([0, 0, 1673, 940], 10).unwrap()[2] as f64
            / imported.bounds([0, 0, 1673, 940], 10).unwrap()[3] as f64
            - (0.62 * 1673.) / (0.58 * 940.))
            .abs()
            < 0.01
    );
}

#[test]
fn extended_hud_roundtrip_merges_audio_and_never_changes_old_encodings() {
    let temp = Temp::new();
    fs::write(temp.source(), INPUT).unwrap();
    let review = Review::load(&temp.source()).unwrap();
    let store = temp.store();
    let initial = store.load().unwrap();
    let hud = Hud {
        legacy: Some(review.preferences()),
        native: None,
        ..Hud::default()
    };
    let audio = Preview {
        endpoint: Some("exact-current-output".into()),
        volume: 37,
        buffer_profile: BufferProfile::LowLatency,
    };
    store.save_preview(audio.clone(), &initial).unwrap();
    assert_eq!(&fs::read(&store.path).unwrap()[..8], b"PNDESK4\0");
    let saved = store.save_hud_review(hud, &initial, Some(&review)).unwrap();
    assert_eq!(saved.settings.preview, audio);
    let bytes = fs::read(&store.path).unwrap();
    assert_eq!(&bytes[..8], b"PNDESK3\0");
    assert_eq!(Settings::decode(&bytes).unwrap().hud, hud);
    fs::remove_file(temp.source()).unwrap();
    assert_eq!(store.load().unwrap().settings, saved.settings);
    let mut changed = saved.settings.preview.clone();
    changed.volume = 42;
    let merged = store.save_preview(changed, &saved).unwrap();
    assert_eq!(merged.settings.hud, hud);
    let plain = Settings::default().encode().unwrap();
    assert_eq!(&plain[..8], b"PNDESK4\0");
    assert_eq!(plain.len(), 23);
}

#[test]
fn stale_source_same_section_and_writer_refusal_keep_both_profiles_and_draft() {
    let temp = Temp::new();
    fs::write(temp.source(), INPUT).unwrap();
    let store = temp.store();
    let initial = store.load().unwrap();
    let review = Review::load(&temp.source()).unwrap();
    let hud = Hud {
        legacy: Some(review.preferences()),
        native: None,
        ..Hud::default()
    };
    assert!(!store.path.exists()); // Reviewing and cancelling have no writer.
    fs::write(temp.source(), b"{}").unwrap();
    assert_eq!(
        store
            .save_hud_review(hud, &initial, Some(&review))
            .unwrap_err(),
        CHANGED
    );
    assert!(!store.path.exists());
    assert_eq!(fs::read(temp.source()).unwrap(), b"{}");
    fs::write(temp.source(), INPUT).unwrap();
    let stage = store.path.with_file_name("desktop-settings.v1.writing");
    fs::write(&stage, b"owned-writer").unwrap();
    assert!(store.save_hud_review(hud, &initial, Some(&review)).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"owned-writer");
    assert!(!store.path.exists());
    fs::remove_file(stage).unwrap();
    let other = Hud {
        x: 70,
        ..Hud::default()
    };
    store.save_hud(other, &initial).unwrap();
    let before = fs::read(&store.path).unwrap();
    assert_eq!(
        store
            .save_hud_review(hud, &initial, Some(&review))
            .unwrap_err(),
        super::super::CHANGED
    );
    assert_eq!(fs::read(&store.path).unwrap(), before);
    assert_eq!(fs::read(temp.source()).unwrap(), INPUT);
}

#[cfg(unix)]
#[test]
fn linked_hud_source_is_never_followed() {
    let temp = Temp::new();
    let real = temp.0.join("real.json");
    fs::write(&real, INPUT).unwrap();
    std::os::unix::fs::symlink(&real, temp.source()).unwrap();
    assert!(Review::load(&temp.source()).is_err());
    assert_eq!(fs::read(real).unwrap(), INPUT);
}
