use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-help-{}-{}",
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
fn first_open_is_read_only_and_hide_restore_survive_fresh_stores() {
    let root = Root::new();
    let path = root.0.join("new-profile").join(NAME);
    let store = Store::new(path.clone());
    let first = store.load().unwrap();
    assert!(first.settings.show_start_hints);
    assert!(!path.parent().unwrap().exists());
    store
        .save(
            Settings {
                show_start_hints: false,
            },
            &first,
        )
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"PNHELP1\0\0");
    let restarted = Store::new(path.clone());
    let hidden = restarted.load().unwrap();
    assert!(!hidden.settings.show_start_hints);
    restarted.save(Settings::default(), &hidden).unwrap();
    assert!(
        Store::new(path.clone())
            .load()
            .unwrap()
            .settings
            .show_start_hints
    );
    assert_eq!(fs::read(&path).unwrap(), b"PNHELP1\0\x01");
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn stale_foreign_and_busy_writers_preserve_applied_and_other_files() {
    let root = Root::new();
    let store = root.store();
    let first = store.load().unwrap();
    let stale = store.load().unwrap();
    for name in [
        "shortcuts.v1",
        "desktop-settings.v1",
        "ready.pianino",
        "notifications.v1",
    ] {
        fs::write(root.0.join(name), name).unwrap();
    }
    let hidden = store
        .save(
            Settings {
                show_start_hints: false,
            },
            &first,
        )
        .unwrap();
    assert_eq!(
        store.save(Settings::default(), &stale).unwrap_err(),
        CHANGED
    );
    let other = Store::new(root.0.join("other").join(NAME));
    assert_eq!(
        other.save(Settings::default(), &hidden).unwrap_err(),
        CHANGED
    );
    assert!(!other.path().parent().unwrap().exists());
    let sentinel = root.0.join(format!("{NAME}.writing"));
    fs::write(&sentinel, "other writer").unwrap();
    assert_eq!(store.save(Settings::default(), &hidden).unwrap_err(), BUSY);
    assert_eq!(fs::read(&sentinel).unwrap(), b"other writer");
    assert_eq!(fs::read(store.path()).unwrap(), b"PNHELP1\0\0");
    for name in [
        "shortcuts.v1",
        "desktop-settings.v1",
        "ready.pianino",
        "notifications.v1",
    ] {
        assert_eq!(fs::read(root.0.join(name)).unwrap(), name.as_bytes());
    }
}

#[test]
fn unknown_corrupt_truncated_and_non_file_preferences_are_retained() {
    let root = Root::new();
    let store = root.store();
    let good = Settings::default().encode();
    for n in 0..good.len() {
        assert!(Settings::decode(&good[..n]).is_err());
    }
    let mut invalid = vec![
        b"PNHELP2\0\x01".to_vec(),
        b"PNHELP1\0\x02".to_vec(),
        vec![0; LIMIT + 1],
    ];
    let mut trailing = good.to_vec();
    trailing.push(0);
    invalid.push(trailing);
    for bytes in invalid {
        fs::write(store.path(), &bytes).unwrap();
        assert!(store.load().is_err());
        assert_eq!(fs::read(store.path()).unwrap(), bytes);
    }
    fs::remove_file(store.path()).unwrap();
    fs::create_dir(store.path()).unwrap();
    assert!(store.load().is_err());
    assert!(Store::new(NAME.into()).load().is_err());
    let file = root.0.join("file");
    fs::write(&file, b"source").unwrap();
    assert!(Store::new(file.join(NAME)).load().is_err());
    assert_eq!(fs::read(file).unwrap(), b"source");
}

#[cfg(unix)]
#[test]
fn links_and_changed_profile_identity_cannot_redirect_the_preference() {
    use std::os::unix::fs::symlink;
    let root = Root::new();
    let a = root.0.join("a");
    let b = root.0.join("b");
    for path in [&a, &b] {
        fs::create_dir(path).unwrap();
        fs::write(path.join(NAME), Settings::default().encode()).unwrap();
    }
    symlink(a.join(NAME), root.0.join(NAME)).unwrap();
    assert!(root.store().load().is_err());
    let link = root.0.join("view");
    symlink(&a, &link).unwrap();
    let store = Store::new(link.join(NAME));
    let snapshot = store.load().unwrap();
    fs::remove_file(&link).unwrap();
    symlink(&b, &link).unwrap();
    assert_eq!(
        store
            .save(
                Settings {
                    show_start_hints: false
                },
                &snapshot
            )
            .unwrap_err(),
        CHANGED
    );
    for path in [a, b] {
        assert_eq!(
            fs::read(path.join(NAME)).unwrap(),
            Settings::default().encode()
        );
    }
}

#[test]
fn actual_keys_and_hidden_hints_do_not_claim_removed_defaults_or_execute_commands() {
    let defaults = Bindings::default();
    let text = content(Topic::FirstSteps, &defaults, true);
    for key in ["Начать» — F2", "Пауза и продолжение» — F3", "Стоп» — F4"]
    {
        assert!(text.contains(key));
    }
    let mut changed = Bindings::empty();
    changed.set(0, sc::CTRL | 0x4b).unwrap();
    changed.set(2, 0x77).unwrap();
    let text = content(Topic::FirstSteps, &changed, true);
    assert!(
        text.contains("Начать» — Ctrl+K")
            && text.contains("Пауза и продолжение» — не назначено")
            && text.contains("Стоп» — F8")
    );
    assert!(!text.contains("F2") && !text.contains("F3") && !text.contains("F4"));
    let keys = content(Topic::Keys, &changed, false);
    assert!(keys.contains("Ctrl+K назначено команде «Начать»"));
    assert!(keys.contains("Открыть файл — не назначено"));
    let hidden = content(Topic::FirstSteps, &changed, false);
    assert!(!hidden.contains("1.") && hidden.contains("Восстановить подсказки"));
    assert_eq!(changed.0[0], sc::CTRL | 0x4b);
    assert_eq!(changed.0[1], 0);
    assert_eq!(changed.0[2], 0x77);
}

#[test]
fn delivered_instruction_is_bounded_text_and_never_falls_back_to_other_paths() {
    let root = Root::new();
    let path = root.0.join("README_RU.txt");
    assert!(instruction(&path).is_err());
    let source = "Pianino\nПоставленная инструкция\n";
    fs::write(&path, source).unwrap();
    assert_eq!(instruction(&path).unwrap(), source.replace('\n', "\r\n"));
    assert_eq!(fs::read(&path).unwrap(), source.as_bytes());
    for bad in [vec![b'x'; 256 * 1024 + 1], vec![0], vec![0xff], Vec::new()] {
        fs::write(&path, &bad).unwrap();
        assert!(instruction(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), bad);
    }
    fs::write(root.0.join("secret.txt"), "untouched").unwrap();
    assert!(instruction(&root.0.join("secret.txt")).is_err());
    assert!(instruction(Path::new("README_RU.txt")).is_err());
    #[cfg(unix)]
    {
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(root.0.join("secret.txt"), &path).unwrap();
        assert!(instruction(&path).is_err());
        assert_eq!(fs::read(root.0.join("secret.txt")).unwrap(), b"untouched");
    }
}
