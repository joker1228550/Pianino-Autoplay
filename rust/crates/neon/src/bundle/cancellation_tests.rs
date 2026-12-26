//! Cancellation must not turn a reviewed import into a partial index, erase
//! another writer's data, or claim that a completed publication was undone.
use super::*;

struct Case(PathBuf);
impl Case {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("pn-cancel-{}", token()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn library(&self, name: &str) -> Library {
        Library::open(self.0.join(name)).unwrap()
    }
    fn song(&self, lib: &mut Library, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        lib.add(vec![(path, sha256(bytes))]).unwrap();
    }
    fn archive(&self) -> PathBuf {
        self.0.join("reviewed.zip")
    }
    fn prepared(&self) -> Library {
        let mut source = self.library("source");
        self.song(&mut source, "one.txt", b"q w e");
        self.song(&mut source, "two.txt", b"r t y");
        source.create_set("Reviewed", &[1, 2]).unwrap();
        export(&source, None, self.archive(), &AtomicBool::new(false))
            .unwrap()
            .apply(&mut source)
            .unwrap();
        let mut target = self.library("target");
        self.song(&mut target, "local.txt", b"u i o");
        target.rename(1, "Local edit").unwrap();
        target
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    found
}

#[test]
fn apply_cancel_before_work_never_publishes_archive_or_changes_index() {
    let case = Case::new();
    let mut target = case.prepared();
    let stop = AtomicBool::new(false);
    let import = import(&target, case.archive(), &stop).unwrap();
    let path = case.0.join("cancelled.zip");
    let export = export(&target, None, path.clone(), &stop).unwrap();
    let before = files(&case.0);
    stop.store(true, Ordering::Release);
    assert_eq!(
        import.apply_cancellable(&mut target, &stop).unwrap_err(),
        CANCELLED
    );
    assert_eq!(
        export.apply_cancellable(&mut target, &stop).unwrap_err(),
        CANCELLED
    );
    assert_eq!(files(&case.0), before);
    assert!(!path.exists());
    assert_eq!(target.songs().len(), 1);
}

#[test]
fn cancel_at_every_import_file_boundary_rolls_back_only_unpublished_files() {
    // Two songs and two metadata sidecars. The last boundary is also the
    // final check before the library index transaction.
    for after in 1..=4 {
        let case = Case::new();
        let mut target = case.prepared();
        let before = files(&case.0);
        let stop = AtomicBool::new(false);
        let plan = import(&target, case.archive(), &stop).unwrap();
        let mut calls = 0;
        let result = plan.apply_with_stop(&mut target, &stop, |path, bytes| {
            create(path, bytes)?;
            calls += 1;
            if calls == after {
                stop.store(true, Ordering::Release);
            }
            Ok(())
        });
        assert_eq!(result.unwrap_err(), CANCELLED);
        assert_eq!(calls, after);
        assert_eq!(files(&case.0), before, "cancel after file {after}");
        assert_eq!(target.songs().len(), 1);
        assert_eq!(target.songs()[0].title, "Local edit");
        assert!(target.sets().is_empty());
        assert_eq!(case.library("target").songs().len(), 1);
    }
}

#[test]
fn cancellation_preserves_external_replacement_during_import_rollback() {
    let case = Case::new();
    let mut target = case.prepared();
    let original_index = fs::read(target.directory().join("music.pnlib")).unwrap();
    let stop = AtomicBool::new(false);
    let plan = import(&target, case.archive(), &stop).unwrap();
    let mut replaced = None;
    let error = plan
        .apply_with_stop(&mut target, &stop, |path, bytes| {
            create(path, bytes)?;
            fs::write(path, b"belongs to another writer").unwrap();
            replaced = Some(path.to_owned());
            stop.store(true, Ordering::Release);
            Ok(())
        })
        .unwrap_err();
    assert!(error.starts_with(CANCELLED));
    assert!(error.contains("Часть подготовленных файлов сохранена"));
    assert_eq!(
        fs::read(replaced.unwrap()).unwrap(),
        b"belongs to another writer"
    );
    assert_eq!(
        fs::read(target.directory().join("music.pnlib")).unwrap(),
        original_index
    );
    assert_eq!(target.songs().len(), 1);
}

#[test]
fn cancellation_preserves_same_bytes_replacement_of_an_earlier_created_file() {
    let case = Case::new();
    let mut target = case.prepared();
    let index = target.directory().join("music.pnlib");
    let before = fs::read(&index).unwrap();
    let stop = AtomicBool::new(false);
    let plan = import(&target, case.archive(), &stop).unwrap();
    let moved = case.0.join("moved-by-another-writer.dat");
    let mut first: Option<(PathBuf, Vec<u8>)> = None;
    let mut calls = 0;
    let error = plan
        .apply_with_stop(&mut target, &stop, |path, bytes| {
            create(path, bytes)?;
            calls += 1;
            if let Some((earlier, original)) = &first {
                // The previous callback has already returned, so rollback
                // owns its retained identity. Replace that name with another
                // object having exactly the same bytes and modified time.
                let modified = fs::metadata(earlier).unwrap().modified().unwrap();
                fs::rename(earlier, &moved).unwrap();
                fs::write(earlier, original).unwrap();
                File::options()
                    .write(true)
                    .open(earlier)
                    .unwrap()
                    .set_times(fs::FileTimes::new().set_modified(modified))
                    .unwrap();
                stop.store(true, Ordering::Release);
            } else {
                first = Some((path.to_owned(), bytes.to_vec()));
            }
            Ok(())
        })
        .unwrap_err();
    assert_eq!(calls, 2);
    assert!(error.starts_with(CANCELLED));
    assert!(error.contains("Часть подготовленных файлов сохранена"));
    let (replacement, original) = first.unwrap();
    assert_eq!(fs::read(&replacement).unwrap(), original);
    assert_eq!(fs::read(&moved).unwrap(), original);
    assert_eq!(
        fs::read_dir(replacement.parent().unwrap()).unwrap().count(),
        1
    );
    assert_eq!(fs::read(&index).unwrap(), before);
    assert_eq!(target.songs().len(), 1);
    assert_eq!(case.library("target").songs().len(), 1);
}

#[test]
fn writer_failure_keeps_its_reason_when_cancel_arrives_at_the_same_time() {
    let case = Case::new();
    let mut target = case.prepared();
    let before = files(&case.0);
    let stop = AtomicBool::new(false);
    let plan = import(&target, case.archive(), &stop).unwrap();
    let error = plan
        .apply_with_stop(&mut target, &stop, |_, _| {
            stop.store(true, Ordering::Release);
            Err("specific write failure".into())
        })
        .unwrap_err();
    assert_eq!(error, "specific write failure");
    assert_eq!(files(&case.0), before);
}

#[test]
fn cancelled_publication_removes_staging_file_and_preserves_occupied_destination() {
    for occupied in [false, true] {
        let case = Case::new();
        let path = case.0.join("export.zip");
        if occupied {
            fs::write(&path, b"existing user's archive").unwrap();
        }
        let before = files(&case.0);
        let stop = AtomicBool::new(false);
        let error = publish_with_cancellable(&path, &stop, |file| {
            file.write_all(b"new archive bytes").unwrap();
            stop.store(true, Ordering::Release);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error, CANCELLED);
        assert_eq!(files(&case.0), before);
    }
}

#[test]
fn chunked_export_observes_cancel_and_retains_io_error_precedence() {
    struct Output<'a> {
        stop: &'a AtomicBool,
        bytes: usize,
        fail: bool,
    }
    impl Write for Output<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.bytes += bytes.len();
            if bytes.len() >= 64 * 1024 {
                self.stop.store(true, Ordering::Release);
                if self.fail {
                    return Err(std::io::Error::other("actual write failure"));
                }
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    for fail in [false, true] {
        let stop = AtomicBool::new(false);
        let plan = zip::PreparedStore::new(
            BTreeMap::from([
                ("library.json".into(), b"{}".to_vec()),
                (format!("songs/{:032x}.txt", 1), vec![b'q'; 256 * 1024]),
            ]),
            &stop,
        )
        .unwrap();
        let mut output = Output {
            stop: &stop,
            bytes: 0,
            fail,
        };
        let error = plan.write_to_cancellable(&mut output, &stop).unwrap_err();
        assert!(output.bytes < plan.len());
        if fail {
            assert_ne!(error, CANCELLED);
        } else {
            assert_eq!(error, CANCELLED);
        }
    }
}

#[test]
fn a_request_after_publication_never_erases_a_completed_import_or_export() {
    let case = Case::new();
    let mut target = case.prepared();
    let stop = AtomicBool::new(false);
    let report = import(&target, case.archive(), &stop)
        .unwrap()
        .apply_cancellable(&mut target, &stop)
        .unwrap();
    let before = files(&case.0);
    stop.store(true, Ordering::Release);
    assert!(!report.cancelled && !report.incomplete());
    assert_eq!(report.added, 2);
    assert_eq!(target.songs().len(), 3);
    assert_eq!(case.library("target").songs().len(), 3);
    assert_eq!(files(&case.0), before);
    assert!(case.archive().exists());
}

#[test]
fn cancelled_report_save_preserves_original_report_and_file() {
    let case = Case::new();
    let mut target = case.prepared();
    let report = import(&target, case.archive(), &AtomicBool::new(false))
        .unwrap()
        .apply(&mut target)
        .unwrap();
    let path = case.0.join("report.txt");
    let stop = AtomicBool::new(true);
    let before = files(&case.0);
    assert_eq!(
        report.save_report_cancellable(&path, &stop).unwrap_err(),
        CANCELLED
    );
    assert_eq!(files(&case.0), before);
    assert_eq!(report.added, 2);
}

#[test]
fn cancelled_or_failed_create_preserves_another_object_at_the_owned_path() {
    for failure in [CANCELLED, "actual writer refusal"] {
        for replacement in [
            b"foreign replacement".as_slice(),
            b"owned partial".as_slice(),
        ] {
            let case = Case::new();
            let path = case.0.join("partial.dat");
            let moved = case.0.join("moved-by-another-writer.dat");
            let error = create_with(&path, |file| {
                file.write_all(b"owned partial").unwrap();
                let written = file.metadata().unwrap();
                fs::rename(&path, &moved).unwrap();
                fs::write(&path, replacement).unwrap();
                // Same bytes and timestamp are insufficient authority for
                // deletion: the replacement is a different filesystem object.
                File::options()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_times(fs::FileTimes::new().set_modified(written.modified().unwrap()))
                    .unwrap();
                Err(failure.into())
            })
            .unwrap_err();
            assert_eq!(error, failure);
            assert_eq!(fs::read(&path).unwrap(), replacement);
            assert_eq!(fs::read(&moved).unwrap(), b"owned partial");
            assert_eq!(fs::read_dir(&case.0).unwrap().count(), 2);
        }
    }
}

#[test]
fn publication_cancel_keeps_replaced_stage_and_never_creates_a_final_archive() {
    for cancelled in [false, true] {
        let case = Case::new();
        let path = case.0.join("export.zip");
        let moved = case.0.join("moved-stage.dat");
        let stop = AtomicBool::new(false);
        let mut replacement = None;
        let error = publish_with_cancellable(&path, &stop, |file| {
            file.write_all(b"owned archive").unwrap();
            let stage = fs::read_dir(&case.0)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            assert_eq!(stage.extension().unwrap(), "writing");
            fs::rename(&stage, &moved).unwrap();
            fs::write(&stage, b"another writer's file").unwrap();
            replacement = Some(stage);
            stop.store(cancelled, Ordering::Release);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error, if cancelled { CANCELLED } else { CHANGED });
        assert!(!path.exists());
        assert_eq!(
            fs::read(replacement.unwrap()).unwrap(),
            b"another writer's file"
        );
        assert_eq!(fs::read(&moved).unwrap(), b"owned archive");
        assert_eq!(fs::read_dir(&case.0).unwrap().count(), 2);
    }
}

#[test]
fn completed_publication_keeps_foreign_replacement_of_its_stage_name() {
    let case = Case::new();
    let stage = case.0.join("owned.writing");
    let published = case.0.join("finished.zip");
    let moved = case.0.join("moved-stage.dat");
    let file = create_owned(&stage, |file| {
        file.write_all(b"published archive").map_err(|_| IO.into())
    })
    .unwrap();
    fs::hard_link(&stage, &published).unwrap();
    fs::rename(&stage, &moved).unwrap();
    fs::write(&stage, b"foreign replacement").unwrap();
    assert!(!remove_owned(&file, &stage));
    drop(file);
    assert_eq!(fs::read(&stage).unwrap(), b"foreign replacement");
    assert_eq!(fs::read(&published).unwrap(), b"published archive");
    assert_eq!(fs::read(&moved).unwrap(), b"published archive");
}

#[cfg(unix)]
#[test]
fn failed_create_never_removes_a_replacement_symlink_or_its_target() {
    let case = Case::new();
    let path = case.0.join("partial.dat");
    let moved = case.0.join("moved.dat");
    let target = case.0.join("user.dat");
    fs::write(&target, b"user data").unwrap();
    let error = create_with(&path, |file| {
        file.write_all(b"owned partial").unwrap();
        fs::rename(&path, &moved).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        Err(CANCELLED.into())
    })
    .unwrap_err();
    assert_eq!(error, CANCELLED);
    assert!(
        fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&target).unwrap(), b"user data");
    assert_eq!(fs::read(&moved).unwrap(), b"owned partial");
}
