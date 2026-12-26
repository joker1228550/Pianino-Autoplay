use super::*;

#[test]
fn cancelled_merge_cannot_authorize_missing_source_repair_or_change_the_index() {
    let dir = temp("cancelled-merge");
    let mut lib = Library::open(dir.clone()).unwrap();
    let source = track(&dir, 1);
    lib.add(vec![source.clone()]).unwrap();
    lib.rename(1, "Местное название").unwrap();
    lib.favorite(&[1], true).unwrap();
    let replacement = Incoming {
        path: dir.join("incoming").join("replacement.mid"),
        digest: source.1,
        title: "Из архива".into(),
        favorite: false,
        checked: false,
        tags: Vec::new(),
    };
    let before = files(&dir);
    let index = fs::read(dir.join("music.pnlib")).unwrap();
    let cancel = AtomicBool::new(true);
    assert_eq!(
        lib.plan_merge_cancellable(std::slice::from_ref(&replacement), &[], &cancel)
            .unwrap_err(),
        MERGE_CANCELLED
    );
    assert_eq!(files(&dir), before);
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), index);
    assert_eq!(Library::open(dir.clone()).unwrap().songs(), lib.songs());
    cancel.store(false, Ordering::Release);
    let plan = lib
        .plan_merge_cancellable(std::slice::from_ref(&replacement), &[], &cancel)
        .unwrap();
    let ordinary = lib.plan_merge(&[replacement], &[]).unwrap();
    assert_eq!(plan.install, [true]);
    assert_eq!(plan.next, ordinary.next);
    assert_eq!(plan.encoded, ordinary.encoded);
    assert_eq!(plan.next.songs[0].id, 1);
    assert_eq!(plan.next.songs[0].title, "Местное название");
    assert!(plan.next.songs[0].favorite);
    assert_eq!(files(&dir), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cancelled_merge_does_not_offer_an_empty_or_duplicate_preview() {
    let dir = temp("cancelled-merge-empty");
    let mut lib = Library::open(dir.clone()).unwrap();
    let cancel = AtomicBool::new(true);
    assert_eq!(
        lib.plan_merge_cancellable(&[], &[], &cancel).unwrap_err(),
        MERGE_CANCELLED
    );
    assert!(!dir.exists());
    let source = track(&dir, 1);
    fs::create_dir_all(source.0.parent().unwrap()).unwrap();
    fs::write(&source.0, 1u32.to_le_bytes()).unwrap();
    lib.add(vec![source.clone()]).unwrap();
    let replacement = Incoming {
        path: source.0,
        digest: source.1,
        title: lib.songs()[0].title.clone(),
        favorite: false,
        checked: false,
        tags: Vec::new(),
    };
    let before = fs::read(dir.join("music.pnlib")).unwrap();
    assert!(
        lib.plan_merge_cancellable(std::slice::from_ref(&replacement), &[], &cancel)
            .is_err()
    );
    cancel.store(false, Ordering::Release);
    let plan = lib
        .plan_merge_cancellable(&[replacement], &[], &cancel)
        .unwrap();
    assert_eq!(plan.install, [false]);
    assert_eq!(plan.retained, [1]);
    lib.apply_merge(plan).unwrap();
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

struct StopWriter<'a> {
    bytes: Vec<u8>,
    stop: &'a AtomicBool,
    fail: bool,
}

impl Write for StopWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        assert!(bytes.len() <= SOURCE_BLOCK);
        self.stop.store(true, Ordering::Release);
        if self.fail {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn snapshot_write_stops_after_one_block_and_preserves_returned_write_failure() {
    let bytes = vec![97; SOURCE_BLOCK * 3 + 19];
    let cancel = AtomicBool::new(false);
    let mut writer = StopWriter {
        bytes: Vec::new(),
        stop: &cancel,
        fail: false,
    };
    assert!(matches!(
        write_snapshot(&mut writer, &bytes, Some(&cancel)),
        Err(SnapshotWriteError::Cancelled)
    ));
    assert_eq!(writer.bytes, bytes[..SOURCE_BLOCK]);
    writer.bytes.clear();
    assert!(matches!(
        write_snapshot(&mut writer, &bytes, Some(&cancel)),
        Err(SnapshotWriteError::Cancelled)
    ));
    assert!(writer.bytes.is_empty());
    cancel.store(false, Ordering::Release);
    writer.fail = true;
    assert!(matches!(
        write_snapshot(&mut writer, &bytes, Some(&cancel)),
        Err(SnapshotWriteError::Failed)
    ));
    assert!(cancel.load(Ordering::Acquire));
    assert!(writer.bytes.is_empty());
}

#[test]
fn uncancelled_chunked_snapshot_keeps_exact_bytes_and_cancel_creates_no_file() {
    let bytes: Vec<_> = (0..SOURCE_BLOCK * 2 + 29)
        .map(|n| (n % 251) as u8)
        .collect();
    let cancel = AtomicBool::new(false);
    for len in [0, 1, SOURCE_BLOCK - 1, SOURCE_BLOCK, bytes.len()] {
        let mut output = Vec::new();
        write_snapshot(&mut output, &bytes[..len], Some(&cancel)).unwrap();
        assert_eq!(output, bytes[..len]);
    }
    let dir = temp("snapshot-write-cancelled");
    let lib = Library::open(dir.clone()).unwrap();
    cancel.store(true, Ordering::Release);
    assert!(
        lib.store_snapshot_with_paths(1, &bytes, &HashSet::new(), Some(&cancel))
            .is_err()
    );
    assert!(!dir.exists());
}
