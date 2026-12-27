use super::*;
use std::io::Write;

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let path = std::env::temp_dir().join(format!(
            "pianino-replace-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn target(&self) -> PathBuf {
        let path = self.0.join("target.txt");
        fs::write(&path, b"old document").unwrap();
        path
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn target(path: &Path) -> Target {
    Target::capture(path, &Vec::new(), &AtomicBool::new(false))
        .unwrap()
        .unwrap()
}
fn write(path: &Path) -> Result<(), Failure> {
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| fault("stage create", error))?;
    file.write_all(b"new reviewed document")
        .map_err(|error| fault("stage write", error))?;
    file.sync_all().map_err(|error| fault("stage flush", error))
}
fn commit(path: &Path, replacement: &Path, backup: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        replace_file(path, replacement, backup)
    }
    #[cfg(not(windows))]
    {
        // A local test of the common outcome protocol, not a Unix production
        // replacement implementation or evidence of Win32 runtime behavior.
        fs::hard_link(path, backup)?;
        fs::rename(replacement, path)
    }
}
fn message(result: Result<Published, Failure>) -> String {
    match result {
        Err(Failure::Fault(why)) => why,
        other => panic!("expected a retained fault, got {other:?}"),
    }
}

#[test]
fn explicit_replacement_keeps_exact_old_backup_and_late_cancel_keeps_receipt() {
    let dir = Directory::new();
    let path = dir.target();
    let original_id = object_id(&File::open(&path).unwrap()).unwrap();
    let cancel = AtomicBool::new(false);
    let result = publish_with(
        target(&path),
        &Vec::new(),
        &cancel,
        write,
        |path, prepared, backup| {
            commit(path, prepared, backup)?;
            cancel.store(true, Ordering::Release);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(result.path, path);
    let backup = result.backup.unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new reviewed document");
    assert_eq!(fs::read(&backup).unwrap(), b"old document");
    assert_eq!(
        object_id(&File::open(backup).unwrap()).unwrap(),
        original_id
    );
}

#[test]
fn changed_identity_and_same_length_restored_timestamp_content_both_refuse_commit() {
    for identity in [false, true] {
        let dir = Directory::new();
        let path = dir.target();
        let reviewed = target(&path);
        let modified = reviewed.snapshot.modified;
        if identity {
            let other = dir.0.join("other.txt");
            fs::write(&other, b"old document").unwrap();
            fs::remove_file(&path).unwrap();
            fs::rename(other, &path).unwrap();
        } else {
            fs::write(&path, b"new document").unwrap();
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(modified))
                .unwrap();
        }
        let bytes = fs::read(&path).unwrap();
        let why = message(publish_with(
            reviewed,
            &Vec::new(),
            &AtomicBool::new(false),
            write,
            |_, _, _| panic!("stale file reached commit"),
        ));
        assert!(why.contains("изменился"), "{why}");
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }
}

#[test]
fn change_during_preparation_is_rechecked_and_stage_is_removed_before_commit() {
    let dir = Directory::new();
    let path = dir.target();
    let why = message(publish_with(
        target(&path),
        &Vec::new(),
        &AtomicBool::new(false),
        |stage| {
            write(stage)?;
            fs::write(&path, b"external edit").unwrap();
            Ok(())
        },
        |_, _, _| panic!("changed target reached commit"),
    ));
    assert!(why.contains("изменился"), "{why}");
    assert_eq!(fs::read(&path).unwrap(), b"external edit");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn cancellation_after_stage_write_keeps_old_file_and_removes_only_owned_stage() {
    let dir = Directory::new();
    let path = dir.target();
    let cancel = AtomicBool::new(false);
    let result = publish_with(
        target(&path),
        &Vec::new(),
        &cancel,
        |stage| {
            write(stage)?;
            cancel.store(true, Ordering::Release);
            Ok(())
        },
        |_, _, _| panic!("cancelled stage reached commit"),
    );
    assert_eq!(result, Err(Failure::Cancelled));
    assert_eq!(fs::read(&path).unwrap(), b"old document");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn source_paths_file_ids_hardlinks_and_readonly_files_are_not_replaceable() {
    let dir = Directory::new();
    let path = dir.target();
    let id = object_id(&File::open(&path).unwrap()).unwrap();
    for protected in [
        vec![(path.clone(), None)],
        vec![(dir.0.join("old-input-name.txt"), Some(id))],
    ] {
        assert!(
            matches!(Target::capture(&path, &protected, &AtomicBool::new(false)), Err(Failure::Fault(why)) if why.contains("исходник"))
        );
    }
    let alias = dir.0.join("alias.txt");
    fs::hard_link(&path, &alias).unwrap();
    assert!(Target::capture(&path, &Vec::new(), &AtomicBool::new(false)).is_err());
    fs::remove_file(alias).unwrap();
    let initial = fs::metadata(&path).unwrap().permissions();
    let mut readonly = initial.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();
    assert!(Target::capture(&path, &Vec::new(), &AtomicBool::new(false)).is_err());
    fs::set_permissions(&path, initial).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"old document");
}

#[test]
#[cfg(unix)]
fn leaf_symlink_and_redirected_parent_are_refused_without_following_them() {
    use std::os::unix::fs::symlink;
    let dir = Directory::new();
    let path = dir.target();
    let leaf = dir.0.join("leaf.txt");
    symlink(&path, &leaf).unwrap();
    assert!(Target::capture(&leaf, &Vec::new(), &AtomicBool::new(false)).is_err());
    let parent = dir.0.join("redirect");
    symlink(&dir.0, &parent).unwrap();
    assert!(
        Target::capture(
            &parent.join("target.txt"),
            &Vec::new(),
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert_eq!(fs::read(&path).unwrap(), b"old document");
}

#[test]
fn partial_1177_keeps_only_remaining_old_backup_and_never_rolls_back_automatically() {
    let dir = Directory::new();
    let path = dir.target();
    let mut kept = None;
    let why = message(publish_with(
        target(&path),
        &Vec::new(),
        &AtomicBool::new(false),
        write,
        |path, stage, backup| {
            fs::rename(path, backup)?;
            kept = Some((stage.to_owned(), backup.to_owned()));
            Err(io::Error::from_raw_os_error(1177))
        },
    ));
    let (stage, backup) = kept.unwrap();
    assert!(!path.exists());
    assert_eq!(fs::read(&backup).unwrap(), b"old document");
    assert_eq!(fs::read(&stage).unwrap(), b"new reviewed document");
    assert!(
        why.contains("1177") && why.contains("откат не выполнялся"),
        "{why}"
    );
    assert!(why.contains(&backup.parent().unwrap().display().to_string()));
}

#[test]
fn commit_failure_after_cancel_retains_original_cause_and_all_stage_files() {
    let dir = Directory::new();
    let path = dir.target();
    let cancel = AtomicBool::new(false);
    let mut stage = None;
    let why = message(publish_with(
        target(&path),
        &Vec::new(),
        &cancel,
        write,
        |_, prepared, _| {
            stage = Some(prepared.to_owned());
            cancel.store(true, Ordering::Release);
            Err(io::Error::other("late actual publisher fault"))
        },
    ));
    let stage = stage.unwrap();
    assert!(
        why.contains("late actual publisher fault")
            && why.contains(&stage.parent().unwrap().display().to_string()),
        "{why}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"old document");
    assert_eq!(fs::read(stage).unwrap(), b"new reviewed document");
}

#[test]
fn external_change_in_last_window_is_reported_with_backup_not_claimed_as_safe_success() {
    let dir = Directory::new();
    let path = dir.target();
    let mut previous = None;
    let why = message(publish_with(
        target(&path),
        &Vec::new(),
        &AtomicBool::new(false),
        write,
        |path, prepared, backup| {
            fs::write(path, b"uncooperative external write")?;
            commit(path, prepared, backup)?;
            previous = Some(backup.to_owned());
            Ok(())
        },
    ));
    let previous = previous.unwrap();
    assert!(
        why.contains("Windows выполнила замену") && why.contains("проверка не совпала"),
        "{why}"
    );
    assert!(why.contains(&previous.parent().unwrap().display().to_string()));
    assert_eq!(fs::read(&path).unwrap(), b"new reviewed document");
    assert_eq!(fs::read(previous).unwrap(), b"uncooperative external write");
}

#[test]
fn cleanup_fault_retains_both_original_failure_and_recovery_directory() {
    let dir = Directory::new();
    let path = dir.target();
    let mut unknown = None;
    let why = message(publish_with(
        target(&path),
        &Vec::new(),
        &AtomicBool::new(false),
        |stage| {
            write(stage)?;
            unknown = Some(stage.to_owned());
            Err(Failure::Fault("original disk failure".into()))
        },
        |_, _, _| panic!("failed stage reached commit"),
    ));
    let unknown = unknown.unwrap();
    assert!(
        why.contains("original disk failure")
            && why.contains(&unknown.parent().unwrap().display().to_string()),
        "{why}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"old document");
    assert_eq!(fs::read(unknown).unwrap(), b"new reviewed document");
}

#[test]
#[cfg(windows)]
fn windows_source_handle_blocks_writes_and_rename_through_the_commit_window() {
    let dir = Directory::new();
    let path = dir.target();
    let source = dir.0.join("source.txt");
    fs::write(&source, b"immutable source").unwrap();
    let id = object_id(&File::open(&source).unwrap()).unwrap();
    let protected = vec![(source.clone(), Some(id))];
    let result = publish_with(
        target(&path),
        &protected,
        &AtomicBool::new(false),
        write,
        |path, stage, backup| {
            assert!(fs::write(&source, b"unexpected overwrite").is_err());
            assert!(fs::rename(&source, dir.0.join("moved.txt")).is_err());
            commit(path, stage, backup)
        },
    )
    .unwrap();
    assert!(result.backup.is_some());
    assert_eq!(fs::read(&source).unwrap(), b"immutable source");
    fs::rename(&source, dir.0.join("moved.txt")).unwrap();
}

#[test]
fn cleanup_refuses_changed_stage_identity_and_keeps_unrelated_directory_entries() {
    for changed_file in [false, true] {
        let dir = Directory::new();
        let path = dir.target();
        let mut staging = Staging::create(&path).unwrap();
        write(&staging.replacement).unwrap();
        let retained = File::open(&staging.replacement).unwrap();
        staging.replacement_id = Some(object_id(&retained).unwrap());
        let foreign = if changed_file {
            fs::rename(&staging.replacement, dir.0.join("moved-prepared.txt")).unwrap();
            staging.replacement.clone()
        } else {
            staging.directory.join("unrelated.txt")
        };
        fs::write(&foreign, b"unrelated data must remain").unwrap();
        drop(retained);
        assert!(staging.cleanup().is_err());
        assert_eq!(fs::read(foreign).unwrap(), b"unrelated data must remain");
        assert_eq!(fs::read(&path).unwrap(), b"old document");
        assert!(staging.directory.is_dir());
    }
}
