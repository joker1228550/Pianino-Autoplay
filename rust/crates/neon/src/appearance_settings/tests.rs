use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-appearance-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join(NAME))
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn appearance_store_exact_codec_rejects_future_scale_and_trailing_bytes() {
    for scale in TextScale::ALL {
        let settings = Settings {
            text_scale: scale,
            ..Settings::default()
        };
        let bytes = settings.encode();
        assert_eq!(&bytes[..8], b"PNAPPR1\0");
        assert_eq!(bytes[8], scale.percent());
        assert_eq!(Settings::decode(&bytes).unwrap(), settings);
    }
    let good = Settings::default().encode();
    for length in 0..good.len() {
        assert!(Settings::decode(&good[..length]).is_err());
    }
    for (at, value) in [(0, b'?'), (6, b'2'), (8, 0), (8, 120), (8, 255)] {
        let mut bad = good.clone();
        bad[at] = value;
        assert!(Settings::decode(&bad).is_err());
    }
    let mut trailing = good.to_vec();
    trailing.push(0);
    assert!(Settings::decode(&trailing).is_err());
}

#[test]
fn appearance_store_cancel_is_read_only_then_explicit_save_reset_and_restart() {
    let root = Root::new();
    let path = root.0.join("new-profile").join(NAME);
    let store = Store::new(path.clone());
    let mut editor = Editor::new(store.clone()).unwrap();
    editor.set_text_scale(TextScale::Larger);
    assert!(editor.dirty());
    drop(editor);
    assert!(!path.parent().unwrap().exists());
    assert_eq!(store.load().unwrap().settings, Settings::default());
    let mut editor = Editor::new(store.clone()).unwrap();
    editor.set_text_scale(TextScale::Large);
    editor.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x6e");
    assert!(!editor.dirty());
    let mut restarted = Editor::new(store.clone()).unwrap();
    assert_eq!(restarted.draft.text_scale, TextScale::Large);
    restarted.reset();
    assert!(restarted.dirty());
    drop(restarted);
    assert_eq!(store.load().unwrap().settings.text_scale, TextScale::Large);
    let mut reset = Editor::new(store).unwrap();
    reset.reset();
    reset.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x64");
}

#[test]
fn appearance_store_stale_or_switched_profile_retains_draft_and_all_other_bytes() {
    let root = Root::new();
    let path = root.0.join(NAME);
    for name in [
        "desktop-settings.v1",
        "playback-settings.v1",
        "shortcuts.v1",
        "ready.pianino",
    ] {
        fs::write(root.0.join(name), name).unwrap();
    }
    let mut first = Editor::new(root.store()).unwrap();
    let mut stale = Editor::new(root.store()).unwrap();
    first.set_text_scale(TextScale::Large);
    first.save(&path).unwrap();
    stale.set_text_scale(TextScale::Larger);
    assert_eq!(stale.save(&path), Err(CHANGED));
    assert_eq!(stale.draft.text_scale, TextScale::Larger);
    assert!(stale.dirty());
    let other = root.0.join("other").join(NAME);
    assert_eq!(first.save(&other), Err(CHANGED));
    assert!(!other.parent().unwrap().exists());
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x6e");
    for name in [
        "desktop-settings.v1",
        "playback-settings.v1",
        "shortcuts.v1",
        "ready.pianino",
    ] {
        assert_eq!(fs::read(root.0.join(name)).unwrap(), name.as_bytes());
    }
}

#[test]
fn appearance_store_corrupt_future_and_busy_files_are_never_replaced() {
    let root = Root::new();
    let path = root.0.join(NAME);
    for bytes in [
        b"unknown".as_slice(),
        b"PNAPPR2\0\x64".as_slice(),
        b"PNAPPR1\0\x78".as_slice(),
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(Editor::new(root.store()).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    fs::remove_file(&path).unwrap();
    let mut editor = Editor::new(root.store()).unwrap();
    let sentinel = root.0.join(format!("{NAME}.writing"));
    fs::write(&sentinel, b"owned by another writer").unwrap();
    editor.set_text_scale(TextScale::Larger);
    assert_eq!(editor.save(&path), Err(BUSY));
    assert!(!path.exists());
    assert_eq!(fs::read(&sentinel).unwrap(), b"owned by another writer");
    assert!(editor.dirty());
    fs::remove_file(sentinel).unwrap();
    editor.save(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNAPPR1\0\x7d");
    assert!(Store::new(NAME.into()).load().is_err());
}

#[cfg(unix)]
#[test]
fn appearance_store_refuses_a_symlink_file_or_changed_parent_identity() {
    use std::os::unix::fs::symlink;
    let root = Root::new();
    let destination = root.0.join("original");
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join(NAME), Settings::default().encode()).unwrap();
    symlink(destination.join(NAME), root.0.join(NAME)).unwrap();
    assert!(root.store().load().is_err());
    let view = root.0.join("view");
    symlink(&destination, &view).unwrap();
    let path = view.join(NAME);
    let mut editor = Editor::new(Store::new(path.clone())).unwrap();
    editor.set_text_scale(TextScale::Larger);
    let replacement = root.0.join("replacement");
    fs::create_dir(&replacement).unwrap();
    fs::write(replacement.join(NAME), Settings::default().encode()).unwrap();
    fs::remove_file(&view).unwrap();
    symlink(&replacement, &view).unwrap();
    assert_eq!(editor.save(&path), Err(CHANGED));
    assert_eq!(fs::read(destination.join(NAME)).unwrap(), b"PNAPPR1\0\x64");
    assert_eq!(fs::read(replacement.join(NAME)).unwrap(), b"PNAPPR1\0\x64");
}

#[test]
fn motion_policy_persists_only_after_save_and_preserves_legacy_default_bytes() {
    let root = Root::new();
    let store = root.store();
    let path = store.path().to_owned();
    assert_eq!(MotionPolicy::Off.duration_ms(), 0);
    assert_eq!(MotionPolicy::Minimal.duration_ms(), 90);
    assert_eq!(MotionPolicy::Standard.duration_ms(), 180);
    for policy in [
        MotionPolicy::Off,
        MotionPolicy::Minimal,
        MotionPolicy::Standard,
    ] {
        let mut editor = Editor::new(store.clone()).unwrap();
        editor.set_text_scale(TextScale::Large);
        editor.draft.motion = policy;
        let value = editor.draft;
        assert_eq!(Settings::decode(&value.encode()), Ok(value));
        editor.save(&path).unwrap();
        assert_eq!(store.load().unwrap().settings, value);
        assert_eq!(
            value.encode().len(),
            if policy == MotionPolicy::Standard {
                9
            } else {
                10
            }
        );
    }
    let prior = fs::read(&path).unwrap();
    let mut draft = Editor::new(store.clone()).unwrap();
    draft.draft.motion = MotionPolicy::Off;
    drop(draft);
    assert_eq!(fs::read(&path).unwrap(), prior);
    assert!(Settings::decode(b"PNAPPR2\0\x64\x02").is_err());
    assert!(Settings::decode(b"PNAPPR2\0\x64\x01\0").is_err());
}
